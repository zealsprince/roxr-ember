//! The five values rox would send for the signals Ember's manifest asks
//! for, worked out from the audio here: three bands, the level and an onset
//! on the low band, each at Response 30% and Threshold 0.
//!
//! Written from rox's renderers guide, "The signal values". A band is the
//! loudest bin of a 2048-point FFT of the mono mix between its two
//! frequencies, in decibels against a full-scale sine, mapped from -66 dB
//! at 0 to -12 dB at 1. Response smooths it, quick to rise and slower to
//! fall. An onset jumps to 1 when its band leaps above its own slow average
//! and then decays.
//!
//! The guide gives Response's rates only at 0% and 100% and leaves out how
//! fast the onset's average moves and when it re-arms. Those come from
//! rox's own signal code: a rate in between is taken geometrically, each
//! frame moves a value by its rate times the frame's length, the average
//! climbs at 2.5 a second and falls at 2, and the onset re-arms once the
//! band is back within 0.06 of it.

use std::sync::Arc;

use realfft::num_complex::Complex;
use realfft::{RealFftPlanner, RealToComplex};

use crate::audio::Track;

/// The FFT's length, rox's.
const SIZE: usize = 2048;

/// The decibels a band maps to 0 and to 1.
const FLOOR_DB: f32 = -66.0;
const MAX_DB: f32 = -12.0;

/// The bands, low to high, then the level's whole range, in hertz.
pub const RANGES: [(f32, f32); 4] = [
    (30.0, 120.0),
    (250.0, 2000.0),
    (2000.0, 8000.0),
    (20.0, 20_000.0),
];

/// Response runs a band's rise from 50 a second at 0% to 3 at 100%, and
/// its fall from 12 to 1. An onset decays from 16 to 1.5.
const RESPONSE: f32 = 0.3;
const RISE: (f32, f32) = (50.0, 3.0);
const FALL: (f32, f32) = (12.0, 1.0);
const DECAY: (f32, f32) = (16.0, 1.5);

/// An onset fires when its band is this far above its slow average, and
/// above `ONSET_FLOOR`.
const ONSET_JUMP: f32 = 0.12;
const ONSET_FLOOR: f32 = 0.15;
/// How fast the slow average climbs and falls, a second.
const ONSET_AVERAGE: (f32, f32) = (2.5, 2.0);
/// How close above its average the band has to fall to fire again.
const ONSET_REARM: f32 = 0.06;

/// The rate at Response `RESPONSE` between the rates at 0% and 100%.
fn at_response((zero, full): (f32, f32)) -> f32 {
    zero * (full / zero).powf(RESPONSE)
}

pub struct Analyser {
    fft: Arc<dyn RealToComplex<f32>>,
    window: Vec<f32>,
    input: Vec<f32>,
    spectrum: Vec<Complex<f32>>,
    scratch: Vec<Complex<f32>>,
    /// A full-scale sine's peak bin under the window.
    full_scale: f32,
    /// Each range's bins, first and last.
    bins: [(usize, usize); 4],
    /// The smoothed bands and level.
    values: [f32; 4],
    average: f32,
    armed: bool,
    onset: f32,
}

impl Analyser {
    pub fn new(rate: u32) -> Analyser {
        let fft = RealFftPlanner::<f32>::new().plan_fft_forward(SIZE);
        let window: Vec<f32> = (0..SIZE)
            .map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / SIZE as f32).cos())
            .collect();
        let full_scale = window.iter().sum::<f32>() / 2.0;

        let hz = rate as f32 / SIZE as f32;
        let last = SIZE / 2;
        let bins = RANGES.map(|(low, high)| {
            let first = ((low / hz).ceil() as usize).clamp(1, last);
            let end = ((high / hz).floor() as usize).clamp(first, last);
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
            values: [0.0; 4],
            average: 0.0,
            armed: true,
            onset: 0.0,
        }
    }

    /// Moves the values on by `dt` seconds, hearing the 2048 frames that
    /// end at `frame`, or silence for `None`. Returns low, mid, high,
    /// level and onset, as rox would send them.
    pub fn step(&mut self, track: &Track, frame: Option<usize>, dt: f32) -> [f32; 5] {
        let raw = match frame {
            Some(end) => self.measure(track, end),
            None => [0.0; 4],
        };

        let (rise, fall) = (at_response(RISE), at_response(FALL));
        for (value, raw) in self.values.iter_mut().zip(raw) {
            let rate = if raw > *value { rise } else { fall };
            *value += (raw - *value) * (rate * dt).min(1.0);
        }

        // The onset listens to the low band before Response smooths it, and
        // tests it against the average before the average moves.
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

    /// Each range's loudest bin, mapped to 0..1, before any smoothing.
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
            return [0.0; 4];
        }

        self.bins.map(|(first, last)| {
            let peak = self.spectrum[first..=last]
                .iter()
                .map(|c| c.norm())
                .fold(0.0, f32::max);
            let db = 20.0 * (peak / self.full_scale).max(1e-9).log10();
            ((db - FLOOR_DB) / (MAX_DB - FLOOR_DB)).clamp(0.0, 1.0)
        })
    }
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
        // -18 dBFS at 60 Hz: low and level at 48/54, the others silent.
        let track = sine(60.0, 10f32.powf(-18.0 / 20.0));
        let mut analyser = Analyser::new(track.rate);
        let raw = analyser.measure(&track, 24_000);
        let want = (66.0 - 18.0) / 54.0;

        assert!((raw[0] - want).abs() < 0.03, "{raw:?}");
        assert!((raw[3] - want).abs() < 0.03, "{raw:?}");
        assert!(raw[1] < 0.3 && raw[2] < 0.1, "{raw:?}");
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
