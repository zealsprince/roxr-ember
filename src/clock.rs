//! The simulation's clock, which the music drives. Every scene's motion,
//! stirring, fading and ageing runs on the time this hands the sim each
//! step, so when nothing happens in the music the picture holds where it
//! is, gas hanging and colours kept, and moves again with the next hit.
//!
//! Each hit gives the clock a push that eases out over about half a second,
//! so sparse notes step the picture on one by one and a steady kick pulses
//! it. Hits coming thick and fast keep it flowing on their own, so a dense
//! passage runs at the pace Ember always ran at and never past it. In a lull it creeps,
//! and once the music stops it stops. The camera and the pointer's hand stay
//! on the wall's time: the pointer lifts the clock while it touches the gas,
//! so a held picture still answers it. On the CPU alone, so it's tested
//! without a GPU.

/// What share of the clock's pace the music gives with no hit and nothing
/// loud, while it plays. Up, a lull drifts on; zero, it stops dead between
/// notes.
const CREEP: f32 = 0.05;

/// How long a hit's push lasts, to 1/e in seconds. Up, each note carries
/// the picture further; down, a hit is a twitch.
const HIT_EASE: f32 = 0.3;

/// How many hits a second start keeping the clock running between them, and
/// how many keep it at full, and how long the count looks back, to 1/e in
/// seconds. A four on the floor with its hats sits between; a wall of sound
/// is past the second. Up, only the densest music flows; down, a steady beat
/// stops pulsing and flows too.
const FLOW_RATE: (f32, f32) = (4.0, 9.0);
const RATE_EASE: f32 = 1.5;
/// The smallest hit that counts towards that rate, each counting as far as
/// it's strong.
const RATE_HIT: f32 = 0.3;

/// How fast the pace takes up what the music asks, speeding up then
/// slowing, to 1/e in seconds. A hit speeds it at once; the slowing is what
/// eases a push out.
const PACE_EASE: (f32, f32) = (0.05, 0.25);

/// How far a hovering pointer lifts the clock, against a drag's or a
/// click's full lift, and how long the lift takes to let go, to 1/e in
/// seconds.
const HAND_HOVER: f32 = 0.35;
const HAND_EASE: f32 = 0.6;

/// What the music says this step, as the clock hears it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Heard {
    /// How much of the stream the jets still throw: 1 while music plays,
    /// easing to 0 a few seconds after it stops.
    pub going: f32,
    /// How far the music's loudness opens the scene, 0..1.
    pub open: f32,
    /// The strongest hit this step, 0 for none: a kick, a hit on the kit,
    /// or a note starting in a band.
    pub hit: f32,
    /// What the pointer does: 0 nothing, a hover's share, or 1 for a drag or
    /// a click.
    pub hand: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Clock {
    /// Time Follows Music, 0..1: how much the music holds the clock.
    hold: f32,
    hit: f32,
    /// Hits a second, counted back over [`RATE_EASE`].
    rate: f32,
    pace: f32,
    hand: f32,
}

impl Default for Clock {
    fn default() -> Clock {
        Clock {
            hold: 0.0,
            hit: 0.0,
            rate: 0.0,
            pace: 1.0,
            hand: 0.0,
        }
    }
}

impl Clock {
    /// How much the music holds the clock from the next step on: 0, it
    /// always runs as Ember's own did; 1, it moves only on the music.
    pub fn set_hold(&mut self, hold: f32) {
        self.hold = if hold.is_finite() {
            hold.clamp(0.0, 1.0)
        } else {
            0.0
        };
    }

    pub fn hold(&self) -> f32 {
        self.hold
    }

    /// The pace the last step ran at, 0..1 of the wall's.
    pub fn pace(&self) -> f32 {
        self.pace
    }

    /// Moves on by `wall` seconds of the wall's time and says how fast the
    /// sim's time runs this step, 0..1 of it.
    pub fn advance(&mut self, heard: &Heard, wall: f32) -> f32 {
        let wall = wall.max(0.0);
        let unit = |v: f32| {
            if v.is_finite() {
                v.clamp(0.0, 1.0)
            } else {
                0.0
            }
        };
        let toward =
            |from: f32, to: f32, tau: f32| from + (to - from) * (1.0 - (-wall / tau).exp());

        // A hit pushes at once and its push eases out; a hit while one is
        // still pushing tops it up rather than adding to it.
        self.hit = (self.hit * (-wall / HIT_EASE).exp()).max(unit(heard.hit));

        // Hits thick and fast keep it running between them.
        self.rate *= (-wall / RATE_EASE).exp();
        if heard.hit > RATE_HIT {
            self.rate += heard.hit.min(1.0) / RATE_EASE;
        }
        let flow = smoothstep(FLOW_RATE.0, FLOW_RATE.1, self.rate) * unit(heard.open);

        let going = unit(heard.going);
        let music = going * (CREEP + (1.0 - CREEP) * self.hit.max(flow));

        // Held all the way, the music alone runs the clock. Held less, some
        // of the wall's time always runs while it plays, the share falling
        // as the square of what's left of the setting, so the top of its
        // range all but holds a lull: taken straight, 90 left a pads-only
        // breakdown running at 0.15 of the pace and 100 alone held it. Once
        // the music stops the picture freezes from halfway along and drifts
        // on below that.
        let lull = 1.0 - (1.0 - self.hold) * (1.0 - self.hold);
        let playing = 1.0 - lull * (1.0 - music);
        let stopped = (1.0 - 2.0 * self.hold).max(0.0);
        let goal = going * playing + (1.0 - going) * stopped;

        let tau = if goal > self.pace {
            PACE_EASE.0
        } else {
            PACE_EASE.1
        };
        self.pace = toward(self.pace, goal, tau);
        // Eased, it would only ever near a stop; stopped, the sim can skip
        // the step outright.
        if goal <= 0.0 && self.pace < 1e-3 {
            self.pace = 0.0;
        }

        self.hand = (self.hand * (-wall / HAND_EASE).exp()).max(unit(heard.hand));

        self.pace.max(self.hand).clamp(0.0, 1.0)
    }
}

/// The hand's lift for a hover, as [`Heard::hand`] takes it.
pub const HOVERING: f32 = HAND_HOVER;

fn smoothstep(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    const STEP: f32 = 1.0 / 60.0;

    fn held() -> Clock {
        let mut clock = Clock::default();
        clock.set_hold(1.0);
        clock
    }

    fn run(clock: &mut Clock, heard: Heard, seconds: f32) -> f32 {
        let mut pace = 0.0;
        for _ in 0..(seconds / STEP) as usize {
            pace = clock.advance(&heard, STEP);
        }
        pace
    }

    fn playing() -> Heard {
        Heard {
            going: 1.0,
            open: 1.0,
            ..Heard::default()
        }
    }

    /// `per_second` hits a second for `seconds`.
    fn beat(clock: &mut Clock, per_second: f32, seconds: f32) -> (f32, f32) {
        let every = (1.0 / (per_second * STEP)).round() as usize;
        let (mut least, mut most): (f32, f32) = (1.0, 0.0);
        for i in 0..(seconds / STEP) as usize {
            let heard = Heard {
                hit: if i % every == 0 { 1.0 } else { 0.0 },
                ..playing()
            };
            let pace = clock.advance(&heard, STEP);
            if i as f32 * STEP > seconds - 2.0 {
                least = least.min(pace);
                most = most.max(pace);
            }
        }
        (least, most)
    }

    #[test]
    fn unheld_it_always_runs() {
        let mut clock = Clock::default();
        assert_eq!(run(&mut clock, playing(), 2.0), 1.0);
    }

    #[test]
    fn a_lull_creeps_a_beat_pulses_and_a_wall_flows_at_most_at_the_old_pace() {
        let mut clock = held();
        let lull = run(&mut clock, playing(), 4.0);
        assert!(lull < 0.1 && lull > 0.0, "{lull}");

        let (least, most) = beat(&mut clock, 2.0, 6.0);
        assert!(least < 0.5 && most > 0.7, "{least} to {most}");

        let (least, most) = beat(&mut clock, 10.0, 6.0);
        assert!(least > 0.95 && most <= 1.0, "{least} to {most}");
    }

    #[test]
    fn a_hit_steps_the_picture_on_and_eases_out() {
        let mut clock = held();
        run(&mut clock, playing(), 3.0);

        let hit = clock.advance(
            &Heard {
                hit: 1.0,
                ..playing()
            },
            STEP,
        );
        let soon = run(&mut clock, playing(), 0.1);
        let later = run(&mut clock, playing(), 1.5);
        assert!(hit > 0.2, "{hit}");
        assert!(soon > 0.6, "{soon}");
        assert!(later < 0.15, "{later}");
    }

    #[test]
    fn a_pause_freezes_it_unless_little_held() {
        let mut clock = held();
        let stopped = run(&mut clock, Heard::default(), 3.0);
        assert_eq!(stopped, 0.0);

        let mut loose = Clock::default();
        loose.set_hold(0.2);
        let stopped = run(&mut loose, Heard::default(), 2.0);
        assert!((stopped - 0.6).abs() < 0.01, "{stopped}");
    }

    #[test]
    fn the_pointer_lifts_a_frozen_clock() {
        let mut clock = held();
        run(&mut clock, Heard::default(), 2.0);
        let touched = clock.advance(
            &Heard {
                hand: 1.0,
                ..Heard::default()
            },
            STEP,
        );
        assert_eq!(touched, 1.0);
        let after = run(&mut clock, Heard::default(), 3.0);
        assert!(after < 0.01, "{after}");
    }
}
