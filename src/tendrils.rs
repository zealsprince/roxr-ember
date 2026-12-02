//! Tendrils: tips wandering through a space that wraps, each laying a braid of a few strands
//! behind it for the camera to fly along.
//!
//! The strands are the sim's laid particles, as Circuit's traces are. Once laid, Fission's
//! flow bends them and blasts throw them about, so a braid that was neat goes wild. Four
//! tips belong to each band and run faster while it sounds. A beat pops the gas at a tip in
//! view, a hit sets a big blast off at its band's tip, and a tip the camera has left behind
//! starts again ahead of it.

use glam::{Quat, Vec3};

use crate::blasts::{self, Blasts};

pub const TIPS: usize = 48;
pub const SLOTS: usize = TIPS;

const BANDS: usize = 12;

const SPEED: f32 = 0.06;
const MUSIC_SPEED: f32 = 0.14;
const SPEED_EASE: f32 = 0.5;

const TURNING: f32 = 1.1;

/// How fast a braid's strands turn about its heading, in radians a second.
const TWIST: f32 = 0.6;

const POP_ON: f32 = 0.35;
const POP_GAP: f32 = 0.3;
const POP_STRENGTH: (f32, f32) = (0.8, 0.5);
const POP_SEEN: f32 = 0.6;

const AHEAD: (f32, f32) = (0.3, 0.45);
const AHEAD_WIDE: f32 = 0.2;
const RECYCLE: f32 = 0.8;
const BEHIND: f32 = 0.15;

const EDGE: f32 = 0.45;

#[derive(Clone, Copy, Debug)]
struct Tip {
    position: Vec3,
    last: Vec3,
    heading: Vec3,
    speed: f32,
    band: usize,
    time: f32,
    offset: f32,
    twist: f32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Hearing {
    pub energy: [f32; BANDS],
    pub open: f32,
    pub kick: f32,
    pub high: f32,
    pub playing: bool,
    pub calm: bool,
}

/// What the sim needs of one tip to lay its strands this step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Strand {
    pub position: Vec3,
    pub last: Vec3,
    pub heading: Vec3,
    pub side: Vec3,
    pub at: f32,
}

#[derive(Clone, Debug)]
pub struct Tendrils {
    tips: [Tip; TIPS],
    blasts: Blasts,
    luck: u32,
    since_pop: f32,
    since_recycle: f32,
    eye: Option<(Vec3, Vec3)>,
}

impl Default for Tendrils {
    fn default() -> Tendrils {
        let mut luck = 0x6a09_e667u32;
        let tips = std::array::from_fn(|k| {
            let position = Vec3::new(signed(&mut luck), signed(&mut luck), signed(&mut luck)) * 0.4;
            Tip {
                position,
                last: position,
                heading: unit(&mut luck),
                speed: SPEED,
                band: k % BANDS,
                time: 0.0,
                offset: 37.0 * k as f32,
                twist: signed(&mut luck) * std::f32::consts::PI,
            }
        });
        Tendrils {
            tips,
            blasts: Blasts::default(),
            luck,
            since_pop: POP_GAP,
            since_recycle: 0.0,
            eye: None,
        }
    }
}

impl Tendrils {
    pub fn watch(&mut self, eye: Vec3, forward: Vec3) {
        self.eye = Some((eye, forward));
    }

    pub fn advance(&mut self, hearing: &Hearing, dt: f32, wall: f32) {
        let dt = dt.clamp(0.0, 0.1);
        let wall = wall.clamp(0.0, 0.1);

        for tip in &mut self.tips {
            let energy = hearing.energy[tip.band].clamp(0.0, 1.0);
            let goal = SPEED + MUSIC_SPEED * energy;
            tip.speed += (goal - tip.speed) * (1.0 - (-dt / SPEED_EASE).exp());
            tip.time += dt;
            tip.twist += TWIST * dt * (0.5 + energy);

            let turn = wander(tip.time + tip.offset) * TURNING;
            tip.heading = (Quat::from_scaled_axis(turn * dt) * tip.heading).normalize_or(Vec3::X);
            let step = tip.heading * tip.speed * dt;
            let next = tip.position + step;
            tip.position = next - next.round();
            tip.last = tip.position - step;
        }

        self.since_recycle += wall;
        if self.since_recycle >= RECYCLE {
            self.since_recycle = 0.0;
            if let Some(k) = self.left_behind() {
                self.start_ahead(k);
            }
        }

        let blast_hearing = blasts::Hearing {
            energy: hearing.energy,
            open: hearing.open,
            kick: hearing.kick,
            high: hearing.high,
            playing: hearing.playing && !hearing.calm,
            at: None,
        };
        self.blasts.advance(&blast_hearing, dt, wall);
        if self.blasts.fresh() > 0.0 {
            let band = self.blasts.newest().map_or(0, |b| b.band.min(BANDS - 1));
            let k = (0..TIPS)
                .filter(|&k| self.tips[k].band == band)
                .max_by(|&a, &b| self.seen(a).total_cmp(&self.seen(b)))
                .unwrap_or(band);
            let at = self.tips[k].position;
            if let Some(blast) = self.blasts.newest_mut() {
                blast.centre = at;
            }
        }

        self.since_pop += wall;
        if hearing.playing && !hearing.calm && self.since_pop >= POP_GAP {
            let low = hearing.kick.clamp(0.0, 1.0);
            let high = hearing.high.clamp(0.0, 1.0);
            if low > POP_ON {
                self.pop(&hearing.energy, POP_STRENGTH.0 * low);
            } else if high > POP_ON {
                self.pop(&hearing.energy, POP_STRENGTH.1 * high);
            }
        }
    }

    fn pop(&mut self, energy: &[f32; BANDS], strength: f32) {
        let mut best = (0, f32::MIN);
        for k in 0..TIPS {
            let luck = (next(&mut self.luck) >> 8) as f32 / (1u32 << 24) as f32;
            let loud = energy[self.tips[k].band].clamp(0.0, 1.0);
            let score = loud + 0.4 * luck + 3.0 * self.seen(k);
            if score > best.1 {
                best = (k, score);
            }
        }

        let tip = self.tips[best.0];
        let strength = strength * (0.5 + 0.5 * energy[tip.band].clamp(0.0, 1.0));
        self.blasts.pop(tip.band, strength, tip.position);
        self.since_pop = 0.0;
    }

    fn seen(&self, k: usize) -> f32 {
        let Some((eye, forward)) = self.eye else {
            return 1.0;
        };
        let mut to = self.tips[k].position - eye;
        to -= to.round();
        let far = to.length();
        let ahead = (to.dot(forward) / far.max(1e-4)).max(0.0);
        ahead * (1.0 - (far / POP_SEEN).min(1.0))
    }

    fn left_behind(&self) -> Option<usize> {
        let (eye, forward) = self.eye?;
        (0..TIPS)
            .map(|k| {
                let mut to = self.tips[k].position - eye;
                to -= to.round();
                (k, -to.dot(forward))
            })
            .filter(|&(_, behind)| behind > BEHIND)
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(k, _)| k)
    }

    /// A fresh start ahead of the camera, heading roughly across its path so it crosses the view.
    fn start_ahead(&mut self, k: usize) {
        let Some((eye, forward)) = self.eye else {
            return;
        };
        let (first, second) = across(forward);
        let far = AHEAD.0 + (AHEAD.1 - AHEAD.0) * (0.5 + 0.5 * signed(&mut self.luck));
        let side = first * signed(&mut self.luck) + second * signed(&mut self.luck);
        let p = eye + forward * far + side * AHEAD_WIDE;
        let position = (p - p.round()).clamp(Vec3::splat(-EDGE), Vec3::splat(EDGE));
        let heading = (first * signed(&mut self.luck) + second * signed(&mut self.luck)
            - forward * 0.5)
            .normalize_or(first);

        let tip = &mut self.tips[k];
        tip.position = position;
        tip.last = position;
        tip.heading = heading;
    }

    pub fn strands(&self) -> [Strand; SLOTS] {
        std::array::from_fn(|k| {
            let tip = &self.tips[k];
            let (first, second) = across(tip.heading);
            Strand {
                position: tip.position,
                last: tip.last,
                heading: tip.heading,
                side: first * tip.twist.cos() + second * tip.twist.sin(),
                at: (tip.band as f32 + 0.5) / BANDS as f32,
            }
        })
    }

    pub fn blasts(&self) -> &Blasts {
        &self.blasts
    }
}

const WAVES: [[(f32, f32, f32); 2]; 3] = [
    [(0.6, 0.31, 0.3), (0.4, 0.5016, 1.1)],
    [(0.55, 0.3686, 0.7), (0.45, 0.6932, 2.0)],
    [(0.6, 0.2581, 2.3), (0.4, 0.5369, 4.1)],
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
            open: 1.0,
            playing: true,
            ..Hearing::default()
        }
    }

    #[test]
    fn tips_glide_smoothly_and_stay_in_the_space() {
        let mut tendrils = Tendrils::default();
        let mut hearing = playing();
        hearing.energy = [0.6; BANDS];
        for _ in 0..60 * 120 {
            tendrils.advance(&hearing, DT, DT);
            for strand in tendrils.strands() {
                let step = strand.position - strand.last;
                assert!(step.length() < 0.01, "a jump of {step}");
                assert!(strand.position.abs().max_element() <= 0.5);
                assert!((strand.side.length() - 1.0).abs() < 1e-3);
                assert!(strand.side.dot(strand.heading).abs() < 1e-3);
            }
        }
    }

    #[test]
    fn a_loud_band_runs_its_tips_faster() {
        let mut tendrils = Tendrils::default();
        let mut hearing = playing();
        hearing.energy[2] = 1.0;
        for _ in 0..60 * 3 {
            tendrils.advance(&hearing, DT, DT);
        }
        let strands = tendrils.strands();
        let step = |k: usize| (strands[k].position - strands[k].last).length();
        assert!(step(2) > 2.0 * step(3), "{} {}", step(2), step(3));
    }

    #[test]
    fn a_tip_left_behind_starts_again_ahead() {
        let mut tendrils = Tendrils::default();
        let forward = Vec3::new(0.0, 0.0, -1.0);
        tendrils.watch(Vec3::ZERO, forward);
        tendrils.tips[5].position = Vec3::new(0.0, 0.0, 0.4);
        for (k, tip) in tendrils.tips.iter_mut().enumerate() {
            if k != 5 {
                tip.position = Vec3::new(0.0, 0.0, -0.2);
            }
        }
        for _ in 0..(RECYCLE / DT) as usize + 2 {
            tendrils.advance(&playing(), DT, DT);
        }
        let mut to = tendrils.tips[5].position;
        to -= to.round();
        assert!(to.dot(forward) > 0.2, "{to}");
    }

    #[test]
    fn a_beat_pops_at_a_tip() {
        let mut tendrils = Tendrils::default();
        let mut hearing = playing();
        hearing.energy = [0.5; BANDS];
        hearing.kick = 0.6;
        tendrils.advance(&hearing, DT, DT);
        let popped = *tendrils.blasts().newest().unwrap();
        assert!(popped.beat);
        assert!(
            tendrils
                .strands()
                .iter()
                .any(|s| s.position.distance(popped.centre) < 0.01)
        );
    }
}
