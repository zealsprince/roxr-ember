//! The scenes Ember can draw. A mode here is the scene's layout: where its
//! jets sit and which way they point, whether there's a sphere, how the
//! swirl's axis moves and how the camera does. What the gas does in it is
//! its tuning (`sim.rs`), how it's drawn its style (`render.rs`), and its own
//! colours its spectrum (`theme.rs`). The passes are the same for every
//! mode: each reads what its mode says, so a mode can change between two
//! steps with no pipeline rebuilt.
//!
//! Each jet also has a place along the spectrum, 0 the bottom and 1 the
//! top, which sets the band it answers (through [`crate::drive::Drive::energy`])
//! and the colour it takes from the look. A mode hears the spectrum in
//! [`Mode::jets`] slices, and may throw more jets than that: the rings throw
//! two a slice, one on each side of the orb, and the circuit two heads a
//! slice and their branches.
//!
//! The loom, the circuit and the fibres move on rules of their own
//! (`loom.rs`, `circuit.rs`, `fibres.rs`), which the sim steps and hands here
//! as the moment's tips.

use std::f32::consts::{PI, TAU};

use glam::Vec3;

/// At most this many slices of the spectrum a mode hears, the size of the
/// drive's arrays.
pub const MAX_JETS: usize = 12;

/// At most this many jets a mode throws, the size of the uniforms' arrays
/// (`64` in the shaders). The circuit's heads and branches fill it.
pub const MAX_EMITTERS: usize = 64;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    /// Jets out of a dark sphere in every direction, a spectrum around it.
    #[default]
    Jets,
    /// A curved row of jets along the bottom, low to high, each throwing
    /// its band's smoke upward. No sphere.
    Row,
    /// The row bent into a ring round a whirlpool: each band thrown round
    /// the rim and in, wound into a spiral and swallowed down a funnel
    /// under the middle.
    Vortex,
    /// Six heads, a band each, drawing long cords through still air on
    /// paths of their own, climbing on high notes and diving on low ones.
    Ribbons,
    /// The same orb wound in rings, one a band in its own colour with dark
    /// between: the gas is held to the orb's spin and each band to its
    /// latitude, so the ribbons wind round instead of whipping off.
    Rings,
    /// One bright head on a slow path through the volume, its strands
    /// trailing behind it.
    Head,
    /// A flat loom of twelve parallel strands, a band each side by side,
    /// folding through sharp angles as one body, seen from round it.
    Loom,
    /// Many heads laying thin straight traces that turn in fixed steps, a
    /// field of them seen from inside as the eye glides through.
    Circuit,
    /// Fine fibres bursting out of points on hits and drifting, combed by a
    /// slow flow, seen from close in.
    Fibres,
    /// Lit, opaque plumes that billow and fold like ink in water.
    Ink,
    /// Explosions at random points in the volume, set off by hits: each a
    /// shell of pressure that shoves the gas round it, a cluster of jets
    /// burning out from its centre and the smoke they leave.
    Blasts,
}

/// Where a jet leaves from and which way it points, in units of the cube's
/// side from its centre, and its place along the spectrum.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub origin: Vec3,
    pub direction: Vec3,
    pub at: f32,
}

/// What the places hang on this step: the jets' turn round the scene, the
/// clock, the sphere, the swirl's axis, and the head's place and heading.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Moment {
    /// Radians the jets have turned, from the clock and the music's phase.
    pub turn: f32,
    /// Seconds on Ember's own clock, wrapped at an hour.
    pub clock: f32,
    /// The sphere's radius in sides, 0 for none.
    pub radius: f32,
    /// The unit axis the swirl turns round.
    pub axis: Vec3,
    /// The head's place in sides and its unit heading, for the head mode.
    pub head: Vec3,
    pub heading: Vec3,
    /// The ribbons' heads, the same.
    pub strands: [Vec3; RIBBONS],
    pub strand_headings: [Vec3; RIBBONS],
    /// The loom's strands, the circuit's heads or the fibres' bursts: where
    /// each jet is, which way it points and its place along the spectrum.
    pub tips: [Vec3; MAX_EMITTERS],
    pub tip_headings: [Vec3; MAX_EMITTERS],
    pub tip_at: [f32; MAX_EMITTERS],
}

/// How many heads draw the ribbons, a band of the spectrum each.
pub const RIBBONS: usize = 6;

impl Default for Moment {
    fn default() -> Moment {
        Moment {
            turn: 0.0,
            clock: 0.0,
            radius: 0.0,
            axis: Vec3::Y,
            head: Vec3::ZERO,
            heading: Vec3::X,
            strands: [Vec3::ZERO; RIBBONS],
            strand_headings: [Vec3::X; RIBBONS],
            tips: [Vec3::ZERO; MAX_EMITTERS],
            tip_headings: [Vec3::X; MAX_EMITTERS],
            tip_at: std::array::from_fn(|i| ((i % MAX_JETS) as f32 + 0.5) / MAX_JETS as f32),
        }
    }
}

/// How the camera moves in a mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    /// A slow tumble round the centre: with no up, any side will do.
    Tumble,
    /// In front, swaying a little, so the row's left to right reads as low
    /// to high.
    Front,
    /// A slow orbit round the centre a little above the equator, so an axis
    /// near the vertical stays near it on screen.
    Orbit,
    /// A slow orbit from further out, a little above, so a cloud of plumes
    /// fits whole with ground round it.
    Drift,
    /// Round a point that follows the head, so the head and its trail stay
    /// in frame.
    Follow,
    /// A slow orbit low over the middle, close enough that cords roaming
    /// the volume fill the frame, so a climb reads as up.
    Wide,
    /// Above a whirlpool looking down into it at a slant, not turning, so
    /// the bass keeps its place on the rim; closer in a wide picture so the
    /// rim fills the width, and steeper in a tall one so it fills the
    /// height.
    Funnel,
    /// From inside the volume, gliding forward through it and looking a
    /// little down, the field round the eye repeating so the glide never
    /// meets an edge.
    Inside,
    /// A slow orbit close in and low, so a field filling the volume runs
    /// off every edge of the frame.
    Near,
    /// Round a point that follows a compact body, close enough that it
    /// fills the middle of the frame with dark round it.
    Around,
    /// A slow drift round the middle that breathes in and out, now among
    /// the blasts and now back far enough to take in the volume.
    Roam,
}

/// The orb's radius in the rings, in sides: bigger than the jets' dark
/// sphere, so it reads as the body the rings wind round.
const ORB_RADIUS: f32 = 0.1;

/// How far behind its head a cord leaves, in sides, so the head reads as
/// the cord's bright tip.
pub const RIBBON_ROOT: f32 = 0.006;

/// How far a flare tips a cord off straight back, in radians. Up, a kick
/// whips every cord out sideways in a flick; down, it only brightens them.
const RIBBON_FLICK: f32 = 0.6;

/// How far either side of the middle the row's bars stand, in sides, how
/// far the middle stands nearer the eye than the ends, and the floor they
/// stand on, below the centre. Up on the first, the row spans more of the
/// frame; the draw's boxy fade starts at 0.37.
pub const ROW_HALF: f32 = 0.31;
const ROW_BOW: f32 = 0.06;
pub const ROW_FLOOR: f32 = -0.27;

/// How high a silent band's bar stands, and how much higher its band at
/// full raises it, in sides. Its jet leaves from its top. Up on the second,
/// a loud band's bar climbs halfway up the frame before its smoke.
const ROW_ROOT: f32 = 0.02;
pub const ROW_BAR: f32 = 0.22;

/// How many lit segments a band at full climbs its bar. Up, a finer meter
/// whose rungs blur together in the smoke; down, a few tall blocks.
pub const ROW_SEGMENTS: f32 = 9.0;

/// The rim the vortex's bands sit round, in sides from its axis, and how
/// far above the middle. Up on the rim, the bands sit wider round the
/// frame; the fade starts at 0.37.
const VORTEX_RIM: f32 = 0.33;
const VORTEX_HEIGHT: f32 = 0.03;

/// Where round the rim the bass sits, in radians from the camera's right
/// towards the back, and how much of the circle the twelve bands take. The
/// bass sits at the back left and the bands run down the left, across the
/// front and up the right, so the spectrum reads left to right as the row
/// does, and the gap left over is at the back between the highs and the
/// bass.
const VORTEX_START: f32 = 2.0;
const VORTEX_SPAN: f32 = 5.6;

/// How far in from the rim's tangent a band is thrown, in radians. Up,
/// the arms dive straight for the middle; down, they run round the rim.
const VORTEX_IN: f32 = 0.55;

/// How far a quiet band's arm leans in again, and how much a loud one
/// takes back, in radians: a loud band runs further round the rim before
/// it winds in, so it draws a longer arm.
const VORTEX_LEAN: f32 = 0.25;

/// How far from the orb's equator the bass ring's jets leave and how far
/// the highest's do, in radians of latitude. Up, the rings spread towards
/// the poles; down, they crowd the equator into one band. The top bands' jets
/// leave along a straight tangent, which carries them back towards the
/// equator, so the highest winds at about 50 degrees, not the 72 here.
const RING_LATITUDE: (f32, f32) = (0.14, 1.25);

/// How far a quiet ribbon's jet leans off the orb's surface, and how much
/// of that its band at full takes back, in radians. The orb's spin outruns
/// the jets at its skin, so this shows at the roots, where up, the ribbons
/// leave the skin at a steeper angle. What peels a quiet ribbon off is
/// [`RING_LIFT`].
const RING_LEAN: f32 = 0.25;
const RING_HUG: f32 = 0.2;

/// How far off the orb's skin a silent ribbon's root sits, in sides; a
/// band's loudness brings it down to the skin as its square. The orb holds
/// the gas near its skin and lets go further out, so up, quiet ribbons peel
/// off at once and only the loud ones wind; zero, every ribbon winds alike.
const RING_LIFT: f32 = 0.05;

/// How far a flare tips a ribbon off the orb, in radians at a full flare,
/// for the bass ribbons at the equator; the higher a ribbon sits on the
/// spectrum the less of it it takes, so a hat doesn't spout the polar ones
/// straight up and down. Up, a kick spouts the bass ribbons off the orb,
/// and the one on the near side hangs below the orb in the picture as a
/// tail; down, a kick only brightens them. The ring a kick throws off the
/// equator is the gas's own, `ring_speed` in the tuning.
const RING_THROW: f32 = 0.5;

/// How wide the head's strands open round its trail, at the bottom of the
/// spectrum and at the top, in radians from straight back. Up, the trail
/// splays into a fan; down, it's one thick tail.
const HEAD_CONE: (f32, f32) = (0.22, 0.75);

/// How fast the head's strands spin round its heading, radians a second.
/// Up, the trail twists into a corkscrew; zero, each strand stays on its
/// side of the trail.
const HEAD_SPIN: f32 = 0.9;

/// How far a full flare opens the head's strands, in radians. Up, a kick
/// bursts the head outward like a firework; down, it only brightens.
const HEAD_BURST: f32 = 0.7;

/// How far ahead of the head's centre its jets leave, in sides, so their
/// roots sit on the core's skin instead of all in one point.
const HEAD_ROOT: f32 = 0.012;

/// Where the ink's plumes enter, in sides from the centre: well out, so
/// each has room to roll before it meets the others.
const INK_REACH: f32 = 0.33;

/// How far each plume is aimed past the centre, in radians off straight
/// in, the upper ring one way round and the lower the other. Up, the two
/// rings shear past each other and the plumes roll in the gap between;
/// down, they meet in the middle and squeeze out along the axis as a
/// column.
const INK_SKEW: f32 = 1.1;

impl Mode {
    /// In the order the Scene setting offers them: the bodies, the lines
    /// and the fields, the ink, which lies on the theme's own ground, then
    /// the blasts.
    pub const ALL: [Mode; 11] = [
        Mode::Jets,
        Mode::Row,
        Mode::Vortex,
        Mode::Rings,
        Mode::Head,
        Mode::Ribbons,
        Mode::Loom,
        Mode::Circuit,
        Mode::Fibres,
        Mode::Ink,
        Mode::Blasts,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Mode::Jets => "jets",
            Mode::Row => "row",
            Mode::Vortex => "vortex",
            Mode::Ribbons => "ribbons",
            Mode::Rings => "rings",
            Mode::Head => "head",
            Mode::Loom => "loom",
            Mode::Circuit => "circuit",
            Mode::Fibres => "fibres",
            Mode::Ink => "ink",
            Mode::Blasts => "blasts",
        }
    }

    pub fn from_name(name: &str) -> Option<Mode> {
        Mode::ALL.into_iter().find(|m| m.name() == name)
    }

    /// Every mode's name, joined by `|`, for usage lines and log messages.
    pub fn names() -> String {
        Mode::ALL.map(Mode::name).join("|")
    }

    /// The mode `EMBER_MODE=name` names, or the jets. A name Ember doesn't
    /// know is said in the log and the jets drawn.
    pub fn from_env_value(name: &str) -> Mode {
        Mode::from_name(name.trim()).unwrap_or_else(|| {
            log::info!(
                "EMBER_MODE={name} isn't one of {}, drawing the jets",
                Mode::names()
            );
            Mode::Jets
        })
    }

    /// How many slices of the spectrum the mode's jets hear, each its own.
    pub fn jets(self) -> usize {
        match self {
            // Three to a band: enough that the bands read as sides of the
            // sphere, few enough that each jet has room to curl.
            Mode::Jets => 9,
            Mode::Row | Mode::Vortex => 12,
            // Six cords, so each has room to roam and the eye can follow
            // one; six bands of ring, so each has room on the orb.
            Mode::Ribbons => RIBBONS,
            Mode::Rings => 6,
            // Eight strands to the head's trail: enough that the trail's
            // colour follows where the music sits, few enough that each
            // strand is a strand.
            Mode::Head => 8,
            // Six plumes: more and they crowd into one cloud.
            Mode::Ink => 6,
            // The whole twelve: the loom's width is the spectrum, the
            // circuit's heads pair off on them and each fibre burst is one.
            Mode::Loom | Mode::Circuit | Mode::Fibres => 12,
            // Every slice sets off blasts of its own.
            Mode::Blasts => crate::blasts::BANDS,
        }
    }

    /// How many jets the mode throws: one a slice, but two for the rings,
    /// one on each side of the orb, and the circuit's heads and branches.
    pub fn emitters(self) -> usize {
        match self {
            Mode::Rings => 2 * self.jets(),
            Mode::Circuit => crate::circuit::SLOTS,
            Mode::Fibres => crate::fibres::FIBRES,
            Mode::Loom => crate::loom::LOOMS * crate::loom::STRANDS,
            Mode::Blasts => MAX_EMITTERS,
            _ => self.jets(),
        }
    }

    /// The sphere's radius as a share of the cube's side, 0 for none.
    pub fn sphere(self, radius: f32) -> f32 {
        match self {
            Mode::Jets => radius,
            Mode::Rings => ORB_RADIUS,
            Mode::Row
            | Mode::Vortex
            | Mode::Ribbons
            | Mode::Head
            | Mode::Ink
            | Mode::Loom
            | Mode::Circuit
            | Mode::Fibres
            | Mode::Blasts => 0.0,
        }
    }

    /// The swirl's share in this mode. The row's smoke is meant to stand in
    /// columns, so it has none. The others set its strength in their
    /// tuning.
    pub fn swirl(self) -> f32 {
        match self {
            Mode::Row => 0.0,
            _ => 1.0,
        }
    }

    /// The norm everything fades out by towards the cube's faces: 2 is a
    /// sphere round the jets; the row's is a box with rounded corners, so
    /// its columns end along the top instead of on a disc's edge.
    pub fn fade_power(self) -> f32 {
        match self {
            Mode::Row => 8.0,
            _ => 2.0,
        }
    }

    pub fn view(self) -> View {
        match self {
            Mode::Jets => View::Tumble,
            Mode::Row => View::Front,
            Mode::Vortex => View::Funnel,
            Mode::Ink => View::Drift,
            Mode::Ribbons => View::Wide,
            Mode::Rings => View::Orbit,
            Mode::Head => View::Follow,
            Mode::Loom => View::Around,
            Mode::Circuit => View::Inside,
            Mode::Fibres => View::Near,
            Mode::Blasts => View::Roam,
        }
    }

    /// The axis the swirl turns round, `time` seconds in, for a swirl that
    /// tumbles at `tumble` radians a second. The jets' wanders over the
    /// sphere; the orb's stays near the vertical, so its ribbons wind round
    /// a pole the camera can find.
    pub fn axis(self, time: f32, tumble: f32) -> Vec3 {
        let clock = time * tumble;
        match self {
            // The whirlpool turns round the vertical, always.
            Mode::Vortex => Vec3::Y,
            Mode::Ribbons | Mode::Rings => {
                Vec3::new(0.3 * clock.sin(), 1.0, 0.3 * (clock * 0.73).cos())
            }
            _ => Vec3::new(clock.sin() * 0.6, 1.0, (clock * 0.73).cos() * 0.6),
        }
        .normalize()
    }

    /// Each jet's place this step.
    pub fn places(self, moment: &Moment) -> Vec<Place> {
        let slices = self.jets();
        (0..self.emitters())
            .map(|i| match self {
                Mode::Jets => jet_place(i as f32, (i as f32 + 0.5) / slices as f32, moment),
                Mode::Row => row_place(i as f32, (i as f32 + 0.5) / slices as f32, moment),
                Mode::Vortex => vortex_place(i as f32, (i as f32 + 0.5) / slices as f32, moment),
                Mode::Ribbons => ribbon_place(i, slices, moment),
                Mode::Rings => ring_place(i, slices, moment),
                Mode::Head => head_place(i, slices, moment),
                Mode::Ink => ink_place(i, slices, moment),
                Mode::Loom | Mode::Circuit | Mode::Fibres | Mode::Blasts => tip_place(i, moment),
            })
            .collect()
    }

    /// A jet's place bent by how loud it is, 0..1, and its flare: a loud
    /// ribbon hugs the orb and a flare throws it off, a flare bursts the
    /// head's strands open. The jets and the row don't bend.
    pub fn steer(self, place: Place, moment: &Moment, energy: f32, flare: f32) -> Place {
        match self {
            // A flare flicks a cord out sideways, round its head's heading,
            // each band its own way round.
            Mode::Ribbons => {
                let back = place.direction;
                let (first, second) = across(back);
                let around = place.at * TAU * 1.7 + moment.clock * 0.9;
                let out = first * around.cos() + second * around.sin();
                let flick = RIBBON_FLICK * flare.min(1.0);
                Place {
                    direction: (back * flick.cos() + out * flick.sin()).normalize(),
                    ..place
                }
            }
            // A loud band runs further round the rim before it winds in.
            Mode::Vortex => {
                let inward = -(place.origin - moment.axis * place.origin.dot(moment.axis))
                    .normalize_or(Vec3::X);
                let along = place.direction - inward * place.direction.dot(inward);
                let along = along.normalize_or(place.direction);
                let lean = VORTEX_IN + VORTEX_LEAN * (1.0 - energy.clamp(0.0, 1.0)) - VORTEX_LEAN;
                Place {
                    direction: (along * lean.cos() + inward * lean.sin()).normalize(),
                    ..place
                }
            }
            Mode::Rings => {
                let normal = place.origin.normalize_or(moment.axis);
                let along = place.direction - normal * place.direction.dot(normal);
                let along = along.normalize_or(place.direction);
                let low = (1.0 - place.at).powi(2);
                let lean = RING_LEAN - RING_HUG * energy.clamp(0.0, 1.0)
                    + RING_THROW * low * flare.min(1.0);
                let lean = lean.min(PI / 2.0);
                let lift = RING_LIFT * (1.0 - energy.clamp(0.0, 1.0)).powi(2);
                Place {
                    origin: place.origin + normal * lift,
                    direction: (along * lean.cos() + normal * lean.sin()).normalize(),
                    ..place
                }
            }
            Mode::Head => {
                let back = -moment.heading;
                let out = place.direction - back * place.direction.dot(back);
                let Some(out) = out.try_normalize() else {
                    return place;
                };
                let cone = place.direction.dot(back).clamp(-1.0, 1.0).acos();
                let cone = (cone + HEAD_BURST * flare.min(1.0)).min(PI * 0.6);
                Place {
                    direction: (back * cone.cos() + out * cone.sin()).normalize(),
                    ..place
                }
            }
            // A band's bar rises with it, and its jet leaves from the top.
            Mode::Row => Place {
                origin: place.origin + Vec3::Y * (ROW_BAR * energy.clamp(0.0, 1.0)),
                ..place
            },
            // The loom, the circuit and the fibres bend on their own rules
            // before they're placed.
            Mode::Jets | Mode::Ink | Mode::Loom | Mode::Circuit | Mode::Fibres | Mode::Blasts => {
                place
            }
        }
    }
}

/// Two unit vectors across `axis`, turning smoothly as it does while it
/// stays away from x.
fn across(axis: Vec3) -> (Vec3, Vec3) {
    let side = if axis.x.abs() > 0.9 { Vec3::Z } else { Vec3::X };
    let first = axis.cross(side).normalize();
    (first, axis.cross(first))
}

/// Along a spiral from pole to pole in order of the spectrum, the bass at
/// one end and the highs at the other, winding a turn and a third so each
/// jet's neighbours on the spectrum are its neighbours on the sphere. It
/// covers the whole sphere: the jets pump gas out, and the air that comes
/// back in to replace it has to come through the gaps between them, not
/// down a bare pole as a clear column. Each sways on its own slow clock.
fn jet_place(f: f32, at: f32, moment: &Moment) -> Place {
    let (turn, clock) = (moment.turn, moment.clock);
    let around = TAU * 1.35 * at + turn + 0.12 * (clock * 0.19 + f * 1.7).sin();
    let height = 0.86 - 1.72 * at + 0.08 * (clock * 0.23 + f * 2.3).sin();
    let height = height.clamp(-0.97, 0.97);
    let ring = (1.0 - height * height).sqrt();
    let direction = Vec3::new(ring * around.cos(), height, ring * around.sin());

    Place {
        origin: direction * moment.radius,
        direction,
        at,
    }
}

/// Along the floor of the picture from one side to the other, bass on the
/// left, the ends curving away from the eye: each jet points up from the
/// top of its band's bar, which [`Mode::steer`] raises with the band, and
/// leans a little out from the middle so the columns fan.
fn row_place(f: f32, at: f32, moment: &Moment) -> Place {
    let across = 2.0 * at - 1.0;
    let origin = Vec3::new(
        ROW_HALF * across,
        ROW_FLOOR + ROW_ROOT,
        ROW_BOW * (1.0 - 2.0 * across * across),
    );
    let lean = 0.25 * origin.x + 0.05 * (moment.clock * 0.4 + f * 1.3).sin();
    let direction = Vec3::new(lean, 1.0, 0.0).normalize();

    Place {
        origin,
        direction,
        at,
    }
}

/// Each cord leaves straight back out of its head, so the head lays the
/// cord down behind it as it goes.
fn ribbon_place(i: usize, slices: usize, moment: &Moment) -> Place {
    let k = i.min(RIBBONS - 1);
    let back = -moment.strand_headings[k];
    Place {
        origin: moment.strands[k] + back * RIBBON_ROOT,
        direction: back,
        at: (i as f32 + 0.5) / slices as f32,
    }
}

/// Where the moment's tip `i` is, pointing as it heads.
fn tip_place(i: usize, moment: &Moment) -> Place {
    let i = i.min(MAX_EMITTERS - 1);
    Place {
        origin: moment.tips[i],
        direction: moment.tip_headings[i].normalize_or(Vec3::X),
        at: moment.tip_at[i],
    }
}

/// Round the rim of a disc across the vertical, the bass at
/// [`VORTEX_START`] and the highs most of the way round from it, each thrown
/// round the rim the way the spin turns and in towards the middle; a loud
/// band leans in less, see [`Mode::steer`]. The rim doesn't turn, so a band
/// keeps its place in the picture; each root sways a little on its own.
fn vortex_place(f: f32, at: f32, moment: &Moment) -> Place {
    let angle = VORTEX_START + VORTEX_SPAN * at + 0.03 * (moment.clock * 0.3 + f * 1.7).sin();
    let out = Vec3::new(angle.cos(), 0.0, -angle.sin());
    let origin =
        out * VORTEX_RIM + Vec3::Y * (VORTEX_HEIGHT + 0.01 * (moment.clock * 0.4 + f).sin());
    // The swirl turns round +y as cross(y, out).
    let round = Vec3::Y.cross(out);
    let direction = (round * VORTEX_IN.cos() - out * VORTEX_IN.sin()).normalize();

    Place {
        origin,
        direction,
        at,
    }
}

/// Two ribbons a band on opposite sides of the orb at one latitude, so the
/// pair winds into one ring of the band's colour. The bands alternate north
/// and south of the equator, the bass nearest it and the highs towards the
/// poles, so each hemisphere holds three rings with dark between them. Each
/// leaves along the surface the way the swirl turns, leaning a little off
/// it; [`Mode::steer`] sets the lean from the music.
fn ring_place(i: usize, slices: usize, moment: &Moment) -> Place {
    let band = i / 2;
    let hemisphere = if band.is_multiple_of(2) { 1.0 } else { -1.0 };
    let at = (band as f32 + 0.5) / slices as f32;
    let f = i as f32;

    let share = band as f32 / (slices - 1).max(1) as f32;
    let latitude = hemisphere
        * (RING_LATITUDE.0
            + (RING_LATITUDE.1 - RING_LATITUDE.0) * share
            + 0.04 * (moment.clock * 0.21 + f * 1.3).sin());
    // The bands step round by the golden angle so no two roots line up,
    // and a band's second ribbon sits opposite its first.
    let longitude = moment.turn
        + band as f32 * 2.39996
        + if i.is_multiple_of(2) { 0.0 } else { PI }
        + 0.1 * (moment.clock * 0.17 + f * 2.1).sin();

    let (first, second) = across(moment.axis);
    let normal = (first * longitude.cos() + second * longitude.sin()) * latitude.cos()
        + moment.axis * latitude.sin();
    let along = moment.axis.cross(normal).normalize_or(first);

    Place {
        origin: normal * moment.radius,
        direction: (along * RING_LEAN.cos() + normal * RING_LEAN.sin()).normalize(),
        at,
    }
}

/// Every strand leaves the head's skin pointing back along its path, spread
/// round its trail and turning slowly, the bass close to straight back and
/// the highs splayed wider, so the trail's core is the low end and its
/// fringe the top.
fn head_place(i: usize, slices: usize, moment: &Moment) -> Place {
    let at = (i as f32 + 0.5) / slices as f32;
    let back = -moment.heading;
    let (first, second) = across(back);

    let around = TAU * i as f32 / slices as f32 + moment.clock * HEAD_SPIN;
    let cone = HEAD_CONE.0 + (HEAD_CONE.1 - HEAD_CONE.0) * at;
    let out = first * around.cos() + second * around.sin();
    let direction = (back * cone.cos() + out * cone.sin()).normalize();

    Place {
        origin: moment.head + direction * HEAD_ROOT,
        direction,
        at,
    }
}

/// Round a ring well out from the centre, alternately above and below it,
/// each aimed in past the centre, the upper ones one way round and the
/// lower ones the other, so the plumes shear past one another and roll.
/// The ring turns slowly with the music's phase.
fn ink_place(i: usize, slices: usize, moment: &Moment) -> Place {
    let at = (i as f32 + 0.5) / slices as f32;
    let f = i as f32;

    let around = TAU * f / slices as f32 + 0.5 * moment.turn;
    let side = if i.is_multiple_of(2) { 1.0 } else { -1.0 };
    let height = 0.35 * side + 0.1 * (moment.clock * 0.13 + f).sin();
    let normal = Vec3::new(around.cos(), height, around.sin()).normalize();
    let tangent = Vec3::Y.cross(normal).normalize_or(Vec3::X) * side;
    let direction = (-normal * INK_SKEW.cos() + tangent * INK_SKEW.sin()).normalize();

    Place {
        origin: normal * INK_REACH,
        direction,
        at,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn moment(mode: Mode) -> Moment {
        Moment {
            turn: 1.3,
            clock: 40.0,
            radius: mode.sphere(0.08),
            axis: mode.axis(40.0, 0.07),
            head: Vec3::new(0.1, -0.2, 0.05),
            heading: Vec3::new(0.3, 0.4, -0.2).normalize(),
            ..Moment::default()
        }
    }

    #[test]
    fn every_jet_starts_inside_the_fade() {
        for mode in Mode::ALL {
            let places = mode.places(&moment(mode));
            assert_eq!(places.len(), mode.emitters());
            assert!(places.len() <= MAX_EMITTERS);
            assert!(mode.jets() <= mode.emitters());
            for place in places {
                // The draw's fade starts at 0.37 by the mode's norm: a root
                // past it would show cut.
                let o = place.origin.abs() / 0.5;
                let k = mode.fade_power();
                let norm = 0.5 * (o.x.powf(k) + o.y.powf(k) + o.z.powf(k)).powf(1.0 / k);
                assert!(norm < 0.37, "{mode:?} {place:?}");
                assert!((place.direction.length() - 1.0).abs() < 1e-4);
                assert!((0.0..=1.0).contains(&place.at));
            }
        }
    }

    #[test]
    fn every_slice_has_a_jet_at_its_own_place() {
        // Drive::energy reads slice k at (k + 0.5) / slices, so a jet off
        // those places would hear a blend of two slices.
        for mode in Mode::ALL {
            let slices = mode.jets();
            let places = mode.places(&moment(mode));
            for k in 0..slices {
                let at = (k as f32 + 0.5) / slices as f32;
                assert!(
                    places.iter().any(|p| (p.at - at).abs() < 1e-5),
                    "{mode:?} slice {k}"
                );
            }
        }
    }

    #[test]
    fn each_cord_leaves_its_own_head_backwards_and_a_flare_flicks_it() {
        let mode = Mode::Ribbons;
        let mut moment = moment(mode);
        for k in 0..RIBBONS {
            let f = k as f32;
            moment.strands[k] = Vec3::new(0.1 * f.cos(), 0.05 * f, 0.1 * f.sin());
            moment.strand_headings[k] = Vec3::new(f.sin(), 0.3, f.cos()).normalize();
        }

        for (k, place) in mode.places(&moment).into_iter().enumerate() {
            assert!(place.origin.distance(moment.strands[k]) < 0.01, "{place:?}");
            assert!(
                place.direction.dot(moment.strand_headings[k]) < -0.99,
                "{place:?}"
            );
            let flicked = mode.steer(place, &moment, 1.0, 1.0);
            assert!(flicked.direction.dot(place.direction) < 0.95, "{flicked:?}");
            let still = mode.steer(place, &moment, 1.0, 0.0);
            assert!(still.direction.dot(place.direction) > 0.9999, "{still:?}");
        }
    }

    #[test]
    fn the_vortex_rim_reads_left_to_right_and_throws_inwards() {
        let mode = Mode::Vortex;
        let moment = moment(mode);
        let places = mode.places(&moment);

        // Bass at the back left, highs at the back right, across the front.
        assert!(places[0].origin.x < 0.0 && places[0].origin.z < 0.0);
        assert!(places[11].origin.x > 0.0 && places[11].origin.z < 0.0);
        assert!(places[6].origin.z > 0.0);

        for place in &places {
            let out = Vec3::new(place.origin.x, 0.0, place.origin.z).normalize();
            assert!(place.direction.dot(out) < 0.0, "{place:?}");
            // A loud band runs further round before it winds in.
            let loud = mode.steer(*place, &moment, 1.0, 0.0).direction.dot(out);
            let quiet = mode.steer(*place, &moment, 0.0, 0.0).direction.dot(out);
            assert!(loud > quiet, "{place:?}");
        }
    }

    #[test]
    fn a_rows_bar_rises_with_its_band() {
        let mode = Mode::Row;
        let moment = moment(mode);
        for place in mode.places(&moment) {
            let quiet = mode.steer(place, &moment, 0.0, 0.0).origin.y;
            let loud = mode.steer(place, &moment, 1.0, 0.0).origin.y;
            assert!((loud - quiet - ROW_BAR).abs() < 1e-5);
        }
    }

    #[test]
    fn rings_leave_along_the_orb_and_steer_with_the_music() {
        let mode = Mode::Rings;
        let moment = moment(mode);
        for place in mode.places(&moment) {
            let normal = place.origin.normalize();
            assert!((place.origin.length() - ORB_RADIUS).abs() < 1e-5);

            // Along the surface the way the swirl turns, leaning off it.
            let swirl = moment.axis.cross(normal);
            assert!(place.direction.dot(swirl) > 0.0, "{place:?}");
            let quiet = mode.steer(place, &moment, 0.0, 0.0).direction.dot(normal);
            let loud = mode.steer(place, &moment, 1.0, 0.0).direction.dot(normal);
            let thrown = mode.steer(place, &moment, 1.0, 1.0).direction.dot(normal);
            assert!(loud < quiet, "a loud ribbon should hug the orb");

            // A quiet ribbon's root sits off the skin, a loud one's on it.
            let height =
                |energy: f32| mode.steer(place, &moment, energy, 0.0).origin.length() - ORB_RADIUS;
            assert!(
                height(1.0).abs() < 1e-5,
                "a full band's root is on the skin"
            );
            assert!(height(0.0) > height(0.5) && height(0.5) > height(1.0));
            if place.at < 0.2 {
                assert!(thrown > loud + 0.3, "a flare should tip it off: {thrown}");
            } else {
                assert!(thrown < 0.75, "a flare shouldn't spout it: {thrown}");
            }
        }
    }

    #[test]
    fn a_rings_band_pairs_opposite_at_one_latitude() {
        // A band's two ribbons sit on opposite sides of the orb at the same
        // height, and the bands take turns north and south.
        let mode = Mode::Rings;
        let moment = moment(mode);
        let places = mode.places(&moment);
        let height = |p: &Place| p.origin.normalize().dot(moment.axis);
        for (band, pair) in places.chunks(2).enumerate() {
            assert!(
                (height(&pair[0]) - height(&pair[1])).abs() < 0.1,
                "{pair:?}"
            );
            let north = height(&pair[0]) > 0.0;
            assert_eq!(north, band.is_multiple_of(2), "band {band}");

            let across = |p: &Place| p.origin - moment.axis * p.origin.dot(moment.axis);
            assert!(across(&pair[0]).dot(across(&pair[1])) < 0.0, "{pair:?}");
        }
    }

    #[test]
    fn the_heads_strands_trail_behind_it() {
        let mode = Mode::Head;
        let moment = moment(mode);
        for place in mode.places(&moment) {
            assert!(place.origin.distance(moment.head) < 0.02);
            assert!(place.direction.dot(moment.heading) < -0.5, "{place:?}");
            let burst = mode.steer(place, &moment, 0.5, 1.0);
            assert!(burst.direction.dot(moment.heading) > place.direction.dot(moment.heading));
        }
    }

    #[test]
    fn names_go_both_ways() {
        for mode in Mode::ALL {
            assert_eq!(Mode::from_name(mode.name()), Some(mode));
        }
        assert_eq!(Mode::from_name("bars"), None);
        assert_eq!(
            Mode::names(),
            "jets|row|vortex|rings|head|ribbons|loom|circuit|fibres|ink|blasts"
        );
    }
}
