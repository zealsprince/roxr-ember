//! Ember's scene driven by audio heard here instead of rox's lines. The
//! analyser's five values go through the wire's own [`Mapper`], as one
//! `signals` line a step with the five-signal pool the manifest asks for,
//! so the easing, the beat and the stale-signal rule are the renderer's,
//! not a copy. The analyser's log row goes in as one write of rox's
//! spectrum a step, unless the spectrum is left out. A cover goes through
//! the renderer's own theming.

use roxr_ember::auto::{Auto, Cause, Heard};
use roxr_ember::camera::Camera;
use roxr_ember::drive::Drive;
use roxr_ember::fields::Fields;
use roxr_ember::gpu::Gpu;
use roxr_ember::hand::Hand;
use roxr_ember::mode::Mode;
use roxr_ember::render::Render;
use roxr_ember::settings::{Chosen, Settings};
use roxr_ember::sim::{Sim, Tuning};
use roxr_ember::slices::Reduce;
use roxr_ember::spectrum::Snapshot;
use roxr_ember::theme::{Colours, Hues, Palette, Theme};
use roxr_ember::wire::{Mapper, PoolEntry, Values};

use crate::audio::Track;
use crate::signals::{Analyser, RANGES};

/// rox's renderer and this step on a 60 Hz clock.
pub const DT: f32 = 1.0 / 60.0;

/// The pointer over the scene for one step, as rox's pointer lines would
/// leave the drive: where it is, which buttons are held, and what happened
/// since the last step.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pointer {
    pub at: Option<[f32; 2]>,
    pub orbit: bool,
    pub stir: bool,
    pub poke: bool,
    pub scroll: f32,
    pub reset: bool,
}

impl Pointer {
    /// Puts this pointer on `drive`, in place of the mapper's, which hears
    /// no pointer lines in the preview.
    pub fn onto(&self, drive: &mut Drive) {
        drive.pointer = self.at;
        drive.orbit = self.orbit && self.at.is_some();
        drive.stir = self.stir && self.at.is_some();
        drive.poke = self.at.filter(|_| self.poke);
        drive.scroll = self.scroll;
        drive.reset = self.reset;
    }
}

/// When the music stops, rox sends lines for about a second while the
/// signals settle, then none.
const SETTLE: f32 = 1.0;

/// The manifest's pool: three bands, the level, an onset on the low band.
pub fn pool() -> Vec<PoolEntry> {
    let band = |name: &str, kind: &str, (low, high): (f32, f32)| PoolEntry {
        name: name.to_string(),
        kind: Some(kind.to_string()),
        low: Some(low),
        high: Some(high),
    };

    vec![
        band("band 30-120 Hz", "band", RANGES[0]),
        band("band 250-2000 Hz", "band", RANGES[1]),
        band("band 2000-8000 Hz", "band", RANGES[2]),
        PoolEntry {
            name: "level".into(),
            kind: Some("level".into()),
            ..PoolEntry::default()
        },
        band("onset 30-120 Hz", "onset", RANGES[0]),
    ]
}

/// How the scene looks and fires: the cover's hues, if any, whether
/// Ember's own beat adds to rox's onset, whether it hears the spectrum and
/// how a jet reads its slice, where colours come from, a theme standing in
/// for rox's, the mode, and the other two settings rox would send: Calm to
/// Wild and the camera's drift.
#[derive(Clone, Copy, Debug)]
pub struct Setup {
    pub cover: Option<Hues>,
    /// The cover's pixels as Auto's seed, 0 with no cover.
    pub seed: u64,
    pub beat: bool,
    pub spectrum: bool,
    pub reduce: Reduce,
    pub colours: Colours,
    pub palette: Option<Palette>,
    pub mode: Mode,
    pub wild: f32,
    pub drift: bool,
    /// The rest of the settings rox would send, as the command line left
    /// them.
    pub rest: Settings,
}

impl Setup {
    /// The settings this setup stands for, as rox would send them.
    pub fn settings(&self) -> Settings {
        Settings {
            mode: self.mode,
            colours: self.colours,
            wild: self.wild,
            drift: self.drift,
            ..self.rest
        }
    }
}

/// A mapper as the renderer would make one for `setup`.
pub fn mapper(setup: &Setup) -> Mapper {
    let mut mapper = if setup.beat {
        Mapper::default()
    } else {
        Mapper::without_beat()
    };
    mapper.pool(&pool());
    mapper.set_jets(setup.mode.jets());
    mapper.set_reduce(setup.reduce);
    mapper
}

/// One step of what rox would send: the signals line, with `playing`, and
/// the spectrum's write when it's lent. `seq` counts the writes.
pub fn feed(
    mapper: &mut Mapper,
    analyser: &Analyser,
    values: [f32; 5],
    time: f32,
    playing: bool,
    spectrum: bool,
    seq: &mut u64,
) {
    mapper.signals(values.to_vec(), time);
    mapper.playing(playing);

    if spectrum {
        *seq += 2;
        mapper.spectrum(
            Snapshot {
                seq: *seq,
                playing,
                log: *analyser.row(),
                ..Snapshot::default()
            },
            None,
        );
    }
}

/// `settings` as the object rox's lines carry, every key the manifest
/// declares.
pub fn values(settings: &Settings) -> Values {
    let mut values = Values::new();
    let scene = if settings.auto {
        roxr_ember::settings::AUTO
    } else {
        settings.mode.name()
    };
    values.insert("mode".into(), scene.into());
    values.insert("colours".into(), settings.colours.name().into());
    values.insert("colour_range".into(), settings.range.name().into());
    values.insert("music_clock".into(), f64::from(settings.music_clock).into());
    values.insert(
        "emitter_drift".into(),
        f64::from(settings.emitter_drift).into(),
    );
    values.insert("ground".into(), settings.ground.name().into());
    values.insert("wild".into(), f64::from(settings.wild).into());
    values.insert("trail_colour".into(), settings.trail.name().into());
    values.insert("trail_length".into(), f64::from(settings.trails).into());
    values.insert("pulse".into(), f64::from(settings.pulse).into());
    values.insert("sparks".into(), f64::from(settings.sparks).into());
    values.insert("camera_drift".into(), settings.drift.into());
    values.insert("depth_of_field".into(), settings.depth.name().into());
    values
}

pub struct Scene {
    gpu: Gpu,
    fields: Fields,
    sim: Sim,
    pub render: Render,
    pub camera: Camera,
    hand: Hand,
    mapper: Mapper,
    analyser: Analyser,
    theme: Theme,
    /// The settings as the renderer reads them from rox's lines, and what
    /// the scene was last put in.
    chosen: Chosen,
    settings: Settings,
    /// The Scene setting's Auto, as the renderer runs it, and the changes it
    /// made: the second into the track, the scene and what set it off.
    auto: Auto,
    pub changes: Vec<(f64, Mode, Cause)>,
    /// Seconds since the music last played.
    stopped: f32,
    spectrum: bool,
    /// The spectrum's write counter.
    seq: u64,
}

impl Scene {
    pub fn new(gpu: &Gpu, track: &Track, width: u32, height: u32, setup: Setup) -> Scene {
        let mapper = mapper(&setup);

        // The cover is there from the start, as it is when rox starts a
        // renderer for a track already playing.
        let mut theme = Theme::new(setup.colours);
        theme.set_mode(setup.mode);
        theme.palette(setup.palette);
        theme.cover(setup.cover);
        theme.step(roxr_ember::theme::EASE);

        let mut auto = Auto::new(setup.mode);
        auto.seed(setup.seed);

        let sim = Sim::with(gpu, Tuning::from_env(), setup.mode);
        let mut render = Render::new(gpu, width, height);
        render.set_mode(sim.mode());
        let mut camera = Camera::with_view(width as f32 / height as f32, setup.mode.view());
        camera.set_drift(setup.drift);

        // The setup's settings stand for hello's, so a --set later goes
        // through the renderer's own reading of a settings line.
        let mut chosen = Chosen::default();
        chosen.take(&values(&setup.settings()));
        let mut sim = sim;
        chosen.now().steer(&mut sim, &mut theme);
        render.set_depth(chosen.now().depth.strength());
        let mut mapper = mapper;
        mapper.set_sensitivity(chosen.now().sensitivity());
        theme.step(roxr_ember::theme::EASE);

        Scene {
            gpu: gpu.clone(),
            fields: Fields::new(gpu),
            sim,
            render,
            camera,
            hand: Hand::default(),
            mapper,
            analyser: Analyser::new(track.rate),
            theme,
            settings: chosen.now(),
            chosen,
            auto,
            changes: Vec::new(),
            stopped: SETTLE,
            spectrum: setup.spectrum,
            seq: 0,
        }
    }

    /// A new output size, as a `size` line gives the renderer: the draw's
    /// images are made again and the simulation and the camera carry on.
    pub fn resize(&mut self, width: u32, height: u32) {
        self.render.resize(width, height);
        self.camera.set_aspect(width as f32 / height as f32);
    }

    /// Takes settings the way the renderer takes a `settings` line, and
    /// moves the scene to them while it runs.
    pub fn take_settings(&mut self, values: &Values) {
        self.chosen.take(values);
        let now = self.chosen.now();
        let showing = self.mode();
        let was = std::mem::replace(&mut self.settings, now);

        if now.auto && !was.auto {
            self.auto.show(showing);
        }
        let scene = if now.auto {
            self.auto.scene()
        } else {
            now.mode
        };
        if scene != showing {
            self.set_mode(scene);
        }
        if now.colours != was.colours {
            self.theme.set_colours(now.colours);
        }
        self.camera.set_drift(now.drift);
        self.render.set_depth(now.depth.strength());
        self.mapper.set_sensitivity(now.sensitivity());
        now.steer(&mut self.sim, &mut self.theme);
    }

    /// rox's theme changed, as a `palette` line says: the ground and the
    /// colours ease to it while the scene runs.
    pub fn palette(&mut self, palette: Option<Palette>) {
        self.theme.palette(palette);
    }

    pub fn settings(&self) -> Settings {
        self.settings
    }

    /// Puts the scene in `mode` while it runs: the gas carries over and
    /// fades on the new mode's terms, the camera glides to its new view and
    /// the colours ease over a second.
    pub fn set_mode(&mut self, mode: Mode) {
        self.mapper.set_jets(mode.jets());
        self.sim.set_mode(mode);
        self.render.set_mode(mode);
        self.camera.set_view(mode.view());
        self.theme.set_mode(mode);
    }

    pub fn mode(&self) -> Mode {
        self.sim.mode()
    }

    /// Pins `mode`, as picking it in the Scene setting does.
    pub fn pin(&mut self, mode: Mode) {
        let mut values = Values::new();
        values.insert("mode".into(), mode.name().into());
        self.take_settings(&values);
    }

    /// Clears the smoke and starts the simulation again.
    pub fn reset(&mut self) {
        self.fields = Fields::new(&self.gpu);
        self.sim = Sim::with(&self.gpu, Tuning::from_env(), self.sim.mode());
        self.settings.steer(&mut self.sim, &mut self.theme);
    }

    /// The analysis and the mapping at `at` seconds into the track, with no
    /// simulation: so the ranges and the beats have settled before a
    /// render starts partway into a track.
    pub fn listen(&mut self, track: &Track, at: f64) {
        let frame = track.frame_at(at);
        let values = self.analyser.step(track, frame, DT);
        feed(
            &mut self.mapper,
            &self.analyser,
            values,
            at as f32,
            frame.is_some(),
            self.spectrum,
            &mut self.seq,
        );
        self.mapper.take(DT);
    }

    /// One step: the analysis at `at` seconds into the track, or the music
    /// stopped for `None`, then the camera and the simulation, with the
    /// pointer as `pointer` says. Returns the drive the step ran on, which
    /// the draw then takes.
    pub fn step(&mut self, track: &Track, at: Option<f64>, pointer: &Pointer) -> Drive {
        let frame = at.and_then(|at| track.frame_at(at));
        if frame.is_some() {
            self.stopped = 0.0;
        } else {
            self.stopped += DT;
        }

        // rox sends lines for a second after the music stops, each saying
        // it isn't playing. Its spectrum is zeros from the stop on.
        let values = self.analyser.step(track, frame, DT);
        if self.stopped < SETTLE {
            let time = at.unwrap_or(0.0) % track.seconds().max(1e-3);
            feed(
                &mut self.mapper,
                &self.analyser,
                values,
                time as f32,
                frame.is_some(),
                self.spectrum,
                &mut self.seq,
            );
        }

        let mut drive = self.mapper.take(DT).shaped(self.settings.response());
        pointer.onto(&mut drive);

        // One file plays, so there's no new track to hear.
        if self.settings.auto {
            let music = Heard {
                playing: drive.playing.unwrap_or(true),
                hearing: drive.heard,
                track: false,
            };
            if let Some(scene) = self.auto.step(&music, DT) {
                let cause = self.auto.cause().unwrap_or(Cause::Ceiling);
                self.changes.push((at.unwrap_or(0.0), scene, cause));
                self.set_mode(scene);
            }
        }

        let look = self.theme.step(DT);
        self.render.set_look(&look);
        self.sim.set_look(&look);
        self.camera.update(&drive, DT);
        self.sim.touch(self.hand.update(&drive, &self.camera, DT));
        self.sim.step(&mut self.fields, &drive, DT);
        self.render.follow(&self.sim);
        if let Some(focus) = self.sim.focus() {
            self.camera.follow(focus.centre);
        }
        drive
    }

    /// Draws the step into the readback buffer and submits it.
    pub fn draw(&mut self, drive: &Drive) -> &wgpu::Buffer {
        self.render.draw(&self.fields, drive, &self.camera)
    }

    /// Records the step's draw, ending at the final image, for a window.
    pub fn record(&mut self, encoder: &mut wgpu::CommandEncoder, drive: &Drive) {
        self.render
            .record(encoder, &self.fields, drive, &self.camera);
    }

    /// The sim's GPU milliseconds for the last step, and the draw's with
    /// its particle pass alone.
    pub fn timings(&self) -> (Option<f64>, Option<(f64, f64)>) {
        (
            self.sim.timings().map(|(_, total)| total),
            self.render.timings(),
        )
    }

    /// Flares on the low jets and on the high ones.
    /// How fast the music's clock ran on the last step, 0..1.
    pub fn pace(&self) -> f32 {
        self.sim.pace()
    }

    pub fn bursts(&self) -> (u64, u64) {
        (self.sim.fired(), self.sim.high_fired())
    }

    /// How many of the pulses were Ember's own beat, low and on the kit.
    pub fn beats(&self) -> (u64, u64) {
        (self.mapper.beats(), self.mapper.high_beats())
    }
}
