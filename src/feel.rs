use crate::drive::{Hearing, TONES};

/// Ember steps at 60 Hz (`RATE` in main.rs and the preview's `DT`), and the lags below count those steps.
const STEPS_A_SECOND: f32 = 60.0;

const WINDOW: usize = 480;
const LAGS: (usize, usize) = (18, 60);
const FINE: f32 = 0.1;

/// Centre and width in octaves, against half and double: 130 and 1 halved 184 and up, and doubled a 60 with offbeat hats.
const PRIOR: (f32, f32) = (160.0, 1.5);

const BLUR: [f32; 5] = [1.0, 2.0, 3.0, 2.0, 1.0];

const EVERY: usize = 15;
/// Twice the longest lag needs about as much again behind it: at 180, r at 110 read 1.19 of r[0] and a waltz's bar won.
const WARM: usize = 225;

const AUDIBLE: f32 = 0.3;
const FORGET: f32 = 3.0;

const CLEAR: f32 = 0.12;

const SAME: f32 = 0.06;
const FOLLOW: f32 = 0.3;
const RIVAL_HOLDS: f32 = 2.5;

#[derive(Clone, Debug)]
pub struct Tempo {
    flux: Vec<f32>,
    at: usize,
    filled: usize,
    last: [f32; TONES],
    fresh: bool,
    since: usize,
    owed: f32,
    pending: f32,
    quiet: f32,
    bpm: Option<f32>,
    rival: Option<(f32, f32)>,
    latest: f32,
}

impl Default for Tempo {
    fn default() -> Tempo {
        Tempo {
            flux: vec![0.0; WINDOW],
            at: 0,
            filled: 0,
            last: [0.0; TONES],
            fresh: true,
            since: 0,
            owed: 0.0,
            pending: 0.0,
            quiet: 0.0,
            bpm: None,
            rival: None,
            latest: 0.0,
        }
    }
}

impl Tempo {
    /// A tempo heard before a restart. Estimates at it or an octave from it follow it, and
    /// one that isn't kin still takes over as a rival does.
    pub fn starting_from(bpm: f32) -> Tempo {
        Tempo {
            bpm: Some(bpm),
            ..Tempo::default()
        }
    }

    pub fn bpm(&self) -> Option<f32> {
        self.bpm
    }

    pub fn flux(&self) -> f32 {
        self.latest
    }

    pub fn hear(&mut self, hearing: &Hearing, playing: bool, dt: f32) {
        if playing && hearing.loudness >= AUDIBLE {
            self.quiet = 0.0;
        } else {
            self.quiet += dt.max(0.0);
        }
        if self.quiet > FORGET {
            *self = Tempo::default();
            return;
        }
        // The quiet between hits is still time: skipping it shortened every lag, and a 96 kick quiet 17% of the time read 116.
        if !playing {
            self.latest = 0.0;
            return;
        }

        let mut flux = 0.0;
        for (tone, last) in hearing.tone.iter().zip(&mut self.last) {
            let tone = if tone.is_finite() { *tone } else { 0.0 };
            flux += (tone - *last).max(0.0);
            *last = tone;
        }
        // The first frame after silence rises from nothing, which isn't an onset.
        if std::mem::take(&mut self.fresh) {
            flux = 0.0;
        }
        self.latest = flux;

        // Lags count 1/60 s slots of dt, not calls: a 96 heard 50 times a second read 115.
        self.pending += flux;
        self.owed = (self.owed + dt.max(0.0) * STEPS_A_SECOND).min(WINDOW as f32);
        while self.owed >= 0.5 {
            self.owed -= 1.0;
            self.flux[self.at] = std::mem::take(&mut self.pending);
            self.at = (self.at + 1) % WINDOW;
            self.filled = (self.filled + 1).min(WINDOW);
            self.since += 1;
        }

        if self.filled >= WARM && self.since >= EVERY {
            self.since = 0;
            if let Some(found) = self.estimate() {
                self.settle(found);
            }
        }
    }

    fn estimate(&self) -> Option<f32> {
        let n = self.filled;
        let start = (self.at + WINDOW - n) % WINDOW;
        let raw: Vec<f32> = (0..n).map(|i| self.flux[(start + i) % WINDOW]).collect();

        // A one-step onset falls between whole lags at most tempos and loses to a rhythm that lands on them.
        let series: Vec<f32> = (0..n)
            .map(|i| {
                let (mut sum, mut weights) = (0.0, 0.0);
                for (k, w) in BLUR.iter().enumerate() {
                    if let Some(v) = (i + k).checked_sub(BLUR.len() / 2).and_then(|j| raw.get(j)) {
                        sum += v * w;
                        weights += w;
                    }
                }
                sum / weights
            })
            .collect();
        let mean = series.iter().sum::<f32>() / n as f32;
        let x: Vec<f32> = series.iter().map(|v| v - mean).collect();

        let most = (2 * LAGS.1).min(n - 1);
        let r: Vec<f32> = (0..=most)
            .map(|lag| {
                let sum: f32 = x[..n - lag].iter().zip(&x[lag..]).map(|(a, b)| a * b).sum();
                sum / (n - lag) as f32
            })
            .collect();
        if r[0] <= 1e-9 {
            return None;
        }

        // Linear steps cut the top off a peak between whole lags, which handed 176 to 88: r 0.93 at 20, 0.99 at 41.
        let at = |lag: f32| {
            let i = lag.floor() as isize;
            let t = lag - i as f32;
            let p = |k: isize| r[k.clamp(0, most as isize) as usize];
            let (a, b, c, d) = (p(i - 1), p(i), p(i + 1), p(i + 2));
            let bend = 2.0 * a - 5.0 * b + 4.0 * c - d + t * (3.0 * (b - c) + d - a);
            b + 0.5 * t * (c - a + t * bend)
        };
        let score = |lag: f32| {
            let bpm = 60.0 * STEPS_A_SECOND / lag;
            let octaves = (bpm / PRIOR.0).log2() / PRIOR.1;
            let prior = (-0.5 * octaves * octaves).exp();
            // Offbeat hats make a pulse at half the beat, and three of those can outscore two.
            let threes = (at(lag / 3.0) - at(lag / 2.0)).max(0.0);
            prior * (at(lag) + 0.5 * at(2.0 * lag) - threes)
        };

        let longest = LAGS.1.min(most / 2) as f32;
        let scores: Vec<(f32, f32)> = (0..)
            .map(|i| LAGS.0 as f32 + i as f32 * FINE)
            .take_while(|lag| *lag <= longest)
            .map(|lag| (lag, score(lag)))
            .collect();
        let (i, &(best, top)) = scores
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.1.total_cmp(&b.1.1))?;
        if at(best) / r[0] < CLEAR || top <= 0.0 {
            return None;
        }

        // A parabola through the peak's neighbours finds it between grid points.
        let side = |i: Option<usize>| i.and_then(|i| scores.get(i)).map_or(top, |s| s.1);
        let (left, right) = (side(i.checked_sub(1)), side(Some(i + 1)));
        let bend = left - 2.0 * top + right;
        let shift = if bend < 0.0 {
            (0.5 * (left - right) / bend).clamp(-0.5, 0.5)
        } else {
            0.0
        };
        Some(60.0 * STEPS_A_SECOND / (best + shift * FINE))
    }

    fn settle(&mut self, found: f32) {
        let Some(now) = self.bpm else {
            self.bpm = Some(found);
            return;
        };

        if let Some(kin) = kin(found, now) {
            self.bpm = Some(now + (kin - now) * FOLLOW);
            self.rival = None;
            return;
        }

        let held = EVERY as f32 / STEPS_A_SECOND;
        self.rival = match self.rival {
            Some((rival, age)) if kin(found, rival).is_some() => {
                if age + held >= RIVAL_HOLDS {
                    self.bpm = Some(found);
                    None
                } else {
                    Some((rival, age + held))
                }
            }
            _ => Some((found, held)),
        };
    }
}

/// rox's number, at the octave Ember hears when they're half or double apart: both err by octaves.
pub fn trusted(told: Option<f32>, heard: Option<f32>) -> Option<f32> {
    let Some(told) = told.filter(|bpm| bpm.is_finite() && *bpm > 0.0) else {
        return heard;
    };

    let octave = heard.and_then(|heard| {
        [told * 2.0, told / 2.0]
            .into_iter()
            .find(|v| (heard / v - 1.0).abs() < SAME)
    });
    Some(octave.unwrap_or(told))
}

/// A fast waltz's beat and bar score within a few percent: before threes were kin, one took over from the other at 29 s.
fn kin(found: f32, now: f32) -> Option<f32> {
    [found, found * 2.0, found / 2.0, found * 3.0, found / 3.0]
        .into_iter()
        .find(|v| (v / now - 1.0).abs() < SAME)
}

const TEMPO: (f32, f32) = (85.0, 165.0);
const LOUD: (f32, f32) = (0.7, 0.97);
const ONSETS: (f32, f32) = (0.5, 4.0);
const CHANGE: (f32, f32) = (0.03, 0.25);

const WEIGHTS: [f32; 4] = [0.3, 0.25, 0.2, 0.25];

pub const RANGE: (f32, f32) = (20.0, 85.0);

const STAT_EASE: f32 = 2.0;
const WILD_EASE: f32 = 1.5;

#[derive(Clone, Copy, Debug)]
pub struct Feel {
    heard: f32,
    loud: f32,
    onsets: f32,
    change: f32,
    wild: f32,
}

impl Default for Feel {
    fn default() -> Feel {
        Feel {
            heard: 0.0,
            loud: 0.0,
            onsets: 0.0,
            change: 0.0,
            wild: crate::settings::WILD,
        }
    }
}

impl Feel {
    pub fn wild(&self) -> f32 {
        self.wild
    }

    /// Holds still while nothing plays, so a pause doesn't drift the picture calm.
    pub fn step(&mut self, hearing: &Hearing, flux: f32, playing: bool, bpm: Option<f32>, dt: f32) {
        let loudness = if hearing.loudness.is_finite() {
            hearing.loudness.clamp(0.0, 1.0)
        } else {
            0.0
        };
        if !playing || loudness < AUDIBLE || dt.is_nan() || dt <= 0.0 {
            return;
        }

        // A running mean at first, so the averages start from the music rather than from zero.
        self.heard += dt;
        let heard = self.heard;
        let ease = |tau: f32| 1.0 - (-dt / tau).exp();
        let mean = |tau: f32| ease(tau).max(dt / heard);
        let beat = if hearing.beat { 1.0 / dt } else { 0.0 };
        self.loud += (loudness - self.loud) * mean(STAT_EASE);
        self.onsets += (beat - self.onsets) * mean(STAT_EASE);
        self.change += (flux.max(0.0) - self.change) * mean(STAT_EASE);

        let parts = [
            bpm.filter(|b| b.is_finite()).map(|b| smoothstep(TEMPO, b)),
            Some(smoothstep(LOUD, self.loud)),
            Some(smoothstep(ONSETS, self.onsets)),
            Some(smoothstep(CHANGE, self.change)),
        ];
        let (mut sum, mut weights) = (0.0, 0.0);
        for (part, weight) in parts.iter().zip(WEIGHTS) {
            if let Some(part) = part {
                sum += part * weight;
                weights += weight;
            }
        }
        let energy = sum / weights;

        let goal = RANGE.0 + (RANGE.1 - RANGE.0) * energy;
        self.wild += (goal - self.wild) * ease(WILD_EASE);
    }

    pub fn describe(&self, bpm: Option<f32>) -> String {
        format!(
            "wild {:.0} from tempo {}, loudness {:.2}, {:.1} onsets a second, change {:.3}",
            self.wild,
            bpm.map_or("unheard".into(), |b| format!("{b:.0}")),
            self.loud,
            self.onsets,
            self.change
        )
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

    fn kicks(bpm: f32, i: usize) -> Hearing {
        let period = 60.0 / bpm;
        let since = (i as f32 * DT) % period;
        let strike = (-since / 0.08).exp();
        let mut tone = [0.2; TONES];
        tone[0] = 0.3 + 0.6 * strike;
        tone[1] = 0.3 + 0.4 * strike;
        Hearing {
            loudness: 0.9,
            tone,
            beat: since < DT,
        }
    }

    fn listen(
        tempo: &mut Tempo,
        seconds: f32,
        mut hearing: impl FnMut(usize) -> Hearing,
    ) -> Vec<Option<f32>> {
        (0..(seconds / DT) as usize)
            .map(|i| {
                tempo.hear(&hearing(i), true, DT);
                tempo.bpm()
            })
            .collect()
    }

    #[test]
    fn a_tempo_from_before_a_restart_keeps_its_octave() {
        let mut tempo = Tempo::starting_from(176.0);
        assert_eq!(tempo.bpm(), Some(176.0));

        for _ in 0..40 {
            tempo.settle(88.5);
        }
        let held = tempo.bpm().unwrap();
        assert!((held - 177.0).abs() < 0.5, "{held}");

        // Another track's tempo isn't kin, and wins once it has held as long as any rival.
        let steps = (RIVAL_HOLDS / (EVERY as f32 / STEPS_A_SECOND)).ceil() as usize;
        for _ in 0..steps {
            tempo.settle(120.0);
        }
        assert_eq!(tempo.bpm(), Some(120.0));
    }

    #[test]
    fn a_steady_kick_settles_on_its_tempo_within_a_few_seconds() {
        for bpm in [96.0, 120.0, 128.0, 140.0, 174.0] {
            let mut tempo = Tempo::default();
            let heard = listen(&mut tempo, 12.0, |i| kicks(bpm, i));

            let at = |s: f32| heard[(s / DT) as usize - 1];
            let early = at(4.0).unwrap_or_else(|| panic!("nothing at {bpm} after four seconds"));
            assert!((early / bpm - 1.0).abs() < 0.04, "{early} for {bpm}");
            for s in [6.0, 8.0, 10.0, 12.0] {
                let got = at(s).expect("a tempo");
                assert!((got / bpm - 1.0).abs() < 0.03, "{got} for {bpm} at {s} s");
            }
        }
    }

    #[test]
    fn one_step_onsets_with_offbeat_hats_find_the_kick() {
        for bpm in [120.0, 128.0, 140.0, 174.0] {
            let period = 60.0 / bpm;
            let mut tempo = Tempo::default();
            let mut was = 0.0;
            let heard = listen(&mut tempo, 10.0, |i| {
                let t = i as f32 * DT;
                let kick = (t / period).floor() != ((t - DT) / period).floor();
                let hat = ((t + period / 2.0) / period).floor()
                    != ((t - DT + period / 2.0) / period).floor();
                let mut tone = [0.2; TONES];
                if kick {
                    tone[0] = 0.9;
                }
                if hat {
                    tone[7] = 0.5;
                }
                let beat = kick && was == 0.0;
                was = if kick { 1.0 } else { 0.0 };
                Hearing {
                    loudness: 0.9,
                    tone,
                    beat,
                }
            });
            let got = heard.last().unwrap().expect("a tempo");
            assert!((got / bpm - 1.0).abs() < 0.03, "{got} for {bpm}");
        }
    }

    #[test]
    fn it_never_jumps_an_octave_once_settled() {
        for bpm in [87.0, 120.0, 174.0] {
            let mut tempo = Tempo::default();
            let heard = listen(&mut tempo, 30.0, |i| {
                // Every other kick drops out now and then, the way a half-time bar does.
                let mut hearing = kicks(bpm, i);
                let beat = ((i as f32 * DT) * bpm / 60.0) as usize;
                if (beat / 16) % 2 == 1 && beat % 2 == 1 {
                    hearing.tone = [0.2; TONES];
                    hearing.tone[0] = 0.3;
                    hearing.beat = false;
                }
                hearing
            });
            let settled: Vec<f32> = heard[(5.0 / DT) as usize..]
                .iter()
                .flatten()
                .copied()
                .collect();
            let (low, high) = settled
                .iter()
                .fold((f32::MAX, 0.0f32), |(l, h), &v| (l.min(v), h.max(v)));
            assert!(high / low < 1.1, "{bpm}: from {low} to {high}");
        }
    }

    #[derive(Clone, Copy)]
    struct Drum {
        tones: (usize, usize),
        peak: f32,
        fall: f32,
    }

    const KICK: Drum = Drum {
        tones: (0, 2),
        peak: 0.9,
        fall: 1.5,
    };
    const SNARE: Drum = Drum {
        tones: (2, 6),
        peak: 0.75,
        fall: 3.0,
    };
    const HAT: Drum = Drum {
        tones: (6, 7),
        peak: 0.6,
        fall: 10.0,
    };

    /// A bar of `beats`, each drum struck at its offsets in beats, and the tempos a listener would take for it.
    struct Groove {
        name: &'static str,
        beats: f32,
        parts: &'static [(Drum, &'static [f32])],
        heard_as: &'static [f32],
    }

    const FOUR: Groove = Groove {
        name: "four on the floor",
        beats: 1.0,
        parts: &[(KICK, &[0.0]), (HAT, &[0.5])],
        heard_as: &[1.0],
    };
    const KICKS: Groove = Groove {
        name: "a kick on every beat",
        beats: 1.0,
        parts: &[(KICK, &[0.0])],
        heard_as: &[1.0],
    };
    // The backbeat of these lands every other beat, so half the tempo is a fair hearing of them.
    const SWUNG: Groove = Groove {
        name: "swung",
        beats: 4.0,
        parts: &[
            (KICK, &[0.0, 2.0]),
            (SNARE, &[1.0, 3.0]),
            (HAT, &[0.0, 0.667, 1.0, 1.667, 2.0, 2.667, 3.0, 3.667]),
        ],
        heard_as: &[1.0, 0.5],
    };
    const HALF: Groove = Groove {
        name: "half-time",
        beats: 4.0,
        parts: &[
            (KICK, &[0.0]),
            (SNARE, &[2.0]),
            (HAT, &[0.0, 0.5, 1.0, 1.5, 2.0, 2.5, 3.0, 3.5]),
        ],
        heard_as: &[1.0, 0.5],
    };
    const SPARSE: Groove = Groove {
        name: "a kick on one and three",
        beats: 4.0,
        parts: &[(KICK, &[0.0, 2.0])],
        heard_as: &[1.0, 0.5],
    };
    const BUSY: Groove = Groove {
        name: "sixteenth hats",
        beats: 4.0,
        parts: &[
            (KICK, &[0.0, 2.0]),
            (SNARE, &[1.0, 3.0]),
            (
                HAT,
                &[
                    0.0, 0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 1.75, 2.0, 2.25, 2.5, 2.75, 3.0, 3.25,
                    3.5, 3.75,
                ],
            ),
        ],
        heard_as: &[1.0, 0.5],
    };
    // A fast waltz is counted one to the bar.
    const THREE: Groove = Groove {
        name: "in three",
        beats: 3.0,
        parts: &[(KICK, &[0.0]), (HAT, &[1.0, 2.0])],
        heard_as: &[1.0, 1.0 / 3.0],
    };

    /// Levels on rox's 0 to 1 scale are decibels, so a struck drum fades in a straight line.
    fn play(groove: &Groove, bpm: f32, gain: f32, t: f32) -> Hearing {
        let beat = 60.0 / bpm;
        let bar = groove.beats * beat;
        let mut tone = [0.0f32; TONES];
        for (drum, offsets) in groove.parts {
            let since = offsets
                .iter()
                .map(|o| (t - o * beat).rem_euclid(bar))
                .fold(f32::MAX, f32::min);
            let level = (drum.peak + gain - drum.fall * since).max(0.0) * (since / 0.03).min(1.0);
            for v in &mut tone[drum.tones.0..=drum.tones.1] {
                *v = v.max(level);
            }
        }

        Hearing {
            loudness: tone.iter().copied().fold(0.0, f32::max),
            tone,
            beat: false,
        }
    }

    /// A minute of the groove heard `rate` times a second: every estimate, and the time of each.
    fn a_minute(groove: &Groove, bpm: f32, gain: f32, rate: f32) -> Vec<(f32, Option<f32>)> {
        let mut tempo = Tempo::default();
        (0..(60.0 * rate) as usize)
            .map(|i| {
                let t = i as f32 / rate;
                tempo.hear(&play(groove, bpm, gain, t), true, 1.0 / rate);
                (t, tempo.bpm())
            })
            .collect()
    }

    /// Settled within four seconds on a tempo the groove can be heard at, and never left it by more than 2%.
    fn settles(groove: &Groove, bpm: f32) -> Result<f32, String> {
        let heard = a_minute(groove, bpm, 0.0, 60.0);
        let name = groove.name;

        let Some((_, Some(last))) = heard.last().copied() else {
            return Err(format!("{name} at {bpm}: no tempo"));
        };
        if !groove
            .heard_as
            .iter()
            .any(|m| (last / (bpm * m) - 1.0).abs() <= 0.02)
        {
            return Err(format!("{name} at {bpm}: {last:.1}"));
        }

        for &(t, got) in heard.iter().filter(|(t, _)| *t >= 4.0) {
            match got {
                Some(got) if (got / last - 1.0).abs() <= 0.02 => {}
                _ => {
                    return Err(format!(
                        "{name} at {bpm}: {got:?} at {t:.1} s, then {last:.1}"
                    ));
                }
            }
        }
        Ok(last)
    }

    fn sweep(cases: &[(&Groove, f32)]) {
        let wrong: Vec<String> = cases
            .iter()
            .filter_map(|(groove, bpm)| settles(groove, *bpm).err())
            .collect();
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    #[test]
    fn grooves_across_the_range_settle_on_a_tempo_a_listener_would_take() {
        sweep(&[
            (&FOUR, 60.0),
            (&FOUR, 96.0),
            (&FOUR, 140.0),
            (&FOUR, 176.0),
            (&FOUR, 200.0),
            (&SWUNG, 96.0),
            (&HALF, 80.0),
            (&HALF, 150.0),
            (&THREE, 110.0),
            (&THREE, 196.0),
            (&SPARSE, 150.0),
            (&BUSY, 64.0),
            (&BUSY, 174.0),
        ]);
    }

    /// `cargo test --lib feel -- --ignored`
    #[test]
    #[ignore = "a minute of music for each of 80 cases"]
    fn every_groove_from_60_to_200() {
        let mut cases: Vec<(&Groove, f32)> = (60..=200)
            .step_by(4)
            .map(|bpm| (&FOUR, bpm as f32))
            .collect();
        for groove in [&KICKS, &SWUNG, &HALF, &THREE, &BUSY] {
            for bpm in [64.0, 80.0, 96.0, 110.0, 128.0, 150.0, 174.0, 196.0] {
                cases.push((groove, bpm));
            }
        }
        for bpm in [128.0, 150.0, 174.0, 196.0] {
            cases.push((&SPARSE, bpm));
        }
        sweep(&cases);
    }

    #[test]
    fn a_kick_slower_than_the_slowest_lag_gives_no_tempo_rather_than_a_wrong_one() {
        for bpm in [64.0, 80.0, 96.0, 110.0] {
            let heard = a_minute(&SPARSE, bpm, 0.0, 60.0);
            assert!(heard.iter().all(|(_, got)| got.is_none()), "{bpm}");
        }
    }

    #[test]
    fn the_quiet_between_hits_still_counts_as_time() {
        let quiet = (0..600)
            .filter(|i| play(&KICKS, 96.0, 0.18, *i as f32 * DT).loudness < AUDIBLE)
            .count();
        assert!(quiet > 60, "only {quiet} of 600 steps are quiet");

        let heard = a_minute(&KICKS, 96.0, 0.18, 60.0);
        let got = heard.last().unwrap().1.expect("a tempo");
        assert!((got / 96.0 - 1.0).abs() < 0.02, "{got}");
    }

    #[test]
    fn heard_fewer_times_a_second_it_counts_the_time_it_is_given() {
        for rate in [40.0, 50.0, 75.0] {
            let heard = a_minute(&FOUR, 96.0, 0.0, rate);
            let got = heard.last().unwrap().1.expect("a tempo");
            assert!((got / 96.0 - 1.0).abs() < 0.02, "{got} at {rate} a second");
        }
    }

    #[test]
    fn a_sustained_tone_and_silence_have_no_tempo() {
        let mut tempo = Tempo::default();
        let held = listen(&mut tempo, 10.0, |_| Hearing {
            loudness: 0.95,
            tone: [0.6; TONES],
            beat: false,
        });
        assert!(held.iter().all(Option::is_none));

        let mut tempo = Tempo::default();
        let silent = listen(&mut tempo, 10.0, |_| Hearing::default());
        assert!(silent.iter().all(Option::is_none));
    }

    #[test]
    fn a_long_silence_forgets_the_tempo_and_a_short_one_keeps_it() {
        let mut tempo = Tempo::default();
        listen(&mut tempo, 8.0, |i| kicks(120.0, i));
        assert!(tempo.bpm().is_some());

        for _ in 0..60 {
            tempo.hear(&Hearing::default(), false, DT);
        }
        assert!(tempo.bpm().is_some(), "a second's pause kept it");

        for _ in 0..(4.0 / DT) as usize {
            tempo.hear(&Hearing::default(), false, DT);
        }
        assert_eq!(tempo.bpm(), None);
    }

    fn feel(
        seconds: f32,
        bpm: Option<f32>,
        mut hearing: impl FnMut(usize) -> (Hearing, f32),
    ) -> Vec<f32> {
        let mut feel = Feel::default();
        (0..(seconds / DT) as usize)
            .map(|i| {
                let (heard, flux) = hearing(i);
                feel.step(&heard, flux, true, bpm, DT);
                feel.wild()
            })
            .collect()
    }

    #[test]
    fn fast_loud_busy_music_runs_wild_and_a_quiet_slow_one_calm() {
        let busy = feel(10.0, Some(174.0), |i| {
            (
                Hearing {
                    beat: i % 10 == 0,
                    ..kicks(174.0, i)
                },
                0.2,
            )
        });
        let gentle = feel(10.0, Some(75.0), |i| {
            (
                Hearing {
                    loudness: 0.6,
                    tone: [0.3; TONES],
                    beat: i % 120 == 0,
                },
                0.01,
            )
        });

        let (wild, calm) = (*busy.last().unwrap(), *gentle.last().unwrap());
        assert!(wild > 75.0, "{wild}");
        assert!(calm < 30.0, "{calm}");
        assert!(
            busy[(5.0 / DT) as usize] > 70.0,
            "slow to settle: {}",
            busy[300]
        );
    }

    #[test]
    fn it_moves_smoothly_and_holds_through_a_pause() {
        let wild = feel(6.0, Some(174.0), |i| (kicks(174.0, i), 0.15));
        for pair in wild.windows(2) {
            assert!((pair[1] - pair[0]).abs() < 1.0, "{pair:?}");
        }

        let mut feel = Feel::default();
        for i in 0..(6.0 / DT) as usize {
            feel.step(&kicks(174.0, i), 0.15, true, Some(174.0), DT);
        }
        let before = feel.wild();
        for _ in 0..(10.0 / DT) as usize {
            feel.step(&Hearing::default(), 0.0, false, None, DT);
        }
        assert_eq!(feel.wild(), before);
    }

    #[test]
    fn rox_s_tempo_stands_in_for_the_estimate_and_only_its_octave_follows_the_ears() {
        assert_eq!(
            trusted(Some(128.0), None),
            Some(128.0),
            "from the first frame"
        );
        assert_eq!(trusted(Some(128.0), Some(126.0)), Some(128.0));
        assert_eq!(
            trusted(Some(87.0), Some(173.0)),
            Some(174.0),
            "a tag at half the pulse"
        );
        assert_eq!(trusted(Some(180.0), Some(91.0)), Some(90.0));
        assert_eq!(
            trusted(Some(90.0), Some(128.0)),
            Some(90.0),
            "rox's number holds against an estimate it isn't kin to"
        );

        assert_eq!(trusted(None, Some(120.0)), Some(120.0), "no tempo from rox");
        assert_eq!(trusted(None, None), None);
        assert_eq!(trusted(Some(f32::NAN), Some(120.0)), Some(120.0));
    }

    #[test]
    fn a_tempo_from_rox_midway_takes_over_without_a_jump() {
        let hearing = |i: usize| (kicks(100.0, i), 0.1);
        let mut feel = Feel::default();
        let mut wild = Vec::new();
        for i in 0..(16.0 / DT) as usize {
            let bpm = if i < (8.0 / DT) as usize {
                trusted(None, Some(100.0))
            } else {
                trusted(Some(170.0), Some(100.0))
            };
            let (heard, flux) = hearing(i);
            feel.step(&heard, flux, true, bpm, DT);
            wild.push(feel.wild());
        }

        for pair in wild.windows(2) {
            assert!((pair[1] - pair[0]).abs() < 1.0, "{pair:?}");
        }
        let at = |s: f32| wild[(s / DT) as usize - 1];
        assert!(at(16.0) > at(8.0) + 5.0, "{} then {}", at(8.0), at(16.0));
    }

    #[test]
    fn a_tempo_from_elsewhere_steers_it_the_same_way() {
        let hearing = |_: usize| {
            (
                Hearing {
                    loudness: 0.85,
                    tone: [0.4; TONES],
                    beat: false,
                },
                0.05,
            )
        };
        let slow = *feel(10.0, Some(80.0), hearing).last().unwrap();
        let fast = *feel(10.0, Some(170.0), hearing).last().unwrap();
        let unknown = *feel(10.0, None, hearing).last().unwrap();
        assert!(fast > unknown && unknown > slow, "{slow} {unknown} {fast}");
    }
}
