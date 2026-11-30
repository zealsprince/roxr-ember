use crate::mode::MAX_JETS;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Jets {
    pub count: usize,
    pub energy: [f32; MAX_JETS],
    pub pitch: [f32; MAX_JETS],
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Drive {
    pub low: f32,
    pub mid: f32,
    pub high: f32,
    pub level: f32,
    pub open: f32,
    pub pulse: f32,
    pub high_pulse: f32,
    pub jets: Option<Jets>,
    pub playing: Option<bool>,
    pub phase: f32,
    pub time: f32,
    pub pointer: Option<[f32; 2]>,
    pub orbit: bool,
    pub stir: bool,
    pub poke: Option<[f32; 2]>,
    pub scroll: f32,
    pub reset: bool,
    pub heard: Hearing,
}

pub const TONES: usize = 8;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Hearing {
    pub loudness: f32,
    pub tone: [f32; TONES],
    pub beat: bool,
}

const BAND_CENTRES: [f32; 3] = [1.0 / 6.0, 0.5, 5.0 / 6.0];

const BAND_REACH: f32 = 0.12;

impl Drive {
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

        assert_eq!(drive.note(0.5 / 3.0), -0.8);
        assert_eq!(drive.note(0.32), -0.8);
        assert_eq!(drive.note(0.34), 0.2);
        assert_eq!(drive.note(1.0), 0.9);
    }
}
