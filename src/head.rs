//! The head mode's head: where it is and which way it's going. It steers
//! rather than following a drawn path: its heading turns at a rate that is
//! a sum of slow sines whose periods never line up, and a pull towards the
//! centre that only takes hold near the edge of its reach. So it wanders
//! the volume on a smooth line that never closes on itself and never
//! doubles back on a hairpin, at a speed in sides a second.
//!
//! The music nudges the speed and the strength, both eased over seconds, so
//! a drop speeds the head up and a break slows it without a jerk. On the CPU
//! alone, so it's tested without a GPU.

use glam::{Quat, Vec3};

/// How far from the centre the head roams before the pull turns it back, in
/// sides: it starts to turn at half of this, and at full speed it swings
/// past by about a third before it's round. It has to leave the trail room
/// behind the head inside the fade, which starts at 0.38. Up, the head roams
/// wider and its trail is cut at the edge sooner.
pub const REACH: f32 = 0.18;

/// The head's speed at rest and what the music at full adds, sides a
/// second. Up on the first, the head crosses the volume faster and its trail
/// stretches thin; up on the second, a drop sends it darting.
const SPEED: f32 = 0.05;
const MUSIC_SPEED: f32 = 0.09;

/// How long the speed takes to follow the music, to 1/e in seconds. Down,
/// the head lurches on every hit; up, it only answers whole passages.
const SPEED_EASE: f32 = 1.6;

/// How long the strength takes to rise and to fall, to 1/e in seconds. The
/// rise is quick so a hit swells the head at once; the fall is slow so it
/// shrinks back calmly.
const STRENGTH_RISE: f32 = 0.08;
const STRENGTH_FALL: f32 = 0.6;

/// How fast the head turns as it wanders, radians a second at most on each
/// axis. Up, it weaves in tight loops; down, it sweeps in long arcs.
const WANDER: f32 = 0.9;

/// How hard the pull towards the centre turns the head at the edge of its
/// reach, radians a second. It has to beat the wander there or the head
/// leaves the volume.
const PULL: f32 = 4.0;

/// Each axis of the turn rate is two sines, their rates irrational multiples
/// of one another: (share of `WANDER`, radians a second, offset).
const WAVES: [[(f32, f32, f32); 2]; 3] = [
    [(0.6, 0.31, 0.3), (0.4, 0.5016, 1.1)],
    [(0.55, 0.3686, 0.7), (0.45, 0.6932, 2.0)],
    [(0.6, 0.2581, 2.3), (0.4, 0.5369, 4.1)],
];

/// The wander's turn rate `t` seconds in, a vector whose direction is the
/// axis the heading turns round and whose length is how fast.
fn wander(t: f64) -> Vec3 {
    let axis = |waves: &[(f32, f32, f32); 2]| {
        waves
            .iter()
            .map(|&(share, rate, offset)| {
                share * (t * f64::from(rate) + f64::from(offset)).sin() as f32
            })
            .sum::<f32>()
    };
    Vec3::new(axis(&WAVES[0]), axis(&WAVES[1]), axis(&WAVES[2])) * WANDER
}

#[derive(Clone, Copy, Debug)]
pub struct Head {
    /// Seconds of wandering, f64 so hours keep the sines exact.
    time: f64,
    /// Sides a second, eased.
    speed: f32,
    /// 0..1, eased: how hard the head burns.
    pub strength: f32,
    pub position: Vec3,
    /// The unit direction it's heading.
    pub heading: Vec3,
    /// Seconds its wander runs ahead of the clock, so heads that start
    /// together turn on paths of their own.
    offset: f64,
    /// How far it roams, its speed at rest and what the music adds, as
    /// [`REACH`], [`SPEED`] and [`MUSIC_SPEED`] for the head scene's.
    reach: f32,
    rest_speed: f32,
    music_speed: f32,
    /// How fast it turns as it wanders, as a share of [`WANDER`].
    turning: f32,
}

impl Default for Head {
    fn default() -> Head {
        Head {
            time: 0.0,
            speed: SPEED,
            strength: 0.0,
            position: Vec3::new(-0.1, 0.02, 0.0),
            heading: Vec3::new(0.8, 0.3, 0.5).normalize(),
            offset: 0.0,
            reach: REACH,
            rest_speed: SPEED,
            music_speed: MUSIC_SPEED,
            turning: 1.0,
        }
    }
}

/// How far a ribbon's head roams, and its speed at rest and what its band
/// adds, sides and sides a second. Up on the reach, the cords cross the
/// whole frame; up on the speeds, they're drawn out longer and thinner.
const STRAND_REACH: f32 = 0.4;
const STRAND_SPEED: f32 = 0.09;
const STRAND_MUSIC_SPEED: f32 = 0.16;
/// How fast a ribbon's head turns as it wanders, against the head scene's.
/// Down, the cords sweep in long arcs across the frame; up, they loop and
/// crumple into knots, which at the head scene's rate is what they did.
const STRAND_TURNING: f32 = 0.35;

impl Head {
    /// The `k`th of the ribbons' heads: its own place, heading and wander,
    /// roaming wider than the head scene's.
    pub fn strand(k: usize) -> Head {
        let f = k as f32;
        let angle = f * 2.39996;
        Head {
            position: Vec3::new(
                0.12 * angle.cos(),
                0.08 * (f * 1.3).sin(),
                0.12 * angle.sin(),
            ),
            heading: Vec3::new(
                (angle + 1.9).cos(),
                0.3 * (f * 0.7).cos(),
                (angle + 1.9).sin(),
            )
            .normalize(),
            offset: 97.0 * (k as f64 + 1.0),
            reach: STRAND_REACH,
            rest_speed: STRAND_SPEED,
            music_speed: STRAND_MUSIC_SPEED,
            turning: STRAND_TURNING,
            ..Head::default()
        }
    }

    /// Moves the head on as [`Head::advance`] does, its heading also turned
    /// up or down at `climb` radians a second, up for more than zero.
    pub fn advance_climbing(&mut self, music: f32, climb: f32, dt: f32) {
        let climb = if climb.is_finite() { climb } else { 0.0 };
        let side = self.heading.cross(Vec3::Y).try_normalize();
        self.step(music, side.map_or(Vec3::ZERO, |side| side * climb), dt);
    }

    /// Moves the head on by `dt` seconds with the music at `music`, 0..1,
    /// which the speed and the strength follow at their own pace.
    pub fn advance(&mut self, music: f32, dt: f32) {
        self.step(music, Vec3::ZERO, dt);
    }

    fn step(&mut self, music: f32, extra: Vec3, dt: f32) {
        let music = if music.is_finite() {
            music.clamp(0.0, 1.0)
        } else {
            0.0
        };

        let target = self.rest_speed + self.music_speed * music;
        self.speed += (target - self.speed) * (1.0 - (-dt / SPEED_EASE).exp());

        let ease = if music > self.strength {
            STRENGTH_RISE
        } else {
            STRENGTH_FALL
        };
        self.strength += (music - self.strength) * (1.0 - (-dt / ease).exp());

        // The wander, and near the edge a turn towards the centre.
        self.time += f64::from(dt);
        let out = self.position.length();
        let inward = -self.position.normalize_or(Vec3::X);
        let pull = PULL * smoothstep(0.5 * self.reach, self.reach, out);

        // Round whatever axis turns the heading inward, at the full pull
        // while it still points outward, easing off as it comes round. One
        // pointing straight out turns any way at all.
        let across = self.heading.cross(inward);
        let axis = across
            .try_normalize()
            .unwrap_or_else(|| self.heading.any_orthogonal_vector().normalize());
        let facing = self.heading.dot(inward);
        let share = if facing < 0.0 {
            1.0
        } else {
            (4.0 * across.length()).min(1.0)
        };
        let turn = wander(self.time + self.offset) * self.turning + axis * pull * share + extra;

        let rotation = Quat::from_scaled_axis(turn * dt);
        self.heading = (rotation * self.heading).normalize_or(Vec3::X);
        self.position += self.heading * self.speed * dt;
    }

    /// Sides a second.
    pub fn speed(&self) -> f32 {
        self.speed
    }
}

fn smoothstep(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 60.0;

    #[test]
    fn the_head_stays_in_reach_and_never_retraces_itself() {
        // An hour of wandering at full speed.
        let mut head = Head::default();
        let start = head.position;
        let mut nearest = f32::MAX;
        let mut farthest = 0.0f32;
        for i in 0..60 * 3600 {
            head.advance(1.0, DT);
            farthest = farthest.max(head.position.length());
            if i > 60 * 20 {
                nearest = nearest.min(head.position.distance(start));
            }
        }
        assert!(farthest < 1.45 * REACH, "{farthest}");
        // It comes back near its start, as anything that fills a volume
        // does, but never onto it.
        assert!(nearest > 1e-4, "{nearest}");
    }

    #[test]
    fn the_head_never_turns_faster_than_its_wander_and_pull() {
        let mut head = Head::default();
        let limit = (WANDER * 3f32.sqrt() + PULL) * DT;
        for _ in 0..60 * 600 {
            let before = head.heading;
            head.advance(0.5, DT);
            let angle = before.dot(head.heading).clamp(-1.0, 1.0).acos();
            assert!(angle <= limit * 1.01, "{angle} in a step");
        }
    }

    #[test]
    fn the_head_moves_at_its_speed_without_a_jerk() {
        let mut head = Head::default();
        let mut last = head.position;
        let mut last_step = 0.0f32;
        let mut worst = 0.0f32;

        // A minute of a track that drops to full and back every few seconds.
        for i in 0..3600 {
            let music = if (i / 240) % 2 == 0 { 0.0 } else { 1.0 };
            head.advance(music, DT);
            let step = head.position.distance(last) / DT;
            if i > 0 {
                worst = worst.max((step - last_step).abs() / DT);
            }
            assert!(step < (SPEED + MUSIC_SPEED) * 1.05, "{step} sides a second");
            last = head.position;
            last_step = step;
        }

        // The speed never changes by more than a gentle acceleration, even
        // when the music jumps from nothing to full.
        assert!(worst < 0.1, "{worst} sides a second squared");
    }

    #[test]
    fn the_strength_rises_fast_and_falls_slow() {
        let mut head = Head::default();
        for _ in 0..12 {
            head.advance(1.0, DT);
        }
        assert!(head.strength > 0.8, "{}", head.strength);
        for _ in 0..12 {
            head.advance(0.0, DT);
        }
        assert!(head.strength > 0.6, "{}", head.strength);
    }
}
