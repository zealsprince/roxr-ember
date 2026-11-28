//! Where the scene is seen from: an orbit around the origin that moves on
//! its own, a slow tumble over every side for a scene with no up, or a
//! gentle sway in front for one that has. A drag with the middle or right
//! button turns the orbit, and once it's let go the drag eases back to the
//! idle motion. Scroll moves the eye in and out, within limits each view
//! sets, and stays where it's left until a click of the middle or right
//! button with no drag puts it back.
//!
//! One view is inside the volume: the eye glides forward through a field
//! that repeats across the volume's faces, a drag looks round, and scroll
//! narrows or widens the view instead of moving the eye.

use std::f32::consts::{FRAC_PI_2, TAU};

use glam::camera::rh::{proj, view};
use glam::{Mat4, Quat, Vec2, Vec3, Vec4};

use crate::drive::Drive;
use crate::mode::View;

/// How far the eye sits from the origin in a tumble: close, so the jets
/// run off the frame and the sphere is a small dark heart in them.
const DISTANCE: f32 = 0.85;

/// The idle turn, in radians a second: a full orbit in about two minutes.
const IDLE_TURN: f32 = TAU / 120.0;

/// The eye's height above the sphere's equator, in radians, and how far and
/// how fast it bobs around that in front of a scene.
const PITCH: f32 = 0.12;
const BOB: f32 = 0.06;
const BOB_RATE: f32 = 0.21;

/// How far the tumble swings over the poles, in radians, and how long a
/// swing takes, in seconds. With no up there's no wrong side to see the
/// sphere from, so it goes well past them.
const TUMBLE: f32 = 1.1;
const TUMBLE_PERIOD: f32 = 170.0;

/// How far a front view sways from side to side, in radians. Up, the meter
/// swings out of the frame at either end, as it did at 0.25.
const SWAY: f32 = 0.1;

/// How far the eye sits from the orb in an orbit, and how high above its
/// equator it rides, in radians. Up on the height, the orb's pole and its
/// ribbons' winding show more; down, the ribbons read as bands across it.
const ORBIT_DISTANCE: f32 = 0.8;
const ORBIT_PITCH: f32 = 0.7;

/// How far the eye sits from the point it follows: far enough that the
/// head and a good length of its trail fit, close enough that the head is
/// more than a spark.
const FOLLOW_DISTANCE: f32 = 0.78;

/// How far the eye sits in a drift: back far enough that the whole cloud
/// of plumes and a margin of ground fit the frame.
const DRIFT_DISTANCE: f32 = 1.05;

/// How much of the head's offset from the centre the camera's aim takes,
/// and how long it takes to catch up, to 1/e in seconds. At 1 the head sits
/// in the middle of the frame and the trail swings round it; lower, the head
/// roams the frame and the camera only leans after it. A slow catch-up keeps
/// the picture from shaking with the head's turns.
const FOLLOW_SHARE: f32 = 0.7;
const FOLLOW_EASE: f32 = 1.4;

/// How far either side of the middle a front view keeps in frame across the
/// picture's width, in sides, and how high above the centre it aims. The
/// eye comes as close as that allows, so a wide pane fills with the row and
/// a square or tall one steps back to keep it whole.
const FRONT_WIDTH: f32 = 0.52;
const FRONT_AIM: f32 = -0.03;

/// How low a wide view rides over the middle, in a wide picture and a tall
/// one, in radians, and how far either side of the middle it keeps across
/// the width, in sides. Low in a wide pane, so a cord climbing reads as
/// climbing; steeper in a square or tall one, so the cords' roaming disc
/// fills its height. The width is the cords' roaming reach, so they run off
/// the frame's edges.
const WIDE_PITCH: (f32, f32) = (0.22, 0.85);
const WIDE_WIDTH: f32 = 0.34;
/// How far above and below the middle a wide view keeps in a pane taller
/// than it's wide, in sides: there it comes in to fill the height with the
/// cords' disc and lets them run off the sides, as they run off a wide
/// pane's.
const WIDE_HEIGHT: f32 = 0.4;

/// Inside the volume: how fast the eye glides at rest and what the level
/// adds, in sides a second, and how long the speed takes to follow, to 1/e
/// in seconds. Up, the field streams past; down, it drifts.
const GLIDE: f32 = 0.035;
const LEVEL_GLIDE: f32 = 0.035;
const GLIDE_EASE: f32 = 2.0;
/// How far down it looks, in radians, and how fast its way swings round,
/// as a share of the idle turn. Down on the first, it looks along the
/// layers and they flatten to lines; up, it looks down on them as on a city.
const INSIDE_PITCH: f32 = 0.85;
const INSIDE_TURN: f32 = 1.5;
/// Its field of view, and how far ahead its aim sits, in sides.
const INSIDE_FOV: f32 = 1.05;
const INSIDE_AIM: f32 = 0.2;

/// How far out a near view orbits and how high, in radians: close and low,
/// so a field filling the volume runs off every edge of the frame.
const NEAR_DISTANCE: f32 = 0.6;
const NEAR_PITCH: f32 = 0.28;

/// How far out a view round a compact body sits, and how high, in radians.
/// Up on the first, the body sits small in the dark.
const AROUND_DISTANCE: f32 = 0.5;
const AROUND_PITCH: f32 = 0.45;
/// How much of the body's offset from the middle a view round it follows.
/// The body keeps near the middle, so half keeps it centred without the
/// camera trailing a lap behind its turns; at 1 the frame swung after
/// every fold.
const AROUND_SHARE: f32 = 0.5;

/// How far either side of the middle a funnel view keeps across the width,
/// in sides: the whirlpool's rim and a little of its spray. Its slant over
/// the whirlpool in a wide picture and in a tall one, in radians: steeper in
/// a tall pane, so the round rim fills its height instead of a thin band
/// across the middle. And how far it sways, in radians.
const FUNNEL_WIDTH: f32 = 0.47;
const FUNNEL_PITCH: (f32, f32) = (0.92, 1.2);
const FUNNEL_SWAY: f32 = 0.45;
/// How long a funnel view's sway takes, in seconds, and how far below the
/// rim it aims, in sides: down into the throat, so the arms read winding
/// down into it. At a shallow slant from level with the rim the whirl read
/// as a flat disc.
const FUNNEL_PERIOD: f32 = 90.0;
const FUNNEL_AIM: f32 = -0.05;

/// A roam round the blasts: how far out it sits, how far that breathes in
/// and out as a share of it and over how many seconds, and how high it rides
/// and how far that swings, in radians. In close, the fireballs fill the
/// frame and the smoke passes the lens; out, the whole volume's blasts show.
const ROAM_DISTANCE: f32 = 0.72;
const ROAM_BREATH: (f32, f32) = (0.2, 63.0);
const ROAM_PITCH: (f32, f32) = (0.3, 0.3);
/// How much faster than the idle turn a roam goes round.
const ROAM_TURN: f32 = 1.3;

/// A drag across the whole target turns the orbit this far, in radians.
const DRAG_YAW: f32 = TAU * 0.6;
const DRAG_PITCH: f32 = FRAC_PI_2;

/// In front of a scene the eye never passes over a pole.
const PITCH_LIMIT: f32 = 1.25;

/// Seconds for a released drag to fall to about a third of itself.
const EASE: f32 = 1.1;

/// How much one line of scroll moves the eye in or out, as a share of its
/// distance, and how long the move takes to settle, to 1/e in seconds. rox
/// sends a wheel's notch on Wayland as 3 lines (gpui's `SCROLL_LINES`), so
/// a notch moves the eye about 9% and the whole range takes seven to nine
/// notches; at 0.08 a line it took three. Up on the first, a notch is a
/// bigger step; up on the second, the eye glides there instead of stepping.
const ZOOM_STEP: f32 = 0.03;
const ZOOM_EASE: f32 = 0.12;

/// How long the camera takes to glide from one scene's view to the next's,
/// in seconds, easing out of the old and into the new. Up, a change of
/// scene is a slow move across the volume; down, it's a cut.
const VIEW_GLIDE: f32 = 1.6;

/// As a backdrop, how much further back the eye sits, and how fast the idle
/// motion runs against a panel's. Back, the subject keeps to the middle with
/// room round it, which is all a backdrop is sure to show of a window of any
/// shape; slower, it moves less under text. At 1 each is a panel's.
const CALM_DISTANCE: f32 = 1.15;
const CALM_PACE: f32 = 0.5;

/// The widest a tall picture's vertical field of view opens, in radians.
/// Past this the perspective bends the scene at the top and bottom more
/// than the extra height is worth.
const TALL_FOV: f32 = 1.75;

/// A glide from where the last view had the camera to where the new one
/// does: the old eye, aim, up and field of view, and how far along it is,
/// 0..1.
#[derive(Clone, Copy, Debug)]
struct Passage {
    eye: Vec3,
    target: Vec3,
    up: Vec3,
    fov: f32,
    along: f32,
}

impl Passage {
    /// How much of the new view shows, eased in and out.
    fn share(&self) -> f32 {
        let t = self.along.clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    }
}

/// Where a drag started: the pointer, and the offset the orbit had then.
#[derive(Clone, Copy, Debug)]
struct Grab {
    pointer: Vec2,
    offset: Vec2,
}

pub struct Camera {
    pub eye: Vec3,
    pub target: Vec3,
    pub up: Vec3,
    /// Vertical field of view in a picture at least as wide as it's tall,
    /// in radians. A taller one widens it, see [`Camera::fov`].
    pub fov_y: f32,
    /// Width over height of the output.
    pub aspect: f32,
    view: View,
    /// The camera's own clock, in seconds.
    clock: f32,
    /// The idle turn so far, in radians.
    turn: f32,
    /// What the pointer has added to the yaw (x) and pitch (y).
    offset: Vec2,
    grab: Option<Grab>,
    /// The point a following camera is told to keep in frame.
    follow: Vec3,
    /// Where the view aims before any glide, eased after what it follows.
    aim: Vec3,
    /// The move from the last view, while one runs.
    passage: Option<Passage>,
    /// Whether the idle motion runs. Off, the eye holds where the motion
    /// had it and moves only for a drag or the point it follows.
    drift: bool,
    /// The eye's distance as a multiple of the view's own, and where scroll
    /// has sent it.
    zoom: f32,
    zoom_to: f32,
    /// Inside the volume: where the eye is, carried round the repeat, and
    /// how fast it glides.
    travel: Vec3,
    glide: f32,
    /// Whether it draws the backdrop: further back and slower.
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

    /// Moves the way this camera goes from the next update on. The eye
    /// glides there from where it is over [`VIEW_GLIDE`], or cuts there
    /// into or out of the inside of the field, and the orbit keeps its
    /// clock.
    pub fn set_view(&mut self, view: View) {
        // Into or out of the field the camera cuts: half a glide from
        // outside is spent with the eye outside the field, where it sees
        // nothing, and the other half flying through the old scene's gas.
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

    /// Lets the idle motion run, or holds it where it is. Either way the
    /// eye doesn't jump: the motion stops or starts again from here.
    pub fn set_drift(&mut self, on: bool) {
        self.drift = on;
    }

    /// Sits back further and moves slower, for the backdrop, or as a panel
    /// has it, from the next update on.
    pub fn set_calm(&mut self, on: bool) {
        self.calm = on;
    }

    /// The width over height of the picture, from the next update on.
    pub fn set_aspect(&mut self, aspect: f32) {
        if aspect.is_finite() && aspect > 0.0 {
            self.aspect = aspect;
        }
    }

    /// The point a following camera keeps in frame, in sides. Other views
    /// look at the centre whatever this says.
    pub fn follow(&mut self, point: Vec3) {
        self.follow = point;
    }

    /// Moves the orbit on by `dt` seconds and follows the pointer: while a
    /// camera button is held over the target the orbit turns with it, and a
    /// press that wanders off the target holds where it got to.
    pub fn update(&mut self, drive: &Drive, dt: f32) {
        if self.drift {
            let pace = if self.calm { CALM_PACE } else { 1.0 };
            self.clock += dt * pace;
            self.turn = (self.turn + IDLE_TURN * dt * pace) % TAU;
        }

        // Scroll sends the eye in or out, a click of a camera button with no
        // drag brings it back, and either way it glides there.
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

        // Inside, the eye glides on along its way through the repeat.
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
            View::Around => self.follow * AROUND_SHARE,
            View::Front => Vec3::Y * FRONT_AIM,
            View::Funnel => Vec3::Y * FUNNEL_AIM,
            _ => Vec3::ZERO,
        };
        self.aim += (aim - self.aim) * (1.0 - (-dt / FOLLOW_EASE).exp());

        // A glide runs on the real clock, so with drift off a change of
        // scene still moves the camera to the new scene's view.
        if let Some(passage) = &mut self.passage {
            passage.along += dt / VIEW_GLIDE;
            if passage.along >= 1.0 {
                self.passage = None;
            }
        }

        self.place();
    }

    /// The eye's place on the orbit from the idle motion and the drag. The
    /// up vector turns with the orbit, so a tumble over a pole doesn't
    /// flip the picture.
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
            View::Around => {
                let bob = 2.0 * BOB * (self.clock * BOB_RATE * 0.5 * TAU).sin();
                let pitch = (AROUND_PITCH + bob + self.offset.y).clamp(-PITCH_LIMIT, PITCH_LIMIT);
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
            View::Roam => {
                let swing = ROAM_PITCH.1 * (self.clock * TAU / 47.0).sin();
                let pitch = (ROAM_PITCH.0 + swing + self.offset.y).clamp(-PITCH_LIMIT, PITCH_LIMIT);
                (self.turn * ROAM_TURN + self.offset.x, pitch)
            }
            View::Orbit | View::Follow | View::Drift => {
                let bob = 2.0 * BOB * (self.clock * BOB_RATE * 0.5 * TAU).sin();
                let pitch = (ORBIT_PITCH + bob + self.offset.y).clamp(-PITCH_LIMIT, PITCH_LIMIT);
                (self.turn + self.offset.x, pitch)
            }
        };

        let turn = Quat::from_rotation_y(yaw) * Quat::from_rotation_x(-pitch);
        self.up = turn * Vec3::Y;

        // Inside, the eye is where it has glided to and looks ahead; scroll
        // changes how wide it sees, in `fov`.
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
            View::Around => AROUND_DISTANCE,
            View::Roam => {
                ROAM_DISTANCE * (1.0 + ROAM_BREATH.0 * (self.clock * TAU / ROAM_BREATH.1).sin())
            }
            View::Inside => 0.0,
        } * self.zoom
            * if self.calm { CALM_DISTANCE } else { 1.0 };
        self.target = self.aim;
        self.eye = self.target + turn * Vec3::new(0.0, 0.0, distance);
        self.blend();
    }

    /// The eye, aim and up the new view gives, carried from the last view's
    /// while a glide runs.
    fn blend(&mut self) {
        let Some(passage) = self.passage else {
            return;
        };
        let share = passage.share();
        self.eye = passage.eye.lerp(self.eye, share);
        self.target = passage.target.lerp(self.target, share);
        self.up = passage.up.lerp(self.up, share).normalize_or(self.up);
    }

    /// How far back the eye sits to keep `half` sides either side of what it
    /// looks at across the picture's width. A tall picture keeps a square
    /// one's width, see [`Camera::fov`], so it steps back as far as that.
    fn fit(&self, half: f32) -> f32 {
        let across = (self.fov() * 0.5).tan() * self.aspect.min(16.0 / 9.0);
        half / across.max(1e-3)
    }

    /// How far back the eye sits to keep `half` sides above and below what
    /// it looks at.
    fn fit_height(&self, half: f32) -> f32 {
        half / (self.fov() * 0.5).tan().max(1e-3)
    }

    /// The vertical field of view the picture is drawn with. In a picture
    /// taller than it's wide it opens up, so the width still takes in what
    /// a square picture's does and a tall pane doesn't crop the scene to a
    /// sliver of its middle.
    pub fn fov(&self) -> f32 {
        // Inside, scroll narrows or widens the view.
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

    /// Whether the eye is inside a volume that repeats round it.
    pub fn inside(&self) -> bool {
        self.view == View::Inside
    }

    pub fn view_projection(&self) -> Mat4 {
        let view = view::look_at_mat4(self.eye, self.target, self.up);
        // NDC y up and z from 0 to 1, as the march unprojects it.
        let projection = proj::directx::perspective(self.fov(), self.aspect, 0.01, 10.0);
        projection * view
    }

    /// The eye's distance as a multiple of its view's own, after scroll.
    pub fn zoom(&self) -> f32 {
        self.zoom
    }

    /// The unit direction of the ray from the eye through `point` on the
    /// picture, 0..1 from its top-left, as rox sends the pointer: it's
    /// mapped back through any fit and tilt, so it lands on the picture as
    /// drawn.
    pub fn ray(&self, point: [f32; 2]) -> Vec3 {
        let ndc = Vec2::new(point[0] * 2.0 - 1.0, 1.0 - point[1] * 2.0);
        let near = self.view_projection().inverse() * Vec4::new(ndc.x, ndc.y, 0.0, 1.0);
        let forward = (self.target - self.eye).normalize_or(Vec3::NEG_Z);
        if near.w.abs() < 1e-12 {
            return forward;
        }
        (near.truncate() / near.w - self.eye).normalize_or(forward)
    }

    /// Where the ray through `point` meets the plane through what the camera
    /// looks at, square to its line of sight, held inside the volume: the
    /// place in the scene the pointer is over.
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

    /// How tall the picture is at what the camera looks at, in sides.
    pub fn span(&self) -> f32 {
        2.0 * (self.fov() * 0.5).tan() * (self.target - self.eye).length()
    }
}

/// How far from the centre a place the pointer is over may be, in sides
/// along each axis: inside the fade, where there's gas to touch.
pub const PLACE_LIMIT: f32 = 0.42;

/// `p` brought back into the volume, where it repeats.
fn repeat(p: Vec3) -> Vec3 {
    (p + 0.5).rem_euclid(Vec3::ONE) - 0.5
}

impl View {
    /// How near and how far scroll may take the eye, as multiples of the
    /// view's own distance. In, the jets' hole fills a third of the frame and
    /// the head fills its middle; out, the whole volume and a margin show.
    /// The fitted views keep the row and the whirlpool from leaving the
    /// frame's edges when out.
    fn zoom_range(self) -> (f32, f32) {
        match self {
            View::Tumble | View::Orbit => (0.45, 1.6),
            View::Front | View::Funnel => (0.55, 1.4),
            View::Follow => (0.5, 1.5),
            View::Drift => (0.5, 1.4),
            View::Wide => (0.5, 1.6),
            View::Near => (0.5, 1.5),
            View::Around => (0.5, 1.6),
            View::Roam => (0.45, 1.5),
            // As a multiple of the field of view: in, a telephoto down the
            // field; out, a wide sweep of it.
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

        // Half as wide as tall: the width sees what a square's does.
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

        // Half a minute of the idle turn is a quarter orbit.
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

        // Press in the middle and drag a quarter of the way right and a
        // little down over half a second.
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

        // A press that leaves the target holds the drag.
        dragged.update(
            &Drive {
                orbit: true,
                ..Drive::default()
            },
            DT,
        );
        idle.update(&Drive::default(), DT);
        assert!(dragged.eye.distance(idle.eye) > 0.5);

        // Released, it heads back, and five seconds on it's with the idle
        // turn again.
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

        // Lifted and pressed again elsewhere in the same frame's worth: no
        // jump, the new grab starts at the offset it had.
        camera.update(&Drive::default(), DT);
        let eased = camera.offset;
        camera.update(&held(0.9, 0.1), DT);
        assert!((camera.offset - eased).length() < 1e-6);
        assert!(eased.length() < offset.length());
    }
}
