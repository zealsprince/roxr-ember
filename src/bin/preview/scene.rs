//! Ember's scene driven by audio heard here instead of rox's lines. The
//! analyser's five values go through the wire's own [`Mapper`], as one
//! `signals` line a step with the five-signal pool the manifest asks for,
//! so the easing, the beat and the stale-signal rule are the renderer's,
//! not a copy. A cover goes through the renderer's own theming.

use roxr_ember::camera::Camera;
use roxr_ember::drive::Drive;
use roxr_ember::fields::Fields;
use roxr_ember::gpu::Gpu;
use roxr_ember::mode::Mode;
use roxr_ember::render::Render;
use roxr_ember::sim::Sim;
use roxr_ember::theme::{Colours, Hues, Palette, Theme};
use roxr_ember::wire::{Mapper, PoolEntry};

use crate::audio::Track;
use crate::signals::{Analyser, RANGES};

/// rox's renderer and this step on a 60 Hz clock.
pub const DT: f32 = 1.0 / 60.0;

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
/// Ember's own beat adds to rox's onset, where colours come from, a theme
/// standing in for rox's, and the mode.
#[derive(Clone, Copy, Debug)]
pub struct Setup {
    pub cover: Option<Hues>,
    pub beat: bool,
    pub colours: Colours,
    pub palette: Option<Palette>,
    pub mode: Mode,
}

pub struct Scene {
    gpu: Gpu,
    fields: Fields,
    sim: Sim,
    pub render: Render,
    pub camera: Camera,
    mapper: Mapper,
    analyser: Analyser,
    theme: Theme,
    /// Seconds since the music last played.
    stopped: f32,
}

impl Scene {
    pub fn new(gpu: &Gpu, track: &Track, width: u32, height: u32, setup: Setup) -> Scene {
        let mut mapper = if setup.beat {
            Mapper::default()
        } else {
            Mapper::without_beat()
        };
        mapper.pool(&pool());

        // The cover is there from the start, as it is when rox starts a
        // renderer for a track already playing.
        let mut theme = Theme::new(setup.colours);
        theme.palette(setup.palette);
        theme.cover(setup.cover);
        theme.step(roxr_ember::theme::EASE);

        let sim = Sim::with_mode(gpu, setup.mode);
        let mut render = Render::new(gpu, width, height);
        render.set_sphere(sim.radius());

        Scene {
            gpu: gpu.clone(),
            fields: Fields::new(gpu),
            sim,
            render,
            camera: Camera::with_view(width as f32 / height as f32, setup.mode.view()),
            mapper,
            analyser: Analyser::new(track.rate),
            theme,
            stopped: SETTLE,
        }
    }

    /// A new output size. The simulation carries on.
    pub fn resize(&mut self, width: u32, height: u32) {
        self.render = Render::new(&self.gpu, width, height);
        self.render.set_sphere(self.sim.radius());
        self.camera.aspect = width as f32 / height as f32;
    }

    /// Clears the smoke and starts the simulation again.
    pub fn reset(&mut self) {
        self.fields = Fields::new(&self.gpu);
        self.sim = Sim::with_mode(&self.gpu, self.sim.mode());
    }

    /// One step: the analysis at `at` seconds into the track, or the music
    /// stopped for `None`, then the camera and the simulation. Returns the
    /// drive the step ran on, which the draw then takes.
    pub fn step(
        &mut self,
        track: &Track,
        at: Option<f64>,
        pointer: Option<[f32; 2]>,
        pressed: bool,
    ) -> Drive {
        let frame = at.and_then(|at| track.frame_at(at));
        if frame.is_some() {
            self.stopped = 0.0;
        } else {
            self.stopped += DT;
        }

        let values = self.analyser.step(track, frame, DT);
        if self.stopped < SETTLE {
            let time = at.unwrap_or(0.0) % track.seconds().max(1e-3);
            self.mapper.signals(values.to_vec(), time as f32);
        }

        let mut drive = self.mapper.take(DT);
        drive.pointer = pointer;
        drive.pressed = pressed;

        let look = self.theme.step(DT);
        self.render.set_look(&look);
        self.sim.set_look(&look);
        self.camera.update(&drive, DT);
        self.sim.step(&mut self.fields, &drive, DT);
        self.render.set_emitters(self.sim.emitters());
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

    pub fn bursts(&self) -> u64 {
        self.sim.fired()
    }

    /// How many of the pulses were Ember's own beat.
    pub fn beats(&self) -> u64 {
        self.mapper.beats()
    }
}
