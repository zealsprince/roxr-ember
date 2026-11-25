//! Ember: a renderer for rox's render targets that simulates smoke around a
//! sphere on the GPU and draws it, driven by the music's signals. rox starts
//! it once per target, lends it a frame block, and sends it lines on stdin.
//! The contract is rox's renderers guide,
//! `docs/03-implementation/11-renderers.md`.
//!
//! The loop steps on Ember's own 60 Hz clock: the simulation, the draw, then
//! the readback into rox's slot and the announce line. A renderer that stops
//! publishing stops getting signals, so it publishes whenever it isn't
//! paused. stderr goes to rox's log a line at a time.

mod camera;
mod drive;
mod fields;
mod frames;
mod gpu;
mod readback;
mod render;
mod sim;
mod wire;

use std::io::Write;
use std::time::{Duration, Instant};

use camera::Camera;
use drive::Drive;
use fields::Fields;
use frames::{Layout, Writer};
use gpu::Gpu;
use readback::Cost;
use render::Render;
use sim::Sim;
use wire::{Flow, Wire};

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
    let wire = Wire::stdin();

    let (gpu, name) = Gpu::new()?;
    log::info!("{name}");

    let hello = wire.hello(Duration::from_secs(10))?;
    let layout = Layout { width, height };
    let mut writer = Writer::open(hello.handle, layout)?;

    let mut fields = Fields::new(&gpu);
    let mut sim = Sim::new(&gpu);
    let mut render = Render::new(&gpu, width, height);
    let mut camera = Camera::new(width as f32 / height as f32);

    let dt = 1.0 / RATE as f32;
    let frame_time = Duration::from_secs(1) / RATE;
    let mut stdout = std::io::stdout().lock();
    let mut due = Instant::now();
    let mut n = 0u64;
    let mut tally = Tally::new();
    let mut fired = 0;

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

        let drive = wire.take(dt);
        camera.update(&drive, dt);
        sim.step(&mut fields, &drive, dt);
        render.set_emitters(
            &sim.emitters()
                .iter()
                .map(|e| (e.direction, e.heat))
                .collect::<Vec<_>>(),
        );
        let pixels = render.draw(&fields, &drive, &camera);
        let (slot, cost) = readback::publish(&gpu, pixels, width, &mut writer, n)?;

        stdout
            .write_all(frames::announce(n, slot).as_bytes())
            .and_then(|_| stdout.flush())
            .map_err(|e| format!("stdout: {e}"))?;

        // The publish waited for the GPU, so these maps don't stall.
        if n.is_multiple_of(SAMPLE) {
            tally.sample(sim.timings().map(|(_, total)| total), render.timing());
        }

        n += 1;
        due = (due + frame_time).max(now);
        tally.add(cost, &drive, sim.fired() - fired);
        fired = sim.fired();
    }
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
    /// Summed GPU milliseconds and how many frames were sampled.
    sim: f64,
    draw: f64,
    sampled: u32,
    /// Lowest and highest low, mid, high and level.
    ranges: [(f32, f32); 4],
    /// Bursts the sim fired.
    bursts: u64,
}

impl Tally {
    fn new() -> Tally {
        Tally {
            since: Instant::now(),
            frames: 0,
            cost: Cost::default(),
            sim: 0.0,
            draw: 0.0,
            sampled: 0,
            ranges: [(1.0, 0.0); 4],
            bursts: 0,
        }
    }

    fn sample(&mut self, sim: Option<f64>, draw: Option<f64>) {
        if let (Some(sim), Some(draw)) = (sim, draw) {
            self.sim += sim;
            self.draw += draw;
            self.sampled += 1;
        }
    }

    fn add(&mut self, cost: Cost, drive: &Drive, bursts: u64) {
        self.frames += 1;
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
        log::info!(
            "{} frames in {:.1} s ({:.1} a second), sim {:.2} ms, draw {:.2} ms, gpu wait {:.2} ms, readback {:.2} ms, low {} mid {} high {} level {}, bursts {}",
            self.frames,
            spent.as_secs_f64(),
            f64::from(self.frames) / spent.as_secs_f64(),
            gpu(self.sim),
            gpu(self.draw),
            ms(self.cost.gpu),
            ms(self.cost.copy),
            range(self.ranges[0]),
            range(self.ranges[1]),
            range(self.ranges[2]),
            range(self.ranges[3]),
            self.bursts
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
        meta.level() <= log::Level::Warn || meta.target().starts_with("ember")
    }

    fn log(&self, record: &log::Record) {
        if !self.enabled(record.metadata()) {
            return;
        }

        if record.target().starts_with("ember") {
            eprintln!("{}", record.args());
        } else {
            eprintln!("{} {}: {}", record.level(), record.target(), record.args());
        }
    }

    fn flush(&self) {}
}
