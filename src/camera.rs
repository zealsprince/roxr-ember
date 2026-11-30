use std::f32::consts::{FRAC_PI_2, TAU};

use glam::camera::rh::{proj, view};
use glam::{Mat4, Quat, Vec2, Vec3, Vec4};

use crate::drive::Drive;
use crate::mode::View;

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

const FRONT_WIDTH: f32 = 0.37;

const FRONT_FLOOR: f32 = 0.72;
const FRONT_FLOOR_AT: f32 = -0.27;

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
        };
        camera.place();
        camera
    }

    pub fn set_view(&mut self, view: View) {
        let inside = view == View::Inside || self.view == View::Inside;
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

    pub fn set_drift(&mut self, on: bool) {
        self.drift = on;
    }

    pub fn set_calm(&mut self, on: bool) {
        self.calm = on;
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
        if self.drift {
            let pace = if self.calm { CALM_PACE } else { 1.0 };
            self.clock += dt * pace;
            self.turn = (self.turn + IDLE_TURN * dt * pace) % TAU;
        }

        let (near, far) = self.view.zoom_range();
        if drive.reset {
            self.zoom_to = 1.0;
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
                self.offset *= (-dt / EASE).exp();
            }
        }

        if self.view == View::Inside && self.drift {
            let level = drive.level.clamp(0.0, 1.0);
            self.glide +=
                (GLIDE + LEVEL_GLIDE * level - self.glide) * (1.0 - (-dt / GLIDE_EASE).exp());
            let yaw = self.turn * INSIDE_TURN;
            let ahead = Vec3::new(-yaw.sin(), 0.0, -yaw.cos());
            self.travel = repeat(self.travel + ahead * self.glide * dt);
        }

        let aim = match self.view {
            View::Follow => self.follow * FOLLOW_SHARE,
            View::Front => {
                let half = self.fit(FRONT_WIDTH) * (self.fov() * 0.5).tan();
                Vec3::Y * (FRONT_FLOOR_AT + FRONT_FLOOR * half)
            }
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

        self.place();
    }

    fn place(&mut self) {
        let (yaw, pitch) = match self.view {
            View::Tumble => {
                let swing = TUMBLE * (self.clock * TAU / TUMBLE_PERIOD).sin();
                (self.turn + self.offset.x, PITCH + swing + self.offset.y)
            }
            View::Front => {
                let sway = SWAY * (self.clock * TAU / 60.0).sin();
                let bob = BOB * (self.clock * BOB_RATE * TAU).sin();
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
                let pitch = (slant + bob + self.offset.y).clamp(-PITCH_LIMIT, PITCH_LIMIT);
                (sway + self.offset.x, pitch)
            }
            View::Orbit | View::Follow | View::Drift => {
                let bob = 2.0 * BOB * (self.clock * BOB_RATE * 0.5 * TAU).sin();
                let pitch = (ORBIT_PITCH + bob + self.offset.y).clamp(-PITCH_LIMIT, PITCH_LIMIT);
                (self.turn + self.offset.x, pitch)
            }
        };

        let turn = Quat::from_rotation_y(yaw) * Quat::from_rotation_x(-pitch);
        self.up = turn * Vec3::Y;

        if self.view == View::Inside {
            self.eye = self.travel;
            self.target = self.eye + turn * Vec3::new(0.0, 0.0, -INSIDE_AIM);
            self.blend();
            return;
        }

        let distance = match self.view {
            View::Tumble => DISTANCE,
            View::Front => self.fit(FRONT_WIDTH),
            View::Wide => self.fit(WIDE_WIDTH).min(self.fit_height(WIDE_HEIGHT)),
            View::Funnel => self.fit(FUNNEL_WIDTH),
            View::Orbit => ORBIT_DISTANCE,
            View::Follow => FOLLOW_DISTANCE,
            View::Drift => DRIFT_DISTANCE,
            View::Near => NEAR_DISTANCE,
            View::Inside => 0.0,
        } * self.zoom
            * if self.calm { CALM_DISTANCE } else { 1.0 };
        self.target = self.aim;
        self.eye = self.target + turn * Vec3::new(0.0, 0.0, distance);
        self.blend();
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

    pub fn fov(&self) -> f32 {
        let fov_y = if self.view == View::Inside {
            (INSIDE_FOV * self.zoom).min(2.0)
        } else {
            self.fov_y
        };
        let fov = if self.aspect >= 1.0 {
            fov_y
        } else {
            let half = (fov_y * 0.5).tan() / self.aspect.max(0.05);
            (2.0 * half.atan()).min(TALL_FOV)
        };

        match &self.passage {
            Some(passage) => fov + (passage.fov - fov) * (1.0 - passage.share()),
            None => fov,
        }
    }

    pub fn inside(&self) -> bool {
        self.view == View::Inside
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
            View::Near => (0.5, 1.5),
            View::Inside => (0.55, 1.6),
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
            assert!((distance - DISTANCE).abs() < 1e-4, "{distance}");
        }

        assert!(
            camera.eye.distance(start) > 0.5,
            "{} to {}",
            start,
            camera.eye
        );
    }

    #[test]
    fn a_drag_turns_and_release_eases_back() {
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

        dragged.update(
            &Drive {
                orbit: true,
                ..Drive::default()
            },
            DT,
        );
        idle.update(&Drive::default(), DT);
        assert!(dragged.eye.distance(idle.eye) > 0.5);

        let mut last = dragged.eye.distance(idle.eye);
        for _ in 0..60 * 5 {
            dragged.update(&Drive::default(), DT);
            idle.update(&Drive::default(), DT);
            let now = dragged.eye.distance(idle.eye);
            assert!(
                now <= last + 1e-5,
                "the ease went the wrong way: {last} to {now}"
            );
            last = now;
        }
        assert!(last < 0.02, "still {last} from the idle orbit");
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
    fn a_new_press_starts_from_where_the_last_drag_was() {
        let mut camera = Camera::new(1.0);
        camera.update(&held(0.2, 0.5), DT);
        camera.update(&held(0.6, 0.5), DT);
        let offset = camera.offset;

        camera.update(&Drive::default(), DT);
        let eased = camera.offset;
        camera.update(&held(0.9, 0.1), DT);
        assert!((camera.offset - eased).length() < 1e-6);
        assert!(eased.length() < offset.length());
    }
}
