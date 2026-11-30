use std::sync::Arc;

use realfft::num_complex::Complex;
use realfft::{RealFftPlanner, RealToComplex};
use roxr_ember::spectrum::{LOG_BINS, edge};

use crate::audio::Track;

const SIZE: usize = 2048;

const FLOOR_DB: f32 = -66.0;
const MAX_DB: f32 = -12.0;

pub const RANGES: [(f32, f32); 4] = [
    (30.0, 120.0),
    (250.0, 2000.0),
    (2000.0, 8000.0),
    (20.0, 20_000.0),
];

const RESPONSE: f32 = 0.3;
const RISE: (f32, f32) = (50.0, 3.0);
const FALL: (f32, f32) = (12.0, 1.0);
const DECAY: (f32, f32) = (16.0, 1.5);

const ONSET_JUMP: f32 = 0.12;
const ONSET_FLOOR: f32 = 0.15;

const ONSET_AVERAGE: (f32, f32) = (2.5, 2.0);

const ONSET_REARM: f32 = 0.06;

fn at_response((zero, full): (f32, f32)) -> f32 {
    zero * (full / zero).powf(RESPONSE)
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Plan {
    Peak(usize, usize),
    Between(usize, f32),
    Silent,
}

pub struct Analyser {
    fft: Arc<dyn RealToComplex<f32>>,
    window: Vec<f32>,
    input: Vec<f32>,
    spectrum: Vec<Complex<f32>>,
    scratch: Vec<Complex<f32>>,
    full_scale: f32,
    bins: [(usize, usize); 4],
    plan: [Plan; LOG_BINS],
    row: [f32; LOG_BINS],
    magnitudes: Vec<f32>,
    values: [f32; 4],
    average: f32,
    armed: bool,
    onset: f32,
}

impl Analyser {
    pub fn new(rate: u32) -> Analyser {
        let fft = RealFftPlanner::<f32>::new().plan_fft_forward(SIZE);

        let window: Vec<f32> = (0..SIZE)
            .map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / (SIZE - 1) as f32).cos())
            .collect();
        let full_scale = window.iter().sum::<f32>() / 2.0;

        let hz = rate as f32 / SIZE as f32;
        let last = SIZE / 2;
        let bins = RANGES.map(|(low, high)| {
            let first = ((low / hz).floor() as usize).clamp(1, last - 1);
            let end = ((high / hz).floor() as usize).clamp(first + 1, last);
            (first, end)
        });

        Analyser {
            input: fft.make_input_vec(),
            spectrum: fft.make_output_vec(),
            scratch: fft.make_scratch_vec(),
            fft,
            window,
            full_scale,
            bins,
            plan: plan(rate),
            row: [0.0; LOG_BINS],
            magnitudes: vec![0.0; SIZE / 2],
            values: [0.0; 4],
            average: 0.0,
            armed: true,
            onset: 0.0,
        }
    }

    pub fn step(&mut self, track: &Track, frame: Option<usize>, dt: f32) -> [f32; 5] {
        let raw = match frame {
            Some(end) => self.measure(track, end),
            None => {
                self.row = [0.0; LOG_BINS];
                [0.0; 4]
            }
        };

        let (rise, fall) = (at_response(RISE), at_response(FALL));
        for (value, raw) in self.values.iter_mut().zip(raw) {
            let rate = if raw > *value { rise } else { fall };
            *value += (raw - *value) * (rate * dt).min(1.0);
        }

        let low = raw[0];
        self.onset -= self.onset * (at_response(DECAY) * dt).min(1.0);
        if self.armed && low > ONSET_FLOOR && low - self.average > ONSET_JUMP {
            self.onset = 1.0;
            self.armed = false;
        } else if !self.armed && low < self.average + ONSET_REARM {
            self.armed = true;
        }
        let rate = if low > self.average {
            ONSET_AVERAGE.0
        } else {
            ONSET_AVERAGE.1
        };
        self.average += (low - self.average) * (rate * dt).min(1.0);

        let [l, m, h, level] = self.values;
        [l, m, h, level, self.onset]
    }

    pub fn row(&self) -> &[f32; LOG_BINS] {
        &self.row
    }

    fn measure(&mut self, track: &Track, end: usize) -> [f32; 4] {
        let start = end as isize - SIZE as isize;
        for (i, (input, w)) in self.input.iter_mut().zip(&self.window).enumerate() {
            *input = track.mono(start + i as isize) * w;
        }
        if self
            .fft
            .process_with_scratch(&mut self.input, &mut self.spectrum, &mut self.scratch)
            .is_err()
        {
            self.row = [0.0; LOG_BINS];
            return [0.0; 4];
        }

        for (magnitude, bin) in self.magnitudes.iter_mut().zip(&self.spectrum) {
            *magnitude = bin.norm() / self.full_scale;
        }
        let mags = &self.magnitudes;

        for (value, plan) in self.row.iter_mut().zip(&self.plan) {
            *value = match *plan {
                Plan::Peak(first, end) => {
                    unit(db(mags[first..end].iter().copied().fold(0.0, f32::max)))
                }
                Plan::Between(k, x) => {
                    let (a, b, c) = (db(mags[k - 1]), db(mags[k]), db(mags[k + 1]));
                    unit(b + 0.5 * x * (c - a) + 0.5 * x * x * (a - 2.0 * b + c))
                }
                Plan::Silent => 0.0,
            };
        }

        self.bins
            .map(|(first, end)| unit(db(mags[first..end].iter().copied().fold(0.0, f32::max))))
    }
}

pub fn row_at(track: &Track, at: f64) -> [f32; LOG_BINS] {
    let mut analyser = Analyser::new(track.rate);
    analyser.measure(track, (at.max(0.0) * f64::from(track.rate)) as usize);
    analyser.row
}

fn db(magnitude: f32) -> f32 {
    20.0 * magnitude.max(1e-9).log10()
}

fn unit(db: f32) -> f32 {
    ((db - FLOOR_DB) / (MAX_DB - FLOOR_DB)).clamp(0.0, 1.0)
}

fn plan(rate: u32) -> [Plan; LOG_BINS] {
    let hz = rate as f32 / SIZE as f32;
    let half = SIZE / 2;
    let nyquist = rate as f32 / 2.0;

    std::array::from_fn(|i| {
        let (from, to) = (edge(i), edge(i + 1));
        if from >= nyquist {
            Plan::Silent
        } else if to - from >= hz {
            let first = ((from / hz).ceil() as usize).clamp(1, half - 1);
            let end = ((to / hz).ceil() as usize).clamp(first + 1, half);
            Plan::Peak(first, end)
        } else {
            let at = (from * to).sqrt() / hz;
            let k = (at.round() as usize).clamp(1, half - 2);
            Plan::Between(k, (at - k as f32).clamp(-1.0, 1.0))
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(hz: f32, amplitude: f32) -> Track {
        let rate = 48_000;
        let samples = (0..rate)
            .map(|i| amplitude * (std::f32::consts::TAU * hz * i as f32 / rate as f32).sin())
            .collect();
        Track {
            rate,
            channels: 1,
            samples,
            looped: false,
        }
    }

    #[test]
    fn a_sine_lands_in_its_band_at_its_level() {
        let track = sine(60.0, 10f32.powf(-18.0 / 20.0));
        let mut analyser = Analyser::new(track.rate);
        let raw = analyser.measure(&track, 24_000);
        let want = (66.0 - 18.0) / 54.0;

        assert!((raw[0] - want).abs() < 0.03, "{raw:?}");
        assert!((raw[3] - want).abs() < 0.03, "{raw:?}");
        assert!(raw[1] < 0.3 && raw[2] < 0.1, "{raw:?}");
    }

    #[test]
    fn a_tone_lands_in_the_bin_the_guides_formula_gives() {
        for hz in [60.0, 100.0, 250.0, 1000.0, 3150.0, 10_000.0, 16_000.0] {
            let track = sine(hz, 0.03);
            let mut analyser = Analyser::new(track.rate);
            analyser.measure(&track, 24_000);

            let want = roxr_ember::spectrum::bin_of(hz) as i64;
            let row = analyser.row();
            let got = (0..LOG_BINS)
                .max_by(|&a, &b| row[a].total_cmp(&row[b]))
                .unwrap() as i64;
            assert!(
                (got - want).abs() <= 1,
                "{hz} Hz: bin {got}, the formula says {want}"
            );

            let level = row[got as usize];
            assert!(
                level > (36.0 - 1.5) / 54.0 && level < 36.5 / 54.0,
                "{hz} Hz at {level}"
            );
        }
    }

    #[test]
    fn the_guides_table_of_how_bins_read() {
        let planned = plan(48_000);
        let first_peak = planned
            .iter()
            .position(|p| matches!(p, Plan::Peak(..)))
            .unwrap();
        assert!(
            (400.0..440.0).contains(&edge(first_peak)),
            "{}",
            edge(first_peak)
        );
        assert!(
            planned[first_peak..]
                .iter()
                .all(|p| matches!(p, Plan::Peak(..)))
        );

        assert!(matches!(plan(32_000)[LOG_BINS - 1], Plan::Silent));
    }

    #[test]
    fn silence_is_a_row_of_zeros() {
        let track = sine(440.0, 0.0);
        let mut analyser = Analyser::new(track.rate);
        analyser.measure(&track, 24_000);
        assert!(analyser.row().iter().all(|&v| v == 0.0));
    }

    #[test]
    fn an_onset_fires_once_and_decays() {
        let mut track = sine(60.0, 0.5);
        track.samples[..24_000].fill(0.0);
        let mut analyser = Analyser::new(track.rate);

        let mut fired = 0;
        let mut last = 0.0;
        for step in 0..60 {
            let onset = analyser.step(&track, Some(step * 800), 1.0 / 60.0)[4];
            if onset > last + 0.5 {
                fired += 1;
            }
            last = onset;
        }

        assert_eq!(fired, 1);
        assert!(last < 0.05, "still {last} half a second on");
    }
}
