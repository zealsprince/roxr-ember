//! Spectral flux on the low band, since rox's onset rarely fires on a loud master.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tuning {
    pub fast: f32,
    pub slow: f32,
    pub usual: f32,
    pub jump: f32,
    pub rearm: f32,
    pub min_climb: f32,
    pub usual_floor: f32,
    pub warm: f32,
    pub refractory: f32,
    pub level_gate: (f32, f32),
    pub place_gate: (f32, f32),
    pub weakest: f32,
}

impl Tuning {
    pub const POOL: Tuning = Tuning {
        fast: 0.01,
        slow: 0.1,
        usual: 2.5,
        jump: 2.0,
        rearm: 0.9,
        min_climb: 0.015,
        usual_floor: 0.006,
        warm: 0.5,
        refractory: 0.125,
        level_gate: (0.35, 0.5),
        place_gate: (0.35, 0.55),
        weakest: 0.45,
    };

    pub const SUB: Tuning = Tuning {
        fast: 0.02,
        slow: 0.12,
        usual: 2.5,
        jump: 2.2,
        rearm: 0.9,
        min_climb: 0.04,
        usual_floor: 0.012,
        warm: 0.5,
        refractory: 0.125,
        level_gate: (0.35, 0.5),
        place_gate: (0.35, 0.55),
        weakest: 0.45,
    };

    pub const KIT: Tuning = Tuning {
        fast: 0.015,
        slow: 0.1,
        usual: 2.0,
        jump: 2.5,
        rearm: 0.9,
        min_climb: 0.05,
        usual_floor: 0.015,
        warm: 0.5,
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
    age: f32,
    armed: bool,
    started: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Reading {
    pub low: f32,
    pub level: f32,
    pub place: f32,
    pub onset: bool,
}

impl Beat {
    pub fn with(tuning: Tuning) -> Beat {
        Beat {
            tuning,
            ..Beat::default()
        }
    }

    pub fn step(&mut self, reading: Reading, dt: f32) -> f32 {
        let ease = |tau: f32| 1.0 - (-dt / tau).exp();
        let low = if reading.low.is_finite() {
            reading.low.clamp(0.0, 1.0)
        } else {
            0.0
        };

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

    fn smoothed(raw: impl Iterator<Item = f32>) -> Vec<f32> {
        let mut value = 0.0f32;
        raw.map(|raw| {
            let rate = if raw > value { 21.5 } else { 5.7 };
            value += (raw - value) * (rate * DT).min(1.0);
            value
        })
        .collect()
    }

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

    fn ringing_kicks(bpm: f32, floor: f32, seconds: f32) -> Vec<f32> {
        let period = 60.0 / bpm;
        smoothed((0..(seconds / DT) as usize).map(|i| {
            let since = (i as f32 * DT) % period;
            floor + (0.98 - floor) * (-since / (period * 0.6)).exp()
        }))
    }

    #[test]
    fn a_ringing_kick_train_fires_on_each_kick() {
        let low = ringing_kicks(140.0, 0.85, 10.0);
        let fired = beats(&low, 0.8, 0.8);

        let settled: Vec<usize> = fired.into_iter().filter(|&f| f >= 120).collect();
        let kicks = (8.0 * 140.0 / 60.0) as usize;
        assert!(
            settled.len() + 1 >= kicks && settled.len() <= kicks + 1,
            "{} beats for {kicks} kicks",
            settled.len()
        );
        let fired = settled;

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
        let low = ringing_kicks(140.0, 0.2, 10.0)
            .iter()
            .map(|v| v * 0.4)
            .collect::<Vec<_>>();

        assert!(beats(&low, 0.25, 0.8).is_empty());

        let low = ringing_kicks(140.0, 0.85, 10.0);
        assert!(beats(&low, 0.8, 0.2).is_empty());
    }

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
        let kicks = raw_hits(0.82, 0.12, 0.12, 0.5, 10.0);
        let fired = raw_beats(Tuning::SUB, &kicks, 0.9, 0.8);
        let settled = fired.iter().filter(|&&f| f >= 120).count();
        assert!((15..=17).contains(&settled), "{settled} beats for 16 kicks");

        let held = raw_hits(0.85, 0.0, 0.1, 1.0, 10.0);
        let fired = raw_beats(Tuning::SUB, &held, 0.9, 0.8);
        assert!(fired.len() <= 2, "{} beats on a held note", fired.len());
    }

    #[test]
    fn the_kit_answers_the_backbeat_without_turning_busy() {
        let hats = raw_hits(0.45, 0.3, 0.03, 0.25, 10.0);
        let fired = raw_beats(Tuning::KIT, &hats, 0.9, 0.8);
        let rate = fired.iter().filter(|&&f| f >= 120).count() as f32 / 8.0;
        assert!((2.5..=4.5).contains(&rate), "{rate} a second");

        let busy = raw_hits(0.45, 0.3, 0.03, 0.125, 10.0);
        let fired = raw_beats(Tuning::KIT, &busy, 0.9, 0.8);
        assert!(fired.len() <= 51, "{} in ten seconds", fired.len());

        assert!(raw_beats(Tuning::KIT, &hats, 0.3, 0.8).is_empty());
        assert!(raw_beats(Tuning::KIT, &hats, 0.9, 0.3).is_empty());
    }

    #[test]
    fn an_onset_from_rox_takes_the_beat() {
        let low = ringing_kicks(120.0, 0.85, 4.0);
        let mut beat = Beat::default();
        let mut own = 0;

        for (i, &low) in low.iter().enumerate() {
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
