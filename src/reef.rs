//! Reef: a slow drift over a reef of branching growths, with creatures in the water above.
//!
//! The reef is simply there: each colony grows out of sight ahead, quickly, and is finished
//! by the time the camera reaches it. Its strands are the sim's laid particles and stay put.
//!
//! Above the reef a few creatures swim, each either a jellyfish or a school of fish, chosen
//! again whenever one the camera has left behind turns up ahead. A beat pulses a jellyfish's
//! bell, thrusting it up, or sends a school darting.

use glam::{Quat, Vec3};

use crate::tendrils::Strand;

pub const TIPS: usize = 48;
pub const CREATURES: usize = 4;

/// The growing tips, then two for each creature: a jellyfish's bell and strands, or a school and nothing.
pub const SLOTS: usize = TIPS + 2 * CREATURES;

/// How many fish a school has, how long each is, and how fast the school swims and darts.
pub const SCHOOL_FISH: f32 = 10.0;
const FISH_LENGTH: f32 = 0.016;
const SCHOOL_SPEED: f32 = 0.04;
const SCHOOL_DART: f32 = 0.09;
const SCHOOL_SHARE: f32 = 0.6;

const JELLY_SIZE: (f32, f32) = (0.045, 0.07);
const JELLY_THRUST: f32 = 0.09;
const JELLY_DRAG: f32 = 1.4;
const JELLY_SINK: f32 = 0.006;
const JELLY_RELAX: f32 = 0.9;
const JELLY_IDLE: f32 = 2.6;
const JELLY_SQUEEZE: f32 = 0.3;

/// Jellyfish keep to the open water from just below the camera's eye line to this far above it.
const JELLY_BAND: (f32, f32) = (0.0, 0.14);
const JELLY_AHEAD: (f32, f32) = (0.43, 0.48);

const BANDS: usize = 12;

/// Growth is quick and out of sight, so the reef is already there when the camera arrives.
const SPEED: f32 = 0.25;
const MUSIC_SPEED: f32 = 0.1;

const TURNING: f32 = 5.0;
const CLIMB: f32 = 5.0;

const LENGTH: (f32, f32) = (0.12, 0.3);

const BRANCH_EVERY: (f32, f32) = (0.1, 0.22);
const BRANCH_ANGLE: (f32, f32) = (0.5, 1.0);

const BEAT_ON: f32 = 0.35;
const BEAT_GAP: f32 = 0.35;

const COLONY_EVERY: f32 = 2.6;
const COLONY_TIPS: usize = 5;

/// Past the reef's sight, so a colony grows and a creature arrives unseen, then comes out of the dark.
const AHEAD: (f32, f32) = (0.43, 0.48);

/// Colonies root this far below the camera, and a tip stops once it climbs to `CEILING` below its eye line.
pub const ROOT_DEPTH: f32 = 0.2;
const CEILING: f32 = 0.05;
const AHEAD_WIDE: f32 = 0.22;
const EDGE: f32 = 0.42;

#[derive(Clone, Copy, Debug)]
struct Tip {
    position: Vec3,
    last: Vec3,
    heading: Vec3,
    up: Vec3,
    band: usize,
    left: f32,
    until_branch: f32,
    time: f32,
    offset: f32,
    twist: f32,
}

impl Tip {
    fn alive(&self) -> bool {
        self.left > 0.0
    }
}

#[derive(Clone, Copy, Debug)]
struct Jelly {
    position: Vec3,
    velocity: Vec3,
    axis: Vec3,
    size: f32,
    squeeze: f32,
    since_pulse: f32,
    band: usize,
    seed: u32,
    time: f32,
    school: bool,
}

/// One creature as the sim needs it: a jellyfish's bell, or a school heading along `axis`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Jellyfish {
    pub centre: Vec3,
    pub axis: Vec3,
    pub size: f32,
    pub velocity: Vec3,
    pub at: f32,
    pub seed: u32,
    pub school: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Hearing {
    pub energy: [f32; BANDS],
    pub kick: f32,
    pub high: f32,
    pub playing: bool,
    pub calm: bool,
}

#[derive(Clone, Debug)]
pub struct Reef {
    tips: [Tip; TIPS],
    luck: u32,
    since_colony: f32,
    since_beat: f32,
    eye: Option<(Vec3, Vec3)>,
    jellies: [Jelly; CREATURES],
    next_jelly: usize,
}

impl Default for Reef {
    fn default() -> Reef {
        let tip = Tip {
            position: Vec3::ZERO,
            last: Vec3::ZERO,
            heading: Vec3::Y,
            up: Vec3::Y,
            band: 0,
            left: 0.0,
            until_branch: 1.0,
            time: 0.0,
            offset: 0.0,
            twist: 0.0,
        };
        let mut reef = Reef {
            tips: [tip; TIPS],
            luck: 0x3c6e_f372,
            since_colony: COLONY_EVERY,
            since_beat: BEAT_GAP,
            eye: None,
            jellies: std::array::from_fn(|k| Jelly {
                position: Vec3::new(-0.15 + 0.15 * k as f32, 0.08, -0.3),
                velocity: Vec3::ZERO,
                axis: Vec3::Y,
                size: JELLY_SIZE.0 + (JELLY_SIZE.1 - JELLY_SIZE.0) * (k % 2) as f32,
                squeeze: 0.0,
                since_pulse: k as f32,
                band: 2 + 3 * k,
                seed: 0x9e37 * (k as u32 + 1),
                time: 11.0 * k as f32,
                school: k % 2 == 1,
            }),
            next_jelly: 0,
        };
        for k in 0..3 {
            let root = Vec3::new(-0.2 + 0.2 * k as f32, -0.15, -0.25);
            reef.colony(root, k * 4);
        }
        reef
    }
}

impl Reef {
    pub fn watch(&mut self, eye: Vec3, forward: Vec3) {
        self.eye = Some((eye, forward));
    }

    pub fn advance(&mut self, hearing: &Hearing, dt: f32, wall: f32) {
        let dt = dt.clamp(0.0, 0.1);
        let wall = wall.clamp(0.0, 0.1);

        let eye = self.eye;
        let mut splits = Vec::new();
        for (k, tip) in self.tips.iter_mut().enumerate() {
            tip.last = tip.position;
            if !tip.alive() {
                continue;
            }
            let energy = hearing.energy[tip.band].clamp(0.0, 1.0);
            let speed = SPEED + MUSIC_SPEED * energy;
            tip.time += dt;
            tip.twist += 0.4 * dt;

            let climb = tip.heading.cross(tip.up) * CLIMB;
            let turn = wander(tip.time + tip.offset) * TURNING + climb;
            tip.heading = (Quat::from_scaled_axis(turn * dt) * tip.heading).normalize_or(tip.up);
            let step = tip.heading * speed * dt;
            let next = tip.position + step;
            tip.position = next - next.round();
            tip.last = tip.position - step;
            tip.left -= speed * dt;

            if let Some((eye, _)) = eye {
                let mut above = tip.position - eye;
                above -= above.round();
                if above.y > -CEILING {
                    tip.left = 0.0;
                    continue;
                }
            }

            tip.until_branch -= dt;
            if tip.until_branch <= 0.0 {
                splits.push(k);
            }
        }
        for k in splits {
            self.branch(k);
        }

        self.drift_jellies(dt);

        self.since_beat += wall;
        let beat = hearing.kick.max(hearing.high);
        if hearing.playing && !hearing.calm && beat > BEAT_ON && self.since_beat >= BEAT_GAP {
            self.since_beat = 0.0;
            self.next_jelly = (self.next_jelly + 1) % CREATURES;
            self.pulse(self.next_jelly, beat.min(1.0));
        }

        self.since_colony += wall;
        let growing = self.tips.iter().filter(|t| t.alive()).count();
        if self.since_colony >= COLONY_EVERY || growing < COLONY_TIPS {
            self.since_colony = 0.0;
            let root = self.ahead();
            let band = (next(&mut self.luck) >> 8) as usize % BANDS;
            self.colony(root, band);
        }
    }

    /// A jellyfish's bell squeezes and thrusts it along its axis; a school darts ahead.
    fn pulse(&mut self, k: usize, strength: f32) {
        let jelly = &mut self.jellies[k];
        jelly.since_pulse = 0.0;
        if jelly.school {
            jelly.velocity += jelly.axis * SCHOOL_DART * strength;
            return;
        }
        jelly.squeeze = 1.0;
        jelly.velocity += jelly.axis * JELLY_THRUST * strength;
    }

    fn drift_jellies(&mut self, dt: f32) {
        for k in 0..CREATURES {
            let jelly = &mut self.jellies[k];
            jelly.time += dt;
            jelly.since_pulse += dt;
            jelly.squeeze = (jelly.squeeze - dt / JELLY_RELAX).max(0.0);
            jelly.velocity *= (-JELLY_DRAG * dt).exp();

            if jelly.school {
                // A school keeps swimming along a heading that turns slowly, mostly level.
                let turn = wander(jelly.time * 0.25 + 31.0 * k as f32) * 0.5;
                let level = (jelly.axis + Vec3::new(turn.x, 0.2 * turn.y, turn.z) * dt)
                    .normalize_or(Vec3::X);
                jelly.axis =
                    Vec3::new(level.x, level.y.clamp(-0.25, 0.25), level.z).normalize_or(Vec3::X);
                let cruise = jelly.axis * SCHOOL_SPEED;
                jelly.velocity += (cruise - jelly.velocity) * (dt * 0.8).min(1.0);
            } else {
                jelly.velocity.y -= JELLY_SINK * dt;
                let sway = wander(jelly.time * 0.3 + 17.0 * k as f32) * 0.35;
                let goal = (Vec3::Y + sway).normalize_or(Vec3::Y);
                jelly.axis = jelly
                    .axis
                    .lerp(goal, (dt * 0.6).min(1.0))
                    .normalize_or(Vec3::Y);
            }

            let next = jelly.position + jelly.velocity * dt;
            jelly.position = next - next.round();

            if let Some((eye, _)) = self.eye {
                let mut above = jelly.position - eye;
                above -= above.round();
                if above.y < JELLY_BAND.0 {
                    jelly.velocity.y += 0.04 * dt;
                } else if above.y > JELLY_BAND.1 {
                    jelly.velocity.y -= 0.04 * dt;
                }
            }

            if jelly.since_pulse > JELLY_IDLE && !self.jellies[k].school {
                self.pulse(k, 0.6);
            }
        }

        let Some((eye, forward)) = self.eye else {
            return;
        };
        for k in 0..CREATURES {
            let mut to = self.jellies[k].position - eye;
            to -= to.round();
            if to.dot(forward) > -0.05 {
                continue;
            }
            let far = JELLY_AHEAD.0
                + (JELLY_AHEAD.1 - JELLY_AHEAD.0) * (0.5 + 0.5 * signed(&mut self.luck));
            let right = forward.cross(Vec3::Y).normalize_or(Vec3::X);
            let rise =
                JELLY_BAND.0 + (JELLY_BAND.1 - JELLY_BAND.0) * (0.5 + 0.5 * signed(&mut self.luck));
            let p = eye + forward * far + right * (0.18 * signed(&mut self.luck)) + Vec3::Y * rise;
            let school = 0.5 + 0.5 * signed(&mut self.luck) < SCHOOL_SHARE;
            let across_path = right * signed(&mut self.luck).signum();
            let seed = next(&mut self.luck);
            let jelly = &mut self.jellies[k];
            jelly.position = p - p.round();
            jelly.velocity = Vec3::ZERO;
            jelly.school = school;
            jelly.seed = seed;
            jelly.axis = if school { across_path } else { Vec3::Y };
        }
    }

    pub fn jellies(&self) -> [Jellyfish; CREATURES] {
        std::array::from_fn(|k| {
            let jelly = &self.jellies[k];
            Jellyfish {
                centre: jelly.position,
                axis: jelly.axis,
                size: if jelly.school {
                    FISH_LENGTH
                } else {
                    jelly.size * (1.0 - JELLY_SQUEEZE * jelly.squeeze)
                },
                velocity: jelly.velocity,
                at: (jelly.band as f32 + 0.5) / BANDS as f32,
                seed: jelly.seed,
                school: jelly.school,
            }
        })
    }

    fn ahead(&mut self) -> Vec3 {
        let Some((eye, forward)) = self.eye else {
            return Vec3::new(signed(&mut self.luck), -0.2, signed(&mut self.luck)) * 0.35;
        };
        let far = AHEAD.0 + (AHEAD.1 - AHEAD.0) * (0.5 + 0.5 * signed(&mut self.luck));
        // To the side along the ground, never up, so a colony stays below the eye line.
        let right = forward.cross(Vec3::Y).normalize_or(Vec3::X);
        let side = right * signed(&mut self.luck);
        let p = eye + forward * far + side * AHEAD_WIDE - Vec3::Y * ROOT_DEPTH;
        (p - p.round()).clamp(Vec3::splat(-EDGE), Vec3::splat(EDGE))
    }

    fn colony(&mut self, root: Vec3, band: usize) {
        let up = (Vec3::Y + unit(&mut self.luck) * 0.4).normalize_or(Vec3::Y);
        for n in 0..COLONY_TIPS {
            let around = n as f32 / COLONY_TIPS as f32 * std::f32::consts::TAU;
            let (first, second) = across(up);
            let lean = 0.5 + 0.3 * signed(&mut self.luck);
            let heading = (up + (first * around.cos() + second * around.sin()) * lean).normalize();
            self.spawn(root, heading, up, (band + n) % BANDS, 1.0);
        }
    }

    /// A tip splits: a new branch leaves it at an angle, with less length left to grow.
    fn branch(&mut self, k: usize) {
        let parent = self.tips[k];
        let gap = BRANCH_EVERY.0
            + (BRANCH_EVERY.1 - BRANCH_EVERY.0) * (0.5 + 0.5 * signed(&mut self.luck));
        self.tips[k].until_branch = gap;
        if !parent.alive() {
            return;
        }

        let angle = BRANCH_ANGLE.0
            + (BRANCH_ANGLE.1 - BRANCH_ANGLE.0) * (0.5 + 0.5 * signed(&mut self.luck));
        let (first, second) = across(parent.heading);
        let around = signed(&mut self.luck) * std::f32::consts::PI;
        let out = first * around.cos() + second * around.sin();
        let heading = (parent.heading * angle.cos() + out * angle.sin()).normalize();
        let band = (parent.band + 1 + (next(&mut self.luck) >> 8) as usize % 3) % BANDS;
        self.spawn(
            parent.position,
            heading,
            parent.up,
            band,
            0.6 * parent.left / LENGTH.1,
        );
    }

    fn spawn(&mut self, at: Vec3, heading: Vec3, up: Vec3, band: usize, share: f32) {
        let slot = (0..TIPS)
            .find(|&k| !self.tips[k].alive())
            .unwrap_or_else(|| {
                (0..TIPS)
                    .min_by(|&a, &b| self.tips[a].left.total_cmp(&self.tips[b].left))
                    .unwrap_or(0)
            });
        let length = LENGTH.0 + (LENGTH.1 - LENGTH.0) * (0.5 + 0.5 * signed(&mut self.luck));
        let gap = BRANCH_EVERY.0
            + (BRANCH_EVERY.1 - BRANCH_EVERY.0) * (0.5 + 0.5 * signed(&mut self.luck));
        self.tips[slot] = Tip {
            position: at,
            last: at,
            heading,
            up,
            band,
            left: length * share.clamp(0.2, 1.0),
            until_branch: gap,
            time: 0.0,
            offset: 53.0 * slot as f32 + 11.0 * signed(&mut self.luck),
            twist: signed(&mut self.luck) * std::f32::consts::PI,
        };
    }

    /// One strand a tip, with no length laid for one that's stopped growing.
    pub fn strands(&self) -> [Strand; TIPS] {
        std::array::from_fn(|k| {
            let tip = &self.tips[k];
            let (first, second) = across(tip.heading);
            Strand {
                position: tip.position,
                last: if tip.alive() { tip.last } else { tip.position },
                heading: tip.heading,
                side: first * tip.twist.cos() + second * tip.twist.sin(),
                at: (tip.band as f32 + 0.5) / BANDS as f32,
            }
        })
    }
}

const WAVES: [[(f32, f32, f32); 2]; 3] = [
    [(0.6, 0.41, 0.3), (0.4, 0.83, 1.1)],
    [(0.55, 0.37, 0.7), (0.45, 0.71, 2.0)],
    [(0.6, 0.29, 2.3), (0.4, 0.97, 4.1)],
];

fn wander(t: f32) -> Vec3 {
    let axis = |waves: &[(f32, f32, f32); 2]| {
        waves
            .iter()
            .map(|&(share, rate, offset)| share * (t * rate + offset).sin())
            .sum::<f32>()
    };
    Vec3::new(axis(&WAVES[0]), axis(&WAVES[1]), axis(&WAVES[2]))
}

fn across(axis: Vec3) -> (Vec3, Vec3) {
    let side = if axis.x.abs() > 0.9 { Vec3::Z } else { Vec3::X };
    let first = axis.cross(side).normalize_or(Vec3::Y);
    (first, axis.cross(first))
}

fn unit(luck: &mut u32) -> Vec3 {
    Vec3::new(signed(luck), signed(luck), signed(luck)).normalize_or(Vec3::Y)
}

fn signed(luck: &mut u32) -> f32 {
    (next(luck) >> 8) as f32 / (1u32 << 23) as f32 - 1.0
}

fn next(luck: &mut u32) -> u32 {
    let mut v = luck.wrapping_mul(747_796_405).wrapping_add(2_891_336_453);
    v ^= v >> 16;
    v = v.wrapping_mul(0x7feb_352d);
    v ^= v >> 15;
    v = v.wrapping_mul(0x846c_a68b);
    *luck = v ^ (v >> 16);
    *luck
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 60.0;

    fn playing() -> Hearing {
        Hearing {
            playing: true,
            ..Hearing::default()
        }
    }

    #[test]
    fn tips_grow_smoothly_climb_and_stop() {
        let mut reef = Reef::default();
        let mut hearing = playing();
        hearing.energy = [0.5; BANDS];
        let mut climbed = 0.0;
        let mut stopped = false;
        for _ in 0..60 * 60 {
            reef.advance(&hearing, DT, DT);
            stopped |= reef.tips.iter().any(|t| !t.alive());
            for strand in reef.strands() {
                let step = strand.position - strand.last;
                assert!(step.length() < 0.01, "a jump of {step}");
                climbed += step.y;
            }
        }
        assert!(
            climbed > 0.0,
            "the reef should grow upward on the whole: {climbed}"
        );
        assert!(stopped, "some tips should have stopped");
    }

    #[test]
    fn new_colonies_keep_coming() {
        let growing = |r: &Reef| r.tips.iter().filter(|t| t.alive()).count();
        let mut quiet = Reef::default();
        let mut most = 0;
        for _ in 0..60 * 120 {
            quiet.advance(&Hearing::default(), DT, DT);
            most = most.max(growing(&quiet));
        }
        assert!(most >= COLONY_TIPS, "it ran out of growth");
    }

    #[test]
    fn a_colony_starts_ahead_of_the_camera() {
        let mut reef = Reef::default();
        let forward = Vec3::new(0.0, 0.0, -1.0);
        reef.watch(Vec3::ZERO, forward);
        for _ in 0..10 {
            let root = reef.ahead();
            assert!(root.dot(forward) > 0.2, "{root}");
            assert!(root.abs().max_element() <= EDGE + 1e-6);
        }
    }

    #[test]
    fn nothing_grows_above_the_cameras_eye_line() {
        let mut reef = Reef::default();
        let eye = Vec3::new(0.0, 0.1, 0.0);
        reef.watch(eye, Vec3::new(0.0, 0.0, -1.0));
        let hearing = Hearing {
            energy: [1.0; BANDS],
            playing: true,
            ..Hearing::default()
        };
        for _ in 0..60 * 120 {
            reef.advance(&hearing, DT, DT);
            for tip in reef.tips.iter().filter(|t| t.alive()) {
                let mut above = tip.position - eye;
                above -= above.round();
                assert!(above.y <= -CEILING + 0.01, "{above}");
            }
        }
    }

    #[test]
    fn a_beat_thrusts_a_jellyfish_up_and_they_keep_to_the_open_water() {
        let mut reef = Reef::default();
        let eye = Vec3::new(0.0, 0.0, 0.0);
        reef.watch(eye, Vec3::new(0.0, 0.0, -1.0));
        let mut hearing = playing();
        for _ in 0..60 {
            reef.advance(&hearing, DT, DT);
        }
        let before = reef.jellies();
        reef.next_jelly = CREATURES - 1;
        hearing.kick = 0.9;
        reef.advance(&hearing, DT, DT);
        let k = reef.next_jelly;
        assert!(!reef.jellies[k].school);
        assert!(reef.jellies[k].velocity.y > 0.05, "{:?}", reef.jellies[k]);
        assert!(
            reef.jellies()[k].size < before[k].size,
            "the bell should squeeze"
        );

        hearing.kick = 0.0;
        for _ in 0..60 * 60 {
            reef.advance(&hearing, DT, DT);
            for jelly in reef.jellies() {
                let mut above = jelly.centre - eye;
                above -= above.round();
                assert!(
                    above.y > JELLY_BAND.0 - 0.12 && above.y < JELLY_BAND.1 + 0.12,
                    "{above}"
                );
            }
        }
    }
}
