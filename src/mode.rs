//! The scenes Ember can draw. A mode is where its jets sit and which way
//! they point, whether the sphere is there, how much the gas swirls, and how
//! the camera moves. The simulation and the draw are the same for every
//! mode: each only reads what its mode says here.
//!
//! Each jet also has a place along the spectrum, 0 the bottom and 1 the
//! top, which sets the band it answers (through [`crate::drive::Drive::energy`])
//! and the colour it takes from the look.

use std::f32::consts::TAU;

use glam::Vec3;

/// At most this many jets, the size of the uniforms' arrays.
pub const MAX_JETS: usize = 12;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    /// Jets out of a dark sphere in every direction, a spectrum around it.
    #[default]
    Jets,
    /// A curved row of jets along the bottom, low to high, each throwing
    /// its band's smoke upward. No sphere.
    Row,
}

/// Where a jet leaves from and which way it points, in units of the cube's
/// side from its centre, and its place along the spectrum.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub origin: Vec3,
    pub direction: Vec3,
    pub at: f32,
}

/// How the camera moves in a mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    /// A slow tumble round the centre: with no up, any side will do.
    Tumble,
    /// In front, swaying a little, so the row's left to right reads as low
    /// to high.
    Front,
}

impl Mode {
    pub const ALL: [Mode; 2] = [Mode::Jets, Mode::Row];

    pub fn name(self) -> &'static str {
        match self {
            Mode::Jets => "jets",
            Mode::Row => "row",
        }
    }

    pub fn from_name(name: &str) -> Option<Mode> {
        Mode::ALL.into_iter().find(|m| m.name() == name)
    }

    /// The mode `EMBER_MODE` names, or the jets. A name Ember doesn't know
    /// is said in the log and the jets drawn.
    pub fn from_env() -> Mode {
        match std::env::var("EMBER_MODE") {
            Ok(name) => Mode::from_name(name.trim()).unwrap_or_else(|| {
                log::info!("EMBER_MODE={name} isn't a mode, drawing the jets");
                Mode::Jets
            }),
            Err(_) => Mode::Jets,
        }
    }

    /// How many jets the mode throws.
    pub fn jets(self) -> usize {
        match self {
            // Three to a band: enough that the bands read as sides of the
            // sphere, few enough that each jet has room to curl.
            Mode::Jets => 9,
            Mode::Row => 12,
        }
    }

    /// The sphere's radius as a share of the cube's side, 0 for none.
    pub fn sphere(self, radius: f32) -> f32 {
        match self {
            Mode::Jets => radius,
            Mode::Row => 0.0,
        }
    }

    /// The swirl's share in this mode. The row's smoke is meant to stand in
    /// columns, so it has none.
    pub fn swirl(self) -> f32 {
        match self {
            Mode::Jets => 1.0,
            Mode::Row => 0.0,
        }
    }

    /// The norm everything fades out by towards the cube's faces: 2 is a
    /// sphere round the jets; the row's is a box with rounded corners, so
    /// its columns end along the top instead of on a disc's edge.
    pub fn fade_power(self) -> f32 {
        match self {
            Mode::Jets => 2.0,
            Mode::Row => 8.0,
        }
    }

    pub fn view(self) -> View {
        match self {
            Mode::Jets => View::Tumble,
            Mode::Row => View::Front,
        }
    }

    /// Each jet's place, `turn` radians round and `clock` seconds in, for a
    /// sphere of `radius` sides.
    pub fn places(self, turn: f32, clock: f32, radius: f32) -> Vec<Place> {
        let count = self.jets();
        (0..count)
            .map(|i| {
                let f = i as f32;
                let at = (f + 0.5) / count as f32;
                match self {
                    Mode::Jets => jet_place(f, at, turn, clock, radius),
                    Mode::Row => row_place(f, at, clock),
                }
            })
            .collect()
    }
}

/// Along a spiral from pole to pole in order of the spectrum, the bass at
/// one end and the highs at the other, winding a turn and a third so each
/// jet's neighbours on the spectrum are its neighbours on the sphere. It
/// covers the whole sphere: the jets pump gas out, and the air that comes
/// back in to replace it has to come through the gaps between them, not
/// down a bare pole as a clear column. Each sways on its own slow clock.
fn jet_place(f: f32, at: f32, turn: f32, clock: f32, radius: f32) -> Place {
    let around = TAU * 1.35 * at + turn + 0.12 * (clock * 0.19 + f * 1.7).sin();
    let height = 0.86 - 1.72 * at + 0.08 * (clock * 0.23 + f * 2.3).sin();
    let height = height.clamp(-0.97, 0.97);
    let ring = (1.0 - height * height).sqrt();
    let direction = Vec3::new(ring * around.cos(), height, ring * around.sin());

    Place {
        origin: direction * radius,
        direction,
        at,
    }
}

/// Along the lower half of a circle, low on the left, well inside the fade
/// so the roots show whole: each jet points up, leaning a little out from
/// the middle so the columns fan.
fn row_place(f: f32, at: f32, clock: f32) -> Place {
    let angle = std::f32::consts::PI * (1.15 + 0.7 * at);
    let origin = Vec3::new(
        0.3 * angle.cos(),
        0.24 * angle.sin(),
        0.05 * (f * 1.9).sin(),
    );
    let lean = 0.25 * origin.x + 0.05 * (clock * 0.4 + f * 1.3).sin();
    let direction = Vec3::new(lean, 1.0, 0.0).normalize();

    Place {
        origin,
        direction,
        at,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_jet_starts_inside_the_fade() {
        for mode in Mode::ALL {
            let places = mode.places(1.3, 40.0, 0.12);
            assert_eq!(places.len(), mode.jets());
            assert!(places.len() <= MAX_JETS);
            for place in places {
                // The draw's fade starts at 0.37: a root past it would show cut.
                assert!(place.origin.length() < 0.37, "{mode:?} {place:?}");
                assert!((place.direction.length() - 1.0).abs() < 1e-4);
                assert!((0.0..=1.0).contains(&place.at));
            }
        }
    }

    #[test]
    fn names_go_both_ways() {
        for mode in Mode::ALL {
            assert_eq!(Mode::from_name(mode.name()), Some(mode));
        }
        assert_eq!(Mode::from_name("bars"), None);
    }
}
