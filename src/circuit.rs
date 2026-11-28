//! The circuit's heads: forty-eight of them, four to a slice of the
//! spectrum, laying buses of straight tracks through the volume that turn
//! only in steps of 45 degrees, like the tracks of a circuit board stacked in
//! layers, or a city's streets and towers seen from above. The volume repeats
//! every way, so a head that runs off one side comes in at the other and the
//! eye can glide through the field forever.
//!
//! A head runs level until a change of note in its slice: up turns it to
//! climb and down to dive, and the next note turns it level again, so a
//! rising run of notes draws a staircase climbing and a falling run one
//! going down. A climb that no note ends levels out on its own after a short
//! riser. Every turn is cut by a 45 degree chamfer. A head with no note to
//! turn on swings round a right angle on the level every few seconds. A kick
//! throws short branches off the loudest heads, and a new section of the
//! music turns the whole lattice a little, so the old tracks lie at an angle
//! to the new. On the CPU alone, so it's tested without a GPU.

use std::f32::consts::FRAC_PI_4;

use glam::Vec3;

use crate::hand::Touch;

/// The heads, the branches, and every jet the circuit throws.
pub const HEADS: usize = 48;
pub const BRANCHES: usize = 16;
pub const SLOTS: usize = HEADS + BRANCHES;

/// The slices of the spectrum the heads share out.
const BANDS: usize = 12;

/// How far apart the copies of the field lie as it's drawn, in sides: the
/// cube folded into a repeat half its side, so eight cubes' worth of tracks
/// lie in each. What the pointer touches is found across the same repeat.
pub const FOLD: f32 = 0.5;

/// A head's speed at rest and what its band at full adds, in sides a second,
/// and how long the speed takes to follow, to 1/e in seconds. Up on the
/// second, a loud band races its bus across the field.
const SPEED: f32 = 0.05;
const MUSIC_SPEED: f32 = 0.18;
const SPEED_EASE: f32 = 0.35;

/// How far a note has to move across its slice to count as a new one, and
/// how loud the band has to be. Up on the first, only leaps turn a head;
/// down, a vibrato frays the bus into a zigzag.
const NOTE_STEP: f32 = 0.22;
const NOTE_FLOOR: f32 = 0.12;

/// The shortest straight run between two turns, in sides, so a run of fast
/// notes still draws steps an eye can count.
const MIN_RUN: f32 = 0.012;

/// How long a 45 degree chamfer runs at a right-angled turn, in sides. Up,
/// the corners are cut wide; zero, they're square.
const CHAMFER: f32 = 0.007;

/// The longest a climb or a dive runs with no note to end it, in sides.
/// Up, tall towers; down, low steps.
const RISER: f32 = 0.05;

/// How long a head with no note to turn on holds its line before it swings
/// round a right angle on its own, at its slowest and quickest, in seconds.
const IDLE_TURN: (f32, f32) = (2.0, 4.0);

/// How long a branch a kick throws runs, at a soft kick and a full one, in
/// seconds, and how much faster than its head. Up, a kick sprays long spurs
/// across the field.
const BRANCH_LIFE: (f32, f32) = (0.15, 0.4);
const BRANCH_SPEED: f32 = 1.6;
/// The least a branch runs at, in sides a second, so a quiet head's branch
/// still leaves a spur.
const BRANCH_FLOOR: f32 = 0.12;

/// How far round the lattice turns at a new section, in radians, and the
/// longest it holds without one, in seconds of music. A new section is the
/// phrase rising well over the music round it after sinking under it.
const SECTION_TURN: f32 = std::f32::consts::FRAC_PI_8;
const SECTION_LONGEST: f32 = 40.0;
const SECTION_RISE: f32 = 0.5;

/// How near the pointer a head has to be for a drag to take its line, in
/// sides, and how fast a drag has to move, in sides a second.
const DRAG_REACH: f32 = 0.08;
const DRAG_FLOOR: f32 = 0.05;

/// One head or branch's trace.
#[derive(Clone, Copy, Debug)]
struct Trace {
    position: Vec3,
    /// Where it was a step ago, as near it as the repeat allows, so the
    /// stretch between is the step it ran, and its level way then.
    last: Vec3,
    last_level: i32,
    /// Which of the eight level ways it heads in, in 45 degree steps round
    /// the lattice's own, and how far it tilts off level, in 45 degree steps
    /// from straight down (-2) to straight up (2). The level way a turn in
    /// progress ends on, and the tilt; each turns through a chamfer at the
    /// step between.
    level: i32,
    tilt: i32,
    level_goal: i32,
    tilt_goal: i32,
    chamfer: f32,
    /// How far it has climbed or dived since it left the level.
    risen: f32,
    /// The note it last turned on, seconds until it may turn again, and
    /// seconds since it last did.
    held: f32,
    calm: f32,
    idle: f32,
    speed: f32,
    /// Its slice of the spectrum, and for a branch how long it has left.
    band: usize,
    life: f32,
}

impl Trace {
    /// Turns to climb (1) or dive (-1), or level again from either.
    fn step_note(&mut self, sign: i32) {
        let goal = if self.tilt_goal == 0 { 2 * sign } else { 0 };
        self.aim(self.level_goal, goal);
    }

    /// Heads for the level way `level` and the tilt `tilt`, through a
    /// chamfer when either is a right angle away. One turn at a time: a
    /// change of tilt waits for the level way and the other way round.
    fn aim(&mut self, level: i32, tilt: i32) {
        self.level_goal = level;
        self.tilt_goal = tilt;
        let level_off = wrap8(level - self.level);
        let tilt_off = tilt - self.tilt;
        self.chamfer = 0.0;
        if level_off.abs() >= 2 {
            self.level += level_off.signum();
            self.chamfer = CHAMFER;
        } else {
            self.level = level;
        }
        if tilt_off.abs() >= 2 {
            self.tilt += tilt_off.signum();
            self.chamfer = CHAMFER;
        } else {
            self.tilt = tilt;
        }
        if tilt == 0 {
            self.risen = 0.0;
        }
        self.calm = MIN_RUN / self.speed.max(1e-3);
        self.idle = 0.0;
    }

    /// The unit way it heads.
    fn heading(&self, angle: f32) -> Vec3 {
        let tilt = self.tilt as f32 * FRAC_PI_4;
        level_way(angle, self.level) * tilt.cos() + Vec3::Y * tilt.sin()
    }
}

/// The level way `level`, 45 degree steps from `angle` round the vertical.
fn level_way(angle: f32, level: i32) -> Vec3 {
    let a = angle + level as f32 * FRAC_PI_4;
    Vec3::new(a.cos(), 0.0, a.sin())
}

/// An octant's offset in -4..=3.
fn wrap8(steps: i32) -> i32 {
    (steps + 4).rem_euclid(8) - 4
}

/// `p` brought into the volume, which repeats every way.
fn wrap(p: Vec3) -> Vec3 {
    (p + 0.5).rem_euclid(Vec3::ONE) - 0.5
}

/// The shortest way from `a` to `b` round a repeat `period` sides long.
fn between(a: Vec3, b: Vec3, period: f32) -> Vec3 {
    let d = b - a;
    d - (d / period).round() * period
}

/// What the music and the pointer say this step, as the circuit hears it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Hearing {
    /// Each slice's loudness, 0..1, and its note, -1..1 across it.
    pub energy: [f32; BANDS],
    pub note: [f32; BANDS],
    /// A kick's strength the step it fires, else 0.
    pub kick: f32,
    /// How far the phrase sits above or below the music round it, -1..1.
    pub surge: f32,
    /// Whether music plays.
    pub playing: bool,
    pub touch: Touch,
}

/// Where a jet of the circuit is this step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tip {
    pub position: Vec3,
    pub last: Vec3,
    pub heading: Vec3,
    /// Across its bus, level and square to its level way, now and a step
    /// ago.
    pub side: Vec3,
    pub last_side: Vec3,
    pub at: f32,
    /// Whether it lays a trace: a dead branch doesn't.
    pub alive: bool,
}

#[derive(Clone, Debug)]
pub struct Circuit {
    heads: [Trace; HEADS],
    branches: [Trace; BRANCHES],
    /// How far round the lattice has turned, radians.
    angle: f32,
    /// Seconds of music since the lattice last turned, and whether the
    /// phrase has sunk below the music round it since.
    section: f32,
    sunk: bool,
    /// Turns taken on their own so far, which way the next one goes.
    turns: u32,
}

impl Default for Circuit {
    fn default() -> Circuit {
        let heads = std::array::from_fn(|k| {
            let f = k as f32;
            let position = Vec3::new(
                (f * 0.618_034).fract() - 0.5,
                (f * 0.754_877 + 0.17).fract() - 0.5,
                (f * 0.381_966 + 0.3).fract() - 0.5,
            );
            let level = 2 * (k as i32 % 4);
            Trace {
                position,
                last: position,
                last_level: level,
                level,
                tilt: 0,
                level_goal: level,
                tilt_goal: 0,
                chamfer: 0.0,
                risen: 0.0,
                held: 0.0,
                calm: 0.0,
                idle: IDLE_TURN.0 * (f * 0.37).fract() * 2.0,
                speed: SPEED,
                band: k % BANDS,
                life: 1.0,
            }
        });
        let branches = std::array::from_fn(|k| Trace {
            life: 0.0,
            band: k % BANDS,
            ..heads[k]
        });

        Circuit {
            heads,
            branches,
            angle: 0.0,
            section: 0.0,
            sunk: false,
            turns: 0,
        }
    }
}

impl Circuit {
    /// Moves every head and branch on by `dt` seconds.
    pub fn advance(&mut self, hearing: &Hearing, dt: f32) {
        let dt = dt.clamp(0.0, 0.1);
        self.sections(hearing, dt);
        self.steer_by_hand(&hearing.touch);

        for k in 0..HEADS {
            let band = self.heads[k].band;
            let energy = hearing.energy[band].clamp(0.0, 1.0);
            let note = hearing.note[band].clamp(-1.0, 1.0);
            // Every other head on a slice turns the other way, so a band's
            // heads draw its melody mirrored, one climbing as one dives.
            let mirror = if (k / BANDS).is_multiple_of(2) { 1 } else { -1 };
            let own = (k as f32 * 0.618_034).fract();
            let head = &mut self.heads[k];

            head.speed +=
                (SPEED + MUSIC_SPEED * energy - head.speed) * (1.0 - (-dt / SPEED_EASE).exp());
            head.calm -= dt;
            head.idle += dt;

            // A new note in a band that's sounding turns the head; a quiet
            // band's note is followed silently, so it doesn't turn on the
            // jump when the band comes back.
            let moved = note - head.held;
            if energy < NOTE_FLOOR {
                head.held = note;
            } else if moved.abs() > NOTE_STEP && head.calm <= 0.0 && head.chamfer <= 0.0 {
                head.held = note;
                head.step_note(moved.signum() as i32 * mirror);
            }

            // A riser no note ends levels out.
            if head.tilt_goal != 0 && head.risen > RISER && head.chamfer <= 0.0 {
                head.aim(head.level_goal, 0);
            }

            // Nothing to turn on for a while, it swings round on the level.
            let wait = IDLE_TURN.0 + (IDLE_TURN.1 - IDLE_TURN.0) * own;
            if head.idle > wait && head.chamfer <= 0.0 && head.tilt_goal == 0 {
                let sign = if (k as u32 + self.turns).is_multiple_of(2) {
                    1
                } else {
                    -1
                };
                self.turns = self.turns.wrapping_add(1);
                head.aim(head.level_goal + 2 * sign, 0);
            }

            run(head, self.angle, dt);
        }

        if hearing.kick > 0.0 {
            self.branch(hearing);
        }
        for branch in &mut self.branches {
            if branch.life > 0.0 {
                branch.life -= dt;
                run(branch, self.angle, dt);
            } else {
                branch.last = branch.position;
                branch.last_level = branch.level;
            }
        }

        // A click throws a star of branches from where it lands, level each
        // way and up and down.
        let touch = &hearing.touch;
        if touch.sparks > 0.0 && touch.reach > 0.0 {
            let point = wrap(touch.point);
            let band = self.nearest(point).map_or(0, |k| self.heads[k].band);
            let ways = [(0, 0), (2, 0), (4, 0), (6, 0), (0, 2), (0, -2)];
            for (n, (level, tilt)) in ways.into_iter().enumerate() {
                let slot = self.free_branch();
                self.branches[slot] = Trace {
                    position: point,
                    last: point,
                    last_level: level,
                    level,
                    tilt,
                    level_goal: level,
                    tilt_goal: tilt,
                    chamfer: 0.0,
                    risen: 0.0,
                    speed: BRANCH_FLOOR * 1.3,
                    band: (band + n) % BANDS,
                    life: 2.0 * BRANCH_LIFE.1,
                    ..self.branches[slot]
                };
            }
        }
    }

    /// Branches off the loudest heads on a kick, each a right angle off its
    /// head's level way.
    fn branch(&mut self, hearing: &Hearing) {
        let mut order: Vec<usize> = (0..HEADS).collect();
        order.sort_by(|&a, &b| {
            let e = |k: usize| hearing.energy[self.heads[k].band];
            e(b).total_cmp(&e(a))
        });

        let kick = hearing.kick.clamp(0.0, 1.0);
        for k in order.into_iter().take(BRANCHES) {
            let energy = hearing.energy[self.heads[k].band];
            if energy < 0.2 {
                break;
            }
            let head = self.heads[k];
            let level = head.level_goal + if k % 2 == 0 { 2 } else { -2 };
            let slot = self.free_branch();
            self.branches[slot] = Trace {
                last: head.position,
                last_level: level,
                level,
                tilt: 0,
                level_goal: level,
                tilt_goal: 0,
                chamfer: 0.0,
                risen: 0.0,
                speed: (head.speed * BRANCH_SPEED).max(BRANCH_FLOOR),
                life: BRANCH_LIFE.0 + (BRANCH_LIFE.1 - BRANCH_LIFE.0) * kick,
                ..head
            };
        }
    }

    /// A dead branch's slot, or the one nearest its end.
    fn free_branch(&self) -> usize {
        (0..BRANCHES)
            .min_by(|&a, &b| self.branches[a].life.total_cmp(&self.branches[b].life))
            .unwrap_or(0)
    }

    /// The head nearest `point` across the drawn repeat.
    fn nearest(&self, point: Vec3) -> Option<usize> {
        (0..HEADS).min_by(|&a, &b| {
            let d = |k: usize| between(point, self.heads[k].position, FOLD).length();
            d(a).total_cmp(&d(b))
        })
    }

    /// A held drag takes the level ways of the heads near the pointer the
    /// way it moves, snapped to the lattice.
    fn steer_by_hand(&mut self, touch: &Touch) {
        let flat = Vec3::new(touch.stir.x, 0.0, touch.stir.z);
        if touch.grip <= 0.0 || touch.reach <= 0.0 || flat.length() < DRAG_FLOOR {
            return;
        }

        let point = wrap(touch.point);
        let octant = ((flat.z.atan2(flat.x) - self.angle) / FRAC_PI_4).round() as i32;
        for head in &mut self.heads {
            let near = between(point, head.position, FOLD).length();
            if near < DRAG_REACH && wrap8(head.level_goal - octant) != 0 && head.chamfer <= 0.0 {
                head.aim(octant, 0);
            }
        }
    }

    /// A new section turns the lattice: the phrase rising well over the
    /// music round it after sinking below it, or long enough without one.
    fn sections(&mut self, hearing: &Hearing, dt: f32) {
        if hearing.playing {
            self.section += dt;
        }
        if hearing.surge < 0.0 {
            self.sunk = true;
        }

        let risen = self.sunk && hearing.surge > SECTION_RISE;
        if risen || self.section > SECTION_LONGEST {
            self.angle = (self.angle + SECTION_TURN) % std::f32::consts::TAU;
            self.section = 0.0;
            self.sunk = false;
        }
    }

    /// Every jet this step: the heads, then the branches.
    pub fn tips(&self) -> [Tip; SLOTS] {
        std::array::from_fn(|i| {
            let (trace, alive) = if i < HEADS {
                (&self.heads[i], true)
            } else {
                let branch = &self.branches[i - HEADS];
                (branch, branch.life > 0.0)
            };
            let across = |level: i32| level_way(self.angle, level).cross(Vec3::Y);
            Tip {
                position: trace.position,
                last: trace.last,
                heading: trace.heading(self.angle),
                side: across(trace.level),
                last_side: across(trace.last_level),
                at: (trace.band as f32 + 0.5) / BANDS as f32,
                alive,
            }
        })
    }

    /// How far round the lattice has turned, radians.
    pub fn angle(&self) -> f32 {
        self.angle
    }
}

/// Runs a trace on along its heading for `dt`, through its chamfer.
fn run(trace: &mut Trace, angle: f32, dt: f32) {
    trace.last_level = trace.level;
    let step = trace.speed * dt;
    let start = trace.position;
    trace.position = wrap(start + trace.heading(angle) * step);
    trace.last = trace.position - between(start, trace.position, 1.0);
    if trace.tilt != 0 {
        trace.risen += step;
    }

    if trace.chamfer > 0.0 {
        trace.chamfer -= step;
        if trace.chamfer <= 0.0 {
            trace.level = trace.level_goal;
            trace.tilt = trace.tilt_goal;
            trace.chamfer = 0.0;
        }
    }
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
    fn every_trace_runs_straight_or_at_45_degree_steps() {
        let mut circuit = Circuit::default();
        let mut hearing = playing();
        for step in 0..60 * 40u32 {
            let t = step as f32 * DT;
            for b in 0..BANDS {
                hearing.energy[b] = 0.5 + 0.5 * (t * 0.7 + b as f32).sin();
                hearing.note[b] = (t * (1.3 + 0.2 * b as f32)).sin();
            }
            hearing.kick = if step.is_multiple_of(31) { 0.9 } else { 0.0 };
            hearing.surge = (t * 0.2).sin();
            circuit.advance(&hearing, DT);

            for tip in circuit.tips() {
                assert!(tip.position.abs().max_element() <= 0.5 + 1e-5, "{tip:?}");
                let step = tip.position - tip.last;
                if step.length() < 1e-6 {
                    continue;
                }
                assert!(step.length() < 0.01, "a jump of {}", step.length());

                // Level along one of the lattice's eight ways, or tilted
                // off it by a multiple of 45 degrees.
                let level = Vec3::new(step.x, 0.0, step.z);
                let tilt = step.y.atan2(level.length()) / FRAC_PI_4;
                assert!((tilt - tilt.round()).abs() < 1e-3, "{tilt} at {tip:?}");
                if level.length() > 1e-6 {
                    let octants = (level.z.atan2(level.x) - circuit.angle()) / FRAC_PI_4;
                    assert!(
                        (octants - octants.round()).abs() < 1e-3,
                        "{octants} at {tip:?}"
                    );
                }
                assert!(tip.side.y.abs() < 1e-6 && (tip.side.length() - 1.0).abs() < 1e-4);
            }
        }
    }

    #[test]
    fn a_rising_run_of_notes_draws_a_staircase() {
        let mut circuit = Circuit::default();
        let mut hearing = playing();

        // The bottom note held quietly first, so the run starts from it.
        hearing.note = [-0.9; BANDS];
        circuit.advance(&hearing, DT);
        hearing.energy = [0.8; BANDS];

        // A note a step higher every fifth of a second, in every slice.
        let mut climbed = 0.0f32;
        let mut tilts = Vec::new();
        let start = circuit.heads[0].position;
        for step in 0..60 * 2 {
            let note = -0.9 + 0.25 * (step / 12) as f32;
            hearing.note = [note.min(0.9); BANDS];
            let before = circuit.heads[0].position;
            circuit.advance(&hearing, DT);
            climbed += between(before, circuit.heads[0].position, 1.0).y;
            if step % 12 == 10 {
                tilts.push(circuit.heads[0].tilt);
            }
        }
        // Up, level, up, level: it climbs and never dives.
        assert!(tilts.contains(&2) && tilts.contains(&0), "{tilts:?}");
        assert!(tilts.iter().all(|&t| t >= 0), "{tilts:?}");
        assert!(climbed > 0.03, "{climbed} from {start}");
    }

    #[test]
    fn a_kick_throws_branches_that_die() {
        let mut circuit = Circuit::default();
        let mut hearing = playing();
        hearing.energy = [0.9; BANDS];
        hearing.kick = 1.0;
        circuit.advance(&hearing, DT);
        let live = circuit.tips().iter().filter(|t| t.alive).count();
        assert_eq!(live, SLOTS);

        hearing.kick = 0.0;
        for _ in 0..60 {
            circuit.advance(&hearing, DT);
        }
        let live = circuit.tips().iter().filter(|t| t.alive).count();
        assert_eq!(live, HEADS);
    }

    #[test]
    fn a_new_section_turns_the_lattice() {
        let mut circuit = Circuit::default();
        let mut hearing = playing();
        hearing.surge = -0.3;
        circuit.advance(&hearing, DT);
        let before = circuit.angle();
        hearing.surge = 0.8;
        circuit.advance(&hearing, DT);
        assert!((circuit.angle() - before - SECTION_TURN).abs() < 1e-5);

        // Staying high doesn't turn it again.
        circuit.advance(&hearing, DT);
        assert!((circuit.angle() - before - SECTION_TURN).abs() < 1e-5);
    }
}
