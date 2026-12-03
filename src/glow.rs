use crate::mode::{MAX_EMITTERS, MAX_JETS};

pub const HITS: usize = 4;

const GUST_RISE: f32 = 0.25;
const GUST_TIME: f32 = 0.3;
const GUST_ON: f32 = 0.35;

const KICK_ON: f32 = 0.3;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glow {
    pub cool: f32,
    pub floor: f32,
    pub chroma: f32,
    pub speed: f32,
    pub reach: f32,
    pub ramp: f32,
    /// Seconds for a cooled trail's floor to fade by e, or 0 to hold it for the trail's life.
    pub fade: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Hit {
    at: f64,
    strength: f32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Hits {
    hits: [[Hit; HITS]; MAX_JETS],
    energy: [f32; MAX_JETS],
    gust: [f32; MAX_JETS],
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Bands {
    pub energy: [f32; MAX_JETS],
    pub kick: f32,
    pub high: f32,
}

impl Hits {
    pub fn listen(&mut self, bands: &Bands, now: f64, wall: f32) -> f32 {
        let mut strongest: f32 = 0.0;

        for b in 0..MAX_JETS {
            let energy = if bands.energy[b].is_finite() {
                bands.energy[b].clamp(0.0, 1.0)
            } else {
                0.0
            };
            let rise = (energy - self.energy[b]).max(0.0) / wall.max(1e-4);
            self.energy[b] = energy;

            let was = self.gust[b];
            let gust = (was * (-wall / GUST_TIME).exp()).max((rise * GUST_RISE).min(1.0));
            self.gust[b] = gust;

            let kick = if b < 2 {
                bands.kick
            } else if b >= MAX_JETS - 2 {
                bands.high
            } else {
                0.0
            };
            let hit = (gust > GUST_ON && was <= GUST_ON) || kick > KICK_ON;
            if !hit {
                continue;
            }

            let strength = (0.4 + 0.6 * energy).max(kick).min(1.0);
            strongest = strongest.max(strength);

            let faint = |h: &Hit| h.strength * (-((now - h.at) as f32).max(0.0) / 4.0).exp();
            let slot = (0..HITS)
                .min_by(|&x, &y| faint(&self.hits[b][x]).total_cmp(&faint(&self.hits[b][y])))
                .unwrap_or(0);
            self.hits[b][slot] = Hit { at: now, strength };
        }

        strongest
    }

    pub fn uniform(
        &self,
        bands: &[usize; MAX_EMITTERS],
        ab: &[[f32; 2]; MAX_JETS],
        now: f64,
    ) -> Vec<[f32; 4]> {
        let mut out = vec![[0.0; 4]; MAX_EMITTERS * HITS];
        for (jet, &band) in bands.iter().enumerate() {
            let band = band.min(MAX_JETS - 1);
            for (k, hit) in self.hits[band].iter().enumerate() {
                if hit.strength <= 0.0 {
                    continue;
                }
                out[jet * HITS + k] = [
                    ((now - hit.at) as f32).max(0.0),
                    hit.strength,
                    ab[band][0],
                    ab[band][1],
                ];
            }
        }
        out
    }
}

pub fn birth(band: f32, flare: f32) -> f32 {
    let band = if band.is_finite() {
        band.clamp(0.0, 1.0)
    } else {
        0.0
    };
    band.powf(2.5) + 0.5 * flare.clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bands(energy: f32) -> Bands {
        Bands {
            energy: [energy; MAX_JETS],
            ..Bands::default()
        }
    }

    #[test]
    fn a_rise_is_a_hit_once_and_a_held_band_is_not() {
        let mut hits = Hits::default();
        let step = 1.0 / 60.0;
        assert_eq!(hits.listen(&bands(0.0), 0.0, step), 0.0);

        let struck = hits.listen(&bands(0.8), 0.1, step);
        assert!(struck > 0.8, "{struck}");
        for k in 0..30 {
            let again = hits.listen(&bands(0.8), 0.1 + f64::from(k) * 0.01, step);
            assert_eq!(again, 0.0);
        }

        let jets = [3; MAX_EMITTERS];
        let view = hits.uniform(&jets, &[[0.1, -0.05]; MAX_JETS], 1.1);
        let live: Vec<_> = view[..HITS].iter().filter(|h| h[1] > 0.0).collect();
        assert_eq!(live.len(), 1);
        assert!((live[0][0] - 1.0).abs() < 1e-5);
        assert_eq!([live[0][2], live[0][3]], [0.1, -0.05]);
    }

    #[test]
    fn a_kick_hits_the_bass_alone() {
        let mut hits = Hits::default();
        let mut quiet = bands(0.0);
        hits.listen(&quiet, 0.0, 1.0 / 60.0);
        quiet.kick = 0.9;
        assert!(hits.listen(&quiet, 0.5, 1.0 / 60.0) >= 0.9);

        let mut jets = [0; MAX_EMITTERS];
        jets[1] = 5;
        let view = hits.uniform(&jets, &[[0.0; 2]; MAX_JETS], 0.5);
        assert!(view[..HITS].iter().any(|h| h[1] > 0.0));
        assert!(view[HITS..2 * HITS].iter().all(|h| h[1] == 0.0));
    }

    #[test]
    fn birth_is_cold_under_a_quiet_band_and_hot_on_a_hit() {
        assert!(birth(0.1, 0.0) < 0.02);
        assert!(birth(1.0, 1.0) > 1.4);
        assert_eq!(birth(f32::NAN, 0.0), 0.0);
    }
}
