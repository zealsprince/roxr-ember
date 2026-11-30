const CREEP: f32 = 0.05;

const HIT_EASE: f32 = 0.3;

const FLOW_RATE: (f32, f32) = (4.0, 9.0);
const RATE_EASE: f32 = 1.5;

const RATE_HIT: f32 = 0.3;

const PACE_EASE: (f32, f32) = (0.05, 0.25);

/// On rox's level scale, peak dB from -66 up: a mastered chorus sits near the top, a quiet bed near 0.66.
const BODY: (f32, f32) = (0.72, 0.95);
const BODY_EASE: (f32, f32) = (0.4, 1.5);

const BODY_PACE: f32 = 0.75;

const HAND_HOVER: f32 = 0.35;
const HAND_EASE: f32 = 0.6;

#[derive(Clone, Copy, Debug, Default)]
pub struct Heard {
    pub going: f32,
    pub open: f32,
    pub hit: f32,
    pub level: f32,
    pub hand: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Clock {
    hold: f32,
    hit: f32,
    rate: f32,
    body: f32,
    pace: f32,
    hand: f32,
}

impl Default for Clock {
    fn default() -> Clock {
        Clock {
            hold: 0.0,
            hit: 0.0,
            rate: 0.0,
            body: 0.0,
            pace: 1.0,
            hand: 0.0,
        }
    }
}

impl Clock {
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

    pub fn pace(&self) -> f32 {
        self.pace
    }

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

        self.hit = (self.hit * (-wall / HIT_EASE).exp()).max(unit(heard.hit));

        self.rate *= (-wall / RATE_EASE).exp();
        if heard.hit > RATE_HIT {
            self.rate += heard.hit.min(1.0) / RATE_EASE;
        }
        let flow = smoothstep(FLOW_RATE.0, FLOW_RATE.1, self.rate) * unit(heard.open);

        let level = unit(heard.level);
        let rise = if level > self.body {
            BODY_EASE.0
        } else {
            BODY_EASE.1
        };
        self.body = toward(self.body, level, rise);
        let body = smoothstep(BODY.0, BODY.1, self.body) * BODY_PACE;
        let pushed = body + (1.0 - body) * self.hit.max(flow);

        let going = unit(heard.going);
        let music = going * (CREEP + (1.0 - CREEP) * pushed);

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

        if goal <= 0.0 && self.pace < 1e-3 {
            self.pace = 0.0;
        }

        self.hand = (self.hand * (-wall / HAND_EASE).exp()).max(unit(heard.hand));

        self.pace.max(self.hand).clamp(0.0, 1.0)
    }
}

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

    fn loud(level: f32) -> Heard {
        Heard { level, ..playing() }
    }

    fn spread(
        clock: &mut Clock,
        seconds: f32,
        mut heard: impl FnMut(usize) -> Heard,
    ) -> (f32, f32, f32) {
        let steps = (seconds / STEP) as usize;
        let (mut least, mut most, mut sum, mut counted): (f32, f32, f32, f32) =
            (1.0, 0.0, 0.0, 0.0);
        for i in 0..steps {
            let pace = clock.advance(&heard(i), STEP);
            if i as f32 * STEP > seconds - 2.0 {
                least = least.min(pace);
                most = most.max(pace);
                sum += pace;
                counted += 1.0;
            }
        }
        (least, most, sum / counted.max(1.0))
    }

    #[test]
    fn a_loud_held_passage_runs_steadily_without_a_hit() {
        let mut clock = held();
        let (least, most, _) = spread(&mut clock, 4.0, |_| loud(1.0));
        assert!(least > 0.6 && most < 0.9, "{least} to {most}");
        assert!(most - least < 0.02, "{least} to {most}");

        let mut middling = held();
        let (_, _, mean) = spread(&mut middling, 4.0, |_| loud(0.85));
        assert!(mean > 0.3 && mean < least, "{mean}");
    }

    #[test]
    fn hits_still_push_a_loud_passage_on() {
        let mut steady = held();
        let (_, _, alone) = spread(&mut steady, 6.0, |_| loud(0.85));

        let mut beaten = held();
        let every = 30;
        let (_, most, mean) = spread(&mut beaten, 6.0, |i| Heard {
            hit: if i % every == 0 { 1.0 } else { 0.0 },
            ..loud(0.85)
        });
        assert!(most > 0.85, "{most}");
        assert!(mean > alone + 0.15, "{mean} against {alone}");
    }

    #[test]
    fn a_quiet_passage_with_clicks_in_it_does_not_race() {
        let mut clock = held();
        let every = 102;
        let (least, _, mean) = spread(&mut clock, 12.0, |i| Heard {
            open: 0.5,
            hit: if i % every == 0 { 0.65 } else { 0.0 },
            ..loud(0.66)
        });
        assert!(least < 0.1, "{least}");
        assert!(mean < 0.25, "{mean}");
    }

    #[test]
    fn the_music_falling_quiet_eases_back_to_a_lull() {
        let mut clock = held();
        run(&mut clock, loud(1.0), 4.0);
        let lull = run(&mut clock, loud(0.4), 4.0);
        assert!(lull < 0.1 && lull > 0.0, "{lull}");
    }

    #[test]
    fn a_pause_freezes_it_whatever_the_last_level() {
        let mut clock = held();
        run(&mut clock, loud(1.0), 3.0);
        let stopped = run(
            &mut clock,
            Heard {
                level: 1.0,
                ..Heard::default()
            },
            3.0,
        );
        assert_eq!(stopped, 0.0);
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
