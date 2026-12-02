use std::f32::consts::{PI, TAU};

use glam::Vec3;

pub const MAX_JETS: usize = 12;

/// The size of the uniforms' jet arrays: `64` in the shaders.
pub const MAX_EMITTERS: usize = 64;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Jets,
    Row,
    Vortex,
    Ribbons,
    Rings,
    Head,
    Circuit,
    Fission,
    Tendrils,
    Storm,
    Reef,
    Swarm,
    Mandala,
    Ink,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub origin: Vec3,
    pub direction: Vec3,
    pub at: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Moment {
    pub turn: f32,
    pub clock: f32,
    pub radius: f32,
    pub axis: Vec3,
    pub head: Vec3,
    pub heading: Vec3,
    /// The head's drawn radius, where its jets leave the skin.
    pub head_radius: f32,
    pub strands: [Vec3; RIBBONS],
    pub strand_headings: [Vec3; RIBBONS],
    pub tips: [Vec3; MAX_EMITTERS],
    pub tip_headings: [Vec3; MAX_EMITTERS],
    pub tip_at: [f32; MAX_EMITTERS],
}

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
            head_radius: HEAD_ROOT,
            strands: [Vec3::ZERO; RIBBONS],
            strand_headings: [Vec3::X; RIBBONS],
            tips: [Vec3::ZERO; MAX_EMITTERS],
            tip_headings: [Vec3::X; MAX_EMITTERS],
            tip_at: std::array::from_fn(|i| ((i % MAX_JETS) as f32 + 0.5) / MAX_JETS as f32),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Tumble,
    Front,
    Orbit,
    Drift,
    Follow,
    Wide,
    Funnel,
    Inside,
    Near,
    Fly,
    Glide,
    Face,
}

impl View {
    pub const ALL: [View; 12] = [
        View::Tumble,
        View::Front,
        View::Orbit,
        View::Drift,
        View::Follow,
        View::Wide,
        View::Funnel,
        View::Inside,
        View::Near,
        View::Fly,
        View::Glide,
        View::Face,
    ];

    pub fn name(self) -> &'static str {
        match self {
            View::Tumble => "tumble",
            View::Front => "front",
            View::Orbit => "orbit",
            View::Drift => "drift",
            View::Follow => "follow",
            View::Wide => "wide",
            View::Funnel => "funnel",
            View::Inside => "inside",
            View::Near => "near",
            View::Fly => "fly",
            View::Glide => "glide",
            View::Face => "face",
        }
    }

    /// A view from inside a space that wraps, travelling through it.
    pub fn flies(self) -> bool {
        matches!(self, View::Inside | View::Fly | View::Glide)
    }

    pub(crate) fn index(self) -> usize {
        View::ALL.iter().position(|&v| v == self).unwrap_or(0)
    }
}

const ORB_RADIUS: f32 = 0.1;

pub const RIBBON_ROOT: f32 = 0.006;

const RIBBON_FLICK: f32 = 0.6;

pub const ROW_HALF: f32 = 0.36;
pub const ROW_BOW: f32 = 0.06;

pub const ROW_COLUMNS: usize = 12;

/// The outermost columns' centre across, where `row_place` puts slice 0 and the last.
pub const ROW_OUTER: f32 = ROW_HALF * (ROW_COLUMNS - 1) as f32 / ROW_COLUMNS as f32;
pub const ROW_FLOOR: f32 = -0.27;

pub const ROW_SOURCE: (f32, f32) = (0.022, 0.016);

const VORTEX_RIM: f32 = 0.33;
const VORTEX_HEIGHT: f32 = 0.03;

const VORTEX_START: f32 = 2.0;
const VORTEX_SPAN: f32 = 5.6;

const VORTEX_IN: f32 = 0.55;

const VORTEX_LEAN: f32 = 0.25;

const RING_LATITUDE: (f32, f32) = (0.14, 1.25);

const RING_LEAN: f32 = 0.25;
const RING_HUG: f32 = 0.2;

const RING_LIFT: f32 = 0.05;

const RING_THROW: f32 = 0.5;

const HEAD_CONE: (f32, f32) = (0.3, 1.1);

const HEAD_SPIN: f32 = 0.9;

const HEAD_BURST: f32 = 0.7;

const HEAD_ROOT: f32 = 0.012;

/// The head's jets come in two rings, a tight one behind it and a wide one off its flanks.
const HEAD_RINGS: usize = 2;

const INK_REACH: f32 = 0.33;

const INK_SKEW: f32 = 1.1;

impl Mode {
    pub const ALL: [Mode; 14] = [
        Mode::Jets,
        Mode::Row,
        Mode::Vortex,
        Mode::Rings,
        Mode::Head,
        Mode::Ribbons,
        Mode::Circuit,
        Mode::Fission,
        Mode::Tendrils,
        Mode::Storm,
        Mode::Reef,
        Mode::Swarm,
        Mode::Mandala,
        Mode::Ink,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Mode::Jets => "jets",
            Mode::Row => "row",
            Mode::Vortex => "vortex",
            Mode::Ribbons => "ribbons",
            Mode::Rings => "rings",
            Mode::Head => "head",
            Mode::Circuit => "circuit",
            Mode::Fission => "fission",
            Mode::Tendrils => "tendrils",
            Mode::Storm => "storm",
            Mode::Reef => "reef",
            Mode::Swarm => "swarm",
            Mode::Mandala => "mandala",
            Mode::Ink => "ink",
        }
    }

    pub fn from_name(name: &str) -> Option<Mode> {
        match name {
            "loom" | "fibres" | "blasts" | "nebula" => Some(Mode::Fission),
            _ => Mode::ALL.into_iter().find(|m| m.name() == name),
        }
    }

    pub fn names() -> String {
        Mode::ALL.map(Mode::name).join("|")
    }

    pub fn from_env_value(name: &str) -> Mode {
        Mode::from_name(name.trim()).unwrap_or_else(|| {
            log::info!(
                "EMBER_MODE={name} isn't one of {}, drawing the jets",
                Mode::names()
            );
            Mode::Jets
        })
    }

    pub fn jets(self) -> usize {
        match self {
            Mode::Jets => 9,
            Mode::Row => ROW_COLUMNS,
            Mode::Vortex => 12,
            Mode::Ribbons => RIBBONS,
            Mode::Rings => 6,
            Mode::Head => 8,
            Mode::Ink => 6,
            Mode::Circuit | Mode::Fission | Mode::Tendrils | Mode::Storm | Mode::Reef => 12,
            Mode::Swarm => crate::swarm::LEADERS,
            Mode::Mandala => crate::mandala::LAYERS,
        }
    }

    pub fn emitters(self) -> usize {
        match self {
            Mode::Rings => 2 * self.jets(),
            Mode::Head => HEAD_RINGS * self.jets(),
            Mode::Circuit => crate::circuit::SLOTS,
            Mode::Fission | Mode::Storm => crate::fission::SLOTS,
            Mode::Tendrils => crate::tendrils::SLOTS,
            Mode::Reef => crate::reef::SLOTS,
            Mode::Swarm => crate::swarm::SLOTS,
            Mode::Mandala => crate::mandala::SLOTS,
            _ => self.jets(),
        }
    }

    pub fn sphere(self, radius: f32) -> f32 {
        match self {
            Mode::Jets => radius,
            Mode::Rings => ORB_RADIUS,
            Mode::Row
            | Mode::Vortex
            | Mode::Ribbons
            | Mode::Head
            | Mode::Ink
            | Mode::Circuit
            | Mode::Fission
            | Mode::Tendrils
            | Mode::Storm
            | Mode::Reef
            | Mode::Swarm
            | Mode::Mandala => 0.0,
        }
    }

    pub fn swirl(self) -> f32 {
        match self {
            Mode::Row => 0.0,
            _ => 1.0,
        }
    }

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
            Mode::Circuit => View::Inside,
            Mode::Fission | Mode::Tendrils | Mode::Storm => View::Fly,
            Mode::Reef => View::Glide,
            Mode::Swarm => View::Follow,
            Mode::Mandala => View::Face,
        }
    }

    pub fn axis(self, time: f32, tumble: f32) -> Vec3 {
        let clock = time * tumble;
        match self {
            Mode::Vortex => Vec3::Y,
            Mode::Ribbons | Mode::Rings => {
                Vec3::new(0.3 * clock.sin(), 1.0, 0.3 * (clock * 0.73).cos())
            }
            _ => Vec3::new(clock.sin() * 0.6, 1.0, (clock * 0.73).cos() * 0.6),
        }
        .normalize()
    }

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
                Mode::Circuit | Mode::Fission | Mode::Tendrils | Mode::Storm | Mode::Reef => {
                    tip_place(i, moment)
                }
                Mode::Swarm => Place {
                    at: (i as f32 + 0.5) / slices as f32,
                    ..tip_place(i, moment)
                },
                Mode::Mandala if i < slices => Place {
                    at: (i as f32 + 0.5) / slices as f32,
                    ..tip_place(i, moment)
                },
                Mode::Mandala => tip_place(i, moment),
            })
            .collect()
    }

    pub fn steer(self, place: Place, moment: &Moment, energy: f32, flare: f32) -> Place {
        match self {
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
                let direction = (back * cone.cos() + out * cone.sin()).normalize();
                Place {
                    origin: moment.head + direction * moment.head_radius,
                    direction,
                    ..place
                }
            }

            Mode::Jets
            | Mode::Row
            | Mode::Ink
            | Mode::Circuit
            | Mode::Fission
            | Mode::Tendrils
            | Mode::Storm
            | Mode::Reef
            | Mode::Swarm
            | Mode::Mandala => place,
        }
    }
}

fn across(axis: Vec3) -> (Vec3, Vec3) {
    let side = if axis.x.abs() > 0.9 { Vec3::Z } else { Vec3::X };
    let first = axis.cross(side).normalize();
    (first, axis.cross(first))
}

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

fn row_place(f: f32, at: f32, moment: &Moment) -> Place {
    let across = 2.0 * at - 1.0;
    let origin = Vec3::new(
        ROW_HALF * across,
        ROW_FLOOR,
        ROW_BOW * (1.0 - 2.0 * across * across),
    );
    let lean = 0.07 * origin.x + 0.015 * (moment.clock * 0.4 + f * 1.3).sin();
    let direction = Vec3::new(lean, 1.0, 0.0).normalize();

    Place {
        origin,
        direction,
        at,
    }
}

fn ribbon_place(i: usize, slices: usize, moment: &Moment) -> Place {
    let k = i.min(RIBBONS - 1);
    let back = -moment.strand_headings[k];
    Place {
        origin: moment.strands[k] + back * RIBBON_ROOT,
        direction: back,
        at: (i as f32 + 0.5) / slices as f32,
    }
}

fn tip_place(i: usize, moment: &Moment) -> Place {
    let i = i.min(MAX_EMITTERS - 1);
    Place {
        origin: moment.tips[i],
        direction: moment.tip_headings[i].normalize_or(Vec3::X),
        at: moment.tip_at[i],
    }
}

fn vortex_place(f: f32, at: f32, moment: &Moment) -> Place {
    let angle = VORTEX_START + VORTEX_SPAN * at + 0.03 * (moment.clock * 0.3 + f * 1.7).sin();
    let out = Vec3::new(angle.cos(), 0.0, -angle.sin());
    let origin =
        out * VORTEX_RIM + Vec3::Y * (VORTEX_HEIGHT + 0.01 * (moment.clock * 0.4 + f).sin());

    let round = Vec3::Y.cross(out);
    let direction = (round * VORTEX_IN.cos() - out * VORTEX_IN.sin()).normalize();

    Place {
        origin,
        direction,
        at,
    }
}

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

fn head_place(i: usize, slices: usize, moment: &Moment) -> Place {
    let (band, ring) = (i % slices, i / slices);
    let at = (band as f32 + 0.5) / slices as f32;
    let back = -moment.heading;
    let (first, second) = across(back);

    let around = TAU * (band as f32 + 0.5 * ring as f32) / slices as f32 + moment.clock * HEAD_SPIN;
    let wide = ring as f32 / (HEAD_RINGS - 1) as f32;
    let cone = HEAD_CONE.0 + (HEAD_CONE.1 - HEAD_CONE.0) * (0.6 * wide + 0.4 * at);
    let out = first * around.cos() + second * around.sin();
    let direction = (back * cone.cos() + out * cone.sin()).normalize();

    Place {
        origin: moment.head + direction * moment.head_radius,
        direction,
        at,
    }
}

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
                // The draw's fade starts at 0.37 by the mode's norm: a root past it would show cut.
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
        // Drive::energy reads slice k at (k + 0.5) / slices, so a jet off those places hears a blend.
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

        assert!(places[0].origin.x < 0.0 && places[0].origin.z < 0.0);
        assert!(places[11].origin.x > 0.0 && places[11].origin.z < 0.0);
        assert!(places[6].origin.z > 0.0);

        for place in &places {
            let out = Vec3::new(place.origin.x, 0.0, place.origin.z).normalize();
            assert!(place.direction.dot(out) < 0.0, "{place:?}");

            let loud = mode.steer(*place, &moment, 1.0, 0.0).direction.dot(out);
            let quiet = mode.steer(*place, &moment, 0.0, 0.0).direction.dot(out);
            assert!(loud > quiet, "{place:?}");
        }
    }

    #[test]
    fn a_rows_sources_stay_on_the_floor_whatever_their_band() {
        let mode = Mode::Row;
        let moment = moment(mode);
        for place in mode.places(&moment) {
            for band in [0.0, 0.5, 1.0] {
                let steered = mode.steer(place, &moment, band, 0.0);
                assert_eq!(steered.origin.y, ROW_FLOOR);
                assert!(steered.direction.y > 0.9, "{steered:?}");
            }
        }
    }

    #[test]
    fn rings_leave_along_the_orb_and_steer_with_the_music() {
        let mode = Mode::Rings;
        let moment = moment(mode);
        for place in mode.places(&moment) {
            let normal = place.origin.normalize();
            assert!((place.origin.length() - ORB_RADIUS).abs() < 1e-5);

            let swirl = moment.axis.cross(normal);
            assert!(place.direction.dot(swirl) > 0.0, "{place:?}");
            let quiet = mode.steer(place, &moment, 0.0, 0.0).direction.dot(normal);
            let loud = mode.steer(place, &moment, 1.0, 0.0).direction.dot(normal);
            let thrown = mode.steer(place, &moment, 1.0, 1.0).direction.dot(normal);
            assert!(loud < quiet, "a loud ribbon should hug the orb");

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
            let skin = place.origin.distance(moment.head);
            assert!((skin - moment.head_radius).abs() < 1e-5, "{skin}");
            assert!(place.direction.dot(moment.heading) < -0.4, "{place:?}");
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
            "jets|row|vortex|rings|head|ribbons|circuit|fission|tendrils|storm|reef|swarm|mandala|ink"
        );
    }

    #[test]
    fn a_retired_scene_saved_in_a_setting_draws_fission() {
        for name in ["loom", "fibres", "blasts", "nebula"] {
            assert_eq!(Mode::from_name(name), Some(Mode::Fission), "{name}");
        }
    }
}
