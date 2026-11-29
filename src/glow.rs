//! Matter that keeps the heat it was born with and lights again. A scene
//! that glows this way has its jets emit all the time, whatever their band
//! does: each particle is stamped as it leaves with the temperature its band
//! had at that instant, a hit's hot and bright, a quiet band's cold and dark,
//! and keeps it, cooling on the music's clock. Long after, as dim structure,
//! it lights again when its band is hit: the light runs through what its jet
//! left from the newest particles to the oldest, each catching it as late
//! as it is old, so it travels up a column or out along a track instead of
//! flashing everything at once. A particle it reaches takes the new hit's
//! colour and heat and cools again.
//!
//! None of it is kept per particle. A particle knows its jet and, from its
//! place in the ring, when it was born; the sim writes each ring step's
//! temperatures to a buffer the draw looks up by that place, with the
//! colour each band had then, and keeps each band's last few hits, which
//! the draw reads to light what they reach. A hit lights in its band's
//! colour now, and the draw carries old matter from the band's colour it
//! was laid in to the band's colour now, so a new cover's colours reach the
//! matter of the last track as they ease in, without a pop.

use crate::mode::{MAX_EMITTERS, MAX_JETS};

/// The hits each band keeps for the light running through its matter. A
/// fifth takes the place of the faintest.
pub const HITS: usize = 4;

/// How hard a rise in a band gusts, per unit of rise a second, how long the
/// gust takes to die, to 1/e in seconds, and the gust that counts as a hit.
/// The sim's own gust, read on the wall's time so the music's clock slowing
/// doesn't make every rise look sudden.
const GUST_RISE: f32 = 0.25;
const GUST_TIME: f32 = 0.3;
const GUST_ON: f32 = 0.35;
/// How hard a kick has to be to hit the two lowest bands.
const KICK_ON: f32 = 0.3;

/// How a scene's matter glows. Times are in seconds of the music's clock.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glow {
    /// How fast what's hot cools, to 1/e. Up, a hit stays lit further up a
    /// column; down, it's a flash at the source.
    pub cool: f32,
    /// How bright cold matter is against what a hit at full lights. Up, the
    /// structure shows plainly between hits; zero, it's dark until lit.
    pub floor: f32,
    /// How much of its colour cold matter keeps, 0 grey and 1 all of it.
    pub chroma: f32,
    /// How fast the light runs back through a jet's matter, in seconds of
    /// the matter's age a second.
    pub speed: f32,
    /// How far back through the matter's age the light reaches, to 1/e in
    /// seconds, so only the newer part of old structure lights again.
    pub reach: f32,
    /// How far up the ramp towards white heat takes a particle's colour.
    pub ramp: f32,
}

/// One band's hit, on the music's clock.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Hit {
    at: f64,
    strength: f32,
}

/// Each band's hits and what tells one.
#[derive(Clone, Copy, Debug, Default)]
pub struct Hits {
    hits: [[Hit; HITS]; MAX_JETS],
    energy: [f32; MAX_JETS],
    gust: [f32; MAX_JETS],
}

/// What the bands do this step, as the hits hear it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Bands {
    pub energy: [f32; MAX_JETS],
    /// A kick's strength the step it fires, else 0.
    pub kick: f32,
    /// A hit on the kit's.
    pub high: f32,
}

impl Hits {
    /// Listens over `wall` seconds of the wall's time, `now` on the music's
    /// clock, and says how strong the strongest hit was, 0 for none.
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

            // In the place of the faintest still running.
            let faint = |h: &Hit| h.strength * (-((now - h.at) as f32).max(0.0) / 4.0).exp();
            let slot = (0..HITS)
                .min_by(|&x, &y| faint(&self.hits[b][x]).total_cmp(&faint(&self.hits[b][y])))
                .unwrap_or(0);
            self.hits[b][slot] = Hit { at: now, strength };
        }

        strongest
    }

    /// The draw's view of every jet's band's hits, `HITS` to a jet: x
    /// seconds of the music's clock since it, y its strength, zw its band's
    /// colour now, of `ab` by band.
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

/// How hot a particle leaves a jet whose band is at `band`, with `flare`
/// over it: cold and dark under a quiet band, hot on a hit.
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
