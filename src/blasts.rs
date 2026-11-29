//! The nebula's blasts: rare explosions inside the web, set off by hits.
//! Each is a pressure shell the sim puts into the velocity field at its
//! centre, which shoves the gas and the web's matter outward, and a fireball
//! of heat the sim holds at the centre while it grows. The runners it sends
//! through the web are the nebula's (`nebula.rs`).
//!
//! A blast is a single event: only a strong hit sets one off, the drop or a
//! big accent, one at a time and several seconds apart at the most, so a
//! busy track gives one every so often and a quiet one none. The band sets
//! its colour and the hit's strength its size: the bass throws large slow
//! ones, the highs small sharp ones. Its age runs on the music's clock, so
//! it hangs in a lull; what sets one off is heard on the wall's time. On
//! the CPU alone, so it's tested without a GPU.

use glam::Vec3;

/// The slices of the spectrum, one a band's blasts.
pub const BANDS: usize = 12;

/// The most blasts alive at once, burning or only pushing. Another takes
/// the place of the oldest.
pub const MOST: usize = 12;

/// How long its fireball burns and its shell pushes, to 1/e in seconds, at
/// the bass and the top.
const BURN: (f32, f32) = (0.6, 0.25);
/// How large a full hit's fireball grows, in sides, at the bass and the top.
/// Up, a kick fills a third of the frame; down, they're pops.
const SIZE: (f32, f32) = (0.06, 0.03);

/// How hard a blast's shell pushes at its start, as divergence a second at
/// a full hit. A flare throws a jet's root out at 30; up, a blast shoves the
/// whole web; down, it only burns.
const PUSH: f32 = 140.0;

/// The gust a band has to reach to set a blast off, the shortest gap
/// between any two blasts, in seconds of the wall's time, and how hard a
/// rise gusts: as the sim's own gust, a rise in the band. Down on the first
/// two, blasts come thick and fast and stop being events: at 0.65 and 3 s
/// a drop went off every three seconds and read as the scene's weather.
const GUST_ON: f32 = 0.75;
const GAP: f32 = 9.0;
const GUST_RISE: f32 = 0.25;
const GUST_TIME: f32 = 0.3;
/// How hard a kick has to be to set the bass off, and a hit on the kit the
/// top: a hard one, not every kick of a four on the floor.
const KICK_ON: f32 = 0.85;

/// The weakest blast, against a full hit: below it a gust sets nothing off,
/// so only a strong hit in loud music goes off.
const WEAKEST: f32 = 0.55;

/// How much of the spectrum has to be sounding at once, as the bands' mean
/// loudness, for a hit to set a blast off: a drop or a full accent, not a
/// lone piano note however hard it's struck.
const FULL: f32 = 0.4;

/// How far through its burn the last blast has to be before another can go
/// off, so they come one at a time.
const ONE_AT_A_TIME: f32 = 1.5;

/// How far from the middle blasts land, in sides, at the most. They stay
/// inside the fade, where there's room for the fireball.
const REACH: f32 = 0.3;

/// One blast.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Blast {
    pub centre: Vec3,
    /// Seconds since it went off.
    pub age: f32,
    /// Its band, 0..BANDS.
    pub band: usize,
    /// How hard it went off, 0..1 and a little over for a hard hit.
    pub strength: f32,
}

impl Blast {
    /// Where along the spectrum it sits, 0..1.
    pub fn at(&self) -> f32 {
        (self.band as f32 + 0.5) / BANDS as f32
    }

    /// 0 at the bass to 1 at the top.
    fn high(&self) -> f32 {
        self.band as f32 / (BANDS - 1) as f32
    }

    /// How long its shell and fireball last, to 1/e in seconds.
    pub fn burn(&self) -> f32 {
        lerp(BURN, self.high())
    }

    /// Whether anything of it is left for the sim to do.
    pub fn alive(&self) -> bool {
        self.age < 4.0 * self.burn()
    }

    /// How far its fireball has grown, in sides: fast at first, slowing as
    /// it reaches its size.
    pub fn radius(&self) -> f32 {
        let size = lerp(SIZE, self.high()) * (0.4 + 0.6 * self.strength.min(1.2));
        size * (1.0 - (-self.age / (0.35 * self.burn())).exp())
    }

    /// How hard its shell pushes now, as divergence a second.
    pub fn push(&self) -> f32 {
        PUSH * self.strength.min(1.2) * (-self.age / (0.5 * self.burn())).exp()
    }

    /// How hot its fireball burns now, 0 once it's out. Over 1 burns white.
    pub fn heat(&self) -> f32 {
        // Held only while it grows: past that the gas it lit burns on and
        // cools by itself, carried and torn by the flow.
        let held = 1.0 - smoothstep(0.5 * self.burn(), self.burn(), self.age);
        1.8 * self.strength.min(1.2) * held
    }
}

fn smoothstep(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// `a.0` at 0 to `a.1` at 1.
fn lerp(a: (f32, f32), t: f32) -> f32 {
    a.0 + (a.1 - a.0) * t.clamp(0.0, 1.0)
}

/// Three numbers in -1..1 from a seed, the same every time.
fn jitter(seed: u32) -> Vec3 {
    let mut v = seed.wrapping_mul(747_796_405).wrapping_add(2_891_336_453);
    let mut next = || {
        v ^= v >> 16;
        v = v.wrapping_mul(0x7feb_352d);
        v ^= v >> 15;
        v = v.wrapping_mul(0x846c_a68b);
        v ^= v >> 16;
        (v >> 8) as f32 / (1u32 << 23) as f32 - 1.0
    };
    Vec3::new(next(), next(), next())
}

/// What the music and the pointer say this step, as the blasts hear it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Hearing {
    /// Each slice's loudness, 0..1.
    pub energy: [f32; BANDS],
    /// How far the music opens the scene, 0..1: a hit sets off a blast only
    /// as big as this lets it.
    pub open: f32,
    /// A kick's and a hit on the kit's strength the step each fires, else 0.
    pub kick: f32,
    pub high: f32,
    /// Whether music plays: paused, nothing goes off.
    pub playing: bool,
    /// Where the pointer sets one off this step, if it does.
    pub at: Option<Vec3>,
}

#[derive(Clone, Debug)]
pub struct Blasts {
    blasts: Vec<Blast>,
    gust: [f32; BANDS],
    energy: [f32; BANDS],
    /// Seconds of the wall's time since the last blast went off.
    since: f32,
    /// Blasts so far, which seeds the next.
    count: u32,
    /// How hard the blasts set off this step went, summed.
    fresh: f32,
}

impl Default for Blasts {
    fn default() -> Blasts {
        Blasts {
            blasts: Vec::new(),
            gust: [0.0; BANDS],
            energy: [0.0; BANDS],
            since: GAP,
            count: 0,
            fresh: 0.0,
        }
    }
}

impl Blasts {
    /// Moves every blast on by `dt` seconds of the music's clock and sets off
    /// what's hit, heard over `wall` seconds of the wall's.
    pub fn advance(&mut self, hearing: &Hearing, dt: f32, wall: f32) {
        let dt = dt.clamp(0.0, 0.1);
        let wall = wall.clamp(0.0, 0.1);
        self.fresh = 0.0;
        for blast in &mut self.blasts {
            blast.age += dt;
        }
        self.blasts.retain(Blast::alive);
        self.since += wall;

        // One at a time: the last has to have mostly burnt before the next.
        let busy = self.blasts.iter().any(|b| b.age < ONE_AT_A_TIME * b.burn());

        let open = hearing.open.clamp(0.0, 1.0);
        let full = hearing
            .energy
            .iter()
            .map(|e| e.clamp(0.0, 1.0))
            .sum::<f32>()
            / BANDS as f32;
        let mut best: Option<(usize, f32)> = None;
        for k in 0..BANDS {
            let energy = hearing.energy[k].clamp(0.0, 1.0);
            let rise = (energy - self.energy[k]).max(0.0) / wall.max(1e-4);
            self.energy[k] = energy;
            self.gust[k] =
                (self.gust[k] * (-wall / GUST_TIME).exp()).max((rise * GUST_RISE).min(1.0));

            if !hearing.playing || busy || self.since < GAP || full < FULL {
                continue;
            }
            let kicked =
                (k < 2 && hearing.kick > KICK_ON) || (k >= BANDS - 2 && hearing.high > KICK_ON);
            let hit = self.gust[k] > GUST_ON || kicked;
            if !hit {
                continue;
            }

            // As strong as the hit and as far as the music opens the scene.
            let struck = if k < 2 {
                hearing.kick
            } else if k >= BANDS - 2 {
                hearing.high
            } else {
                0.0
            };
            let strength =
                (self.gust[k].max(struck) * (0.5 + 0.5 * energy) * (0.3 + 0.7 * open)).min(1.2);
            if strength < WEAKEST {
                continue;
            }
            if best.is_none_or(|(_, s)| strength > s) {
                best = Some((k, strength));
            }
        }

        // The strongest of the step's hits goes off, alone.
        if let Some((k, strength)) = best {
            self.since = 0.0;
            self.gust[k] = 0.0;
            self.go_off(k, strength, None);
        }

        // The pointer sets one off where it says, in the loudest band.
        if let Some(point) = hearing.at {
            let loudest = (0..BANDS)
                .max_by(|&a, &b| self.energy[a].total_cmp(&self.energy[b]))
                .unwrap_or(0);
            let point = point.clamp(Vec3::splat(-REACH), Vec3::splat(REACH));
            self.since = 0.0;
            self.go_off(loudest, 0.9, Some(point));
        }
    }

    /// Sets a blast of `band` off at `strength`, somewhere of its own or `at`.
    fn go_off(&mut self, band: usize, strength: f32, at: Option<Vec3>) {
        self.count = (self.count + 1) & 0x00ff_ffff;
        let seed = self.count;

        // Anywhere in a ball inside the fade, the bass a little nearer the
        // middle so its big fireballs keep in frame.
        let high = band as f32 / (BANDS - 1) as f32;
        let centre = at.unwrap_or_else(|| {
            let mut p = jitter(seed);
            if p.length() > 1.0 {
                p = p.normalize() * jitter(seed ^ 0x55).x.abs();
            }
            p * REACH * (0.6 + 0.4 * high)
        });

        if self.blasts.len() >= MOST {
            self.blasts.remove(0);
        }
        self.fresh += strength;
        self.blasts.push(Blast {
            centre,
            age: 0.0,
            band,
            strength,
        });
    }

    /// How hard the blasts set off on the last step went, summed: 0 when
    /// none did.
    pub fn fresh(&self) -> f32 {
        self.fresh
    }

    pub fn blasts(&self) -> &[Blast] {
        &self.blasts
    }

    /// The blast set off last, for the scene to land where it likes.
    pub fn newest(&self) -> Option<&Blast> {
        self.blasts.last()
    }

    pub fn newest_mut(&mut self) -> Option<&mut Blast> {
        self.blasts.last_mut()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 60.0;

    fn loud() -> Hearing {
        Hearing {
            open: 1.0,
            playing: true,
            ..Hearing::default()
        }
    }

    #[test]
    fn a_hit_sets_its_band_off_and_it_burns_out() {
        let mut blasts = Blasts::default();
        let mut hearing = Hearing {
            energy: [0.5; BANDS],
            ..loud()
        };
        for _ in 0..(2.0 * GAP * 60.0) as usize {
            blasts.advance(&hearing, DT, DT);
        }
        hearing.energy[6] = 1.0;
        hearing.energy[7] = 0.6;
        blasts.advance(&hearing, DT, DT);
        assert_eq!(blasts.blasts().len(), 1);
        let blast = blasts.blasts()[0];
        assert_eq!(blast.band, 6);
        assert!(blast.centre.length() <= REACH * 1.01, "{blast:?}");

        for _ in 0..60 * 4 {
            blasts.advance(&hearing, DT, DT);
        }
        assert!(blasts.blasts().is_empty());
    }

    #[test]
    fn the_bass_goes_big_and_slow_and_the_highs_small_and_sharp() {
        let at = |band| Blast {
            centre: Vec3::ZERO,
            age: 1.0,
            band,
            strength: 1.0,
        };
        assert!(at(0).radius() > 1.8 * at(11).radius());
        assert!(at(0).burn() > at(11).burn());
    }

    #[test]
    fn quiet_or_paused_music_sets_nothing_off() {
        let mut blasts = Blasts::default();
        let mut hearing = Hearing {
            open: 0.0,
            playing: true,
            ..Hearing::default()
        };
        for step in 0..600 {
            hearing.energy = [if step % 20 < 10 { 0.15 } else { 0.0 }; BANDS];
            blasts.advance(&hearing, DT, DT);
        }
        assert!(blasts.blasts().is_empty());

        let mut hearing = Hearing {
            playing: false,
            ..loud()
        };
        for step in 0..600 {
            hearing.energy = [if step % 20 < 10 { 1.0 } else { 0.0 }; BANDS];
            hearing.kick = 1.0;
            blasts.advance(&hearing, DT, DT);
        }
        assert!(blasts.blasts().is_empty());
    }

    #[test]
    fn a_busy_track_sets_one_off_every_several_seconds_at_most() {
        let mut blasts = Blasts::default();
        let mut hearing = loud();
        let mut gone_off = 0;
        // A minute of a busy drop: every band hit four times a second, a
        // hard kick on every beat and the hats on every eighth.
        for step in 0..60 * 60u32 {
            hearing.energy = std::array::from_fn(|k| {
                if (step + k as u32 * 5) % 15 < 3 {
                    1.0
                } else {
                    0.4
                }
            });
            hearing.kick = if step.is_multiple_of(30) { 1.0 } else { 0.0 };
            hearing.high = if step.is_multiple_of(15) { 1.0 } else { 0.0 };
            blasts.advance(&hearing, DT, DT);
            if blasts.fresh() > 0.0 {
                gone_off += 1;
                let young = blasts.blasts().iter().filter(|b| b.age < b.burn()).count();
                assert_eq!(young, 1);
            }
        }
        assert!((4..=7).contains(&gone_off), "{gone_off}");
    }

    #[test]
    fn a_lone_note_sets_nothing_off_however_hard() {
        let mut blasts = Blasts::default();
        let mut hearing = loud();
        for step in 0..60 * 60u32 {
            hearing.energy = [0.05; BANDS];
            if step % 50 < 3 {
                hearing.energy[(step / 50) as usize % BANDS] = 1.0;
            }
            blasts.advance(&hearing, DT, DT);
        }
        assert!(blasts.blasts().is_empty());
    }

    #[test]
    fn the_pointer_sets_one_off_where_it_says() {
        let mut blasts = Blasts::default();
        let hearing = Hearing {
            at: Some(Vec3::new(0.1, -0.05, 0.2)),
            ..loud()
        };
        blasts.advance(&hearing, DT, DT);
        assert_eq!(blasts.blasts().len(), 1);
        assert!(
            blasts.blasts()[0]
                .centre
                .distance(Vec3::new(0.1, -0.05, 0.2))
                < 1e-6
        );
    }
}
