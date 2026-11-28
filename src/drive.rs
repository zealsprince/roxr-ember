//! What the music and the pointer say this step, as the simulation and the
//! draw read it. The wire reader fills it from rox's lines and the spectrum,
//! and the main loop hands one to each step.

use crate::mode::MAX_JETS;

/// Each jet's own loudness from its slice of rox's spectrum, in the order of
/// the mode's places, 0..1.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Jets {
    pub count: usize,
    pub energy: [f32; MAX_JETS],
    /// Where the loudest note in each jet's slice sits, -1 at the slice's
    /// bottom to 1 at its top, 0 in the middle or when it can't be told.
    pub pitch: [f32; MAX_JETS],
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Drive {
    /// The lowest band, 0..1.
    pub low: f32,
    pub mid: f32,
    pub high: f32,
    pub level: f32,
    /// How far the music's loudness opens the scene, 0..1: shut in silence
    /// and on a quiet master, open on a loud one, as Sensitivity sets it.
    /// It caps how far each band's own range lifts it, and how much gas
    /// leaves the jets.
    pub open: f32,
    /// The highest onset or trigger since the last step, 0..1.
    pub pulse: f32,
    /// A hit on the top of the kit this step, 0..1, from Ember's own beat on
    /// the spectrum. It flares the high jets.
    pub high_pulse: f32,
    /// Each jet's energy, when rox lends the spectrum. Without it the jets
    /// read the three bands.
    pub jets: Option<Jets>,
    /// Whether music plays, when rox or the spectrum says. None for an
    /// older rox, where silence is inferred from the lines stopping.
    pub playing: Option<bool>,
    /// An aggregate signal's value, or seconds of music played.
    pub phase: f32,
    /// The playing position, in seconds.
    pub time: f32,
    /// Where the pointer is over the target, 0..1 from its top-left.
    pub pointer: Option<[f32; 2]>,
    /// Whether a button that turns the camera, the middle or the right, is
    /// held.
    pub orbit: bool,
    /// Whether the left button is held, stirring the gas.
    pub stir: bool,
    /// Where the left button went down since the last step, if it did: a
    /// click that bursts the gas apart. A press and release between two
    /// steps still counts.
    pub poke: Option<[f32; 2]>,
    /// Lines scrolled since the last step, positive away from the user.
    pub scroll: f32,
    /// A click of a camera button with no drag since the last step, which
    /// puts the view back.
    pub reset: bool,
    /// What the music is doing before anything adapts it to its own range,
    /// for Auto to hear the music's shape by. The scene never reads it.
    pub heard: Hearing,
}

/// How many bands [`Hearing::tone`] splits the spectrum into.
pub const TONES: usize = 8;

/// The music as it sounds, held to nothing but rox's own window: the level
/// and the spectrum's shape as they come, and whether a beat fired.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Hearing {
    /// The level, 0..1 over rox's 54 dB window.
    pub loudness: f32,
    /// The spectrum's log row averaged over [`TONES`] even bands, bass
    /// first, 0..1 in the same window. Without the spectrum, the pool's
    /// low, middle and high bands in the first three.
    pub tone: [f32; TONES],
    /// Whether a beat landed this step: Ember's own on the bass, or rox's
    /// onset jumping.
    pub beat: bool,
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
    /// the top, 0..1. Every jet reads its loudness here and nowhere else.
    /// With the spectrum, a jet at its own place reads its own slice, and a
    /// place between two jets reads between them. Without it, three bands.
    pub fn energy(&self, at: f32) -> f32 {
        let at = if at.is_finite() {
            at.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let unit = |v: f32| {
            if v.is_finite() {
                v.clamp(0.0, 1.0)
            } else {
                0.0
            }
        };

        if let Some(jets) = &self.jets
            && jets.count > 0
        {
            // The mode puts jet i at (i + 0.5) / count.
            let count = jets.count.min(MAX_JETS);
            let x = (at * count as f32 - 0.5).clamp(0.0, (count - 1) as f32);
            let below = x.floor() as usize;
            let above = (below + 1).min(count - 1);
            let t = x - below as f32;
            return unit(jets.energy[below]) * (1.0 - t) + unit(jets.energy[above]) * t;
        }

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

    /// The note sounding in the slice of the jet nearest `at`, -1..1 across
    /// that slice, 0 without the spectrum. A note is one slice's, so it isn't
    /// blended between two jets the way their loudness is.
    pub fn note(&self, at: f32) -> f32 {
        let Some(jets) = &self.jets else {
            return 0.0;
        };
        if jets.count == 0 || !at.is_finite() {
            return 0.0;
        }

        let count = jets.count.min(MAX_JETS);
        let slice = ((at.clamp(0.0, 1.0) * count as f32) as usize).min(count - 1);
        let pitch = jets.pitch[slice];
        if pitch.is_finite() {
            pitch.clamp(-1.0, 1.0)
        } else {
            0.0
        }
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

    #[test]
    fn with_the_spectrum_each_jet_hears_its_own() {
        let mut energy = [0.0; MAX_JETS];
        energy[..9].copy_from_slice(&[0.1, 0.9, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 1.0]);
        let drive = Drive {
            low: 1.0,
            jets: Some(Jets {
                count: 9,
                energy,
                ..Jets::default()
            }),
            ..Drive::default()
        };

        for (i, want) in energy[..9].iter().enumerate() {
            let at = (i as f32 + 0.5) / 9.0;
            assert!((drive.energy(at) - want).abs() < 1e-5, "jet {i}");
        }
        // Halfway between the first two, and past either end.
        assert!((drive.energy(1.0 / 9.0) - 0.5).abs() < 1e-5);
        assert_eq!(drive.energy(0.0), 0.1);
        assert_eq!(drive.energy(1.0), 1.0);
    }

    #[test]
    fn a_note_is_its_own_slices_and_none_without_the_spectrum() {
        assert_eq!(Drive::default().note(0.3), 0.0);

        let mut pitch = [0.0; MAX_JETS];
        pitch[..3].copy_from_slice(&[-0.8, 0.2, 0.9]);
        let drive = Drive {
            jets: Some(Jets {
                count: 3,
                pitch,
                ..Jets::default()
            }),
            ..Drive::default()
        };

        // Each jet's place reads its own slice's note, never a blend.
        assert_eq!(drive.note(0.5 / 3.0), -0.8);
        assert_eq!(drive.note(0.32), -0.8);
        assert_eq!(drive.note(0.34), 0.2);
        assert_eq!(drive.note(1.0), 0.9);
    }
}
