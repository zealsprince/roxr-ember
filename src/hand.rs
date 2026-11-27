//! The pointer's hand in the gas. rox sends the pointer only while it's over
//! the picture, and never to a backdrop, so nothing here is something a scene
//! leans on: with no pointer the hand is still and the scene is as it was.
//!
//! A hovering pointer turns a slow eddy in the gas under it and lights the
//! particles near it a little, so the scene shows it sees the pointer before
//! anything is pressed. A left click bursts the gas apart round the point and
//! throws a puff of glow and a spray of sparks there in the colour of the
//! nearest band. A held left drag pulls the gas along the pointer's path.
//!
//! A point on the picture becomes a line through the volume: the ray from
//! the eye through it. The hand reaches round that whole line, fading out
//! along it either side of where it meets the plane the camera looks at, so
//! it touches what the eye sees under the pointer at any depth near the
//! scene, and nothing needs to be read back from the GPU to find it.

use glam::Vec3;

use crate::camera::Camera;
use crate::drive::Drive;

/// How far round the line of sight the hand reaches, as a share of the
/// picture's height at the scene. Up, a click clears a wide hole and a drag
/// sweeps a broad swathe; down, a fingertip.
const REACH: f32 = 0.05;

/// How far along the line of sight either side of the scene's plane the
/// hand reaches, in sides. Up, a click shoves the jets in front of and behind
/// the point as well; down, only what's at the scene's own depth.
const DEPTH: f32 = 0.14;

/// How hard a click bursts the gas apart at its start, as divergence a
/// second, and how long the burst takes to die, to 1/e in seconds. A flare
/// at full throws the gas out of a root at 30. Up, a click blasts a clearing;
/// down, it nudges.
const BURST: f32 = 36.0;
const BURST_TIME: f32 = 0.12;

/// How long a click's puff of glow takes to fade, to 1/e in seconds. Up, the
/// glow hangs where the click landed; down, a flash.
const PUFF_TIME: f32 = 0.1;

/// The fastest a drag stirs the gas, in sides a second, and how fast the gas
/// under the pointer takes up the drag's speed, a rate a second. Up on the
/// first, a flick flings the gas across the frame; up on the second, the gas
/// sticks to the pointer.
const STIR_SPEED: f32 = 0.9;
const STIR_GRIP: f32 = 8.0;

/// How long the drag's speed takes to follow the pointer, to 1/e in seconds,
/// so the pointer's 8 ms moves stir smoothly.
const STIR_EASE: f32 = 0.05;

/// How fast the eddy under a hovering pointer turns, in sides a second, and
/// how long the hover takes to come in and to go, to 1/e in seconds. Up on the
/// first, the gas wheels round the pointer; zero, a hover does nothing to it.
const EDDY: f32 = 0.06;
const HOVER_IN: f32 = 0.25;
const HOVER_OUT: f32 = 0.6;

/// How many sparks a click throws at the middle of Sparks.
const POKE_SPARKS: f32 = 140.0;

/// What the hand does this step, in sides and sides a second, for the
/// simulation and the draw.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Touch {
    /// The place under the pointer on the scene's plane, and the unit line
    /// of sight through it.
    pub point: Vec3,
    pub sight: Vec3,
    /// How far round the line and along it the hand reaches, 0 for no hand.
    pub reach: f32,
    pub depth: f32,
    /// How hard the gas bursts apart, as divergence a second.
    pub burst: f32,
    /// A click's puff of glow, 0..1.
    pub puff: f32,
    /// How fast the eddy under the pointer turns.
    pub eddy: f32,
    /// The velocity a drag stirs the gas towards, and how fast it takes it
    /// up, a rate a second.
    pub stir: Vec3,
    pub grip: f32,
    /// How many sparks a click throws this step, at the middle of Sparks.
    pub sparks: f32,
    /// Where the pointer is on the picture, 0..1 from its top-left, and how
    /// far in the hover is, 0..1, for the draw's glow round it.
    pub screen: [f32; 2],
    pub hover: f32,
}

/// The hand's state from one step to the next.
#[derive(Clone, Copy, Debug, Default)]
pub struct Hand {
    hover: f32,
    burst: f32,
    puff: f32,
    stir: Vec3,
    /// Where the pointer was on the scene's plane last step while the left
    /// button was held.
    dragged: Option<Vec3>,
    /// The last place the pointer was, kept while the hover fades out.
    point: Vec3,
    sight: Vec3,
    screen: [f32; 2],
    reach: f32,
}

impl Hand {
    /// Moves the hand on by `dt` seconds from the pointer in `drive`, seen
    /// through `camera`.
    pub fn update(&mut self, drive: &Drive, camera: &Camera, dt: f32) -> Touch {
        let dt = if dt.is_finite() {
            dt.clamp(0.0, 0.1)
        } else {
            0.0
        };
        let ease = |tau: f32| 1.0 - (-dt / tau).exp();

        // Where the pointer is in the scene, while it's over the picture.
        let pointer = drive
            .pointer
            .filter(|[x, y]| x.is_finite() && y.is_finite())
            .map(|[x, y]| [x.clamp(0.0, 1.0), y.clamp(0.0, 1.0)]);
        if let Some(at) = pointer {
            let point = camera.point_at(at);
            if point.is_finite() {
                self.point = point;
                self.sight = camera.ray(at);
                self.screen = at;
                self.reach = REACH * camera.span();
            }
        }

        let over = if pointer.is_some() { 1.0 } else { 0.0 };
        let tau = if over > self.hover {
            HOVER_IN
        } else {
            HOVER_OUT
        };
        self.hover += (over - self.hover) * ease(tau);

        // A click: the burst and the puff start again at full.
        let poked = drive.poke.is_some() && pointer.is_some();
        self.burst *= (-dt / BURST_TIME).exp();
        self.puff *= (-dt / PUFF_TIME).exp();
        if poked {
            self.burst = 1.0;
            self.puff = 1.0;
        }

        // A held drag stirs at the pointer's own speed across the plane,
        // capped, and the stir dies away once the button's up.
        let held = drive.stir && pointer.is_some();
        let mut wanted = Vec3::ZERO;
        if held {
            if let Some(was) = self.dragged
                && dt > 0.0
            {
                wanted = ((self.point - was) / dt).clamp_length_max(STIR_SPEED);
            }
            self.dragged = Some(self.point);
        } else {
            self.dragged = None;
        }
        self.stir += (wanted - self.stir) * ease(STIR_EASE);

        let alive = self.hover > 1e-3 || self.burst > 1e-3 || self.stir.length() > 1e-4;
        if !alive || !self.sight.is_finite() || self.sight.length() < 0.5 {
            return Touch::default();
        }

        Touch {
            point: self.point,
            sight: self.sight,
            reach: self.reach,
            depth: DEPTH,
            burst: BURST * self.burst,
            puff: self.puff,
            eddy: EDDY * self.hover,
            stir: self.stir,
            grip: if held || self.stir.length() > 1e-3 {
                STIR_GRIP
            } else {
                0.0
            },
            sparks: if poked { POKE_SPARKS } else { 0.0 },
            screen: self.screen,
            hover: self.hover,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mode::Mode;

    const DT: f32 = 1.0 / 60.0;

    fn over(x: f32, y: f32) -> Drive {
        Drive {
            pointer: Some([x, y]),
            ..Drive::default()
        }
    }

    #[test]
    fn no_pointer_is_no_hand() {
        let camera = Camera::new(16.0 / 9.0);
        let mut hand = Hand::default();
        for _ in 0..60 {
            assert_eq!(
                hand.update(&Drive::default(), &camera, DT),
                Touch::default()
            );
        }
    }

    #[test]
    fn the_middle_of_the_picture_is_what_the_camera_looks_at() {
        for mode in Mode::ALL {
            let camera = Camera::with_view(16.0 / 9.0, mode.view());
            let at = camera.point_at([0.5, 0.5]);
            assert!(at.distance(camera.target) < 1e-4, "{mode:?}: {at}");

            // Right of the middle is right on the screen, and up is up.
            let forward = (camera.target - camera.eye).normalize();
            let right = forward.cross(camera.up).normalize();
            assert!(
                (camera.point_at([0.8, 0.5]) - at).dot(right) > 0.05,
                "{mode:?}"
            );
            assert!(
                (camera.point_at([0.5, 0.2]) - at).dot(camera.up) > 0.05,
                "{mode:?}"
            );
        }
    }

    #[test]
    fn every_point_lands_inside_the_volume() {
        let mut camera = Camera::new(0.3);
        for step in 0..200 {
            camera.update(
                &Drive {
                    scroll: if step % 2 == 0 { 6.0 } else { -6.0 },
                    ..Drive::default()
                },
                DT,
            );
            for (x, y) in [(0.0, 0.0), (1.0, 1.0), (0.0, 1.0), (0.5, 0.0), (1.0, 0.5)] {
                let at = camera.point_at([x, y]);
                assert!(at.is_finite());
                assert!(
                    at.abs().max_element() <= crate::camera::PLACE_LIMIT + 1e-6,
                    "{at}"
                );
            }
        }
    }

    #[test]
    fn a_click_bursts_once_and_dies() {
        let camera = Camera::new(16.0 / 9.0);
        let mut hand = Hand::default();
        let click = Drive {
            poke: Some([0.4, 0.5]),
            stir: true,
            ..over(0.4, 0.5)
        };
        let first = hand.update(&click, &camera, DT);
        assert!(first.burst > 0.9 * BURST && first.sparks > 0.0 && first.puff > 0.9);

        let mut last = first.burst;
        for _ in 0..30 {
            let now = hand.update(&over(0.4, 0.5), &camera, DT);
            assert_eq!(now.sparks, 0.0);
            assert!(now.burst < last);
            last = now.burst;
        }
        assert!(last < 0.02 * BURST, "{last}");
    }

    #[test]
    fn a_drag_stirs_along_its_path_and_no_faster_than_the_cap() {
        let camera = Camera::new(16.0 / 9.0);
        let mut hand = Hand::default();
        let forward = (camera.target - camera.eye).normalize();
        let right = forward.cross(camera.up).normalize();

        // A slow drag to the right.
        let mut touch = Touch::default();
        for i in 0..30 {
            let x = 0.3 + 0.004 * i as f32;
            touch = hand.update(
                &Drive {
                    stir: true,
                    ..over(x, 0.5)
                },
                &camera,
                DT,
            );
        }
        assert!(touch.stir.dot(right) > 0.01, "{:?}", touch.stir);
        assert!(touch.grip > 0.0);

        // A flick across the whole picture in one step is held to the cap.
        let flick = hand.update(
            &Drive {
                stir: true,
                ..over(1.0, 0.0)
            },
            &camera,
            DT,
        );
        assert!(flick.stir.length() <= STIR_SPEED + 1e-4);

        // Let go, the stir fades.
        for _ in 0..60 {
            touch = hand.update(&over(1.0, 0.0), &camera, DT);
        }
        assert!(touch.stir.length() < 1e-3);
    }

    #[test]
    fn hovering_comes_in_and_a_leave_lets_it_go() {
        let camera = Camera::new(1.0);
        let mut hand = Hand::default();
        let mut touch = Touch::default();
        for _ in 0..60 {
            touch = hand.update(&over(0.5, 0.5), &camera, DT);
        }
        assert!(touch.hover > 0.95 && touch.eddy > 0.9 * EDDY);
        assert_eq!(touch.burst, 0.0);

        for _ in 0..300 {
            touch = hand.update(&Drive::default(), &camera, DT);
        }
        assert_eq!(touch, Touch::default());
    }

    #[test]
    fn nothing_the_pointer_says_makes_the_hand_not_finite() {
        let camera = Camera::new(16.0 / 9.0);
        let mut hand = Hand::default();
        let odd = [f32::NAN, f32::INFINITY, -1e30, 1e30, 0.0, 1.0];
        for (i, &x) in odd.iter().enumerate() {
            for &y in &odd {
                for dt in [0.0, 1e-9, DT, 10.0, f32::NAN] {
                    let touch = hand.update(
                        &Drive {
                            pointer: Some([x, y]),
                            poke: Some([x, y]),
                            stir: i % 2 == 0,
                            ..Drive::default()
                        },
                        &camera,
                        dt,
                    );
                    let numbers = [
                        touch.burst,
                        touch.puff,
                        touch.eddy,
                        touch.reach,
                        touch.depth,
                        touch.grip,
                        touch.hover,
                    ];
                    assert!(
                        numbers.iter().all(|n| n.is_finite() && *n >= 0.0),
                        "{touch:?}"
                    );
                    assert!(
                        touch.point.is_finite()
                            && touch.stir.is_finite()
                            && touch.sight.is_finite()
                    );
                    assert!(touch.stir.length() <= STIR_SPEED + 1e-4);
                    assert!(touch.burst <= BURST);
                }
            }
        }
    }
}
