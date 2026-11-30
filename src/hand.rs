use glam::Vec3;

use crate::camera::Camera;
use crate::drive::Drive;

const REACH: f32 = 0.05;

const DEPTH: f32 = 0.14;

const BURST: f32 = 36.0;
const BURST_TIME: f32 = 0.12;

const PUFF_TIME: f32 = 0.1;

const STIR_SPEED: f32 = 0.9;
const STIR_GRIP: f32 = 8.0;

const STIR_EASE: f32 = 0.05;

const EDDY: f32 = 0.06;
const HOVER_IN: f32 = 0.25;
const HOVER_OUT: f32 = 0.6;

const POKE_SPARKS: f32 = 140.0;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Touch {
    pub point: Vec3,
    pub sight: Vec3,
    pub reach: f32,
    pub depth: f32,
    pub burst: f32,
    pub puff: f32,
    pub eddy: f32,
    pub stir: Vec3,
    pub grip: f32,
    pub sparks: f32,
    pub screen: [f32; 2],
    pub hover: f32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Hand {
    hover: f32,
    burst: f32,
    puff: f32,
    stir: Vec3,
    dragged: Option<Vec3>,
    point: Vec3,
    sight: Vec3,
    screen: [f32; 2],
    reach: f32,
}

impl Hand {
    pub fn update(&mut self, drive: &Drive, camera: &Camera, dt: f32) -> Touch {
        let dt = if dt.is_finite() {
            dt.clamp(0.0, 0.1)
        } else {
            0.0
        };
        let ease = |tau: f32| 1.0 - (-dt / tau).exp();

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

        let poked = drive.poke.is_some() && pointer.is_some();
        self.burst *= (-dt / BURST_TIME).exp();
        self.puff *= (-dt / PUFF_TIME).exp();
        if poked {
            self.burst = 1.0;
            self.puff = 1.0;
        }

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

        let flick = hand.update(
            &Drive {
                stir: true,
                ..over(1.0, 0.0)
            },
            &camera,
            DT,
        );
        assert!(flick.stir.length() <= STIR_SPEED + 1e-4);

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
