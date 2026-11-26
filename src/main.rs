//! Ember: a renderer for rox's render targets that simulates jets of glowing
//! gas on the GPU and draws them, driven by the music's signals. rox starts
//! it once per target, lends it a frame block, and sends it lines on stdin.
//! The contract is rox's renderers guide,
//! `docs/03-implementation/11-renderers.md`.
//!
//! The loop steps on Ember's own 60 Hz clock: the simulation, the draw, then
//! the announce line. On Linux, when rox lends a GPU texture, the draw's
//! last pass writes straight into it and the line is `t <n>`. Otherwise the
//! frame is read back into rox's slot and announced as `f <n> <slot>`. A
//! renderer that stops publishing stops getting signals, so it publishes
//! whenever it isn't paused. stderr goes to rox's log a line at a time.

use std::io::Write;
use std::time::{Duration, Instant};

use roxr_ember::camera::Camera;
use roxr_ember::cover::{Covers, Mapping};
use roxr_ember::drive::Drive;
use roxr_ember::fields::Fields;
use roxr_ember::frames::{Layout, Writer};
use roxr_ember::gpu::Gpu;
use roxr_ember::mode::Mode;
use roxr_ember::readback::Cost;
use roxr_ember::render::Render;
use roxr_ember::sim::Sim;
use roxr_ember::theme::{Colours, Theme};
use roxr_ember::wire::{Flow, Hello, Wire};

#[cfg(all(unix, not(target_vendor = "apple")))]
use roxr_ember::shared_texture::Lent;

/// Where there's no Vulkan import, nothing is ever lent.
#[cfg(not(all(unix, not(target_vendor = "apple"))))]
enum Lent {}

#[cfg(not(all(unix, not(target_vendor = "apple"))))]
impl Lent {
    fn acquire(&self, _: &Gpu) -> Result<wgpu::CommandBuffer, String> {
        match *self {}
    }

    fn release(&self, _: &Gpu) -> Result<wgpu::CommandBuffer, String> {
        match *self {}
    }
}

/// Steps a second, off Ember's own clock.
const RATE: u32 = 60;

/// How often the timing line goes to the log.
const REPORT: Duration = Duration::from_secs(10);

fn main() {
    log::set_logger(&Logger).ok();
    log::set_max_level(log::LevelFilter::Info);

    if let Err(why) = run() {
        log::error!("{why}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let width = env_number("ROX_FRAMES_WIDTH")?;
    let height = env_number("ROX_FRAMES_HEIGHT")?;

    // The reader starts first: rox writes hello as soon as the process runs.
    // hello comes before the device, since a lent texture's UUIDs say which
    // device to draw on.
    let wire = Wire::stdin();
    let hello = wire.hello(Duration::from_secs(10))?;

    let (gpu, name, mut lent) = open(&hello, width, height)?;
    log::info!("{name}");

    let layout = Layout { width, height };
    let mut writer = Writer::open(hello.handle, layout)?;

    let mut covers = hello.cover.and_then(|cover| {
        Mapping::open(cover.fd, cover.handle)
            .map(Covers::new)
            .map_err(|why| log::info!("no cover: {why}"))
            .ok()
    });
    let colours = Colours::from_env();
    let mode = Mode::from_env();
    log::info!("mode {}, colours from {}", mode.name(), colours.name());
    let mut theme = Theme::new(colours);

    let mut fields = Fields::new(&gpu);
    let mut sim = Sim::with_mode(&gpu, mode);
    let mut render = Render::new(&gpu, width, height);
    render.set_sphere(sim.radius());
    let mut camera = Camera::with_view(width as f32 / height as f32, mode.view());
    if let Some(lent) = &lent {
        lend(&mut render, lent);
    }

    let dt = 1.0 / RATE as f32;
    let frame_time = Duration::from_secs(1) / RATE;
    let mut stdout = std::io::stdout().lock();
    let mut due = Instant::now();
    let mut n = 0u64;
    let mut tally = Tally::new();
    let mut fired = 0;
    let freeze = freeze_at();

    loop {
        let (flow, was_paused) = wire.wait(due);
        if flow == Flow::Closed {
            return Ok(());
        }

        // Back from a pause, the clock starts again from now instead of
        // racing to catch up.
        let now = Instant::now();
        if was_paused {
            due = now;
        }

        // The theme's lines, then whatever the cover thread finished.
        let themes = wire.themes();
        if let Some(palette) = themes.palette {
            theme.palette(palette);
        }
        if let Some(covers) = &mut covers {
            if let Some(seq) = themes.cover
                && let Some(hues) = covers.line(seq)
            {
                theme.cover(hues);
            }
            if let Some(hues) = covers.poll() {
                theme.cover(hues);
            }
        }
        let look = theme.step(dt);
        render.set_look(&look);
        sim.set_look(&look);

        // Frozen, the scene stops where it is and every frame is the same,
        // so the two ways of publishing can be compared pixel for pixel.
        let drive = wire.take(dt);
        let frozen = freeze.is_some_and(|at| n >= at);
        render.hold(frozen);
        if !frozen {
            camera.update(&drive, dt);
            sim.step(&mut fields, &drive, dt);
            render.set_emitters(sim.emitters());
        }

        // The texture while it works. A frame that fails on it falls back to
        // the slots for the rest of the session, this frame included.
        let mut line = None;
        if let Some(on) = &lent {
            match draw_lent(&gpu, on, &mut render, &fields, &drive, &camera) {
                Ok(cost) => line = Some((roxr_ember::frames::announce_texture(n), cost)),
                Err(why) => {
                    log::info!("{why}, drawing into the shared memory slots from now on");
                    lent = None;
                }
            }
        }
        let (line, cost) = match line {
            Some(line) => line,
            None => {
                let pixels = render.draw(&fields, &drive, &camera);
                let (slot, cost) =
                    roxr_ember::readback::publish(&gpu, pixels, width, &mut writer, n)?;
                (roxr_ember::frames::announce(n, slot), cost)
            }
        };

        stdout
            .write_all(line.as_bytes())
            .and_then(|_| stdout.flush())
            .map_err(|e| format!("stdout: {e}"))?;

        // The publish waited for the GPU, so these maps don't stall.
        if n.is_multiple_of(SAMPLE) {
            tally.sample(sim.timings().map(|(_, total)| total), render.timings());
        }

        n += 1;
        due = (due + frame_time).max(now);
        tally.add(
            cost,
            &drive,
            sim.fired() - fired,
            wire.beats(),
            lent.is_some(),
        );
        fired = sim.fired();
    }
}

/// The frame `EMBER_FREEZE` holds the scene at, given in seconds, for
/// comparing the texture's pixels with the slots'. With no music the scene
/// is the same at the same frame on every run.
fn freeze_at() -> Option<u64> {
    let seconds: f64 = std::env::var("EMBER_FREEZE").ok()?.parse().ok()?;
    log::info!("EMBER_FREEZE is set: the scene holds still after {seconds} s");
    Some((seconds.max(0.0) * f64::from(RATE)) as u64)
}

/// Whether a lent texture is to be left alone, for testing the slots on a
/// machine that would otherwise draw into it.
#[cfg(all(unix, not(target_vendor = "apple")))]
fn texture_refused() -> bool {
    std::env::var_os("EMBER_NO_TEXTURE").is_some_and(|value| value == "1")
}

/// The GPU, its name for the log, and rox's texture imported on it when
/// rox lent one and it can be. Every way the texture can't be is one line
/// in the log and the slots.
#[cfg(all(unix, not(target_vendor = "apple")))]
fn open(hello: &Hello, width: u32, height: u32) -> Result<(Gpu, String, Option<Lent>), String> {
    let slots = |why: String| -> Result<(Gpu, String, Option<Lent>), String> {
        log::info!("{why}, drawing into the shared memory slots");
        let (gpu, name) = Gpu::new()?;
        Ok((gpu, name, None))
    };

    let Some(texture) = &hello.texture else {
        return slots("rox lent no GPU texture".into());
    };
    if texture_refused() {
        return slots("EMBER_NO_TEXTURE is set".into());
    }

    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::VULKAN,
        ..wgpu::InstanceDescriptor::new_without_display_handle_from_env()
    });
    let adapter = match roxr_ember::shared_texture::adapter(&instance, texture) {
        Ok(adapter) => adapter,
        Err(why) => return slots(why),
    };

    let (gpu, name) = Gpu::from_adapter(&adapter)?;
    match roxr_ember::shared_texture::import(&gpu, texture, width, height) {
        Ok(lent) => {
            log::info!("drawing into rox's GPU texture");
            Ok((gpu, name, Some(lent)))
        }
        // The device is the right one for the slots too, so it stays.
        Err(why) => {
            log::info!("{why}, drawing into the shared memory slots");
            Ok((gpu, name, None))
        }
    }
}

#[cfg(not(all(unix, not(target_vendor = "apple"))))]
fn open(hello: &Hello, _: u32, _: u32) -> Result<(Gpu, String, Option<Lent>), String> {
    // rox lends a texture on Linux alone, so this is for a rox from later.
    if hello.texture.is_some() {
        log::info!("this build can't draw into a GPU texture, drawing into the slots");
    }
    let (gpu, name) = Gpu::new()?;
    Ok((gpu, name, None))
}

#[cfg(all(unix, not(target_vendor = "apple")))]
fn lend(render: &mut Render, lent: &Lent) {
    render.lend(&lent.view);
}

#[cfg(not(all(unix, not(target_vendor = "apple"))))]
fn lend(_: &mut Render, lent: &Lent) {
    match *lent {}
}

/// One frame into the texture: take it from rox's side, draw, hand it back,
/// submit the three together and wait for this device to finish them.
/// Only then may the `t` line go.
fn draw_lent(
    gpu: &Gpu,
    lent: &Lent,
    render: &mut Render,
    fields: &Fields,
    drive: &Drive,
    camera: &Camera,
) -> Result<Cost, String> {
    let start = Instant::now();

    let acquire = lent.acquire(gpu)?;
    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    render.record_lent(&mut encoder, fields, drive, camera);
    let release = lent.release(gpu)?;

    let index = gpu.queue.submit([acquire, encoder.finish(), release]);
    gpu.device
        .poll(wgpu::PollType::Wait {
            submission_index: Some(index),
            timeout: None,
        })
        .map_err(|e| format!("the texture's frame failed: {e}"))?;

    Ok(Cost {
        gpu: start.elapsed(),
        copy: Duration::ZERO,
    })
}

/// How often a frame's GPU timestamps are read for the timing line. Reading
/// them maps a buffer, so not every frame.
const SAMPLE: u64 = 30;

/// The timing line, once every [`REPORT`]: frames published and their rate,
/// the sim's and the draw's GPU time, the wait for the GPU and the copy into
/// the slot, and the range each input of the drive covered, so a log shows
/// whether a track's dynamics reach the scene.
struct Tally {
    since: Instant,
    frames: u32,
    cost: Cost,
    /// Summed GPU milliseconds and how many frames were sampled. The
    /// particles' pass is part of the draw's time.
    sim: f64,
    draw: f64,
    particles: f64,
    sampled: u32,
    /// Lowest and highest low, mid, high and level.
    ranges: [(f32, f32); 4],
    /// Flares the sim fired.
    bursts: u64,
    /// Beats of Ember's own when the span started and now.
    beats: (Option<u64>, u64),
    /// Whether the last frame went into the GPU texture.
    lent: bool,
}

impl Tally {
    fn new() -> Tally {
        Tally {
            since: Instant::now(),
            frames: 0,
            cost: Cost::default(),
            sim: 0.0,
            draw: 0.0,
            particles: 0.0,
            sampled: 0,
            ranges: [(1.0, 0.0); 4],
            bursts: 0,
            beats: (None, 0),
            lent: false,
        }
    }

    fn sample(&mut self, sim: Option<f64>, draw: Option<(f64, f64)>) {
        if let (Some(sim), Some((draw, particles))) = (sim, draw) {
            self.sim += sim;
            self.draw += draw;
            self.particles += particles;
            self.sampled += 1;
        }
    }

    fn add(&mut self, cost: Cost, drive: &Drive, bursts: u64, beats: u64, lent: bool) {
        self.frames += 1;
        self.beats = (self.beats.0.or(Some(beats)), beats);
        self.lent = lent;
        self.cost.gpu += cost.gpu;
        self.cost.copy += cost.copy;
        for (range, value) in
            self.ranges
                .iter_mut()
                .zip([drive.low, drive.mid, drive.high, drive.level])
        {
            *range = (range.0.min(value), range.1.max(value));
        }
        self.bursts += bursts;

        let spent = self.since.elapsed();
        if spent < REPORT {
            return;
        }

        let ms = |d: Duration| d.as_secs_f64() * 1e3 / f64::from(self.frames);
        let gpu = |sum: f64| sum / f64::from(self.sampled.max(1));
        let range = |(low, high): (f32, f32)| format!("{:.2}-{:.2}", low.min(high), high);
        let beats = self.beats.1 - self.beats.0.unwrap_or(self.beats.1);
        log::info!(
            "{} frames in {:.1} s ({:.1} a second) {}, sim {:.2} ms, draw {:.2} ms (particles {:.2}), gpu wait {:.2} ms, readback {:.2} ms, low {} mid {} high {} level {}, flares {} ({} on Ember's beat)",
            self.frames,
            spent.as_secs_f64(),
            f64::from(self.frames) / spent.as_secs_f64(),
            if self.lent {
                "into the texture"
            } else {
                "into the slots"
            },
            gpu(self.sim),
            gpu(self.draw),
            gpu(self.particles),
            ms(self.cost.gpu),
            ms(self.cost.copy),
            range(self.ranges[0]),
            range(self.ranges[1]),
            range(self.ranges[2]),
            range(self.ranges[3]),
            self.bursts,
            beats
        );
        *self = Tally::new();
    }
}

fn env_number(name: &str) -> Result<u32, String> {
    std::env::var(name)
        .ok()
        .and_then(|value| value.parse().ok())
        .ok_or_else(|| format!("{name} isn't set to a number"))
}

/// Ember's own lines go to stderr as they are, since rox prefixes each with
/// the renderer's id. wgpu's warnings and errors go with their source.
struct Logger;

impl log::Log for Logger {
    fn enabled(&self, meta: &log::Metadata) -> bool {
        meta.level() <= log::Level::Warn || meta.target().starts_with("roxr_ember")
    }

    fn log(&self, record: &log::Record) {
        if !self.enabled(record.metadata()) {
            return;
        }

        if record.target().starts_with("roxr_ember") {
            eprintln!("{}", record.args());
        } else {
            eprintln!("{} {}: {}", record.level(), record.target(), record.args());
        }
    }

    fn flush(&self) {}
}
