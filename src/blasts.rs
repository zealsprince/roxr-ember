//! The blasts: explosions at random points in the volume, set off by hits.
//! Each blast is three things at once: a pressure shell the sim puts into the
//! velocity field at its centre, which shoves the gas already there outward,
//! so older blasts are torn and pushed by new ones; a short-lived cluster of
//! jets firing outward from its centre, taken from the scene's pool of
//! emitters, whose gas burns white at the core and cools through the look's
//! colours into dark smoke; and a fireball of heat the sim holds at the
//! centre while it grows.
//!
//! A blast is a rare event: only a strong hit sets one off, the drop or a big
//! accent, one at a time and a few seconds apart at the most, so a busy track
//! gives one every few seconds and a quiet one almost none. The band sets its
//! colour and the hit's strength its size: the bass throws large slow ones,
//! the highs small sharp ones. Its age runs on the music's clock, so its
//! smoke hangs in a lull; what sets one off is heard on the wall's time. On
//! the CPU alone, so it's tested without a GPU.

use glam::Vec3;

use crate::hand::Touch;
use crate::mode::MAX_EMITTERS;

/// The slices of the spectrum, one a band's blasts.
pub const BANDS: usize = 12;

/// The most blasts alive at once, burning or only pushing. A thirteenth
/// takes the place of the oldest.
pub const MOST: usize = 12;

/// How many jets a blast fires, at the bass and at the top of the spectrum.
/// Down at the bass, a big blast is a few thick tongues; up at the highs, a
/// small one is a spiky star.
const JETS: (usize, usize) = (5, 8);
/// The fewest jets a blast gets when the pool is crowded: past this, a new
/// blast takes the oldest blast's jets instead of starving.
const FEWEST: usize = 3;

/// How long a blast's jets fire, at the bass and at the top, in seconds, at
/// a full hit. Up, the tongues run long; down, a flash.
const FIRE: (f32, f32) = (0.55, 0.22);
/// How long its fireball burns and its shell pushes, to 1/e in seconds, at
/// the bass and the top.
const BURN: (f32, f32) = (0.6, 0.25);
/// How large a full hit's fireball grows, in sides, at the bass and the top.
/// Up, a kick fills a third of the frame; down, they're pops.
const SIZE: (f32, f32) = (0.14, 0.05);
/// How fast a full hit's jets fire, in sides a second, at the bass and the
/// top: the highs are sharper and quicker, the bass heavier.
const SPEED: (f32, f32) = (0.55, 0.85);

/// How hard a blast's shell pushes at its start, as divergence a second at
/// a full hit. A flare throws a jet's root out at 30; up, a blast shoves the
/// whole volume; down, it only burns.
const PUSH: f32 = 140.0;

/// The gust a band has to reach to set a blast off, the shortest gap
/// between any two blasts, in seconds of the wall's time, and how hard a
/// rise gusts: as the sim's own gust, a rise in the band. Down on the first
/// two, blasts come thick and fast and stop being events.
const GUST_ON: f32 = 0.65;
const GAP: f32 = 3.0;
const GUST_RISE: f32 = 0.25;
const GUST_TIME: f32 = 0.3;
/// How hard a kick has to be to set the bass off, and a hit on the kit the
/// top: a hard one, not every kick of a four on the floor.
const KICK_ON: f32 = 0.7;

/// The weakest blast, against a full hit: below it a gust sets nothing off,
/// so only a strong hit in loud music goes off.
const WEAKEST: f32 = 0.45;

/// How far through its burn the last blast has to be before another can go
/// off, so they come one at a time.
const ONE_AT_A_TIME: f32 = 1.5;

/// How far from the middle blasts land, in sides, at the most. They stay
/// inside the fade, where there's room for the fireball.
const REACH: f32 = 0.27;

/// One blast.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Blast {
    pub centre: Vec3,
    /// Seconds since it went off.
    pub age: f32,
    /// Its band, 0..BANDS, and its place along the spectrum.
    pub band: usize,
    /// How hard it went off, 0..1 and a little over for a hard hit.
    pub strength: f32,
    /// Its own number, which picks its jets' ways.
    pub seed: u32,
    /// The first of its jets in the pool, and how many it holds there.
    pub first: usize,
    pub jets: usize,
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

    /// How long its jets fire, in seconds.
    pub fn fire(&self) -> f32 {
        lerp(FIRE, self.high()) * (0.5 + 0.5 * self.strength.min(1.0))
    }

    /// How long its shell and fireball last, to 1/e in seconds.
    pub fn burn(&self) -> f32 {
        lerp(BURN, self.high())
    }

    /// Whether its jets still fire.
    pub fn firing(&self) -> bool {
        self.age < self.fire()
    }

    /// Whether anything of it is left for the sim to do.
    pub fn alive(&self) -> bool {
        self.age < 4.0 * self.burn() || self.firing()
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

    /// Its jets' speed, in sides a second, and how much of it is left as
    /// they burn out.
    pub fn speed(&self) -> f32 {
        let left = 1.0 - (self.age / self.fire()).clamp(0.0, 1.0);
        lerp(SPEED, self.high()) * (0.5 + 0.5 * self.strength.min(1.2)) * (0.3 + 0.7 * left)
    }

    /// The way its jet `k` fires: spread over the sphere by the golden
    /// spiral, turned by its seed, so no two blasts fire the same star.
    pub fn way(&self, k: usize) -> Vec3 {
        let n = self.jets.max(1) as f32;
        let z = 1.0 - 2.0 * (k as f32 + 0.5) / n;
        let around = k as f32 * 2.399_963 + self.seed as f32 * 0.618;
        let ring = (1.0 - z * z).max(0.0).sqrt();
        let way = Vec3::new(ring * around.cos(), z, ring * around.sin());
        // A turn of the whole star by the seed, so the poles aren't always
        // up and down.
        let tilt = jitter(self.seed ^ 0x9e37) * 1.2;
        let q = glam::Quat::from_euler(glam::EulerRot::XYZ, tilt.x, tilt.y, tilt.z);
        q * way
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
    pub touch: Touch,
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
        self.free_jets();
        self.since += wall;

        // One at a time: the last has to have mostly burnt before the next.
        let busy = self.blasts.iter().any(|b| b.age < ONE_AT_A_TIME * b.burn());

        let open = hearing.open.clamp(0.0, 1.0);
        let mut best: Option<(usize, f32)> = None;
        for k in 0..BANDS {
            let energy = hearing.energy[k].clamp(0.0, 1.0);
            let rise = (energy - self.energy[k]).max(0.0) / wall.max(1e-4);
            self.energy[k] = energy;
            self.gust[k] =
                (self.gust[k] * (-wall / GUST_TIME).exp()).max((rise * GUST_RISE).min(1.0));

            if !hearing.playing || busy || self.since < GAP {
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

        // A click sets one off where it lands, in the loudest band.
        let touch = &hearing.touch;
        if touch.sparks > 0.0 && touch.reach > 0.0 {
            let loudest = (0..BANDS)
                .max_by(|&a, &b| self.energy[a].total_cmp(&self.energy[b]))
                .unwrap_or(0);
            let point = touch.point.clamp(Vec3::splat(-REACH), Vec3::splat(REACH));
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
        let wanted = (JETS.0 as f32 + (JETS.1 - JETS.0) as f32 * high).round() as usize;
        let mut blast = Blast {
            centre,
            age: 0.0,
            band,
            strength,
            seed,
            first: 0,
            jets: 0,
        };
        self.place_jets(&mut blast, wanted);
        self.blasts.push(blast);
    }

    /// Finds `wanted` jets in a row in the pool for `blast`: free ones, or
    /// fewer when the pool is crowded, or the oldest firing blast's.
    fn place_jets(&mut self, blast: &mut Blast, wanted: usize) {
        let mut used = [false; MAX_EMITTERS];
        for b in self.blasts.iter().filter(|b| b.firing()) {
            for slot in used.iter_mut().skip(b.first).take(b.jets) {
                *slot = true;
            }
        }

        // The longest free run, from the start.
        let (mut best, mut best_len, mut run_start, mut run_len) = (0, 0, 0, 0);
        for (i, &u) in used.iter().enumerate() {
            if u {
                run_len = 0;
                run_start = i + 1;
            } else {
                run_len += 1;
                if run_len > best_len {
                    best = run_start;
                    best_len = run_len;
                }
                if best_len >= wanted {
                    break;
                }
            }
        }

        if best_len >= FEWEST.min(wanted) {
            blast.first = best;
            blast.jets = wanted.min(best_len);
            return;
        }

        // Crowded: the oldest firing blast gives up its jets to the new one.
        if let Some(oldest) = self
            .blasts
            .iter_mut()
            .filter(|b| b.firing())
            .min_by(|a, b| b.age.total_cmp(&a.age))
        {
            blast.first = oldest.first;
            blast.jets = oldest.jets.min(wanted);
            oldest.jets = 0;
        }
    }

    /// A blast whose jets have stopped gives its slots back.
    fn free_jets(&mut self) {
        for blast in &mut self.blasts {
            if !blast.firing() {
                blast.jets = 0;
            }
        }
    }

    /// How hard the blasts set off on the last step went, summed: 0 when
    /// none did.
    pub fn fresh(&self) -> f32 {
        self.fresh
    }

    pub fn blasts(&self) -> &[Blast] {
        &self.blasts
    }

    /// Every jet in the pool this step: the blast that holds it and which of
    /// its jets it is, or none for a free one.
    pub fn pool(&self) -> [Option<(usize, usize)>; MAX_EMITTERS] {
        let mut pool = [None; MAX_EMITTERS];
        for (b, blast) in self.blasts.iter().enumerate() {
            for k in 0..blast.jets {
                if let Some(slot) = pool.get_mut(blast.first + k) {
                    *slot = Some((b, k));
                }
            }
        }
        pool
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
        let mut hearing = loud();
        // Longer than a band's gap, so the first hit isn't held off.
        for _ in 0..(2.0 * GAP * 60.0) as usize {
            blasts.advance(&hearing, DT, DT);
        }
        hearing.energy[6] = 1.0;
        hearing.energy[7] = 0.6;
        blasts.advance(&hearing, DT, DT);
        assert_eq!(blasts.blasts().len(), 1);
        let blast = blasts.blasts()[0];
        assert_eq!(blast.band, 6);
        assert!(blast.jets >= FEWEST && blast.firing());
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
            seed: 1,
            first: 0,
            jets: 5,
        };
        assert!(at(0).radius() > 1.8 * at(11).radius());
        assert!(at(0).burn() > at(11).burn());
        let fresh = |band| Blast {
            age: 0.0,
            ..at(band)
        };
        assert!(fresh(11).speed() > fresh(0).speed());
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
    fn a_drop_shares_the_pool_and_no_jet_is_held_twice() {
        let mut blasts = Blasts::default();
        let mut hearing = loud();
        for step in 0..60 * 20u32 {
            hearing.energy = std::array::from_fn(|k| {
                if (step + k as u32 * 3) % 24 < 2 {
                    1.0
                } else {
                    0.1
                }
            });
            hearing.kick = if step.is_multiple_of(15) { 1.0 } else { 0.0 };
            hearing.high = if step.is_multiple_of(7) { 1.0 } else { 0.0 };
            blasts.advance(&hearing, DT, DT);

            let mut held = [0; MAX_EMITTERS];
            for b in blasts.blasts() {
                assert!(b.first + b.jets <= MAX_EMITTERS, "{b:?}");
                for slot in held.iter_mut().skip(b.first).take(b.jets) {
                    *slot += 1;
                }
            }
            assert!(held.iter().all(|&h| h <= 1), "{held:?}");
            assert!(blasts.blasts().len() <= MOST);
        }
    }

    #[test]
    fn a_busy_track_sets_one_off_every_few_seconds_at_most() {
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
                    0.2
                }
            });
            hearing.kick = if step.is_multiple_of(30) { 1.0 } else { 0.0 };
            hearing.high = if step.is_multiple_of(15) { 1.0 } else { 0.0 };
            blasts.advance(&hearing, DT, DT);
            if blasts.fresh() > 0.0 {
                gone_off += 1;
                // Never two at once.
                let young = blasts.blasts().iter().filter(|b| b.age < b.burn()).count();
                assert_eq!(young, 1);
            }
        }
        assert!((5..=20).contains(&gone_off), "{gone_off}");
    }

    #[test]
    fn every_jet_of_a_blast_fires_a_way_of_its_own() {
        let blast = Blast {
            centre: Vec3::ZERO,
            age: 0.0,
            band: 3,
            strength: 1.0,
            seed: 77,
            first: 0,
            jets: 6,
        };
        let ways: Vec<Vec3> = (0..6).map(|k| blast.way(k)).collect();
        for (i, a) in ways.iter().enumerate() {
            assert!((a.length() - 1.0).abs() < 1e-4);
            for b in &ways[i + 1..] {
                assert!(a.dot(*b) < 0.9, "{a} {b}");
            }
        }
    }
}
