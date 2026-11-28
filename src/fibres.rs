//! The fibres: six bundles of fine fibres strung across the volume between
//! anchor points, each a braid of eight, like the strings of an instrument
//! seen close up. Each bundle is two slices of the spectrum, and the music
//! plays them: a hit in a bundle's slices sends a pulse of light and
//! displacement running down that bundle alone, from one anchor to the
//! other, the braid opening as it passes. Between hits the bundles hang in
//! their shape, swaying a little with the music's loudness, and a quiet
//! passage leaves them nearly still. A new section of the music turns the
//! whole frame of strings a little. The fibres themselves are laid on the
//! GPU, re-laid along each string every step, from what this hands it. On
//! the CPU alone, so it's tested without a GPU.

use std::f32::consts::TAU;

use glam::Vec3;

use crate::hand::Touch;

/// The bundles, the fibres in each, and every fibre the scene throws.
pub const BUNDLES: usize = 6;
pub const PER: usize = 8;
pub const FIBRES: usize = BUNDLES * PER;

/// The slices of the spectrum, two to a bundle.
const SLICES: usize = 2 * BUNDLES;

/// How far either side of its middle a bundle reaches, in sides, and how far
/// its middle sags below the line between its anchors. Up on the first, the
/// strings run off the frame's edges.
const HALF: f32 = 0.36;
const SAG: f32 = 0.035;

/// How thick a bundle's braid is, in sides from its axis to a fibre, at rest
/// and what the level adds, and how many turns the braid makes along a
/// string. Up on the turns, a tight rope; down, loose parallel fibres.
pub const BRAID: f32 = 0.005;
const LEVEL_BRAID: f32 = 0.003;
pub const TURNS: f32 = 2.5;

/// How far a bundle sways at full loudness, in sides, and how slowly, in
/// radians a second. A quiet passage holds them still.
const SWAY: f32 = 0.012;
const SWAY_RATE: f32 = 0.35;

/// How long a pulse takes to run a string's length, in seconds, how long it
/// keeps its strength, to 1/e in seconds, and how wide it is, as a share of
/// the string. Up on the first, a slow wave walks along it.
const PULSE_RUN: f32 = 0.8;
const PULSE_LIFE: f32 = 0.9;
pub const PULSE_WIDTH: f32 = 0.11;

/// The gust a slice has to pass to pluck its bundle, and the shortest gap
/// between two plucks of one bundle, in seconds: as the sim's gust.
const GUST_ON: f32 = 0.22;
const GAP: f32 = 0.18;
const GUST_RISE: f32 = 0.25;
const GUST_TIME: f32 = 0.3;
/// How hard a kick has to be to pluck the bass bundle.
const KICK_ON: f32 = 0.3;

/// How far the frame of strings turns at a new section, in radians, how
/// far the phrase has to rise for one, and how long the turn takes, to 1/e
/// in seconds.
const SECTION_TURN: f32 = 0.6;
const SECTION_RISE: f32 = 0.5;
const TURN_EASE: f32 = 4.0;

/// What the music and the pointer say this step, as the fibres hear it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Hearing {
    pub energy: [f32; SLICES],
    pub level: f32,
    pub kick: f32,
    pub surge: f32,
    pub touch: Touch,
}

/// A pulse running down a bundle: how far along it its head is, 0 at the
/// first anchor and 1 at the second, and how strong it is now.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pulse {
    pub front: f32,
    pub strength: f32,
}

/// One bundle as the GPU lays its fibres: its anchors and the point its
/// sag bends towards, how thick its braid is, and its two pulses.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bundle {
    pub from: Vec3,
    pub to: Vec3,
    pub bend: Vec3,
    pub braid: f32,
    pub pulses: [Pulse; 2],
}

#[derive(Clone, Debug)]
pub struct Fibres {
    gust: [f32; SLICES],
    energy: [f32; SLICES],
    since: [f32; BUNDLES],
    pulses: [[Pulse; 2]; BUNDLES],
    clock: f32,
    level: f32,
    /// How far the frame has turned, where it's turning to, and whether
    /// the phrase has sunk since the last turn.
    turn: f32,
    turn_to: f32,
    sunk: bool,
}

impl Default for Fibres {
    fn default() -> Fibres {
        Fibres {
            gust: [0.0; SLICES],
            energy: [0.0; SLICES],
            since: [1.0; BUNDLES],
            pulses: [[Pulse::default(); 2]; BUNDLES],
            clock: 0.0,
            level: 0.0,
            turn: 0.0,
            turn_to: 0.0,
            sunk: false,
        }
    }
}

impl Fibres {
    /// Moves every bundle on by `dt` seconds and plucks what's hit.
    pub fn advance(&mut self, hearing: &Hearing, dt: f32) {
        let dt = dt.clamp(0.0, 0.1);
        let level = hearing.level.clamp(0.0, 1.0);
        self.level += (level - self.level) * (1.0 - (-dt / 0.8).exp());
        self.clock = (self.clock + dt * SWAY_RATE) % (1000.0 * TAU);

        // A new section turns the frame.
        if hearing.surge < 0.0 {
            self.sunk = true;
        }
        if self.sunk && hearing.surge > SECTION_RISE {
            self.turn_to = (self.turn_to + SECTION_TURN) % (1000.0 * TAU);
            self.sunk = false;
        }
        self.turn += (self.turn_to - self.turn) * (1.0 - (-dt / TURN_EASE).exp());

        for pulses in &mut self.pulses {
            for pulse in pulses {
                pulse.front = (pulse.front + dt / PULSE_RUN).min(2.0);
                pulse.strength *= (-dt / PULSE_LIFE).exp();
            }
        }

        for k in 0..SLICES {
            let energy = hearing.energy[k].clamp(0.0, 1.0);
            let rise = (energy - self.energy[k]).max(0.0) / dt.max(1e-4);
            self.energy[k] = energy;
            self.gust[k] =
                (self.gust[k] * (-dt / GUST_TIME).exp()).max((rise * GUST_RISE).min(1.0));
        }

        for b in 0..BUNDLES {
            self.since[b] += dt;
            let gust = self.gust[2 * b].max(self.gust[2 * b + 1]);
            let kicked = if b == 0 && hearing.kick > KICK_ON {
                hearing.kick
            } else {
                0.0
            };
            if (gust > GUST_ON || kicked > 0.0) && self.since[b] > GAP {
                let loud = self.energy[2 * b].max(self.energy[2 * b + 1]);
                let strength = (gust.max(kicked) * (0.5 + 0.5 * loud)).clamp(0.3, 1.0);
                self.pluck(b, strength);
                self.gust[2 * b] = 0.0;
                self.gust[2 * b + 1] = 0.0;
            }
        }

        // A click plucks the bundle nearest where it lands.
        let touch = &hearing.touch;
        if touch.sparks > 0.0 && touch.reach > 0.0 {
            let nearest = (0..BUNDLES)
                .min_by(|&a, &b| {
                    let d = |k: usize| {
                        let bundle = self.bundle(k);
                        let mid = 0.25 * bundle.from + 0.5 * bundle.bend + 0.25 * bundle.to;
                        mid.distance(touch.point)
                    };
                    d(a).total_cmp(&d(b))
                })
                .unwrap_or(0);
            self.pluck(nearest, 1.0);
        }
    }

    /// Sends a pulse of `strength` down bundle `b` from its first anchor, in
    /// place of its fainter one.
    fn pluck(&mut self, b: usize, strength: f32) {
        self.since[b] = 0.0;
        let pulses = &mut self.pulses[b];
        let faint = if pulses[0].strength < pulses[1].strength {
            0
        } else {
            1
        };
        pulses[faint] = Pulse {
            front: 0.0,
            strength,
        };
    }

    /// Bundle `b` as it hangs now.
    pub fn bundle(&self, b: usize) -> Bundle {
        let f = b as f32;

        // A fan of strings crossing the frame at different heights and
        // depths, turned together by the sections.
        let angle = self.turn + f * 0.53;
        let along = Vec3::new(angle.cos(), 0.18 * (f * 1.7).sin(), angle.sin()).normalize();
        let middle = Vec3::new(
            0.05 * (f * 2.3).cos(),
            0.06 + 0.2 * ((f * 0.618_034).fract() * 2.0 - 1.0),
            0.12 * (f * 1.1).sin(),
        );

        // A loud passage sways the strings, each on its own clock; a quiet
        // one leaves them hanging.
        let swing = Vec3::new(
            (self.clock + f * 1.9).sin(),
            0.6 * (self.clock * 1.3 + f * 0.7).sin(),
            (self.clock * 0.8 + f * 2.9).cos(),
        ) * (SWAY * self.level);

        Bundle {
            from: middle - along * HALF,
            to: middle + along * HALF,
            bend: middle - Vec3::Y * 2.0 * SAG + swing * 2.0,
            braid: BRAID + LEVEL_BRAID * self.level,
            pulses: self.pulses[b],
        }
    }

    /// The bundle fibre `i` belongs to, and its place round the braid, in
    /// radians.
    pub fn fibre(i: usize) -> (usize, f32) {
        let b = (i / PER).min(BUNDLES - 1);
        let j = i % PER;
        (b, TAU * j as f32 / PER as f32)
    }

    /// The slice fibre `i` hears: its bundle's two, by turns round the braid.
    pub fn slice(i: usize) -> usize {
        let (b, _) = Fibres::fibre(i);
        2 * b + (i % 2)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 60.0;

    #[test]
    fn a_hit_plucks_its_own_bundle_alone() {
        let mut fibres = Fibres::default();
        let mut hearing = Hearing::default();
        for _ in 0..30 {
            fibres.advance(&hearing, DT);
        }
        hearing.energy[7] = 1.0;
        fibres.advance(&hearing, DT);
        for b in 0..BUNDLES {
            let plucked = fibres.bundle(b).pulses.iter().any(|p| p.strength > 0.3);
            assert_eq!(plucked, b == 3, "bundle {b}");
        }

        // The pulse runs to the far anchor and dies.
        for _ in 0..(PULSE_RUN * 60.0) as usize {
            fibres.advance(&hearing, DT);
        }
        let strongest = fibres.bundle(3).pulses[0]
            .strength
            .max(fibres.bundle(3).pulses[1].strength);
        let pulse = fibres
            .bundle(3)
            .pulses
            .into_iter()
            .find(|p| p.strength == strongest)
            .unwrap();
        assert!(pulse.front > 0.95, "{pulse:?}");
        for _ in 0..300 {
            fibres.advance(&hearing, DT);
        }
        assert!(fibres.bundle(3).pulses.iter().all(|p| p.strength < 0.02));
    }

    #[test]
    fn quiet_strings_hang_still_and_loud_ones_sway() {
        let mut fibres = Fibres::default();
        let quiet = Hearing::default();
        let before = fibres.bundle(2);
        for _ in 0..600 {
            fibres.advance(&quiet, DT);
        }
        assert!(fibres.bundle(2).bend.distance(before.bend) < 1e-3);

        let loud = Hearing {
            level: 1.0,
            ..Hearing::default()
        };
        let mut most = 0.0f32;
        for _ in 0..600 {
            fibres.advance(&loud, DT);
            most = most.max(fibres.bundle(2).bend.distance(before.bend));
        }
        assert!(most > 0.5 * SWAY, "{most}");
    }

    #[test]
    fn every_string_stays_inside_the_fade() {
        let fibres = Fibres::default();
        for b in 0..BUNDLES {
            let bundle = fibres.bundle(b);
            // The anchors may sit in the fade, where the strings' ends go
            // dark, but never past the cube's faces, where a fibre dies.
            for p in [bundle.from, bundle.to, bundle.bend] {
                assert!(p.abs().max_element() < 0.47, "{b} {p}");
            }
        }
        for i in 0..FIBRES {
            assert!(Fibres::slice(i) < SLICES);
        }
    }
}
