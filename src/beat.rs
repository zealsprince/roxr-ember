//! A beat of Ember's own, found in the low band. On a loud master rox's
//! onset rarely fires: a kick that rings through most of a beat never jumps
//! far above the band's own average, so dense music throws few bursts.
//!
//! This works on what a renderer has, the band at about 60 values a second
//! after rox has smoothed it. It's spectral flux on one band: how far the
//! band has climbed above its short running average, against how far it
//! usually climbs. A ringing kick still lifts the band a little above where
//! it sat a tenth of a second before, and on a dense track that little is
//! several times the usual. A held tone climbs once and then not at all, so
//! its average flux falls and the floor below keeps it from firing on its
//! own wobble.
//!
//! With rox's spectrum lent, the same detector runs twice more on raw
//! slices of it, tuned for values that come straight from each FFT: once on
//! the sub-bass, for the kick, and once on the top of the kit, for hats and
//! snares.
//!
//! Quiet music mustn't turn busy, so a beat needs the music loud and the
//! band high in its own recent range, the place the wire's adaptation works
//! out.

/// What a detector listens with. [`Tuning::POOL`] is for a band rox has
/// already smoothed, [`Tuning::SUB`] and [`Tuning::KIT`] for slices of the
/// spectrum, which come straight from each FFT.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tuning {
    /// The fast follower's time constant, in seconds: it steadies a
    /// reading's jitter.
    pub fast: f32,
    /// The running average the fast one is measured against, in seconds.
    pub slow: f32,
    /// How long the usual climb is averaged over, in seconds.
    pub usual: f32,
    /// How many times the usual climb fires a beat.
    pub jump: f32,
    /// Under this many times the usual climb, the detector re-arms.
    pub rearm: f32,
    /// The smallest climb that fires, in the reading's own units.
    pub min_climb: f32,
    /// The usual climb never counts as less than this, so a held tone's
    /// ripple isn't blown up into beats.
    pub usual_floor: f32,
    /// How long the detector listens before its first beat, so the
    /// averages have something to stand on.
    pub warm: f32,
    /// The shortest time between two beats, in seconds.
    pub refractory: f32,
    /// The level, as rox sends it, below which there's no beat and above
    /// which the gate is fully open.
    pub level_gate: (f32, f32),
    /// The reading's adapted place below which a climb doesn't count, and
    /// above which it counts in full.
    pub place_gate: (f32, f32),
    /// The weakest pulse a beat sends. The sim fires a burst from 0.15.
    pub weakest: f32,
}

impl Tuning {
    /// The low band as rox sends it, about 60 values a second after its
    /// Response has smoothed it.
    pub const POOL: Tuning = Tuning {
        // rox has already smoothed the band, so this only steadies a
        // frame's jitter.
        fast: 0.01,
        // rox's smoothing spreads a kick's rise over about four frames, and
        // this is a little longer, so the rise shows whole.
        slow: 0.1,
        usual: 2.5,
        jump: 2.0,
        rearm: 0.9,
        // 0.015 is about 0.8 dB on rox's -66 to -12 scale. A kick on a loud
        // master can lift the band by little more than 2 dB once rox has
        // smoothed it.
        min_climb: 0.015,
        usual_floor: 0.006,
        warm: 0.5,
        // Never faster than eight a second.
        refractory: 0.125,
        // 0.35 is about -47 dB of peak.
        level_gate: (0.35, 0.5),
        place_gate: (0.35, 0.55),
        weakest: 0.45,
    };

    /// The sub slice of the spectrum, raw from each FFT about 61 times a
    /// second. An FFT ripples by a couple of dB from one window to the next
    /// on a steady tone, so the follower is slower than the pool's and the
    /// climb a beat needs bigger: up, soft kicks are missed; down, a bass
    /// note's ripple throws flares between the kicks.
    pub const SUB: Tuning = Tuning {
        fast: 0.02,
        slow: 0.12,
        usual: 2.5,
        jump: 2.2,
        rearm: 0.9,
        // About 2 dB: a kick lifts the raw sub by several times that in one
        // window, where the smoothed pool band only creeps up.
        min_climb: 0.04,
        usual_floor: 0.012,
        warm: 0.5,
        refractory: 0.125,
        level_gate: (0.35, 0.5),
        place_gate: (0.35, 0.55),
        weakest: 0.45,
    };

    /// The kit's top, 4 to 16 kHz, raw. Hats and snares are short noise
    /// bursts there, so a hit climbs hard in one window and is gone in a
    /// few. The gaps are longer and the gates higher than the sub's, so the
    /// top flares on the backbeat and the open hats, not every sixteenth:
    /// down, the top of the sphere flickers on a busy kit; up, only the
    /// loudest crashes reach it.
    pub const KIT: Tuning = Tuning {
        fast: 0.015,
        slow: 0.1,
        usual: 2.0,
        jump: 2.5,
        rearm: 0.9,
        min_climb: 0.05,
        usual_floor: 0.015,
        warm: 0.5,
        // Five a second at most, so a sixteenth-note hat line flares about
        // every other hit.
        refractory: 0.2,
        level_gate: (0.4, 0.55),
        place_gate: (0.45, 0.65),
        weakest: 0.4,
    };
}

impl Default for Tuning {
    fn default() -> Tuning {
        Tuning::POOL
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Beat {
    tuning: Tuning,
    fast: f32,
    slow: f32,
    usual: f32,
    since: f32,
    /// Seconds since the first reading.
    age: f32,
    armed: bool,
    started: bool,
}

/// One step's reading of the music, as the detector takes it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Reading {
    /// The low band as rox sent it, 0..1.
    pub low: f32,
    /// The level as rox sent it, 0..1.
    pub level: f32,
    /// The low band after the wire's adaptation, 0..1.
    pub place: f32,
    /// Whether rox's own onset or trigger fired this step.
    pub onset: bool,
}

impl Beat {
    /// A detector listening with `tuning`. The default listens to rox's
    /// smoothed low band.
    pub fn with(tuning: Tuning) -> Beat {
        Beat {
            tuning,
            ..Beat::default()
        }
    }

    /// Moves on by `dt` seconds and returns the pulse this step, 0 for none.
    pub fn step(&mut self, reading: Reading, dt: f32) -> f32 {
        let ease = |tau: f32| 1.0 - (-dt / tau).exp();
        let low = if reading.low.is_finite() {
            reading.low.clamp(0.0, 1.0)
        } else {
            0.0
        };

        // The first reading seeds the averages, or the band climbing from
        // zero at the start would count as a beat.
        let t = self.tuning;
        if !self.started {
            *self = Beat {
                tuning: t,
                fast: low,
                slow: low,
                since: t.refractory,
                armed: true,
                started: true,
                ..Beat::default()
            };
            return 0.0;
        }

        self.since += dt;
        self.age += dt;
        self.fast += (low - self.fast) * ease(t.fast);
        let climb = (self.fast - self.slow).max(0.0);
        self.slow += (self.fast - self.slow) * ease(t.slow);

        let usual = self.usual.max(t.usual_floor);
        self.usual += (climb - self.usual) * ease(t.usual);
        let ratio = climb / usual;

        // rox's onset firing counts as this beat, so the two don't both
        // throw a burst for one kick.
        if reading.onset {
            self.since = 0.0;
            self.armed = false;
            return 0.0;
        }

        if !self.armed {
            self.armed = ratio < t.rearm && self.since >= t.refractory;
            return 0.0;
        }
        if ratio < t.jump || climb < t.min_climb || self.since < t.refractory || self.age < t.warm {
            return 0.0;
        }

        let gate =
            smoothstep(t.level_gate, reading.level) * smoothstep(t.place_gate, reading.place);
        if gate <= 0.0 {
            return 0.0;
        }

        self.since = 0.0;
        self.armed = false;

        // Stronger the further past the jump it went, so a hard kick still
        // throws a bigger burst than a soft one.
        let strength = (t.weakest + (ratio - t.jump) * 0.1).min(1.0);
        strength * gate
    }
}

fn smoothstep((from, to): (f32, f32), x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 60.0;

    /// rox's smoothing at Response 30%: rising at about 21 a second and
    /// falling at about 5.7, as the guide's ends give it.
    fn smoothed(raw: impl Iterator<Item = f32>) -> Vec<f32> {
        let mut value = 0.0f32;
        raw.map(|raw| {
            let rate = if raw > value { 21.5 } else { 5.7 };
            value += (raw - value) * (rate * DT).min(1.0);
            value
        })
        .collect()
    }

    /// Runs the detector over a low band with the level and place held
    /// high, and returns the frames it fired on.
    fn beats(low: &[f32], level: f32, place: f32) -> Vec<usize> {
        let mut beat = Beat::default();
        low.iter()
            .enumerate()
            .filter(|&(_, &low)| {
                beat.step(
                    Reading {
                        low,
                        level,
                        place,
                        onset: false,
                    },
                    DT,
                ) >= 0.15
            })
            .map(|(i, _)| i)
            .collect()
    }

    /// A loud kick that rings through most of the beat at `bpm`: the band
    /// jumps to near 1 and falls only to `floor` before the next one.
    fn ringing_kicks(bpm: f32, floor: f32, seconds: f32) -> Vec<f32> {
        let period = 60.0 / bpm;
        smoothed((0..(seconds / DT) as usize).map(|i| {
            let since = (i as f32 * DT) % period;
            floor + (0.98 - floor) * (-since / (period * 0.6)).exp()
        }))
    }

    #[test]
    fn a_ringing_kick_train_fires_on_each_kick() {
        // 140 bpm, the band never falling under 0.85: rox's onset needs a
        // jump of 0.12 over an average that sits near 0.9, which this
        // never makes.
        let low = ringing_kicks(140.0, 0.85, 10.0);
        let fired = beats(&low, 0.8, 0.8);

        // The band's climb in from silence fills the usual climb for a
        // couple of seconds, so it counts from then.
        let settled: Vec<usize> = fired.into_iter().filter(|&f| f >= 120).collect();
        let kicks = (8.0 * 140.0 / 60.0) as usize;
        assert!(
            settled.len() + 1 >= kicks && settled.len() <= kicks + 1,
            "{} beats for {kicks} kicks",
            settled.len()
        );
        let fired = settled;

        // Each lands within a few frames of its kick.
        let period = 60.0 / 140.0 / DT;
        for frame in &fired {
            let into = (*frame as f32) % period;
            assert!(
                into < 5.0 || into > period - 1.0,
                "a beat {into} frames into the kick"
            );
        }
    }

    #[test]
    fn it_never_fires_faster_than_eight_a_second() {
        // Sixteenth notes at 180 bpm, twelve a second.
        let low = ringing_kicks(720.0, 0.6, 5.0);
        let fired = beats(&low, 0.8, 0.8);

        for pair in fired.windows(2) {
            assert!(
                (pair[1] - pair[0]) as f32 * DT >= Tuning::POOL.refractory - 1e-3,
                "{pair:?}"
            );
        }
        assert!(fired.len() <= 41, "{} beats in five seconds", fired.len());
    }

    #[test]
    fn a_sustained_tone_fires_at_most_once() {
        // A tone comes in and holds, with a little ripple on it.
        let low = smoothed((0..600).map(|i| {
            if i < 60 {
                0.0
            } else {
                0.8 + 0.01 * (i as f32 * 0.7).sin()
            }
        }));

        assert!(beats(&low, 0.8, 0.8).len() <= 1);
    }

    #[test]
    fn silence_never_fires() {
        assert!(beats(&[0.0; 600], 0.0, 0.0).is_empty());
        assert!(beats(&[0.0; 600], 0.9, 0.9).is_empty());
    }

    #[test]
    fn a_single_hit_fires_once() {
        let low = smoothed((0..300).map(|i| {
            let since = (i as f32 - 120.0) * DT;
            if since < 0.0 {
                0.1
            } else {
                0.1 + 0.85 * (-since / 0.3).exp()
            }
        }));
        let fired = beats(&low, 0.8, 0.8);

        assert_eq!(fired.len(), 1, "{fired:?}");
        assert!((120..126).contains(&fired[0]), "{fired:?}");
    }

    #[test]
    fn quiet_music_stays_calm() {
        // The same kick train, but the music is quiet: no beats of its own.
        let low = ringing_kicks(140.0, 0.2, 10.0)
            .iter()
            .map(|v| v * 0.4)
            .collect::<Vec<_>>();

        assert!(beats(&low, 0.25, 0.8).is_empty());

        // Loud, but the band low in its own range: none either.
        let low = ringing_kicks(140.0, 0.85, 10.0);
        assert!(beats(&low, 0.8, 0.2).is_empty());
    }

    /// A raw reading as the spectrum gives it: each FFT as it is, a hit
    /// jumping `by` over `floor` in one window and decaying over `ring`
    /// seconds, every `period`, with the FFT's own ripple of about 2 dB on
    /// top.
    fn raw_hits(floor: f32, by: f32, ring: f32, period: f32, seconds: f32) -> Vec<f32> {
        let mut state = 0x2545_f491_u32;
        (0..(seconds / DT) as usize)
            .map(|i| {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let ripple = ((state >> 8) as f32 / (1 << 24) as f32 - 0.5) * 0.07;
                let since = (i as f32 * DT) % period;
                (floor + by * (-since / ring).exp() + ripple).clamp(0.0, 1.0)
            })
            .collect()
    }

    fn raw_beats(tuning: Tuning, reading: &[f32], level: f32, place: f32) -> Vec<usize> {
        let mut beat = Beat::with(tuning);
        reading
            .iter()
            .enumerate()
            .filter(|&(_, &low)| {
                beat.step(
                    Reading {
                        low,
                        level,
                        place,
                        onset: false,
                    },
                    DT,
                ) >= 0.15
            })
            .map(|(i, _)| i)
            .collect()
    }

    #[test]
    fn the_sub_fires_on_each_raw_kick_and_not_on_the_ripple() {
        // A loud master's kick at 120 bpm: 6 dB over a sub held high.
        let kicks = raw_hits(0.82, 0.12, 0.12, 0.5, 10.0);
        let fired = raw_beats(Tuning::SUB, &kicks, 0.9, 0.8);
        let settled = fired.iter().filter(|&&f| f >= 120).count();
        assert!((15..=17).contains(&settled), "{settled} beats for 16 kicks");

        // A held bass note, ripple and all, fires next to nothing.
        let held = raw_hits(0.85, 0.0, 0.1, 1.0, 10.0);
        let fired = raw_beats(Tuning::SUB, &held, 0.9, 0.8);
        assert!(fired.len() <= 2, "{} beats on a held note", fired.len());
    }

    #[test]
    fn the_kit_answers_the_backbeat_without_turning_busy() {
        // Hats on every eighth at 120 bpm, four a second, short and loud.
        let hats = raw_hits(0.45, 0.3, 0.03, 0.25, 10.0);
        let fired = raw_beats(Tuning::KIT, &hats, 0.9, 0.8);
        let rate = fired.iter().filter(|&&f| f >= 120).count() as f32 / 8.0;
        assert!((2.5..=4.5).contains(&rate), "{rate} a second");

        // Sixteenths, eight a second, flare at most five times a second.
        let busy = raw_hits(0.45, 0.3, 0.03, 0.125, 10.0);
        let fired = raw_beats(Tuning::KIT, &busy, 0.9, 0.8);
        assert!(fired.len() <= 51, "{} in ten seconds", fired.len());

        // The same hats in a quiet passage, or a kit low in its own range,
        // stay dark.
        assert!(raw_beats(Tuning::KIT, &hats, 0.3, 0.8).is_empty());
        assert!(raw_beats(Tuning::KIT, &hats, 0.9, 0.3).is_empty());
    }

    #[test]
    fn an_onset_from_rox_takes_the_beat() {
        let low = ringing_kicks(120.0, 0.85, 4.0);
        let mut beat = Beat::default();
        let mut own = 0;

        for (i, &low) in low.iter().enumerate() {
            // rox's onset fires on each kick's first frame.
            let onset = i % 30 == 1;
            let pulse = beat.step(
                Reading {
                    low,
                    level: 0.8,
                    place: 0.8,
                    onset,
                },
                DT,
            );
            own += usize::from(pulse >= 0.15);
        }

        assert_eq!(own, 0, "Ember's beat doubled rox's onset");
    }
}
