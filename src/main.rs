use std::io::Write;
use std::time::{Duration, Instant};

use roxr_ember::auto::{self, Auto};
use roxr_ember::camera::Camera;
use roxr_ember::cover::{Covers, Mapping};
use roxr_ember::drive::Drive;
use roxr_ember::feel::{self, Feel, Tempo};
use roxr_ember::fields::Fields;
use roxr_ember::frames::{Layout, Writer};
use roxr_ember::gpu::Gpu;
use roxr_ember::hand::Hand;
use roxr_ember::keep::{self, Kept};
use roxr_ember::mode::MAX_JETS;
use roxr_ember::mode::Mode;
use roxr_ember::readback::Cost;
use roxr_ember::render::Render;
use roxr_ember::settings::{self, Chosen, DepthOfField, Settings};
use roxr_ember::sim::{Sim, Tuning};
use roxr_ember::spectrum::{self, Spectrum};
use roxr_ember::theme::Theme;
use roxr_ember::wire::{Flow, Hello, Host, Size, Wire};

#[cfg(all(unix, not(target_vendor = "apple")))]
use roxr_ember::shared_texture::Lent;

#[cfg(windows)]
use roxr_ember::d3d_texture::Lent;

#[cfg(not(any(windows, all(unix, not(target_vendor = "apple")))))]
enum Lent {}

#[cfg(not(any(windows, all(unix, not(target_vendor = "apple")))))]
impl Lent {
    fn acquire(&self, _: &Gpu) -> Result<wgpu::CommandBuffer, String> {
        match *self {}
    }

    fn release(&self, _: &Gpu) -> Result<wgpu::CommandBuffer, String> {
        match *self {}
    }
}

const RATE: u32 = 60;

/// Seconds between looks at whether the camera moved, so a drag isn't written every frame.
const KEEP_EVERY: f32 = 1.0;

/// Seconds between writes of the heard tempo. A restart checks the track's position against
/// the clock with more slack than this.
const KEEP_TEMPO_EVERY: f32 = 2.0;

/// Steps of nothing moving before drawing stops, so flashes and focus pulls finish easing first.
const STILL_AFTER: u32 = 90;

const REPORT: Duration = Duration::from_secs(10);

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

    let mapping = (
        env_number("ROX_FRAMES_WIDTH")?,
        env_number("ROX_FRAMES_HEIGHT")?,
    );

    let wire = Wire::stdin();
    let hello = wire.hello(Duration::from_secs(10))?;

    let heard = started.elapsed();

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
    let mut shown = Pace::default();

    loop {
        let (flow, was_paused) = ember.wire.wait(due);
        if flow == Flow::Closed {
            return Ok(());
        }

        let now = Instant::now();
        if was_paused {
            due = now;

            ember.tally = Tally::new();
        }

        let draw = shown.due(now, ember.wire.max_fps(), frame_time);
        let line = ember.frame(draw)?;
        let drew = line.is_some();
        if let Some(line) = line {
            stdout
                .write_all(line.as_bytes())
                .and_then(|_| stdout.flush())
                .map_err(|e| format!("stdout: {e}"))?;
        }

        if drew && ember.n == 1 {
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

/// Which steps are drawn. The simulation always steps at `RATE`, so a limit from rox takes frames
/// away and leaves the motion its speed.
#[derive(Default)]
struct Pace {
    next: Option<Instant>,
}

impl Pace {
    fn due(&mut self, now: Instant, max_fps: Option<f32>, step: Duration) -> bool {
        let Some(limit) = max_fps.filter(|fps| *fps < RATE as f32) else {
            self.next = None;
            return true;
        };

        // Half a step early counts, or a step a hair short of its time would cost a whole one.
        let next = self.next.unwrap_or(now);
        if now + step / 2 < next {
            return false;
        }

        self.next = Some((next + Duration::from_secs_f32(1.0 / limit)).max(now));
        true
    }
}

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
    hand: Hand,
    auto: Auto,
    tempo: Tempo,
    heard_at: Option<Instant>,
    told: Option<f32>,
    octave: bool,
    feel: Feel,
    position: f32,
    covered: bool,

    chosen: Chosen,
    settings: Settings,
    size: (u32, u32),
    mapping: (u32, u32),
    resizes: bool,
    unasked: bool,
    host: Host,
    kept: Option<(std::path::PathBuf, Kept)>,
    since_kept: f32,
    /// The tempo an Ember before this one heard, until the first playing frame takes or drops it.
    remembered: Option<keep::Heard>,
    tempo_path: Option<std::path::PathBuf>,
    since_tempo: f32,
    still: u32,
    /// rox sent something to show since the last frame drawn.
    told_since: bool,
    drawn: Option<(glam::Mat4, roxr_ember::theme::Look)>,

    freeze: Option<u64>,
    n: u64,
    tally: Tally,
    fired: (u64, u64),
}

impl Ember {
    fn new(gpu: &Gpu, wire: Wire, hello: &Hello, writer: Writer, mut chosen: Chosen) -> Ember {
        let Layout { width, height } = writer.layout();
        let mapping = (width, height);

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

        if let Some(values) = &hello.settings {
            chosen.take(values);
        }
        let settings = chosen.now();
        log::info!("{}", settings.describe());

        let cells = settings.detail.cells(gpu.class());
        log::info!("the simulation's grid is {cells} cells a side");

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
            fields: Fields::sized(gpu, cells),
            sim: Sim::sized(gpu, Tuning::default(), Mode::default(), cells),
            render: Render::sized(gpu, size.0, size.1, cells),
            camera: Camera::new(size.0 as f32 / size.1 as f32),
            hand: Hand::default(),
            auto: Auto::new(settings.mode),
            tempo: Tempo::default(),
            heard_at: None,
            told: None,
            octave: false,
            feel: Feel::default(),
            position: 0.0,
            covered: false,
            chosen,
            settings,
            size,
            mapping,
            resizes,
            unasked: false,
            host,
            kept: None,
            since_kept: 0.0,
            remembered: None,
            tempo_path: None,
            since_tempo: 0.0,
            still: 0,
            told_since: false,
            drawn: None,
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
        if let Some(path) = keep::path(host) {
            let kept = keep::load(&path);
            ember.camera.restore(&kept.poses());
            ember.kept = Some((path, kept));
        }
        if let Some(path) = keep::tempo_path(host) {
            ember.remembered = keep::load_tempo(&path);
            ember.tempo_path = Some(path);
        }
        ember.set_mode(ember.scene());
        ember.steer();
        ember
    }

    fn keep_camera(&mut self, dt: f32) {
        self.since_kept += dt;
        if self.since_kept < KEEP_EVERY || self.camera.grabbed() {
            return;
        }
        self.since_kept = 0.0;

        let Some((path, kept)) = &mut self.kept else {
            return;
        };
        let now = Kept::from_poses(&self.camera.poses());
        if now == *kept {
            return;
        }
        if let Err(why) = keep::save(path, &now) {
            log::info!("couldn't keep the camera: {why}");
            self.kept = None;
            return;
        }
        *kept = now;
    }

    fn calm(&self) -> bool {
        self.host == Host::Backdrop
    }

    fn steer(&mut self) {
        let calm = self.calm();
        self.camera.set_drift(self.settings.drift);
        self.camera.set_follows(self.settings.camera_follows);
        let depth = self.settings.depth.strength();
        self.render.set_depth(if calm {
            depth.min(DepthOfField::Soft.strength())
        } else {
            depth
        });
        self.settings.steer(&mut self.sim, &mut self.theme);
        self.wire
            .set_sensitivity(settings::sensitivity(self.wild()));
        if calm {
            self.sim.set_sparks(0.0);
            self.sim.set_beat(self.settings.beat() * CALM_BEAT);
        }
    }

    fn wild(&self) -> f32 {
        self.settings.wild.or(self.feel.wild())
    }

    fn response(&self) -> f32 {
        let calm = if self.calm() { CALM_RESPONSE } else { 1.0 };
        settings::response(self.wild()) * calm
    }

    #[cfg(any(windows, all(unix, not(target_vendor = "apple"))))]
    fn lend(&mut self, lent: Lent) {
        self.render.lend(&lent.view);
        self.lent = Some(lent);
    }

    #[cfg(not(any(windows, all(unix, not(target_vendor = "apple")))))]
    fn lend(&mut self, lent: Lent) {
        match lent {}
    }

    fn set_mode(&mut self, mode: Mode) {
        self.wire.set_jets(mode.jets());
        self.sim.set_mode(mode);
        self.render.set_mode(mode);
        self.camera.set_view(mode.view());
        self.theme.set_mode(mode);
    }

    fn scene(&self) -> Mode {
        if self.settings.auto {
            self.auto.scene()
        } else {
            self.settings.mode
        }
    }

    fn take_settings(&mut self, values: &roxr_ember::wire::Values) {
        self.chosen.take(values);
        let now = self.chosen.now();
        let showing = self.scene();
        let was = std::mem::replace(&mut self.settings, now);
        if now == was {
            return;
        }

        if now.auto && !was.auto {
            self.auto.show(showing);
        }
        if self.scene() != showing {
            self.set_mode(self.scene());
        }
        if now.colours != was.colours {
            self.theme.set_colours(now.colours);
        }
        if now.detail != was.detail {
            log::info!(
                "detail is read at the start, so {} takes hold with the next session",
                now.detail.name()
            );
        }
        self.steer();
        log::info!("now {}", now.describe());
    }

    fn keep_tempo(&mut self, playing: bool, dt: f32) {
        self.since_tempo += dt;
        if self.since_tempo < KEEP_TEMPO_EVERY || !playing {
            return;
        }
        self.since_tempo = 0.0;

        let (Some(path), Some(bpm)) = (&self.tempo_path, self.tempo.bpm()) else {
            return;
        };
        let heard = keep::Heard {
            bpm,
            position: self.position,
            at: keep::now(),
        };
        if let Err(why) = keep::save_tempo(path, &heard) {
            log::info!("couldn't keep the tempo: {why}");
            self.tempo_path = None;
        }
    }

    fn take_tempo(&mut self, told: Option<f32>) {
        match told {
            Some(bpm) => log::info!(
                "tempo: rox says {bpm:.1} for this track, taken in place of Ember's estimate"
            ),
            None => log::info!("tempo: rox has none for this track, so Ember works it out"),
        }
        self.told = told;
    }

    fn bpm(&mut self) -> Option<f32> {
        let heard = self.tempo.bpm();
        let bpm = feel::trusted(self.told, heard);

        let octave = self.told.is_some() && bpm != self.told;
        if octave && !self.octave {
            log::info!(
                "tempo: Ember hears rox's {:.1} at {:.1}, and follows that octave",
                self.told.unwrap_or_default(),
                bpm.unwrap_or_default()
            );
        }
        self.octave = octave;
        bpm
    }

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

    /// The line announcing this step's frame. None for a step that isn't drawn, or when nothing has moved for a while and rox can keep showing the last.
    fn frame(&mut self, draw: bool) -> Result<Option<String>, String> {
        let dt = 1.0 / RATE as f32;
        let mut told = false;

        if let Some(size) = self.wire.size() {
            self.resize(size);
            told = true;
        }
        if let Some(values) = self.wire.settings() {
            self.take_settings(&values);
            told = true;
        }

        let themes = self.wire.themes();
        told |= themes.cover.is_some() || themes.palette.is_some();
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

        if let Some(spectrum) = &mut self.spectrum {
            let (snapshot, age) = spectrum.step();
            self.wire.spectrum(snapshot, age);
        }

        let heard = self.wire.take(dt);
        let playing = heard.playing.unwrap_or(heard.level > 0.01);
        if playing && heard.time + 2.0 < self.position && heard.time < 3.0 {
            new_track = true;
        }
        if playing {
            self.position = heard.time;
        }
        if new_track {
            self.tempo = Tempo::default();
            self.remembered = None;
        }
        // A position of zero is rox not having said where the track is yet.
        if playing
            && heard.time > 0.0
            && let Some(kept) = self.remembered.take()
            && kept.same_track(heard.time, keep::now())
        {
            log::info!(
                "tempo: starting from the {:.1} heard before this start",
                kept.bpm
            );
            self.tempo = Tempo::starting_from(kept.bpm);
        }

        if let Some(told) = self.wire.tempo() {
            self.take_tempo(told);
        }
        // A dropped frame still takes its time: the estimator counts seconds, not calls.
        let since = self.heard_at.replace(Instant::now());
        let real = since.map_or(dt, |at| at.elapsed().as_secs_f32().clamp(dt * 0.5, 0.25));
        self.tempo.hear(&heard.heard, playing, real);
        self.keep_tempo(playing, dt);
        let bpm = self.bpm();
        self.feel
            .step(&heard.heard, self.tempo.flux(), playing, bpm, dt);
        self.wire
            .set_sensitivity(settings::sensitivity(self.wild()));
        let drive = heard.shaped(self.response());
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
            self.camera.set_pace(self.sim.volume());
            self.camera.cue(self.sim.cue());
            self.camera.update(&drive, dt);
            self.sim.watch(self.camera.eye, self.camera.target);
            self.sim.touch(self.hand.update(&drive, &self.camera, dt));
            self.sim.step(&mut self.fields, &drive, dt);
            self.render.follow(&self.sim);
            if let Some(focus) = self.sim.focus() {
                self.camera.follow(focus.centre);
            }
            self.keep_camera(dt);
        }

        self.told_since |= told;
        if !draw {
            return Ok(None);
        }
        let told = std::mem::take(&mut self.told_since);

        let view = self.camera.view_projection();
        let unchanged = self
            .drawn
            .is_some_and(|(was, seen)| seen == look && was.abs_diff_eq(view, 1e-7));
        let still =
            !told && !frozen && unchanged && drive.pointer.is_none() && self.sim.pace() <= 0.0;
        self.still = if still {
            self.still.saturating_add(1)
        } else {
            0
        };
        if self.still > STILL_AFTER {
            return Ok(None);
        }
        self.drawn = Some((view, look));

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
            self.tally.feel = Some(self.feel.describe(bpm));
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
        Ok(Some(line))
    }
}

fn announce_texture(n: u64, (width, height): (u32, u32), resizes: bool) -> String {
    if resizes {
        roxr_ember::frames::announce_texture_sized(n, width, height)
    } else {
        roxr_ember::frames::announce_texture(n)
    }
}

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

fn held_to((width, height): (u32, u32), (most_w, most_h): (u32, u32)) -> (u32, u32) {
    (width.clamp(1, most_w), height.clamp(1, most_h))
}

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

fn spectrum_refused(value: Option<std::ffi::OsString>) -> bool {
    value.is_some_and(|value| value == "1")
}

fn freeze_at() -> Option<u64> {
    let seconds: f64 = std::env::var("EMBER_FREEZE").ok()?.parse().ok()?;
    log::info!("EMBER_FREEZE is set: the scene holds still after {seconds} s");
    Some((seconds.max(0.0) * f64::from(RATE)) as u64)
}

#[cfg(any(windows, all(unix, not(target_vendor = "apple"))))]
fn texture_refused() -> bool {
    std::env::var_os("EMBER_NO_TEXTURE").is_some_and(|value| value == "1")
}

#[cfg(all(unix, not(target_vendor = "apple")))]
fn open(hello: &Hello, width: u32, height: u32) -> Result<(Gpu, String, Option<Lent>), String> {
    let slots = |why: String| -> Result<(Gpu, String, Option<Lent>), String> {
        log::info!("{why}, drawing into the shared memory slots");
        let (gpu, name) = Gpu::new()?;
        Ok((gpu, name, None))
    };

    let Some(texture) = &hello.texture else {
        return slots(match &hello.d3d_texture {
            Some(texture) => format!("the texture's handle is {}", texture.handle_type),
            None => "rox lent no GPU texture".into(),
        });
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

        Err(why) => {
            log::info!("{why}, drawing into the shared memory slots");
            Ok((gpu, name, None))
        }
    }
}

#[cfg(windows)]
fn open(hello: &Hello, width: u32, height: u32) -> Result<(Gpu, String, Option<Lent>), String> {
    let slots = |why: String| -> Result<(Gpu, String, Option<Lent>), String> {
        log::info!("{why}, drawing into the shared memory slots");
        let (gpu, name) = Gpu::new()?;
        Ok((gpu, name, None))
    };

    let Some(texture) = &hello.d3d_texture else {
        return slots(match &hello.texture {
            Some(texture) => format!("the texture's handle is {}", texture.handle_type),
            None => "rox lent no GPU texture".into(),
        });
    };
    if texture_refused() {
        return slots("EMBER_NO_TEXTURE is set".into());
    }

    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::DX12,
        ..wgpu::InstanceDescriptor::new_without_display_handle_from_env()
    });
    let adapter = match roxr_ember::d3d_texture::adapter(&instance, texture) {
        Ok(adapter) => adapter,
        Err(why) => return slots(why),
    };

    let (gpu, name) = Gpu::from_adapter(&adapter)?;
    match roxr_ember::d3d_texture::import(&gpu, texture, width, height) {
        Ok(lent) => {
            log::info!("drawing into rox's GPU texture");
            Ok((gpu, name, Some(lent)))
        }

        Err(why) => {
            log::info!("{why}, drawing into the shared memory slots");
            Ok((gpu, name, None))
        }
    }
}

#[cfg(not(any(windows, all(unix, not(target_vendor = "apple")))))]
fn open(hello: &Hello, _: u32, _: u32) -> Result<(Gpu, String, Option<Lent>), String> {
    if hello.texture.is_some() {
        log::info!("this build can't draw into a GPU texture, drawing into the slots");
    }
    let (gpu, name) = Gpu::new()?;
    Ok((gpu, name, None))
}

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

const SAMPLE: u64 = 30;

struct Tally {
    since: Instant,
    frames: u32,
    cost: Cost,
    sim: f64,
    draw: f64,
    particles: f64,
    sampled: u32,
    ranges: [(f32, f32); 5],
    jets: Option<(usize, [(f32, f32); MAX_JETS])>,
    bursts: (u64, u64),
    beats: (Option<(u64, u64)>, (u64, u64)),
    lent: bool,
    size: (u32, u32),
    pointers: Option<String>,
    feel: Option<String>,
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
            feel: None,
        }
    }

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
        let feel = self
            .feel
            .as_ref()
            .map_or(String::new(), |f| format!(", {f}"));

        log::info!(
            "{} frames in {:.1} s ({:.1} a second) {} at {}x{}, sim {:.2} ms, draw {:.2} ms (particles {:.2}), gpu wait {:.2} ms, readback {:.2} ms, low {} mid {} high {} level {} open {}, flares {} ({} on Ember's beat), high flares {} ({} on the kit){heard}{feel}{pointers}",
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

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use roxr_ember::wire::SpectrumHello;

    /// How many of two seconds of steps a limit draws.
    fn drawn(max_fps: Option<f32>) -> usize {
        let step = Duration::from_secs(1) / RATE;
        let start = Instant::now();
        let mut pace = Pace::default();

        (0..2 * RATE)
            .filter(|n| pace.due(start + step * *n, max_fps, step))
            .count()
    }

    #[test]
    fn a_limit_draws_that_many_of_the_steps() {
        assert_eq!(drawn(None), 120);
        assert_eq!(drawn(Some(60.0)), 120);
        assert_eq!(drawn(Some(144.0)), 120);
        assert_eq!(drawn(Some(30.0)), 60);
        assert_eq!(drawn(Some(15.0)), 30);
        assert!((89..=91).contains(&drawn(Some(45.0))));
    }

    #[test]
    fn with_no_spectrum_lent_the_jets_fall_back_to_the_bands() {
        assert!(open_spectrum(&Hello::default(), Mode::Jets).is_none());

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

    static GPU: Mutex<()> = Mutex::new(());

    #[cfg(not(target_vendor = "apple"))]
    unsafe fn anonymous() -> i32 {
        unsafe { libc::memfd_create(c"ember-test-frames".as_ptr(), 0) }
    }

    // macOS has no memfd, so this is what rox does there: a shared memory object, unlinked once open.
    #[cfg(target_vendor = "apple")]
    unsafe fn anonymous() -> i32 {
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let name = std::ffi::CString::new(format!("/ember-test-{}-{n}", std::process::id()))
            .expect("a name with no NUL");

        unsafe {
            let fd = libc::shm_open(
                name.as_ptr(),
                libc::O_RDWR | libc::O_CREAT | libc::O_EXCL,
                0o600,
            );
            libc::shm_unlink(name.as_ptr());
            fd
        }
    }

    struct Block {
        fd: i32,
        view: *const u8,
        layout: Layout,
    }

    impl Block {
        fn new(width: u32, height: u32) -> Block {
            let layout = Layout { width, height };

            // SAFETY: a new anonymous file, mapped once here, unmapped and closed in Drop.
            unsafe {
                let fd = anonymous();
                assert!(fd >= 0, "no anonymous shared memory");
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

    fn ember(gpu: &Gpu, block: &Block, hello: &Hello) -> Ember {
        let wire = Wire::reading(std::io::Cursor::new(Vec::new()));
        Ember::new(gpu, wire, hello, block.writer(), Chosen::default())
    }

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

        let mut sums = Vec::new();
        for resize in [false, true] {
            let mut ember = ember(&gpu, &block, &hello);
            for n in 0..30u64 {
                if resize && n == 10 {
                    ember.wire.line(br#"{"size":{"width":480,"height":272}}"#);
                }

                let line = ember.frame(true).expect("a frame");
                let slot = (n % 2) as u32;
                assert_eq!(line, Some(format!("f {n} {slot}\n")));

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

        assert_eq!(ember.sim.mode(), Mode::Ink);
        assert_eq!(ember.camera.view(), Mode::Ink.view());
        assert_eq!(ember.settings.colours, Colours::Own);
        ember.frame(true).expect("a frame");

        ember.wire.line(
            br#"{"settings":{"mode":"row","colours":"palette","wild":90.0,"camera_drift":false,"sparkle":1}}"#,
        );
        ember.frame(true).expect("a frame");
        assert_eq!(ember.sim.mode(), Mode::Row);
        assert_eq!(ember.camera.view(), Mode::Row.view());
        assert_eq!(ember.settings.colours, Colours::Palette);
        assert_eq!(
            (ember.settings.wild, ember.settings.drift),
            (settings::Wild::Pinned(90.0), false)
        );
        assert_eq!(ember.wild(), 90.0);

        ember
            .wire
            .line(br#"{"settings":{"mode":"plaid","colours":"own"}}"#);
        ember.frame(true).expect("a frame");
        assert_eq!(ember.sim.mode(), Mode::Row);
        assert_eq!(ember.settings.colours, Colours::Own);
    }

    #[test]
    fn auto_takes_up_from_the_scene_shown_and_a_scene_picked_holds() {
        let _turn = GPU.lock().unwrap_or_else(|e| e.into_inner());
        let (gpu, _) = Gpu::new().expect("this test needs a GPU");
        let block = Block::new(160, 96);

        let mut hello = resizing_hello(160, 96, (160, 96));
        hello.settings = serde_json::from_str(r#"{"mode":"auto"}"#).ok();
        let mut ember = ember(&gpu, &block, &hello);
        assert!(ember.settings.auto);
        assert_eq!(ember.sim.mode(), Mode::Jets);
        ember.frame(true).expect("a frame");

        ember.wire.line(br#"{"settings":{"mode":"fission"}}"#);
        ember.frame(true).expect("a frame");
        assert_eq!(
            (ember.settings.auto, ember.sim.mode()),
            (false, Mode::Fission)
        );
        ember.wire.line(br#"{"settings":{"mode":"auto"}}"#);
        ember.frame(true).expect("a frame");
        assert_eq!(
            (ember.settings.auto, ember.sim.mode()),
            (true, Mode::Fission)
        );
        assert_eq!(ember.camera.view(), Mode::Fission.view());

        for _ in 0..60 * 60 {
            ember.frame(true).expect("a frame");
        }
        assert_eq!(ember.sim.mode(), Mode::Fission);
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
        assert_eq!(panel.response(), settings::response(panel.wild()));

        hello.host = Host::Backdrop;
        let mut backdrop = ember(&gpu, &block, &hello);
        assert!(backdrop.calm());
        assert_eq!(
            backdrop.response(),
            settings::response(backdrop.wild()) * CALM_RESPONSE
        );

        backdrop
            .wire
            .line(br#"{"settings":{"mode":"ribbons","wild":100}}"#);
        backdrop.frame(true).expect("a frame");
        assert_eq!(backdrop.sim.mode(), Mode::Ribbons);
        assert_eq!(backdrop.wild(), 100.0);
        assert_eq!(
            backdrop.response(),
            settings::response(backdrop.wild()) * CALM_RESPONSE
        );
    }

    #[test]
    fn an_older_roxs_hello_draws_at_the_one_size() {
        let _turn = GPU.lock().unwrap_or_else(|e| e.into_inner());
        let (gpu, _) = Gpu::new().expect("this test needs a GPU");
        let block = Block::new(128, 64);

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
                ember.frame(true).expect("a frame"),
                Some(format!("f {n} {}\n", n % 2))
            );
            assert_eq!(block.slot((n % 2) as u32), (2 * n + 2, 128, 64));
        }
        assert_eq!(announce_texture(3, ember.size, ember.resizes), "t 3\n");
    }

    #[test]
    fn a_still_scene_stops_drawing_and_a_pointer_starts_it_again() {
        let _turn = GPU.lock().unwrap_or_else(|e| e.into_inner());
        let (gpu, _) = Gpu::new().expect("this test needs a GPU");
        let block = Block::new(160, 96);

        let mut hello = resizing_hello(160, 96, (160, 96));
        hello.settings = serde_json::from_str(r#"{"mode":"row","camera_drift":false}"#).ok();
        let mut ember = ember(&gpu, &block, &hello);

        let mut drawn = 0;
        let mut quiet = 0;
        for _ in 0..600 {
            match ember.frame(true).expect("a frame") {
                Some(_) => drawn += 1,
                None => quiet += 1,
            }
        }
        assert!(drawn > STILL_AFTER as usize, "{drawn} drawn");
        assert!(quiet > 100, "only {quiet} steps went undrawn with no music");

        ember
            .wire
            .line(br#"{"pointer":{"kind":"move","x":0.5,"y":0.5}}"#);
        assert!(ember.frame(true).expect("a frame").is_some());
    }
}
