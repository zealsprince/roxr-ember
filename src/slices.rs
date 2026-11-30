use crate::spectrum::{LOG_BINS, bin_of, edge};

const SUB: (f32, f32) = (20.0, 65.0);
const BASS: (f32, f32) = (55.0, 150.0);

const SPREAD: (f32, f32) = (150.0, 16_000.0);

const OVERLAP: f32 = 1.12;

const EDGE_WEIGHT: f32 = 0.35;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Reduce {
    Peak,
    Mean,

    #[default]
    Mixed,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Slice {
    pub low_hz: f32,
    pub high_hz: f32,
    pub bins: (usize, usize),
    weights: Vec<f32>,
    tilt: f32,
}

/// A share of pink noise's measured fall on the log row, 0.039 an octave, added back above 1 kHz.
const TILT: f32 = 0.6;
const TILT_PER_OCTAVE: f32 = 0.039;

impl Slice {
    fn new(low_hz: f32, high_hz: f32) -> Slice {
        let first = bin_of(low_hz);
        let end = (bin_of(high_hz) + 1).clamp(first + 1, LOG_BINS);

        let span = (end - first) as f32;
        let weights = (first..end)
            .map(|i| {
                let from_middle = ((i - first) as f32 + 0.5) / span * 2.0 - 1.0;
                let past = ((from_middle.abs() - 1.0 / 3.0) * 1.5).clamp(0.0, 1.0);
                EDGE_WEIGHT
                    + (1.0 - EDGE_WEIGHT) * 0.5 * (1.0 + (std::f32::consts::PI * past).cos())
            })
            .collect();

        let middle = (edge(first) * edge(end)).sqrt();
        Slice {
            low_hz,
            high_hz,
            bins: (first, end),
            weights,
            tilt: TILT * TILT_PER_OCTAVE * (middle / 1000.0).log2().max(0.0),
        }
    }

    pub fn read(&self, row: &[f32; LOG_BINS], reduce: Reduce) -> f32 {
        let bins = &row[self.bins.0..self.bins.1];
        let clean = |v: f32| {
            if v.is_finite() {
                v.clamp(0.0, 1.0)
            } else {
                0.0
            }
        };

        let reduce = match reduce {
            Reduce::Mixed if self.high_hz <= BASS.1 => Reduce::Mean,
            Reduce::Mixed => Reduce::Peak,
            other => other,
        };
        let value = match reduce {
            Reduce::Mixed | Reduce::Peak => bins
                .iter()
                .zip(&self.weights)
                .map(|(&v, &w)| clean(v) * w)
                .fold(0.0, f32::max),
            Reduce::Mean => {
                let (sum, weights) = bins
                    .iter()
                    .zip(&self.weights)
                    .fold((0.0, 0.0), |(s, ws), (&v, &w)| (s + clean(v) * w, ws + w));
                sum / f32::max(weights, 1e-6)
            }
        };

        if value <= 0.0 {
            return 0.0;
        }
        (value + self.tilt).clamp(0.0, 1.0)
    }

    pub fn pitch(&self, row: &[f32; LOG_BINS]) -> Option<f32> {
        let clean = |v: f32| {
            if v.is_finite() {
                v.clamp(0.0, 1.0)
            } else {
                0.0
            }
        };

        let (first, end) = self.bins;
        let (best, loudest) = row[first..end]
            .iter()
            .zip(&self.weights)
            .map(|(&v, &w)| clean(v) * w)
            .enumerate()
            .fold(
                (0, 0.0),
                |most, (i, v)| if v > most.1 { (i, v) } else { most },
            );
        if loudest <= 0.0 {
            return None;
        }

        let at = |k: usize| row.get(k).copied().map_or(0.0, clean);
        let k = first + best;
        let (below, here, above) = (at(k.wrapping_sub(1)), at(k), at(k + 1));
        let bend = below - 2.0 * here + above;
        let offset = if bend < -1e-6 {
            (0.5 * (below - above) / bend).clamp(-0.5, 0.5)
        } else {
            0.0
        };

        let span = (end - first) as f32;
        let centre = best as f32 + 0.5 + offset;
        Some((centre / span * 2.0 - 1.0).clamp(-1.0, 1.0))
    }
}

pub fn slices(count: usize) -> Vec<Slice> {
    match count {
        0 => Vec::new(),
        1 => vec![Slice::new(SUB.0, SPREAD.1)],
        2 => vec![Slice::new(SUB.0, BASS.1), Slice::new(SPREAD.0, SPREAD.1)],
        _ => {
            let spread = count - 2;
            let ratio = SPREAD.1 / SPREAD.0;
            let at = |k: usize| SPREAD.0 * ratio.powf(k as f32 / spread as f32);

            let mut slices = vec![Slice::new(SUB.0, SUB.1), Slice::new(BASS.0, BASS.1)];
            slices.extend(
                (0..spread)
                    .map(|k| Slice::new(at(k) / OVERLAP, (at(k + 1) * OVERLAP).min(SPREAD.1))),
            );
            slices
        }
    }
}

pub fn sub() -> Slice {
    Slice::new(SUB.0, SUB.1)
}

pub fn kit() -> Slice {
    Slice::new(4000.0, SPREAD.1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_slices_cover_the_range_with_no_gap() {
        for count in [9, 12, 3, 5] {
            let slices = slices(count);
            assert_eq!(slices.len(), count);
            assert_eq!(slices[0].bins.0, 0, "{count} jets start at 20 Hz");
            assert_eq!(
                slices[count - 1].bins.1,
                bin_of(SPREAD.1) + 1,
                "{count} jets end at 16 kHz"
            );

            for pair in slices.windows(2) {
                let (below, above) = (&pair[0], &pair[1]);

                assert!(
                    above.bins.0 < below.bins.1,
                    "{count} jets: a gap between {below:?} and {above:?}"
                );
                assert!(above.low_hz < below.high_hz);

                assert!(above.bins.0 > below.bins.0 && above.bins.1 > below.bins.1);
            }
        }
    }

    #[test]
    fn the_low_jets_are_no_finer_than_the_row_resolves() {
        for slice in slices(12).iter().filter(|s| s.low_hz < 400.0) {
            assert!(slice.high_hz - slice.low_hz >= 2.0 * 21.5, "{slice:?}");
        }
    }

    #[test]
    fn a_tone_lights_its_own_jet_most() {
        let slices = slices(9);
        for hz in [40.0, 100.0, 440.0, 2000.0, 9000.0] {
            let mut row = [0.0; LOG_BINS];
            let bin = bin_of(hz);
            row[bin] = 0.8;
            if bin > 0 {
                row[bin - 1] = 0.5;
            }
            row[(bin + 1).min(LOG_BINS - 1)] = 0.5;

            for reduce in [Reduce::Peak, Reduce::Mean, Reduce::Mixed] {
                let values: Vec<f32> = slices.iter().map(|s| s.read(&row, reduce)).collect();
                let loudest = values
                    .iter()
                    .enumerate()
                    .max_by(|a, b| a.1.total_cmp(b.1))
                    .unwrap()
                    .0;
                let slice = &slices[loudest];
                assert!(
                    slice.low_hz <= hz && hz <= slice.high_hz,
                    "{hz} Hz lit {slice:?} most, {values:?}"
                );
            }
        }
    }

    #[test]
    fn a_note_reads_where_it_sits_in_its_slice() {
        let slice = &slices(9)[4];
        let (first, end) = slice.bins;
        let mut row = [0.0; LOG_BINS];
        assert_eq!(slice.pitch(&row), None);

        let mut last = -2.0;
        for bin in [first + 2, (first + end) / 2, end - 3] {
            row = [0.0; LOG_BINS];
            row[bin] = 0.8;
            row[bin - 1] = 0.4;
            row[bin + 1] = 0.4;
            let pitch = slice.pitch(&row).expect("a note");
            assert!(pitch > last + 0.3, "{bin}: {pitch} after {last}");
            last = pitch;
        }

        let middle = (first + end) / 2;
        row = [0.0; LOG_BINS];
        row[middle] = 0.8;
        row[middle - 1] = 0.2;
        row[middle + 1] = 0.6;
        let even = {
            let mut even = [0.0; LOG_BINS];
            even[middle] = 0.8;
            even[middle - 1] = 0.4;
            even[middle + 1] = 0.4;
            slice.pitch(&even).unwrap()
        };
        assert!(slice.pitch(&row).unwrap() > even);
    }

    #[test]
    fn silence_reads_silent() {
        for slice in slices(12) {
            assert_eq!(slice.read(&[0.0; LOG_BINS], Reduce::Peak), 0.0);
            assert_eq!(slice.read(&[0.0; LOG_BINS], Reduce::Mean), 0.0);
        }
    }
}
