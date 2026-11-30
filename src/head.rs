use glam::{Quat, Vec3};

pub const REACH: f32 = 0.18;

const SPEED: f32 = 0.05;
const MUSIC_SPEED: f32 = 0.09;

const SPEED_EASE: f32 = 1.6;

const STRENGTH_RISE: f32 = 0.08;
const STRENGTH_FALL: f32 = 0.6;

const WANDER: f32 = 0.9;

const PULL: f32 = 4.0;

const WAVES: [[(f32, f32, f32); 2]; 3] = [
    [(0.6, 0.31, 0.3), (0.4, 0.5016, 1.1)],
    [(0.55, 0.3686, 0.7), (0.45, 0.6932, 2.0)],
    [(0.6, 0.2581, 2.3), (0.4, 0.5369, 4.1)],
];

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
    time: f64,
    speed: f32,
    pub strength: f32,
    pub position: Vec3,
    pub heading: Vec3,
    offset: f64,
    reach: f32,
    rest_speed: f32,
    music_speed: f32,
    turning: f32,
    roam: Option<(Vec3, f32)>,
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
            roam: None,
        }
    }
}

const STRAND_ROAM: Vec3 = Vec3::new(0.4, 0.2, 0.4);
const STRAND_PULL_FROM: f32 = 0.6;

const STRAND_PULL: f32 = 0.7;

const STRAND_SPEED: f32 = 0.07;
const STRAND_MUSIC_SPEED: f32 = 0.18;

const STRAND_TURNING: f32 = 0.35;
const STRAND_TURN_SPEED: f32 = 0.16;

const CLIMB_EASES: f32 = 0.45;
const CLIMB_STOPS: f32 = 0.8;

impl Head {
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
            reach: 1.0,
            rest_speed: STRAND_SPEED,
            music_speed: STRAND_MUSIC_SPEED,
            turning: STRAND_TURNING,
            roam: Some((STRAND_ROAM, STRAND_TURN_SPEED)),
            ..Head::default()
        }
    }

    pub fn advance_climbing(&mut self, music: f32, climb: f32, dt: f32) {
        let climb = if climb.is_finite() { climb } else { 0.0 };

        let steep = self.heading.y * climb.signum();
        let room = 1.0 - smoothstep(CLIMB_EASES, CLIMB_STOPS, steep);
        let side = self.heading.cross(Vec3::Y).try_normalize();
        self.step(
            music,
            side.map_or(Vec3::ZERO, |side| side * climb * room),
            dt,
        );
    }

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

        self.time += f64::from(dt);
        if let Some((roam, turn_speed)) = self.roam {
            self.roam_step(roam, turn_speed, extra, dt);
            return;
        }
        let out = self.position.length();
        let inward = -self.position.normalize_or(Vec3::X);
        let pull = PULL * smoothstep(0.5 * self.reach, self.reach, out);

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

    fn roam_step(&mut self, roam: Vec3, turn_speed: f32, extra: Vec3, dt: f32) {
        let scaled = self.position / roam;
        let out = scaled.length();
        let inward = -(scaled / roam).normalize_or(Vec3::X);
        let pull = PULL * STRAND_PULL * smoothstep(STRAND_PULL_FROM, 1.0, out);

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
        let pace = (self.speed / turn_speed).clamp(0.25, 1.6);
        let turn =
            (wander(self.time + self.offset) * self.turning + axis * pull * share + extra) * pace;

        let rotation = Quat::from_scaled_axis(turn * dt);
        self.heading = (rotation * self.heading).normalize_or(Vec3::X);
        self.position += self.heading * self.speed * dt;
    }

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

        assert!(worst < 0.1, "{worst} sides a second squared");
    }

    #[test]
    fn a_ribbons_head_roams_wide_and_turns_no_tighter_when_slow() {
        for k in 0..6 {
            let mut head = Head::strand(k);
            let mut wide = 0.0f32;
            let mut tall = 0.0f32;
            let mut tightest = f32::MAX;
            for i in 0..60 * 600 {
                let music = if (i / 600) % 2 == 0 { 0.0 } else { 1.0 };
                let climb = match (i / 450) % 4 {
                    1 => 1.1,
                    3 => -1.1,
                    _ => 0.0,
                };
                let before = head.heading;
                head.advance_climbing(music, climb, DT);
                wide = wide.max(head.position.x.abs().max(head.position.z.abs()));
                tall = tall.max(head.position.y.abs());

                let turned = before.dot(head.heading).clamp(-1.0, 1.0).acos();
                if turned > 1e-6 {
                    tightest = tightest.min(head.speed() * DT / turned);
                }
            }
            assert!(wide > 0.3 && wide < 0.5, "{k}: {wide}");
            assert!(tall < 0.3, "{k}: {tall}");

            assert!(tightest > 0.035, "{k}: {tightest}");
        }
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
