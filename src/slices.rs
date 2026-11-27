//! Which part of the spectrum each jet hears. The jets lie along the mode's
//! spiral or row from the bass to the highs, and each gets its own slice of
//! rox's log row: the lowest two split everything under 150 Hz as sub and
//! bass, and the rest share 150 Hz to 16 kHz evenly in pitch. Neighbouring
//! slices overlap a little, so a note moving up the scale fades out of one
//! jet as it fades into the next instead of jumping between them.
//!
//! The row can't resolve the low end as finely as its bins are drawn. Under
//! about 400 Hz several log bins share one FFT bin of about 23 Hz, a tone
//! lights its neighbours for about 45 Hz either side, and under 40 Hz
//! everything reads as one hump around 35 Hz. So the sub slice is the whole
//! of that hump, 20 to 65 Hz, and the bass slice 55 to 150 Hz: two FFT bins
//! and four, about as fine as the row honestly tells apart.
//!
//! The top stops at 16 kHz: lossy files are cut off near there, and a slice
//! above it would hold a jet dark on most of a library.

use crate::spectrum::{LOG_BINS, bin_of, edge};

/// The sub slice's top and the bass slice's bottom, in Hz. Their overlap is
/// a little over one FFT bin, so a kick's fundamental lights the sub jet and
/// only touches the bass jet, and a bass line an octave up does the reverse.
const SUB: (f32, f32) = (20.0, 65.0);
const BASS: (f32, f32) = (55.0, 150.0);

/// Where the evenly spaced slices start and stop, in Hz.
const SPREAD: (f32, f32) = (150.0, 16_000.0);

/// How far each spread slice reaches past its own share into its
/// neighbours', as a ratio of frequency: 1.12 is about two log bins either
/// side. Up, neighbouring jets move more alike; at 1, a note crossing a
/// boundary snaps from one jet to the next.
const OVERLAP: f32 = 1.12;

/// How much a bin at a slice's edge counts against one at its middle. The
/// weight falls along a half cosine from the middle third out to this, so
/// the bins a slice shares count less in each. Down, the handoff between
/// jets gets smoother and each jet narrower; at 1, overlapping bins count
/// whole in both jets.
const EDGE_WEIGHT: f32 = 0.35;

/// How a slice's bins become one value.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Reduce {
    /// The loudest bin, weighted: a single note anywhere in the slice
    /// lights the jet whole.
    Peak,
    /// The weighted mean: the jet follows how much of its slice sounds.
    Mean,
    /// The mean for the sub and bass slices and the peak above them. Under
    /// 150 Hz the row is interpolated from a few FFT bins, so its peak is
    /// one held bass note sitting at the top of the window on a loud
    /// master, and the mean follows the kick's body moving under it. Above,
    /// the peak lets a single note light its own jet.
    #[default]
    Mixed,
}

/// One jet's slice of the log row.
#[derive(Clone, Debug, PartialEq)]
pub struct Slice {
    pub low_hz: f32,
    pub high_hz: f32,
    /// The first bin and the bin after the last.
    pub bins: (usize, usize),
    weights: Vec<f32>,
    /// What the guide's pink-noise correction adds at the slice's middle.
    tilt: f32,
}

/// A lift for the top of the row, per octave above 1 kHz. Below it nothing
/// is taken away, so a soft bass note still reads.
/// The guide measures pink noise, which most music roughly follows, falling
/// from 0.65 at the row's bottom to 0.26 at its top, about 0.039 an octave
/// over its ten. Ember adds this share of that slope back. At 1 a cymbal
/// wash lights the top jets as hard as the bass lights the bottom ones; at
/// 0 the top of the sphere sits dimmer than the bottom on most music.
const TILT: f32 = 0.6;
const TILT_PER_OCTAVE: f32 = 0.039;

impl Slice {
    fn new(low_hz: f32, high_hz: f32) -> Slice {
        let first = bin_of(low_hz);
        let end = (bin_of(high_hz) + 1).clamp(first + 1, LOG_BINS);

        // In pitch, the middle third counts whole and the rest falls to
        // EDGE_WEIGHT at the slice's ends.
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

    /// The slice's value in `row`, 0..1, before any easing.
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

        // Silence stays silent: the tilt only lifts a slice that sounds.
        if value <= 0.0 {
            return 0.0;
        }
        (value + self.tilt).clamp(0.0, 1.0)
    }

    /// Where the loudest note in the slice sits, -1 at its bottom edge to 1
    /// at its top, or None for a silent slice. The bins are weighted as the
    /// peak weighs them, so a note the slice only shares at its edge doesn't
    /// win over one in its middle, and the loudest is placed between bins by
    /// a parabola through it and its two neighbours, so a held note's
    /// reading doesn't flick between two bins.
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

        // The neighbours may lie past the slice's edge: the row goes on.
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

/// The slices for `count` jets, from the bass up.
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

/// The slice ranges for the sub-bass beat and the hats-and-snares beat.
/// The kit's top half is mostly noise, so it's heard across the top two
/// octaves the jets cover rather than in one jet.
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
                // Each overlaps the next by at least a bin, in bins and in Hz.
                assert!(
                    above.bins.0 < below.bins.1,
                    "{count} jets: a gap between {below:?} and {above:?}"
                );
                assert!(above.low_hz < below.high_hz);
                // And moves up: no slice sits inside its neighbour.
                assert!(above.bins.0 > below.bins.0 && above.bins.1 > below.bins.1);
            }
        }
    }

    #[test]
    fn the_low_jets_are_no_finer_than_the_row_resolves() {
        // Under 400 Hz the row's honest resolution is an FFT bin, about 23
        // Hz, with a tone lighting ±45 Hz: every slice there spans at least
        // two FFT bins.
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

        // A tone in each of three bins, low, middle and high in the slice.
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

        // Lopsided neighbours put it between bins, towards the louder one.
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
