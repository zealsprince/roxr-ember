//! What the music and the pointer say this step, as the simulation and the
//! draw read it. The wire reader fills it from rox's lines, and the main loop
//! hands one to each step.

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Drive {
    /// The lowest band, 0..1.
    pub low: f32,
    pub mid: f32,
    pub high: f32,
    pub level: f32,
    /// The highest onset or trigger since the last step, 0..1.
    pub pulse: f32,
    /// An aggregate signal's value, or seconds of music played.
    pub phase: f32,
    /// The playing position, in seconds.
    pub time: f32,
    /// Where the pointer is over the target, 0..1 from its top-left.
    pub pointer: Option<[f32; 2]>,
    pub pressed: bool,
}

/// Where each of the three bands sits along the spectrum, as [`Drive::energy`]
/// reads it: low, mid and high, each in the middle of its third.
const BAND_CENTRES: [f32; 3] = [1.0 / 6.0, 0.5, 5.0 / 6.0];

/// How far a band's reach spreads along the spectrum, in the same units.
/// Narrow, so a jet a third of the way along answers its own band almost
/// alone and only the jets between two bands take from both.
const BAND_REACH: f32 = 0.12;

impl Drive {
    /// The music's energy at `at` along the spectrum, 0 the bottom and 1
    /// the top, 0..1. Every jet reads its loudness here and nowhere else, so
    /// a finer spectrum can take the three bands' place in this one spot.
    pub fn energy(&self, at: f32) -> f32 {
        let at = if at.is_finite() {
            at.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let bands = [self.low, self.mid, self.high];

        let mut sum = 0.0;
        let mut weights = 0.0;
        for (centre, value) in BAND_CENTRES.iter().zip(bands) {
            let d = (at - centre) / BAND_REACH;
            let w = (-d * d).exp();
            let value = if value.is_finite() {
                value.clamp(0.0, 1.0)
            } else {
                0.0
            };
            sum += w * value;
            weights += w;
        }
        sum / weights.max(1e-6)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_jet_hears_its_own_band() {
        let drive = Drive {
            low: 1.0,
            mid: 0.0,
            high: 0.5,
            ..Drive::default()
        };

        assert!(drive.energy(0.05) > 0.99);
        assert!(drive.energy(0.5) < 0.01);
        assert!((drive.energy(0.95) - 0.5).abs() < 0.01);

        // Between two bands a jet takes from both.
        let between = drive.energy(1.0 / 3.0);
        assert!(between > 0.3 && between < 0.7, "{between}");
    }
}
