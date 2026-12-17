use roxr_ember::auto::{Auto, Cause, Heard};
use roxr_ember::camera::Camera;
use roxr_ember::drive::Drive;
use roxr_ember::feel::{Feel, Tempo};
use roxr_ember::fields::Fields;
use roxr_ember::gpu::Gpu;
use roxr_ember::hand::Hand;
use roxr_ember::mode::Mode;
use roxr_ember::render::Render;
use roxr_ember::settings::{self, Chosen, Settings, Wild};
use roxr_ember::sim::{Sim, Tuning};
use roxr_ember::slices::Reduce;
use roxr_ember::spectrum::Snapshot;
use roxr_ember::theme::{Colours, Hues, Palette, Theme};
use roxr_ember::wire::{Mapper, PoolEntry, Values};

use crate::audio::Track;
use crate::signals::{Analyser, RANGES};

pub const DT: f32 = 1.0 / 60.0;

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
    pub fn onto(&self, drive: &mut Drive) {
        drive.pointer = self.at;
        drive.orbit = self.orbit && self.at.is_some();
        drive.stir = self.stir && self.at.is_some();
        drive.poke = self.at.filter(|_| self.poke);
        drive.scroll = self.scroll;
        drive.reset = self.reset;
    }
}

const SETTLE: f32 = 1.0;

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

#[derive(Clone, Copy, Debug)]
pub struct Setup {
    pub cover: Option<Hues>,
    pub seed: u64,
    pub beat: bool,
    pub spectrum: bool,
    pub reduce: Reduce,
    pub colours: Colours,
    pub palette: Option<Palette>,
    pub mode: Mode,
    pub wild: Wild,
    pub drift: bool,
    pub rest: Settings,
}

impl Setup {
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
    values.insert("wild".into(), settings.wild.value());
    values.insert("trail_colour".into(), settings.trail.name().into());
    values.insert("trail_length".into(), f64::from(settings.trails).into());
    values.insert("pulse".into(), f64::from(settings.pulse).into());
    values.insert("sparks".into(), f64::from(settings.sparks).into());
    values.insert("camera_drift".into(), settings.drift.into());
    values.insert("camera_follows".into(), settings.camera_follows.into());
    values.insert("depth_of_field".into(), settings.depth.name().into());
    values.insert("detail".into(), settings.detail.name().into());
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
    chosen: Chosen,
    settings: Settings,
    auto: Auto,
    tempo: Tempo,
    feel: Feel,
    pub changes: Vec<(f64, Mode, Cause)>,
    stopped: f32,
    spectrum: bool,
    seq: u64,
}

impl Scene {
    pub fn new(gpu: &Gpu, track: &Track, width: u32, height: u32, setup: Setup) -> Scene {
        let mapper = mapper(&setup);

        let mut theme = Theme::new(setup.colours);
        theme.set_mode(setup.mode);
        theme.palette(setup.palette);
        theme.cover(setup.cover);
        theme.step(roxr_ember::theme::EASE);

        let mut auto = Auto::new(setup.mode);
        auto.seed(setup.seed);

        let mut chosen = Chosen::default();
        chosen.take(&values(&setup.settings()));
        let cells = chosen.now().detail.cells(gpu.discrete());

        let sim = Sim::sized(gpu, Tuning::from_env(), setup.mode, cells);
        let mut render = Render::sized(gpu, width, height, cells);
        render.set_mode(sim.mode());
        let mut camera = Camera::with_view(width as f32 / height as f32, setup.mode.view());
        camera.set_drift(setup.drift);

        let mut sim = sim;
        chosen.now().steer(&mut sim, &mut theme);
        camera.set_follows(chosen.now().camera_follows);
        render.set_depth(chosen.now().depth.strength());
        let mut mapper = mapper;
        let feel = Feel::default();
        mapper.set_sensitivity(settings::sensitivity(chosen.now().wild.or(feel.wild())));
        theme.step(roxr_ember::theme::EASE);

        Scene {
            gpu: gpu.clone(),
            fields: Fields::sized(gpu, cells),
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
            tempo: Tempo::default(),
            feel,
            changes: Vec::new(),
            stopped: SETTLE,
            spectrum: setup.spectrum,
            seq: 0,
        }
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        self.render.resize(width, height);
        self.camera.set_aspect(width as f32 / height as f32);
    }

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
        self.camera.set_follows(now.camera_follows);
        self.render.set_depth(now.depth.strength());
        self.mapper
            .set_sensitivity(settings::sensitivity(self.wild()));
        now.steer(&mut self.sim, &mut self.theme);
    }

    pub fn palette(&mut self, palette: Option<Palette>) {
        self.theme.palette(palette);
    }

    pub fn settings(&self) -> Settings {
        self.settings
    }

    pub fn wild(&self) -> f32 {
        self.settings.wild.or(self.feel.wild())
    }

    pub fn feel(&self) -> String {
        self.feel.describe(self.tempo.bpm())
    }

    fn hear(&mut self, drive: &Drive) {
        let playing = drive.playing.unwrap_or(true);
        self.tempo.hear(&drive.heard, playing, DT);
        self.feel.step(
            &drive.heard,
            self.tempo.flux(),
            playing,
            self.tempo.bpm(),
            DT,
        );
        self.mapper
            .set_sensitivity(settings::sensitivity(self.wild()));
    }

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

    pub fn pin(&mut self, mode: Mode) {
        let mut values = Values::new();
        values.insert("mode".into(), mode.name().into());
        self.take_settings(&values);
    }

    pub fn reset(&mut self) {
        let cells = self.fields.n;
        self.fields = Fields::sized(&self.gpu, cells);
        self.sim = Sim::sized(&self.gpu, Tuning::from_env(), self.sim.mode(), cells);
        self.settings.steer(&mut self.sim, &mut self.theme);
    }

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
        let drive = self.mapper.take(DT);
        self.hear(&drive);
    }

    pub fn step(&mut self, track: &Track, at: Option<f64>, pointer: &Pointer) -> Drive {
        let frame = at.and_then(|at| track.frame_at(at));
        if frame.is_some() {
            self.stopped = 0.0;
        } else {
            self.stopped += DT;
        }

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

        let heard = self.mapper.take(DT);
        self.hear(&heard);
        let mut drive = heard.shaped(settings::response(self.wild()));
        pointer.onto(&mut drive);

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
        self.camera.set_pace(self.sim.volume());
        self.camera.cue(self.sim.cue());
        self.camera.update(&drive, DT);
        self.sim.watch(self.camera.eye, self.camera.target);
        self.sim.touch(self.hand.update(&drive, &self.camera, DT));
        self.sim.step(&mut self.fields, &drive, DT);
        self.render.follow(&self.sim);
        if let Some(focus) = self.sim.focus() {
            self.camera.follow(focus.centre);
        }
        drive
    }

    pub fn draw(&mut self, drive: &Drive) -> &wgpu::Buffer {
        self.render.draw(&self.fields, drive, &self.camera)
    }

    pub fn record(&mut self, encoder: &mut wgpu::CommandEncoder, drive: &Drive) {
        self.render
            .record(encoder, &self.fields, drive, &self.camera);
    }

    pub fn timings(&self) -> (Option<f64>, Option<(f64, f64)>) {
        (
            self.sim.timings().map(|(_, total)| total),
            self.render.timings(),
        )
    }

    pub fn pace(&self) -> f32 {
        self.sim.pace()
    }

    pub fn bursts(&self) -> (u64, u64) {
        (self.sim.fired(), self.sim.high_fired())
    }

    pub fn beats(&self) -> (u64, u64) {
        (self.mapper.beats(), self.mapper.high_beats())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_come_back_whole_from_their_values() {
        let settings = Settings {
            auto: false,
            mode: Mode::Fission,
            music_clock: 40.0,
            trails: 70.0,
            pulse: 20.0,
            sparks: 60.0,
            emitter_drift: 10.0,
            drift: false,
            camera_follows: true,
            ..Settings::default()
        };
        let mut chosen = Chosen::default();
        chosen.take(&values(&settings));
        assert_eq!(chosen.now(), settings);
    }
}
