//! Mandala: rings of petals round a centre facing the camera, each ring turning its own way.
//!
//! Each of the six layers belongs to two bands and turns faster while they sound, the
//! layers alternating in direction. The whole opens as the music builds, its petals
//! lengthening and its rings spreading, and folds in again when it quiets. A kick sends a
//! thin ring rippling out from the middle. The petals are particles that move with their
//! layer and fade within half a second, so a turning layer stays crisp.

use glam::Vec3;

pub const LAYERS: usize = 6;
pub const RIPPLES: usize = 3;
pub const SLOTS: usize = LAYERS + RIPPLES;

const BANDS: usize = 12;

/// Each layer's inner radius, petal count and petal length when fully open.
const SHAPES: [(f32, f32, f32); LAYERS] = [
    (0.02, 6.0, 0.05),
    (0.06, 8.0, 0.06),
    (0.11, 12.0, 0.06),
    (0.16, 12.0, 0.07),
    (0.22, 16.0, 0.07),
    (0.28, 24.0, 0.06),
];

const WIDTH: f32 = 0.28;

const SPIN: (f32, f32) = (0.08, 0.45);

const OPEN: (f32, f32) = (0.35, 1.0);
const OPEN_EASE: (f32, f32) = (1.2, 3.0);

const RIPPLE_ON: f32 = 0.35;
const RIPPLE_GAP: f32 = 0.25;
const RIPPLE_SPEED: f32 = 0.22;
const RIPPLE_REACH: f32 = 0.42;

#[derive(Clone, Copy, Debug, Default)]
pub struct Hearing {
    pub energy: [f32; BANDS],
    pub level: f32,
    pub kick: f32,
    pub playing: bool,
    pub calm: bool,
}

/// One layer or ripple as the sim seeds it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    Petals {
        radius: f32,
        count: f32,
        length: f32,
        width: f32,
        curl: f32,
        phase: f32,
        spin: f32,
        at: f32,
        weight: f32,
    },
    Ripple {
        radius: f32,
        at: f32,
        weight: f32,
    },
}

#[derive(Clone, Copy, Debug)]
struct Ripple {
    age: f32,
    strength: f32,
    band: usize,
}

#[derive(Clone, Debug)]
pub struct Mandala {
    phases: [f32; LAYERS],
    spins: [f32; LAYERS],
    open: f32,
    time: f32,
    ripples: [Ripple; RIPPLES],
    since_ripple: f32,
}

impl Default for Mandala {
    fn default() -> Mandala {
        Mandala {
            phases: std::array::from_fn(|k| 0.3 * k as f32),
            spins: [0.0; LAYERS],
            open: OPEN.0,
            time: 0.0,
            ripples: [Ripple {
                age: f32::MAX,
                strength: 0.0,
                band: 0,
            }; RIPPLES],
            since_ripple: RIPPLE_GAP,
        }
    }
}

impl Mandala {
    pub fn advance(&mut self, hearing: &Hearing, dt: f32, wall: f32) {
        let dt = dt.clamp(0.0, 0.1);
        let wall = wall.clamp(0.0, 0.1);
        self.time += dt;

        let level = hearing.level.clamp(0.0, 1.0);
        let goal = OPEN.0 + (OPEN.1 - OPEN.0) * level;
        let ease = if goal > self.open {
            OPEN_EASE.0
        } else {
            OPEN_EASE.1
        };
        self.open += (goal - self.open) * (1.0 - (-dt / ease).exp());

        for k in 0..LAYERS {
            let energy = 0.5 * (hearing.energy[2 * k] + hearing.energy[2 * k + 1]).clamp(0.0, 2.0);
            let way = if k % 2 == 0 { 1.0 } else { -1.0 };
            self.spins[k] = way * (SPIN.0 + (SPIN.1 - SPIN.0) * energy);
            self.phases[k] = (self.phases[k] + self.spins[k] * dt) % std::f32::consts::TAU;
        }

        for ripple in &mut self.ripples {
            ripple.age = (ripple.age + dt).min(f32::MAX / 2.0);
        }
        self.since_ripple += wall;
        let kick = hearing.kick.clamp(0.0, 1.0);
        if hearing.playing && !hearing.calm && kick > RIPPLE_ON && self.since_ripple >= RIPPLE_GAP {
            self.since_ripple = 0.0;
            let slot = (0..RIPPLES)
                .max_by(|&a, &b| self.ripples[a].age.total_cmp(&self.ripples[b].age))
                .unwrap_or(0);
            let band = (0..BANDS)
                .max_by(|&a, &b| hearing.energy[a].total_cmp(&hearing.energy[b]))
                .unwrap_or(0);
            self.ripples[slot] = Ripple {
                age: 0.0,
                strength: kick,
                band,
            };
        }
    }

    pub fn parts(&self) -> [Part; SLOTS] {
        std::array::from_fn(|i| {
            if i < LAYERS {
                let (radius, count, length) = SHAPES[i];
                let open = self.open;
                let length = length * (0.3 + 0.7 * open);
                Part::Petals {
                    radius: radius * (0.6 + 0.4 * open),
                    count,
                    length,
                    width: WIDTH * length,
                    curl: 0.4 * (self.time * 0.2 + i as f32).sin(),
                    phase: self.phases[i],
                    spin: self.spins[i],
                    at: (2.0 * i as f32 + 1.0) / BANDS as f32,
                    weight: count * length,
                }
            } else {
                let ripple = self.ripples[i - LAYERS];
                let radius = ripple.age * RIPPLE_SPEED;
                let left = (1.0 - radius / RIPPLE_REACH).max(0.0);
                Part::Ripple {
                    radius: radius.min(RIPPLE_REACH),
                    at: (ripple.band as f32 + 0.5) / BANDS as f32,
                    weight: ripple.strength * left * 2.0,
                }
            }
        })
    }
}

/// The plane the mandala lies in faces the camera along +z.
pub const FACING: Vec3 = Vec3::Z;

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 60.0;

    #[test]
    fn layers_turn_their_own_ways_faster_with_their_bands() {
        let mut mandala = Mandala::default();
        let mut hearing = Hearing {
            playing: true,
            ..Hearing::default()
        };
        hearing.energy[0] = 1.0;
        hearing.energy[1] = 1.0;
        for _ in 0..30 {
            mandala.advance(&hearing, DT, DT);
        }
        assert!(mandala.spins[0] > 0.0 && mandala.spins[1] < 0.0);
        assert!(mandala.spins[0].abs() > 2.0 * mandala.spins[2].abs());
    }

    #[test]
    fn it_opens_as_the_music_builds_and_folds_when_it_quiets() {
        let mut mandala = Mandala::default();
        let quiet = mandala.open;
        let loud = Hearing {
            level: 1.0,
            playing: true,
            ..Hearing::default()
        };
        for _ in 0..60 * 6 {
            mandala.advance(&loud, DT, DT);
        }
        assert!(mandala.open > 0.9, "{}", mandala.open);
        for _ in 0..60 * 15 {
            mandala.advance(&Hearing::default(), DT, DT);
        }
        assert!(mandala.open < quiet + 0.05, "{}", mandala.open);
    }

    #[test]
    fn a_kick_ripples_out_and_fades() {
        let mut mandala = Mandala::default();
        let mut hearing = Hearing {
            playing: true,
            kick: 0.8,
            ..Hearing::default()
        };
        mandala.advance(&hearing, DT, DT);
        hearing.kick = 0.0;
        let weight = |m: &Mandala| {
            m.parts()
                .iter()
                .map(|p| match p {
                    Part::Ripple { weight, .. } => *weight,
                    Part::Petals { .. } => 0.0,
                })
                .sum::<f32>()
        };
        assert!(weight(&mandala) > 0.3);
        for _ in 0..60 * 3 {
            mandala.advance(&hearing, DT, DT);
        }
        assert_eq!(weight(&mandala), 0.0);
    }
}
