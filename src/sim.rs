//! The simulation: an incompressible gas on the grid, in the semi-Lagrangian
//! stable-fluids form, each stage a compute pass over the fields' 3D
//! textures, and four million particles the gas carries. A step advects,
//! injects and applies the forces, projects the velocity to be divergence
//! free, then moves the particles through it.
//!
//! There's no up. The jets the mode places each throw gas outward along
//! their own direction, as fast and as bright as their band is loud, and a
//! hit makes the bass jets flare. Curl noise and vorticity confinement
//! break each jet into curls once it's left the root, a slow swirl round a
//! tumbling axis winds them, and everything fades on a sphere well inside
//! the cube's faces, so the gas leaves through any side.
//!
//! Dispatches in one wgpu compute pass get no barrier between them, so each
//! dependent stage is its own pass. After [`Sim::step`] the newest state is
//! in `read()` of every pair.

use bytemuck::{Pod, Zeroable};
use glam::{Vec2, Vec3};

use crate::blasts::Blasts;
use crate::circuit::Circuit;
use crate::clock::{Clock, HOVERING};
use crate::drive::Drive;
use crate::fibres::Fibres;
use crate::fields::{Fields, MOTES, N, PARTICLES, SPARKS, SPHERE_RADIUS, Volume};
use crate::glow::{Bands, Glow, Hits};
use crate::gpu::Gpu;
use crate::hand::Touch;
use crate::head::Head;
use crate::loom::Loom;
use crate::mode::{
    MAX_EMITTERS, MAX_JETS, Mode, Moment, RIBBON_ROOT, RIBBONS, ROW_FLOOR, ROW_SOURCE,
};
use crate::theme::{Look, TrailColour, oklab};

/// The curl noise texture's cells a side. It tiles, so this only sets how
/// long before the pattern repeats.
const CURL_N: u32 = 64;

/// How much of a jet's loudness the level holds back when it's low. Up,
/// quiet passages dim every jet further; zero, the bands alone set them.
const LEVEL_SHARE: f32 = 0.35;

/// How far the orb's and the head's own glow sinks once the music stops.
/// The jets themselves stop throwing gas; up, the orb and the head go dark
/// with them; zero, they burn on as in a quiet passage.
const REST_DIM: f32 = 0.7;

/// How much of its fading the gas in flight is spared once the music stops,
/// so a paused scene drifts and dims for a good while instead of going in
/// two seconds. Up, a pause hangs on longer; at 1 it never fades.
const REST_LINGER: f32 = 0.9;
/// When a long pause starts to go dark after all, from and to, in seconds
/// stopped, and how much faster than at play it fades by the end, so a
/// paused scene is dark within a minute or so. Up on the last, sooner.
const REST_DARK: (f32, f32, f32) = (12.0, 40.0, 3.0);
/// The stretch of the rest's easing over which the jets stop throwing: from
/// the first, a share of the way into rest, to the second, when nothing more
/// leaves. At 1.2 s to 1/e that's a little under a second in to some four
/// seconds, so a pause thins the stream out rather than cutting it.
const REST_GOING: (f32, f32) = (0.15, 0.97);
/// How far into rest the particles a thinning stream would leave empty are
/// kept instead: a twentieth of the way, some sixty milliseconds after the
/// music stops, so a quiet passage still thins as it always did.
const REST_KEEP: f32 = 0.05;

/// How loud a jet has to be, as its energy, for it to take a full share of
/// the gas that leaves each step. Quieter, it throws less, and silence none:
/// the scene thins with the music instead of every jet sharing the same
/// stream out. A loud passage holds its jets over this, so it's drawn as
/// densely as it always was. Up, a medium passage thins too; down, only
/// near silence does.
const EMIT_FULL: f32 = 0.45;

/// How hard a silent band's source in the row still pushes its gas up and
/// glows at its foot, against a band at full. The source never stops while
/// music plays; what a hit changes is how hot the matter leaving it is.
const ROW_BASE: f32 = 0.35;

/// How long a hit's heat holds over what its jet throws after it, to 1/e in
/// seconds of the music's clock. Up, a hit's block is taller; down, the
/// column takes every flicker of its band as a stripe.
const BIRTH_HOLD: f32 = 0.12;

/// How the row's columns glow: a hit's matter stays lit for a second or two
/// as it climbs, cold matter hangs as dark smoke with a little of its
/// colour, and a new hit runs up a column in half a second.
const ROW_GLOW: Glow = Glow {
    cool: 1.6,
    floor: 0.12,
    chroma: 0.3,
    speed: 6.0,
    reach: 3.0,
    ramp: 0.5,
};

/// How the circuit's tracks glow: a newly laid stretch burns and fades in a
/// couple of seconds to a dim grey scaffold, which stays for most of a
/// minute of the music's clock, and a hit in a band runs light back along
/// its tracks at ten seconds of their age a second, fading out over the
/// stretch laid in the last several seconds. Up on the reach, a drop lights
/// the whole field; down, only the newest tracks answer.
const CIRCUIT_GLOW: Glow = Glow {
    cool: 2.0,
    floor: 0.08,
    chroma: 0.2,
    speed: 10.0,
    reach: 7.0,
    ramp: 0.3,
};

/// How far a jet's root wanders off its place at Emitter Drift's default,
/// in sides, and how far its direction tips, in radians; a gust or a flare
/// carries it further by [`DRIFT_HIT`] as a share.
const DRIFT: f32 = 0.008;
const DRIFT_TILT: f32 = 0.05;
const DRIFT_HIT: f32 = 1.5;

/// How long silence takes to count as rest, and music to end it, to 1/e in
/// seconds. Up, the jets swell slowly once the music stops; down, they jump.
const REST_EASE: f32 = 1.2;

/// How many steps a particle lives at most. Each step respawns one particle
/// in this many, so the whole buffer turns over every six seconds. Up, the
/// sheets are drawn out further along a jet and roll up before they go;
/// down, jets end short and every particle is young and straight.
const LIFETIME: u32 = 360;

/// A count of steps every scene's particle lifetime divides, so the ring
/// can wrap its count there whatever the scene.
const LIFETIMES: u32 = 2880;

/// The phrase's swell over which the looms spread from drawn in to their
/// widest, and how much more a loom's own third of the spectrum counts when
/// it picks the slice it folds on.
const LOOM_BUILD: (f32, f32) = (0.25, 0.75);
const LOOM_LEAD: f32 = 1.6;

/// How far along the look a note at the edge of a jet's slice walks its
/// gas's colour, in slices. At 2 a note at the slice's top takes about the
/// colour of the jet two up, so three notes of a chord inside one slice come
/// out as three of the look's colours. Up, a melody inside one jet runs
/// through more of the look; down, the trail keeps closer to its jet's own
/// colour and neighbouring notes blur into one.
const NOTE_WALK: f32 = 2.0;

/// How fast the phrase's swell follows the level, rising then falling, to
/// 1/e in seconds, and how long the mean it's held against looks back. The
/// difference is how far a passage sits above or below the music round it.
/// Shorter, the volume surges with each bar; longer, only with whole
/// sections.
const SURGE_EASE: (f32, f32) = (0.8, 2.5);
const SURGE_MEAN: f32 = 8.0;
/// How much a swell's level over the mean counts, before it's held to 1.
/// Up, a small rise in the music surges the volume to its full swing.
const SURGE_GAIN: f32 = 4.0;
/// How far a full swell lifts the stirring and the swirl above what the
/// music already gives them, as shares of it, at the middle of Beat Pulse.
/// A quiet passage after a loud one sinks them by as much. Up, the gas
/// churns harder in a loud phrase and goes glassy in a lull.
const BREATH_TURBULENCE: f32 = 0.6;
const BREATH_SWIRL: f32 = 0.35;

/// The kicks still travelling down the trails, at most. A fifth kick takes
/// the place of the faintest.
const WAVES: usize = 4;
/// How fast a kick's wave runs down the trails, in seconds of the gas's
/// age a second: at 2.5 it reaches gas a second old 0.4 s after the kick.
/// Up, it races to the trails' far ends; down, it crawls along behind the
/// gas the kick itself threw.
const WAVE_SPEED: f32 = 2.5;
/// How long a wave keeps its strength, to 1/e in seconds. Up, it carries on
/// to the oldest gas; down, it fades out near the roots.
const WAVE_LIFE: f32 = 0.9;
/// How far a hit on the kit's wave counts against a kick's.
const HIGH_WAVE: f32 = 0.5;
/// How hard a wave shoves the particles it passes along their way, in sides
/// a second squared at full strength and the middle of Beat Pulse. Up, the
/// trails surge forward as the wave passes and fold; zero, it only lights.
const WAVE_SHOVE: f32 = 1.2;

/// How far out of a blast's centre its jets leave, in sides, so their roots
/// sit round the fireball instead of in one point.
const BLAST_ROOT: f32 = 0.006;
/// How many sparks a full blast throws, against a full flare's.
const BLAST_SPARKS: f32 = 0.6;

/// How many sparks a full flare throws at the middle of Sparks. Up, a kick
/// bursts into a shower; down, a few glints. At 900 a busy passage kept a
/// few thousand alive round the roots, and they summed to white fans.
const SPARK_BURST: f32 = 220.0;
/// What a hit on the kit throws against a kick, as a share.
const HIGH_SPARKS: f32 = 0.35;
/// The longest a spark can last, in seconds, past which the pass that flies
/// them stops running once sparks are off: the slowest fades to nothing
/// well inside it.
const SPARK_LIFE: f32 = 3.0;

/// Every constant the simulation runs on. Lengths are in sides of the cube
/// and times in seconds, so they read the same at any `N`.
#[derive(Clone, Copy, Debug)]
pub struct Tuning {
    /// A jet's radius at its root, in sides. Wide, each jet leaves as a
    /// broad fan; narrow, a thin hard beam.
    pub jet_width: f32,
    /// How far out from its root a jet injects, in sides: how long the
    /// solid, bright part of the jet is before the gas takes over.
    pub jet_depth: f32,
    /// A jet's speed with its band silent, sides a second.
    pub jet_speed: f32,
    /// What its band at full adds to the speed. Up, loud jets reach the
    /// edge of the picture; down, they bloom close to the sphere.
    pub band_speed: f32,
    /// What a flare adds to the speed of the jets it lights.
    pub flare_speed: f32,
    /// The heat a jet at full holds its root at. Heat is what glows.
    pub jet_heat: f32,
    /// The smoke a jet at full holds its root at. Smoke is what the volume
    /// shows as haze between the particles' strands.
    pub jet_smoke: f32,
    /// How loud a jet is with no music, before its breathing.
    pub idle: f32,
    /// How fast the idle jets breathe, in radians a second.
    pub breath: f32,
    /// How fast the jets turn round on Ember's own clock, radians a second.
    pub drift: f32,
    /// How far the jets turn per unit of the phase, in radians.
    pub phase_turn: f32,

    /// The smallest pulse that flares.
    pub pulse_threshold: f32,
    /// How long a pulse holds off the next, to 1/e. A pulse fires only if
    /// it beats the earlier ones decayed over this, so a held pulse fires
    /// once.
    pub pulse_hold: f32,
    /// How long a flare lasts, to 1/e. Short is a flash at the root, long a
    /// surge that runs the jet's length.
    pub flare_time: f32,
    /// How far up the spectrum a pulse flares jets, 0..1. A third is the
    /// bass jets alone.
    pub flare_reach: f32,
    /// How far down from the top a hit on the kit flares jets, 0..1.
    pub high_flare_reach: f32,
    /// How bright a kit flare is against a kick's. Up, the top of the
    /// sphere answers the hats as hard as the bottom answers the kick; down,
    /// it's a glint at the roots.
    pub high_flare_share: f32,
    /// How hard a flare expands the gas at its root, in divergence a
    /// second. The pressure solve turns it into a push, so a hit throws gas
    /// out instead of only lighting it.
    pub expansion: f32,
    /// How long a hit's kick to the swirl and the turbulence lasts, to 1/e.
    pub kick_time: f32,

    /// How fast heat fades, a rate a second. Down, jets glow further out;
    /// up, only their roots shine.
    pub cooling: f32,
    /// How fast smoke thins, a rate a second. Sets how long trails last.
    pub density_decay: f32,
    /// Where the fade towards the cube's faces starts and where it's full,
    /// as distances from the centre in sides. Past the first everything
    /// thins faster, so nothing ever reaches a face.
    pub fade: (f32, f32),
    /// The extra fade at the second distance, a rate a second.
    pub fade_decay: f32,

    /// The swirl's speed at its radius with the mids silent, sides a
    /// second, round an axis that tumbles slowly.
    pub swirl_speed: f32,
    /// What the mids at full add to the swirl.
    pub mid_swirl: f32,
    /// What a hit's kick adds to the swirl.
    pub kick_swirl: f32,
    /// The swirl's radius: inside it the gas turns as a solid, outside it
    /// the speed falls off. In sides.
    pub swirl_radius: f32,
    /// How fast the gas takes up the swirl's speed, a rate a second.
    pub swirl_grip: f32,
    /// How fast the swirl's axis tumbles, radians a second.
    pub swirl_tumble: f32,
    /// Vorticity confinement with the highs silent: how hard small curls
    /// are fed back. Up, the plumes fold into tighter rolls.
    pub confinement: f32,
    /// What the highs at full add to the confinement.
    pub high_confinement: f32,
    /// How hard the curl noise stirs the gas, sides a second squared. Up,
    /// jets break into whipping ribbons sooner; zero, they stay smooth.
    pub turbulence: f32,
    /// What the highs at full add to the stirring.
    pub high_turbulence: f32,
    /// What a hit's kick adds to the stirring.
    pub kick_turbulence: f32,
    /// The stirring's feature size in sides: the width of a curl.
    pub turbulence_scale: f32,
    /// How fast the stirring's pattern drifts, in features a second.
    pub turbulence_rate: f32,
    /// How far from the root the stirring takes hold, in sides. Up, jets
    /// run straight longer before they break.
    pub calm_root: f32,
    /// Drag on all motion, a rate a second.
    pub velocity_decay: f32,
    /// The speed limit, sides a second.
    pub max_speed: f32,
    /// The most smoke a cell can hold.
    pub max_density: f32,
    /// The hottest a cell can get.
    pub max_heat: f32,
    /// Jacobi iterations in the pressure solve. Fewer is cheaper and lets
    /// the gas compress more.
    pub iterations: u32,

    /// How fast a particle takes up the gas's speed, a rate a second. Low,
    /// particles fly on ballistically past the curls; high, they trace the
    /// gas exactly.
    pub particle_drag: f32,
    /// How hard fine curl noise shakes the particles, sides a second. It
    /// adds the curls finer than the grid: up, sheets fray into hairs;
    /// down, they stay smooth to the grid's own folds.
    pub particle_turbulence: f32,
    /// The fine noise's feature size in sides.
    pub particle_scale: f32,
    /// How fast a particle dims, a rate a second, the same for all, so a
    /// sheet dims as one. Up, jets die near the root; down, they glow out
    /// to the fade.
    pub particle_decay: f32,

    /// How far across a jet reaches, in its widths, or 0 for no limit. A
    /// jet holds the gas it covers to at least its speed along it, which
    /// stops any gas there that runs against it, and its cover only fades
    /// across it, so with no limit it reaches some nine widths.
    pub jet_reach: f32,
    /// How far along the swirl's axis either way the swirl reaches before
    /// it fades out, in sides, or 0 for a swirl through the whole cube.
    pub swirl_height: f32,
    /// How fast the gas round the orb takes up the orb's own flow whole,
    /// across and out as well as round, a rate a second; 0 for none.
    pub orb_grip: f32,
    /// How far off the orb's skin that grip reaches, in sides, fading out.
    pub orb_shell: f32,
    /// How fast the orb's flow carries gas out, as a rate a second on its
    /// height above the skin.
    pub orb_peel: f32,
    /// How much of `orb_shell` the level at full takes away, 0..1, so a
    /// loud passage lets the gas go nearer the skin.
    pub level_release: f32,
    /// Whether the particles ride the gas exactly, stepped at the midpoint,
    /// in place of taking up its speed at `particle_drag`. A particle that
    /// lags the gas round a tight curve drifts out of it.
    pub particle_trace: bool,
    /// How much of a particle's motion across the circles of latitude round
    /// the orb is taken out, 0..1, and how far out from the orb's centre
    /// that reaches, in sides. 0 for none.
    pub latitude_hold: f32,
    pub latitude_reach: f32,
    /// How fast a full kick throws the gas round the orb's equator out, in
    /// sides a second, 0 for none.
    pub ring_speed: f32,

    /// How fast the drain draws the gas in, as convergence a second at its
    /// heart, 0 for none. The pressure solve feeds it from all round, so
    /// gas runs in towards it from across the volume.
    pub drain: f32,
    /// How far the drain reaches, in sides: off the sphere's skin, or with
    /// no sphere round its own centre.
    pub drain_reach: f32,
    /// How far below the centre along the swirl's axis the drain sits with
    /// no sphere, in sides.
    pub drain_depth: f32,
    /// How fast motes fall towards the drain, in sides a second, and the
    /// radius they're born at, in sides; no motes with a radius of 0. They
    /// are born over a sphere, or round a disc across the swirl's axis.
    pub mote_fall: f32,
    pub mote_radius: f32,
    pub mote_disc: bool,

    /// How much of a kick's shove down the trails the particles take, 0..1.
    /// A scene whose lines are rigid takes none, so a wave only lights them.
    pub wave_shove: f32,
    /// How much of the fade towards the faces the particles take, 0..1. A
    /// scene that repeats across its faces takes none, or every trace would
    /// dim where it crosses one.
    pub particle_fade: f32,
    /// Whether the volume repeats across its faces along x and z, so the
    /// particles that leave one come in at the other.
    pub wrap: bool,
    /// How many steps a particle lives at most, in place of [`LIFETIME`]. It
    /// has to divide [`LIFETIMES`]. Up, every step respawns fewer particles
    /// and each line lasts longer.
    pub lifetime: u32,
    /// How the scene's matter keeps the heat it's born with and lights
    /// again where its band is hit, or none for gas that glows by its
    /// energy alone. See `glow.rs`.
    pub glow: Option<Glow>,

    /// Whether the jets scene runs as the [`wormhole`], a jet's hold cut at
    /// a few widths and the scene retuned round it, in place of the tuning
    /// it shipped with. [`JETS_CUT`] unless a debug override says otherwise.
    pub jets_cut: bool,
}

/// Whether the jets scene runs with a jet's hold on the gas cut at a few
/// widths, as the wormhole, [`wormhole`]. Off, the jets run as they shipped
/// before it, where each jet's velocity floor reaches across a slab through
/// the whole volume and deletes any flow running against it. The wormhole
/// needs it on: with the floor uncut, the gas the hole draws in barely turns
/// round it (`examples/hole_flow.rs` measures a fifth of the spin past 0.21
/// sides), since every floor deletes the swirl crossing its slab.
pub const JETS_CUT: bool = true;

impl Default for Tuning {
    fn default() -> Tuning {
        Tuning {
            jet_width: 0.04,
            jet_depth: 0.08,
            jet_speed: 0.12,
            band_speed: 0.6,
            flare_speed: 0.5,
            jet_heat: 1.0,
            jet_smoke: 0.35,
            idle: 0.24,
            breath: 0.7,
            drift: 0.06,
            phase_turn: 0.12,

            pulse_threshold: 0.15,
            pulse_hold: 0.08,
            flare_time: 0.22,
            flare_reach: 0.36,
            // The top two of nine jets, the top three of the row's twelve.
            high_flare_reach: 0.28,
            high_flare_share: 0.6,
            expansion: 30.0,
            kick_time: 0.6,

            cooling: 0.6,
            density_decay: 0.4,
            fade: (0.38, 0.5),
            fade_decay: 6.0,

            swirl_speed: 0.02,
            mid_swirl: 0.06,
            kick_swirl: 0.08,
            swirl_radius: 0.2,
            swirl_grip: 1.0,
            swirl_tumble: 0.07,
            confinement: 2.5,
            high_confinement: 4.0,
            turbulence: 2.5,
            high_turbulence: 1.5,
            kick_turbulence: 2.5,
            turbulence_scale: 0.13,
            turbulence_rate: 0.5,
            calm_root: 0.1,
            velocity_decay: 0.6,
            max_speed: 2.0,
            max_density: 1.0,
            max_heat: 1.6,
            iterations: 30,

            particle_drag: 6.0,
            particle_turbulence: 0.015,
            particle_scale: 0.018,
            particle_decay: 0.3,

            jet_reach: 0.0,
            swirl_height: 0.0,
            orb_grip: 0.0,
            orb_shell: 0.0,
            orb_peel: 0.0,
            level_release: 0.0,
            particle_trace: false,
            latitude_hold: 0.0,
            latitude_reach: 0.0,
            ring_speed: 0.0,
            drain: 0.0,
            drain_reach: 0.0,
            drain_depth: 0.0,
            mote_fall: 0.0,
            mote_radius: 0.36,
            mote_disc: false,
            wave_shove: 1.0,
            particle_fade: 1.0,
            wrap: false,
            lifetime: LIFETIME,
            glow: None,

            jets_cut: JETS_CUT,
        }
    }
}

impl Tuning {
    /// The default tuning with the debug overrides the preview and the
    /// examples take from the environment: `EMBER_JETS_CUT=1` runs the jets
    /// as the [`wormhole`] and `EMBER_JETS_CUT=0` as they shipped, whatever
    /// [`JETS_CUT`] says. The renderer rox runs never calls this.
    pub fn from_env() -> Tuning {
        let mut tuning = Tuning::default();
        match std::env::var("EMBER_JETS_CUT").as_deref() {
            Ok("1") => tuning.jets_cut = true,
            Ok("0") => tuning.jets_cut = false,
            _ => {}
        }
        tuning
    }
}

/// A mode's take on the tuning. The row, and the jets unless they run on
/// [`jets_cut`], run on it as given; the others change what their scene
/// needs and keep the limits and the iterations, which the pipelines are
/// built on.
pub fn tuning_for(mode: Mode, base: Tuning) -> Tuning {
    match mode {
        Mode::Jets if base.jets_cut => wormhole(base),
        Mode::Jets => base,

        // A row of sources along the floor, one a band, each giving off gas
        // all the time while music plays: the column of gas over each is its
        // bar, lit by the heat its matter left with, and the smoke rolls up
        // and fills the frame above them.
        Mode::Row => Tuning {
            // A source's half width, so twelve stand side by side across the
            // floor as columns with a dark seam between, and how far up it
            // holds the gas to its rise before the gas takes over.
            jet_width: 0.017,
            jet_depth: 0.36,
            // How fast a column climbs with its band silent and at full. Up
            // on the second, a loud band's lit matter climbs higher before
            // it cools.
            jet_speed: 0.17,
            band_speed: 0.2,
            flare_speed: 0.25,
            // The haze over the columns. Up, the frame fogs; down, it's the
            // particles' strands alone.
            jet_heat: 0.6,
            jet_smoke: 0.3,
            density_decay: 0.28,
            cooling: 0.9,
            // How long the smoke lasts, a rate a second and at most, in
            // steps of the music's clock: twelve seconds, so it hangs and
            // folds above the row.
            particle_decay: 0.15,
            lifetime: 720,
            calm_root: 0.16,
            glow: Some(ROW_GLOW),
            // Wide slow curls and little fine noise, so the smoke folds in
            // smooth sheets instead of breaking into grain. Up on the
            // particles' noise, it reads grainy again, as it did at 0.015.
            turbulence: 1.1,
            turbulence_scale: 0.2,
            confinement: 1.4,
            high_confinement: 2.0,
            particle_turbulence: 0.004,
            ..base
        },

        // A whirlpool: the row's twelve bands round a ring, thrown round
        // it and in, a hard spin that's fastest at the middle, and a drain
        // under the middle that swallows what winds in, so the gas spirals
        // down a funnel.
        Mode::Vortex => Tuning {
            // Narrow and quick, so each band leaves the rim as its own arm
            // before the spin takes it.
            jet_width: 0.03,
            jet_depth: 0.06,
            jet_speed: 0.1,
            band_speed: 0.45,
            flare_speed: 0.6,
            // The spin at the core's edge; it falls off as one over the
            // radius past it, so the rim turns at a fifth of this. Up, the
            // arms wind tighter into the middle; down, they reach in nearly
            // straight.
            swirl_speed: 0.45,
            mid_swirl: 0.35,
            kick_swirl: 0.35,
            swirl_radius: 0.05,
            swirl_grip: 2.0,
            swirl_tumble: 0.0,
            // The spin stops this far above and below the disc, so it turns
            // as a whirlpool and not as a column through the cube.
            swirl_height: 0.16,
            jet_reach: 3.0,
            // How hard the drain swallows, how wide its mouth is and how far
            // under the middle. Up on the first, the arms race in and down;
            // down, they wind round the middle and pile up.
            drain: 25.0,
            drain_reach: 0.12,
            drain_depth: 0.16,
            // Debris round the rim, falling into the funnel.
            mote_fall: 0.02,
            mote_radius: 0.36,
            mote_disc: true,
            // Gentle stirring, so an arm holds together as a spiral all the
            // way in. Up, the arms tear into a field of smoke that hides the
            // whirl; down, they're smooth sweeps.
            // How long the arms' particles last, a rate a second. Down, an
            // arm reaches further round into the throat before it fades.
            particle_decay: 0.15,
            calm_root: 0.06,
            turbulence: 0.4,
            high_turbulence: 0.6,
            kick_turbulence: 1.2,
            confinement: 0.8,
            high_confinement: 1.2,
            velocity_decay: 0.5,
            cooling: 0.5,
            ..base
        },

        // Six heads drawing cords through still air: each lays a brush of
        // fine parallel strands behind it, the particles riding the gas
        // exactly so a cord keeps its line, a slow wide turn of the whole
        // volume that carries the cords round in arcs, and a little stirring
        // that frays the old cord into wisps.
        Mode::Ribbons => Tuning {
            // A cord's width at its head and how fast it leaves backwards.
            // Up on the width, the cords go to flat bands; down, threads.
            // Slow, so the head lays the cord down where it passes and the
            // air keeps it there: thrown back fast, each cord blew up into
            // a turbulent plume and the six plumes made one cloud.
            jet_width: 0.014,
            jet_depth: 0.035,
            jet_speed: 0.01,
            band_speed: 0.04,
            // Little heat and smoke in the grid: a cord is its particles,
            // and the grid's gas round them fogged six cords into one cloud.
            // Up, each cord trails a haze; down, it's a bare line.
            jet_heat: 0.3,
            jet_smoke: 0.1,
            // A kick only flicks the cords: at the shipped expansion every
            // kick blew each head's cord into a puff of smoke.
            expansion: 3.0,
            flare_speed: 0.12,
            // A kick lights every cord's head, not only the bass's.
            flare_reach: 1.5,
            // The wind: a slow turn round an axis that tumbles, wider than
            // the frame. Up, the cords sweep round the frame and back; down,
            // they lie where they were drawn.
            swirl_speed: 0.02,
            mid_swirl: 0.035,
            kick_swirl: 0.04,
            swirl_radius: 0.32,
            swirl_grip: 0.6,
            swirl_tumble: 0.05,
            jet_reach: 3.0,
            particle_trace: true,
            // A little stirring and no confinement: the particles ride the
            // gas exactly, so every curl the air holds bends the cords. Up,
            // the old cord frays into smoke and the brush's strands part;
            // down, it stays a line. At 0.05 the strands lay ruler straight.
            turbulence: 0.22,
            high_turbulence: 0.25,
            kick_turbulence: 0.5,
            confinement: 0.0,
            high_confinement: 0.3,
            particle_turbulence: 0.002,
            // How long a cord glows behind its head, rates a second. Down,
            // longer cords, up to the particles' six seconds.
            cooling: 0.35,
            density_decay: 0.25,
            particle_decay: 0.14,
            velocity_decay: 0.5,
            ..base
        },

        // The ribbons' orb with its gas held to the spin: a jet's hold ends a
        // few widths out, the spin ends short of the faces, the gas at the
        // skin turns with the orb and the particles ride it exactly, so
        // each band winds into a ring of its own.
        Mode::Rings => Tuning {
            // Narrow, and slower than the swirl at the skin, so each ribbon
            // leaves as a band and the spin winds it before it gets away.
            // Up, neighbouring rings on a hemisphere merge into one sheath;
            // down, each is a thin cord with dark either side.
            jet_width: 0.018,
            jet_depth: 0.05,
            jet_speed: 0.08,
            // What a loud band adds. Up, the rings carry further out
            // before the stirring takes them; down, they stay in a tight
            // coil round the orb.
            band_speed: 0.65,
            flare_speed: 0.9,
            // Up, the orb's spin is fierce even in a quiet passage; down,
            // the ribbons only wind when the mids come in.
            swirl_speed: 0.28,
            mid_swirl: 0.32,
            kick_swirl: 0.3,
            // Just outside the orb: the spin is fastest at its skin and
            // falls off beyond, which is what peels the ribbons away.
            swirl_radius: 0.12,
            swirl_grip: 5.0,
            swirl_tumble: 0.05,
            // A jet's hold on the gas ends three widths from its axis.
            // With none, each jet stopped the swirl dead across a slab
            // through the whole orb, wherever the swirl ran against it.
            jet_reach: 3.0,
            // The spin ends short of the cube's faces along its axis. Run
            // through to the faces, it sucked gas in down the axis from both
            // ends, onto the orb's poles and out round its equator, and the
            // ribbons left as streams in that plane.
            swirl_height: 0.2,
            // How hard the orb holds the gas at its skin to its spin, and
            // how far out the hold reaches before it lets go, in sides. Up
            // on the grip or the reach, every ribbon winds more turns before
            // it peels; down, they unwind into a spiral sooner.
            orb_grip: 30.0,
            orb_shell: 0.05,
            // How fast the orb lets its gas drift out, the further out the
            // faster. Up, the ribbons spiral away in a turn; down, they wrap
            // the orb tight for several.
            orb_peel: 0.2,
            // How much of the hold a loud passage lets go. Up, the rings
            // breathe out across the frame when the music swells and pull
            // back in when it thins; zero, they keep one size whatever plays.
            level_release: 0.9,
            // The particles ride the gas exactly. Taking up its speed at a
            // drag, they lagged it round the orb and were flung off the
            // ribbons they drew.
            particle_trace: true,
            // How much the particles near the orb keep to their latitude,
            // and how far out. Up, each band winds at its own latitude with
            // dark between and spirals off along its own cone; zero, the
            // orb's pump flattens every ribbon into one sheet round its
            // equator, which piles them into a white ring at the limb.
            latitude_hold: 1.0,
            latitude_reach: 0.3,
            // How fast a kick throws the gas round the equator out as a
            // ring. Up, the ring flies to the frame's edge; down, a kick
            // only swells the equator's coil. At half this it barely read
            // on real music.
            ring_speed: 0.9,
            // The ribbons stay smooth for this far off the orb before the
            // stirring takes them. Up, longer clean bands; down, they fray
            // on the skin.
            calm_root: 0.05,
            // How hard the stirring tears the ribbons. Up, what peels off
            // the orb frays into a haze that fills the frame; down, it
            // leaves as a strand that keeps its colour.
            turbulence: 1.0,
            high_turbulence: 0.5,
            kick_turbulence: 2.0,
            cooling: 0.7,
            ..base
        },

        // One source on the move. Its trail is the gas it leaves behind,
        // so the stirring is strong and the gas lasts, and every flare
        // bursts the whole head.
        Mode::Head => Tuning {
            jet_width: 0.028,
            jet_depth: 0.05,
            jet_speed: 0.14,
            band_speed: 0.6,
            flare_speed: 0.6,
            // A kick lights every strand, the top ones too.
            flare_reach: 1.5,
            // A gentle swirl round the tumbling axis, so the trail curls
            // as it folds rather than lying where it was dropped.
            swirl_speed: 0.02,
            mid_swirl: 0.03,
            kick_swirl: 0.04,
            swirl_radius: 0.3,
            // Up, the trail tears into curls sooner behind the head; down,
            // it lies as a smooth tube.
            turbulence: 2.5,
            high_turbulence: 2.0,
            kick_turbulence: 3.0,
            confinement: 3.5,
            // How long the trail glows, a rate a second. Down, it stays lit
            // further behind the head.
            cooling: 0.45,
            density_decay: 0.3,
            particle_decay: 0.3,
            ..base
        },

        // Rigid neon: the strands lie where the lead lays them and never
        // move, and the gas only glows round the lead and puffs on a hit.
        Mode::Loom => Tuning {
            // Each strand's own small jet, which together glow round the
            // band's end. Up on the heat, the lead burns in a halo.
            jet_width: 0.012,
            jet_depth: 0.02,
            jet_heat: 0.25,
            jet_smoke: 0.05,
            // A kick lights every strand, and a hit on the kit the top
            // third of them.
            flare_reach: 1.5,
            high_flare_reach: 0.4,
            // How fast the glow round the lead dies and how long the strands
            // stay lit, rates a second. Down on the last, the loom's old
            // folds hang on brighter behind the new.
            cooling: 1.4,
            density_decay: 0.6,
            particle_decay: 0.3,
            ..still(base)
        },

        // A field of traces in still air, repeating across its faces so
        // nothing dims at a face. No glow in the gas: the field is drawn
        // folded into a repeat smaller than the cube, which the gas isn't,
        // so the traces' heads burn by their newest particles alone.
        Mode::Circuit => Tuning {
            // How far round a head its sparks leave from, in sides.
            jet_width: 0.008,
            jet_heat: 0.0,
            jet_smoke: 0.0,
            // How fast a click's puff of glow dies, a rate a second. Down,
            // it hangs in the field.
            cooling: 1.6,
            density_decay: 0.8,
            flare_reach: 1.5,
            high_flare_reach: 0.4,
            // No fade inside the cube: it repeats, so a face is nowhere.
            fade: (0.9, 1.0),
            particle_fade: 0.0,
            wrap: true,
            // How long a trace stays lit, a rate a second, and at most, in
            // steps. Down on the rate, the old traces hang on brighter
            // behind the new; at twelve seconds the field fills where six
            // left it bare.
            // How fast a trace fades, next to nothing, and how long it lives
            // at most, in steps of the music's clock: the scaffold stays for
            // most of a minute and the glow dims it by age itself.
            particle_decay: 0.01,
            lifetime: 2880,
            glow: Some(CIRCUIT_GLOW),
            // A quiet head's bus still shows, faint. Up, the whole field
            // glows even in a lull; down, only the sounding bands' buses do.
            idle: 0.4,
            ..still(base)
        },

        // Strings in still air: no gas of their own, the fibres laid whole
        // along each string every step and gone in a moment, so what shows is
        // where each string is now, with a short blur behind a string that
        // moves.
        Mode::Fibres => Tuning {
            jet_heat: 0.0,
            jet_smoke: 0.0,
            // A kick lights the bass bundle, as it plucks it.
            flare_reach: 0.3,
            // How fast a laid fibre fades, a rate a second, and how long it
            // lives at most, in steps. Down on the first, a plucked string
            // leaves a longer smear of where it was.
            particle_decay: 6.0,
            lifetime: 120,
            ..still(base)
        },

        // Explosions: still air the blasts' shells shove about, a hot white
        // core that cools fast through the look's colours, and smoke that
        // lingers dark long after. The jets' speed and flare are the blasts'
        // own, set per jet, so the shared ones here are nothing.
        Mode::Blasts => Tuning {
            // A tongue's width at its root and how far it holds its fire.
            // Up on the first, each jet is a fat column; down, a dart.
            jet_width: 0.022,
            jet_depth: 0.035,
            jet_speed: 0.0,
            band_speed: 0.0,
            flare_speed: 0.0,
            // How hot a firing jet holds its root, and the smoke it lays.
            // Up on the heat, the tongues burn white further out.
            jet_heat: 1.5,
            jet_smoke: 0.55,
            // A firing jet's flare throws its root's gas out too, on top of
            // the shell.
            expansion: 25.0,
            // How fast the fire cools, and how long the smoke and the lit
            // particles last, rates a second. Up on the first, a fireball
            // goes to its colours and to smoke sooner; down on the second,
            // the smoke of old blasts fills the volume. Slow, so a blast's
            // matter hangs and cools after it rather than boiling away: at
            // 2.2, 0.16 and 1.4 it was gone in a moment.
            cooling: 0.55,
            density_decay: 0.08,
            particle_decay: 0.22,
            // Hardly any wind of its own: what moves the smoke is the blasts.
            swirl_speed: 0.008,
            mid_swirl: 0.01,
            kick_swirl: 0.0,
            swirl_radius: 0.3,
            // Gentle stirring and confinement, so a fireball rolls as it
            // grows and its smoke folds slowly as it hangs. At 3.0 and 5.0
            // every blast boiled into turbulence at once.
            turbulence: 1.0,
            high_turbulence: 0.4,
            kick_turbulence: 0.3,
            confinement: 2.2,
            high_confinement: 0.8,
            calm_root: 0.02,
            // The particles ride the gas exactly, so they draw the fireball's
            // rolling skin instead of flying off it as straight hairs.
            particle_trace: true,
            jet_reach: 3.0,
            // Drag, so a shell's push dies with the shell and what it threw
            // slows and hangs rather than coasting off.
            velocity_decay: 1.4,
            particle_turbulence: 0.01,
            ..base
        },

        // Puffs into still water: the plumes leave slow, the band's hits
        // throw them, and the smoke lasts so it billows and rolls instead
        // of dying.
        Mode::Ink => Tuning {
            jet_width: 0.05,
            jet_depth: 0.06,
            // Slow: dye let into still water blooms where it enters rather
            // than shooting across. At twice these, it read as jets.
            jet_speed: 0.012,
            band_speed: 0.2,
            flare_speed: 0.25,
            // A flare expands the root less, so a hit swells a plume instead
            // of punching it out.
            expansion: 12.0,
            // Smoke at the root, which is all this mode shows.
            jet_smoke: 0.5,
            // How long the ink lasts, a rate a second. Down, the volume
            // fills with old plumes; up, each puff is gone before it rolls.
            // Long, so layers from different bands build up and fold through
            // each other.
            density_decay: 0.07,
            cooling: 1.5,
            swirl_speed: 0.014,
            mid_swirl: 0.014,
            kick_swirl: 0.015,
            swirl_radius: 0.35,
            // Water folds smoothly and slowly: gentle wide curls drifting
            // slowly, confinement to keep the rolls, and thick drag so
            // nothing coasts.
            turbulence: 0.75,
            high_turbulence: 0.35,
            kick_turbulence: 0.6,
            confinement: 2.5,
            high_confinement: 1.2,
            turbulence_scale: 0.22,
            turbulence_rate: 0.15,
            velocity_decay: 0.7,
            // Slower than this the particles that wander off the plumes
            // hung round them as a cloud of specks.
            particle_decay: 0.12,
            particle_turbulence: 0.003,
            particle_drag: 3.0,
            // The ink fills the volume nearly to its faces.
            fade: (0.43, 0.5),
            // The dye's particles last as long as its smoke, for half a minute.
            lifetime: 1440,
            ..base
        },
    }
}

/// Still air, for the scenes that lay their particles as lines and fibres:
/// no push out of a jet, no swirl and no stirring, and the particles take
/// none of the gas, so what's laid keeps its shape and a kick's wave only
/// lights it. A jet's hold ends at three widths, so the still gas round one
/// head doesn't hold the others' still.
fn still(base: Tuning) -> Tuning {
    Tuning {
        jet_speed: 0.0,
        band_speed: 0.0,
        flare_speed: 0.0,
        expansion: 0.0,
        swirl_speed: 0.0,
        mid_swirl: 0.0,
        kick_swirl: 0.0,
        turbulence: 0.0,
        high_turbulence: 0.0,
        kick_turbulence: 0.0,
        confinement: 0.0,
        high_confinement: 0.0,
        jet_reach: 3.0,
        particle_drag: 0.0,
        particle_turbulence: 0.0,
        wave_shove: 0.0,
        ..base
    }
}

/// The jets with a jet's hold on the gas cut at three widths, retuned so
/// the scene keeps its framing and its feel. With the hold uncut, every jet
/// held a slab through the whole volume to at least its speed along it,
/// which deleted the flow running against it: the return flow between the
/// jets, and the curls the confinement and the stirring made out there.
/// Cut, that flow lives, the gas carries some three quarters more energy and
/// the jets entrain more and reach further, so what drives them comes down.
pub fn jets_cut(base: Tuning) -> Tuning {
    Tuning {
        // A jet's hold on the gas ends three widths from its axis.
        jet_reach: 3.0,
        // What a loud band adds to a jet's speed, down from 0.6: with the
        // return flow alive a loud jet carried its gas past the fade. Up,
        // the loud jets reach the frame's edge again; down, a drop moves
        // them less.
        band_speed: 0.5,
        // The stirring and the confinement, down from 2.5, 1.5 and 4.0:
        // the curls they make out between the jets now last, and at the
        // shipped strength the gas between the jets went to haze.
        // Up, more wisps and a fuller, foggier frame; down, smoother jets
        // with darker gaps.
        turbulence: 1.8,
        confinement: 2.0,
        high_confinement: 3.2,
        // Drag on all motion, up from 0.6, so the energy the cut frees
        // settles instead of piling up. Up, the gas stalls nearer the
        // sphere; down, it keeps rolling round the frame.
        velocity_decay: 0.85,
        ..base
    }
}

/// The jets as a wormhole: the cut tuning with a drain round the sphere, so
/// the gas the jets entrain between them runs back in and vanishes at the
/// skin, a slow spin close round it, and motes falling in.
pub fn wormhole(base: Tuning) -> Tuning {
    Tuning {
        // How hard the hole swallows and how far off its skin the sink
        // reaches. Up, the gas between the jets streams in visibly and the
        // jets' trails bend back towards the hole; down, it only drifts.
        drain: 7.0,
        drain_reach: 0.035,
        // A spin close round the hole: up, the trails near it wind round
        // before they leave; down, they leave straight.
        swirl_speed: 0.05,
        mid_swirl: 0.08,
        swirl_radius: 0.12,
        // Motes born at the frame's edge falling into the hole.
        mote_fall: 0.025,
        mote_radius: 0.42,
        ..jets_cut(base)
    }
}

/// How fast a ribbon's head turns up on a note at the top of its band's
/// slice, and down at its bottom, radians a second; and how long the note
/// it climbs by takes to follow the music, to 1/e in seconds. Up on the
/// first, a melody draws its own shape in the cord's height; down, the
/// cords wander as they like.
const CLIMB: f32 = 1.1;
const CLIMB_EASE: f32 = 0.25;

/// How long the orb's and the head's colour takes to follow where the music
/// sits on the spectrum, to 1/e in seconds. Down, it flickers between the
/// look's colours on every hit; up, it only turns with whole passages.
const SITS_EASE: f32 = 0.6;

/// How hard the orb burns with nothing playing, before rest lifts it, and
/// what the level and a flare add. Up on the first, the orb is a lamp even
/// in a quiet passage; up on the last, a kick flashes it.
const ORB_IDLE: f32 = 0.3;
const ORB_LEVEL: f32 = 0.45;
const ORB_FLARE: f32 = 0.6;

/// The head's core radius in sides, and how much its strength and a flare
/// swell it, as shares of itself. Up, the head reads as a ball; down, a
/// point of light.
const HEAD_CORE: f32 = 0.012;
const HEAD_SWELL: f32 = 0.8;
const HEAD_FLARE: f32 = 0.8;

/// How hard the head burns with nothing playing, 0..1. Up, it stays bright
/// through a break; down, it dims to an ember.
const HEAD_IDLE: f32 = 0.45;

/// What a mode's scene centres on, as the draw and the camera see it: the
/// orb or the head, where it is, how big, what colour it burns and
/// how hard.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Focus {
    /// Its centre, in sides from the cube's.
    pub centre: Vec3,
    /// Its radius in sides.
    pub radius: f32,
    /// The colour it burns, linear sRGB: the jets' colours weighted by how
    /// loud each is, so it takes the hue of where the music sits.
    pub colour: Vec3,
    /// How hard it burns, 0..1 and over on a flare.
    pub strength: f32,
}

/// A jet as the draw and the log see it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Emitter {
    /// Where it leaves from, in sides from the centre.
    pub origin: Vec3,
    /// The unit direction it throws along.
    pub direction: Vec3,
    /// How loud it is, 0..1, its flare added on top.
    pub energy: f32,
    /// Its colour, linear sRGB.
    pub colour: Vec3,
    /// How bright the gas it throws is against its energy, from how light
    /// its colour is in the look.
    pub glow: f32,
    /// How much of its colour's chroma the gas it throws takes, 1 for all
    /// of it.
    pub tint: f32,
}

/// The step's uniform, `Params` in `sim_common.wgsl`, in cells and cells a
/// second.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Params {
    n: u32,
    radius: f32,
    dt: f32,
    time: f32,

    count: u32,
    frame: u32,
    jet_width: f32,
    jet_depth: f32,

    jet_heat: f32,
    jet_smoke: f32,
    expansion: f32,
    cooling: f32,

    density_decay: f32,
    fade_from: f32,
    fade_to: f32,
    fade_decay: f32,

    confinement: f32,
    turbulence: f32,
    turbulence_scale: f32,
    turbulence_rate: f32,

    swirl_speed: f32,
    swirl_radius: f32,
    swirl_grip: f32,
    velocity_decay: f32,

    swirl_axis: [f32; 4],

    max_speed: f32,
    max_density: f32,
    max_heat: f32,
    calm_root: f32,

    particle_drag: f32,
    particle_turbulence: f32,
    particle_scale: f32,
    particle_decay: f32,

    lifetime: u32,
    particles: u32,
    fade_power: f32,
    /// How hard the sphere's cold skin kills gas that spreads over it.
    skin: f32,

    /// In widths, cells, a rate, cells and a rate: as the tuning's of the
    /// same names.
    jet_reach: f32,
    swirl_height: f32,
    orb_grip: f32,
    orb_shell: f32,
    orb_peel: f32,
    /// 1 when the particles ride the gas as tracers.
    trace: f32,
    /// A share and cells, as the tuning's of the same names.
    latitude_hold: f32,
    latitude_reach: f32,
    /// The kick's throw round the orb's equator, in cells a second.
    ring: f32,
    /// How hard the kicks' waves shove the particles, in sides a second
    /// squared at full strength.
    shove: f32,
    /// Which sparks start again this step: from `spark_start`, round the
    /// buffer, `spark_count` of them.
    spark_start: u32,
    spark_count: u32,

    /// The kicks still travelling down the trails, two to a vector: x and z
    /// how far along the gas's age each has reached, in seconds, y and w how
    /// strong it is now.
    waves: [[f32; 4]; 2],

    /// The drain and the motes, as `drain` and `motes` in `sim_common.wgsl`.
    drain: [f32; 4],
    motes: [f32; 4],

    /// The pointer's hand, as the fields of the same names in
    /// `sim_common.wgsl`, in cells and cells a second.
    poke: [f32; 4],
    sight: [f32; 4],
    hand: [f32; 4],
    stir: [f32; 4],
    touch: [f32; 4],
    /// How the jets seed, as `seed` in `sim_common.wgsl`.
    seed: [f32; 4],
    /// The flow the particles ride on top of the gas, and its curls, as
    /// `flow` and `flow_shape` in `sim_common.wgsl`.
    flow: [f32; 4],
    flow_shape: [f32; 4],

    /// xyz the origin in cells from the centre, w the energy.
    origins: [[f32; 4]; MAX_EMITTERS],
    /// xyz the direction, w the speed in cells a second.
    directions: [[f32; 4]; MAX_EMITTERS],
    /// xy the colour as Oklab's a and b, z the flare, w the jet's share of
    /// new particles.
    colours: [[f32; 4]; MAX_EMITTERS],
    /// Each jet's seeding: its note, its gust and its own clock.
    shapes: [[f32; 4]; MAX_EMITTERS],
    /// What the lines and the fibres seed from, as `trails` and `sides` in
    /// `sim_common.wgsl`.
    trails: [[f32; 4]; MAX_EMITTERS],
    sides: [[f32; 4]; MAX_EMITTERS],
    bends: [[f32; 4]; MAX_EMITTERS],
    /// y how bright each jet's gas leaves against its energy; x, z and w
    /// unused.
    extras: [[f32; 4]; MAX_EMITTERS],
    /// The blasts, as `blasts` and `blast_fire` in `sim_common.wgsl`.
    blasts: [[f32; 4]; crate::blasts::MOST],
    blast_fire: [[f32; 4]; crate::blasts::MOST],
    /// As `tempo` and `clock` in `sim_common.wgsl`.
    tempo: [f32; 4],
    clock: [f32; 4],
}

/// The stages in the order a step runs them, for the timings.
const STAGES: [&str; 9] = [
    "advect",
    "correct",
    "correct velocity",
    "curl",
    "forces",
    "divergence",
    "jacobi",
    "project",
    "particles",
];

struct Pipelines {
    advect: wgpu::ComputePipeline,
    correct: wgpu::ComputePipeline,
    correct_velocity: wgpu::ComputePipeline,
    curl: wgpu::ComputePipeline,
    forces: wgpu::ComputePipeline,
    divergence: wgpu::ComputePipeline,
    jacobi: wgpu::ComputePipeline,
    project: wgpu::ComputePipeline,
    particles: wgpu::ComputePipeline,
    sparks: wgpu::ComputePipeline,
    motes: wgpu::ComputePipeline,
}

/// GPU timestamps around every pass, when the device has them.
struct Timer {
    set: wgpu::QuerySet,
    resolve: wgpu::Buffer,
    read: wgpu::Buffer,
    count: u32,
}

pub struct Sim {
    gpu: Gpu,
    /// The tuning the sim was made with, and the mode's take on it.
    base: Tuning,
    tuning: Tuning,
    mode: Mode,
    pipelines: Pipelines,
    params: wgpu::Buffer,
    trilinear: wgpu::Sampler,
    repeat: wgpu::Sampler,
    _curl_texture: wgpu::Texture,
    curl_view: wgpu::TextureView,
    timer: Option<Timer>,

    /// The music's clock, which every motion and fading runs on, and how
    /// much it holds the time it hands the step.
    time: f64,
    clock: Clock,
    /// How far into the ring's next step the music's clock has run, whether
    /// the ring moved on this step, and the music's seconds since it last
    /// did, which the particles it lays this step cover.
    ring: f32,
    advanced: bool,
    lay: f32,
    frame: u32,
    trigger: Trigger,
    high_trigger: Trigger,
    /// Flares fired since the start, for the log: on the low jets, and on
    /// the high jets.
    fired: u64,
    high_fired: u64,
    /// The newest flare, decaying, and the newest on the high jets.
    flare: f32,
    high_flare: f32,
    /// A hit's kick to the swirl and the stirring, decaying.
    kick: f32,
    /// How far into rest the scene is, 0 with music and 1 after a while of
    /// silence.
    rest: f32,
    /// The colours the jets take by their place on the spectrum.
    look: Look,
    emitters: Vec<Emitter>,
    /// The swirl's axis this step.
    axis: Vec3,
    /// The head mode's head. It travels in every mode, so switching to the
    /// head picks it up mid-path.
    head: Head,
    /// The ribbons' heads, which travel in every mode as the head does, and
    /// the note each climbs by, eased.
    strands: [Head; RIBBONS],
    climbs: [f32; RIBBONS],
    focus: Option<Focus>,
    /// Where along the spectrum the music sits, 0..1, eased: the jets'
    /// places weighted by their energy squared.
    sits: f32,

    /// What colours the trails, how long they last against the tuning's, how
    /// hard the music pulses through the gas, and whether hits throw sparks.
    /// A sim starts as Ember drew before these were settings: by band, as
    /// long as tuned, no pulse and no sparks.
    trail: TrailColour,
    persistence: f32,
    beat: f32,
    sparks: f32,
    /// How far the jets' roots wander, 1 for Emitter Drift's default.
    drift: f32,
    /// The level eased to the phrase, and its longer mean.
    swell: f32,
    swell_mean: f32,
    /// The kicks travelling down the trails: seconds since each, and how
    /// strong it started.
    waves: [(f32, f32); WAVES],
    /// The next spark to start again, and how many start this step.
    spark_start: u32,
    spark_count: u32,
    /// Seconds until the last sparks thrown have surely burnt out.
    spark_life: f32,

    /// Each jet's seeding as it moves: its note eased, its gust, its own
    /// clock in radians, and its band last step, to tell a rise.
    shapes: [Shape; MAX_EMITTERS],
    /// What each jet seeds from in the scenes that lay lines or fibres, as
    /// the uniform's `trails` and `sides`, and how much of its energy it
    /// keeps: none for a branch that's dead or a burst that's done.
    seeds: Vec<Seed>,
    /// Across each ribbon's brush, carried along its head's turns, and where
    /// each ribbon left from last step.
    ribbon_sides: [Vec3; RIBBONS],
    ribbon_roots: [Vec3; RIBBONS],
    /// Each laid line's band, eased, which lights it.
    lines: [f32; MAX_EMITTERS],
    /// The loom, the circuit's heads and the fibres' bursts, each stepped
    /// while its scene is drawn and left where it was otherwise.
    looms: [Loom; crate::loom::LOOMS],
    circuit: Circuit,
    fibres: Fibres,
    blasts: Blasts,
    /// Seconds the music has been stopped, 0 while it plays.
    rested: f32,
    /// Each band's hits, which light the matter of a scene that glows, each
    /// jet's band, and how hot each jet's matter leaves it this step.
    hits: Hits,
    jet_bands: [usize; MAX_EMITTERS],
    births: [f32; MAX_EMITTERS],
    /// A kick's and a hit on the kit's strength the step each fired, else 0.
    kicked: (f32, f32),
    held_kick: f32,
    /// The pointer's hand this step, and how many of this step's new sparks
    /// leave from it.
    touch: Touch,
    poke_sparks: u32,
}

/// What a jet seeds from in the scenes that lay lines or fibres.
#[derive(Clone, Copy, Debug)]
struct Seed {
    trail: [f32; 4],
    side: [f32; 4],
    bend: [f32; 4],
    /// A multiple of the jet's energy, 0 for a jet that lays nothing.
    gain: f32,
    /// A blast's jet: its energy, flare and speed are the blast's own, in
    /// place of its band's.
    fire: Option<Fire>,
    /// Its share of the new particles in place of its energy's: as long as
    /// the stretch it laid this step, or for the fibres as fast as their tips
    /// still move.
    share: Option<f32>,
    /// How many sides of line it lays this step for its share: the stretch
    /// itself for a line, every fibre's for a burst.
    laying: f32,
}

impl Default for Seed {
    fn default() -> Seed {
        Seed {
            trail: [0.0; 4],
            side: [0.0; 4],
            bend: [0.0; 4],
            gain: 1.0,
            fire: None,
            share: None,
            laying: 0.0,
        }
    }
}

/// What a blast's jet fires with: its energy, its flare over that, and its
/// speed in sides a second.
#[derive(Clone, Copy, Debug)]
struct Fire {
    energy: f32,
    flare: f32,
    speed: f32,
}

/// How one jet's seed lines move, kept from step to step.
#[derive(Clone, Copy, Debug, Default)]
struct Shape {
    note: f32,
    gust: f32,
    clock: f64,
    band: f32,
}

/// How fast a jet's own clock runs, radians a second: at rest, and what its
/// band at full and a gust add. Its seed lines turn, breathe and bend on
/// it, so up, a loud jet's root churns through shapes; down, even a loud one
/// holds a shape for seconds.
const SHAPE_CLOCK: (f32, f32, f32) = (0.5, 0.8, 1.2);
/// How hard a rise in a jet's band kicks its gust, per unit of rise a
/// second, and how long the gust takes to die, to 1/e in seconds. A gust
/// gathers the jet's sheets into strands and throws them across the jet as
/// well as along it. Up on the first, any swell bursts the root into
/// filaments; down, only a flare does.
const GUST_RISE: f32 = 0.25;
const GUST_TIME: f32 = 0.3;
/// How long a jet's note takes to bend its seed lines, to 1/e in seconds.
const SHAPE_NOTE_EASE: f32 = 0.2;
/// How much of a jet's share of new particles a full gust adds, against
/// its energy's. Up, a burst is a thick puff of gas; zero, a gust only
/// reshapes the root.
const GUST_SHARE: f32 = 0.5;

impl Sim {
    pub fn new(gpu: &Gpu) -> Sim {
        Sim::with(gpu, Tuning::default(), Mode::default())
    }

    pub fn with_mode(gpu: &Gpu, mode: Mode) -> Sim {
        Sim::with(gpu, Tuning::default(), mode)
    }

    pub fn with(gpu: &Gpu, tuning: Tuning, mode: Mode) -> Sim {
        let common = include_str!("shaders/sim_common.wgsl");
        let pipeline =
            |label: &str, source: &str| gpu.compute(label, &format!("{common}\n{source}"), "main");
        let pipelines = Pipelines {
            advect: pipeline("sim advect", include_str!("shaders/sim_advect.wgsl")),
            // One correction for both fields, told which it's correcting
            // only for the bound it keeps the result in.
            correct: pipeline(
                "sim correct",
                &format!(
                    "const LIMIT: f32 = 2.0 * {:?};\n{}",
                    tuning.max_density.max(tuning.max_heat),
                    include_str!("shaders/sim_correct.wgsl")
                ),
            ),
            correct_velocity: pipeline(
                "sim correct velocity",
                &format!(
                    "const LIMIT: f32 = 2.0 * {:?};\n{}",
                    tuning.max_speed * N as f32,
                    include_str!("shaders/sim_correct.wgsl")
                ),
            ),
            curl: pipeline("sim curl", include_str!("shaders/sim_curl.wgsl")),
            forces: pipeline("sim forces", include_str!("shaders/sim_forces.wgsl")),
            divergence: pipeline(
                "sim divergence",
                include_str!("shaders/sim_divergence.wgsl"),
            ),
            jacobi: pipeline("sim jacobi", include_str!("shaders/sim_jacobi.wgsl")),
            project: pipeline("sim project", include_str!("shaders/sim_project.wgsl")),
            particles: pipeline("sim particles", include_str!("shaders/sim_particles.wgsl")),
            sparks: pipeline("sim sparks", include_str!("shaders/sim_sparks.wgsl")),
            motes: pipeline("sim motes", include_str!("shaders/sim_motes.wgsl")),
        };

        let trilinear = gpu.device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("sim trilinear"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let repeat = gpu.device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("sim repeat"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            address_mode_w: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let (curl_texture, curl_view) = curl_noise(gpu);

        let mut base = tuning;
        base.iterations = base.iterations.max(1);
        let tuning = tuning_for(mode, base);

        // Two timestamps a pass: six stages, the iterations, the
        // projection and the particles.
        let timer = gpu
            .device
            .features()
            .contains(wgpu::Features::TIMESTAMP_QUERY)
            .then(|| Timer::new(gpu, 2 * (8 + tuning.iterations)));

        Sim {
            gpu: gpu.clone(),
            base,
            tuning,
            mode,
            pipelines,
            params: gpu.uniform("sim params", &Params::zeroed()),
            trilinear,
            repeat,
            _curl_texture: curl_texture,
            curl_view,
            timer,
            time: 0.0,
            clock: Clock::default(),
            ring: 0.0,
            advanced: true,
            lay: 0.0,
            frame: 0,
            trigger: Trigger::default(),
            high_trigger: Trigger::default(),
            fired: 0,
            high_fired: 0,
            flare: 0.0,
            high_flare: 0.0,
            kick: 0.0,
            rest: 0.0,
            look: Look::DEFAULT,
            emitters: Vec::new(),
            axis: Vec3::Y,
            head: Head::default(),
            strands: std::array::from_fn(Head::strand),
            climbs: [0.0; RIBBONS],
            focus: None,
            sits: 0.5,
            trail: TrailColour::Band,
            persistence: 1.0,
            beat: 0.0,
            sparks: 0.0,
            drift: 0.0,
            swell: 0.0,
            swell_mean: 0.0,
            waves: [(0.0, 0.0); WAVES],
            spark_start: 0,
            spark_count: 0,
            spark_life: 0.0,
            shapes: [Shape::default(); MAX_EMITTERS],
            seeds: Vec::new(),
            ribbon_sides: [Vec3::Y; RIBBONS],
            ribbon_roots: [Vec3::ZERO; RIBBONS],
            lines: [0.0; MAX_EMITTERS],
            looms: std::array::from_fn(Loom::at),
            circuit: Circuit::default(),
            fibres: Fibres::default(),
            blasts: Blasts::default(),
            rested: 0.0,
            hits: Hits::default(),
            jet_bands: [0; MAX_EMITTERS],
            births: [0.0; MAX_EMITTERS],
            kicked: (0.0, 0.0),
            held_kick: 0.0,
            touch: Touch::default(),
            poke_sparks: 0,
        }
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// Draws `mode`'s scene from the next step on. The gas already in the
    /// grid stays and fades on the new mode's terms, so a switch is a
    /// handover, not a cut. The pipelines don't change: every mode's
    /// tuning keeps the same limits and iterations.
    pub fn set_mode(&mut self, mode: Mode) {
        self.mode = mode;
        self.retune();
    }

    fn retune(&mut self) {
        self.tuning = tuning_for(self.mode, self.base);
    }

    /// How the scene's matter glows and every jet's band's hits as the draw
    /// lights them, `glow::HITS` to a jet, or none for a scene whose gas
    /// glows by its energy alone.
    pub fn glow(&self) -> Option<(Glow, Vec<[f32; 4]>)> {
        let glow = self.tuning.glow?;
        Some((glow, self.hits.uniform(&self.jet_bands, self.time)))
    }

    /// How much the music holds the clock from the next step on: 0, the
    /// scene always runs at its own pace; 1, it moves only on the music.
    pub fn set_music_clock(&mut self, hold: f32) {
        self.clock.set_hold(hold);
    }

    /// How hard the blasts set off on the last step went, for the draw's
    /// flash: 0 when none did or another scene shows.
    pub fn blast_flash(&self) -> f32 {
        if self.mode == Mode::Blasts {
            self.blasts.fresh()
        } else {
            0.0
        }
    }

    /// How fast the music's clock ran on the last step, 0..1 of the wall's.
    pub fn pace(&self) -> f32 {
        self.clock.pace()
    }

    /// The unit axis the swirl turned round on the last step.
    pub fn axis(&self) -> Vec3 {
        self.axis
    }

    /// The tuning the current mode runs on.
    pub fn tuning(&self) -> Tuning {
        self.tuning
    }

    /// Changes the current mode's tuning in place, for instruments that
    /// switch one force off at a time. A change of mode puts the mode's own
    /// back. The iterations stay at most what the sim was made with, since
    /// the timer has room for that many passes.
    pub fn tune(&mut self, change: impl FnOnce(&mut Tuning)) {
        change(&mut self.tuning);
        self.tuning.iterations = self.tuning.iterations.clamp(1, self.base.iterations);
    }

    /// What the scene centres on, for the modes that have one.
    pub fn focus(&self) -> Option<Focus> {
        self.focus
    }

    /// The colours the jets give their gas from the next step on.
    pub fn set_look(&mut self, look: &Look) {
        self.look = *look;
    }

    /// What colours the gas the jets throw from the next step on: the note
    /// each jet hears as the gas leaves it, or the jet's own colour. Gas
    /// already in flight keeps the colour it left with.
    pub fn set_trail_colour(&mut self, trail: TrailColour) {
        self.trail = trail;
    }

    /// How long the trails last, as a multiple of the tuning's: the gas's
    /// heat, its smoke and the particles all fade at its inverse.
    pub fn set_persistence(&mut self, persistence: f32) {
        self.persistence = if persistence.is_finite() {
            persistence.clamp(0.25, 4.0)
        } else {
            1.0
        };
    }

    /// How hard a hit pulses down the trails and the volume breathes with
    /// the music's phrases: 0 for neither, 1 as designed.
    pub fn set_beat(&mut self, beat: f32) {
        self.beat = if beat.is_finite() {
            beat.clamp(0.0, 2.0)
        } else {
            0.0
        };
    }

    /// How many sparks hits throw from the next one on, 1 as tuned and 0
    /// for none. Sparks in flight fly on either way.
    pub fn set_sparks(&mut self, amount: f32) {
        self.sparks = if amount.is_finite() {
            amount.clamp(0.0, 2.0)
        } else {
            0.0
        };
    }

    /// How far the jets' roots wander as they throw: 0 for not at all, 1
    /// for Emitter Drift's default, 5 at most.
    pub fn set_emitter_drift(&mut self, amount: f32) {
        self.drift = if amount.is_finite() {
            amount.clamp(0.0, 5.0)
        } else {
            0.0
        };
    }

    /// What the pointer's hand does on the next step. With no pointer it's
    /// [`Touch::default`] and touches nothing.
    pub fn touch(&mut self, touch: Touch) {
        // Held to what the hand ever sends and a little over, whatever a
        // caller passes, so no pointer can push the gas past its limits.
        let numbers = [
            touch.reach,
            touch.depth,
            touch.burst,
            touch.puff,
            touch.eddy,
            touch.grip,
            touch.sparks,
            touch.hover,
        ];
        let sight = touch.sight.normalize_or_zero();
        let finite = numbers.iter().all(|n| n.is_finite())
            && touch.point.is_finite()
            && touch.stir.is_finite()
            && sight.length() > 0.5;
        self.touch = if finite {
            Touch {
                point: touch.point.clamp(Vec3::splat(-0.5), Vec3::splat(0.5)),
                sight,
                reach: touch.reach.clamp(0.0, 0.3),
                depth: touch.depth.clamp(0.0, 0.5),
                burst: touch.burst.clamp(0.0, 60.0),
                puff: touch.puff.clamp(0.0, 1.0),
                eddy: touch.eddy.clamp(0.0, 0.2),
                stir: touch.stir.clamp_length_max(1.5),
                grip: touch.grip.clamp(0.0, 20.0),
                sparks: touch.sparks.clamp(0.0, 500.0),
                hover: touch.hover.clamp(0.0, 1.0),
                ..touch
            }
        } else {
            Touch::default()
        };
    }

    /// The pointer's hand as the last step had it, for the draw's glow.
    pub fn touching(&self) -> Touch {
        self.touch
    }

    /// The kicks travelling down the trails as the draw lights them: two to
    /// a vector, how far along the gas's age each has reached in seconds
    /// and how strong it is now, at the Beat Pulse set.
    pub fn waves(&self) -> [[f32; 4]; 2] {
        let mut out = [[0.0; 4]; 2];
        for (i, &(since, strength)) in self.waves.iter().enumerate() {
            let at = &mut out[i / 2][2 * (i % 2)..2 * (i % 2) + 2];
            at[0] = since * WAVE_SPEED;
            at[1] = self.beat * strength * (-since / WAVE_LIFE).exp();
        }
        out
    }

    /// Where the particles' ring stands this step, 0 to the lifetime: a
    /// particle's age in steps is this less its index, round the ring.
    pub fn ring_step(&self) -> u32 {
        self.frame % self.tuning.lifetime
    }

    /// Whether the music has stopped long enough that the particles in
    /// flight are being held rather than respawned.
    pub fn resting(&self) -> bool {
        self.holding()
    }

    /// The steps a particle lives at most.
    pub fn lifetime(&self) -> u32 {
        self.tuning.lifetime
    }

    /// How much of what the jets throw while music plays they still throw:
    /// 1 while it plays, easing to none a couple of seconds after it stops,
    /// and none from then on, so a paused scene stops throwing outright
    /// instead of trailing off for ever.
    fn going(&self) -> f32 {
        1.0 - smoothstep(REST_GOING.0, REST_GOING.1, self.rest)
    }

    /// Whether the music has stopped long enough that nothing is thrown at
    /// all, so the particles already in flight are kept when the ring comes
    /// round to them instead of being spawned again as dead ones: a pause's
    /// gas lives on as long as it glows, not just the ring's few seconds.
    fn holding(&self) -> bool {
        // The fibres' strings are laid afresh every step and gone a moment
        // later, so held they'd vanish: they go on being laid, dimming.
        self.going() <= 0.0 && self.mode != Mode::Fibres
    }

    /// How much of its usual fading the gas does: all of it while music
    /// plays, and once it stops, less, so what was in flight drifts on and
    /// settles for a while before the scene goes dark. Up on the share, a
    /// pause goes dark sooner.
    fn lingering(&self) -> f32 {
        let dark = smoothstep(REST_DARK.0, REST_DARK.1, self.rested);
        (1.0 - REST_LINGER * self.rest) * (1.0 + REST_DARK.2 * dark)
    }

    /// How far the phrase sits above or below the music round it, -1..1.
    fn surge(&self) -> f32 {
        ((self.swell - self.swell_mean) * SURGE_GAIN).clamp(-1.0, 1.0)
    }

    /// The jets as they stood for the last step, at most [`MAX_EMITTERS`].
    pub fn emitters(&self) -> &[Emitter] {
        &self.emitters
    }

    /// How many flares have fired since the start.
    pub fn fired(&self) -> u64 {
        self.fired
    }

    /// How many of the high jets' flares have fired since the start.
    pub fn high_fired(&self) -> u64 {
        self.high_fired
    }

    /// The sphere's radius in sides in this mode, 0 for none.
    pub fn radius(&self) -> f32 {
        self.mode.sphere(SPHERE_RADIUS)
    }

    /// Advances the fields by `dt` seconds of the wall's time, as far as the
    /// music's clock lets it, and submits the work.
    pub fn step(&mut self, fields: &mut Fields, drive: &Drive, dt: f32) {
        // A hitch longer than this would trace too far in one go.
        let wall = if dt.is_finite() {
            dt.clamp(1.0 / 240.0, 1.0 / 20.0)
        } else {
            1.0 / 60.0
        };
        let drive = clean(drive);

        // What the music did this step, heard on the wall's time, and how
        // much of the wall's time it lets the scene run.
        let pace = self.listen(&drive, wall);
        let dt = wall * pace;
        self.time += f64::from(dt);
        self.lay += dt;

        // The ring of particles moves on a step for each step's worth of the
        // music's clock, so a particle's age, which its place in the ring
        // says, is the music's and a held scene keeps its gas as it was.
        self.ring += pace;
        self.advanced = self.ring >= 1.0;
        if self.advanced {
            self.ring = (self.ring - 1.0).min(1.0);
            self.frame = self.frame.wrapping_add(1);
            // The ring counts round by the lifetime, so the count wrapping
            // past u32 would jump it.
            if self.frame == u32::MAX - u32::MAX % LIFETIMES {
                self.frame = 0;
            }
        }

        self.move_emitters(&drive, dt, wall);
        let params = self.params(&drive, dt);
        self.gpu
            .queue
            .write_buffer(&self.params, 0, bytemuck::bytes_of(&params));

        // How hot this ring step's particles leave each jet, in the row the
        // particles born now find by their place in the ring. Held, the ring
        // keeps its particles and so their row too.
        if self.tuning.glow.is_some() && self.advanced && !self.holding() {
            let row = u64::from(self.frame % self.tuning.lifetime) * MAX_EMITTERS as u64 * 4;
            self.gpu
                .queue
                .write_buffer(&fields.births, row, bytemuck::cast_slice(&self.births));
        }
        if self.advanced {
            self.lay = 0.0;
        }

        // Stopped, there's nothing to move: every pass would write back what
        // it read.
        if dt <= 0.0 && !self.advanced {
            return;
        }

        let mut encoder = self.gpu.device.create_command_encoder(&Default::default());
        let uniform = || self.params.as_entire_binding();
        let mut slot = 0;

        // Velocity and smoke advect together, both along the old velocity,
        // each into a scratch volume first, for its correction.
        let group = self.gpu.bind(
            &self.pipelines.advect,
            &[
                uniform(),
                view(fields.velocity.read()),
                view(fields.smoke.read()),
                wgpu::BindingResource::Sampler(&self.trilinear),
                view(&fields.advected_velocity),
                view(&fields.advected),
            ],
        );
        self.dispatch(&mut encoder, &self.pipelines.advect, &group, &mut slot);

        // The correction traces the advected smoke back the other way and
        // puts back what the trilinear sampling blurred off, so plumes keep
        // their edges. It still reads the old velocity.
        let group = self.gpu.bind(
            &self.pipelines.correct,
            &[
                uniform(),
                view(fields.velocity.read()),
                view(fields.smoke.read()),
                view(&fields.advected),
                wgpu::BindingResource::Sampler(&self.trilinear),
                view(fields.smoke.write()),
            ],
        );
        self.dispatch(&mut encoder, &self.pipelines.correct, &group, &mut slot);

        // The velocity gets the same correction, so the small curls the
        // forces make aren't blurred away by the next step's sampling. Up
        // close they're what folds the sheets the particles draw.
        let group = self.gpu.bind(
            &self.pipelines.correct_velocity,
            &[
                uniform(),
                view(fields.velocity.read()),
                view(fields.velocity.read()),
                view(&fields.advected_velocity),
                wgpu::BindingResource::Sampler(&self.trilinear),
                view(fields.velocity.write()),
            ],
        );
        self.dispatch(
            &mut encoder,
            &self.pipelines.correct_velocity,
            &group,
            &mut slot,
        );
        fields.velocity.swap();
        fields.smoke.swap();

        // The curl's strength goes in the divergence pair, which the forces
        // read and the divergence pass then overwrites.
        let group = self.gpu.bind(
            &self.pipelines.curl,
            &[
                uniform(),
                view(fields.velocity.read()),
                view(fields.divergence.write()),
            ],
        );
        self.dispatch(&mut encoder, &self.pipelines.curl, &group, &mut slot);
        fields.divergence.swap();

        let group = self.gpu.bind(
            &self.pipelines.forces,
            &[
                uniform(),
                view(fields.velocity.read()),
                view(fields.smoke.read()),
                view(fields.divergence.read()),
                wgpu::BindingResource::TextureView(&self.curl_view),
                wgpu::BindingResource::Sampler(&self.repeat),
                view(fields.velocity.write()),
                view(fields.smoke.write()),
            ],
        );
        self.dispatch(&mut encoder, &self.pipelines.forces, &group, &mut slot);
        fields.velocity.swap();
        fields.smoke.swap();

        let group = self.gpu.bind(
            &self.pipelines.divergence,
            &[
                uniform(),
                view(fields.velocity.read()),
                view(fields.divergence.write()),
            ],
        );
        self.dispatch(&mut encoder, &self.pipelines.divergence, &group, &mut slot);
        fields.divergence.swap();

        // The solve starts from the last step's pressure. The iterations
        // alternate between two bind groups, so those are built once.
        let jacobi = |fields: &Fields| {
            self.gpu.bind(
                &self.pipelines.jacobi,
                &[
                    uniform(),
                    view(fields.pressure.read()),
                    view(fields.divergence.read()),
                    view(fields.pressure.write()),
                ],
            )
        };
        let even = jacobi(fields);
        fields.pressure.swap();
        let odd = jacobi(fields);
        fields.pressure.swap();

        for i in 0..self.tuning.iterations {
            let group = if i.is_multiple_of(2) { &even } else { &odd };
            self.dispatch(&mut encoder, &self.pipelines.jacobi, group, &mut slot);
            fields.pressure.swap();
        }

        let group = self.gpu.bind(
            &self.pipelines.project,
            &[
                uniform(),
                view(fields.velocity.read()),
                view(fields.pressure.read()),
                view(fields.velocity.write()),
            ],
        );
        self.dispatch(&mut encoder, &self.pipelines.project, &group, &mut slot);
        fields.velocity.swap();

        // The particles ride the velocity the step ends on.
        let group = self.gpu.bind(
            &self.pipelines.particles,
            &[
                uniform(),
                view(fields.velocity.read()),
                wgpu::BindingResource::Sampler(&self.trilinear),
                wgpu::BindingResource::TextureView(&self.curl_view),
                wgpu::BindingResource::Sampler(&self.repeat),
                fields.particles.as_entire_binding(),
            ],
        );
        // The sparks fly in the same pass: they write a buffer of their own
        // and read only the velocity. Off, they cost nothing.
        let sparks = self.sparks_flying().then(|| {
            self.gpu.bind(
                &self.pipelines.sparks,
                &[
                    uniform(),
                    view(fields.velocity.read()),
                    wgpu::BindingResource::Sampler(&self.trilinear),
                    fields.sparks.as_entire_binding(),
                ],
            )
        });
        let motes = self.motes_fly().then(|| {
            self.gpu.bind(
                &self.pipelines.motes,
                &[
                    uniform(),
                    view(fields.velocity.read()),
                    wgpu::BindingResource::Sampler(&self.trilinear),
                    fields.motes.as_entire_binding(),
                ],
            )
        });
        self.dispatch_particles(
            &mut encoder,
            &group,
            sparks.as_ref(),
            motes.as_ref(),
            &mut slot,
        );
        self.spark_start = (self.spark_start + self.spark_count) % SPARKS;

        if let Some(timer) = &self.timer {
            timer.record(&mut encoder);
        }
        self.gpu.queue.submit([encoder.finish()]);
    }

    /// The GPU time of each stage of the last step in milliseconds, the
    /// Jacobi iterations summed, and the whole step from its first pass's
    /// start to its last pass's end. Waits for the GPU. `None` when the
    /// device has no timestamp queries.
    pub fn timings(&self) -> Option<(Vec<(&'static str, f64)>, f64)> {
        let timer = self.timer.as_ref()?;
        let ticks = timer.read(&self.gpu)?;
        let period = f64::from(self.gpu.queue.get_timestamp_period());
        let ms = |begin: u64, end: u64| end.saturating_sub(begin) as f64 * period / 1e6;
        let pass = |i: usize| ms(ticks[2 * i], ticks[2 * i + 1]);

        let iterations = self.tuning.iterations as usize;
        let mut stages: Vec<(&'static str, f64)> = STAGES[..6]
            .iter()
            .enumerate()
            .map(|(i, &name)| (name, pass(i)))
            .collect();
        stages.push((STAGES[6], (6..6 + iterations).map(pass).sum()));
        stages.push((STAGES[7], pass(6 + iterations)));
        stages.push((STAGES[8], pass(7 + iterations)));

        let total = ms(ticks[0], ticks[ticks.len() - 1]);
        Some((stages, total))
    }

    fn begin<'a>(
        &self,
        encoder: &'a mut wgpu::CommandEncoder,
        slot: &mut u32,
    ) -> wgpu::ComputePass<'a> {
        let timestamp_writes = self
            .timer
            .as_ref()
            .map(|timer| wgpu::ComputePassTimestampWrites {
                query_set: &timer.set,
                beginning_of_pass_write_index: Some(2 * *slot),
                end_of_pass_write_index: Some(2 * *slot + 1),
            });
        *slot += 1;

        encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: None,
            timestamp_writes,
        })
    }

    fn dispatch(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        pipeline: &wgpu::ComputePipeline,
        group: &wgpu::BindGroup,
        slot: &mut u32,
    ) {
        let mut pass = self.begin(encoder, slot);
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, group, &[]);
        pass.dispatch_workgroups(N / 4, N / 4, N / 4);
    }

    fn dispatch_particles(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        group: &wgpu::BindGroup,
        sparks: Option<&wgpu::BindGroup>,
        motes: Option<&wgpu::BindGroup>,
        slot: &mut u32,
    ) {
        let mut pass = self.begin(encoder, slot);
        pass.set_pipeline(&self.pipelines.particles);
        pass.set_bind_group(0, group, &[]);
        pass.dispatch_workgroups(PARTICLES.div_ceil(256), 1, 1);

        if let Some(sparks) = sparks {
            pass.set_pipeline(&self.pipelines.sparks);
            pass.set_bind_group(0, sparks, &[]);
            pass.dispatch_workgroups(SPARKS.div_ceil(256), 1, 1);
        }
        if let Some(motes) = motes {
            pass.set_pipeline(&self.pipelines.motes);
            pass.set_bind_group(0, motes, &[]);
            pass.dispatch_workgroups(MOTES.div_ceil(256), 1, 1);
        }
    }

    /// Whether the scene has motes drifting into its hole.
    pub fn motes_fly(&self) -> bool {
        self.tuning.mote_radius > 0.0
    }

    /// Whether any spark may be in flight: they're on, or one thrown before
    /// they went off hasn't burnt out yet.
    pub fn sparks_flying(&self) -> bool {
        self.sparks > 0.0 || self.spark_life > 0.0
    }

    /// Hears the music over `wall` seconds of the wall's time: whether it
    /// plays, its kicks and hits, which fire the flares and the sparks, and
    /// its phrase. Says how fast the music's clock runs this step.
    fn listen(&mut self, drive: &Drive, wall: f32) -> f32 {
        let tuning = self.tuning;
        let dt = wall;

        // Whether a kick or a hit on the kit fires: the flares, waves and
        // sparks it sets off follow in the step, on the music's clock.
        let kicked = if self.trigger.fires(drive.pulse, &tuning, dt) {
            drive.pulse
        } else {
            0.0
        };
        let high_kicked = if self.high_trigger.fires(drive.high_pulse, &tuning, dt) {
            drive.high_pulse
        } else {
            0.0
        };
        self.kicked = (kicked, high_kicked);

        // The phrase's swell, which the stirring and the swirl breathe with.
        let toward = |from: f32, to: f32, tau: f32| from + (to - from) * (1.0 - (-dt / tau).exp());
        let rise = if drive.level > self.swell {
            SURGE_EASE.0
        } else {
            SURGE_EASE.1
        };
        self.swell = toward(self.swell, drive.level, rise);
        self.swell_mean = toward(self.swell_mean, self.swell, SURGE_MEAN);

        // Rest is music stopped, when rox says. An older rox doesn't, and
        // there it's every signal at nothing, not a quiet passage.
        let silent = match drive.playing {
            Some(playing) => !playing,
            None => {
                drive.level < 0.01
                    && drive.low < 0.01
                    && drive.mid < 0.01
                    && drive.high < 0.01
                    && drive.pulse <= 0.0
            }
        };
        let target = if silent { 1.0 } else { 0.0 };
        self.rest += (target - self.rest) * (1.0 - (-dt / REST_EASE).exp());
        self.rested = if silent {
            (self.rested + dt).min(3600.0)
        } else {
            0.0
        };

        // Each band's hits, which light the matter of a scene that glows and
        // step the music's clock on.
        let level = 1.0 - LEVEL_SHARE + LEVEL_SHARE * drive.level;
        let mut bands = Bands {
            kick: kicked,
            high: high_kicked,
            ..Bands::default()
        };
        for b in 0..MAX_JETS {
            let at = (b as f32 + 0.5) / MAX_JETS as f32;
            bands.energy[b] = drive.energy(at) * level;
            let lab = oklab(self.look.jet(at));
            bands.ab[b] = [lab.y, lab.z];
        }
        let struck = self.hits.listen(&bands, self.time, wall);

        // A hit steps the clock on as far as the music opens the scene, so
        // a soft bed of sound barely moves it.
        let open = drive.open.clamp(0.0, 1.0);
        let touch = self.touch;
        let hand = if touch.reach <= 0.0 {
            0.0
        } else if touch.grip > 0.0 || touch.sparks > 0.0 || touch.burst > 0.0 {
            1.0
        } else {
            HOVERING * touch.hover
        };
        let heard = crate::clock::Heard {
            going: self.going(),
            open,
            hit: struck.max(kicked).max(high_kicked) * (0.3 + 0.7 * open),
            hand,
        };
        self.clock.advance(&heard, wall)
    }

    /// Places the jets for this step, `dt` seconds on the music's clock and
    /// `wall` on the wall's, and lights them from their bands.
    fn move_emitters(&mut self, drive: &Drive, dt: f32, wall: f32) {
        let tuning = self.tuning;
        let (kicked, high_kicked) = self.kicked;

        let decay = (-dt / tuning.flare_time.max(1e-3)).exp();
        self.flare *= decay;
        self.high_flare *= decay;
        self.kick *= (-dt / tuning.kick_time.max(1e-3)).exp();
        for wave in &mut self.waves {
            wave.0 += dt;
        }
        self.spark_life = (self.spark_life - dt).max(0.0);
        self.spark_count = 0;

        if kicked > 0.0 {
            self.fired += 1;
            self.flare = self.flare.max(kicked);
            self.kick = self.kick.max(kicked);
            self.throw(kicked, 1.0);
        }
        if high_kicked > 0.0 {
            self.high_fired += 1;
            self.high_flare = self.high_flare.max(high_kicked * tuning.high_flare_share);
            self.throw(high_kicked, HIGH_WAVE);
        }

        // A click throws a spray of sparks of its own, as many as Sparks
        // says, the first of this step's run.
        self.poke_sparks = 0;
        if self.touch.sparks > 0.0 && self.sparks > 0.0 {
            let spare = SPARKS - self.spark_count;
            self.poke_sparks = ((self.touch.sparks * self.sparks) as u32).min(spare);
            self.spark_count += self.poke_sparks;
            self.spark_life = SPARK_LIFE;
        }

        // The turn wraps in f64 so hours of play keep it exact.
        let turn = (self.time * f64::from(tuning.drift)
            + f64::from(drive.phase) * f64::from(tuning.phase_turn))
        .rem_euclid(std::f64::consts::TAU) as f32;
        let clock = (self.time % 3600.0) as f32;
        self.axis = self.mode.axis(self.time as f32, tuning.swirl_tumble);

        // The head burns with the level and the low end, and a kick swells
        // it at once.
        let music = 0.5 * drive.level + 0.5 * drive.energy(0.1);
        self.head.advance((music + 0.5 * self.flare).min(1.0), dt);

        // Each ribbon's head runs with its band and climbs with the note in
        // it, eased so a trill doesn't shake the cord.
        let ease = 1.0 - (-dt / CLIMB_EASE).exp();
        for (k, strand) in self.strands.iter_mut().enumerate() {
            let at = (k as f32 + 0.5) / RIBBONS as f32;
            let note = drive.note(at) * drive.energy(at).sqrt();
            self.climbs[k] += (note - self.climbs[k]) * ease;
            let band = drive.energy(at) * (1.0 - LEVEL_SHARE + LEVEL_SHARE * drive.level);
            strand.advance_climbing(band, CLIMB * self.climbs[k], dt);
        }

        let mut moment = Moment {
            turn,
            clock,
            radius: self.radius(),
            axis: self.axis,
            head: self.head.position,
            heading: self.head.heading,
            strands: self.strands.map(|h| h.position),
            strand_headings: self.strands.map(|h| h.heading),
            ..Moment::default()
        };
        self.seeds.clear();
        self.ribbon_seeds();
        self.scene_tips(&mut moment, drive, (kicked, high_kicked), dt, wall);

        self.emitters.clear();
        let (mut placed, mut weights) = (0.0, 0.0);
        for (i, place) in self
            .mode
            .places(&moment)
            .into_iter()
            .take(MAX_EMITTERS)
            .enumerate()
        {
            // Under quiet music each jet breathes on its own slow clock, dim
            // but alive, as far as the music opens the scene: in silence or
            // stopped it throws nothing, and the gas in flight plays out.
            let breath = 0.65 + 0.35 * (clock * tuning.breath + i as f32 * 2.4).sin();
            let idle = tuning.idle * breath * drive.open * self.going();
            // The level scales every jet, so a quiet passage reads quiet
            // whatever its bands do in their own ranges.
            let mut band = drive.energy(place.at) * (1.0 - LEVEL_SHARE + LEVEL_SHARE * drive.level);
            if matches!(self.mode, Mode::Ribbons | Mode::Loom | Mode::Circuit) {
                let eased = &mut self.lines[i];
                *eased += (band - *eased) * (1.0 - (-dt / LINE_EASE).exp());
                band = *eased;
            }
            // A source of the row never stops while music plays: its band
            // sets how hot what leaves it is, not whether anything does.
            let (energy, light, tint) = if self.mode == Mode::Row {
                (
                    (ROW_BASE + (1.0 - ROW_BASE) * band) * self.going(),
                    1.0,
                    1.0,
                )
            } else if self.mode == Mode::Fibres {
                // The strings are the scene's structure, so they hang there
                // dimly however quiet it gets, and fade out only in a long
                // pause.
                let dim = 1.0 - smoothstep(REST_DARK.0, REST_DARK.1, self.rested);
                let lit = idle + (1.0 - idle) * band;
                (lit.max(FIBRE_FLOOR * dim), 1.0, 1.0)
            } else {
                (idle + (1.0 - idle) * band, 1.0, 1.0)
            };

            // A flare lights the jets low on the spectrum, fading out above
            // its reach, and a kit flare the jets at the top, fading out
            // below its own.
            let reach = 1.0 - smoothstep(0.6 * tuning.flare_reach, tuning.flare_reach, place.at);
            let high_reach = smoothstep(
                1.0 - tuning.high_flare_reach,
                1.0 - 0.6 * tuning.high_flare_reach,
                place.at,
            );
            let flare = (self.flare * reach).max(self.high_flare * high_reach);
            let mut place = self.mode.steer(place, &moment, band, flare);

            // The jet's seeding moves on: a rise in its band kicks a gust,
            // its note bends its seed lines, and its clock runs with it. A
            // rise is heard on the wall's time, or the music's clock slowing
            // would make every rise look sudden.
            let shape = &mut self.shapes[i];
            let rise = (band - shape.band).max(0.0) / wall;
            shape.band = band;
            shape.gust = (shape.gust * (-wall / GUST_TIME).exp()).max((rise * GUST_RISE).min(1.0));
            shape.note +=
                (drive.note(place.at) - shape.note) * (1.0 - (-wall / SHAPE_NOTE_EASE).exp());
            let rate = SHAPE_CLOCK.0
                + SHAPE_CLOCK.1 * band
                + SHAPE_CLOCK.2 * shape.gust.max(flare.min(1.0));
            shape.clock =
                (shape.clock + f64::from(rate * dt)).rem_euclid(1e4 * std::f64::consts::TAU);

            // The root wanders off its place on the jet's own clock, which
            // runs faster the louder it is, and further on a gust or a flare.
            let wander = self.drift * drift_share(self.mode);
            if wander > 0.0 {
                let (first, second) = across(place.direction);
                let k = shape.clock as f32;
                let f = i as f32;
                let x = (k * 0.9 + f * 2.1).sin() + 0.5 * (k * 2.3 + f * 0.7).sin();
                let y = (k * 0.7 + f * 1.3).cos() + 0.5 * (k * 1.9 + f * 3.1).sin();
                // The two sines reach 1.5 together, so a wander at its
                // widest is the drift's whole reach.
                let reach = wander * (1.0 + DRIFT_HIT * shape.gust.max(flare.min(1.0))) / 1.5;
                let off = first * x + second * y;
                place.origin += off * DRIFT * reach;
                place.direction = (place.direction + off * DRIFT_TILT * reach).normalize();
            }
            let weight = band * band + 1e-4;
            placed += place.at * weight;
            weights += weight;

            let colour = match self.trail {
                TrailColour::Band => self.look.jet(place.at),
                TrailColour::Note => self.look.note(
                    place.at,
                    drive.note(place.at),
                    NOTE_WALK / self.mode.jets() as f32,
                ),
            };
            // A dead branch or a finished burst lays nothing, and a blast's
            // jet fires as its blast says.
            let gain = self.seeds.get(i).map_or(1.0, |seed| seed.gain);
            let (energy, flare) = match self.seeds.get(i).and_then(|seed| seed.fire) {
                Some(fire) => (fire.energy, fire.flare),
                None => (energy, flare),
            };
            // Each jet's band, whose hits light its matter, and how hot what
            // it throws now leaves.
            self.jet_bands[i] = ((place.at * MAX_JETS as f32) as usize).min(MAX_JETS - 1);
            // Held from a hit for a moment, so its matter leaves as one hot
            // block instead of the band's flicker striping it step by step.
            let born = crate::glow::birth(band, flare) * self.going();
            self.births[i] = born.max(self.births[i] * (-dt / BIRTH_HOLD).exp());

            self.emitters.push(Emitter {
                origin: place.origin,
                direction: place.direction,
                energy: (energy + flare) * gain,
                colour,
                glow: self.look.glow(place.at) * light,
                tint,
            });
        }

        // The orb's and the head's colour is the look's at that place, so
        // it's always one of the scene's own colours, never a grey mix of
        // opposite hues.
        let sits = placed / f32::max(weights, 1e-6);
        self.sits += (sits - self.sits) * (1.0 - (-dt / SITS_EASE).exp());
        self.focus = self.focus_now(drive);
    }

    /// Where each ribbon's brush lays from: its head's root last step and
    /// now, and across its way. The brush's line across is carried along the
    /// head's turns, so it never flips round as a fixed up would when the
    /// head heads up or down. Every step, so the ribbons pick up from where
    /// their heads are.
    fn ribbon_seeds(&mut self) {
        let cells = N as f32;
        for k in 0..RIBBONS {
            let strand = &self.strands[k];
            let side = self.ribbon_sides[k];
            let side = side - strand.heading * side.dot(strand.heading);
            let side = side.try_normalize().unwrap_or_else(|| {
                strand
                    .heading
                    .cross(Vec3::Y)
                    .try_normalize()
                    .unwrap_or(Vec3::X)
            });
            self.ribbon_sides[k] = side;

            // The brush lays from where it last laid, which is the last step
            // the ring moved on: in a held scene it lays nothing between.
            let root = strand.position - strand.heading * RIBBON_ROOT;
            let last = self.ribbon_roots[k];
            if self.advanced || self.mode != Mode::Ribbons {
                self.ribbon_roots[k] = root;
            }
            if self.mode != Mode::Ribbons {
                continue;
            }

            // A head that has jumped, as at the start, lays from where it is.
            let last = if last.distance(root) > 0.05 {
                root
            } else {
                last
            };
            self.seeds.push(Seed {
                trail: (last * cells).extend(RIBBON_LINES).to_array(),
                side: side.extend(RIBBON_HALF * cells).to_array(),
                share: Some(laid(last, root)),
                laying: laid(last, root) * RIBBON_LINES,
                ..Seed::default()
            });
        }
    }

    /// The loom, the circuit or the fibres stepped on, and what it lays this
    /// step handed to the moment and the seeds. The other scenes leave both.
    /// What lays lines moves only on the steps the ring moves on, by the
    /// music's time since it last did, so each stretch it lays joins the
    /// last whatever the clock does between.
    fn scene_tips(
        &mut self,
        moment: &mut Moment,
        drive: &Drive,
        (kicked, high_kicked): (f32, f32),
        dt: f32,
        wall: f32,
    ) {
        let lay = if self.advanced { self.lay } else { 0.0 };
        // A kick on a step the ring doesn't move on waits for the next that
        // does, or a held scene would drop its branches.
        self.held_kick = self.held_kick.max(kicked);
        let kicked = if self.advanced {
            std::mem::take(&mut self.held_kick)
        } else {
            0.0
        };
        let cells = N as f32;
        let level = 1.0 - LEVEL_SHARE + LEVEL_SHARE * drive.level;
        let mut energy = [0.0; MAX_JETS];
        let mut note = [0.0; MAX_JETS];
        for b in 0..MAX_JETS {
            let at = (b as f32 + 0.5) / MAX_JETS as f32;
            energy[b] = drive.energy(at) * level;
            note[b] = drive.note(at);
        }

        match self.mode {
            Mode::Circuit => {
                let hearing = crate::circuit::Hearing {
                    energy,
                    note,
                    kick: kicked,
                    surge: self.surge(),
                    playing: self.rest < 0.5,
                    touch: self.touch,
                };
                if lay > 0.0 {
                    self.circuit.advance(&hearing, lay);
                }
                for (i, tip) in self.circuit.tips().into_iter().enumerate() {
                    moment.tips[i] = tip.position;
                    moment.tip_headings[i] = tip.heading;
                    moment.tip_at[i] = tip.at;
                    // A bus of fine lines side by side across the head's
                    // level way, as that lay a step ago and now.
                    self.seeds.push(Seed {
                        trail: (tip.last * cells).extend(CIRCUIT_LINES).to_array(),
                        side: tip.side.extend(CIRCUIT_HALF * cells).to_array(),
                        bend: tip.last_side.extend(0.0).to_array(),
                        gain: if tip.alive { 1.0 } else { 0.0 },
                        share: Some(if tip.alive {
                            laid(tip.last, tip.position)
                        } else {
                            0.0
                        }),
                        laying: laid(tip.last, tip.position) * CIRCUIT_LINES,
                        fire: None,
                    });
                }
            }

            Mode::Loom => {
                // A drag pulls the band the way it moves, a click towards
                // where it lands.
                // How far the music has built, which spreads the weave out
                // across the frame and draws it back in a lull.
                let spread = smoothstep(LOOM_BUILD.0, LOOM_BUILD.1, self.swell) * drive.open;
                let touch = self.touch;
                let strands = crate::loom::STRANDS;
                for (k, loom) in self.looms.iter_mut().enumerate() {
                    let pull = if touch.reach <= 0.0 {
                        None
                    } else if touch.sparks > 0.0 {
                        Some(touch.point - loom.focus())
                    } else if touch.grip > 0.0 && touch.stir.length() > 0.05 {
                        Some(touch.stir)
                    } else {
                        None
                    };

                    // Each loom leads on its own third of the spectrum, so
                    // they fold on different notes instead of as one.
                    let mut leads = energy;
                    for (b, e) in leads.iter_mut().enumerate() {
                        if b * crate::loom::LOOMS / MAX_JETS == k {
                            *e = (*e * LOOM_LEAD).min(1.0);
                        }
                    }
                    let hearing = crate::loom::Hearing {
                        energy: leads,
                        note,
                        level: drive.level,
                        kick: kicked,
                        pull,
                        spread,
                    };
                    if lay > 0.0 {
                        loom.advance(&hearing, lay);
                    }

                    let (now, last) = loom.strands();
                    let heading = loom.heading();
                    for j in 0..strands {
                        let i = k * strands + j;
                        moment.tips[i] = now[j];
                        moment.tip_headings[i] = heading;
                        moment.tip_at[i] = (j as f32 + 0.5) / strands as f32;
                        self.seeds.push(Seed {
                            trail: (last[j] * cells).extend(1.0).to_array(),
                            side: loom.side().extend(0.0).to_array(),
                            share: Some(laid(last[j], now[j])),
                            laying: laid(last[j], now[j]),
                            ..Seed::default()
                        });
                    }
                }
            }

            Mode::Fibres => {
                let hearing = crate::fibres::Hearing {
                    energy,
                    level: drive.level,
                    kick: kicked,
                    surge: self.surge(),
                    touch: self.touch,
                };
                if lay > 0.0 {
                    self.fibres.advance(&hearing, lay);
                }
                let bundles: [crate::fibres::Bundle; crate::fibres::BUNDLES] =
                    std::array::from_fn(|b| self.fibres.bundle(b));
                for i in 0..crate::fibres::FIBRES {
                    let (b, around) = Fibres::fibre(i);
                    let bundle = &bundles[b];
                    moment.tips[i] = bundle.to;
                    moment.tip_headings[i] = (bundle.to - bundle.from).normalize_or(Vec3::X);
                    moment.tip_at[i] = (Fibres::slice(i) as f32 + 0.5) / MAX_JETS as f32;

                    // Each fibre is laid whole along its string every step,
                    // so the share is its length and the weight a constant
                    // the string's brightness is tuned on.
                    let length =
                        bundle.from.distance(bundle.bend) + bundle.bend.distance(bundle.to);
                    let [p, q] = bundle.pulses;
                    self.seeds.push(Seed {
                        trail: (bundle.from * cells).extend(around).to_array(),
                        side: (bundle.bend * cells)
                            .extend(bundle.braid * cells)
                            .to_array(),
                        bend: [p.front, p.strength, q.front, q.strength],
                        share: Some(length),
                        laying: length * FIBRE_LAYING * lay,
                        ..Seed::default()
                    });
                }
            }

            Mode::Blasts => {
                let hearing = crate::blasts::Hearing {
                    energy,
                    open: drive.open,
                    kick: kicked,
                    high: high_kicked,
                    playing: self.rest < 0.5,
                    touch: self.touch,
                };
                self.blasts.advance(&hearing, dt, wall);

                // Each new blast throws sparks past its fireball, as a kick
                // throws them off a jet.
                let fresh = self.blasts.fresh();
                if fresh > 0.0 && self.sparks > 0.0 {
                    let spare = SPARKS - self.spark_count;
                    self.spark_count +=
                        ((SPARK_BURST * BLAST_SPARKS * self.sparks * fresh) as u32).min(spare);
                    self.spark_life = SPARK_LIFE;
                }

                let blasts = self.blasts.blasts();
                for (i, slot) in self.blasts.pool().into_iter().enumerate() {
                    moment.tip_at[i] = ((i % MAX_JETS) as f32 + 0.5) / MAX_JETS as f32;
                    let Some((b, k)) = slot else {
                        self.seeds.push(Seed {
                            gain: 0.0,
                            ..Seed::default()
                        });
                        continue;
                    };
                    let blast = &blasts[b];
                    let way = blast.way(k);
                    moment.tips[i] = blast.centre + way * BLAST_ROOT;
                    moment.tip_headings[i] = way;
                    moment.tip_at[i] = blast.at();

                    // Bright as the blast is strong, and flaring all the
                    // while it fires, so its root burns white and throws
                    // sparks; dimming as it burns out.
                    let left = 1.0 - (blast.age / blast.fire()).clamp(0.0, 1.0);
                    let strength = blast.strength.min(1.2);
                    self.seeds.push(Seed {
                        fire: Some(Fire {
                            energy: (0.4 + 0.6 * strength) * (0.4 + 0.6 * left),
                            flare: strength * left * left,
                            speed: blast.speed(),
                        }),
                        ..Seed::default()
                    });
                }
            }

            _ => {}
        }
    }

    /// The orb or the head as it stands after this step's emitters.
    fn focus_now(&self, drive: &Drive) -> Option<Focus> {
        let flare = self.flare.max(self.high_flare);
        let colour = self.look.jet(self.sits);

        match self.mode {
            Mode::Rings => Some(Focus {
                centre: Vec3::ZERO,
                radius: self.radius(),
                colour,
                strength: ORB_IDLE * (1.0 - REST_DIM * self.rest)
                    + ORB_LEVEL * drive.level
                    + ORB_FLARE * flare,
            }),
            // The head's core keeps an ember in quiet music and sinks
            // further once it stops.
            Mode::Head => Some(Focus {
                centre: self.head.position,
                radius: HEAD_CORE * (1.0 + HEAD_SWELL * self.head.strength + HEAD_FLARE * flare),
                colour,
                strength: HEAD_IDLE * (0.5 + 0.5 * drive.open) * (1.0 - REST_DIM * self.rest)
                    + (1.0 - HEAD_IDLE) * self.head.strength
                    + flare,
            }),
            // The loom draws no body: the camera only circles where it is.
            Mode::Loom => Some(Focus {
                centre: self.looms.iter().map(Loom::focus).sum::<Vec3>()
                    / crate::loom::LOOMS as f32,
                radius: 0.0,
                colour,
                strength: 0.0,
            }),
            Mode::Jets
            | Mode::Row
            | Mode::Vortex
            | Mode::Ribbons
            | Mode::Ink
            | Mode::Circuit
            | Mode::Fibres
            | Mode::Blasts => None,
        }
    }

    /// A hit of `strength`, a kick's wave counting `share`: it sends a wave
    /// down the trails and, with sparks on, a burst of them.
    fn throw(&mut self, strength: f32, share: f32) {
        let faintest = self
            .waves
            .iter()
            .enumerate()
            .min_by(|a, b| {
                let now = |(since, s): (f32, f32)| s * (-since / WAVE_LIFE).exp();
                now(*a.1).total_cmp(&now(*b.1))
            })
            .map_or(0, |(i, _)| i);
        self.waves[faintest] = (0.0, strength * share);

        if self.sparks > 0.0 {
            let spare = SPARKS - self.spark_count;
            let burst =
                SPARK_BURST * self.sparks * strength * if share < 1.0 { HIGH_SPARKS } else { 1.0 };
            self.spark_count += (burst as u32).min(spare);
            self.spark_life = SPARK_LIFE;
        }
    }

    fn params(&self, drive: &Drive, dt: f32) -> Params {
        let t = &self.tuning;
        let cells = N as f32;
        let swirl = self.mode.swirl();

        let mut origins = [[0.0; 4]; MAX_EMITTERS];
        let mut directions = [[0.0; 4]; MAX_EMITTERS];
        let mut colours = [[0.0; 4]; MAX_EMITTERS];
        let mut shapes = [[0.0; 4]; MAX_EMITTERS];
        let mut trails = [[0.0; 4]; MAX_EMITTERS];
        let mut sides = [[0.0; 4]; MAX_EMITTERS];
        let mut bends = [[0.0; 4]; MAX_EMITTERS];
        let mut extras = [[0.0; 4]; MAX_EMITTERS];
        let row = self.mode == Mode::Row;
        let shares: Vec<f32> = self
            .emitters
            .iter()
            .zip(&self.shapes)
            .enumerate()
            .map(
                |(i, (e, shape))| match self.seeds.get(i).and_then(|s| s.share) {
                    Some(share) => share,
                    // A jet that lays nothing takes no particles.
                    None if e.energy <= 0.0 => 0.0,
                    // A source of the row throws its whole share while music
                    // plays, whatever its band does.
                    None if row => self.going(),
                    None => share(e.energy) + GUST_SHARE * shape.gust * share(e.energy.min(1.0)),
                },
            )
            .collect();
        let total: f32 = shares.iter().sum();

        // The shares are of the particles a step can respawn. Lines and
        // fibres lay as much as they moved, all of it; jets throw all of it
        // only when they're loud enough between them, and less, down to
        // none, as the music quietens, the rest left dead.
        let full = if self.seeds.iter().any(|s| s.share.is_some()) {
            total
        } else if row {
            self.emitters.len() as f32
        } else {
            self.emitters.len() as f32 * share(EMIT_FULL)
        };
        let room = total.max(full);
        for (i, emitter) in self.emitters.iter().enumerate() {
            let band = emitter.energy.min(1.0);
            let flare = (emitter.energy - band).max(0.0);
            let speed = match self.seeds.get(i).and_then(|seed| seed.fire) {
                Some(fire) => fire.speed,
                None => t.jet_speed + t.band_speed * band + t.flare_speed * flare,
            };
            let lab = oklab(emitter.colour);
            let shape = self.shapes[i];

            origins[i] = (emitter.origin * cells).extend(emitter.energy).to_array();
            directions[i] = emitter.direction.extend(speed * cells).to_array();
            colours[i] = [
                lab.y * emitter.tint,
                lab.z * emitter.tint,
                flare,
                shares[i] / room.max(1e-6),
            ];
            extras[i] = [0.0, emitter.glow, 0.0, 0.0];
            shapes[i] = [shape.note, shape.gust, shape.clock as f32, 0.0];
            if let Some(seed) = self.seeds.get(i) {
                trails[i] = seed.trail;
                sides[i] = seed.side;
                bends[i] = seed.bend;
                // A laid particle weighs as much as there's line for it to
                // cover: its jet's stretch over its share of the step's
                // particles. So a line's brightness along its length is its
                // energy alone, however many other lines share the step and
                // however fast it's laid, in sides a second.
                if seed.share.is_some() {
                    let weight =
                        seed.laying * total / shares[i].max(1e-9) / self.lay.max(1e-4) / LAYING;
                    shapes[i][3] = weight.min(LAYING_MOST);
                }
            }
        }

        // The hand, where the pointer is over the picture, in cells. The
        // colour of a click's puff and sparks is the band's nearest the
        // pointer on the screen.
        let touch = self.touch;
        let nearest = self
            .emitters
            .iter()
            .min_by(|a, b| {
                let off = |e: &&Emitter| {
                    let to = e.origin - touch.point;
                    (to - touch.sight * to.dot(touch.sight)).length()
                };
                off(a).total_cmp(&off(b))
            })
            .map_or(Vec3::ZERO, |e| oklab(e.colour));
        let reach = if touch.reach > 0.0 {
            touch.reach.max(1e-3) * cells
        } else {
            0.0
        };

        // The swirl's axis, which wanders on two slow clocks.
        let axis = self.axis;

        // How far the phrase lifts or sinks the stirring and the swirl.
        let breath = self.beat * self.surge();

        // The blasts' shells and fireballs, in cells, each in its band's
        // colour.
        let mut blasts = [[0.0; 4]; crate::blasts::MOST];
        let mut blast_fire = [[0.0; 4]; crate::blasts::MOST];
        let live = if self.mode == Mode::Blasts {
            self.blasts.blasts()
        } else {
            &[]
        };
        for (i, blast) in live.iter().take(crate::blasts::MOST).enumerate() {
            let lab = oklab(self.look.jet(blast.at()));
            blasts[i] = (blast.centre * cells).extend(blast.push()).to_array();
            blast_fire[i] = [
                (blast.radius() * cells).max(1.0),
                blast.heat() * self.look.glow(blast.at()),
                lab.y,
                lab.z,
            ];
        }

        Params {
            n: N,
            radius: self.radius() * cells,
            dt,
            time: (self.time % 3600.0) as f32,

            count: self.emitters.len() as u32,
            frame: self.frame,
            jet_width: t.jet_width * cells,
            jet_depth: t.jet_depth * cells,

            jet_heat: t.jet_heat,
            jet_smoke: t.jet_smoke,
            expansion: t.expansion,
            cooling: t.cooling / self.persistence * self.lingering(),

            density_decay: t.density_decay / self.persistence * self.lingering(),
            fade_from: t.fade.0 * cells,
            fade_to: t.fade.1 * cells,
            fade_decay: t.fade_decay,

            confinement: t.confinement + t.high_confinement * drive.high,
            turbulence: (t.turbulence
                + t.high_turbulence * drive.high
                + t.kick_turbulence * self.kick)
                * cells
                * (1.0 + BREATH_TURBULENCE * breath),
            turbulence_scale: t.turbulence_scale * cells,
            turbulence_rate: t.turbulence_rate,

            swirl_speed: swirl
                * (t.swirl_speed + t.mid_swirl * drive.mid + t.kick_swirl * self.kick)
                * cells
                * (1.0 + BREATH_SWIRL * breath),
            swirl_radius: t.swirl_radius * cells,
            swirl_grip: t.swirl_grip,
            velocity_decay: t.velocity_decay,

            swirl_axis: axis.extend(0.0).to_array(),

            max_speed: t.max_speed * cells,
            max_density: t.max_density,
            max_heat: t.max_heat,
            calm_root: t.calm_root * cells,

            particle_drag: t.particle_drag,
            particle_turbulence: t.particle_turbulence * (1.0 + drive.high + self.kick),
            particle_scale: t.particle_scale,
            particle_decay: t.particle_decay / self.persistence * self.lingering(),

            lifetime: t.lifetime,
            particles: PARTICLES,
            fade_power: self.mode.fade_power(),
            skin: if self.mode == Mode::Jets { 1.0 } else { 0.0 },

            jet_reach: t.jet_reach,
            swirl_height: t.swirl_height * cells,
            orb_grip: t.orb_grip,
            orb_shell: t.orb_shell * (1.0 - t.level_release * drive.level) * cells,
            orb_peel: t.orb_peel,
            trace: if t.particle_trace { 1.0 } else { 0.0 },
            latitude_hold: t.latitude_hold,
            latitude_reach: t.latitude_reach * cells,
            ring: t.ring_speed * self.kick * cells,
            shove: WAVE_SHOVE * self.beat * t.wave_shove,
            spark_start: self.spark_start,
            spark_count: self.spark_count,
            waves: self.waves(),

            drain: [
                t.drain * (1.0 + self.kick),
                t.drain_reach * cells,
                t.drain_depth * cells,
                if t.drain > 0.0 { 1.0 } else { 0.0 },
            ],
            motes: [
                if self.motes_fly() { 1.0 } else { 0.0 },
                t.mote_fall,
                t.mote_radius,
                if t.mote_disc { 1.0 } else { 0.0 },
            ],

            poke: (touch.point * cells).extend(reach).to_array(),
            sight: touch.sight.extend(touch.depth * cells).to_array(),
            hand: [touch.burst, touch.eddy * cells, 0.0, 0.0],
            stir: (touch.stir * cells).extend(touch.grip).to_array(),
            touch: [nearest.y, nearest.z, touch.puff, self.poke_sparks as f32],
            seed: match self.mode {
                Mode::Row => [
                    1.0,
                    ROW_FLOOR * cells,
                    ROW_SOURCE.0 * cells,
                    ROW_SOURCE.1 * cells,
                ],
                Mode::Ribbons => [2.0, RIBBON_HAIR * cells, 0.0, RIBBON_WANDER],
                Mode::Loom => [2.0, LOOM_HAIR * cells, LOOM_HAIR_GAIN, 0.0],
                Mode::Circuit => [2.0, CIRCUIT_HAIR * cells, 0.0, 0.0],
                Mode::Fibres => [
                    3.0,
                    FIBRE_HAIR * cells,
                    crate::fibres::TURNS,
                    crate::fibres::PULSE_WIDTH,
                ],
                _ => [0.0; 4],
            },
            flow: [0.0; 4],
            flow_shape: [0.0, 0.0, t.particle_fade, if t.wrap { 1.0 } else { 0.0 }],

            origins,
            directions,
            colours,
            shapes,
            trails,
            sides,
            bends,
            extras,
            blasts,
            blast_fire,
            tempo: [
                0.0,
                if self.holding() {
                    1.0
                } else if self.rest > REST_KEEP {
                    0.5
                } else {
                    0.0
                },
                live.len().min(crate::blasts::MOST) as f32,
                0.0,
            ],
            clock: [
                if self.advanced { 1.0 } else { 0.0 },
                self.lay,
                if t.glow.is_some() { 1.0 } else { 0.0 },
                0.0,
            ],
        }
    }
}

/// How far a scene's roots wander under Emitter Drift. The lines the
/// ribbons, the loom and the circuit lay and the fibres' sprays are drawn
/// from where their heads are, so a root off its head would kink the line;
/// the ink's wide plumes take more to read at all.
fn drift_share(mode: Mode) -> f32 {
    match mode {
        Mode::Ribbons | Mode::Loom | Mode::Circuit | Mode::Fibres | Mode::Blasts => 0.0,
        Mode::Head => 0.5,
        Mode::Rings => 0.6,
        Mode::Ink => 1.5,
        Mode::Jets | Mode::Row | Mode::Vortex => 1.0,
    }
}

/// Two unit vectors across `axis`.
fn across(axis: Vec3) -> (Vec3, Vec3) {
    let side = if axis.x.abs() > 0.9 { Vec3::Z } else { Vec3::X };
    let first = axis.cross(side).normalize_or(Vec3::Y);
    (first, axis.cross(first))
}

/// How many fine strands a ribbon's brush lays side by side, how far either
/// side of its middle the outer ones lie, and how thick one strand is, in
/// sides. Up on the first, the brush fills in towards a flat band; up on the
/// second, a broad stroke whose strands read one by one; up on the last, the
/// strands blur together.
const RIBBON_LINES: f32 = 7.0;
const RIBBON_HALF: f32 = 0.009;
const RIBBON_HAIR: f32 = 0.0007;
/// How far a brush's strands wander towards their neighbours and how much
/// they brighten and dim along the stroke, as a share of the gap between
/// two. Up, the strands cross and bunch like a dry brush's; zero, an even
/// comb ruled by a machine.
const RIBBON_WANDER: f32 = 0.7;

/// How thick a loom strand is, in sides, and how much thicker its band at
/// full makes it, as a share. Up on the second, a loud slice swells its
/// strand into a bar of light beside its neighbours.
const LOOM_HAIR: f32 = 0.0006;
const LOOM_HAIR_GAIN: f32 = 1.5;

/// How many fine lines a circuit head lays side by side in its layer, how
/// far either side of its middle the outer ones lie and how thick one is, in
/// sides: a bus of tracks. Up on the first two, each head lays a broad bus
/// that fills the field; down, single tracks with dark between.
const CIRCUIT_LINES: f32 = 4.0;
const CIRCUIT_HALF: f32 = 0.0045;
const CIRCUIT_HAIR: f32 = 0.00012;

/// How thick one fibre is, in sides, and how bright a string's fibres lie,
/// as the laying a particle's weight is reckoned from. Up on the second, the
/// strings burn brighter between hits.
const FIBRE_HAIR: f32 = 0.0006;
const FIBRE_LAYING: f32 = 1.4;
/// How bright a string stays with its slices silent, against a loud one.
/// Up, the strings glow in a lull; zero, a silent bundle vanishes.
const FIBRE_FLOOR: f32 = 0.25;

/// A line-laying jet's share of the new particles: as long as the stretch it
/// moved this step, so its lines lie as densely at any speed and their
/// brightness is their energy's alone. A share that followed the energy
/// flickered with the band from step to step and left every line dashed.
fn laid(from: Vec3, to: Vec3) -> f32 {
    from.distance(to) + 1e-5
}

/// The rate of laying, in sides of line a second, at which a laid particle
/// weighs one, and the most it may weigh. A burst of fibres lays some thirty
/// sides a second, a ribbon's brush six, the loom one.
const LAYING: f32 = 10.0;
const LAYING_MOST: f32 = 20.0;

/// How long the energy that lights a laid line takes to follow its band,
/// to 1/e in seconds. The band's own flicker step to step printed on the
/// line as dashes; up, a loud hit takes a moment to light it.
const LINE_EASE: f32 = 0.08;

/// A jet's share of the new particles by its energy: loud jets take far
/// more, so they fill in bright while a quiet one keeps a few faint sheets,
/// and a silent one none.
fn share(energy: f32) -> f32 {
    0.02 * (energy / 0.1).min(1.0) + energy * energy
}

fn smoothstep(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The curl of a tiling noise, worked out once on the GPU: a texture of
/// swirling unit-ish vectors, divergence free, that the forces and the
/// particles sample at their own scales.
fn curl_noise(gpu: &Gpu) -> (wgpu::Texture, wgpu::TextureView) {
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("curl noise"),
        size: wgpu::Extent3d {
            width: CURL_N,
            height: CURL_N,
            depth_or_array_layers: CURL_N,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D3,
        format: wgpu::TextureFormat::Rgba16Float,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::STORAGE_BINDING,
        view_formats: &[],
    });
    let view = texture.create_view(&Default::default());

    let pipeline = gpu.compute("curl noise", include_str!("shaders/sim_noise.wgsl"), "main");
    let group = gpu.bind(&pipeline, &[wgpu::BindingResource::TextureView(&view)]);
    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    {
        let mut pass = encoder.begin_compute_pass(&Default::default());
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.dispatch_workgroups(CURL_N / 4, CURL_N / 4, CURL_N / 4);
    }
    gpu.queue.submit([encoder.finish()]);

    (texture, view)
}

/// Which pulses fire a flare: one at least `pulse_threshold` that beats the
/// earlier ones decayed over `pulse_hold`, so a held or decaying pulse fires
/// once. On the CPU alone, so a count can be worked out without a GPU.
#[derive(Clone, Copy, Debug, Default)]
pub struct Trigger {
    /// The earlier pulses, decayed, which a new one has to beat to fire.
    held: f32,
}

impl Trigger {
    /// Whether `pulse`, this step's, fires a flare.
    pub fn fires(&mut self, pulse: f32, tuning: &Tuning, dt: f32) -> bool {
        let pulse = if pulse.is_finite() {
            pulse.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let fires = pulse >= tuning.pulse_threshold && pulse > self.held;

        let hold = (-dt / tuning.pulse_hold.max(1e-3)).exp();
        self.held = (self.held * hold).max(pulse);
        fires
    }
}

fn view(volume: &Volume) -> wgpu::BindingResource<'_> {
    wgpu::BindingResource::TextureView(&volume.view)
}

/// The drive with every value finite and in 0..1, but the phase, which is
/// only finite.
fn clean(drive: &Drive) -> Drive {
    let unit = |v: f32| {
        if v.is_finite() {
            v.clamp(0.0, 1.0)
        } else {
            0.0
        }
    };

    Drive {
        low: unit(drive.low),
        mid: unit(drive.mid),
        high: unit(drive.high),
        level: unit(drive.level),
        pulse: unit(drive.pulse),
        high_pulse: unit(drive.high_pulse),
        phase: if drive.phase.is_finite() {
            drive.phase
        } else {
            0.0
        },
        ..*drive
    }
}

impl Timer {
    fn new(gpu: &Gpu, count: u32) -> Timer {
        let size = u64::from(count) * wgpu::QUERY_SIZE as u64;
        let buffer = |label: &str, usage: wgpu::BufferUsages| {
            gpu.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage,
                mapped_at_creation: false,
            })
        };

        Timer {
            set: gpu.device.create_query_set(&wgpu::QuerySetDescriptor {
                label: Some("sim timestamps"),
                ty: wgpu::QueryType::Timestamp,
                count,
            }),
            resolve: buffer(
                "sim timestamps resolve",
                wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
            ),
            read: buffer(
                "sim timestamps read",
                wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            ),
            count,
        }
    }

    fn record(&self, encoder: &mut wgpu::CommandEncoder) {
        encoder.resolve_query_set(&self.set, 0..self.count, &self.resolve, 0);
        encoder.copy_buffer_to_buffer(&self.resolve, 0, &self.read, 0, None);
    }

    fn read(&self, gpu: &Gpu) -> Option<Vec<u64>> {
        let bytes = map(gpu, &self.read)?;
        Some(bytemuck::pod_collect_to_vec(&bytes))
    }
}

/// Maps all of `buffer` for reading, waits for it, copies it out and
/// unmaps it.
pub fn map(gpu: &Gpu, buffer: &wgpu::Buffer) -> Option<Vec<u8>> {
    let (done, mapped) = std::sync::mpsc::channel();
    let slice = buffer.slice(..);
    slice.map_async(wgpu::MapMode::Read, move |result| {
        let _ = done.send(result);
    });
    gpu.device.poll(wgpu::PollType::wait_indefinitely()).ok()?;
    mapped.recv().ok()?.ok()?;

    let bytes = slice.get_mapped_range().ok()?.to_vec();
    buffer.unmap();
    Some(bytes)
}

/// Reads an `Rgba16Float` volume back to the CPU, x fastest, then y, then
/// z. Waits for the GPU.
pub fn read_volume(gpu: &Gpu, volume: &Volume) -> Vec<[f32; 4]> {
    let row = N * 8;
    let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("sim volume readback"),
        size: u64::from(row * N * N),
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });

    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        volume.texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row),
                rows_per_image: Some(N),
            },
        },
        wgpu::Extent3d {
            width: N,
            height: N,
            depth_or_array_layers: N,
        },
    );
    gpu.queue.submit([encoder.finish()]);

    let bytes = map(gpu, &buffer).expect("the volume readback failed");
    let halves: Vec<u16> = bytemuck::pod_collect_to_vec(&bytes);
    halves
        .as_chunks::<4>()
        .0
        .iter()
        .map(|texel| texel.map(from_half))
        .collect()
}

/// A particle as the readback gives it: where it is, its energy, its
/// velocity in sides a second, its colour, and the jet that threw it, which
/// rides in the colour's lowest bits (`with_jet`, `sim_common.wgsl`).
#[derive(Clone, Copy, Debug)]
pub struct Particle {
    pub position: Vec3,
    pub energy: f32,
    pub velocity: Vec3,
    pub colour: Vec2,
    pub jet: u32,
}

/// Reads every particle back to the CPU. Waits for the GPU.
pub fn read_particles(gpu: &Gpu, fields: &Fields) -> Vec<Particle> {
    let size = fields.particles.size();
    let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("particle readback"),
        size,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });

    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    encoder.copy_buffer_to_buffer(&fields.particles, 0, &buffer, 0, size);
    gpu.queue.submit([encoder.finish()]);

    let bytes = map(gpu, &buffer).expect("the particle readback failed");
    let words: Vec<u32> = bytemuck::pod_collect_to_vec(&bytes);
    words
        .as_chunks::<8>()
        .0
        .iter()
        .map(|w| {
            let f = |i: usize| f32::from_bits(w[i]);
            Particle {
                position: Vec3::new(f(0), f(1), f(2)),
                energy: f(3),
                velocity: Vec3::new(f(4), f(5), f(6)),
                colour: Vec2::new(
                    from_half((w[7] & 0xffff) as u16),
                    from_half((w[7] >> 16) as u16),
                ),
                jet: (w[7] & 7) | ((w[7] >> 16) & 7) << 3,
            }
        })
        .collect()
}

/// IEEE half to f32, so the readback needs no crate for it.
fn from_half(bits: u16) -> f32 {
    let sign = if bits & 0x8000 != 0 { -1.0 } else { 1.0 };
    let exponent = i32::from((bits >> 10) & 0x1f);
    let mantissa = f32::from(bits & 0x3ff);

    match exponent {
        0 => sign * mantissa * 2f32.powi(-24),
        31 if mantissa == 0.0 => sign * f32::INFINITY,
        31 => f32::NAN,
        _ => sign * (1.0 + mantissa / 1024.0) * 2f32.powi(exponent - 15),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gpu() -> Option<Gpu> {
        match Gpu::new() {
            Ok((gpu, _)) => Some(gpu),
            Err(why) => {
                eprintln!("skipped, no GPU: {why}");
                None
            }
        }
    }

    /// A cell's centre relative to the cube's, in cells, by its index in a
    /// readback.
    fn centre(i: usize) -> Vec3 {
        let i = i as u32;
        let cell = Vec3::new((i % N) as f32, ((i / N) % N) as f32, (i / (N * N)) as f32);
        cell + 0.5 - 0.5 * N as f32
    }

    /// The mean heat in the cells within a few cells of a jet's root.
    fn root_heat(smoke: &[[f32; 4]], sim: &Sim) -> f64 {
        let roots: Vec<Vec3> = sim
            .emitters()
            .iter()
            .map(|e| (e.origin + e.direction * 0.02) * N as f32)
            .collect();
        let (sum, cells) = smoke
            .iter()
            .enumerate()
            .filter(|(i, _)| roots.iter().any(|r| centre(*i).distance(*r) < 4.0))
            .fold((0.0, 0u32), |(sum, cells), (_, s)| {
                (sum + f64::from(s[1]), cells + 1)
            });
        sum / f64::from(cells.max(1))
    }

    #[test]
    fn the_jets_cut_takes_the_jets_alone() {
        // Off, the jets run on the base tuning as given; on, on their cut
        // tuning, and no other mode sees the switch.
        let off = Tuning {
            jets_cut: false,
            ..Tuning::default()
        };
        let on = Tuning {
            jets_cut: true,
            ..off
        };
        assert_eq!(tuning_for(Mode::Jets, off).jet_reach, 0.0);
        assert_eq!(tuning_for(Mode::Jets, off).band_speed, off.band_speed);
        assert_eq!(tuning_for(Mode::Jets, on).jet_reach, 3.0);
        assert!(tuning_for(Mode::Jets, on).band_speed < off.band_speed);
        for mode in Mode::ALL.into_iter().filter(|&m| m != Mode::Jets) {
            let (a, b) = (tuning_for(mode, off), tuning_for(mode, on));
            assert_eq!(a.jet_reach, b.jet_reach, "{mode:?}");
            assert_eq!(a.band_speed, b.band_speed, "{mode:?}");
            assert_eq!(a.turbulence, b.turbulence, "{mode:?}");
        }
    }

    #[test]
    fn stays_finite_bounded_and_out_of_the_sphere() {
        let Some(gpu) = gpu() else { return };
        let mut fields = Fields::new(&gpu);
        let mut sim = Sim::new(&gpu);
        let tuning = Tuning::default();

        // Everything at full, the pulse held, the step jittering between
        // 120 and 30 a second.
        let drive = Drive {
            low: 1.0,
            mid: 1.0,
            high: 1.0,
            level: 1.0,
            pulse: 1.0,
            phase: 0.0,
            ..Default::default()
        };
        let mut seed = 1u32;
        for _ in 0..200 {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let u = (seed >> 8) as f32 / (1 << 24) as f32;
            sim.step(
                &mut fields,
                &drive,
                1.0 / 120.0 + u * (1.0 / 30.0 - 1.0 / 120.0),
            );
        }

        let smoke = read_volume(&gpu, fields.smoke.read());
        let velocity = read_volume(&gpu, fields.velocity.read());
        let radius = SPHERE_RADIUS * N as f32;
        let max_speed = tuning.max_speed * N as f32;
        let mut total = 0.0f64;

        for (i, (s, v)) in smoke.iter().zip(&velocity).enumerate() {
            assert!(
                s.iter().chain(v).all(|x| x.is_finite()),
                "not finite at {i}"
            );
            assert!(
                s[0] >= 0.0 && s[0] <= tuning.max_density * 1.01,
                "density {}",
                s[0]
            );
            assert!(
                s[1] >= 0.0 && s[1] <= tuning.max_heat * 1.01,
                "heat {}",
                s[1]
            );

            let v = Vec3::new(v[0], v[1], v[2]);
            assert!(v.length() <= max_speed * 1.01, "speed {}", v.length());
            total += f64::from(s[0]);

            let p = centre(i);
            let r = p.length();
            if r < radius {
                assert_eq!(v, Vec3::ZERO, "flow inside the sphere at {p}");
                assert_eq!(s[0], 0.0, "smoke inside the sphere at {p}");
            } else if r < radius + 1.5 {
                let inward = -v.dot(p / r);
                assert!(
                    inward < 0.01 * v.length() + 0.01,
                    "flow into the sphere at {p}: {inward}"
                );
            }
        }

        // The cube never fills: all the smoke together would fill a
        // twentieth of it at most.
        let full = f64::from(N * N * N) * f64::from(tuning.max_density);
        eprintln!("density {:.4} of a full cube", total / full);
        assert!(
            total < 0.05 * full,
            "density {:.4} of a full cube",
            total / full
        );

        // Every particle is finite, outside the sphere and inside the cube.
        let particles = read_particles(&gpu, &fields);
        let lit = particles.iter().filter(|p| p.energy > 0.0).count();
        assert!(lit > PARTICLES as usize / 4, "only {lit} particles lit");
        for p in particles.iter().filter(|p| p.energy > 0.0) {
            assert!(p.position.is_finite() && p.velocity.is_finite() && p.energy.is_finite());
            assert!(p.position.abs().max_element() <= 0.5, "{p:?}");
            assert!(p.position.length() >= SPHERE_RADIUS * 0.99, "{p:?}");
        }
    }

    #[test]
    fn there_is_no_up() {
        // With every band loud the smoke's centre of mass stays at the
        // sphere's, give or take the jets' own lopsidedness: nothing rises.
        let Some(gpu) = gpu() else { return };
        let mut fields = Fields::new(&gpu);
        let mut sim = Sim::new(&gpu);
        let loud = Drive {
            low: 0.8,
            mid: 0.8,
            high: 0.8,
            level: 0.8,
            ..Default::default()
        };
        for _ in 0..240 {
            sim.step(&mut fields, &loud, 1.0 / 60.0);
        }

        let smoke = read_volume(&gpu, fields.smoke.read());
        let (mut mass, mut moment) = (0.0f64, Vec3::ZERO);
        for (i, s) in smoke.iter().enumerate() {
            mass += f64::from(s[0]);
            moment += centre(i) * s[0];
        }
        let centroid = moment / mass as f32 / N as f32;
        eprintln!("smoke's centre {centroid}");
        assert!(centroid.y.abs() < 0.08, "the smoke drifted to {centroid}");
    }

    #[test]
    fn a_pulse_flares_the_roots_then_they_settle() {
        let Some(gpu) = gpu() else { return };
        let mut fields = Fields::new(&gpu);
        let mut sim = Sim::new(&gpu);
        let rest = Drive::default();
        let dt = 1.0 / 60.0;

        for _ in 0..120 {
            sim.step(&mut fields, &rest, dt);
        }
        let before = root_heat(&read_volume(&gpu, fields.smoke.read()), &sim);

        let pulse = Drive {
            pulse: 1.0,
            ..Default::default()
        };
        sim.step(&mut fields, &pulse, dt);

        // A sample every five steps for two and a half seconds.
        let mut heat = Vec::new();
        for i in 1..=150u32 {
            sim.step(&mut fields, &rest, dt);
            if i.is_multiple_of(5) {
                heat.push(root_heat(&read_volume(&gpu, fields.smoke.read()), &sim));
            }
        }

        let peak = heat.iter().copied().fold(0.0, f64::max);
        let after = *heat.last().unwrap();
        eprintln!("root heat before {before:.4}, peak {peak:.4}, after {after:.4}");

        let peak_at = heat.iter().position(|&h| h == peak).unwrap();
        assert!(peak_at < 4, "the peak came late, sample {peak_at}");
        assert!(peak > 1.5 * before, "no flare: {before} to {peak}");
        assert!(
            after - before < 0.25 * (peak - before),
            "no fall: {peak} to {after}"
        );
    }

    #[test]
    fn a_frames_new_particles_lie_in_order() {
        // The particles one step respawns are laid along the jets' chords in
        // index order, so neighbours in the buffer start as neighbours in
        // space and the flow can draw them out into sheets.
        let Some(gpu) = gpu() else { return };
        let mut fields = Fields::new(&gpu);
        let mut sim = Sim::new(&gpu);
        let drive = Drive {
            level: 0.8,
            low: 0.8,
            mid: 0.8,
            high: 0.8,
            open: 1.0,
            ..Drive::default()
        };
        sim.step(&mut fields, &drive, 1.0 / 60.0);

        let particles = read_particles(&gpu, &fields);
        let born: Vec<Vec3> = particles
            .iter()
            .skip(sim.frame as usize % sim.lifetime() as usize)
            .step_by(sim.lifetime() as usize)
            .filter(|p| p.energy > 0.0)
            .map(|p| p.position)
            .collect();
        assert!(born.len() > 1000, "only {} born", born.len());

        let median = |mut d: Vec<f32>| {
            d.sort_by(f32::total_cmp);
            d[d.len() / 2]
        };
        let next = median(born.windows(2).map(|w| w[0].distance(w[1])).collect());
        let half = born.len() / 2;
        let apart = median(
            (0..half)
                .map(|i| born[i].distance(born[i + half]))
                .collect(),
        );
        eprintln!("median step to the next {next:.5}, to one half the slice on {apart:.5}");
        assert!(next < 0.1 * apart, "{next} against {apart}");
    }

    /// How many particles the last step threw, and how many it could have.
    fn born(sim: &Sim, fields: &Fields, gpu: &Gpu) -> (usize, usize) {
        let particles = read_particles(gpu, fields);
        let slice: Vec<&Particle> = particles
            .iter()
            .skip(sim.frame as usize % sim.lifetime() as usize)
            .step_by(sim.lifetime() as usize)
            .collect();
        (slice.iter().filter(|p| p.energy > 0.0).count(), slice.len())
    }

    fn music(level: f32, open: f32, playing: bool) -> Drive {
        Drive {
            low: level,
            mid: level,
            high: level,
            level,
            open,
            playing: Some(playing),
            ..Drive::default()
        }
    }

    #[test]
    fn the_gas_thrown_follows_the_loudness_and_stops_with_the_music() {
        let Some(gpu) = gpu() else { return };
        let run = |mode: Mode, drive: &Drive| {
            let mut fields = Fields::new(&gpu);
            let mut sim = Sim::with_mode(&gpu, mode);
            for _ in 0..240 {
                sim.step(&mut fields, drive, 1.0 / 60.0);
            }
            let (born, room) = born(&sim, &fields, &gpu);
            born as f32 / room as f32
        };
        // A pause thins the stream out over a few seconds and then throws
        // nothing, the particles already flying held as the ring passes.
        let stopped = |mode: Mode| {
            let mut fields = Fields::new(&gpu);
            let mut sim = Sim::with_mode(&gpu, mode);
            for _ in 0..600 {
                sim.step(&mut fields, &music(0.0, 0.0, false), 1.0 / 60.0);
            }
            sim.going() == 0.0 && sim.holding()
        };

        let loud = run(Mode::Jets, &music(0.9, 1.0, true));
        let quiet = run(Mode::Jets, &music(0.1, 0.2, true));
        let silent = run(Mode::Jets, &music(0.0, 0.0, true));
        // rox's bands fall to nothing once it stops, as the wire takes them.
        let paused = stopped(Mode::Jets);
        eprintln!("jets throw loud {loud:.2}, quiet {quiet:.2}, silent {silent:.2}");
        assert!(
            loud > 0.95,
            "a loud passage throws its whole stream: {loud}"
        );
        assert!(
            quiet > 0.0 && quiet < 0.3 * loud,
            "a quiet one a little: {quiet}"
        );
        assert_eq!(silent, 0.0, "silence throws nothing");
        assert!(paused, "nor does a pause");

        // The row's sources give off their whole stream all the time while
        // music plays, however quiet, and stop with it.
        let row_quiet = run(Mode::Row, &music(0.0, 0.0, true));
        let row_loud = run(Mode::Row, &music(0.9, 1.0, true));
        let row_paused = stopped(Mode::Row);
        eprintln!("the row throws quiet {row_quiet:.2}, loud {row_loud:.2}");
        assert!(row_quiet > 0.9, "{row_quiet}");
        assert!(row_loud > 0.9, "{row_loud}");
        assert!(row_paused);
    }

    #[test]
    fn each_particle_knows_its_jet_and_a_lull_holds_the_gas() {
        let Some(gpu) = gpu() else { return };
        let settle = |hold: f32| {
            let mut fields = Fields::new(&gpu);
            let mut sim = Sim::with_mode(&gpu, Mode::Jets);
            sim.set_music_clock(hold);
            for _ in 0..120 {
                sim.step(&mut fields, &music(0.9, 1.0, true), 1.0 / 60.0);
            }

            // Every live particle names a jet there is, and sits nearer that
            // jet's root than most others' when it's just been thrown.
            let particles = read_particles(&gpu, &fields);
            let count = sim.emitters().len() as u32;
            assert!(
                particles
                    .iter()
                    .filter(|p| p.energy > 0.0)
                    .all(|p| p.jet < count)
            );
            let newest: Vec<&Particle> = particles
                .iter()
                .skip(sim.frame as usize % sim.lifetime() as usize)
                .step_by(sim.lifetime() as usize)
                .filter(|p| p.energy > 0.0)
                .collect();
            let nearest = newest
                .iter()
                .filter(|p| {
                    let own = p.position.distance(sim.emitters()[p.jet as usize].origin);
                    sim.emitters()
                        .iter()
                        .all(|e| own <= p.position.distance(e.origin) + 0.02)
                })
                .count();
            assert!(
                nearest * 10 > newest.len() * 9,
                "{nearest} of {}",
                newest.len()
            );

            // The music goes quiet but plays on: held by the music, the
            // clock slows and the gas already thrown hangs on instead of
            // fading at the wall's pace.
            let sum = |fields: &Fields| {
                read_particles(&gpu, fields)
                    .iter()
                    .map(|p| p.energy)
                    .sum::<f32>()
            };
            let before = sum(&fields);
            for _ in 0..240 {
                sim.step(&mut fields, &music(0.0, 0.3, true), 1.0 / 60.0);
            }
            sum(&fields) / before.max(1e-6)
        };

        let flowing = settle(0.0);
        let held = settle(1.0);
        eprintln!("gas left after a lull: {flowing:.2} always flowing, {held:.2} held");
        assert!(held > 1.5 * flowing, "{held} against {flowing}");
    }

    #[test]
    fn a_pause_held_by_the_music_freezes_the_gas() {
        let Some(gpu) = gpu() else { return };
        let mut fields = Fields::new(&gpu);
        let mut sim = Sim::with_mode(&gpu, Mode::Row);
        sim.set_music_clock(1.0);
        for _ in 0..180 {
            sim.step(&mut fields, &music(0.8, 1.0, true), 1.0 / 60.0);
        }
        for _ in 0..600 {
            sim.step(&mut fields, &music(0.0, 0.0, false), 1.0 / 60.0);
        }
        assert_eq!(sim.pace(), 0.0);

        // Stopped, a further while changes nothing at all.
        let before = read_particles(&gpu, &fields);
        let frame = sim.frame;
        for _ in 0..120 {
            sim.step(&mut fields, &music(0.0, 0.0, false), 1.0 / 60.0);
        }
        let after = read_particles(&gpu, &fields);
        assert_eq!(sim.frame, frame);
        assert!(before.iter().filter(|p| p.energy > 0.0).count() > 10_000);
        assert!(
            before
                .iter()
                .zip(&after)
                .all(|(a, b)| a.position == b.position && a.energy == b.energy)
        );
    }

    #[test]
    fn every_mode_stays_bounded_and_switches_without_a_restart() {
        // One sim and one grid through every mode in turn, the gas carried
        // across each switch, everything at full with flares on and off.
        let Some(gpu) = gpu() else { return };
        let mut fields = Fields::new(&gpu);
        let mut sim = Sim::new(&gpu);
        let tuning = Tuning::default();
        let full = Drive {
            low: 1.0,
            mid: 1.0,
            high: 1.0,
            level: 1.0,
            ..Default::default()
        };

        for mode in Mode::ALL {
            sim.set_mode(mode);
            assert_eq!(sim.mode(), mode);
            for i in 0..90u32 {
                let pulse = if i.is_multiple_of(3) { 1.0 } else { 0.0 };
                let drive = Drive {
                    pulse,
                    high_pulse: pulse,
                    ..full
                };
                sim.step(&mut fields, &drive, 1.0 / 60.0);
            }
            assert_eq!(sim.emitters().len(), mode.emitters());
            assert_eq!(
                sim.focus().is_some(),
                matches!(mode, Mode::Rings | Mode::Head | Mode::Loom)
            );

            let smoke = read_volume(&gpu, fields.smoke.read());
            let velocity = read_volume(&gpu, fields.velocity.read());
            let max_speed = tuning.max_speed * N as f32 * 1.01;
            for (s, v) in smoke.iter().zip(&velocity) {
                assert!(s.iter().chain(v).all(|x| x.is_finite()), "{mode:?}");
                assert!(
                    s[0] <= tuning.max_density * 1.01,
                    "{mode:?} density {}",
                    s[0]
                );
                assert!(
                    Vec3::new(v[0], v[1], v[2]).length() <= max_speed,
                    "{mode:?}"
                );
            }

            let radius = sim.radius();
            let particles = read_particles(&gpu, &fields);
            let lit = particles.iter().filter(|p| p.energy > 0.0).count();
            assert!(lit > PARTICLES as usize / 8, "{mode:?}: only {lit} lit");
            for p in particles.iter().filter(|p| p.energy > 0.0) {
                assert!(p.position.is_finite() && p.velocity.is_finite(), "{mode:?}");
                assert!(p.position.abs().max_element() <= 0.5, "{mode:?} {p:?}");
                // A particle born before a switch may sit inside a sphere
                // the new mode added, and is pushed out on its next step.
                if mode != Mode::Rings {
                    assert!(p.position.length() >= radius * 0.99, "{mode:?} {p:?}");
                }
            }
        }
    }

    #[test]
    fn nothing_rises_round_the_orb_or_in_the_ink() {
        // The smoke's centre of mass stays on the orb's equator and in the
        // ink's middle, give or take the jets' own lopsidedness.
        let Some(gpu) = gpu() else { return };
        for mode in [Mode::Rings, Mode::Ink] {
            let mut fields = Fields::new(&gpu);
            let mut sim = Sim::with_mode(&gpu, mode);
            let loud = Drive {
                low: 0.8,
                mid: 0.8,
                high: 0.8,
                level: 0.8,
                ..Default::default()
            };
            for i in 0..300u32 {
                let pulse = if i % 30 == 0 { 1.0 } else { 0.0 };
                let drive = Drive {
                    pulse,
                    high_pulse: pulse,
                    ..loud
                };
                sim.step(&mut fields, &drive, 1.0 / 60.0);
            }

            let smoke = read_volume(&gpu, fields.smoke.read());
            let (mut mass, mut moment) = (0.0f64, Vec3::ZERO);
            for (i, s) in smoke.iter().enumerate() {
                mass += f64::from(s[0]);
                moment += centre(i) * s[0];
            }
            let centroid = moment / mass as f32 / N as f32;
            let along = centroid.dot(sim.axis);
            eprintln!("{mode:?}: smoke's centre {centroid}, {along:.3} along the axis");
            assert!(
                along.abs() < 0.06,
                "{mode:?}: the smoke drifted to {centroid}"
            );
        }
    }

    #[test]
    fn the_head_travels_and_burns_with_the_music() {
        let Some(gpu) = gpu() else { return };
        let mut fields = Fields::new(&gpu);
        let mut sim = Sim::with_mode(&gpu, Mode::Head);
        let dt = 1.0 / 60.0;

        for _ in 0..120 {
            sim.step(&mut fields, &Drive::default(), dt);
        }
        let quiet = sim.focus().unwrap();

        let loud = Drive {
            low: 1.0,
            level: 1.0,
            ..Drive::default()
        };
        for _ in 0..120 {
            sim.step(&mut fields, &loud, dt);
        }
        let burning = sim.focus().unwrap();

        assert!(
            burning.centre.distance(quiet.centre) > 0.05,
            "{quiet:?} {burning:?}"
        );
        assert!(
            burning.strength > quiet.strength + 0.3,
            "{quiet:?} {burning:?}"
        );
        assert!(burning.radius > quiet.radius, "{quiet:?} {burning:?}");

        // Every strand leaves from the head.
        for e in sim.emitters() {
            assert!(e.origin.distance(burning.centre) < 0.02, "{e:?}");
        }
    }

    #[test]
    fn no_pointer_makes_the_gas_go_wrong() {
        // Every mode under a hand far past anything the pointer sends, with
        // numbers that aren't numbers mixed in, stays finite and bounded.
        let Some(gpu) = gpu() else { return };
        let mut fields = Fields::new(&gpu);
        let mut sim = Sim::new(&gpu);
        sim.set_sparks(2.0);
        let tuning = Tuning::default();
        let wild = |i: u32| Touch {
            point: Vec3::new(0.3 * (i as f32).sin(), 0.0, 0.2),
            sight: Vec3::new(0.2, -0.3, -1.0),
            reach: if i.is_multiple_of(7) { f32::NAN } else { 10.0 },
            depth: 10.0,
            burst: 1e6,
            puff: 50.0,
            eddy: 1e3,
            stir: Vec3::new(1e5, -1e5, 3.0),
            grip: 1e4,
            sparks: 1e7,
            screen: [0.5, 0.5],
            hover: 1.0,
        };

        for mode in Mode::ALL {
            sim.set_mode(mode);
            for i in 0..60u32 {
                sim.touch(wild(i));
                sim.step(
                    &mut fields,
                    &Drive {
                        pulse: 1.0,
                        level: 1.0,
                        ..Drive::default()
                    },
                    1.0 / 60.0,
                );
            }
            let smoke = read_volume(&gpu, fields.smoke.read());
            let velocity = read_volume(&gpu, fields.velocity.read());
            for (s, v) in smoke.iter().zip(&velocity) {
                assert!(s.iter().chain(v).all(|x| x.is_finite()), "{mode:?}");
                assert!(
                    Vec3::new(v[0], v[1], v[2]).length() <= tuning.max_speed * N as f32 * 1.01,
                    "{mode:?}"
                );
            }
            for p in read_particles(&gpu, &fields)
                .iter()
                .filter(|p| p.energy > 0.0)
            {
                assert!(p.position.is_finite() && p.velocity.is_finite(), "{mode:?}");
                assert!(p.position.abs().max_element() <= 0.5, "{mode:?}");
            }
        }
    }

    #[test]
    fn each_jet_follows_its_own_band() {
        // The jets' energies for bass alone and highs alone.
        let Some(gpu) = gpu() else { return };
        let mut sim = Sim::new(&gpu);
        let mut fields = Fields::new(&gpu);
        let bass = Drive {
            low: 1.0,
            level: 1.0,
            ..Drive::default()
        };
        sim.step(&mut fields, &bass, 1.0 / 60.0);
        let low: Vec<f32> = sim.emitters().iter().map(|e| e.energy).collect();

        let highs = Drive {
            high: 1.0,
            level: 1.0,
            ..Drive::default()
        };
        sim.step(&mut fields, &highs, 1.0 / 60.0);
        let high: Vec<f32> = sim.emitters().iter().map(|e| e.energy).collect();

        let third = low.len() / 3;
        assert!(low[..third].iter().all(|&e| e > 0.9), "{low:?}");
        assert!(low[2 * third..].iter().all(|&e| e < 0.3), "{low:?}");
        assert!(high[2 * third..].iter().all(|&e| e > 0.9), "{high:?}");
        assert!(high[..third].iter().all(|&e| e < 0.3), "{high:?}");
    }
}
