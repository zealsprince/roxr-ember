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
//!
//! When rox lends the spectrum, each step reads its newest whole write
//! before the drive is taken, and every jet follows its own slice of it.
//!
//! The manifest says Ember resizes, so rox makes the mapping and the texture
//! at the target's ceiling, `frames` in hello, and says the size to draw at:
//! in hello, then on a `size` line when the box settles at another. The draw
//! makes its images again at the new size and the simulation carries on. A
//! slot's size words say each frame's size and a texture frame is announced
//! `t <n> <w> <h>`. The target's settings come in hello and on `settings`
//! lines, and move the scene on the next step.

use std::io::Write;
use std::time::{Duration, Instant};

use roxr_ember::auto::{self, Auto};
use roxr_ember::camera::Camera;
use roxr_ember::cover::{Covers, Mapping};
use roxr_ember::drive::Drive;
use roxr_ember::fields::Fields;
use roxr_ember::frames::{Layout, Writer};
use roxr_ember::gpu::Gpu;
use roxr_ember::hand::Hand;
use roxr_ember::mode::MAX_JETS;
use roxr_ember::mode::Mode;
use roxr_ember::readback::Cost;
use roxr_ember::render::Render;
use roxr_ember::settings::{Chosen, DepthOfField, Settings};
use roxr_ember::sim::Sim;
use roxr_ember::spectrum::{self, Spectrum};
use roxr_ember::theme::Theme;
use roxr_ember::wire::{Flow, Hello, Host, Size, Wire};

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

/// As a backdrop, how hard the music moves the scene and pulses through the
/// gas, against the target's own settings: text sits over the picture, so
/// it moves less. Down, the backdrop is all but still; at 1, as busy as a
/// panel.
const CALM_RESPONSE: f32 = 0.7;
const CALM_BEAT: f32 = 0.5;

fn main() {
    log::set_logger(&Logger).ok();
    log::set_max_level(log::LevelFilter::Info);

    if let Err(why) = run() {
        log::error!("{why}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let started = Instant::now();

    // The mapping's size. For a renderer that resizes it's the most a frame
    // can be, and hello says the size to draw at.
    let mapping = (
        env_number("ROX_FRAMES_WIDTH")?,
        env_number("ROX_FRAMES_HEIGHT")?,
    );

    // The reader starts first: rox writes hello as soon as the process runs.
    // hello comes before the device, since a lent texture's UUIDs say which
    // device to draw on.
    let wire = Wire::stdin();
    let hello = wire.hello(Duration::from_secs(10))?;

    let heard = started.elapsed();

    // The texture is made at the mapping's size too.
    let (gpu, name, lent) = open(&hello, mapping.0, mapping.1)?;
    log::info!("{name}");
    let opened = started.elapsed();

    let layout = Layout {
        width: mapping.0,
        height: mapping.1,
    };
    let writer = Writer::open(hello.handle, layout)?;

    let covers = hello.cover.and_then(|cover| {
        Mapping::open(cover.fd, cover.handle)
            .map(Covers::new)
            .map_err(|why| log::info!("no cover: {why}"))
            .ok()
    });

    let mut ember = Ember::new(&gpu, wire, &hello, writer, Chosen::from_env());
    ember.covers = covers;
    ember.spectrum = open_spectrum(&hello, ember.scene());
    if let Some(lent) = lent {
        ember.lend(lent);
    }
    let built = started.elapsed();

    let frame_time = Duration::from_secs(1) / RATE;
    let mut stdout = std::io::stdout().lock();
    let mut due = Instant::now();

    loop {
        let (flow, was_paused) = ember.wire.wait(due);
        if flow == Flow::Closed {
            return Ok(());
        }

        // Back from a pause, the clock starts again from now instead of
        // racing to catch up.
        let now = Instant::now();
        if was_paused {
            due = now;
            // The timing line's span starts again too: one that ran across
            // a pause logged a minute hidden as 5 frames a second.
            ember.tally = Tally::new();
        }

        let line = ember.frame()?;
        stdout
            .write_all(line.as_bytes())
            .and_then(|_| stdout.flush())
            .map_err(|e| format!("stdout: {e}"))?;

        // How long the start took, once: the pipelines compile on the first
        // start into the driver's cache in Ember's cache folder, and a start
        // after that should find them there.
        if ember.n == 1 {
            let ms = |d: Duration| d.as_secs_f64() * 1e3;
            log::info!(
                "first frame {:.0} ms after the start: hello at {:.0} ms, the device at {:.0} ms, the scene built at {:.0} ms",
                ms(started.elapsed()),
                ms(heard),
                ms(opened),
                ms(built)
            );
        }

        due = (due + frame_time).max(now);
    }
}

/// One target's scene, from rox's lines to the frame it announces: the
/// simulation, the draw, the camera and the colours, the frame paths, and
/// the size and settings rox last told it.
struct Ember {
    gpu: Gpu,
    wire: Wire,
    writer: Writer,
    lent: Option<Lent>,
    covers: Option<Covers>,
    spectrum: Option<Spectrum>,
    theme: Theme,
    fields: Fields,
    sim: Sim,
    render: Render,
    camera: Camera,
    /// The pointer's hand in the gas, while rox sends the pointer.
    hand: Hand,
    /// The Scene setting's Auto: what it shows and when it moves on. It
    /// hears the music only while the setting is Auto.
    auto: Auto,
    /// The playing position last heard, and whether a cover line has come
    /// yet: after the first, each one is a new track.
    position: f32,
    covered: bool,

    /// The settings rox sent and the environment's overrides, and what the
    /// scene was last put in.
    chosen: Chosen,
    settings: Settings,
    /// The size to draw at, and the mapping's, which holds it.
    size: (u32, u32),
    mapping: (u32, u32),
    /// Whether rox sent `frames`, which says it knows Ember resizes: then
    /// sizes come on the wire and every texture frame names its size.
    resizes: bool,
    /// Whether a size line from a rox that didn't send `frames` was said.
    unasked: bool,
    /// Where rox shows the picture. As a backdrop the scene calms itself.
    host: Host,

    freeze: Option<u64>,
    n: u64,
    tally: Tally,
    fired: (u64, u64),
}

impl Ember {
    fn new(gpu: &Gpu, wire: Wire, hello: &Hello, writer: Writer, mut chosen: Chosen) -> Ember {
        let Layout { width, height } = writer.layout();
        let mapping = (width, height);

        // An older rox sends no frames: its mapping is hello's size, which
        // is the one size there is.
        let resizes = hello.frames.is_some();
        let size = if resizes {
            held_to((hello.width, hello.height), mapping)
        } else {
            mapping
        };
        if resizes {
            log::info!(
                "drawing at {}x{}, up to {}x{} as rox resizes the target",
                size.0,
                size.1,
                mapping.0,
                mapping.1
            );
        }

        // The settings come in hello, so the first frame is already right.
        if let Some(values) = &hello.settings {
            chosen.take(values);
        }
        let settings = chosen.now();
        log::info!("{}", settings.describe());

        let host = host_from_env().unwrap_or(hello.host);
        if host == Host::Backdrop {
            log::info!(
                "drawing the backdrop: calmer, dimmer and softer, no sparks, depth of field no stronger than soft, and Auto changing scene more gently"
            );
        }

        let mut ember = Ember {
            gpu: gpu.clone(),
            writer,
            lent: None,
            covers: None,
            spectrum: None,
            theme: Theme::new(settings.colours),
            fields: Fields::new(gpu),
            sim: Sim::new(gpu),
            render: Render::new(gpu, size.0, size.1),
            camera: Camera::new(size.0 as f32 / size.1 as f32),
            hand: Hand::default(),
            auto: Auto::new(settings.mode),
            position: 0.0,
            covered: false,
            chosen,
            settings,
            size,
            mapping,
            resizes,
            unasked: false,
            host,
            freeze: freeze_at(),
            n: 0,
            tally: Tally::new(),
            fired: (0, 0),
            wire,
        };
        let calm = ember.calm();
        ember.render.set_calm(calm);
        ember.camera.set_calm(calm);
        ember.auto.set_calm(calm);
        ember.sim.set_calm(calm);
        ember.set_mode(ember.scene());
        ember.steer();
        ember
    }

    /// Whether the scene calms itself: as the backdrop, under text.
    fn calm(&self) -> bool {
        self.host == Host::Backdrop
    }

    /// Puts the settings that need no rebuilding onto the scene, as a
    /// backdrop has them: no sparks, a softer pulse through the gas, and
    /// depth of field no stronger than Soft. Off there drew Circuit's fine
    /// lines sharper under text than a panel does, so it keeps the blur,
    /// which reads as soft light behind words.
    fn steer(&mut self) {
        let calm = self.calm();
        self.camera.set_drift(self.settings.drift);
        let depth = self.settings.depth.strength();
        self.render.set_depth(if calm {
            depth.min(DepthOfField::Soft.strength())
        } else {
            depth
        });
        self.settings.steer(&mut self.sim, &mut self.theme);
        self.wire.set_sensitivity(self.settings.sensitivity());
        if calm {
            self.sim.set_sparks(0.0);
            self.sim.set_beat(self.settings.beat() * CALM_BEAT);
        }
    }

    /// How hard the music moves the scene: Calm to Wild, and less as a
    /// backdrop.
    fn response(&self) -> f32 {
        let calm = if self.calm() { CALM_RESPONSE } else { 1.0 };
        self.settings.response() * calm
    }

    #[cfg(all(unix, not(target_vendor = "apple")))]
    fn lend(&mut self, lent: Lent) {
        self.render.lend(&lent.view);
        self.lent = Some(lent);
    }

    #[cfg(not(all(unix, not(target_vendor = "apple"))))]
    fn lend(&mut self, lent: Lent) {
        match lent {}
    }

    /// Puts every part of the scene in `mode`: the spectrum's slices, the
    /// simulation, the draw, the camera and the own colours. Nothing is
    /// rebuilt and the gas carries over: the camera glides to its new view
    /// and the colours ease over a second.
    fn set_mode(&mut self, mode: Mode) {
        self.wire.set_jets(mode.jets());
        self.sim.set_mode(mode);
        self.render.set_mode(mode);
        self.camera.set_view(mode.view());
        self.theme.set_mode(mode);
    }

    /// The scene drawn: Auto's while the setting is Auto, else the one
    /// picked.
    fn scene(&self) -> Mode {
        if self.settings.auto {
            self.auto.scene()
        } else {
            self.settings.mode
        }
    }

    /// Takes a set of settings from rox and moves the scene to what they
    /// now say, from this step on.
    fn take_settings(&mut self, values: &roxr_ember::wire::Values) {
        self.chosen.take(values);
        let now = self.chosen.now();
        let showing = self.scene();
        let was = std::mem::replace(&mut self.settings, now);
        if now == was {
            return;
        }

        // Auto picked while a scene shows takes up from that scene; a scene
        // picked holds it.
        if now.auto && !was.auto {
            self.auto.show(showing);
        }
        if self.scene() != showing {
            self.set_mode(self.scene());
        }
        if now.colours != was.colours {
            self.theme.set_colours(now.colours);
        }
        self.steer();
        log::info!("now {}", now.describe());
    }

    /// Draws at `size` from the next frame on, held to the mapping. The
    /// simulation, the camera's motion and the colours carry on untouched:
    /// only the draw's images are made again, and the camera's aspect
    /// follows the new shape.
    fn resize(&mut self, size: Size) {
        if !self.resizes {
            if !self.unasked {
                log::info!("rox sent a size without saying the mapping's, so it's left alone");
                self.unasked = true;
            }
            return;
        }

        let size = held_to((size.width, size.height), self.mapping);
        if size == self.size {
            return;
        }

        let start = Instant::now();
        self.render.resize(size.0, size.1);
        self.camera.set_aspect(size.0 as f32 / size.1 as f32);
        self.size = size;
        log::info!(
            "drawing at {}x{} from frame {}, its images made in {:.2} ms",
            size.0,
            size.1,
            self.n,
            start.elapsed().as_secs_f64() * 1e3
        );
    }

    /// One step and its frame: rox's lines since the last, the simulation,
    /// the draw into the texture or the slot, and the line that announces it.
    fn frame(&mut self) -> Result<String, String> {
        let dt = 1.0 / RATE as f32;

        // A new size and new settings first, so this frame is drawn with
        // them.
        if let Some(size) = self.wire.size() {
            self.resize(size);
        }
        if let Some(values) = self.wire.settings() {
            self.take_settings(&values);
        }

        // The theme's lines, then whatever the cover thread finished. A
        // cover line after the first is a new track.
        let themes = self.wire.themes();
        let mut new_track = false;
        if themes.cover.is_some() {
            new_track = self.covered;
            self.covered = true;
        }
        if let Some(palette) = themes.palette {
            self.theme.palette(palette);
        }
        if let Some(covers) = &mut self.covers {
            if let Some(seq) = themes.cover
                && let Some(hues) = covers.line(seq)
            {
                self.theme.cover(hues);
            }
            if let Some(hues) = covers.poll() {
                self.theme.cover(hues);
            }
            self.auto.seed(covers.fingerprint());
        }
        let look = self.theme.step(dt);
        self.render.set_look(&look);
        self.sim.set_look(&look);

        // The spectrum once a step, on its own clock: a step between two of
        // rox's writes holds the last one.
        if let Some(spectrum) = &mut self.spectrum {
            let (snapshot, age) = spectrum.step();
            self.wire.spectrum(snapshot, age);
        }

        // Frozen, the scene stops where it is and every frame is the same,
        // so the two ways of publishing can be compared pixel for pixel.
        // The log's ranges are rox's signals as they came; the scene takes
        // them as Calm to Wild shapes them.
        let heard = self.wire.take(dt);
        let drive = heard.shaped(self.response());

        // The position jumping back to a track's first seconds is a new
        // track too, for a rox that lends no cover.
        let playing = drive.playing.unwrap_or(drive.level > 0.01);
        if playing && drive.time + 2.0 < self.position && drive.time < 3.0 {
            new_track = true;
        }
        if playing {
            self.position = drive.time;
        }
        if self.settings.auto && self.freeze.is_none_or(|at| self.n < at) {
            let music = auto::Heard {
                playing,
                hearing: drive.heard,
                track: new_track,
            };
            if let Some(scene) = self.auto.step(&music, dt) {
                log::info!(
                    "auto: {} at {:.1} s into the track, now {}",
                    match self.auto.cause() {
                        Some(auto::Cause::Drop) => "a drop",
                        Some(auto::Cause::Shift) => "a new section",
                        Some(auto::Cause::Track) => "a new track",
                        _ => "long enough on one scene",
                    },
                    drive.time,
                    scene.name()
                );
                self.set_mode(scene);
            }
        }
        let frozen = self.freeze.is_some_and(|at| self.n >= at);
        self.render.hold(frozen);
        if !frozen {
            self.camera.update(&drive, dt);
            self.sim.touch(self.hand.update(&drive, &self.camera, dt));
            self.sim.step(&mut self.fields, &drive, dt);
            self.render.follow(&self.sim);
            if let Some(focus) = self.sim.focus() {
                self.camera.follow(focus.centre);
            }
        }

        // The texture while it works. A frame that fails on it falls back to
        // the slots for the rest of the session, this frame included.
        let (n, (width, height)) = (self.n, self.size);
        let mut line = None;
        if let Some(on) = &self.lent {
            match draw_lent(
                &self.gpu,
                on,
                &mut self.render,
                &self.fields,
                &drive,
                &self.camera,
            ) {
                Ok(cost) => line = Some((announce_texture(n, self.size, self.resizes), cost)),
                Err(why) => {
                    log::info!("{why}, drawing into the shared memory slots from now on");
                    self.lent = None;
                }
            }
        }
        let (line, cost) = match line {
            Some(line) => line,
            None => {
                let pixels = self.render.draw(&self.fields, &drive, &self.camera);
                let (slot, cost) = roxr_ember::readback::publish(
                    &self.gpu,
                    pixels,
                    (width, height),
                    &mut self.writer,
                    n,
                )?;
                (roxr_ember::frames::announce(n, slot), cost)
            }
        };

        // The publish waited for the GPU, so these maps don't stall.
        if n.is_multiple_of(SAMPLE) {
            self.tally.sample(
                self.sim.timings().map(|(_, total)| total),
                self.render.timings(),
            );
        }

        self.n += 1;
        let fired = (self.sim.fired(), self.sim.high_fired());
        if self.tally.due() {
            self.tally.pointers = self.wire.pointers().describe();
        }
        self.tally.add(
            cost,
            &heard,
            (fired.0 - self.fired.0, fired.1 - self.fired.1),
            self.wire.beats(),
            (self.lent.is_some(), self.size),
            self.spectrum.as_mut(),
        );
        self.fired = fired;
        Ok(line)
    }
}

/// The line for frame `n` drawn into rox's texture: with its size for a
/// session that resizes, since rox can't read one off GPU memory, and plain
/// for an older rox, whose texture is the one size.
fn announce_texture(n: u64, (width, height): (u32, u32), resizes: bool) -> String {
    if resizes {
        roxr_ember::frames::announce_texture_sized(n, width, height)
    } else {
        roxr_ember::frames::announce_texture(n)
    }
}

/// `EMBER_HOST`'s value, for trying a host on a rox that doesn't say one yet:
/// set, it wins over hello's `host`, and the log says so once. A value
/// that isn't a host is said and left alone.
fn host_from_env() -> Option<Host> {
    let value = std::env::var("EMBER_HOST").ok()?;
    match Host::from_name(&value) {
        Some(host) => {
            log::info!("EMBER_HOST is set, so this draws for a {}", host.name());
            Some(host)
        }
        None => {
            log::info!("EMBER_HOST is {value}, which isn't a host, so it's left alone");
            None
        }
    }
}

/// A size rox told, held inside the mapping and at least a pixel each way.
fn held_to((width, height): (u32, u32), (most_w, most_h): (u32, u32)) -> (u32, u32) {
    (width.clamp(1, most_w), height.clamp(1, most_h))
}

/// The spectrum rox lent, mapped and checked, or None with one line in the
/// log saying why the jets follow the pool's three bands instead: an older
/// rox, a manifest without the grant, `EMBER_NO_SPECTRUM=1`, or a block that
/// doesn't check out.
fn open_spectrum(hello: &Hello, mode: Mode) -> Option<Spectrum> {
    let fallback = |why: &str| {
        log::info!("{why}, so the jets follow the pool's three bands");
        None
    };

    if spectrum_refused(std::env::var_os("EMBER_NO_SPECTRUM")) {
        return fallback("EMBER_NO_SPECTRUM is set");
    }
    let Some(lent) = hello.spectrum else {
        return fallback("rox lent no spectrum");
    };

    // hello names the fd. The environment names it too, for a hello that
    // somehow didn't.
    let fd = lent.fd.or_else(|| {
        std::env::var("ROX_SPECTRUM_FD")
            .ok()
            .and_then(|fd| fd.parse().ok())
    });
    match spectrum::Mapping::open(fd, lent.handle) {
        Ok(mapping) => {
            let slices: Vec<String> = roxr_ember::slices::slices(mode.jets())
                .iter()
                .map(|s| format!("{:.0}-{:.0}", s.low_hz, s.high_hz))
                .collect();
            log::info!(
                "reading rox's spectrum, {} log bins at up to {} writes a second, the jets hearing {} Hz",
                spectrum::LOG_BINS,
                lent.rate,
                slices.join(", ")
            );
            Some(Spectrum::new(mapping))
        }
        Err(why) => fallback(&why),
    }
}

/// Whether `EMBER_NO_SPECTRUM`'s value leaves the spectrum alone, for
/// comparing the jets on the three bands with the same session's spectrum.
fn spectrum_refused(value: Option<std::ffi::OsString>) -> bool {
    value.is_some_and(|value| value == "1")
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
    /// Lowest and highest low, mid, high, level and how far the scene opened.
    ranges: [(f32, f32); 5],
    /// Lowest and highest of each jet's energy, with the spectrum.
    jets: Option<(usize, [(f32, f32); MAX_JETS])>,
    /// Flares the sim fired, on the low jets and on the high ones.
    bursts: (u64, u64),
    /// Beats of Ember's own when the span started and now, low and high.
    beats: (Option<(u64, u64)>, (u64, u64)),
    /// Whether the last frame went into the GPU texture, and its size.
    lent: bool,
    size: (u32, u32),
    /// What the pointer sent over the span, said with the line.
    pointers: Option<String>,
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
            ranges: [(1.0, 0.0); 5],
            jets: None,
            bursts: (0, 0),
            beats: (None, (0, 0)),
            lent: false,
            size: (0, 0),
            pointers: None,
        }
    }

    /// Whether the next [`Tally::add`] writes the line.
    fn due(&self) -> bool {
        self.since.elapsed() >= REPORT
    }

    fn sample(&mut self, sim: Option<f64>, draw: Option<(f64, f64)>) {
        if let (Some(sim), Some((draw, particles))) = (sim, draw) {
            self.sim += sim;
            self.draw += draw;
            self.particles += particles;
            self.sampled += 1;
        }
    }

    fn add(
        &mut self,
        cost: Cost,
        drive: &Drive,
        bursts: (u64, u64),
        beats: (u64, u64),
        (lent, size): (bool, (u32, u32)),
        spectrum: Option<&mut Spectrum>,
    ) {
        self.frames += 1;
        self.beats = (self.beats.0.or(Some(beats)), beats);
        self.lent = lent;
        self.size = size;
        self.cost.gpu += cost.gpu;
        self.cost.copy += cost.copy;
        for (range, value) in
            self.ranges
                .iter_mut()
                .zip([drive.low, drive.mid, drive.high, drive.level, drive.open])
        {
            *range = (range.0.min(value), range.1.max(value));
        }
        if let Some(jets) = &drive.jets {
            let (count, ranges) = self
                .jets
                .get_or_insert((jets.count, [(1.0, 0.0); MAX_JETS]));
            *count = jets.count;
            for (range, &value) in ranges.iter_mut().zip(&jets.energy[..jets.count]) {
                *range = (range.0.min(value), range.1.max(value));
            }
        }
        self.bursts.0 += bursts.0;
        self.bursts.1 += bursts.1;

        let spent = self.since.elapsed();
        if spent < REPORT {
            return;
        }

        let ms = |d: Duration| d.as_secs_f64() * 1e3 / f64::from(self.frames);
        let gpu = |sum: f64| sum / f64::from(self.sampled.max(1));
        let range = |(low, high): (f32, f32)| format!("{:.2}-{:.2}", low.min(high), high);
        let since = self.beats.0.unwrap_or(self.beats.1);
        let beats = (self.beats.1.0 - since.0, self.beats.1.1 - since.1);

        // The spectrum's reads over the span: fresh writes a second, how old
        // a write was when read, and each jet's range.
        let heard = match (spectrum, &self.jets) {
            (Some(spectrum), Some((count, ranges))) => {
                let fresh = spectrum.fresh.max(1) as f64;
                let line = format!(
                    ", spectrum {:.1} writes a second, {:.1} ms old when read, {} torn, jets {}",
                    spectrum.fresh as f64 / spent.as_secs_f64(),
                    spectrum.age / fresh * 1e3,
                    spectrum.torn,
                    ranges[..*count]
                        .iter()
                        .map(|r| range(*r))
                        .collect::<Vec<_>>()
                        .join(" ")
                );
                spectrum.reset_counts();
                line
            }
            (Some(spectrum), None) => {
                spectrum.reset_counts();
                String::new()
            }
            _ => String::new(),
        };
        let pointers = self
            .pointers
            .as_ref()
            .map_or(String::new(), |p| format!(", pointer {p}"));

        log::info!(
            "{} frames in {:.1} s ({:.1} a second) {} at {}x{}, sim {:.2} ms, draw {:.2} ms (particles {:.2}), gpu wait {:.2} ms, readback {:.2} ms, low {} mid {} high {} level {} open {}, flares {} ({} on Ember's beat), high flares {} ({} on the kit){heard}{pointers}",
            self.frames,
            spent.as_secs_f64(),
            f64::from(self.frames) / spent.as_secs_f64(),
            if self.lent {
                "into the texture"
            } else {
                "into the slots"
            },
            self.size.0,
            self.size.1,
            gpu(self.sim),
            gpu(self.draw),
            gpu(self.particles),
            ms(self.cost.gpu),
            ms(self.cost.copy),
            range(self.ranges[0]),
            range(self.ranges[1]),
            range(self.ranges[2]),
            range(self.ranges[3]),
            range(self.ranges[4]),
            self.bursts.0,
            beats.0,
            self.bursts.1,
            beats.1,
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

#[cfg(test)]
mod tests {
    use super::*;
    use roxr_ember::wire::SpectrumHello;

    #[test]
    fn with_no_spectrum_lent_the_jets_fall_back_to_the_bands() {
        // An older rox, or a manifest without the grant: hello has no key.
        assert!(open_spectrum(&Hello::default(), Mode::Jets).is_none());

        // A key naming no block that maps.
        let hello = Hello {
            spectrum: Some(SpectrumHello {
                fd: Some(-1),
                ..SpectrumHello::default()
            }),
            ..Hello::default()
        };
        assert!(open_spectrum(&hello, Mode::Jets).is_none());
    }

    #[test]
    fn only_a_1_refuses_the_spectrum() {
        assert!(spectrum_refused(Some("1".into())));
        assert!(!spectrum_refused(Some("0".into())));
        assert!(!spectrum_refused(None));
    }

    use std::hash::{Hash, Hasher};
    use std::sync::Mutex;

    use roxr_ember::sim::{read_particles, read_volume};
    use roxr_ember::theme::Colours;

    /// Each scene holds the whole grid and four million particles, so the
    /// tests that make one take turns on the GPU.
    static GPU: Mutex<()> = Mutex::new(());

    /// A frame block made the way rox makes one, in a memfd this test
    /// keeps, and a read-only view of it to check what a frame wrote.
    struct Block {
        fd: i32,
        view: *const u8,
        layout: Layout,
    }

    impl Block {
        fn new(width: u32, height: u32) -> Block {
            let layout = Layout { width, height };

            // SAFETY: a new anonymous file, sized and mapped once here and
            // unmapped and closed in Drop.
            unsafe {
                let fd = libc::memfd_create(c"ember-test-frames".as_ptr(), 0);
                assert!(fd >= 0, "memfd_create");
                assert_eq!(libc::ftruncate(fd, layout.block_bytes() as i64), 0);
                let view = libc::mmap(
                    std::ptr::null_mut(),
                    layout.block_bytes(),
                    libc::PROT_READ | libc::PROT_WRITE,
                    libc::MAP_SHARED,
                    fd,
                    0,
                );
                assert_ne!(view, libc::MAP_FAILED);

                let header = std::slice::from_raw_parts_mut(view.cast::<u8>(), 32);
                header[0..4].copy_from_slice(&roxr_ember::frames::MAGIC);
                header[4..8].copy_from_slice(&roxr_ember::frames::VERSION.to_le_bytes());
                header[8..12].copy_from_slice(&width.to_le_bytes());
                header[12..16].copy_from_slice(&height.to_le_bytes());
                header[16..20].copy_from_slice(&(width * 4).to_le_bytes());
                header[20..24].copy_from_slice(&roxr_ember::frames::SLOTS.to_le_bytes());
                header[24..32].copy_from_slice(&(layout.slot_bytes() as u64).to_le_bytes());

                Block {
                    fd,
                    view: view.cast(),
                    layout,
                }
            }
        }

        fn writer(&self) -> Writer {
            Writer::open_fd(self.fd, self.layout).expect("the block maps")
        }

        /// The counter and the size words of `slot`.
        fn slot(&self, slot: u32) -> (u64, u32, u32) {
            let at = 4096 + slot as usize * self.layout.slot_bytes();
            // SAFETY: inside the block, at the slot header's offsets.
            unsafe {
                let base = self.view.add(at);
                (
                    base.cast::<u64>().read_volatile(),
                    base.add(16).cast::<u32>().read_volatile(),
                    base.add(20).cast::<u32>().read_volatile(),
                )
            }
        }
    }

    impl Drop for Block {
        fn drop(&mut self) {
            // SAFETY: the mapping and the fd `new` made.
            unsafe {
                libc::munmap(self.view.cast_mut().cast(), self.layout.block_bytes());
                libc::close(self.fd);
            }
        }
    }

    /// A scene on the slots, as rox starts one with `hello`. The wire reads
    /// nothing: the test hands it lines.
    fn ember(gpu: &Gpu, block: &Block, hello: &Hello) -> Ember {
        let wire = Wire::reading(std::io::Cursor::new(Vec::new()));
        Ember::new(gpu, wire, hello, block.writer(), Chosen::default())
    }

    /// The simulation's whole state on the GPU, hashed: the gas, its
    /// velocity and every particle. The jets have to have put gas in the
    /// grid, or two empty grids would match whatever a resize did.
    fn checksum(gpu: &Gpu, ember: &Ember) -> u64 {
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        let mut gas = 0;
        for volume in [ember.fields.smoke.read(), ember.fields.velocity.read()] {
            for texel in read_volume(gpu, volume) {
                gas += usize::from(texel[0] > 1e-3);
                texel.map(f32::to_bits).hash(&mut hash);
            }
        }
        assert!(gas > 1000, "only {gas} cells hold anything");
        for particle in read_particles(gpu, &ember.fields) {
            particle
                .position
                .to_array()
                .map(f32::to_bits)
                .hash(&mut hash);
            particle
                .velocity
                .to_array()
                .map(f32::to_bits)
                .hash(&mut hash);
            particle.energy.to_bits().hash(&mut hash);
        }
        hash.finish()
    }

    fn resizing_hello(width: u32, height: u32, frames: (u32, u32)) -> Hello {
        Hello {
            width,
            height,
            frames: Some(Size {
                width: frames.0,
                height: frames.1,
            }),
            ..Hello::default()
        }
    }

    #[test]
    fn a_size_line_moves_the_next_frame_and_leaves_the_simulation_alone() {
        let _turn = GPU.lock().unwrap_or_else(|e| e.into_inner());
        let (gpu, _) = Gpu::new().expect("this test needs a GPU");
        let block = Block::new(640, 360);
        let hello = resizing_hello(320, 180, (640, 360));

        // The same thirty steps twice, one with a size line after the
        // tenth frame. Nothing plays, so the steps are the same each run.
        let mut sums = Vec::new();
        for resize in [false, true] {
            let mut ember = ember(&gpu, &block, &hello);
            for n in 0..30u64 {
                if resize && n == 10 {
                    ember.wire.line(br#"{"size":{"width":480,"height":272}}"#);
                }

                let line = ember.frame().expect("a frame");
                let slot = (n % 2) as u32;
                assert_eq!(line, format!("f {n} {slot}\n"));

                let (seq, width, height) = block.slot(slot);
                assert_eq!(seq, 2 * n + 2);
                let want = if resize && n >= 10 {
                    (480, 272)
                } else {
                    (320, 180)
                };
                assert_eq!((width, height), want, "frame {n}");
            }

            assert_eq!(ember.render.size(), ember.size);
            assert!((ember.camera.aspect - ember.size.0 as f32 / ember.size.1 as f32).abs() < 1e-6);
            sums.push(checksum(&gpu, &ember));
        }

        assert_eq!(sums[0], sums[1], "the resize moved the simulation");
    }

    #[test]
    fn a_size_past_the_mapping_is_held_to_it() {
        assert_eq!(held_to((4000, 100), (1920, 1080)), (1920, 100));
        assert_eq!(held_to((0, 0), (1920, 1080)), (1, 1));
    }

    #[test]
    fn a_texture_frame_names_its_size_when_rox_resizes() {
        assert_eq!(announce_texture(7, (480, 272), true), "t 7 480 272\n");
        assert_eq!(announce_texture(7, (640, 360), false), "t 7\n");
    }

    #[test]
    fn settings_from_hello_and_from_a_line_reach_the_scene() {
        let _turn = GPU.lock().unwrap_or_else(|e| e.into_inner());
        let (gpu, _) = Gpu::new().expect("this test needs a GPU");
        let block = Block::new(160, 96);

        let mut hello = resizing_hello(160, 96, (160, 96));
        hello.settings = serde_json::from_str(
            r#"{"mode":"ink","colours":"own","wild":50.0,"camera_drift":true}"#,
        )
        .ok();
        let mut ember = ember(&gpu, &block, &hello);

        // hello's, before the first frame.
        assert_eq!(ember.sim.mode(), Mode::Ink);
        assert_eq!(ember.camera.view(), Mode::Ink.view());
        assert_eq!(ember.settings.colours, Colours::Own);
        ember.frame().expect("a frame");

        // A line with the whole set, and a key Ember doesn't declare.
        ember.wire.line(
            br#"{"settings":{"mode":"row","colours":"palette","wild":90.0,"camera_drift":false,"sparkle":1}}"#,
        );
        ember.frame().expect("a frame");
        assert_eq!(ember.sim.mode(), Mode::Row);
        assert_eq!(ember.camera.view(), Mode::Row.view());
        assert_eq!(ember.settings.colours, Colours::Palette);
        assert_eq!((ember.settings.wild, ember.settings.drift), (90.0, false));

        // A value Ember can't take leaves the setting as it was.
        ember
            .wire
            .line(br#"{"settings":{"mode":"plaid","colours":"own"}}"#);
        ember.frame().expect("a frame");
        assert_eq!(ember.sim.mode(), Mode::Row);
        assert_eq!(ember.settings.colours, Colours::Own);
    }

    #[test]
    fn auto_takes_up_from_the_scene_shown_and_a_scene_picked_holds() {
        let _turn = GPU.lock().unwrap_or_else(|e| e.into_inner());
        let (gpu, _) = Gpu::new().expect("this test needs a GPU");
        let block = Block::new(160, 96);

        // Auto from hello starts on Jets, the scene it was last pinned to.
        let mut hello = resizing_hello(160, 96, (160, 96));
        hello.settings = serde_json::from_str(r#"{"mode":"auto"}"#).ok();
        let mut ember = ember(&gpu, &block, &hello);
        assert!(ember.settings.auto);
        assert_eq!(ember.sim.mode(), Mode::Jets);
        ember.frame().expect("a frame");

        // A scene picked holds it, and Auto picked again takes up from it
        // rather than jumping.
        ember.wire.line(br#"{"settings":{"mode":"nebula"}}"#);
        ember.frame().expect("a frame");
        assert_eq!(
            (ember.settings.auto, ember.sim.mode()),
            (false, Mode::Nebula)
        );
        ember.wire.line(br#"{"settings":{"mode":"auto"}}"#);
        ember.frame().expect("a frame");
        assert_eq!(
            (ember.settings.auto, ember.sim.mode()),
            (true, Mode::Nebula)
        );
        assert_eq!(ember.camera.view(), Mode::Nebula.view());

        // With nothing playing, a minute of frames changes nothing.
        for _ in 0..60 * 60 {
            ember.frame().expect("a frame");
        }
        assert_eq!(ember.sim.mode(), Mode::Nebula);
    }

    #[test]
    fn a_backdrop_calms_itself_and_a_panel_draws_as_it_always_did() {
        let _turn = GPU.lock().unwrap_or_else(|e| e.into_inner());
        let (gpu, _) = Gpu::new().expect("this test needs a GPU");
        let block = Block::new(160, 96);

        let mut hello = resizing_hello(160, 96, (160, 96));
        let panel = ember(&gpu, &block, &hello);
        assert_eq!(panel.host, Host::Panel);
        assert!(!panel.calm());
        assert_eq!(panel.response(), panel.settings.response());

        hello.host = Host::Backdrop;
        let mut backdrop = ember(&gpu, &block, &hello);
        assert!(backdrop.calm());
        assert_eq!(
            backdrop.response(),
            backdrop.settings.response() * CALM_RESPONSE
        );

        // Settings still reach it, and the calm holds through them.
        backdrop
            .wire
            .line(br#"{"settings":{"mode":"ribbons","wild":100}}"#);
        backdrop.frame().expect("a frame");
        assert_eq!(backdrop.sim.mode(), Mode::Ribbons);
        assert_eq!(
            backdrop.response(),
            backdrop.settings.response() * CALM_RESPONSE
        );
    }

    #[test]
    fn an_older_roxs_hello_draws_at_the_one_size() {
        let _turn = GPU.lock().unwrap_or_else(|e| e.into_inner());
        let (gpu, _) = Gpu::new().expect("this test needs a GPU");
        let block = Block::new(128, 64);

        // No frames and no settings: the mapping is hello's size, the
        // defaults hold, and a size line changes nothing.
        let hello: Hello = Hello {
            width: 128,
            height: 64,
            ..Hello::default()
        };
        let mut ember = ember(&gpu, &block, &hello);
        assert!(!ember.resizes);
        assert_eq!(ember.settings, Settings::default());

        ember.wire.line(br#"{"size":{"width":64,"height":32}}"#);
        for n in 0..3u64 {
            assert_eq!(
                ember.frame().expect("a frame"),
                format!("f {n} {}\n", n % 2)
            );
            assert_eq!(block.slot((n % 2) as u32), (2 * n + 2, 128, 64));
        }
        assert_eq!(announce_texture(3, ember.size, ember.resizes), "t 3\n");
    }
}
