use std::f32::consts::{FRAC_PI_2, TAU};

use glam::camera::rh::{proj, view};
use glam::{Mat4, Quat, Vec2, Vec3, Vec4};

use crate::drive::Drive;
use crate::mode::{ROW_BOW, ROW_FLOOR, ROW_HALF, ROW_OUTER, ROW_SOURCE, View};

const DISTANCE: f32 = 0.85;

const IDLE_TURN: f32 = TAU / 120.0;

const PITCH: f32 = 0.12;
const BOB: f32 = 0.06;
const BOB_RATE: f32 = 0.21;

const TUMBLE: f32 = 1.1;
const TUMBLE_PERIOD: f32 = 170.0;

const SWAY: f32 = 0.1;

const ORBIT_DISTANCE: f32 = 0.8;
const ORBIT_PITCH: f32 = 0.7;

const FOLLOW_DISTANCE: f32 = 0.78;

const DRIFT_DISTANCE: f32 = 1.05;

const FOLLOW_SHARE: f32 = 0.7;
const FOLLOW_EASE: f32 = 1.4;

/// A column's gas spreads to about twice its source's radius: half a column on the edge reads as cut.
const FRONT_EDGE: f32 = ROW_OUTER + 2.0 * ROW_SOURCE.0;
const FRONT_BACK: f32 = ROW_BOW * (1.0 - 2.0 * (ROW_OUTER / ROW_HALF) * (ROW_OUTER / ROW_HALF));
const FRONT_GROUND: f32 = 0.03;

/// Past 16:9 the row's own fov would bend its outer columns wide, so a wider frame narrows it.
const FRONT_WIDEST: f32 = 16.0 / 9.0;

const WIDE_PITCH: (f32, f32) = (0.22, 0.85);
const WIDE_WIDTH: f32 = 0.34;

const WIDE_HEIGHT: f32 = 0.4;

const GLIDE: f32 = 0.035;
const LEVEL_GLIDE: f32 = 0.035;
const GLIDE_EASE: f32 = 2.0;

const INSIDE_PITCH: f32 = 0.85;
const INSIDE_TURN: f32 = 1.5;

const INSIDE_FOV: f32 = 1.05;
const INSIDE_AIM: f32 = 0.2;

const FLY_PITCH: f32 = 0.12;
const FLY_TURN: f32 = 0.9;
const FLY_GLIDE: (f32, f32) = (0.045, 0.06);

/// The flight weaves from side to side, and the camera rolls into each turn by `BANK` a radian a second of turning.
const FLY_WEAVE: f32 = 0.35;
const FLY_WEAVE_PERIOD: f32 = 23.0;
const BANK: f32 = 0.9;
const BANK_MOST: f32 = 0.3;
const BANK_EASE: f32 = 0.6;

/// How much faster a big blast sends the flight on, falling away over `SURGE_FALL` seconds.
const SURGE: f32 = 1.8;

/// The glide drifts slowly and turns gently, for a calm scene.
const GLIDE_VIEW: (f32, f32) = (0.022, 0.02);
const GLIDE_TURN: f32 = 0.5;
const GLIDE_WEAVE: f32 = 0.25;
const GLIDE_PITCH: f32 = 0.25;

/// The orbiting views wander slowly so they never sit at one angle: in yaw, in pitch, and in a dolly
/// in and out that also comes closer while the music is loud. The periods share no factor, so it never repeats.
const ROAM_YAW: f32 = 0.35;
const ROAM_PITCH: f32 = 0.22;
const ROAM_DOLLY: f32 = 0.12;
const LOUD_DOLLY: f32 = 0.15;
const ROAM_PERIODS: [f32; 4] = [37.0, 23.0, 29.0, 41.0];
const LOUD_EASE: (f32, f32) = (1.5, 4.0);

/// The face-on view sits this far back and wanders by these shares of the orbiting views' roam.
const FACE_DISTANCE: f32 = 0.7;
const FACE_ROAM: (f32, f32) = (0.6, 0.5);

/// How many times the idle turn each orbiting view goes round at.
const TUMBLE_SPIN: f32 = 1.6;
const ORBIT_SPIN: f32 = 2.2;
const FUNNEL_SPIN: f32 = 0.6;
const SURGE_FALL: f32 = 0.9;

const NEAR_DISTANCE: f32 = 0.6;
const NEAR_PITCH: f32 = 0.28;

const FUNNEL_WIDTH: f32 = 0.47;
const FUNNEL_PITCH: (f32, f32) = (0.92, 1.2);
const FUNNEL_SWAY: f32 = 0.45;

const FUNNEL_PERIOD: f32 = 90.0;
const FUNNEL_AIM: f32 = -0.05;

const DRAG_YAW: f32 = TAU * 0.6;
const DRAG_PITCH: f32 = FRAC_PI_2;

const PITCH_LIMIT: f32 = 1.25;

const EASE: f32 = 1.1;

/// rox sends a wheel notch on Wayland as 3 lines (gpui's `SCROLL_LINES`).
const ZOOM_STEP: f32 = 0.03;
const ZOOM_EASE: f32 = 0.12;

const VIEW_GLIDE: f32 = 1.6;

const CALM_DISTANCE: f32 = 1.15;
const CALM_PACE: f32 = 0.5;

const TALL_FOV: f32 = 1.75;

#[derive(Clone, Copy, Debug)]
struct Passage {
    eye: Vec3,
    target: Vec3,
    up: Vec3,
    fov: f32,
    along: f32,
}

impl Passage {
    fn share(&self) -> f32 {
        let t = self.along.clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    }
}

/// Where the user left the camera in one view: a turn off its drift and a zoom.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Pose {
    pub yaw: f32,
    pub pitch: f32,
    pub zoom: f32,
}

impl Default for Pose {
    fn default() -> Pose {
        Pose {
            yaw: 0.0,
            pitch: 0.0,
            zoom: 1.0,
        }
    }
}

impl Pose {
    fn held(self, view: View) -> Pose {
        let (near, far) = view.zoom_range();
        let finite = |v: f32, or: f32| if v.is_finite() { v } else { or };
        Pose {
            yaw: finite(self.yaw, 0.0).rem_euclid(TAU),
            pitch: finite(self.pitch, 0.0).clamp(-2.0 * PITCH_LIMIT, 2.0 * PITCH_LIMIT),
            zoom: finite(self.zoom, 1.0).clamp(near, far),
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Grab {
    pointer: Vec2,
    offset: Vec2,
}

pub struct Camera {
    pub eye: Vec3,
    pub target: Vec3,
    pub up: Vec3,
    pub fov_y: f32,
    pub aspect: f32,
    view: View,
    clock: f32,
    turn: f32,
    offset: Vec2,
    grab: Option<Grab>,
    follow: Vec3,
    aim: Vec3,
    passage: Option<Passage>,
    drift: bool,
    zoom: f32,
    zoom_to: f32,
    travel: Vec3,
    glide: f32,
    calm: bool,
    front: (Vec3, f32),
    poses: [Pose; View::ALL.len()],
    homing: bool,
    follows: bool,
    pace: f32,
    roll: f32,
    last_yaw: Option<f32>,
    surge: f32,
    loud: f32,
}

impl Camera {
    pub fn new(aspect: f32) -> Camera {
        Camera::with_view(aspect, View::Tumble)
    }

    pub fn with_view(aspect: f32, view: View) -> Camera {
        let mut camera = Camera {
            eye: Vec3::ZERO,
            target: Vec3::ZERO,
            up: Vec3::Y,
            fov_y: 40f32.to_radians(),
            aspect,
            view,
            clock: 0.0,
            turn: 0.0,
            offset: Vec2::ZERO,
            grab: None,
            follow: Vec3::ZERO,
            aim: Vec3::ZERO,
            passage: None,
            drift: true,
            zoom: 1.0,
            zoom_to: 1.0,
            travel: Vec3::new(0.0, 0.03, 0.0),
            glide: GLIDE,
            calm: false,
            front: (Vec3::Y * ROW_FLOOR, 1.0),
            poses: [Pose::default(); View::ALL.len()],
            homing: false,
            follows: false,
            pace: 1.0,
            roll: 0.0,
            last_yaw: None,
            surge: 0.0,
            loud: 0.0,
        };
        camera.place();
        camera
    }

    pub fn set_view(&mut self, view: View) {
        if view != self.view {
            self.poses[self.view.index()] = self.pose();
            let pose = self.poses[view.index()].held(view);
            self.offset = Vec2::new(pose.yaw, pose.pitch);
            self.zoom_to = pose.zoom;
            self.grab = None;
            self.homing = false;
        }

        let inside = view.flies() || self.view.flies();
        if view != self.view && !inside {
            self.passage = Some(Passage {
                eye: self.eye,
                target: self.target,
                up: self.up,
                fov: self.fov(),
                along: 0.0,
            });
        }
        self.view = view;
    }

    pub fn view(&self) -> View {
        self.view
    }

    fn pose(&self) -> Pose {
        Pose {
            yaw: self.offset.x,
            pitch: self.offset.y,
            zoom: self.zoom_to,
        }
        .held(self.view)
    }

    /// Every view's pose, the one showing as it is now.
    pub fn poses(&self) -> Vec<(View, Pose)> {
        let mut poses = self.poses;
        poses[self.view.index()] = self.pose();
        View::ALL.into_iter().zip(poses).collect()
    }

    /// Puts each view where it was left, the one showing at once.
    pub fn restore(&mut self, poses: &[(View, Pose)]) {
        for &(view, pose) in poses {
            self.poses[view.index()] = pose.held(view);
        }
        let pose = self.poses[self.view.index()];
        self.offset = Vec2::new(pose.yaw, pose.pitch);
        self.zoom_to = pose.zoom;
        self.zoom = pose.zoom;
        self.homing = false;
        self.place();
    }

    pub fn grabbed(&self) -> bool {
        self.grab.is_some()
    }

    pub fn set_drift(&mut self, on: bool) {
        self.drift = on;
    }

    pub fn set_calm(&mut self, on: bool) {
        self.calm = on;
    }

    /// With this on, the drift runs at the pace `set_pace` gives: the track's loudness.
    pub fn set_follows(&mut self, on: bool) {
        self.follows = on;
    }

    pub fn set_pace(&mut self, pace: f32) {
        self.pace = if pace.is_finite() {
            pace.clamp(0.0, 1.0)
        } else {
            1.0
        };
    }

    /// The newest big blast, which sends the flight on.
    pub fn cue(&mut self, cue: Option<crate::sim::Cue>) {
        self.surge = cue.map_or(0.0, |cue| {
            cue.strength.min(1.0) * (-cue.age.max(0.0) / SURGE_FALL).exp()
        });
    }

    fn fly_yaw(&self) -> f32 {
        let (turn, weave) = match self.view {
            View::Glide => (GLIDE_TURN, GLIDE_WEAVE),
            _ => (FLY_TURN, FLY_WEAVE),
        };
        let weave = weave * (self.clock * TAU / FLY_WEAVE_PERIOD).sin();
        self.turn * turn + weave + self.offset.x
    }

    /// The orbiting views' slow wander: a turn, a tilt, and a share of their distance.
    fn roam(&self) -> (f32, f32, f32) {
        let wave = |k: usize| (self.clock * TAU / ROAM_PERIODS[k]).sin();
        let yaw = ROAM_YAW * (wave(0) + 0.5 * wave(1)) / 1.5;
        let pitch = ROAM_PITCH * wave(2);
        let dolly = 1.0 + ROAM_DOLLY * wave(3) - LOUD_DOLLY * self.loud;
        (yaw, pitch, dolly)
    }

    fn drift_pace(&self) -> f32 {
        let calm = if self.calm { CALM_PACE } else { 1.0 };
        let music = if self.follows { self.pace } else { 1.0 };
        calm * music
    }

    pub fn set_aspect(&mut self, aspect: f32) {
        if aspect.is_finite() && aspect > 0.0 {
            self.aspect = aspect;
        }
    }

    pub fn follow(&mut self, point: Vec3) {
        self.follow = point;
    }

    pub fn update(&mut self, drive: &Drive, dt: f32) {
        let level = if drive.level.is_finite() {
            drive.level.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let ease = if level > self.loud {
            LOUD_EASE.0
        } else {
            LOUD_EASE.1
        };
        self.loud += (level - self.loud) * (1.0 - (-dt / ease).exp());

        if self.drift {
            let pace = self.drift_pace();
            self.clock += dt * pace;
            // Unwrapped: the views scale it by factors that aren't whole, so wrapping at a full turn
            // swung their heading at once.
            self.turn += IDLE_TURN * dt * pace;
        }

        let (near, far) = self.view.zoom_range();
        if drive.reset {
            self.zoom_to = 1.0;
            self.homing = true;
        }
        if drive.scroll.is_finite() && drive.scroll != 0.0 {
            self.zoom_to = (self.zoom_to * (-ZOOM_STEP * drive.scroll).exp()).clamp(near, far);
        }
        self.zoom_to = self.zoom_to.clamp(near, far);
        self.zoom += (self.zoom_to - self.zoom) * (1.0 - (-dt / ZOOM_EASE).exp());

        match (drive.orbit, drive.pointer) {
            (true, Some([x, y])) => {
                let pointer = Vec2::new(x, y);
                let grab = *self.grab.get_or_insert(Grab {
                    pointer,
                    offset: self.offset,
                });
                let moved = pointer - grab.pointer;
                self.offset = grab.offset + Vec2::new(-moved.x * DRAG_YAW, moved.y * DRAG_PITCH);
            }
            (true, None) => {}
            (false, _) => {
                self.grab = None;
                if self.homing {
                    self.offset *= (-dt / EASE).exp();
                }
            }
        }
        if self.grab.is_some() || self.offset.length() < 1e-4 {
            self.homing = false;
        }

        if self.view.flies() && self.drift {
            let level = drive.level.clamp(0.0, 1.0);
            let (glide, louder) = match self.view {
                View::Fly => FLY_GLIDE,
                View::Glide => GLIDE_VIEW,
                _ => (GLIDE, LEVEL_GLIDE),
            };
            if self.follows {
                // Speed is the pace and nothing else, so it tracks the volume one to one.
                self.glide = glide + louder;
            } else {
                self.glide +=
                    (glide + louder * level - self.glide) * (1.0 - (-dt / GLIDE_EASE).exp());
            }
            let ahead = match self.view {
                View::Fly | View::Glide => (self.target - self.eye).normalize_or(Vec3::NEG_Z),
                _ => {
                    let yaw = self.turn * INSIDE_TURN;
                    Vec3::new(-yaw.sin(), 0.0, -yaw.cos())
                }
            };
            let music = if self.follows { self.pace } else { 1.0 };
            let surge = if self.follows {
                1.0
            } else {
                1.0 + SURGE * self.surge
            };
            self.travel = repeat(self.travel + ahead * self.glide * dt * music * surge);
        }

        let aim = match self.view {
            View::Follow => self.follow * FOLLOW_SHARE,
            View::Front => self.front.0,
            View::Funnel => Vec3::Y * FUNNEL_AIM,
            _ => Vec3::ZERO,
        };
        self.aim += (aim - self.aim) * (1.0 - (-dt / FOLLOW_EASE).exp());

        if let Some(passage) = &mut self.passage {
            passage.along += dt / VIEW_GLIDE;
            if passage.along >= 1.0 {
                self.passage = None;
            }
        }

        self.bank(dt);
        self.place();
    }

    fn bank(&mut self, dt: f32) {
        let ease = 1.0 - (-dt / BANK_EASE).exp();
        if !matches!(self.view, View::Fly | View::Glide) || dt <= 0.0 {
            self.roll -= self.roll * ease;
            self.last_yaw = None;
            return;
        }

        let yaw = self.fly_yaw();
        if let Some(was) = self.last_yaw {
            let goal = (-BANK * (yaw - was) / dt).clamp(-BANK_MOST, BANK_MOST);
            self.roll += (goal - self.roll) * ease;
        }
        self.last_yaw = Some(yaw);
    }

    fn place(&mut self) {
        let (yaw, pitch) = match self.view {
            View::Tumble => {
                let swing = TUMBLE * (self.clock * TAU / TUMBLE_PERIOD).sin();
                let (yaw, pitch, _) = self.roam();
                (
                    self.turn * TUMBLE_SPIN + yaw + self.offset.x,
                    PITCH + swing + 0.6 * pitch + self.offset.y,
                )
            }
            View::Front => {
                let sway = SWAY * (self.clock * TAU / 60.0).sin();
                let bob = BOB * (self.clock * BOB_RATE * TAU).sin();

                // Fitted from the drift alone, so a drag turns around the framed row.
                self.front = self.fit_row(sway, PITCH + bob);

                let pitch = (PITCH + bob + self.offset.y).clamp(-PITCH_LIMIT, PITCH_LIMIT);
                (sway + self.offset.x, pitch)
            }
            View::Wide => {
                let bob = BOB * (self.clock * BOB_RATE * 0.5 * TAU).sin();
                let tall = ((16.0 / 9.0 - self.aspect) / (16.0 / 9.0 - 0.5)).clamp(0.0, 1.0);
                let slant = WIDE_PITCH.0 + (WIDE_PITCH.1 - WIDE_PITCH.0) * tall;
                let pitch = (slant + bob + self.offset.y).clamp(-PITCH_LIMIT, PITCH_LIMIT);
                (self.turn + self.offset.x, pitch)
            }
            View::Inside => {
                let bob = BOB * (self.clock * BOB_RATE * 0.5 * TAU).sin();
                let pitch = (INSIDE_PITCH + bob + self.offset.y).clamp(-PITCH_LIMIT, PITCH_LIMIT);
                (self.turn * INSIDE_TURN + self.offset.x, pitch)
            }
            View::Face => {
                let (yaw, tilt, _) = self.roam();
                let pitch = (FACE_ROAM.1 * tilt + self.offset.y).clamp(-PITCH_LIMIT, PITCH_LIMIT);
                (FACE_ROAM.0 * yaw + self.offset.x, pitch)
            }
            View::Glide => {
                let bob = BOB * (self.clock * BOB_RATE * 0.5 * TAU).sin();
                let pitch = (GLIDE_PITCH + bob + self.offset.y).clamp(-PITCH_LIMIT, PITCH_LIMIT);
                (self.fly_yaw(), pitch)
            }
            View::Fly => {
                let bob = BOB * (self.clock * BOB_RATE * 0.5 * TAU).sin();
                let pitch = (FLY_PITCH + bob + self.offset.y).clamp(-PITCH_LIMIT, PITCH_LIMIT);
                (self.fly_yaw(), pitch)
            }
            View::Near => {
                let bob = 1.5 * BOB * (self.clock * BOB_RATE * 0.5 * TAU).sin();
                let pitch = (NEAR_PITCH + bob + self.offset.y).clamp(-PITCH_LIMIT, PITCH_LIMIT);
                (self.turn + self.offset.x, pitch)
            }
            View::Funnel => {
                let sway = FUNNEL_SWAY * (self.clock * TAU / FUNNEL_PERIOD).sin();
                let tall = ((1.0 - self.aspect) / 0.5).clamp(0.0, 1.0);
                let slant = FUNNEL_PITCH.0 + (FUNNEL_PITCH.1 - FUNNEL_PITCH.0) * tall;
                let bob = BOB * (self.clock * BOB_RATE * TAU).sin();
                let (yaw, tilt, _) = self.roam();
                let pitch =
                    (slant + bob + 0.4 * tilt + self.offset.y).clamp(-PITCH_LIMIT, PITCH_LIMIT);
                (
                    sway + self.turn * FUNNEL_SPIN + 0.5 * yaw + self.offset.x,
                    pitch,
                )
            }
            View::Orbit => {
                let bob = 2.0 * BOB * (self.clock * BOB_RATE * 0.5 * TAU).sin();
                let (yaw, tilt, _) = self.roam();
                let pitch =
                    (ORBIT_PITCH + bob + tilt + self.offset.y).clamp(-PITCH_LIMIT, PITCH_LIMIT);
                (self.turn * ORBIT_SPIN + yaw + self.offset.x, pitch)
            }
            View::Follow | View::Drift => {
                let bob = 2.0 * BOB * (self.clock * BOB_RATE * 0.5 * TAU).sin();
                let pitch = (ORBIT_PITCH + bob + self.offset.y).clamp(-PITCH_LIMIT, PITCH_LIMIT);
                (self.turn + self.offset.x, pitch)
            }
        };

        let turn = Quat::from_rotation_y(yaw) * Quat::from_rotation_x(-pitch);
        self.up = turn * Quat::from_rotation_z(self.roll) * Vec3::Y;

        if self.view.flies() {
            self.eye = self.travel;
            self.target = self.eye + turn * Vec3::new(0.0, 0.0, -INSIDE_AIM);
            self.blend();
            return;
        }

        let dolly = match self.view {
            View::Tumble | View::Orbit | View::Funnel | View::Face => self.roam().2,
            _ => 1.0,
        };
        let distance = match self.view {
            View::Tumble => DISTANCE,
            View::Front => self.front.1,
            View::Wide => self.fit(WIDE_WIDTH).min(self.fit_height(WIDE_HEIGHT)),
            View::Funnel => self.fit(FUNNEL_WIDTH),
            View::Orbit => ORBIT_DISTANCE,
            View::Follow => FOLLOW_DISTANCE,
            View::Drift => DRIFT_DISTANCE,
            View::Near => NEAR_DISTANCE,
            View::Face => FACE_DISTANCE,
            View::Inside | View::Fly | View::Glide => 0.0,
        } * self.zoom
            * dolly
            * if self.calm { CALM_DISTANCE } else { 1.0 };
        self.target = if self.view == View::Front {
            self.front.0
        } else {
            self.aim
        };
        self.eye = self.target + turn * Vec3::new(0.0, 0.0, distance);
        self.blend();
    }

    fn fit_row(&self, yaw: f32, pitch: f32) -> (Vec3, f32) {
        let turn = Quat::from_rotation_y(yaw) * Quat::from_rotation_x(-pitch);
        let (right, up) = (turn * Vec3::X, turn * Vec3::Y);
        let fov = self.unblended_fov();
        let tan = (fov * 0.5).tan();
        let projection = proj::directx::perspective(fov, self.aspect, 0.01, 10.0);

        let corners = [
            Vec3::new(-FRONT_EDGE, ROW_FLOOR, FRONT_BACK),
            Vec3::new(FRONT_EDGE, ROW_FLOOR, FRONT_BACK),
            Vec3::new(0.0, ROW_FLOOR, ROW_BOW),
        ];
        let mut target = Vec3::new(0.0, ROW_FLOOR + 0.3, 0.0);
        let mut distance = FRONT_EDGE / (tan * self.aspect).max(1e-3);

        for _ in 0..8 {
            let eye = target + turn * Vec3::new(0.0, 0.0, distance);
            let view_projection = projection * view::look_at_mat4(eye, target, up);
            let [left, right_end, middle] = corners.map(|c| {
                let clip = view_projection * c.extend(1.0);
                Vec2::new(clip.x, clip.y) / clip.w.max(1e-4)
            });

            distance *= ((right_end.x - left.x) * 0.5).clamp(0.5, 2.0);
            let half = distance * tan;
            let across = 0.5 * (left.x + right_end.x);
            let low = left.y.min(right_end.y).min(middle.y);
            target +=
                right * (across * half * self.aspect) + up * ((low + 1.0 - FRONT_GROUND) * half);
        }
        (target, distance)
    }

    fn blend(&mut self) {
        let Some(passage) = self.passage else {
            return;
        };
        let share = passage.share();
        self.eye = passage.eye.lerp(self.eye, share);
        self.target = passage.target.lerp(self.target, share);
        self.up = passage.up.lerp(self.up, share).normalize_or(self.up);
    }

    fn fit(&self, half: f32) -> f32 {
        let across = (self.fov() * 0.5).tan() * self.aspect.min(16.0 / 9.0);
        half / across.max(1e-3)
    }

    fn fit_height(&self, half: f32) -> f32 {
        half / (self.fov() * 0.5).tan().max(1e-3)
    }

    fn unblended_fov(&self) -> f32 {
        let fov_y = match self.view {
            View::Inside | View::Fly | View::Glide => (INSIDE_FOV * self.zoom).min(2.0),
            View::Front if self.aspect > FRONT_WIDEST => {
                2.0 * ((self.fov_y * 0.5).tan() * FRONT_WIDEST / self.aspect).atan()
            }
            _ => self.fov_y,
        };
        if self.aspect >= 1.0 {
            fov_y
        } else {
            let half = (fov_y * 0.5).tan() / self.aspect.max(0.05);
            (2.0 * half.atan()).min(TALL_FOV)
        }
    }

    pub fn fov(&self) -> f32 {
        let fov = self.unblended_fov();
        match &self.passage {
            Some(passage) => fov + (passage.fov - fov) * (1.0 - passage.share()),
            None => fov,
        }
    }

    pub fn inside(&self) -> bool {
        self.view.flies()
    }

    pub fn view_projection(&self) -> Mat4 {
        let view = view::look_at_mat4(self.eye, self.target, self.up);

        let projection = proj::directx::perspective(self.fov(), self.aspect, 0.01, 10.0);
        projection * view
    }

    pub fn zoom(&self) -> f32 {
        self.zoom
    }

    pub fn ray(&self, point: [f32; 2]) -> Vec3 {
        let ndc = Vec2::new(point[0] * 2.0 - 1.0, 1.0 - point[1] * 2.0);
        let near = self.view_projection().inverse() * Vec4::new(ndc.x, ndc.y, 0.0, 1.0);
        let forward = (self.target - self.eye).normalize_or(Vec3::NEG_Z);
        if near.w.abs() < 1e-12 {
            return forward;
        }
        (near.truncate() / near.w - self.eye).normalize_or(forward)
    }

    pub fn point_at(&self, point: [f32; 2]) -> Vec3 {
        let ray = self.ray(point);
        let forward = (self.target - self.eye).normalize_or(Vec3::NEG_Z);
        let facing = ray.dot(forward).max(0.05);
        let along = (self.target - self.eye).dot(forward) / facing;
        let at = self.eye + ray * along;
        if self.inside() {
            return repeat(at);
        }
        at.clamp(Vec3::splat(-PLACE_LIMIT), Vec3::splat(PLACE_LIMIT))
    }

    pub fn span(&self) -> f32 {
        2.0 * (self.fov() * 0.5).tan() * (self.target - self.eye).length()
    }
}

pub const PLACE_LIMIT: f32 = 0.42;

fn repeat(p: Vec3) -> Vec3 {
    (p + 0.5).rem_euclid(Vec3::ONE) - 0.5
}

impl View {
    fn zoom_range(self) -> (f32, f32) {
        match self {
            View::Tumble | View::Orbit => (0.45, 1.6),
            View::Front | View::Funnel => (0.55, 1.4),
            View::Follow => (0.5, 1.5),
            View::Drift => (0.5, 1.4),
            View::Wide => (0.5, 1.6),
            View::Near | View::Face => (0.5, 1.5),
            View::Inside | View::Fly | View::Glide => (0.55, 1.6),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec4;

    const DT: f32 = 1.0 / 60.0;

    fn held(x: f32, y: f32) -> Drive {
        Drive {
            pointer: Some([x, y]),
            orbit: true,
            ..Drive::default()
        }
    }

    #[test]
    fn the_centre_of_the_frame_looks_at_the_target() {
        let camera = Camera::new(16.0 / 9.0);
        let near = camera.view_projection().inverse() * Vec4::new(0.0, 0.0, 0.0, 1.0);
        let ray = (near.truncate() / near.w - camera.eye).normalize();
        let to_target = (camera.target - camera.eye).normalize();

        assert!(ray.dot(to_target) > 0.9999, "{ray} against {to_target}");
    }

    #[test]
    fn the_target_projects_to_the_centre() {
        let camera = Camera::new(1.0);
        let clip = camera.view_projection() * camera.target.extend(1.0);

        assert!((clip.x / clip.w).abs() < 1e-5);
        assert!((clip.y / clip.w).abs() < 1e-5);
    }

    #[test]
    fn a_tall_picture_keeps_a_square_ones_width() {
        let wide = Camera::new(16.0 / 9.0);
        assert_eq!(wide.fov(), wide.fov_y);

        let tall = Camera::new(0.5);
        let across = (tall.fov() * 0.5).tan() * tall.aspect;
        assert!((across - (tall.fov_y * 0.5).tan()).abs() < 1e-5);
        assert!(Camera::new(0.01).fov() <= TALL_FOV);
    }

    #[test]
    fn the_idle_orbit_keeps_its_distance() {
        let mut camera = Camera::new(16.0 / 9.0);
        let start = camera.eye;

        for _ in 0..60 * 30 {
            camera.update(&Drive::default(), DT);
            let distance = (camera.eye - camera.target).length();
            assert!(
                (distance / DISTANCE - 1.0).abs() <= ROAM_DOLLY + 1e-4,
                "{distance}"
            );
        }

        assert!(
            camera.eye.distance(start) > 0.5,
            "{} to {}",
            start,
            camera.eye
        );
    }

    #[test]
    fn a_drag_turns_and_holds_until_a_click_brings_it_home() {
        let mut dragged = Camera::new(1.0);
        let mut idle = Camera::new(1.0);

        for i in 0..=30 {
            let t = i as f32 / 30.0;
            dragged.update(&held(0.5 + 0.25 * t, 0.5 + 0.1 * t), DT);
            idle.update(&Drive::default(), DT);
        }
        let apart = dragged.eye.distance(idle.eye);
        assert!(apart > 0.5, "the drag moved the eye only {apart}");
        assert!(
            dragged.eye.y > idle.eye.y,
            "dragging down should raise the eye"
        );

        for _ in 0..60 * 5 {
            dragged.update(&Drive::default(), DT);
            idle.update(&Drive::default(), DT);
        }
        let held_apart = dragged.eye.distance(idle.eye);
        assert!(
            (held_apart - apart).abs() < 0.05,
            "the turn slipped from {apart} to {held_apart}"
        );

        dragged.update(
            &Drive {
                reset: true,
                ..Drive::default()
            },
            DT,
        );
        idle.update(&Drive::default(), DT);
        let mut last = dragged.eye.distance(idle.eye);
        assert!(last > 0.4, "a click shouldn't jump: {last}");
        for _ in 0..60 * 8 {
            dragged.update(&Drive::default(), DT);
            idle.update(&Drive::default(), DT);
            let now = dragged.eye.distance(idle.eye);
            assert!(
                now <= last + 1e-5,
                "the way home went back: {last} to {now}"
            );
            last = now;
        }
        assert!(last < 0.02, "still {last} from the idle orbit");
    }

    #[test]
    fn each_view_keeps_its_own_pose_and_a_restore_puts_them_back() {
        let mut camera = Camera::with_view(16.0 / 9.0, View::Front);
        for i in 0..=30 {
            let t = i as f32 / 30.0;
            camera.update(&held(0.5 + 0.2 * t, 0.5), DT);
        }
        camera.update(&Drive::default(), DT);
        camera.update(
            &Drive {
                scroll: 6.0,
                ..Drive::default()
            },
            DT,
        );
        let front = camera.pose();
        assert!(front.yaw.abs() > 0.1 && front.zoom < 1.0, "{front:?}");

        camera.set_view(View::Near);
        assert_eq!(camera.pose(), Pose::default());
        camera.set_view(View::Front);
        assert_eq!(camera.pose(), front);

        let poses = camera.poses();
        let mut fresh = Camera::with_view(16.0 / 9.0, View::Tumble);
        fresh.restore(&poses);
        fresh.set_view(View::Front);
        assert_eq!(fresh.pose(), front);
    }

    #[test]
    fn a_kept_pose_out_of_range_is_held_to_the_views() {
        let mut camera = Camera::with_view(1.0, View::Near);
        camera.restore(&[(
            View::Near,
            Pose {
                yaw: f32::NAN,
                pitch: 40.0,
                zoom: 9.0,
            },
        )]);
        let pose = camera.pose();
        assert_eq!(pose.yaw, 0.0);
        assert!(pose.pitch <= 2.0 * PITCH_LIMIT);
        assert_eq!(pose.zoom, View::Near.zoom_range().1);
        assert!(camera.eye.is_finite());
    }

    #[test]
    fn drift_off_holds_the_eye_and_on_carries_on_from_there() {
        let mut camera = Camera::new(1.0);
        for _ in 0..60 {
            camera.update(&Drive::default(), DT);
        }

        camera.set_drift(false);
        let held = camera.eye;
        for _ in 0..120 {
            camera.update(&Drive::default(), DT);
        }
        assert!(camera.eye.distance(held) < 1e-6, "{held} to {}", camera.eye);

        camera.set_drift(true);
        camera.update(&Drive::default(), DT);
        let moved = camera.eye.distance(held);
        assert!(moved > 0.0 && moved < 0.01, "a jump of {moved}");
    }

    #[test]
    fn the_row_spans_the_frame_and_sits_on_its_floor_at_any_aspect() {
        for aspect in [1.0, 16.0 / 9.0, 21.0 / 9.0, 9.0 / 16.0, 32.0 / 9.0] {
            let mut camera = Camera::with_view(aspect, View::Front);
            for second in 0..90 {
                for _ in 0..60 {
                    camera.update(&Drive::default(), DT);
                }
                if second % 10 != 0 {
                    continue;
                }

                let vp = camera.view_projection();
                let ndc = |p: Vec3| {
                    let clip = vp * p.extend(1.0);
                    Vec2::new(clip.x, clip.y) / clip.w
                };
                let left = ndc(Vec3::new(-FRONT_EDGE, ROW_FLOOR, FRONT_BACK));
                let right = ndc(Vec3::new(FRONT_EDGE, ROW_FLOOR, FRONT_BACK));
                let middle = ndc(Vec3::new(0.0, ROW_FLOOR, ROW_BOW));
                assert!(
                    (left.x + 1.0).abs() < 0.01,
                    "{aspect} at {second} s: {left}"
                );
                assert!(
                    (right.x - 1.0).abs() < 0.01,
                    "{aspect} at {second} s: {right}"
                );
                let low = left.y.min(right.y).min(middle.y);
                assert!(
                    (low - (FRONT_GROUND - 1.0)).abs() < 0.01,
                    "{aspect} at {second} s: {low}"
                );
            }
        }
    }

    #[test]
    fn a_wide_frame_narrows_the_rows_lens_and_keeps_a_square_ones() {
        let across = |aspect: f32| {
            let camera = Camera::with_view(aspect, View::Front);
            (camera.fov() * 0.5).tan() * aspect
        };
        assert!((across(21.0 / 9.0) - across(16.0 / 9.0)).abs() < 1e-5);
        assert!(across(1.0) < across(16.0 / 9.0));

        let other = Camera::with_view(21.0 / 9.0, View::Orbit);
        assert_eq!(other.fov(), other.fov_y);
    }

    #[test]
    fn a_new_press_starts_from_where_the_last_drag_was() {
        let mut camera = Camera::new(1.0);
        camera.update(&held(0.2, 0.5), DT);
        camera.update(&held(0.6, 0.5), DT);
        let offset = camera.offset;

        camera.update(&Drive::default(), DT);
        let released = camera.offset;
        camera.update(&held(0.9, 0.1), DT);
        assert!((camera.offset - released).length() < 1e-6);
        assert_eq!(released, offset);
    }

    #[test]
    fn the_drift_never_swings_the_view_at_once() {
        for view in [
            View::Fly,
            View::Glide,
            View::Inside,
            View::Tumble,
            View::Orbit,
            View::Funnel,
        ] {
            let mut camera = Camera::with_view(16.0 / 9.0, view);
            let mut was = (camera.target - camera.eye).normalize();
            for step in 0..(150.0 / DT) as usize {
                camera.update(&Drive::default(), DT);
                let now = (camera.target - camera.eye).normalize();
                let angle = was.dot(now).clamp(-1.0, 1.0).acos();
                assert!(angle < 0.02, "{view:?} swung {angle} at step {step}");
                was = now;
            }
        }
    }

    #[test]
    fn following_the_music_the_drift_stops_with_it_and_the_hand_still_turns_it() {
        let mut camera = Camera::with_view(16.0 / 9.0, View::Fly);
        camera.set_follows(true);
        camera.set_pace(0.0);
        for _ in 0..30 {
            camera.update(&Drive::default(), DT);
        }
        let still = camera.eye;
        for _ in 0..120 {
            camera.update(&Drive::default(), DT);
        }
        assert!(
            camera.eye.distance(still) < 1e-6,
            "{still} to {}",
            camera.eye
        );

        for i in 0..=30 {
            camera.update(&held(0.5 + 0.01 * i as f32, 0.5), DT);
        }
        assert!(camera.pose().yaw.abs() > 0.1, "the hand didn't turn it");

        camera.set_pace(1.0);
        let before = camera.eye;
        for _ in 0..60 {
            camera.update(&Drive::default(), DT);
        }
        assert!(
            camera.eye.distance(before) > 0.01,
            "the music didn't move it on"
        );

        let mut free = Camera::with_view(16.0 / 9.0, View::Fly);
        free.set_pace(0.0);
        let start = free.eye;
        for _ in 0..120 {
            free.update(&Drive::default(), DT);
        }
        assert!(
            free.eye.distance(start) > 0.01,
            "switched off, the pace shouldn't hold it"
        );
    }
}
