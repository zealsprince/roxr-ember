//! The loom: twelve strands side by side in a flat band, a slice of the
//! spectrum each from the bass on one edge to the highs on the other, run
//! through the volume by one lead point as a single body, like a ribbon
//! cable or neon tubing bent to shape.
//!
//! The band only ever folds across its width, about the line its strands lie
//! along, so every strand turns at the same moment and stays parallel to the
//! rest: the corners come out sharp on every strand at once, in steps of 45
//! degrees with a chamfer cut across each right angle. A fold comes on a
//! change of note in the loudest slice, up folding the band one way and down
//! the other, as far as a right angle off the line it started from and back
//! from there, so a melody draws steps. A hard kick twists the band a quarter
//! turn about its own length, so the next folds go another way, and a hit in
//! one slice lifts that strand off the band and lays it back, at 45 degrees
//! both ways. The band stays near the middle of the volume, folding back in
//! when it strays. On the CPU alone, so it's tested without a GPU.

use std::f32::consts::FRAC_PI_4;

use glam::{Quat, Vec3};

/// The strands, one a slice of the spectrum.
pub const STRANDS: usize = 12;

/// How many looms run at once, each round a home of its own at a different
/// height and depth, so the weave takes the frame instead of one knot in its
/// middle.
pub const LOOMS: usize = 3;

/// Where each loom's home is, in sides from the middle, at a quiet passage;
/// a loud one spreads them out by [`SPREAD`] as a share.
const HOMES: [Vec3; LOOMS] = [
    Vec3::new(-0.13, 0.05, -0.05),
    Vec3::new(0.12, -0.06, 0.04),
    Vec3::new(0.0, 0.03, 0.15),
];

/// How much further out the looms' homes and their roaming go in a loud
/// passage, as a share: the weave spreads across the frame as the track
/// builds and draws back in a lull. Up, a drop throws the looms to the
/// frame's edges.
const SPREAD: f32 = 0.7;

/// How far apart the strands lie, in sides. Up, a wide flat band whose
/// strands read one by one; down, a thick cord.
pub const SPACING: f32 = 0.005;

/// How far from the middle the band roams before it folds back in, in
/// sides. Up, the loom sprawls across the frame; down, it knots in the
/// middle.
const REACH: f32 = 0.065;

/// The lead's speed at rest and what the level at full adds, in sides a
/// second, and how long the speed takes to follow. Up on the second, a loud
/// passage draws the band out fast and long.
const SPEED: f32 = 0.05;
const MUSIC_SPEED: f32 = 0.13;
const SPEED_EASE: f32 = 0.5;

/// How far a note has to move across the loudest slice to fold the band,
/// and how loud that slice has to be. And how much louder another slice
/// has to get to take over as the loudest, so it doesn't flicker between
/// two.
const NOTE_STEP: f32 = 0.22;
const NOTE_FLOOR: f32 = 0.15;
const TAKEOVER: f32 = 0.08;

/// The shortest straight run between two folds, and the chamfer cut across
/// a right angle, in sides.
const MIN_RUN: f32 = 0.02;
const CHAMFER: f32 = 0.012;

/// How long the band holds its line with no note to fold on before it folds
/// on its own, in seconds.
const IDLE_FOLD: f32 = 2.2;

/// How long a twist takes, in seconds, how hard a kick has to be to twist
/// the band and how long before it twists again.
const TWIST_TIME: f32 = 0.15;
const TWIST_KICK: f32 = 0.7;
const TWIST_CALM: f32 = 4.0;

/// How far a strand lifts off the band on a hit in its slice, in sides, and
/// the gust that lifts it and the one it's laid back under. It lifts and
/// lays back at the band's own speed, so at 45 degrees.
const PEEL: f32 = 0.02;
const PEEL_ON: f32 = 0.6;
const PEEL_OFF: f32 = 0.2;
/// The least a lifted strand stays up, in seconds, so it draws a step off
/// the band and back rather than a zigzag.
const PEEL_HOLD: f32 = 0.3;
/// How long after a strand lays back before another may lift, in seconds.
const PEEL_CALM: f32 = 0.5;

/// How hard a rise in a slice gusts, per unit of rise a second, and how long
/// the gust takes to die, to 1/e in seconds: as the sim's own.
const GUST_RISE: f32 = 0.25;
const GUST_TIME: f32 = 0.3;

/// How long the point the camera circles takes to follow the band, to 1/e
/// in seconds. Up, the camera keeps still while the band roams; down, it
/// chases the lead.
const FOCUS_EASE: f32 = 1.5;

/// How long the weave takes to spread out and draw back in, to 1/e in
/// seconds: a build, not a beat.
const SPREAD_EASE: f32 = 3.0;

/// What the music says this step, as the loom hears it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Hearing {
    /// Each slice's loudness, 0..1, and its note, -1..1 across it.
    pub energy: [f32; STRANDS],
    pub note: [f32; STRANDS],
    pub level: f32,
    /// A kick's strength the step it fires, else 0.
    pub kick: f32,
    /// Where the pointer drags or clicks, and which way it moves, when it
    /// does: the band folds towards it.
    pub pull: Option<Vec3>,
    /// How far the music has built, 0 in a lull to 1 at a drop: the looms
    /// roam further from home, and their homes lie further out.
    pub spread: f32,
}

#[derive(Clone, Debug)]
pub struct Loom {
    /// The lead point, the middle of the band.
    centre: Vec3,
    /// The line the band's staircase climbs from, and how many 45 degree
    /// folds it sits off it now and will once a fold in progress is done.
    base: Vec3,
    steps: i32,
    goal: i32,
    chamfer: f32,
    /// Across the band, the line its strands lie along.
    side: Vec3,
    /// Whether the fold in progress brings the band back in, so the way it
    /// ends on becomes the line it climbs from.
    homing: bool,
    /// A twist in progress: the side it started from and how far in.
    twist: Option<(Vec3, f32)>,
    twist_calm: f32,
    /// The loudest slice, its note when the band last folded, seconds until
    /// the band may fold again, seconds since it last did.
    loudest: usize,
    held: f32,
    calm: f32,
    idle: f32,
    folds: u32,
    speed: f32,
    /// Each strand's gust, its lift off the band, its band last step.
    gust: [f32; STRANDS],
    peel: [f32; STRANDS],
    lifted: [f32; STRANDS],
    peel_calm: f32,
    energy: [f32; STRANDS],
    strands: [Vec3; STRANDS],
    last: [Vec3; STRANDS],
    focus: Vec3,
    /// Which loom it is, and how far the music has spread the weave, eased.
    home: usize,
    spread: f32,
}

impl Default for Loom {
    fn default() -> Loom {
        let mut loom = Loom {
            centre: Vec3::new(-0.06, 0.02, 0.04),
            base: Vec3::X,
            steps: 0,
            goal: 0,
            chamfer: 0.0,
            side: Vec3::Z,
            homing: false,
            twist: None,
            twist_calm: 0.0,
            loudest: 0,
            held: 0.0,
            calm: 0.0,
            idle: 0.0,
            folds: 0,
            speed: SPEED,
            gust: [0.0; STRANDS],
            peel: [0.0; STRANDS],
            lifted: [0.0; STRANDS],
            peel_calm: 0.0,
            energy: [0.0; STRANDS],
            strands: [Vec3::ZERO; STRANDS],
            last: [Vec3::ZERO; STRANDS],
            focus: Vec3::ZERO,
            home: 0,
            spread: 0.0,
        };
        loom.strands = loom.lay();
        loom.last = loom.strands;
        loom
    }
}

impl Loom {
    /// Loom `k` of [`LOOMS`], starting at its own home on a heading and a
    /// side of its own.
    pub fn at(k: usize) -> Loom {
        let k = k.min(LOOMS - 1);
        let mut loom = Loom {
            home: k,
            ..Loom::default()
        };
        let turn = Quat::from_rotation_y(k as f32 * 2.1) * Quat::from_rotation_x(k as f32 * 0.7);
        loom.centre = HOMES[k] + turn * Vec3::new(0.02, 0.0, 0.01);
        loom.base = turn * Vec3::X;
        loom.side = turn * Vec3::Z;
        loom.focus = HOMES[k];
        loom.strands = loom.lay();
        loom.last = loom.strands;
        loom
    }

    /// Where it roams round now, and how far.
    fn home(&self) -> (Vec3, f32) {
        let out = 1.0 + SPREAD * self.spread;
        (HOMES[self.home] * out, REACH * out)
    }
}

impl Loom {
    /// Which way the lead heads.
    pub fn heading(&self) -> Vec3 {
        Quat::from_axis_angle(self.side, self.steps as f32 * FRAC_PI_4) * self.base
    }

    /// Off the band's face, square to its strands and its heading.
    fn normal(&self) -> Vec3 {
        self.heading().cross(self.side).normalize_or(Vec3::Y)
    }

    /// Where every strand lies about the lead now.
    fn lay(&self) -> [Vec3; STRANDS] {
        let normal = self.normal();
        std::array::from_fn(|j| {
            let across = (j as f32 - 0.5 * (STRANDS - 1) as f32) * SPACING;
            self.centre + self.side * across + normal * self.peel[j]
        })
    }

    /// Folds the band `sign` right angles about its width, through a
    /// chamfer, or back to its line when that would take it past one.
    fn fold(&mut self, sign: i32) {
        let mut target = self.goal + 2 * sign;
        if target.abs() > 2 {
            target = self.goal - 2 * sign;
        }
        self.fold_to(target);
    }

    fn fold_to(&mut self, target: i32) {
        self.goal = target;
        let off = target - self.steps;
        if off.abs() >= 2 {
            self.steps += off.signum();
            self.chamfer = CHAMFER;
        } else {
            self.steps = target;
        }
        self.calm = MIN_RUN / self.speed.max(1e-3);
        self.idle = 0.0;
        self.folds = self.folds.wrapping_add(1);
    }

    /// The line the band heads along becomes the one it climbs from.
    fn rebase(&mut self) {
        self.base = self.heading().normalize();
        self.steps = 0;
        self.goal = 0;
    }

    /// Moves the band on by `dt` seconds.
    pub fn advance(&mut self, hearing: &Hearing, dt: f32) {
        let dt = dt.clamp(0.0, 0.1);
        let energy = hearing.energy.map(|e| e.clamp(0.0, 1.0));

        let level = hearing.level.clamp(0.0, 1.0);
        let spread = hearing.spread.clamp(0.0, 1.0);
        self.spread += (spread - self.spread) * (1.0 - (-dt / SPREAD_EASE).exp());
        self.speed += (SPEED + MUSIC_SPEED * level - self.speed) * (1.0 - (-dt / SPEED_EASE).exp());
        self.calm -= dt;
        self.idle += dt;
        self.twist_calm -= dt;

        // The loudest slice leads, and only a clearly louder one takes over.
        let top = (0..STRANDS)
            .max_by(|&a, &b| energy[a].total_cmp(&energy[b]))
            .unwrap_or(0);
        if energy[top] > energy[self.loudest] + TAKEOVER {
            self.loudest = top;
            self.held = hearing.note[top];
        }

        // A note folds the band, unless it's straying and has to come back.
        let (home, reach) = self.home();
        let off = self.centre - home;
        let straying = off.length() > reach && self.heading().dot(off) > 0.0;
        let busy = self.chamfer > 0.0 || self.twist.is_some();
        let note = hearing.note[self.loudest].clamp(-1.0, 1.0);
        let moved = note - self.held;
        if energy[self.loudest] < NOTE_FLOOR || straying {
            self.held = note;
        } else if moved.abs() > NOTE_STEP && self.calm <= 0.0 && !busy {
            self.held = note;
            self.fold(moved.signum() as i32);
        }

        // A hard kick twists the band a quarter turn about its length.
        let busy = self.chamfer > 0.0 || self.twist.is_some();
        if hearing.kick > TWIST_KICK && self.twist_calm <= 0.0 && !busy {
            self.rebase();
            self.twist = Some((self.side, 0.0));
            self.twist_calm = TWIST_CALM;
        }

        self.steer(hearing, dt);
        self.peel(&energy, dt);

        // On along the heading, through any chamfer and twist.
        let step = self.speed * dt;
        self.centre += self.heading() * step;
        if self.chamfer > 0.0 {
            self.chamfer -= step;
            if self.chamfer <= 0.0 {
                self.chamfer = 0.0;
                self.steps = self.goal;
                if self.homing {
                    self.rebase();
                    self.homing = false;
                }
            }
        }
        if let Some((from, t)) = self.twist {
            let t = (t + dt / TWIST_TIME).min(1.0);
            let eased = t * t * (3.0 - 2.0 * t);
            let heading = self.heading();
            self.side = (Quat::from_axis_angle(heading, std::f32::consts::FRAC_PI_2 * eased)
                * from)
                .normalize();
            self.base = heading;
            self.twist = (t < 1.0).then_some((from, t));
        }

        self.last = self.strands;
        self.strands = self.lay();
        self.energy = energy;
        self.focus += (self.centre - self.focus) * (1.0 - (-dt / FOCUS_EASE).exp());
    }

    /// Folds of the band's own: back in when it strays, towards the pointer
    /// when it pulls, and on its own when it has held a line a while.
    fn steer(&mut self, hearing: &Hearing, dt: f32) {
        let _ = dt;
        if self.chamfer > 0.0 || self.twist.is_some() || self.calm > 0.0 {
            return;
        }

        let heading = self.heading();
        let (home, reach) = self.home();
        let off = self.centre - home;
        let wanted = match hearing.pull {
            Some(pull) => Some(pull),
            None if off.length() > reach && heading.dot(off) > 0.0 => Some(-off),
            None => None,
        };

        if let Some(wanted) = wanted {
            let wanted = wanted.normalize_or(-heading);
            // The folds that are open to it, a right angle either way: the
            // one that turns it most towards where it's wanted, if either
            // does; if neither, a twist opens the other plane.
            let mut best = (heading.dot(wanted), None);
            for sign in [-2, 2] {
                let turned =
                    Quat::from_axis_angle(self.side, (self.steps + sign) as f32 * FRAC_PI_4)
                        * self.base;
                let facing = turned.dot(wanted);
                if facing > best.0 + 0.2 {
                    best = (facing, Some(sign));
                }
            }
            match best.1 {
                Some(sign) => {
                    self.rebase();
                    self.fold_to(sign);
                    self.homing = true;
                }
                // Straying, a twist may come sooner than a kick's would.
                None if heading.dot(wanted) < 0.3 && self.twist_calm <= TWIST_CALM * 0.5 => {
                    self.rebase();
                    self.twist = Some((self.side, 0.0));
                    self.twist_calm = TWIST_CALM * 0.5;
                }
                None => {}
            }
            return;
        }

        if self.idle > IDLE_FOLD {
            let sign = if self.folds.is_multiple_of(2) { 1 } else { -1 };
            self.fold(sign);
        }
    }

    /// Lifts a strand off the band on a hit in its slice and lays it back
    /// as the hit dies, at the band's speed.
    fn peel(&mut self, energy: &[f32; STRANDS], dt: f32) {
        for j in 0..STRANDS {
            let rise = (energy[j] - self.energy[j]).max(0.0) / dt.max(1e-4);
            self.gust[j] =
                (self.gust[j] * (-dt / GUST_TIME).exp()).max((rise * GUST_RISE).min(1.0));
        }

        // One strand lifts at a time, the slice hit hardest, and not again
        // until a moment after the last has laid back: a drop gusts every
        // slice at once, and every strand lifting together jagged the band.
        self.peel_calm -= dt;
        let up = self.lifted.iter().any(|&l| l > 0.0);
        let hardest = (0..STRANDS)
            .max_by(|&a, &b| self.gust[a].total_cmp(&self.gust[b]))
            .unwrap_or(0);
        if !up && self.peel_calm <= 0.0 && self.gust[hardest] > PEEL_ON {
            self.lifted[hardest] = dt;
        }

        for j in 0..STRANDS {
            // Seconds it has been up, or 0 while it's down.
            if self.lifted[j] > 0.0 {
                self.lifted[j] += dt;
                if self.gust[j] < PEEL_OFF && self.lifted[j] > PEEL_HOLD {
                    self.lifted[j] = 0.0;
                    self.peel_calm = PEEL_CALM;
                }
            }

            let goal = if self.lifted[j] > 0.0 { PEEL } else { 0.0 };
            let most = self.speed * dt;
            self.peel[j] += (goal - self.peel[j]).clamp(-most, most);
        }
    }

    /// Each strand now and a step ago.
    pub fn strands(&self) -> ([Vec3; STRANDS], [Vec3; STRANDS]) {
        (self.strands, self.last)
    }

    /// Across the band.
    pub fn side(&self) -> Vec3 {
        self.side
    }

    /// The point the camera circles: the band's recent middle.
    pub fn focus(&self) -> Vec3 {
        self.focus
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 60.0;

    fn music(step: u32) -> Hearing {
        let t = step as f32 * DT;
        let mut hearing = Hearing {
            level: 0.6 + 0.4 * (t * 0.3).sin(),
            kick: if step.is_multiple_of(47) { 0.9 } else { 0.0 },
            ..Hearing::default()
        };
        for j in 0..STRANDS {
            hearing.energy[j] = (0.5 + 0.5 * (t * (0.6 + 0.1 * j as f32) + j as f32).sin()).powi(2);
            hearing.note[j] = (t * (0.9 + 0.13 * j as f32)).sin();
        }
        hearing
    }

    #[test]
    fn the_strands_stay_parallel_and_side_by_side() {
        let mut loom = Loom::default();
        for step in 0..60 * 120 {
            loom.advance(&music(step), DT);
            let (now, _) = loom.strands();

            // Neighbours a spacing apart along the side, give or take a lift.
            for pair in now.windows(2) {
                let gap = pair[1] - pair[0];
                let along = gap.dot(loom.side());
                assert!((along - SPACING).abs() < 1e-4, "{along}");
                assert!(gap.length() < SPACING + PEEL + 1e-4, "{}", gap.length());
            }
            assert!(loom.side().dot(loom.heading()).abs() < 1e-3);
        }
    }

    #[test]
    fn the_band_stays_near_the_middle_and_moves_in_45_degree_steps() {
        let mut loom = Loom::default();
        let mut farthest = 0.0f32;
        for step in 0..60 * 600 {
            let before = loom.heading();
            loom.advance(&music(step), DT);
            farthest = farthest.max(loom.centre.distance(HOMES[0]));

            // A fold turns it by 45 degrees at once, and a twist leaves the
            // heading where it was.
            let angle = before.dot(loom.heading()).clamp(-1.0, 1.0).acos();
            let steps = angle / FRAC_PI_4;
            assert!((steps - steps.round()).abs() < 1e-2, "{steps}");
            assert!(steps.round() <= 1.0, "{steps}");
        }
        assert!(farthest < 2.2 * REACH, "{farthest}");
    }

    #[test]
    fn a_hit_lifts_its_strand_and_lays_it_back() {
        let mut loom = Loom::default();
        let mut hearing = Hearing {
            level: 0.5,
            ..Hearing::default()
        };
        for _ in 0..30 {
            loom.advance(&hearing, DT);
        }
        hearing.energy[4] = 1.0;
        let mut most = 0.0f32;
        for step in 0..60 {
            if step == 3 {
                hearing.energy[4] = 0.3;
            }
            loom.advance(&hearing, DT);
            most = most.max(loom.peel[4]);
        }
        assert!(most > 0.5 * PEEL, "{most}");
        for _ in 0..120 {
            loom.advance(&hearing, DT);
        }
        assert!(loom.peel[4] < 1e-4 && loom.peel[5] < 1e-6);
    }
}
