//! Auto, the Scene setting's choice to let Ember pick the scene as the music
//! goes. It changes on a change in the music: a new track, a new section of
//! one, or failing either a few minutes on one scene. It never changes
//! sooner than [`FLOOR`] after the last, lands the change on a beat, and
//! picks a scene that suits how dense and loud the music is, never one of
//! the last two shown.
//!
//! What it hears is what rox sends a renderer: the level, the spectrum's
//! shape and Ember's own beat on it, whether music plays, and the cover
//! line, which comes whenever the track changes. rox sends no tempo, no
//! sections and nothing that names the track, so sections are found here
//! from the music and the journey is seeded by the cover's pixels: one
//! album gives the same seed, and the same song the same sections, so a
//! song played again takes a like journey.
//!
//! Everything here is pure: it's handed the music a step at a time and says
//! when to change and to what.

use crate::drive::{Hearing, TONES};
use crate::mode::Mode;

/// The least time on one scene, in seconds of music played, before a
/// section may move it on. Down, a busy track flicks through the scenes
/// faster than each can build; up, a song shows two or three.
pub const FLOOR: f32 = 45.0;
/// The least time on a scene before a new track moves it on. A track
/// change is the strongest change music makes, so it gets a shorter floor.
pub const TRACK_FLOOR: f32 = 20.0;
/// The most time on one scene: past it the next beat moves it on, so a long
/// ambient piece with no sections still travels.
pub const CEILING: f32 = 150.0;

/// How long a change waits for a beat to land on, in seconds, by what set it
/// off. A drop is its own beat and lands at once; a section found in
/// hindsight waits for the next beat; the ceiling and a new track wait
/// longer, since quiet music may have none.
const PATIENCE_DROP: f32 = 0.3;
const PATIENCE_SHIFT: f32 = 2.5;
const PATIENCE_QUIET: f32 = 4.0;
/// How long a new track plays before Auto changes for it, in seconds, so
/// the scene it picks suits the new track and not the last one's end. Up,
/// the old scene plays further into the new track.
const TRACK_SETTLE: f32 = 3.0;

/// How long one frame of the section finder's memory is, in seconds, and
/// how many of them make the recent stretch and the stretch before it that
/// it's held against. A section shows as the recent stretch sounding unlike
/// the one before, found about the recent stretch's length after it began.
/// Up on the recent, fewer, surer sections found later; down, the finder
/// fires on a fill.
const FRAME: f32 = 0.5;
const RECENT: usize = 4;
const BEFORE: usize = 20;

/// How much a shift in the level counts against a shift in the spectrum's
/// shape: the level in rox's 0..1 window, where 0.1 is 5.4 dB, and the
/// shape's distance in the same units across [`TONES`] bands.
const LOUD_STEP: f32 = 0.06;
const SHAPE_STEP: f32 = 0.05;
/// The novelty a section has to reach at the least, and how far above the
/// track's usual novelty, in its spreads. Up on either, only the biggest
/// changes count; down, a verse's second half is a new section.
const NOVELTY_FLOOR: f32 = 1.4;
const NOVELTY_SPREAD: f32 = 2.0;
/// How long the track's usual novelty looks back, to 1/e in seconds.
const NOVELTY_MEMORY: f32 = 45.0;
/// The shortest time between two sections, in seconds.
const SECTION_GAP: f32 = 8.0;

/// A drop: the bass coming back after a stretch without it. How far the
/// bass band has to jump over its last few seconds, in rox's window, and
/// how much quieter than the stretch before those seconds have to have
/// been. Down, a kick after a fill reads as a drop.
const DROP_BASS: f32 = 0.16;
const DROP_DIP: f32 = 0.03;
/// How fast the drop's bass follows the music, to 1/e in seconds: about a
/// beat, so one kick doesn't count but a bar of them does.
const DROP_EASE: f32 = 0.25;

/// How each scene sits from sparse and calm, 0, to dense and loud, 1. A
/// change goes to the scene nearest the music's own, give or take the
/// seed's pick. Ribbons sits between. Fibres and Loom aren't among them:
/// they're to be replaced, so Auto never goes to them, though either can
/// still be picked in the Scene setting.
const ENERGY: [(Mode, f32); 9] = [
    (Mode::Rings, 0.15),
    (Mode::Ink, 0.2),
    (Mode::Ribbons, 0.5),
    (Mode::Head, 0.6),
    (Mode::Circuit, 0.7),
    (Mode::Row, 0.75),
    (Mode::Vortex, 0.8),
    (Mode::Jets, 0.85),
    (Mode::Blasts, 0.95),
];
/// The scenes Auto goes to.
pub const SCENES: [Mode; ENERGY.len()] = {
    let mut scenes = [Mode::Jets; ENERGY.len()];
    let mut i = 0;
    while i < ENERGY.len() {
        scenes[i] = ENERGY[i].0;
        i += 1;
    }
    scenes
};

/// As a backdrop, how much longer each scene stays than [`FLOOR`],
/// [`TRACK_FLOOR`] and [`CEILING`] say, so the picture behind the panels
/// changes about half as often. And the scenes it never picks there:
/// Circuit, whose fine tracks flicker under text and whose changes cut to
/// dark, Row, whose meter stands along the bottom of the frame, where a
/// backdrop is least sure to show, and Blasts, whose flashes and shoved
/// smoke under text pull the eye off the panels.
const CALM_STAY: f32 = 2.0;
const CALM_SKIPS: [Mode; 3] = [Mode::Circuit, Mode::Row, Mode::Blasts];

/// How far the seed's pick may outweigh the fit, in the same units. Up, the
/// journey wanders further from the music's mood; zero, it's the nearest
/// fit every time and repeats one round.
const WANDER: f32 = 0.35;
/// How much a scene not shown for a while counts in its favour, at most,
/// and over how many changes that builds. Up, the journey goes round every
/// scene before it comes back to a favourite; zero, a mood's nearest few
/// take turns and the rest are seldom seen.
const RESTED: f32 = 0.5;
const REST_CHANGES: f32 = 12.0;

/// How long the music's mood is measured over, to 1/e in seconds: about
/// the stretch a change is picked for. After a new track it's the mean of
/// what has played of it until it's had this long.
const MOOD_EASE: f32 = 3.0;
/// The spectrum's climb a second, from calm to busy, and its mean from thin
/// to full, in rox's window: a slow ambient piece climbs about 0.5 a second
/// and a chiptune's arpeggios 1.7. Down on either end, more music counts
/// as busy and the busy scenes come round more.
const BUSY: (f32, f32) = (0.5, 1.6);
const FULL: (f32, f32) = (0.2, 0.6);

/// What a step of music gives Auto.
#[derive(Clone, Copy, Debug, Default)]
pub struct Heard {
    pub playing: bool,
    pub hearing: Hearing,
    /// A new track began this step.
    pub track: bool,
}

/// What found a moment to change on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cause {
    /// The bass came back after a break: the change lands on it.
    Drop,
    /// The music has sounded unlike what came before it for a few seconds.
    Shift,
    /// A new track.
    Track,
    /// Too long on one scene.
    Ceiling,
}

/// One frame of the section finder's memory.
#[derive(Clone, Copy, Debug, Default)]
struct Frame {
    loud: f32,
    tone: [f32; TONES],
}

/// Finds the sections of a track as it plays.
#[derive(Clone, Debug, Default)]
pub struct Sections {
    /// The frame being gathered and how much of it is in.
    gathering: Frame,
    gathered: f32,
    frames: std::collections::VecDeque<Frame>,
    /// The novelty at the last frame and the one before, and the track's
    /// usual novelty and its spread.
    novelty: f32,
    rising: bool,
    usual: f32,
    spread: f32,
    /// Seconds since the last section, and since the last drop: a drop
    /// may come soon after the break that led into it was found.
    since: f32,
    since_drop: f32,
    /// The bass, the level and how full the spectrum is, each eased over a
    /// beat.
    bass: f32,
    short_loud: f32,
    short_full: f32,
}

impl Sections {
    /// Takes in a step of the music, `dt` seconds, while it plays, and says
    /// whether a section begins here.
    pub fn hear(&mut self, hearing: &Hearing, dt: f32) -> Option<Cause> {
        let ease = |tau: f32| 1.0 - (-dt / tau).exp();
        self.since += dt;
        self.since_drop += dt;
        let full = hearing.tone.iter().sum::<f32>() / TONES as f32;
        self.bass += (hearing.tone[0] - self.bass) * ease(DROP_EASE);
        self.short_loud += (hearing.loudness - self.short_loud) * ease(DROP_EASE);
        self.short_full += (full - self.short_full) * ease(DROP_EASE);

        // A drop is heard as it lands, against the frames already in.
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

    /// The novelty as it stands: how unlike the stretch before it the
    /// recent stretch sounds, in steps.
    pub fn novelty(&self) -> f32 {
        self.novelty
    }

    /// The stretches' means, the recent one and the one before, once the
    /// memory is full.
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

    /// Whether the novelty has just peaked over the track's usual: a frame
    /// ago it was the highest it got.
    fn shifted(&mut self) -> bool {
        let Some((recent, before)) = self.stretches() else {
            return false;
        };

        // The shape is each stretch's bands less their mean, so a change of
        // loudness alone counts once, in the level.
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

    /// Whether the bass has just come back after a quieter stretch, with
    /// the music as loud and as full as before the stretch: a break's own
    /// hits, and an outro's bass coming in under a thinner sound, aren't
    /// drops.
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

    /// A new track: its sections start from nothing.
    pub fn forget(&mut self) {
        *self = Sections::default();
    }
}

/// A change waiting for a beat to land on.
#[derive(Clone, Copy, Debug)]
struct Pending {
    cause: Cause,
    waited: f32,
}

/// The scene Auto shows and when it moves on.
#[derive(Clone, Debug)]
pub struct Auto {
    sections: Sections,
    scene: Mode,
    /// The two scenes before this one, newest first.
    before: [Option<Mode>; 2],
    /// Seconds of music on this scene.
    held: f32,
    pending: Option<Pending>,
    /// The journey's seed and how many changes it has made since it was
    /// seeded, and how many changes ago each scene, in [`Mode::ALL`]'s
    /// order, last showed.
    seed: u64,
    changes: u32,
    rested: [u32; Mode::ALL.len()],
    /// Beats a second, eased; how much the spectrum climbs a second,
    /// eased, which is how busy the music is; how full the spectrum is,
    /// eased; and the last step's spectrum.
    density: f32,
    flux: f32,
    fullness: f32,
    tone: [f32; TONES],
    /// How long the mood has been measured since a new track.
    measured: f32,
    /// What changed the scene last, for the log.
    last: Option<Cause>,
    /// Whether it picks for the backdrop: slower, and never a skipped scene.
    calm: bool,
}

impl Auto {
    /// Auto showing `scene`, which it stays on until the music moves it.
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

    /// Picks for the backdrop, gently, or for a panel.
    pub fn set_calm(&mut self, on: bool) {
        self.calm = on;
    }

    /// How much longer than a panel's each scene stays.
    fn stay(&self) -> f32 {
        if self.calm { CALM_STAY } else { 1.0 }
    }

    pub fn scene(&self) -> Mode {
        self.scene
    }

    /// What set off the last change.
    pub fn cause(&self) -> Option<Cause> {
        self.last
    }

    /// The section finder, for measuring it.
    pub fn sections(&self) -> &Sections {
        &self.sections
    }

    /// Takes up from `scene`, as when Auto is picked while a scene shows,
    /// counting it as just arrived.
    pub fn show(&mut self, scene: Mode) {
        if scene != self.scene {
            self.before = [Some(self.scene), self.before[0]];
            self.scene = scene;
        }
        self.held = 0.0;
        self.pending = None;
    }

    /// A new cover, or none: the seed the journey picks by from here. The
    /// same cover gives the same picks.
    pub fn seed(&mut self, seed: u64) {
        if seed != self.seed {
            self.seed = seed;
            self.changes = 0;
        }
    }

    /// One step of `dt` seconds. Returns the scene to change to now, if it's
    /// time.
    pub fn step(&mut self, heard: &Heard, dt: f32) -> Option<Mode> {
        // Paused or stopped, nothing moves, and a change that was waiting
        // for a beat is let go: the music resumes where it was, and so does
        // the scene.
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
            // The journey starts over with the track, so a song begins the
            // same way whatever played before it.
            self.changes = 0;
            // A change still waiting for a beat from the last track's end
            // waits for this one to settle instead: in rox one found at a
            // track's last section landed 2.5 s into the next on the old
            // track's mood.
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
        // A drop lands on the step that found it, which is its beat; a new
        // track lets the track settle first.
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

    /// Waits for a beat to change on, unless a change already waits: the
    /// first cause stands, but a drop takes over from any other, since it's
    /// its own beat.
    fn wait(&mut self, cause: Cause) {
        match &mut self.pending {
            Some(pending) if cause == Cause::Drop => pending.cause = cause,
            Some(_) => {}
            None => {
                self.pending = Some(Pending { cause, waited: 0.0 });
            }
        }
    }

    /// The music's mood as it's measured: beats a second, how much the
    /// spectrum climbs a second, and how full it is.
    pub fn mood(&self) -> (f32, f32, f32) {
        (self.density, self.flux, self.fullness)
    }

    /// How busy and full the music is now, 0..1. The level is no use for
    /// this: a mastered track sits at the top of rox's window whether it's
    /// a ballad or a drop. How much the spectrum climbs a second is how
    /// busy it is, and its mean how much of it sounds.
    pub fn energy(&self) -> f32 {
        let busy = ((self.flux - BUSY.0) / (BUSY.1 - BUSY.0)).clamp(0.0, 1.0);
        let full = ((self.fullness - FULL.0) / (FULL.1 - FULL.0)).clamp(0.0, 1.0);
        0.6 * busy + 0.4 * full
    }

    /// The next scene: the nearest fit to the music's energy, give or take
    /// the seed's pick, never this one or the two before.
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

/// A number in 0..1 the seed picks for `mode` at the `change`th change.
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

/// A cover's pixels as a seed: the same picture gives the same seed. Every
/// 61st pixel is enough to tell two covers apart.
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

    /// Music for `seconds`: a verse, then a louder chorus with more bass and
    /// brighter highs, and so on in turns of `section` seconds, with a beat
    /// every half second and a break before every second chorus.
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

    /// Runs `music` through Auto, returning each change's second and scene.
    fn run(auto: &mut Auto, music: &[Heard]) -> Vec<(f32, Mode)> {
        music
            .iter()
            .enumerate()
            .filter_map(|(i, heard)| auto.step(heard, DT).map(|m| (i as f32 * DT, m)))
            .collect()
    }

    #[test]
    fn it_never_goes_to_fibres_or_loom() {
        for seed in 0..8 {
            let mut auto = Auto::new(Mode::Jets);
            auto.seed(seed);
            let changes = run(&mut auto, &song(1800.0, 20.0));
            assert!(changes.len() > 10);
            assert!(
                changes
                    .iter()
                    .all(|(_, m)| !matches!(m, Mode::Fibres | Mode::Loom)),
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

        // A new track with no beat: the change lands once the track has
        // settled and waited its patience, not at the shift's.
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
        let mut auto = Auto::new(Mode::Loom);
        let mut music = song(300.0, 30.0);
        for heard in &mut music {
            heard.playing = false;
        }
        assert!(run(&mut auto, &music).is_empty());

        // Paused partway, it carries on from where it was when the music
        // comes back: a pause doesn't count towards the floor.
        let mut auto = Auto::new(Mode::Loom);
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
        assert_eq!(auto.scene(), Mode::Loom);
        assert!(auto.held < FLOOR);
    }

    #[test]
    fn a_new_track_moves_it_on_after_the_track_floor_and_lands_on_a_beat() {
        let mut auto = Auto::new(Mode::Fibres);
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

        // Too soon after the last change, a new track holds.
        let mut auto = Auto::new(Mode::Fibres);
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
        // Dense: a full spectrum that flickers a band's worth a step.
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
        // A minute a track for twenty minutes, each its own seed and mood,
        // as the stress run's Auto scenario plays it.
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
        while t < 1200.0 {
            // The step jitters as the stress run's does.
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
        // The break before the second chorus ends at 90 s, the chorus's
        // first beat landing on it.
        assert!(
            found
                .iter()
                .any(|&(at, cause)| cause == Cause::Drop && (90.0..90.6).contains(&at)),
            "{found:?}"
        );
        // Every change of part is found, within a few seconds of it.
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
