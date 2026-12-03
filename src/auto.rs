use crate::drive::{Hearing, TONES};
use crate::mode::Mode;

pub const FLOOR: f32 = 45.0;

pub const TRACK_FLOOR: f32 = 20.0;

pub const CEILING: f32 = 150.0;

const PATIENCE_DROP: f32 = 0.3;
const PATIENCE_SHIFT: f32 = 2.5;
const PATIENCE_QUIET: f32 = 4.0;

const TRACK_SETTLE: f32 = 3.0;

const FRAME: f32 = 0.5;
const RECENT: usize = 4;
const BEFORE: usize = 20;

const LOUD_STEP: f32 = 0.06;
const SHAPE_STEP: f32 = 0.05;

const NOVELTY_FLOOR: f32 = 1.4;
const NOVELTY_SPREAD: f32 = 2.0;

const NOVELTY_MEMORY: f32 = 45.0;

const SECTION_GAP: f32 = 8.0;

const DROP_BASS: f32 = 0.16;
const DROP_DIP: f32 = 0.03;

const DROP_EASE: f32 = 0.25;

const ENERGY: [(Mode, f32); 14] = [
    (Mode::Rings, 0.15),
    (Mode::Reef, 0.18),
    (Mode::Ink, 0.2),
    (Mode::Mandala, 0.3),
    (Mode::Fission, 0.35),
    (Mode::Tendrils, 0.45),
    (Mode::Ribbons, 0.5),
    (Mode::Storm, 0.55),
    (Mode::Head, 0.6),
    (Mode::Swarm, 0.65),
    (Mode::Circuit, 0.7),
    (Mode::Row, 0.75),
    (Mode::Vortex, 0.8),
    (Mode::Jets, 0.85),
];

pub const SCENES: [Mode; ENERGY.len()] = {
    let mut scenes = [Mode::Jets; ENERGY.len()];
    let mut i = 0;
    while i < ENERGY.len() {
        scenes[i] = ENERGY[i].0;
        i += 1;
    }
    scenes
};

const CALM_STAY: f32 = 2.0;
const CALM_SKIPS: [Mode; 2] = [Mode::Circuit, Mode::Row];

const WANDER: f32 = 0.35;

const RESTED: f32 = 0.5;
const REST_CHANGES: f32 = 12.0;

const MOOD_EASE: f32 = 3.0;

const BUSY: (f32, f32) = (0.5, 1.6);
const FULL: (f32, f32) = (0.2, 0.6);

#[derive(Clone, Copy, Debug, Default)]
pub struct Heard {
    pub playing: bool,
    pub hearing: Hearing,
    pub track: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cause {
    Drop,
    Shift,
    Track,
    Ceiling,
}

#[derive(Clone, Copy, Debug, Default)]
struct Frame {
    loud: f32,
    tone: [f32; TONES],
}

#[derive(Clone, Debug, Default)]
pub struct Sections {
    gathering: Frame,
    gathered: f32,
    frames: std::collections::VecDeque<Frame>,
    novelty: f32,
    rising: bool,
    usual: f32,
    spread: f32,
    since: f32,
    since_drop: f32,
    bass: f32,
    short_loud: f32,
    short_full: f32,
}

impl Sections {
    pub fn hear(&mut self, hearing: &Hearing, dt: f32) -> Option<Cause> {
        let ease = |tau: f32| 1.0 - (-dt / tau).exp();
        self.since += dt;
        self.since_drop += dt;
        let full = hearing.tone.iter().sum::<f32>() / TONES as f32;
        self.bass += (hearing.tone[0] - self.bass) * ease(DROP_EASE);
        self.short_loud += (hearing.loudness - self.short_loud) * ease(DROP_EASE);
        self.short_full += (full - self.short_full) * ease(DROP_EASE);

        let drop = self.drop();

        self.gathered += dt;
        self.gathering.loud += hearing.loudness * dt;
        for (sum, band) in self.gathering.tone.iter_mut().zip(hearing.tone) {
            *sum += band * dt;
        }
        let mut shift = false;
        if self.gathered >= FRAME {
            let frame = Frame {
                loud: self.gathering.loud / self.gathered,
                tone: self.gathering.tone.map(|sum| sum / self.gathered),
            };
            self.gathering = Frame::default();
            self.gathered = 0.0;
            self.frames.push_back(frame);
            if self.frames.len() > RECENT + BEFORE {
                self.frames.pop_front();
            }
            shift = self.shifted();
        }

        let cause = if drop && self.since_drop >= SECTION_GAP {
            self.since_drop = 0.0;
            Some(Cause::Drop)
        } else if shift && self.since >= SECTION_GAP {
            Some(Cause::Shift)
        } else {
            None
        };
        if cause.is_some() {
            self.since = 0.0;
        }
        cause
    }

    pub fn novelty(&self) -> f32 {
        self.novelty
    }

    fn stretches(&self) -> Option<(Frame, Frame)> {
        if self.frames.len() < RECENT + BEFORE {
            return None;
        }
        let mean = |frames: &mut dyn Iterator<Item = &Frame>, n: usize| {
            let mut sum = Frame::default();
            for frame in frames {
                sum.loud += frame.loud;
                for (s, t) in sum.tone.iter_mut().zip(frame.tone) {
                    *s += t;
                }
            }
            Frame {
                loud: sum.loud / n as f32,
                tone: sum.tone.map(|t| t / n as f32),
            }
        };
        let before = mean(&mut self.frames.iter().take(BEFORE), BEFORE);
        let recent = mean(&mut self.frames.iter().skip(BEFORE), RECENT);
        Some((recent, before))
    }

    fn shifted(&mut self) -> bool {
        let Some((recent, before)) = self.stretches() else {
            return false;
        };

        let shape = |frame: &Frame| {
            let mean = frame.tone.iter().sum::<f32>() / TONES as f32;
            frame.tone.map(|t| t - mean)
        };
        let (a, b) = (shape(&recent), shape(&before));
        let distance = a
            .iter()
            .zip(b)
            .map(|(x, y)| (x - y) * (x - y))
            .sum::<f32>()
            .sqrt();
        let novelty = (recent.loud - before.loud).abs() / LOUD_STEP + distance / SHAPE_STEP;

        let last = self.novelty;
        let peaked = self.rising
            && novelty < last
            && last > NOVELTY_FLOOR.max(self.usual + NOVELTY_SPREAD * self.spread);
        self.rising = novelty > last;
        self.novelty = novelty;

        let keep = (-FRAME / NOVELTY_MEMORY).exp();
        self.usual = self.usual * keep + novelty * (1.0 - keep);
        let off = (novelty - self.usual).abs();
        self.spread = self.spread * keep + off * (1.0 - keep);
        peaked
    }

    fn drop(&self) -> bool {
        let Some((recent, before)) = self.stretches() else {
            return false;
        };
        let full = |frame: &Frame| frame.tone.iter().sum::<f32>() / TONES as f32;
        self.bass - recent.tone[0] > DROP_BASS
            && recent.loud < before.loud - DROP_DIP
            && self.short_loud >= before.loud - DROP_DIP
            && self.short_full >= full(&before) - DROP_DIP
    }

    pub fn forget(&mut self) {
        *self = Sections::default();
    }
}

#[derive(Clone, Copy, Debug)]
struct Pending {
    cause: Cause,
    waited: f32,
}

#[derive(Clone, Debug)]
pub struct Auto {
    sections: Sections,
    scene: Mode,
    before: [Option<Mode>; 2],
    held: f32,
    pending: Option<Pending>,
    seed: u64,
    changes: u32,
    rested: [u32; Mode::ALL.len()],
    density: f32,
    flux: f32,
    fullness: f32,
    tone: [f32; TONES],
    measured: f32,
    last: Option<Cause>,
    calm: bool,
}

impl Auto {
    pub fn new(scene: Mode) -> Auto {
        Auto {
            sections: Sections::default(),
            scene,
            before: [None; 2],
            held: 0.0,
            pending: None,
            seed: 0,
            changes: 0,
            rested: [u32::MAX; Mode::ALL.len()],
            density: 0.0,
            flux: 0.0,
            fullness: 0.0,
            tone: [0.0; TONES],
            measured: 0.0,
            last: None,
            calm: false,
        }
    }

    pub fn set_calm(&mut self, on: bool) {
        self.calm = on;
    }

    fn stay(&self) -> f32 {
        if self.calm { CALM_STAY } else { 1.0 }
    }

    pub fn scene(&self) -> Mode {
        self.scene
    }

    pub fn cause(&self) -> Option<Cause> {
        self.last
    }

    pub fn sections(&self) -> &Sections {
        &self.sections
    }

    pub fn show(&mut self, scene: Mode) {
        if scene != self.scene {
            self.before = [Some(self.scene), self.before[0]];
            self.scene = scene;
        }
        self.held = 0.0;
        self.pending = None;
    }

    pub fn seed(&mut self, seed: u64) {
        if seed != self.seed {
            self.seed = seed;
            self.changes = 0;
        }
    }

    pub fn step(&mut self, heard: &Heard, dt: f32) -> Option<Mode> {
        if !heard.playing {
            self.pending = None;
            return None;
        }

        self.held += dt;
        let beat = heard.hearing.beat;
        if heard.track {
            self.measured = 0.0;
        }
        self.measured += dt;
        let ease = 1.0 - (-dt / self.measured.min(MOOD_EASE)).exp();
        let beats = if beat { 1.0 / dt.max(1e-3) } else { 0.0 };
        self.density += (beats - self.density) * ease;
        let climb: f32 = heard
            .hearing
            .tone
            .iter()
            .zip(self.tone)
            .map(|(now, was)| (now - was).max(0.0))
            .sum::<f32>()
            / TONES as f32
            / dt.max(1e-3);
        self.tone = heard.hearing.tone;
        self.flux += (climb - self.flux) * ease;
        let full = heard.hearing.tone.iter().sum::<f32>() / TONES as f32;
        self.fullness += (full - self.fullness) * ease;

        if heard.track {
            self.sections.forget();

            self.changes = 0;

            if self.pending.is_some() || self.held >= TRACK_FLOOR * self.stay() {
                self.pending = Some(Pending {
                    cause: Cause::Track,
                    waited: 0.0,
                });
            }
        }
        if let Some(cause) = self.sections.hear(&heard.hearing, dt)
            && self.held >= FLOOR * self.stay()
        {
            self.wait(cause);
        }
        if self.held >= CEILING * self.stay() {
            self.wait(Cause::Ceiling);
        }

        let pending = self.pending.as_mut()?;
        pending.waited += dt;
        let patience = match pending.cause {
            Cause::Drop => PATIENCE_DROP,
            Cause::Shift => PATIENCE_SHIFT,
            Cause::Track => TRACK_SETTLE + PATIENCE_QUIET,
            Cause::Ceiling => PATIENCE_QUIET,
        };

        let settled = pending.cause != Cause::Track || pending.waited >= TRACK_SETTLE;
        let lands = pending.cause == Cause::Drop || (settled && beat) || pending.waited >= patience;
        if !lands {
            return None;
        }

        let cause = pending.cause;
        self.pending = None;
        let next = self.pick();
        for (rest, mode) in self.rested.iter_mut().zip(Mode::ALL) {
            *rest = if mode == next {
                0
            } else {
                rest.saturating_add(1)
            };
        }
        self.before = [Some(self.scene), self.before[0]];
        self.scene = next;
        self.held = 0.0;
        self.changes += 1;
        self.last = Some(cause);
        Some(next)
    }

    fn wait(&mut self, cause: Cause) {
        match &mut self.pending {
            Some(pending) if cause == Cause::Drop => pending.cause = cause,
            Some(_) => {}
            None => {
                self.pending = Some(Pending { cause, waited: 0.0 });
            }
        }
    }

    pub fn mood(&self) -> (f32, f32, f32) {
        (self.density, self.flux, self.fullness)
    }

    pub fn energy(&self) -> f32 {
        let busy = ((self.flux - BUSY.0) / (BUSY.1 - BUSY.0)).clamp(0.0, 1.0);
        let full = ((self.fullness - FULL.0) / (FULL.1 - FULL.0)).clamp(0.0, 1.0);
        0.6 * busy + 0.4 * full
    }

    fn pick(&self) -> Mode {
        let energy = self.energy();
        ENERGY
            .iter()
            .filter(|(mode, _)| *mode != self.scene && !self.before.contains(&Some(*mode)))
            .filter(|(mode, _)| !(self.calm && CALM_SKIPS.contains(mode)))
            .map(|&(mode, fit)| {
                let roll = roll(self.seed, self.changes, mode);
                let index = Mode::ALL.iter().position(|m| *m == mode).unwrap_or(0);
                let rested = (self.rested[index] as f32 / REST_CHANGES).min(1.0);
                (
                    mode,
                    -(fit - energy).abs() + WANDER * roll + RESTED * rested,
                )
            })
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .map_or(self.scene, |(mode, _)| mode)
    }
}

fn roll(seed: u64, change: u32, mode: Mode) -> f32 {
    let index = Mode::ALL.iter().position(|m| *m == mode).unwrap_or(0) as u64;
    let mut v = seed ^ (u64::from(change) << 32) ^ (index.wrapping_mul(0x9e37_79b9_7f4a_7c15));
    v ^= v >> 33;
    v = v.wrapping_mul(0xff51_afd7_ed55_8ccd);
    v ^= v >> 33;
    v = v.wrapping_mul(0xc4ce_b9fe_1a85_ec53);
    v ^= v >> 33;
    (v >> 40) as f32 / (1u64 << 24) as f32
}

pub fn fingerprint(pixels: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for pixel in pixels.as_chunks::<4>().0.iter().step_by(61) {
        for &byte in pixel {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 60.0;

    fn song(seconds: f32, section: f32) -> Vec<Heard> {
        let steps = (seconds / DT) as usize;
        (0..steps)
            .map(|i| {
                let t = i as f32 * DT;
                let part = (t / section) as usize;
                let chorus = part % 2 == 1;
                let breaking = !chorus && part % 4 == 2 && (t % section) > section - 6.0;
                let mut tone = [0.35; TONES];
                if chorus {
                    tone[0] = 0.75;
                    tone[6] = 0.6;
                    tone[7] = 0.55;
                }
                if breaking {
                    tone[0] = 0.1;
                }
                let loudness = match (chorus, breaking) {
                    (_, true) => 0.45,
                    (true, _) => 0.85,
                    _ => 0.65,
                };
                Heard {
                    playing: true,
                    hearing: Hearing {
                        loudness,
                        tone,
                        beat: !breaking && (i % 30) == 0,
                    },
                    track: false,
                }
            })
            .collect()
    }

    fn run(auto: &mut Auto, music: &[Heard]) -> Vec<(f32, Mode)> {
        music
            .iter()
            .enumerate()
            .filter_map(|(i, heard)| auto.step(heard, DT).map(|m| (i as f32 * DT, m)))
            .collect()
    }

    #[test]
    fn it_goes_to_every_scene_it_lists_and_no_other() {
        for seed in 0..8 {
            let mut auto = Auto::new(Mode::Jets);
            auto.seed(seed);
            let changes = run(&mut auto, &song(1800.0, 20.0));
            assert!(changes.len() > 10);
            assert!(
                changes.iter().all(|(_, m)| SCENES.contains(m)),
                "{changes:?}"
            );
        }
    }

    #[test]
    fn it_changes_within_its_floor_and_ceiling_and_never_repeats() {
        let mut auto = Auto::new(Mode::Jets);
        auto.seed(42);
        let changes = run(&mut auto, &song(900.0, 30.0));
        assert!(changes.len() >= 6, "{changes:?}");

        let mut last = (0.0, Mode::Jets);
        let mut shown = vec![Mode::Jets];
        for &(at, mode) in &changes {
            let held = at - last.0;
            assert!(held >= FLOOR - 0.1, "{held} s on {:?}", last.1);
            assert!(
                held <= CEILING + PATIENCE_QUIET + 0.1,
                "{held} s on {:?}",
                last.1
            );
            assert!(
                !shown.iter().rev().take(3).any(|m| *m == mode),
                "{mode:?} again after {shown:?}"
            );
            shown.push(mode);
            last = (at, mode);
        }
    }

    #[test]
    fn as_a_backdrop_it_stays_twice_as_long_and_skips_the_busy_scenes() {
        let mut auto = Auto::new(Mode::Jets);
        auto.set_calm(true);
        auto.seed(42);
        let changes = run(&mut auto, &song(1800.0, 30.0));
        assert!(changes.len() >= 4, "{changes:?}");

        let mut last = 0.0;
        for &(at, mode) in &changes {
            assert!(at - last >= CALM_STAY * FLOOR - 0.1, "{} s", at - last);
            assert!(!CALM_SKIPS.contains(&mode), "{mode:?} in {changes:?}");
            last = at;
        }
    }

    #[test]
    fn a_change_waiting_at_a_tracks_end_waits_for_the_next_to_settle() {
        let mut auto = Auto::new(Mode::Jets);
        let mut music = song(60.0, 30.0);
        for heard in &mut music {
            heard.hearing.beat = false;
        }
        run(&mut auto, &music);
        auto.wait(Cause::Shift);

        let mut next = song(10.0, 30.0);
        for heard in &mut next {
            heard.hearing.beat = false;
        }
        next[0].track = true;
        let changes = run(&mut auto, &next);
        assert_eq!(changes.len(), 1, "{changes:?}");
        assert!(changes[0].0 >= TRACK_SETTLE, "{changes:?}");
        assert_eq!(auto.cause(), Some(Cause::Track));
    }

    #[test]
    fn a_long_piece_with_no_sections_still_moves_on() {
        let steady: Vec<Heard> = (0..(600.0 / DT) as usize)
            .map(|_| Heard {
                playing: true,
                hearing: Hearing {
                    loudness: 0.5,
                    tone: [0.3; TONES],
                    beat: false,
                },
                track: false,
            })
            .collect();
        let mut auto = Auto::new(Mode::Rings);
        let changes = run(&mut auto, &steady);
        assert!(changes.len() >= 3, "{changes:?}");
        for pair in changes.windows(2) {
            let held = pair[1].0 - pair[0].0;
            assert!(
                (CEILING..=CEILING + PATIENCE_QUIET + 0.1).contains(&held),
                "{held}"
            );
        }
    }

    #[test]
    fn one_seed_gives_one_journey_and_another_another() {
        let music = song(900.0, 30.0);
        let journey = |seed: u64| {
            let mut auto = Auto::new(Mode::Jets);
            auto.seed(seed);
            run(&mut auto, &music)
        };
        assert_eq!(journey(7), journey(7));

        let scenes = |seed| {
            journey(seed)
                .into_iter()
                .map(|(_, m)| m)
                .collect::<Vec<_>>()
        };
        let differs = (1..20).any(|seed| scenes(seed) != scenes(7));
        assert!(differs, "every seed took the same journey");
    }

    #[test]
    fn nothing_changes_while_the_music_is_paused() {
        let mut auto = Auto::new(Mode::Fission);
        let mut music = song(300.0, 30.0);
        for heard in &mut music {
            heard.playing = false;
        }
        assert!(run(&mut auto, &music).is_empty());

        let mut auto = Auto::new(Mode::Fission);
        let played = song(40.0, 30.0);
        assert!(run(&mut auto, &played).is_empty());
        let paused = vec![
            Heard {
                playing: false,
                ..played[0]
            };
            (600.0 / DT) as usize
        ];
        assert!(run(&mut auto, &paused).is_empty());
        assert_eq!(auto.scene(), Mode::Fission);
        assert!(auto.held < FLOOR);
    }

    #[test]
    fn a_new_track_moves_it_on_after_the_track_floor_and_lands_on_a_beat() {
        let mut auto = Auto::new(Mode::Circuit);
        let mut music = song(TRACK_FLOOR + 12.0, 1000.0);
        let at = music.len() - (10.0 / DT) as usize;
        music[at].track = true;
        let changes = run(&mut auto, &music);
        assert_eq!(changes.len(), 1, "{changes:?}");
        let (when, _) = changes[0];
        let step = (when / DT).round() as usize;
        assert!(
            step as f32 * DT >= at as f32 * DT + TRACK_SETTLE - 0.01,
            "changed before the track settled"
        );
        assert!(music[step].hearing.beat, "landed off the beat");

        let mut auto = Auto::new(Mode::Circuit);
        let mut music = song(TRACK_FLOOR - 5.0, 1000.0);
        let at = music.len() - 60;
        music[at].track = true;
        assert!(run(&mut auto, &music).is_empty());
    }

    #[test]
    fn calm_music_picks_calm_scenes_and_dense_music_busy_ones() {
        let calm = |seconds: f32| -> Vec<Heard> {
            (0..(seconds / DT) as usize)
                .map(|_| Heard {
                    playing: true,
                    hearing: Hearing {
                        loudness: 0.4,
                        tone: [0.2; TONES],
                        beat: false,
                    },
                    track: false,
                })
                .collect()
        };

        let dense = |seconds: f32| -> Vec<Heard> {
            (0..(seconds / DT) as usize)
                .map(|i| Heard {
                    playing: true,
                    hearing: Hearing {
                        loudness: 0.9,
                        tone: std::array::from_fn(|k| if (i + k) % 2 == 0 { 0.75 } else { 0.6 }),
                        beat: i % 20 == 0,
                    },
                    track: false,
                })
                .collect()
        };
        let energy_of = |mode: Mode| ENERGY.iter().find(|(m, _)| *m == mode).unwrap().1;

        let mut quiet = Auto::new(Mode::Jets);
        let quiet_scenes: Vec<f32> = run(&mut quiet, &calm(800.0))
            .into_iter()
            .map(|(_, m)| energy_of(m))
            .collect();
        let mut loud = Auto::new(Mode::Rings);
        let loud_scenes: Vec<f32> = run(&mut loud, &dense(800.0))
            .into_iter()
            .map(|(_, m)| energy_of(m))
            .collect();
        let mean = |v: &[f32]| v.iter().sum::<f32>() / v.len().max(1) as f32;
        assert!(
            mean(&quiet_scenes) + 0.25 < mean(&loud_scenes),
            "{quiet_scenes:?} against {loud_scenes:?}"
        );
    }

    #[test]
    fn a_set_of_tracks_calm_and_dense_by_turns_shows_every_scene() {
        let mut auto = Auto::new(Mode::Jets);
        let mut shown = vec![Mode::Jets];
        let mut journey = Vec::new();
        let mut state = 5u32;
        let mut random = move || {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (state >> 8) as f32 / (1 << 24) as f32
        };
        let mut track = 0;
        let mut t = 0.0;
        // About two minutes of music a scene, as it was when there were nine.
        while t < 133.0 * ENERGY.len() as f32 {
            let dt = 1.0 / 120.0 + random() * (1.0 / 30.0 - 1.0 / 120.0);
            t += dt;
            let now = (t / 60.0) as u32;
            let new_track = now != track;
            if new_track {
                track = now;
                auto.seed(u64::from(track) * 7919);
            }
            let mood = [0.1, 0.9, 0.4, 0.75, 0.2, 1.0, 0.55][track as usize % 7];
            let jitter = (0.4 + 1.4 * mood) * 6.0 * dt;
            let heard = Heard {
                playing: true,
                hearing: Hearing {
                    loudness: 0.4 + 0.5 * mood,
                    tone: std::array::from_fn(|_| 0.15 + 0.5 * mood + jitter * random()),
                    beat: random() < 6.0 * mood * dt,
                },
                track: new_track,
            };
            if let Some(scene) = auto.step(&heard, dt) {
                journey.push((t as u32, scene, auto.energy()));
                if !shown.contains(&scene) {
                    shown.push(scene);
                }
            }
        }
        assert_eq!(shown.len(), ENERGY.len(), "only {shown:?} in {journey:?}");
    }

    #[test]
    fn a_drop_after_a_break_is_found_as_it_lands() {
        let mut sections = Sections::default();
        let mut found = Vec::new();
        for (i, heard) in song(240.0, 30.0).iter().enumerate() {
            if let Some(cause) = sections.hear(&heard.hearing, DT) {
                found.push((i as f32 * DT, cause));
            }
        }

        assert!(
            found
                .iter()
                .any(|&(at, cause)| cause == Cause::Drop && (90.0..90.6).contains(&at)),
            "{found:?}"
        );

        for boundary in [60.0, 120.0, 150.0, 180.0, 210.0] {
            assert!(
                found
                    .iter()
                    .any(|&(at, _)| at >= boundary && at < boundary + 5.0),
                "nothing found after {boundary}: {found:?}"
            );
        }
    }

    #[test]
    fn a_cover_is_a_seed_and_another_cover_another() {
        let a = vec![10u8; 256 * 256 * 4];
        let mut b = a.clone();
        b[4 * 61 * 100] = 11;
        assert_eq!(fingerprint(&a), fingerprint(&a.clone()));
        assert_ne!(fingerprint(&a), fingerprint(&b));
    }
}
