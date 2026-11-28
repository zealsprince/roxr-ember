//! The fibres' bursts: twelve points, one a slice of the spectrum, each
//! throwing a spray of fine curved fibres outward when its slice is hit. A
//! burst's fibres grow from it for a moment, their tips slowing as they go,
//! and are left lying in the volume to drift where a slow flow combs them.
//!
//! Each slice bursts at a place of its own, the low slices near the middle
//! and the high ones further out, jittered so no two bursts land on the same
//! spot. A kick bursts the bass slices too. With nothing to burst on, each
//! point still sprouts a soft spray every few seconds, so the field never
//! empties. The flow's direction turns slowly and swings round at a new
//! section of the music. The fibres themselves are laid on the GPU, along
//! arcs worked out from what this hands it: where each burst is, how long
//! ago it went, its seed, its reach and how fast its tips slow. On the CPU
//! alone, so it's tested without a GPU.

use std::f32::consts::TAU;

use glam::Vec3;

use crate::hand::Touch;

/// The bursts, one a slice.
pub const BURSTS: usize = 12;

/// How long a burst's tips take to slow, to 1/e in seconds. Up, the fibres
/// unfurl slowly; down, they snap out.
pub const GROW: f32 = 0.22;

/// How long a burst counts as growing, as multiples of `GROW`: past it a
/// tip has all but stopped and lays no more.
pub const GROWN: f32 = 3.5;

/// How far a soft burst's fibres reach and what a full one adds, in sides.
/// Up, each burst throws a wider spray across the frame.
const REACH: f32 = 0.12;
const HIT_REACH: f32 = 0.14;

/// The gust a slice has to reach to burst, and the shortest gap between two
/// bursts of one slice, in seconds. As the sim's gust: a rise in its band.
const BURST_GUST: f32 = 0.35;
const GAP: f32 = 0.3;
const GUST_RISE: f32 = 0.25;
const GUST_TIME: f32 = 0.3;

/// The most bursts that grow at once. A step's particles are shared among
/// the bursts growing, and twelve at once on a drop spread them so thin each
/// fibre broke into dots; a hit while this many grow waits for one to stop.
const MAX_GROWING: usize = 5;

/// How hard a kick has to be to burst the bass slices.
const KICK_BURST: f32 = 0.4;

/// How long a point waits with nothing to burst on before it sprouts on its
/// own, at its soonest and latest, in seconds, and how strong that is.
const REST_WAIT: (f32, f32) = (2.5, 5.0);
const REST_STRENGTH: f32 = 0.6;

/// How far from the middle the bass bursts and the highest, in sides, and
/// how high the bursts spread above and below it. Up on the second, the
/// field reaches the frame's edges.
const PLACE: (f32, f32) = (0.06, 0.27);
const PLACE_HEIGHT: f32 = 0.2;
/// How far a burst lands off its slice's place, in sides.
const JITTER: f32 = 0.08;

/// How much of a burst's spray goes every way rather than along its lean,
/// 0..1, and how much the lean takes the comb's way rather than outward from
/// the middle. Down on the first, every burst throws one combed lock; at 1,
/// a ball like a dandelion's head.
const SPREAD: f32 = 0.5;
const LEAN_COMB: f32 = 0.6;

/// The flow combing the fibres: its speed at rest and what the level adds,
/// in sides a second, how fast its direction turns, radians a second, and
/// how far round it swings at a new section. Up on the first two, the field
/// streams across the frame; down, it hangs.
const COMB: f32 = 0.02;
/// How long ahead of the comb a burst lands upwind, in seconds: about half a
/// fibre's life.
const LEAD: f32 = 2.5;
const LEVEL_COMB: f32 = 0.035;
const COMB_TURN: f32 = 0.025;
const SECTION_SWING: f32 = 1.2;
const SECTION_RISE: f32 = 0.5;

/// What the music and the pointer say this step, as the fibres hear it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Hearing {
    pub energy: [f32; BURSTS],
    pub level: f32,
    pub kick: f32,
    pub surge: f32,
    pub touch: Touch,
}

/// One burst, as the GPU lays its fibres.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Burst {
    pub centre: Vec3,
    /// Seconds since it went.
    pub age: f32,
    /// Its own number, which picks every fibre's direction and bend. Under
    /// 2^24, so it goes to the GPU as a float exactly.
    pub seed: u32,
    /// How hard it went, 0..1 and over for a hard hit.
    pub strength: f32,
    /// How far its fibres reach, in sides.
    pub reach: f32,
    /// Outward from the middle, which its spray leans along.
    pub bias: Vec3,
    pub spread: f32,
    /// Seconds before it sprouts on its own.
    wait: f32,
}

impl Burst {
    /// How fast its tips still move, as a share of how fast they left.
    pub fn growth(&self) -> f32 {
        if self.age > GROWN * GROW {
            0.0
        } else {
            (-self.age / GROW).exp()
        }
    }
}

#[derive(Clone, Debug)]
pub struct Fibres {
    bursts: [Burst; BURSTS],
    gust: [f32; BURSTS],
    energy: [f32; BURSTS],
    /// Bursts so far, which seeds the next.
    count: u32,
    /// Which way the flow combs, radians round the vertical, and whether
    /// the phrase has sunk since the last swing, and the level last heard.
    comb: f32,
    sunk: bool,
    level: f32,
}

impl Default for Fibres {
    fn default() -> Fibres {
        let bursts = std::array::from_fn(|k| {
            let f = k as f32;
            Burst {
                centre: place(k, k as u32),
                // Staggered, so the field starts already sprouting.
                age: GROWN * GROW + f * 0.4,
                seed: k as u32 * 7919 + 1,
                strength: 0.0,
                reach: REACH,
                bias: Vec3::X,
                spread: SPREAD,
                wait: REST_WAIT.0 * (f * 0.618_034).fract(),
            }
        });
        Fibres {
            bursts,
            gust: [0.0; BURSTS],
            energy: [0.0; BURSTS],
            count: BURSTS as u32,
            comb: 0.0,
            sunk: false,
            level: 0.0,
        }
    }
}

/// Burst `k`'s place, its slice's own jittered by `seed`.
fn place(k: usize, seed: u32) -> Vec3 {
    let share = k as f32 / (BURSTS - 1) as f32;
    let angle = k as f32 * 2.399_963;
    let radius = PLACE.0 + (PLACE.1 - PLACE.0) * share;
    let height = PLACE_HEIGHT * ((k as f32 * 0.381_966).fract() * 2.0 - 1.0);
    let base = Vec3::new(radius * angle.cos(), height, radius * angle.sin());
    base + jitter(seed) * JITTER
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

impl Fibres {
    /// Moves every burst on by `dt` seconds and bursts what's hit.
    pub fn advance(&mut self, hearing: &Hearing, dt: f32) {
        let dt = dt.clamp(0.0, 0.1);

        self.comb = (self.comb + COMB_TURN * dt).rem_euclid(TAU);
        if hearing.surge < 0.0 {
            self.sunk = true;
        }
        if self.sunk && hearing.surge > SECTION_RISE {
            self.comb = (self.comb + SECTION_SWING).rem_euclid(TAU);
            self.sunk = false;
        }

        // A spray still growing drifts with the comb, so it stays rooted in
        // the fibres it has already laid.
        let comb = self.comb(hearing.level);
        self.level = hearing.level;
        for burst in &mut self.bursts {
            if burst.growth() > 0.0 {
                burst.centre += comb * dt;
            }
        }

        for k in 0..BURSTS {
            let energy = hearing.energy[k].clamp(0.0, 1.0);
            let rise = (energy - self.energy[k]).max(0.0) / dt.max(1e-4);
            self.energy[k] = energy;
            self.gust[k] =
                (self.gust[k] * (-dt / GUST_TIME).exp()).max((rise * GUST_RISE).min(1.0));

            let burst = &mut self.bursts[k];
            burst.age += dt;
            burst.wait -= dt;

            let kicked = k < 2 && hearing.kick > KICK_BURST;
            let hit = self.gust[k] > BURST_GUST || kicked;
            let room = self.bursts.iter().filter(|b| b.growth() > 0.0).count() < MAX_GROWING;
            let burst = &mut self.bursts[k];
            if !room {
                continue;
            }
            if hit && burst.age > GAP {
                let strength =
                    (self.gust[k] + 0.5 * energy).max(hearing.kick * f32::from(u8::from(kicked)));
                self.burst(k, strength.clamp(0.4, 1.3), None);
            } else if burst.wait <= 0.0 {
                self.burst(k, REST_STRENGTH, None);
            }
        }

        // A click bursts where it lands, in the slice that went longest ago.
        let touch = &hearing.touch;
        if touch.sparks > 0.0 && touch.reach > 0.0 {
            let oldest = (0..BURSTS)
                .max_by(|&a, &b| self.bursts[a].age.total_cmp(&self.bursts[b].age))
                .unwrap_or(0);
            let point = touch.point.clamp(Vec3::splat(-0.4), Vec3::splat(0.4));
            self.burst(oldest, 1.0, Some(point));
        }
    }

    /// Sets burst `k` off again at `strength`, at its slice's place or
    /// `at`.
    fn burst(&mut self, k: usize, strength: f32, at: Option<Vec3>) {
        self.count = (self.count + 1) & 0x00ff_ffff;
        let seed = self.count;
        // Upwind of its place by as far as the comb carries a fibre in half
        // its life, so the field the comb has carried stays round the middle.
        let upwind = -self.comb(self.level) * LEAD;
        let centre = at.unwrap_or_else(|| place(k, seed) + upwind);
        let wait = REST_WAIT.0 + (REST_WAIT.1 - REST_WAIT.0) * (0.5 + 0.5 * jitter(seed ^ 0x55).x);

        let comb = Vec3::new(self.comb.cos(), 0.0, self.comb.sin());
        let bias = centre.normalize_or(Vec3::Y) * (1.0 - LEAN_COMB) + comb * LEAN_COMB;
        self.bursts[k] = Burst {
            centre,
            age: 0.0,
            seed,
            strength,
            reach: REACH + HIT_REACH * strength.min(1.0),
            bias: bias.normalize_or(comb),
            spread: SPREAD,
            wait,
        };
    }

    pub fn bursts(&self) -> &[Burst; BURSTS] {
        &self.bursts
    }

    /// The velocity the flow combs the fibres with, in sides a second.
    pub fn comb(&self, level: f32) -> Vec3 {
        let speed = COMB + LEVEL_COMB * level.clamp(0.0, 1.0);
        Vec3::new(
            self.comb.cos(),
            0.3 * (0.7 * self.comb).sin(),
            self.comb.sin(),
        ) * speed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 60.0;

    #[test]
    fn a_hit_bursts_its_own_slice_and_the_rest_sprout_on_their_own() {
        let mut fibres = Fibres::default();
        let mut hearing = Hearing::default();
        for _ in 0..60 {
            fibres.advance(&hearing, DT);
        }
        let before = fibres.bursts()[5];

        hearing.energy[5] = 1.0;
        fibres.advance(&hearing, DT);
        let after = fibres.bursts()[5];
        assert!(after.age < DT && after.strength > 0.9, "{after:?}");
        assert_ne!(after.seed, before.seed);

        // Ten seconds of nothing: every point has sprouted at least once.
        hearing.energy = [0.0; BURSTS];
        let seeds = fibres.bursts().map(|b| b.seed);
        for _ in 0..600 {
            fibres.advance(&hearing, DT);
        }
        for (k, b) in fibres.bursts().iter().enumerate() {
            assert_ne!(b.seed, seeds[k], "burst {k} never sprouted");
            assert!(b.centre.abs().max_element() < 0.45, "{b:?}");
        }
    }

    #[test]
    fn a_burst_grows_then_stops() {
        let mut burst = Fibres::default().bursts()[0];
        burst.age = 0.0;
        assert_eq!(burst.growth(), 1.0);
        burst.age = GROW;
        assert!((burst.growth() - (-1.0f32).exp()).abs() < 1e-5);
        burst.age = GROWN * GROW + 0.01;
        assert_eq!(burst.growth(), 0.0);
    }

    #[test]
    fn seeds_stay_exact_as_floats() {
        let mut fibres = Fibres {
            count: 0x00ff_fff0,
            ..Fibres::default()
        };
        for k in 0..40 {
            fibres.burst(k % BURSTS, 1.0, None);
        }
        for b in fibres.bursts() {
            assert_eq!(b.seed as f32 as u32, b.seed);
        }
    }
}
