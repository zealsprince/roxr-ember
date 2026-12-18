//! wgpu puts no barrier between dispatches in one compute pass, so each dependent stage is its own pass.

use bytemuck::{Pod, Zeroable};
use glam::{Vec2, Vec3};

use crate::circuit::Circuit;
use crate::clock::Clock;
use crate::drive::Drive;
use crate::fields::{Fields, MOTES, N, PARTICLES, SPARKS, SPHERE_RADIUS, Volume};
use crate::fission::{Fission, STORM};
use crate::glow::{Bands, Glow, Hits};
use crate::gpu::Gpu;
use crate::hand::Touch;
use crate::head::Head;
use crate::mandala::Mandala;
use crate::mode::{
    MAX_EMITTERS, MAX_JETS, Mode, Moment, RIBBON_ROOT, RIBBONS, ROW_FLOOR, ROW_SOURCE,
};
use crate::reef::Reef;
use crate::swarm::Swarm;
use crate::tendrils::{Strand, Tendrils};
use crate::theme::{Look, TrailColour, oklab};

const CURL_N: u32 = 64;

const LEVEL_SHARE: f32 = 0.35;

const REST_DIM: f32 = 0.7;

const REST_LINGER: f32 = 0.9;

const REST_DARK: (f32, f32, f32) = (12.0, 40.0, 3.0);

const REST_GOING: (f32, f32) = (0.15, 0.97);

const REST_KEEP: f32 = 0.05;

const EMIT_FULL: f32 = 0.45;

const ROW_BASE: f32 = 0.35;

const BIRTH_HOLD: f32 = 0.12;

const ROW_GLOW: Glow = Glow {
    cool: 1.6,
    floor: 0.12,
    chroma: 0.3,
    speed: 6.0,
    reach: 3.0,
    ramp: 0.5,
    fade: 0.0,
};

const CIRCUIT_GLOW: Glow = Glow {
    cool: 2.0,
    floor: 0.08,
    chroma: 0.4,
    speed: 10.0,
    reach: 7.0,
    ramp: 0.3,
    fade: 12.0,
};

const DRIFT: f32 = 0.008;
const DRIFT_TILT: f32 = 0.05;
const DRIFT_HIT: f32 = 1.5;

const REST_EASE: f32 = 1.2;

const LIFETIME: u32 = 360;

/// Every scene's particle lifetime must divide this, so the ring can wrap its count here.
const LIFETIMES: u32 = 2880;

const NOTE_WALK: f32 = 2.0;

const SURGE_EASE: (f32, f32) = (0.8, 2.5);
const SURGE_MEAN: f32 = 8.0;

const SURGE_GAIN: f32 = 4.0;

const BREATH_TURBULENCE: f32 = 0.6;
const BREATH_SWIRL: f32 = 0.35;

const WAVES: usize = 4;

const WAVE_SPEED: f32 = 2.5;

const WAVE_LIFE: f32 = 0.9;

const HIGH_WAVE: f32 = 0.5;

const WAVE_SHOVE: f32 = 1.2;

const SPARK_BURST: f32 = 220.0;

const HIGH_SPARKS: f32 = 0.35;

const SPARK_LIFE: f32 = 3.0;

#[derive(Clone, Copy, Debug)]
pub struct Tuning {
    pub jet_width: f32,
    pub jet_depth: f32,
    pub jet_speed: f32,
    pub band_speed: f32,
    pub flare_speed: f32,
    pub jet_heat: f32,
    pub jet_smoke: f32,
    pub idle: f32,
    pub breath: f32,
    pub drift: f32,
    pub phase_turn: f32,

    pub pulse_threshold: f32,
    pub pulse_hold: f32,
    pub flare_time: f32,
    pub flare_reach: f32,
    pub high_flare_reach: f32,
    pub high_flare_share: f32,
    pub expansion: f32,
    pub kick_time: f32,

    pub cooling: f32,
    pub density_decay: f32,
    pub fade: (f32, f32),
    pub fade_decay: f32,

    pub swirl_speed: f32,
    pub mid_swirl: f32,
    pub kick_swirl: f32,
    pub swirl_radius: f32,
    pub swirl_grip: f32,
    pub swirl_tumble: f32,
    pub confinement: f32,
    pub high_confinement: f32,
    pub turbulence: f32,
    pub high_turbulence: f32,
    pub kick_turbulence: f32,
    pub turbulence_scale: f32,
    pub turbulence_rate: f32,
    pub calm_root: f32,
    pub velocity_decay: f32,
    pub max_speed: f32,
    pub max_density: f32,
    pub max_heat: f32,
    pub iterations: u32,

    pub particle_drag: f32,
    pub particle_turbulence: f32,
    pub particle_scale: f32,
    pub particle_decay: f32,

    pub jet_reach: f32,
    pub swirl_height: f32,
    pub orb_grip: f32,
    pub orb_shell: f32,
    pub orb_peel: f32,
    pub level_release: f32,
    pub particle_trace: bool,
    pub latitude_hold: f32,
    pub latitude_reach: f32,
    pub ring_speed: f32,

    pub drain: f32,
    pub drain_reach: f32,
    pub drain_depth: f32,
    pub mote_fall: f32,
    pub mote_radius: f32,
    pub mote_disc: bool,

    pub wave_shove: f32,
    pub particle_fade: f32,
    pub wrap: bool,
    /// Must divide [`LIFETIMES`].
    pub lifetime: u32,
    pub glow: Option<Glow>,

    pub jets_cut: bool,
}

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

/// A mode's tuning keeps the base's limits and iterations: the pipelines are built on them.
pub fn tuning_for(mode: Mode, base: Tuning) -> Tuning {
    match mode {
        Mode::Jets if base.jets_cut => wormhole(base),
        Mode::Jets => base,

        Mode::Row => Tuning {
            jet_width: 0.019,
            jet_depth: 0.4,
            jet_speed: 0.17,
            band_speed: 0.2,
            flare_speed: 0.25,
            jet_heat: 0.6,
            jet_smoke: 0.3,
            density_decay: 0.12,
            cooling: 0.9,
            particle_decay: 0.15,
            lifetime: 720,
            calm_root: 0.16,
            glow: Some(ROW_GLOW),
            turbulence: 1.3,
            turbulence_scale: 0.22,
            confinement: 1.8,
            high_confinement: 2.0,
            particle_turbulence: 0.002,
            ..base
        },

        Mode::Vortex => Tuning {
            jet_width: 0.03,
            jet_depth: 0.06,
            jet_speed: 0.1,
            band_speed: 0.45,
            flare_speed: 0.6,
            swirl_speed: 0.45,
            mid_swirl: 0.35,
            kick_swirl: 0.35,
            swirl_radius: 0.05,
            swirl_grip: 2.0,
            swirl_tumble: 0.0,
            swirl_height: 0.16,
            jet_reach: 3.0,
            drain: 25.0,
            drain_reach: 0.12,
            drain_depth: 0.16,
            mote_fall: 0.02,
            mote_radius: 0.36,
            mote_disc: true,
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

        Mode::Ribbons => Tuning {
            jet_width: 0.014,
            jet_depth: 0.035,
            jet_speed: 0.01,
            band_speed: 0.04,
            jet_heat: 0.3,
            jet_smoke: 0.1,
            expansion: 3.0,
            flare_speed: 0.12,
            flare_reach: 1.5,
            swirl_speed: 0.02,
            mid_swirl: 0.035,
            kick_swirl: 0.04,
            swirl_radius: 0.32,
            swirl_grip: 0.6,
            swirl_tumble: 0.05,
            jet_reach: 3.0,
            particle_trace: true,
            turbulence: 0.22,
            high_turbulence: 0.25,
            kick_turbulence: 0.5,
            confinement: 0.0,
            high_confinement: 0.3,
            particle_turbulence: 0.002,
            cooling: 0.35,
            density_decay: 0.25,
            particle_decay: 0.14,
            velocity_decay: 0.5,
            ..base
        },

        Mode::Rings => Tuning {
            jet_width: 0.018,
            jet_depth: 0.05,
            jet_speed: 0.08,
            band_speed: 0.65,
            flare_speed: 0.9,
            swirl_speed: 0.28,
            mid_swirl: 0.32,
            kick_swirl: 0.3,
            swirl_radius: 0.12,
            swirl_grip: 5.0,
            swirl_tumble: 0.05,
            jet_reach: 3.0,
            swirl_height: 0.2,
            orb_grip: 30.0,
            orb_shell: 0.05,
            orb_peel: 0.2,
            level_release: 0.9,
            particle_trace: true,
            latitude_hold: 1.0,
            latitude_reach: 0.3,
            ring_speed: 0.9,
            calm_root: 0.05,
            turbulence: 1.0,
            high_turbulence: 0.5,
            kick_turbulence: 2.0,
            cooling: 0.7,
            ..base
        },

        Mode::Head => Tuning {
            jet_width: 0.011,
            jet_depth: 0.04,
            jet_speed: 0.14,
            band_speed: 0.6,
            flare_speed: 0.6,
            flare_reach: 1.5,
            swirl_speed: 0.02,
            mid_swirl: 0.03,
            kick_swirl: 0.04,
            swirl_radius: 0.3,
            turbulence: 2.5,
            high_turbulence: 2.0,
            kick_turbulence: 3.0,
            confinement: 3.5,
            cooling: 0.45,
            density_decay: 0.3,
            particle_decay: 0.3,
            ..base
        },

        Mode::Circuit => Tuning {
            jet_width: 0.008,
            jet_heat: 0.0,
            jet_smoke: 0.0,
            cooling: 1.6,
            density_decay: 0.8,
            flare_reach: 1.5,
            high_flare_reach: 0.4,
            fade: (0.9, 1.0),
            particle_fade: 0.0,
            wrap: true,
            particle_decay: 0.01,
            lifetime: 2880,
            glow: Some(CIRCUIT_GLOW),
            idle: 0.4,
            ..still(base)
        },

        Mode::Fission => Tuning {
            jet_width: 0.01,
            jet_heat: 0.5,
            jet_smoke: 0.2,
            cooling: 1.4,
            density_decay: 0.12,
            flare_reach: 1.5,
            high_flare_reach: 0.4,
            particle_drag: 0.15,
            turbulence: 0.5,
            high_turbulence: 0.4,
            kick_turbulence: 1.0,
            turbulence_scale: 0.18,
            turbulence_rate: 0.12,
            confinement: 2.0,
            velocity_decay: 0.9,
            particle_decay: 0.08,
            lifetime: 1440,
            fade: (0.9, 1.0),
            particle_fade: 0.0,
            wrap: true,
            ..still(base)
        },

        Mode::Tendrils => Tuning {
            jet_width: 0.008,
            jet_heat: 0.0,
            jet_smoke: 0.0,
            cooling: 1.6,
            // Its pops throw sparks, not smoke: what the blast fire leaves is gone within a frame or two.
            density_decay: 12.0,
            flare_reach: 1.5,
            high_flare_reach: 0.4,
            particle_drag: 0.1,
            turbulence: 0.4,
            confinement: 1.0,
            velocity_decay: 0.9,
            particle_decay: 0.02,
            lifetime: 2880,
            fade: (0.9, 1.0),
            particle_fade: 0.0,
            wrap: true,
            glow: Some(TENDRIL_GLOW),
            idle: 0.4,
            ..still(base)
        },

        Mode::Mandala => Tuning {
            jet_width: 0.01,
            jet_heat: 0.0,
            jet_smoke: 0.0,
            cooling: 1.6,
            density_decay: 0.5,
            particle_decay: 0.0,
            lifetime: 360,
            fade: (0.45, 0.5),
            idle: 0.4,
            ..still(base)
        },

        Mode::Swarm => Tuning {
            jet_width: 0.01,
            jet_heat: 0.0,
            jet_smoke: 0.0,
            cooling: 1.6,
            density_decay: 0.5,
            particle_decay: 0.08,
            lifetime: 720,
            fade: (0.45, 0.5),
            idle: 0.5,
            ..still(base)
        },

        Mode::Reef => Tuning {
            jet_width: 0.008,
            jet_heat: 0.0,
            jet_smoke: 0.0,
            cooling: 1.6,
            density_decay: 0.3,
            particle_decay: 0.005,
            lifetime: 2880,
            fade: (0.9, 1.0),
            particle_fade: 0.0,
            wrap: true,
            glow: Some(REEF_GLOW),
            idle: 0.5,
            mote_fall: 0.008,
            ..still(base)
        },

        Mode::Storm => Tuning {
            jet_width: 0.01,
            jet_heat: 0.5,
            jet_smoke: 0.7,
            cooling: 1.2,
            density_decay: 0.18,
            flare_reach: 1.5,
            high_flare_reach: 0.4,
            particle_drag: 0.1,
            turbulence: 1.2,
            high_turbulence: 0.5,
            kick_turbulence: 1.0,
            turbulence_scale: 0.2,
            turbulence_rate: 0.12,
            confinement: 2.5,
            velocity_decay: 0.8,
            particle_decay: 0.1,
            lifetime: 900,
            fade: (0.9, 1.0),
            particle_fade: 0.0,
            wrap: true,
            mote_fall: 0.6,
            ..still(base)
        },

        Mode::Ink => Tuning {
            jet_width: 0.034,
            jet_depth: 0.06,
            jet_speed: 0.012,
            band_speed: 0.07,
            flare_speed: 0.1,
            expansion: 12.0,
            jet_smoke: 0.7,
            density_decay: 0.03,
            cooling: 1.5,
            swirl_speed: 0.014,
            mid_swirl: 0.014,
            kick_swirl: 0.015,
            swirl_radius: 0.35,
            turbulence: 1.1,
            high_turbulence: 0.35,
            kick_turbulence: 0.6,
            confinement: 3.5,
            high_confinement: 1.2,
            turbulence_scale: 0.22,
            turbulence_rate: 0.15,
            velocity_decay: 0.7,
            particle_decay: 0.12,
            particle_turbulence: 0.003,
            particle_drag: 3.0,
            fade: (0.43, 0.5),
            lifetime: 1440,
            ..base
        },
    }
}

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

pub fn jets_cut(base: Tuning) -> Tuning {
    Tuning {
        jet_reach: 3.0,
        band_speed: 0.5,
        turbulence: 1.8,
        confinement: 2.0,
        high_confinement: 3.2,
        velocity_decay: 0.85,
        ..base
    }
}

pub fn wormhole(base: Tuning) -> Tuning {
    Tuning {
        drain: 7.0,
        drain_reach: 0.035,
        swirl_speed: 0.05,
        mid_swirl: 0.08,
        swirl_radius: 0.12,
        mote_fall: 0.025,
        mote_radius: 0.42,
        ..jets_cut(base)
    }
}

const CLIMB: f32 = 1.1;
const CLIMB_EASE: f32 = 0.25;

const SITS_EASE: f32 = 0.6;

const ORB_IDLE: f32 = 0.3;
const ORB_LEVEL: f32 = 0.45;
const ORB_FLARE: f32 = 0.6;

const HEAD_CORE: f32 = 0.012;
const HEAD_SWELL: f32 = 0.8;
const HEAD_FLARE: f32 = 0.8;

const HEAD_IDLE: f32 = 0.45;

/// The newest big blast, for the camera to play to: focus on it, surge towards it, slow down for it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cue {
    pub point: Vec3,
    pub age: f32,
    pub strength: f32,
}

const CUE_LIFE: f32 = 2.0;

/// How far a big blast slows the simulation's clock, and how fast it comes back.
const SLOW_DEPTH: f32 = 0.6;
const SLOW_FALL: f32 = 0.6;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Focus {
    pub centre: Vec3,
    pub radius: f32,
    pub colour: Vec3,
    pub strength: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Emitter {
    pub origin: Vec3,
    pub direction: Vec3,
    pub energy: f32,
    pub colour: Vec3,
    pub glow: f32,
    pub tint: f32,
}

/// Must match `Params` in `sim_common.wgsl`.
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
    skin: f32,

    jet_reach: f32,
    swirl_height: f32,
    orb_grip: f32,
    orb_shell: f32,
    orb_peel: f32,
    trace: f32,
    latitude_hold: f32,
    latitude_reach: f32,
    ring: f32,
    shove: f32,
    spark_start: u32,
    spark_count: u32,

    waves: [[f32; 4]; 2],

    drain: [f32; 4],
    motes: [f32; 4],

    poke: [f32; 4],
    sight: [f32; 4],
    hand: [f32; 4],
    stir: [f32; 4],
    touch: [f32; 4],
    seed: [f32; 4],
    flow: [f32; 4],
    flow_shape: [f32; 4],

    origins: [[f32; 4]; MAX_EMITTERS],
    directions: [[f32; 4]; MAX_EMITTERS],
    colours: [[f32; 4]; MAX_EMITTERS],
    shapes: [[f32; 4]; MAX_EMITTERS],
    trails: [[f32; 4]; MAX_EMITTERS],
    sides: [[f32; 4]; MAX_EMITTERS],
    bends: [[f32; 4]; MAX_EMITTERS],
    extras: [[f32; 4]; MAX_EMITTERS],
    blasts: [[f32; 4]; crate::blasts::MOST],
    blast_fire: [[f32; 4]; crate::blasts::MOST],
    tempo: [f32; 4],
    clock: [f32; 4],
    burst: [f32; 4],
    spark_shape: [f32; 4],
    bolt: [f32; 4],
}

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

struct Timer {
    set: wgpu::QuerySet,
    resolve: wgpu::Buffer,
    read: wgpu::Buffer,
    count: u32,
}

pub struct Sim {
    gpu: Gpu,
    cells: u32,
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

    time: f64,
    clock: Clock,
    volume: f32,
    ring: f32,
    advanced: bool,
    lay: f32,
    frame: u32,
    trigger: Trigger,
    high_trigger: Trigger,
    fired: u64,
    high_fired: u64,
    flare: f32,
    high_flare: f32,
    kick: f32,
    rest: f32,
    look: Look,
    emitters: Vec<Emitter>,
    axis: Vec3,
    head: Head,
    strands: [Head; RIBBONS],
    climbs: [f32; RIBBONS],
    focus: Option<Focus>,
    sits: f32,

    trail: TrailColour,
    persistence: f32,
    beat: f32,
    sparks: f32,
    drift: f32,
    swell: f32,
    swell_mean: f32,
    waves: [(f32, f32); WAVES],
    spark_start: u32,
    spark_count: u32,
    burst_sparks: u32,
    spark_life: f32,

    shapes: [Shape; MAX_EMITTERS],
    seeds: Vec<Seed>,
    ribbon_sides: [Vec3; RIBBONS],
    ribbon_roots: [Vec3; RIBBONS],
    lines: [f32; MAX_EMITTERS],
    circuit: Circuit,
    fission: Fission,
    tendrils: Tendrils,
    storm: Fission,
    reef: Reef,
    swarm: Swarm,
    mandala: Mandala,
    bolt_now: Option<(Vec3, Vec3)>,
    calm: bool,
    rested: f32,
    hits: Hits,
    jet_bands: [usize; MAX_EMITTERS],
    births: [[f32; 4]; MAX_EMITTERS],
    band_ab: [[f32; 2]; MAX_JETS],
    kicked: (f32, f32),
    held_kick: f32,
    touch: Touch,
}

#[derive(Clone, Copy, Debug)]
struct Seed {
    trail: [f32; 4],
    side: [f32; 4],
    bend: [f32; 4],
    gain: f32,
    birth: Option<f32>,
    share: Option<f32>,
    laying: f32,
    /// A splat kind this emitter's particles take whatever the scene seeds, or 0 for the scene's.
    kind: f32,
    /// A fade of its own a second, for particles that move with a shape and mustn't smear behind it.
    fade: f32,
    /// How much brighter than the scene's other particles this emitter's are.
    bright: f32,
}

impl Default for Seed {
    fn default() -> Seed {
        Seed {
            trail: [0.0; 4],
            side: [0.0; 4],
            bend: [0.0; 4],
            gain: 1.0,
            birth: None,
            share: None,
            laying: 0.0,
            kind: 0.0,
            fade: 0.0,
            bright: 1.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct Shape {
    note: f32,
    gust: f32,
    clock: f64,
    band: f32,
}

const SHAPE_CLOCK: (f32, f32, f32) = (0.5, 0.8, 1.2);

const GUST_RISE: f32 = 0.25;
const GUST_TIME: f32 = 0.3;

const SHAPE_NOTE_EASE: f32 = 0.2;

const GUST_SHARE: f32 = 0.5;

impl Sim {
    pub fn new(gpu: &Gpu) -> Sim {
        Sim::with(gpu, Tuning::default(), Mode::default())
    }

    pub fn with_mode(gpu: &Gpu, mode: Mode) -> Sim {
        Sim::with(gpu, Tuning::default(), mode)
    }

    pub fn with(gpu: &Gpu, tuning: Tuning, mode: Mode) -> Sim {
        Sim::sized(gpu, tuning, mode, N)
    }

    /// `cells` has to be the size of the fields this sim steps.
    pub fn sized(gpu: &Gpu, tuning: Tuning, mode: Mode, cells: u32) -> Sim {
        let common = include_str!("shaders/sim_common.wgsl");
        let pipeline =
            |label: &str, source: &str| gpu.compute(label, &format!("{common}\n{source}"), "main");
        let pipelines = Pipelines {
            advect: pipeline("sim advect", include_str!("shaders/sim_advect.wgsl")),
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
                    tuning.max_speed * cells as f32,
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

        let timer = gpu
            .device
            .features()
            .contains(wgpu::Features::TIMESTAMP_QUERY)
            .then(|| Timer::new(gpu, 2 * (8 + tuning.iterations)));

        Sim {
            gpu: gpu.clone(),
            cells,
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
            volume: 0.0,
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
            circuit: Circuit::default(),
            fission: Fission::default(),
            tendrils: Tendrils::default(),
            storm: Fission::with(STORM),
            reef: Reef::default(),
            swarm: Swarm::default(),
            mandala: Mandala::default(),
            bolt_now: None,
            calm: false,
            rested: 0.0,
            hits: Hits::default(),
            jet_bands: [0; MAX_EMITTERS],
            births: [[0.0; 4]; MAX_EMITTERS],
            band_ab: [[0.0; 2]; MAX_JETS],
            kicked: (0.0, 0.0),
            held_kick: 0.0,
            touch: Touch::default(),
            burst_sparks: 0,
        }
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    pub fn set_mode(&mut self, mode: Mode) {
        if mode == Mode::Fission && self.mode != Mode::Fission {
            self.fission.regrow();
        }
        self.mode = mode;
        self.retune();
    }

    pub fn set_calm(&mut self, calm: bool) {
        self.calm = calm;
    }

    /// Where the camera is and what it looks at, so the fission can pop what's in view.
    pub fn watch(&mut self, eye: Vec3, target: Vec3) {
        if eye.is_finite() && target.is_finite() {
            let forward = (target - eye).normalize_or(Vec3::NEG_Z);
            self.fission.watch(eye, forward);
            self.tendrils.watch(eye, forward);
            self.storm.watch(eye, forward);
            self.reef.watch(eye, forward);
        }
    }

    fn retune(&mut self) {
        self.tuning = tuning_for(self.mode, self.base);
    }

    pub fn glow(&self) -> Option<(Glow, Vec<[f32; 4]>)> {
        let mut glow = self.tuning.glow?;
        glow.cool *= self.persistence;
        glow.reach *= self.persistence;
        Some((
            glow,
            self.hits.uniform(&self.jet_bands, &self.band_ab, self.time),
        ))
    }

    pub fn bands_now(&self) -> [[f32; 2]; MAX_EMITTERS] {
        std::array::from_fn(|i| self.band_ab[self.jet_bands[i].min(MAX_JETS - 1)])
    }

    pub fn set_music_clock(&mut self, hold: f32) {
        self.clock.set_hold(hold);
    }

    /// The scene's own blasts, for the scenes that have them.
    fn scene_blasts(&self) -> Option<&crate::blasts::Blasts> {
        match self.mode {
            Mode::Fission => Some(self.fission.blasts()),
            Mode::Tendrils => Some(self.tendrils.blasts()),
            Mode::Storm => Some(self.storm.blasts()),
            _ => None,
        }
    }

    pub fn cue(&self) -> Option<Cue> {
        self.scene_blasts()?
            .blasts()
            .iter()
            .rev()
            .find(|b| !b.beat)
            .filter(|b| b.age < CUE_LIFE)
            .map(|b| Cue {
                point: b.centre,
                age: b.age,
                strength: b.strength.min(1.2),
            })
    }

    fn slowed(&self) -> f32 {
        self.cue().map_or(1.0, |cue| {
            1.0 - SLOW_DEPTH * cue.strength.min(1.0) * (-cue.age / SLOW_FALL).exp()
        })
    }

    /// This step's bolt of lightning, from where to where, if one was thrown.
    pub fn bolt(&self) -> Option<(Vec3, Vec3)> {
        self.bolt_now
    }

    pub fn blast_flash(&self) -> f32 {
        self.scene_blasts().map_or(0.0, |blasts| blasts.fresh())
    }

    pub fn pace(&self) -> f32 {
        self.clock.pace()
    }

    /// How loud the track is now, 0 to 1, for a camera that moves with the music.
    pub fn volume(&self) -> f32 {
        self.volume
    }

    pub fn axis(&self) -> Vec3 {
        self.axis
    }

    pub fn tuning(&self) -> Tuning {
        self.tuning
    }

    pub fn tune(&mut self, change: impl FnOnce(&mut Tuning)) {
        change(&mut self.tuning);
        self.tuning.iterations = self.tuning.iterations.clamp(1, self.base.iterations);
    }

    pub fn focus(&self) -> Option<Focus> {
        self.focus
    }

    pub fn set_look(&mut self, look: &Look) {
        self.look = *look;
    }

    pub fn set_trail_colour(&mut self, trail: TrailColour) {
        self.trail = trail;
    }

    pub fn set_persistence(&mut self, persistence: f32) {
        self.persistence = if persistence.is_finite() {
            persistence.clamp(0.25, 4.0)
        } else {
            1.0
        };
    }

    pub fn set_beat(&mut self, beat: f32) {
        self.beat = if beat.is_finite() {
            beat.clamp(0.0, 2.0)
        } else {
            0.0
        };
    }

    pub fn set_sparks(&mut self, amount: f32) {
        self.sparks = if amount.is_finite() {
            amount.clamp(0.0, 2.0)
        } else {
            0.0
        };
    }

    pub fn set_emitter_drift(&mut self, amount: f32) {
        self.drift = if amount.is_finite() {
            amount.clamp(0.0, 5.0)
        } else {
            0.0
        };
    }

    pub fn touch(&mut self, touch: Touch) {
        let numbers = [
            touch.reach,
            touch.depth,
            touch.eddy,
            touch.grip,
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
                eddy: touch.eddy.clamp(0.0, 0.2),
                stir: touch.stir.clamp_length_max(1.5),
                grip: touch.grip.clamp(0.0, 20.0),
                hover: touch.hover.clamp(0.0, 1.0),
                ..touch
            }
        } else {
            Touch::default()
        };
    }

    pub fn touching(&self) -> Touch {
        self.touch
    }

    pub fn waves(&self) -> [[f32; 4]; 2] {
        let mut out = [[0.0; 4]; 2];
        for (i, &(since, strength)) in self.waves.iter().enumerate() {
            let at = &mut out[i / 2][2 * (i % 2)..2 * (i % 2) + 2];
            at[0] = since * WAVE_SPEED;
            at[1] = self.beat * strength * (-since / WAVE_LIFE).exp();
        }
        out
    }

    pub fn ring_step(&self) -> u32 {
        self.frame % self.tuning.lifetime
    }

    pub fn resting(&self) -> bool {
        self.holding()
    }

    pub fn lifetime(&self) -> u32 {
        self.tuning.lifetime
    }

    fn going(&self) -> f32 {
        1.0 - smoothstep(REST_GOING.0, REST_GOING.1, self.rest)
    }

    fn holding(&self) -> bool {
        self.going() <= 0.0
    }

    fn lingering(&self) -> f32 {
        let dark = smoothstep(REST_DARK.0, REST_DARK.1, self.rested);
        (1.0 - REST_LINGER * self.rest) * (1.0 + REST_DARK.2 * dark)
    }

    fn surge(&self) -> f32 {
        ((self.swell - self.swell_mean) * SURGE_GAIN).clamp(-1.0, 1.0)
    }

    pub fn emitters(&self) -> &[Emitter] {
        &self.emitters
    }

    pub fn fired(&self) -> u64 {
        self.fired
    }

    pub fn high_fired(&self) -> u64 {
        self.high_fired
    }

    pub fn radius(&self) -> f32 {
        self.mode.sphere(SPHERE_RADIUS)
    }

    pub fn step(&mut self, fields: &mut Fields, drive: &Drive, dt: f32) {
        // A hitch longer than this would trace too far in one go.
        let wall = if dt.is_finite() {
            dt.clamp(1.0 / 240.0, 1.0 / 20.0)
        } else {
            1.0 / 60.0
        };
        let drive = clean(drive);

        let pace = self.listen(&drive, wall);
        let dt = wall * pace * self.slowed();
        self.time += f64::from(dt);
        self.lay += dt;

        let frozen = self.holding() && self.tuning.glow.is_some();
        if !frozen {
            self.ring += pace;
        }
        self.advanced = self.ring >= 1.0;
        if self.advanced {
            self.ring = (self.ring - 1.0).min(1.0);
            self.frame = self.frame.wrapping_add(1);
            // The ring counts round by the lifetime, so wrapping past u32 would jump it.
            if self.frame == u32::MAX - u32::MAX % LIFETIMES {
                self.frame = 0;
            }
        }

        self.move_emitters(&drive, dt, wall);
        let params = self.params(&drive, dt);
        self.gpu
            .queue
            .write_buffer(&self.params, 0, bytemuck::bytes_of(&params));

        if self.tuning.glow.is_some() && self.advanced && !self.holding() {
            let row = u64::from(self.frame % self.tuning.lifetime) * MAX_EMITTERS as u64 * 16;
            self.gpu
                .queue
                .write_buffer(&fields.births, row, bytemuck::cast_slice(&self.births));
        }
        if self.advanced {
            self.lay = 0.0;
        }

        if dt <= 0.0 && !self.advanced {
            return;
        }

        let mut encoder = self.gpu.device.create_command_encoder(&Default::default());
        let uniform = || self.params.as_entire_binding();
        let mut slot = 0;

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
        let groups = self.cells.div_ceil(4);
        pass.dispatch_workgroups(groups, groups, groups);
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

    pub fn motes_fly(&self) -> bool {
        self.tuning.mote_radius > 0.0
    }

    pub fn sparks_flying(&self) -> bool {
        self.sparks > 0.0 || self.spark_life > 0.0
    }

    fn listen(&mut self, drive: &Drive, wall: f32) -> f32 {
        let tuning = self.tuning;
        let dt = wall;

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

        let toward = |from: f32, to: f32, tau: f32| from + (to - from) * (1.0 - (-dt / tau).exp());
        let rise = if drive.level > self.swell {
            SURGE_EASE.0
        } else {
            SURGE_EASE.1
        };
        self.swell = toward(self.swell, drive.level, rise);
        self.swell_mean = toward(self.swell_mean, self.swell, SURGE_MEAN);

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
            self.band_ab[b] = [lab.y, lab.z];
        }
        let struck = self.hits.listen(&bands, self.time, wall);

        let open = drive.open.clamp(0.0, 1.0);
        let heard = crate::clock::Heard {
            going: self.going(),
            hit: struck.max(kicked).max(high_kicked) * (0.3 + 0.7 * open),
            level: drive.heard.loudness,
        };

        // The camera's pace is the track's loudness as it plays, with only enough smoothing to hide jitter.
        let stopped = drive.playing == Some(false);
        let loud = drive.heard.loudness;
        let goal = if stopped || !loud.is_finite() {
            0.0
        } else {
            ((loud - VOLUME.0) / (VOLUME.1 - VOLUME.0)).clamp(0.0, 1.0)
        };
        self.volume += (goal - self.volume) * (1.0 - (-wall / VOLUME_EASE).exp());

        self.clock.advance(&heard, wall)
    }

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
        self.burst_sparks = 0;
        self.bolt_now = None;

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

        let turn = (self.time * f64::from(tuning.drift)
            + f64::from(drive.phase) * f64::from(tuning.phase_turn))
        .rem_euclid(std::f64::consts::TAU) as f32;
        let clock = (self.time % 3600.0) as f32;
        self.axis = self.mode.axis(self.time as f32, tuning.swirl_tumble);

        let music = 0.5 * drive.level + 0.5 * drive.energy(0.1);
        self.head.advance((music + 0.5 * self.flare).min(1.0), dt);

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
            head_radius: self.head_radius(),
            strands: self.strands.map(|h| h.position),
            strand_headings: self.strands.map(|h| h.heading),
            ..Moment::default()
        };
        self.seeds.clear();
        self.ribbon_seeds();
        self.scene_tips(&mut moment, drive, (kicked, high_kicked), wall);

        self.emitters.clear();
        let (mut placed, mut weights) = (0.0, 0.0);
        for (i, place) in self
            .mode
            .places(&moment)
            .into_iter()
            .take(MAX_EMITTERS)
            .enumerate()
        {
            let breath = 0.65 + 0.35 * (clock * tuning.breath + i as f32 * 2.4).sin();
            let idle = tuning.idle * breath * drive.open * self.going();

            let mut band = drive.energy(place.at) * (1.0 - LEVEL_SHARE + LEVEL_SHARE * drive.level);
            if matches!(
                self.mode,
                Mode::Ribbons
                    | Mode::Circuit
                    | Mode::Fission
                    | Mode::Tendrils
                    | Mode::Storm
                    | Mode::Reef
            ) {
                let eased = &mut self.lines[i];
                *eased += (band - *eased) * (1.0 - (-dt / LINE_EASE).exp());
                band = *eased;
            }

            let (energy, light, tint) = if self.mode == Mode::Row {
                (
                    (ROW_BASE + (1.0 - ROW_BASE) * band) * self.going(),
                    1.0,
                    1.0,
                )
            } else {
                (idle + (1.0 - idle) * band, 1.0, 1.0)
            };

            let reach = 1.0 - smoothstep(0.6 * tuning.flare_reach, tuning.flare_reach, place.at);
            let high_reach = smoothstep(
                1.0 - tuning.high_flare_reach,
                1.0 - 0.6 * tuning.high_flare_reach,
                place.at,
            );
            let flare = (self.flare * reach).max(self.high_flare * high_reach);
            let mut place = self.mode.steer(place, &moment, band, flare);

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

            let wander = self.drift * drift_share(self.mode);
            if wander > 0.0 {
                let (first, second) = across(place.direction);
                let k = shape.clock as f32;
                let f = i as f32;
                let x = (k * 0.9 + f * 2.1).sin() + 0.5 * (k * 2.3 + f * 0.7).sin();
                let y = (k * 0.7 + f * 1.3).cos() + 0.5 * (k * 1.9 + f * 3.1).sin();

                let reach = wander * (1.0 + DRIFT_HIT * shape.gust.max(flare.min(1.0))) / 1.5;
                let off = first * x + second * y;
                place.origin += off * DRIFT * reach;
                place.direction = (place.direction + off * DRIFT_TILT * reach).normalize();
            }
            if self.mode == Mode::Head {
                place.origin = moment.head + place.direction * moment.head_radius;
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

            let gain = self.seeds.get(i).map_or(1.0, |seed| seed.gain);

            self.jet_bands[i] = ((place.at * MAX_JETS as f32) as usize).min(MAX_JETS - 1);

            let born = match self.seeds.get(i).and_then(|seed| seed.birth) {
                Some(heat) => heat,
                None => crate::glow::birth(band, flare) * self.going(),
            };
            let held = self.births[i][0] * (-dt / BIRTH_HOLD).exp();
            let ab = self.band_ab[self.jet_bands[i]];
            self.births[i] = [born.max(held), ab[0], ab[1], 1.0];

            self.emitters.push(Emitter {
                origin: place.origin,
                direction: place.direction,
                energy: (energy + flare) * gain,
                colour,
                glow: self.look.glow(place.at) * light,
                tint,
            });
        }

        let sits = placed / f32::max(weights, 1e-6);
        self.sits += (sits - self.sits) * (1.0 - (-dt / SITS_EASE).exp());
        self.focus = self.focus_now(drive);
    }

    fn ribbon_seeds(&mut self) {
        let cells = self.cells as f32;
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

            let root = strand.position - strand.heading * RIBBON_ROOT;
            let last = self.ribbon_roots[k];
            if self.advanced || self.mode != Mode::Ribbons {
                self.ribbon_roots[k] = root;
            }
            if self.mode != Mode::Ribbons {
                continue;
            }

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

    fn scene_tips(
        &mut self,
        moment: &mut Moment,
        drive: &Drive,
        (kicked, high_kicked): (f32, f32),
        wall: f32,
    ) {
        let lay = if self.advanced { self.lay } else { 0.0 };

        self.held_kick = self.held_kick.max(kicked);
        let kicked = if self.advanced {
            std::mem::take(&mut self.held_kick)
        } else {
            0.0
        };
        let cells = self.cells as f32;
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
                        ..Seed::default()
                    });
                }
            }

            Mode::Fission => {
                let hearing = crate::fission::Hearing {
                    energy,
                    open: drive.open,
                    kick: kicked,
                    high: high_kicked,
                    playing: self.rest < 0.5,
                    calm: self.calm,
                };

                self.fission.advance(&hearing, lay, wall);
                self.throw_burst(self.fission.blasts().fresh());
                let splats = self.fission.splats();
                self.splat_seeds(moment, &splats);
            }

            Mode::Storm => {
                let hearing = crate::fission::Hearing {
                    energy,
                    open: drive.open,
                    kick: kicked,
                    high: high_kicked,
                    playing: self.rest < 0.5,
                    calm: self.calm,
                };
                self.storm.advance(&hearing, lay, wall);
                if let Some(bolt) = self.storm.bolt() {
                    let spare = SPARKS - self.spark_count;
                    self.burst_sparks = ((STORM_BOLT * self.sparks.max(0.5)) as u32).min(spare);
                    self.spark_count += self.burst_sparks;
                    self.spark_life = SPARK_LIFE;
                    self.bolt_now = Some(bolt);
                }
                let splats = self.storm.splats();
                self.splat_seeds(moment, &splats);
            }

            Mode::Tendrils => {
                let hearing = crate::tendrils::Hearing {
                    energy,
                    open: drive.open,
                    kick: kicked,
                    high: high_kicked,
                    playing: self.rest < 0.5,
                    calm: self.calm,
                };
                if lay > 0.0 {
                    self.tendrils.advance(&hearing, lay, wall);
                }
                self.throw_burst(self.tendrils.blasts().fresh());
                let strands = self.tendrils.strands();
                self.strand_seeds(moment, &strands, TENDRIL_LINES, TENDRIL_HALF);
            }

            Mode::Mandala => {
                let hearing = crate::mandala::Hearing {
                    energy,
                    level: drive.level,
                    kick: kicked,
                    playing: self.rest < 0.5,
                    calm: self.calm,
                };
                self.mandala.advance(&hearing, lay, wall);
                let facing = crate::mandala::FACING;
                for (i, part) in self.mandala.parts().into_iter().enumerate() {
                    moment.tips[i] = Vec3::ZERO;
                    moment.tip_headings[i] = facing;
                    let seed = match part {
                        crate::mandala::Part::Petals {
                            radius,
                            count,
                            length,
                            width,
                            curl,
                            phase,
                            spin,
                            at,
                            weight,
                        } => {
                            moment.tip_at[i] = at;
                            Seed {
                                trail: [
                                    crate::fission::Kind::Petals.index(),
                                    radius * cells,
                                    count,
                                    phase,
                                ],
                                side: facing.extend(spin).to_array(),
                                bend: [length, width, curl, 0.0],
                                share: Some(weight),
                                kind: crate::fission::Kind::Petals.index(),
                                fade: MANDALA_FADE,
                                ..Seed::default()
                            }
                        }
                        crate::mandala::Part::Ripple { radius, at, weight } => {
                            moment.tip_at[i] = at;
                            Seed {
                                trail: [
                                    crate::fission::Kind::Ripple.index(),
                                    radius * cells,
                                    0.0,
                                    0.0,
                                ],
                                side: facing.extend(0.0).to_array(),
                                share: Some(weight),
                                kind: crate::fission::Kind::Ripple.index(),
                                fade: MANDALA_FADE,
                                ..Seed::default()
                            }
                        }
                    };
                    self.seeds.push(seed);
                }
            }

            Mode::Swarm => {
                let hearing = crate::swarm::Hearing {
                    energy,
                    kick: kicked,
                    high: high_kicked,
                    playing: self.rest < 0.5,
                    calm: self.calm,
                };
                self.swarm.advance(&hearing, lay, wall);
                for (i, leader) in self.swarm.leaders().into_iter().enumerate() {
                    moment.tips[i] = leader.position;
                    moment.tip_headings[i] = leader.heading;
                    moment.tip_at[i] = leader.at;
                    // A louder flock holds more of the points.
                    self.seeds.push(Seed {
                        trail: [leader.burst, leader.scatter, leader.strength, 0.0],
                        share: Some(SWARM_SHARE + leader.strength),
                        ..Seed::default()
                    });
                }
            }

            Mode::Reef => {
                let hearing = crate::reef::Hearing {
                    energy,
                    kick: kicked,
                    high: high_kicked,
                    playing: self.rest < 0.5,
                    calm: self.calm,
                };
                if lay > 0.0 {
                    self.reef.advance(&hearing, lay, wall);
                }
                let strands = self.reef.strands();
                self.strand_seeds(moment, &strands, REEF_LINES, REEF_HALF);

                for (j, jelly) in self.reef.jellies().into_iter().enumerate() {
                    let kinds = if jelly.school {
                        [Some(crate::fission::Kind::Fish), None]
                    } else {
                        [
                            Some(crate::fission::Kind::Bell),
                            Some(crate::fission::Kind::Hang),
                        ]
                    };
                    for (n, kind) in kinds.into_iter().enumerate() {
                        let i = crate::reef::TIPS + 2 * j + n;
                        moment.tips[i] = jelly.centre;
                        moment.tip_headings[i] = jelly.axis;
                        moment.tip_at[i] = jelly.at;
                        let Some(kind) = kind else {
                            self.seeds.push(Seed {
                                share: Some(0.0),
                                ..Seed::default()
                            });
                            continue;
                        };
                        let count = if jelly.school {
                            crate::reef::SCHOOL_FISH
                        } else {
                            0.0
                        };
                        self.seeds.push(Seed {
                            trail: [
                                kind.index(),
                                jelly.size * cells,
                                (jelly.seed & 0x00ff_ffff) as f32,
                                count,
                            ],
                            side: jelly
                                .axis
                                .extend(if jelly.school { 0.0 } else { JELLY_SPIN })
                                .to_array(),
                            bend: jelly.velocity.extend(0.0).to_array(),
                            share: Some(JELLY_SHARE[n]),
                            kind: kind.index(),
                            fade: JELLY_FADE,
                            bright: CREATURE_BRIGHT,
                            ..Seed::default()
                        });
                    }
                }
            }

            _ => {}
        }
    }

    /// Seeds for tips laying strands behind them, Tendrils' and Reef's.
    fn strand_seeds(&mut self, moment: &mut Moment, strands: &[Strand], lines: f32, half: f32) {
        let cells = self.cells as f32;
        for (i, strand) in strands.iter().enumerate() {
            moment.tips[i] = strand.position;
            moment.tip_headings[i] = strand.heading;
            moment.tip_at[i] = strand.at;

            let stretch = laid(strand.last, strand.position);
            self.seeds.push(Seed {
                trail: (strand.last * cells).extend(lines).to_array(),
                side: strand.side.extend(half * cells).to_array(),
                share: Some(stretch),
                laying: stretch * lines,
                ..Seed::default()
            });
        }
    }

    /// Seeds for clusters of splats, Fission's and the scenes that borrow its clusters.
    fn splat_seeds(&mut self, moment: &mut Moment, splats: &[crate::fission::Splat]) {
        let cells = self.cells as f32;
        for (i, splat) in splats.iter().enumerate() {
            moment.tips[i] = splat.centre;
            moment.tip_headings[i] = splat.axis;
            moment.tip_at[i] = splat.at;

            self.seeds.push(Seed {
                trail: [
                    splat.kind.index(),
                    splat.size * cells,
                    (splat.seed & 0x00ff_ffff) as f32,
                    0.0,
                ],
                side: splat.axis.extend(0.0).to_array(),
                gain: 1.0 + FISSION_BIRTH * splat.boost,
                share: Some(splat.weight),
                ..Seed::default()
            });
        }
    }

    /// Sparks out every way from a blast that just went off.
    fn throw_burst(&mut self, fresh: f32) {
        if fresh > 0.0 && self.sparks > 0.0 {
            let spare = SPARKS - self.spark_count;
            self.burst_sparks = ((FISSION_BURST * self.sparks * fresh) as u32).min(spare);
            self.spark_count += self.burst_sparks;
            self.spark_life = SPARK_LIFE;
        }
    }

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
            Mode::Head => Some(Focus {
                centre: self.head.position,
                radius: self.head_radius(),
                colour,
                strength: HEAD_IDLE * (0.5 + 0.5 * drive.open) * (1.0 - REST_DIM * self.rest)
                    + (1.0 - HEAD_IDLE) * self.head.strength
                    + flare,
            }),
            Mode::Jets
            | Mode::Row
            | Mode::Vortex
            | Mode::Ribbons
            | Mode::Ink
            | Mode::Circuit
            | Mode::Fission
            | Mode::Tendrils
            | Mode::Storm
            | Mode::Reef
            | Mode::Mandala => None,
            Mode::Swarm => Some(Focus {
                centre: self.swarm.middle(),
                radius: 0.0,
                colour,
                strength: 0.0,
            }),
        }
    }

    fn head_radius(&self) -> f32 {
        let flare = self.flare.max(self.high_flare);
        HEAD_CORE * (1.0 + HEAD_SWELL * self.head.strength + HEAD_FLARE * flare)
    }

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

        // Storm's bolts and Reef's water carry no sparks of their own on a kick.
        if self.sparks > 0.0 && !matches!(self.mode, Mode::Storm | Mode::Reef) {
            let spare = SPARKS - self.spark_count;
            let burst =
                SPARK_BURST * self.sparks * strength * if share < 1.0 { HIGH_SPARKS } else { 1.0 };
            self.spark_count += (burst as u32).min(spare);
            self.spark_life = SPARK_LIFE;
        }
    }

    fn params(&self, drive: &Drive, dt: f32) -> Params {
        let t = &self.tuning;
        let cells = self.cells as f32;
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
                    None if e.energy <= 0.0 => 0.0,
                    None if row => self.going(),
                    None => share(e.energy) + GUST_SHARE * shape.gust * share(e.energy.min(1.0)),
                },
            )
            .collect();
        let total: f32 = shares.iter().sum();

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
            let speed = t.jet_speed + t.band_speed * band + t.flare_speed * flare;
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
            if let Some(seed) = self.seeds.get(i) {
                extras[i][1] *= seed.bright;
                extras[i][2] = seed.kind;
                extras[i][3] = seed.fade;
            }
            shapes[i] = [shape.note, shape.gust, shape.clock as f32, 0.0];
            if let Some(seed) = self.seeds.get(i) {
                trails[i] = seed.trail;
                sides[i] = seed.side;
                bends[i] = seed.bend;

                if seed.share.is_some() {
                    let weight =
                        seed.laying * total / shares[i].max(1e-9) / self.lay.max(1e-4) / LAYING;
                    shapes[i][3] = weight.min(LAYING_MOST);
                }
            }
        }

        let touch = self.touch;
        let reach = if touch.reach > 0.0 {
            touch.reach.max(1e-3) * cells
        } else {
            0.0
        };

        let axis = self.axis;

        let breath = self.beat * self.surge();

        let mut blasts = [[0.0; 4]; crate::blasts::MOST];
        let mut blast_fire = [[0.0; 4]; crate::blasts::MOST];
        let live = self
            .scene_blasts()
            .map_or(&[][..], |blasts| blasts.blasts());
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
            n: self.cells,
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
                if t.wrap {
                    2.0
                } else if t.mote_disc {
                    1.0
                } else {
                    0.0
                },
            ],

            poke: (touch.point * cells).extend(reach).to_array(),
            sight: touch.sight.extend(touch.depth * cells).to_array(),
            hand: [0.0, touch.eddy * cells, 0.0, 0.0],
            stir: (touch.stir * cells).extend(touch.grip).to_array(),
            touch: [0.0; 4],
            seed: match self.mode {
                Mode::Row => [
                    1.0,
                    ROW_FLOOR * cells,
                    ROW_SOURCE.0 * cells,
                    ROW_SOURCE.1 * cells,
                ],
                Mode::Ribbons => [2.0, RIBBON_HAIR * cells, 0.0, RIBBON_WANDER],
                Mode::Circuit => [2.0, CIRCUIT_HAIR * cells, 0.0, 0.0],
                Mode::Fission | Mode::Storm => [3.0, 0.0, 0.0, 0.0],
                Mode::Tendrils => [2.0, TENDRIL_HAIR * cells, 0.0, TENDRIL_WANDER],
                Mode::Reef => [2.0, REEF_HAIR * cells, 0.0, 0.0],
                Mode::Swarm => [4.0, 0.0, 0.0, 0.0],
                Mode::Mandala => [3.0, 0.0, 0.0, 0.0],
                Mode::Ink => [0.0, INK_LUMPS, 0.0, 0.0],
                _ => [0.0; 4],
            },
            flow: match self.mode {
                Mode::Fission | Mode::Storm => [0.0, 0.0, 0.0, FISSION_FLOW.0],
                Mode::Tendrils => [0.0, 0.0, 0.0, TENDRIL_FLOW.0],
                _ => [0.0; 4],
            },
            flow_shape: [
                match self.mode {
                    Mode::Fission | Mode::Storm => FISSION_FLOW.1,
                    Mode::Tendrils => TENDRIL_FLOW.1,
                    _ => 0.0,
                },
                match self.mode {
                    Mode::Fission | Mode::Storm => FISSION_FLOW.2,
                    Mode::Tendrils => TENDRIL_FLOW.2,
                    _ => 0.0,
                },
                t.particle_fade,
                if t.wrap { 1.0 } else { 0.0 },
            ],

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
            burst: match (self.bolt_now, live.last()) {
                (Some((from, _)), _) if self.burst_sparks > 0 => {
                    (from * cells).extend(self.burst_sparks as f32).to_array()
                }
                (None, Some(blast)) if self.burst_sparks > 0 => (blast.centre * cells)
                    .extend(self.burst_sparks as f32)
                    .to_array(),
                _ => [0.0; 4],
            },
            bolt: match self.bolt_now {
                Some((_, to)) if self.burst_sparks > 0 => (to * cells).extend(1.0).to_array(),
                _ => [0.0; 4],
            },
            spark_shape: match self.mode {
                Mode::Fission | Mode::Tendrils | Mode::Swarm | Mode::Mandala => FISSION_SPARKS,
                Mode::Storm => STORM_SPARKS,
                _ => SPARK_SHAPE,
            },
        }
    }
}

fn drift_share(mode: Mode) -> f32 {
    match mode {
        Mode::Ribbons
        | Mode::Circuit
        | Mode::Fission
        | Mode::Tendrils
        | Mode::Storm
        | Mode::Reef
        | Mode::Swarm
        | Mode::Mandala => 0.0,
        Mode::Head => 0.5,
        Mode::Rings => 0.6,
        Mode::Ink => 1.5,
        Mode::Jets | Mode::Row | Mode::Vortex => 1.0,
    }
}

fn across(axis: Vec3) -> (Vec3, Vec3) {
    let side = if axis.x.abs() > 0.9 { Vec3::Z } else { Vec3::X };
    let first = axis.cross(side).normalize_or(Vec3::Y);
    (first, axis.cross(first))
}

const RIBBON_LINES: f32 = 7.0;
const RIBBON_HALF: f32 = 0.009;
const RIBBON_HAIR: f32 = 0.0007;

const RIBBON_WANDER: f32 = 0.7;

const CIRCUIT_LINES: f32 = 4.0;
const CIRCUIT_HALF: f32 = 0.0045;
const CIRCUIT_HAIR: f32 = 0.00012;

/// How much brighter a fission cluster's new particles are while its blast or pop is fresh.
const FISSION_BIRTH: f32 = 1.5;

/// Sparks a fission blast throws from its centre, before the Sparkle setting scales them.
const FISSION_BURST: f32 = 1600.0;

/// The curl flow the fission's particles drift on: speed, scale and how fast it turns over.
const FISSION_FLOW: (f32, f32, f32) = (0.004, 0.05, 0.08);

/// A spark's fade rates per second (the slowest and the quickest), its speed, and 1 to fly out every way.
const SPARK_SHAPE: [f32; 4] = [3.5, 8.0, 0.85, 0.0];
/// Each jellyfish's share of the particles born a step, its bell's and its strands', beside the tips' laid lengths.
const JELLY_SHARE: [f32; 2] = [0.012, 0.012];
const JELLY_FADE: f32 = 1.5;
const JELLY_SPIN: f32 = 0.4;

/// Creatures stand out against the dimmer reef.
const CREATURE_BRIGHT: f32 = 3.0;

/// How fast a petal's particles fade a second, so a turning layer leaves no smear.
const MANDALA_FADE: f32 = 2.2;

const REEF_LINES: f32 = 3.0;
const REEF_HALF: f32 = 0.0025;
const REEF_HAIR: f32 = 0.0003;

const REEF_GLOW: Glow = Glow {
    cool: 3.0,
    floor: 0.3,
    chroma: 0.6,
    speed: 4.0,
    reach: 8.0,
    ramp: 0.3,
    fade: 40.0,
};

const TENDRIL_LINES: f32 = 4.0;
const TENDRIL_HALF: f32 = 0.006;
const TENDRIL_HAIR: f32 = 0.0004;
const TENDRIL_WANDER: f32 = 0.3;

/// The curl flow a tendril's laid strands drift on: speed, scale and how fast it turns over.
const TENDRIL_FLOW: (f32, f32, f32) = (0.007, 0.06, 0.1);

const TENDRIL_GLOW: Glow = Glow {
    cool: 2.0,
    floor: 0.25,
    chroma: 0.5,
    speed: 8.0,
    reach: 6.0,
    ramp: 0.3,
    fade: 25.0,
};

/// On rox's loudness scale, peak dB from -66 up: the camera stands still at the first and runs flat out at the second.
const VOLUME: (f32, f32) = (0.5, 0.95);
const VOLUME_EASE: f32 = 0.06;

const SWARM_SHARE: f32 = 0.15;

/// How ragged the edge of one of Ink's puffs is: the share of its size the lumps add and take.
const INK_LUMPS: f32 = 0.6;

/// Sparks a bolt of lightning is drawn with, before the Sparkle setting scales them (never below half).
const STORM_BOLT: f32 = 9000.0;

/// A bolt's sparks hang still where they're laid for about a third of a second, then fade.
const STORM_SPARKS: [f32; 4] = [2.8, 4.5, 0.0, 2.0];

const FISSION_SPARKS: [f32; 4] = [0.9, 2.4, 0.7, 1.0];

fn laid(from: Vec3, to: Vec3) -> f32 {
    from.distance(to) + 1e-5
}

const LAYING: f32 = 10.0;
const LAYING_MOST: f32 = 20.0;

const LINE_EASE: f32 = 0.08;

fn share(energy: f32) -> f32 {
    0.02 * (energy / 0.1).min(1.0) + energy * energy
}

fn smoothstep(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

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

#[derive(Clone, Copy, Debug, Default)]
pub struct Trigger {
    held: f32,
}

impl Trigger {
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

pub fn read_volume(gpu: &Gpu, volume: &Volume) -> Vec<[f32; 4]> {
    let n = volume.texture.width();
    let row = n * 8;
    let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("sim volume readback"),
        size: u64::from(row * n * n),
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
                rows_per_image: Some(n),
            },
        },
        wgpu::Extent3d {
            width: n,
            height: n,
            depth_or_array_layers: n,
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

#[derive(Clone, Copy, Debug)]
pub struct Particle {
    pub position: Vec3,
    pub energy: f32,
    pub velocity: Vec3,
    pub colour: Vec2,
    pub jet: u32,
}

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

    fn centre(i: usize) -> Vec3 {
        let i = i as u32;
        let cell = Vec3::new((i % N) as f32, ((i / N) % N) as f32, (i / (N * N)) as f32);
        cell + 0.5 - 0.5 * N as f32
    }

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

        let full = f64::from(N * N * N) * f64::from(tuning.max_density);
        eprintln!("density {:.4} of a full cube", total / full);
        assert!(
            total < 0.05 * full,
            "density {:.4} of a full cube",
            total / full
        );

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
                matches!(mode, Mode::Rings | Mode::Head | Mode::Swarm)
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

                if mode != Mode::Rings {
                    assert!(p.position.length() >= radius * 0.99, "{mode:?} {p:?}");
                }
            }
        }
    }

    #[test]
    fn nothing_rises_round_the_orb_or_in_the_ink() {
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

        for e in sim.emitters() {
            let skin = e.origin.distance(burning.centre);
            assert!((skin - burning.radius).abs() < 1e-4, "{skin} {e:?}");
        }
    }

    #[test]
    fn no_pointer_makes_the_gas_go_wrong() {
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
            eddy: 1e3,
            stir: Vec3::new(1e5, -1e5, 3.0),
            grip: 1e4,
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
