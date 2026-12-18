//! Fission: clusters of splats hung in a space that wraps, so the camera can fly through
//! it for as long as it likes.
//!
//! Each band owns one cluster, a puff, a stream, a shell or a field of fine dust, and the
//! louder its band the more of the scene's particles gather there. Now and then a band's hit
//! sets its cluster off: the blast goes off at its centre, the sparks fly from there, and the
//! cluster gathers again ahead of the camera, out of sight, for it to fly into. A cluster
//! the camera has left behind gathers again ahead the same way. The particles and the gas
//! are the sim's: this module only says where the clusters are and what they're doing.

use glam::Vec3;

use crate::blasts::{self, Blasts};

pub const CLUSTERS: usize = 12;
pub const SLOTS: usize = CLUSTERS;

const BANDS: usize = 12;

const REACH: f32 = 0.36;

const ROOM: f32 = 0.14;

const SIZE: (f32, f32) = (0.085, 0.04);

const DRIFT: f32 = 0.003;

const PULL: f32 = 0.4;

const GATHER: f32 = 2.5;

const QUIET_SHARE: f32 = 0.3;

const FLASH_FALL: f32 = 0.8;

/// A beat or a high hit past this sets a cluster popping, no sooner than `POP_GAP` after the last.
const POP_ON: f32 = 0.35;
const POP_GAP: f32 = 0.3;

const POP_STRENGTH: (f32, f32) = (0.85, 0.55);

/// How much more of the scene's particles a cluster takes while its pop is fresh.
const POP_GATHER: f32 = 2.0;

/// A pop goes to a cluster in front of the camera and this near it, or else to open space this far ahead.
const POP_SEEN: f32 = 0.6;
const POP_AHEAD: f32 = 0.4;

/// Where a cluster gathers again: this far ahead of the camera, and up to `AHEAD_WIDE` to the side.
/// Past half the space's period a spot ahead is nearer from behind, so this stays short of 0.5.
const AHEAD: (f32, f32) = (0.38, 0.47);
const AHEAD_WIDE: f32 = 0.15;

/// Seconds between moves of a cluster the camera has left this far behind.
const RECYCLE: f32 = 1.5;
const BEHIND: f32 = 0.2;

/// The edge of the space a cluster gathers in, short of where the gas fades at the seams.
const EDGE: f32 = 0.4;

const KINDS: [Kind; 6] = [
    Kind::Puff,
    Kind::Stream,
    Kind::Dust,
    Kind::Shell,
    Kind::Puff,
    Kind::Dust,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Puff,
    Stream,
    Shell,
    Dust,
    /// Dust inside a billow of smoke of its own: a storm's cloud.
    Mist,
    /// A jellyfish's dome, brightest at its rim.
    Bell,
    /// Strands hanging and waving below a bell.
    Hang,
    /// Lens-shaped petals round a ring.
    Petals,
    /// A thin ring.
    Ripple,
    /// A school of small fish.
    Fish,
}

impl Kind {
    pub fn index(self) -> f32 {
        match self {
            Kind::Puff => 0.0,
            Kind::Stream => 1.0,
            Kind::Shell => 2.0,
            Kind::Dust => 3.0,
            Kind::Mist => 4.0,
            Kind::Bell => 5.0,
            Kind::Hang => 6.0,
            Kind::Petals => 7.0,
            Kind::Ripple => 8.0,
            Kind::Fish => 9.0,
        }
    }
}

/// What sets one scene built on these clusters apart from another.
#[derive(Clone, Copy, Debug)]
pub struct Flavour {
    kinds: &'static [Kind],
    size: (f32, f32),
    /// A big blast sends its cluster to gather again elsewhere.
    moves: bool,
    /// Pops and blasts throw a bolt of lightning out of their cluster.
    bolts: bool,
    /// How far off the camera's path a cluster gathers at the least, so the camera flies past and not through.
    clear: f32,
}

pub const FISSION: Flavour = Flavour {
    kinds: &KINDS,
    size: SIZE,
    moves: true,
    bolts: false,
    clear: 0.0,
};

pub const STORM: Flavour = Flavour {
    kinds: &[Kind::Puff, Kind::Puff, Kind::Puff, Kind::Mist],
    size: (0.15, 0.09),
    moves: false,
    bolts: true,
    clear: 0.24,
};

/// How far above and below the camera a bolt runs. The world repeats every 1.0, so this is
/// nearly all the height there is, and the bolt crosses the frame however far the view is
/// pulled back.
const BOLT_SPAN: f32 = 0.46;

/// How far off straight down a bolt leans at the most, sideways for each unit it falls.
const BOLT_LEAN: f32 = 0.32;

#[derive(Clone, Copy, Debug)]
struct Cluster {
    centre: Vec3,
    axis: Vec3,
    kind: Kind,
    seed: u32,
    heading: Vec3,
    flash: f32,
    gathered: f32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Hearing {
    pub energy: [f32; BANDS],
    pub open: f32,
    pub kick: f32,
    pub high: f32,
    pub playing: bool,
    pub calm: bool,
}

/// What the sim needs of one cluster to seed its particles and its smoke.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Splat {
    pub centre: Vec3,
    pub axis: Vec3,
    pub kind: Kind,
    pub size: f32,
    pub seed: u32,
    pub at: f32,
    /// Its share of the particles born this step, before the sim adds them up.
    pub weight: f32,
    /// How fresh its last blast or pop is, which makes what it gives birth to brighter.
    pub boost: f32,
}

#[derive(Clone, Debug)]
pub struct Fission {
    clusters: [Cluster; CLUSTERS],
    blasts: Blasts,
    luck: u32,
    shares: [f32; CLUSTERS],
    since_pop: f32,
    since_recycle: f32,
    eye: Option<(Vec3, Vec3)>,
    flavour: Flavour,
    bolt: Option<(Vec3, Vec3)>,
}

impl Default for Fission {
    fn default() -> Fission {
        Fission::with(FISSION)
    }
}

impl Fission {
    pub fn with(flavour: Flavour) -> Fission {
        let mut luck = 0x2545_f491u32;
        let mut placed: Vec<Vec3> = Vec::with_capacity(CLUSTERS);
        for _ in 0..CLUSTERS {
            let centre = spot(&mut luck, &placed);
            placed.push(centre);
        }

        let clusters = std::array::from_fn(|k| {
            let kind = flavour.kinds[k % flavour.kinds.len()];
            Cluster {
                centre: placed[k],
                axis: unit(&mut luck),
                kind,
                seed: next(&mut luck),
                heading: unit(&mut luck),
                flash: 0.0,
                gathered: 1.0,
            }
        });

        Fission {
            clusters,
            blasts: Blasts::default(),
            luck,
            shares: [QUIET_SHARE; CLUSTERS],
            since_pop: POP_GAP,
            since_recycle: 0.0,
            eye: None,
            flavour,
            bolt: None,
        }
    }

    /// A scene coming back starts its clusters gathering again, since the particles were another scene's.
    pub fn regrow(&mut self) {
        for cluster in &mut self.clusters {
            cluster.gathered = 0.0;
        }
    }

    pub fn watch(&mut self, eye: Vec3, forward: Vec3) {
        self.eye = Some((eye, forward));
    }

    /// 1 for a cluster ahead of the camera and in reach, falling to 0 behind it or far off.
    fn seen(&self, k: usize) -> f32 {
        let Some((eye, forward)) = self.eye else {
            return 1.0;
        };
        let mut to = self.clusters[k].centre - eye;
        to -= to.round();
        let far = to.length();
        let ahead = (to.dot(forward) / far.max(1e-4)).max(0.0);
        ahead * (1.0 - (far / POP_SEEN).min(1.0))
    }

    pub fn advance(&mut self, hearing: &Hearing, dt: f32, wall: f32) {
        let dt = dt.clamp(0.0, 0.1);
        let wall = wall.clamp(0.0, 0.1);
        self.bolt = None;

        let ease = 1.0 - (-wall * GATHER).exp();
        for k in 0..CLUSTERS {
            let energy = hearing.energy[k].clamp(0.0, 1.0);
            let share = QUIET_SHARE + (1.0 - QUIET_SHARE) * energy;
            self.shares[k] += (share - self.shares[k]) * ease;

            let luck = next(&mut self.luck);
            let cluster = &mut self.clusters[k];
            cluster.flash *= (-wall / FLASH_FALL).exp();
            cluster.gathered = (cluster.gathered + dt / GATHER).min(1.0);

            // A slow wander, turned back as it nears the edge of the space it keeps to.
            let jitter = Vec3::new(
                (luck & 0xff) as f32 / 255.0 - 0.5,
                ((luck >> 8) & 0xff) as f32 / 255.0 - 0.5,
                ((luck >> 16) & 0xff) as f32 / 255.0 - 0.5,
            );
            let out = (cluster.centre.length() / REACH - 0.8).max(0.0);
            let turn = jitter * 0.6 - cluster.centre.normalize_or_zero() * PULL * out * 10.0;
            cluster.heading = (cluster.heading + turn * dt).normalize_or(Vec3::X);
            cluster.centre += cluster.heading * DRIFT * dt;
        }

        let blast_hearing = blasts::Hearing {
            energy: hearing.energy,
            open: hearing.open,
            kick: hearing.kick,
            high: hearing.high,
            playing: hearing.playing && !hearing.calm,
            at: None,
        };
        self.blasts.advance(&blast_hearing, dt, wall);

        if self.blasts.fresh() > 0.0 {
            let (k, strength) = self
                .blasts
                .newest()
                .map_or((0, 1.0), |b| (b.band.min(CLUSTERS - 1), b.strength));
            let centre = self.clusters[k].centre;
            if let Some(blast) = self.blasts.newest_mut() {
                blast.centre = centre;
            }
            self.strike(centre);
            if self.flavour.moves {
                self.burst(k, strength);
            } else {
                let cluster = &mut self.clusters[k];
                cluster.flash = cluster.flash.max(strength.min(1.2));
            }
        }

        self.since_recycle += wall;
        if self.since_recycle >= RECYCLE {
            self.since_recycle = 0.0;
            if let Some(k) = self.left_behind() {
                self.gather_again(k);
            }
        }

        self.since_pop += wall;
        if hearing.playing && !hearing.calm && self.since_pop >= POP_GAP {
            let low = hearing.kick.clamp(0.0, 1.0);
            let high = hearing.high.clamp(0.0, 1.0);
            if low > POP_ON {
                self.pop(&hearing.energy, POP_STRENGTH.0 * low);
            } else if high > POP_ON {
                self.pop(&hearing.energy, POP_STRENGTH.1 * high);
            }
        }
    }

    /// A small blast at a loud cluster in view, which stays where it is and flares. With none in view it goes off ahead.
    fn pop(&mut self, energy: &[f32; BANDS], strength: f32) {
        let mut best = (0, f32::MIN);
        for (k, loud) in energy.iter().enumerate().take(CLUSTERS) {
            let luck = (next(&mut self.luck) >> 8) as f32 / (1u32 << 24) as f32;
            let score = loud.clamp(0.0, 1.0) + 0.4 * luck + 3.0 * self.seen(k);
            if score > best.1 {
                best = (k, score);
            }
        }

        let k = best.0;
        let strength = strength * (0.5 + 0.5 * energy[k].clamp(0.0, 1.0));
        self.since_pop = 0.0;

        if let Some((eye, forward)) = self.eye
            && self.seen(k) < 0.05
        {
            let ahead = eye + forward * POP_AHEAD;
            let ahead = ahead - ahead.round();
            self.blasts.pop(k, strength, ahead);
            self.strike(ahead);
            return;
        }
        self.blasts.pop(k, strength, self.clusters[k].centre);
        self.strike(self.clusters[k].centre);
        let cluster = &mut self.clusters[k];
        cluster.flash = cluster.flash.max(strength);
    }

    /// A bolt through `through`, from above the camera's view to below it, for a flavour that
    /// throws them.
    fn strike(&mut self, through: Vec3) {
        if !self.flavour.bolts {
            return;
        }

        // The copy of the point nearest the camera, since the world repeats.
        let (at, level) = match self.eye {
            Some((eye, _)) => {
                let off = through - eye;
                (eye + off - off.round(), eye.y)
            }
            None => (through, through.y),
        };

        let fall = Vec3::new(
            BOLT_LEAN * signed(&mut self.luck),
            -1.0,
            BOLT_LEAN * signed(&mut self.luck),
        );
        let above = (level + BOLT_SPAN - at.y).max(0.0);
        let below = (at.y - level + BOLT_SPAN).max(0.0);
        self.bolt = Some((at - fall * above, at + fall * below));
    }

    /// This step's bolt of lightning, from where to where, if one was thrown.
    pub fn bolt(&self) -> Option<(Vec3, Vec3)> {
        self.bolt
    }

    /// The cluster that went off flares, then gathers again at a new spot, leaving what it was to drift apart.
    fn burst(&mut self, k: usize, strength: f32) {
        self.gather_again(k);
        let cluster = &mut self.clusters[k];
        cluster.flash = cluster.flash.max(strength.min(1.2));
    }

    /// Ahead of the camera and out of sight when it's known, so the camera flies into it.
    fn gather_again(&mut self, k: usize) {
        let centre = match self.eye {
            Some((eye, forward)) => {
                let (first, second) = across(forward);
                let far = AHEAD.0 + (AHEAD.1 - AHEAD.0) * (0.5 + 0.5 * signed(&mut self.luck));
                let side = first * signed(&mut self.luck) + second * signed(&mut self.luck);
                let side = side.normalize_or(first)
                    * (self.flavour.clear + AHEAD_WIDE * side.length().min(1.0));
                let p = eye + forward * far + side;
                (p - p.round()).clamp(Vec3::splat(-EDGE), Vec3::splat(EDGE))
            }
            None => {
                let others: Vec<Vec3> = (0..CLUSTERS)
                    .filter(|&j| j != k)
                    .map(|j| self.clusters[j].centre)
                    .collect();
                spot(&mut self.luck, &others)
            }
        };
        let axis = unit(&mut self.luck);
        let seed = next(&mut self.luck);
        let kinds = self.flavour.kinds;
        let kind = kinds[(next(&mut self.luck) >> 8) as usize % kinds.len()];

        let cluster = &mut self.clusters[k];
        cluster.centre = centre;
        cluster.axis = axis;
        cluster.seed = seed;
        cluster.kind = kind;
        cluster.gathered = 0.0;
    }

    /// The cluster furthest behind the camera, once it's past `BEHIND` and isn't still flaring.
    fn left_behind(&self) -> Option<usize> {
        let (eye, forward) = self.eye?;
        (0..CLUSTERS)
            .filter(|&k| self.clusters[k].flash < 0.1)
            .map(|k| {
                let mut to = self.clusters[k].centre - eye;
                to -= to.round();
                (k, -to.dot(forward))
            })
            .filter(|&(_, behind)| behind > BEHIND)
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(k, _)| k)
    }

    pub fn splats(&self) -> [Splat; SLOTS] {
        std::array::from_fn(|k| {
            let cluster = &self.clusters[k];
            let high = k as f32 / (CLUSTERS - 1) as f32;
            let gathering = 0.25 + 0.75 * cluster.gathered;
            Splat {
                centre: cluster.centre,
                axis: cluster.axis,
                kind: cluster.kind,
                size: self.flavour.size.0 + (self.flavour.size.1 - self.flavour.size.0) * high,
                seed: cluster.seed,
                at: (k as f32 + 0.5) / CLUSTERS as f32,
                weight: self.shares[k] * gathering * (1.0 + POP_GATHER * cluster.flash),
                boost: cluster.flash,
            }
        })
    }

    pub fn blasts(&self) -> &Blasts {
        &self.blasts
    }
}

/// A fresh spot in reach, as far from the others as a dozen tries can find.
fn spot(luck: &mut u32, others: &[Vec3]) -> Vec3 {
    let mut best = (Vec3::ZERO, -1.0);
    for _ in 0..12 {
        let p = Vec3::new(signed(luck), signed(luck), signed(luck));
        if p.length() > 1.0 {
            continue;
        }
        let p = p * REACH;
        let room = others
            .iter()
            .map(|o| o.distance(p))
            .fold(f32::MAX, f32::min);
        if room > best.1 {
            best = (p, room);
        }
        if room > ROOM * 2.0 {
            break;
        }
    }
    best.0
}

fn across(axis: Vec3) -> (Vec3, Vec3) {
    let side = if axis.x.abs() > 0.9 { Vec3::Z } else { Vec3::X };
    let first = axis.cross(side).normalize_or(Vec3::Y);
    (first, axis.cross(first))
}

fn unit(luck: &mut u32) -> Vec3 {
    Vec3::new(signed(luck), signed(luck), signed(luck)).normalize_or(Vec3::Y)
}

fn signed(luck: &mut u32) -> f32 {
    (next(luck) >> 8) as f32 / (1u32 << 23) as f32 - 1.0
}

fn next(luck: &mut u32) -> u32 {
    *luck = hash(*luck);
    *luck
}

fn hash(v: u32) -> u32 {
    let mut v = v.wrapping_mul(747_796_405).wrapping_add(2_891_336_453);
    v ^= v >> 16;
    v = v.wrapping_mul(0x7feb_352d);
    v ^= v >> 15;
    v = v.wrapping_mul(0x846c_a68b);
    v ^ (v >> 16)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 60.0;

    fn playing() -> Hearing {
        Hearing {
            open: 1.0,
            playing: true,
            ..Hearing::default()
        }
    }

    #[test]
    fn the_clusters_start_apart_and_stay_in_reach() {
        let mut fission = Fission::default();
        let splats = fission.splats();
        for (a, sa) in splats.iter().enumerate() {
            for sb in &splats[a + 1..] {
                assert!(sa.centre.distance(sb.centre) > 0.08, "{sa:?} {sb:?}");
            }
        }

        let hearing = playing();
        for _ in 0..60 * 600 {
            fission.advance(&hearing, DT, DT);
            for splat in fission.splats() {
                assert!(splat.centre.abs().max_element() < 0.44, "{splat:?}");
            }
        }
    }

    #[test]
    fn a_loud_band_gathers_more_than_a_quiet_one() {
        let mut fission = Fission::default();
        let mut hearing = playing();
        hearing.energy[3] = 1.0;
        for _ in 0..60 * 4 {
            fission.advance(&hearing, DT, DT);
        }
        let splats = fission.splats();
        assert!(splats[3].weight > 2.0 * splats[4].weight, "{splats:?}");
    }

    #[test]
    fn a_blast_goes_off_at_its_bands_cluster_which_gathers_again_elsewhere() {
        let mut fission = Fission::default();
        let mut hearing = playing();
        hearing.energy = [0.5; BANDS];
        for _ in 0..60 * 20 {
            fission.advance(&hearing, DT, DT);
        }
        let before = fission.splats();
        hearing.energy[6] = 1.0;
        fission.advance(&hearing, DT, DT);
        assert!(fission.blasts().fresh() > 0.0);

        let blast = *fission.blasts().newest().unwrap();
        assert_eq!(blast.band, 6);
        assert!(blast.centre.distance(before[6].centre) < 0.01);

        let after = fission.splats();
        assert!(after[6].centre.distance(before[6].centre) > 0.05);
        assert!(after[6].boost > 0.5);
        assert!(after[6].centre.distance(before[6].centre) > 0.05);
    }

    #[test]
    fn a_beat_pops_a_cluster_where_it_is_and_never_holds_a_big_blast_back() {
        let mut fission = Fission::default();
        let mut hearing = playing();
        hearing.energy = [0.5; BANDS];
        hearing.energy[2] = 0.9;
        for _ in 0..60 * 20 {
            fission.advance(&hearing, DT, DT);
        }

        let before = fission.splats();
        hearing.kick = 0.6;
        fission.advance(&hearing, DT, DT);
        let popped = *fission.blasts().newest().unwrap();
        assert!(popped.beat, "{popped:?}");

        let after = fission.splats();
        let k = popped.band;
        assert!(after[k].centre.distance(before[k].centre) < 0.01);
        assert!(popped.centre.distance(before[k].centre) < 0.01);
        assert!(after[k].boost > 0.2 && after[k].weight > before[k].weight);

        hearing.kick = 0.0;
        hearing.energy[6] = 1.0;
        fission.advance(&hearing, DT, DT);
        let big = *fission.blasts().newest().unwrap();
        assert!(!big.beat && big.band == 6, "{big:?}");
    }

    #[test]
    fn pops_keep_their_distance() {
        let mut fission = Fission::default();
        let mut hearing = playing();
        hearing.energy = [0.4; BANDS];
        let mut pops = 0;
        for _ in 0..60 * 10 {
            hearing.kick = 0.6;
            fission.advance(&hearing, DT, DT);
            if fission.blasts().fresh() > 0.0 {
                pops += 1;
            }
        }
        assert!((25..=36).contains(&pops), "{pops}");
    }

    #[test]
    fn the_backdrop_sets_no_blast_off() {
        let mut fission = Fission::default();
        let mut hearing = Hearing {
            calm: true,
            ..playing()
        };
        for step in 0..60 * 30u32 {
            hearing.kick = if step.is_multiple_of(30) { 1.0 } else { 0.0 };
            hearing.energy = [if step % 20 < 3 { 1.0 } else { 0.1 }; BANDS];
            fission.advance(&hearing, DT, DT);
            assert_eq!(fission.blasts().fresh(), 0.0);
        }
    }

    #[test]
    fn with_the_camera_known_a_burst_gathers_ahead_and_out_of_sight() {
        let mut fission = Fission::default();
        let eye = Vec3::new(0.1, 0.0, 0.2);
        let forward = Vec3::new(0.0, 0.0, -1.0);
        fission.watch(eye, forward);
        for k in 0..CLUSTERS {
            fission.burst(k, 1.0);
            let mut to = fission.clusters[k].centre - eye;
            to -= to.round();
            assert!(to.dot(forward) > 0.3, "{k}: {to}");
            assert!(to.length() > AHEAD.0 - 0.1, "{k}: {to}");
            assert!(fission.clusters[k].centre.abs().max_element() <= EDGE + 1e-6);
        }
    }

    #[test]
    fn a_cluster_left_behind_gathers_again_ahead() {
        let mut fission = Fission::default();
        let eye = Vec3::ZERO;
        let forward = Vec3::new(1.0, 0.0, 0.0);
        fission.watch(eye, forward);
        fission.clusters[4].centre = Vec3::new(-0.35, 0.0, 0.0);
        let hearing = playing();
        for _ in 0..(RECYCLE * 60.0) as usize * 8 {
            fission.advance(&hearing, DT, DT);
        }
        let mut to = fission.clusters[4].centre - eye;
        to -= to.round();
        assert!(to.dot(forward) > 0.0, "{to}");
    }
}
