//! Measures whether the rings scene winds: the gas's velocity round the
//! orb in the orb's own frame, what the pressure solve does to it, and real
//! particles traced from two ribbons' roots.
//!
//! `cargo run --release --example ring_flow -- [EXPERIMENT|all] [--kicks]`
//!
//! One experiment prints its tables and writes SVG plots to the directory
//! in `EMBER_DUMP`, or `target/shots/em12`, named after the experiment and
//! prefixed with `EMBER_TAG`. `all` runs every experiment and prints one
//! summary line each. `--kicks` fires a kick every half second on top of
//! the steady drive. Each experiment switches one thing off against the
//! scene's own tuning; `custom` takes its changes from `EMBER_TUNE`, as
//! `name=value,name=value`. `EMBER_ITERATIONS` sets the pressure solve's
//! iterations, and with `EMBER_COAST` set the step taken apart runs with
//! the swirl's grip at zero.
//!
//! Every speed is in sides of the cube a second, every radius in the orb's
//! radii from its centre. Azimuthal is round the swirl's axis, positive the
//! way the swirl turns; radial is out from the orb's centre; polar is along
//! the orb's surface, positive towards the nearer pole.
//!
//! The experiments that switch a force off were run against the scene as it
//! stood before the orb's flow, the jets' reach and the tracers went in, to
//! find what stopped it winding. Against today's tuning they switch that
//! one force off on top of those fixes.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use glam::Vec3;
use roxr_ember::drive::{Drive, Jets};
use roxr_ember::fields::{Fields, N, PARTICLE_BYTES, PARTICLES};
use roxr_ember::gpu::Gpu;
use roxr_ember::mode::{MAX_JETS, Mode};
use roxr_ember::sim::{Sim, Tuning, map, read_volume, tuning_for};

const DT: f32 = 1.0 / 60.0;

/// The orb's radius in sides, which the shells are measured in, with or
/// without the orb in the grid.
const ORB: f32 = 0.1;

/// How long the drive runs before anything is measured, in steps.
const WARMUP: u32 = 360;

/// How long each traced particle is followed from its birth, in steps:
/// short of a particle's lifetime, so none is respawned under its trace.
const TRACE: u32 = 300;

/// How many times particles are seeded, and how many steps apart.
const BIRTHS: u32 = 8;
const BIRTH_EVERY: u32 = 15;

/// How many particles are traced from each ribbon.
const TRACED: usize = 300;

/// The ribbons traced: the loud bass ribbon just north of the equator and
/// the quiet one next to it on the spectrum, just south of it.
const LOUD: usize = 0;
const QUIET: usize = 2;

/// How far out a traced particle counts as having left the orb, in radii.
const LEFT: f32 = 1.5;

/// The shells the flow is averaged over, in radii, and the latitude bands,
/// in degrees from the equator either way.
const SHELLS: [f32; 7] = [1.0, 1.25, 1.5, 2.0, 2.5, 3.0, 4.0];
const LATITUDES: [f32; 5] = [0.0, 15.0, 30.0, 50.0, 90.0];

/// Each band's loudness in the steady drive, bass first: loud and quiet in
/// turn, so a loud ribbon and a quiet one sit side by side.
const BANDS: [f32; 6] = [0.9, 0.3, 0.8, 0.2, 0.7, 0.4];

/// The core along the axis that its profile averages over, in sides from
/// it, and the profile's step out from the centre, in sides.
const AXIS_CORE: f32 = 0.03;
const AXIS_STEP: f32 = 0.05;

/// A point in sides to a plot's two coordinates.
type Projection = Box<dyn Fn(Vec3) -> (f32, f32)>;

struct Experiment {
    name: &'static str,
    /// What it does to the tuning, in words, for the summary.
    does: &'static str,
    iterations: u32,
    tune: fn(&mut Tuning),
}

const EXPERIMENTS: &[Experiment] = &[
    Experiment {
        name: "base",
        does: "as the scene runs",
        iterations: 30,
        tune: |_| {},
    },
    Experiment {
        name: "no-noise",
        does: "curl noise off, the grid's and the particles'",
        iterations: 30,
        tune: |t| {
            t.turbulence = 0.0;
            t.high_turbulence = 0.0;
            t.kick_turbulence = 0.0;
            t.particle_turbulence = 0.0;
        },
    },
    Experiment {
        name: "no-confinement",
        does: "vorticity confinement off",
        iterations: 30,
        tune: |t| {
            t.confinement = 0.0;
            t.high_confinement = 0.0;
        },
    },
    Experiment {
        name: "no-heat",
        does: "a flare's expansion off",
        iterations: 30,
        tune: |t| t.expansion = 0.0,
    },
    Experiment {
        name: "no-kick",
        does: "a flare's speed and expansion off",
        iterations: 30,
        tune: |t| {
            t.flare_speed = 0.0;
            t.expansion = 0.0;
            t.kick_swirl = 0.0;
            t.kick_turbulence = 0.0;
        },
    },
    Experiment {
        name: "no-drag",
        does: "drag on the gas off",
        iterations: 30,
        tune: |t| t.velocity_decay = 0.0,
    },
    Experiment {
        name: "no-swirl",
        does: "the swirl off",
        iterations: 30,
        tune: |t| {
            t.swirl_speed = 0.0;
            t.mid_swirl = 0.0;
            t.kick_swirl = 0.0;
        },
    },
    Experiment {
        name: "iterations-60",
        does: "the pressure solve's iterations doubled",
        iterations: 60,
        tune: |_| {},
    },
    Experiment {
        name: "iterations-120",
        does: "the pressure solve's iterations quadrupled",
        iterations: 120,
        tune: |_| {},
    },
    Experiment {
        name: "no-jet-push",
        does: "the jets light the gas but don't push it",
        iterations: 30,
        tune: |t| {
            t.jet_speed = 0.0;
            t.band_speed = 0.0;
            t.flare_speed = 0.0;
        },
    },
    Experiment {
        name: "swirl-only",
        does: "no jet push, no noise, no confinement: the swirl alone",
        iterations: 30,
        tune: |t| {
            t.jet_speed = 0.0;
            t.band_speed = 0.0;
            t.flare_speed = 0.0;
            t.turbulence = 0.0;
            t.high_turbulence = 0.0;
            t.kick_turbulence = 0.0;
            t.confinement = 0.0;
            t.high_confinement = 0.0;
        },
    },
    Experiment {
        name: "short-swirl",
        does: "the swirl fades out past 0.2 sides along its axis",
        iterations: 30,
        tune: |t| t.swirl_height = 0.2,
    },
    Experiment {
        name: "short-swirl-only",
        does: "the swirl alone as in swirl-only, fading out past 0.2 sides along its axis",
        iterations: 30,
        tune: |t| {
            t.swirl_height = 0.2;
            t.jet_speed = 0.0;
            t.band_speed = 0.0;
            t.flare_speed = 0.0;
            t.turbulence = 0.0;
            t.high_turbulence = 0.0;
            t.kick_turbulence = 0.0;
            t.confinement = 0.0;
            t.high_confinement = 0.0;
        },
    },
    Experiment {
        name: "short-swirl-grip-60",
        does: "short-swirl-only with the swirl's grip at 60 a second",
        iterations: 30,
        tune: |t| {
            t.swirl_height = 0.2;
            t.swirl_grip = 60.0;
            t.jet_speed = 0.0;
            t.band_speed = 0.0;
            t.flare_speed = 0.0;
            t.turbulence = 0.0;
            t.high_turbulence = 0.0;
            t.kick_turbulence = 0.0;
            t.confinement = 0.0;
            t.high_confinement = 0.0;
        },
    },
    Experiment {
        name: "jet-reach",
        does: "each jet's reach cut at three widths",
        iterations: 30,
        tune: |t| t.jet_reach = 3.0,
    },
    Experiment {
        name: "jet-reach-short",
        does: "the jets' reach cut and the short swirl",
        iterations: 30,
        tune: |t| {
            t.jet_reach = 3.0;
            t.swirl_height = 0.2;
        },
    },
    Experiment {
        name: "jet-reach-short-stiff",
        does: "the jets' reach cut, the short swirl, and particles that trace the gas (drag 60)",
        iterations: 30,
        tune: |t| {
            t.jet_reach = 3.0;
            t.swirl_height = 0.2;
            t.particle_drag = 60.0;
        },
    },
    Experiment {
        name: "stiff",
        does: "particles that trace the gas (drag 60), the rest as the scene runs",
        iterations: 30,
        tune: |t| t.particle_drag = 60.0,
    },
    Experiment {
        name: "custom",
        does: "the tuning `EMBER_TUNE` sets, as name=value pairs split by commas",
        iterations: 30,
        tune: custom,
    },
    Experiment {
        name: "orb-grip",
        does: "the orb's flow taken up whole near its skin",
        iterations: 30,
        tune: |t| {
            t.orb_grip = 8.0;
            t.orb_shell = 0.06;
            t.orb_peel = 0.5;
        },
    },
    Experiment {
        name: "orb-grip-short",
        does: "both: the orb's grip and the short swirl",
        iterations: 30,
        tune: |t| {
            t.swirl_height = 0.2;
            t.orb_grip = 8.0;
            t.orb_shell = 0.06;
            t.orb_peel = 0.5;
        },
    },
    Experiment {
        name: "no-orb-swirl-only",
        does: "the swirl alone as in swirl-only, with no orb in the grid",
        iterations: 30,
        tune: |t| {
            t.jet_speed = 0.0;
            t.band_speed = 0.0;
            t.flare_speed = 0.0;
            t.turbulence = 0.0;
            t.high_turbulence = 0.0;
            t.kick_turbulence = 0.0;
            t.confinement = 0.0;
            t.high_confinement = 0.0;
        },
    },
];

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let kicks = args.iter().any(|a| a == "--kicks");
    let which = args
        .iter()
        .find(|a| !a.starts_with("--"))
        .map_or("base", String::as_str);
    let out =
        PathBuf::from(std::env::var("EMBER_DUMP").unwrap_or_else(|_| "target/shots/em12".into()));
    std::fs::create_dir_all(&out).expect("the output directory");

    let (gpu, name) = Gpu::new().expect("a GPU");
    println!("{name}");

    if which == "all" {
        for experiment in EXPERIMENTS {
            let result = run(&gpu, experiment, kicks);
            println!(
                "{:<15} {}: {}",
                experiment.name,
                experiment.does,
                result.summary()
            );
        }
        return;
    }

    let Some(experiment) = EXPERIMENTS.iter().find(|e| e.name == which) else {
        let names: Vec<&str> = EXPERIMENTS.iter().map(|e| e.name).collect();
        eprintln!("no experiment {which}: one of {} or all", names.join(", "));
        std::process::exit(2);
    };

    let result = run(&gpu, experiment, kicks);
    result.print();
    let tag = format!(
        "{}{}{}",
        std::env::var("EMBER_TAG").unwrap_or_default(),
        experiment.name,
        if kicks { "-kicks" } else { "" }
    );
    result.plot(&out, &tag);
}

/// Sets the tuning's fields `EMBER_TUNE` names, as `name=value,name=value`.
fn custom(t: &mut Tuning) {
    let Ok(pairs) = std::env::var("EMBER_TUNE") else {
        return;
    };
    for pair in pairs.split(',').filter(|p| !p.is_empty()) {
        let (name, value) = pair.split_once('=').expect("name=value");
        let value: f32 = value.parse().expect("a number");
        let field = match name {
            "jet_reach" => &mut t.jet_reach,
            "swirl_height" => &mut t.swirl_height,
            "orb_grip" => &mut t.orb_grip,
            "orb_shell" => &mut t.orb_shell,
            "orb_peel" => &mut t.orb_peel,
            "cooling" => &mut t.cooling,
            "particle_drag" => &mut t.particle_drag,
            "swirl_speed" => &mut t.swirl_speed,
            "mid_swirl" => &mut t.mid_swirl,
            "swirl_radius" => &mut t.swirl_radius,
            "swirl_grip" => &mut t.swirl_grip,
            "jet_speed" => &mut t.jet_speed,
            "jet_width" => &mut t.jet_width,
            "band_speed" => &mut t.band_speed,
            "jet_depth" => &mut t.jet_depth,
            "turbulence" => &mut t.turbulence,
            "confinement" => &mut t.confinement,
            "calm_root" => &mut t.calm_root,
            "latitude_hold" => &mut t.latitude_hold,
            "latitude_reach" => &mut t.latitude_reach,
            "particle_decay" => &mut t.particle_decay,
            "kick_turbulence" => &mut t.kick_turbulence,
            "particle_trace" => {
                t.particle_trace = value > 0.0;
                continue;
            }
            other => panic!("no tuning field {other} here"),
        };
        *field = value;
    }
}

/// The steady drive: every band at its own loudness, the mids and the
/// level up, music playing. With `kicks`, a kick every half second.
fn drive(step: u32, kicks: bool) -> Drive {
    let mut energy = [0.0; MAX_JETS];
    energy[..BANDS.len()].copy_from_slice(&BANDS);
    let pulse = if kicks && step.is_multiple_of(30) {
        1.0
    } else {
        0.0
    };

    Drive {
        low: 0.8,
        mid: 0.6,
        high: 0.4,
        level: 0.7,
        open: 1.0,
        pulse,
        jets: Some(Jets {
            count: BANDS.len(),
            energy,
            ..Jets::default()
        }),
        playing: Some(true),
        phase: step as f32 * DT,
        ..Drive::default()
    }
}

/// One cell's flow, binned.
#[derive(Clone, Copy, Default)]
struct Bin {
    cells: f64,
    radial: f64,
    azimuthal: f64,
    polar: f64,
    /// The same, each cell weighted by the gas it holds.
    gas: f64,
    gas_radial: f64,
    gas_azimuthal: f64,
    gas_polar: f64,
    /// The pressure solve's push out from the axis, as an acceleration, and
    /// the pull in a circle at the cell's own azimuthal speed would need.
    push: f64,
    needed: f64,
    /// The divergence left after the solve against what it started from,
    /// both as magnitudes summed.
    left: f64,
    before: f64,
    /// What the projection did to the velocity this step, round the axis
    /// and out from the orb, in sides a second.
    project_azimuthal: f64,
    project_radial: f64,
}

impl Bin {
    fn mean(&self, sum: f64) -> f64 {
        sum / self.cells.max(1e-9)
    }

    fn gas_mean(&self, sum: f64) -> f64 {
        sum / self.gas.max(1e-9)
    }
}

/// What a traced particle did.
struct Path3 {
    points: Vec<Vec3>,
    /// The degrees it went round the axis before it was further out than
    /// [`LEFT`], or before it died or the trace ended.
    wound: f32,
    /// Whether it got further out than [`LEFT`].
    left: bool,
    /// Seconds until it did, or it died, or the trace ended.
    seconds: f32,
}

struct Result {
    /// Shell by latitude band, time-averaged.
    bins: Vec<Vec<Bin>>,
    /// The swirl's target azimuthal speed at the middle of each shell on
    /// the equator, from the tuning and the drive.
    targets: Vec<f32>,
    /// Each emitter's direction against the swirl and the orb's normal at
    /// its root, and the gas's velocity there.
    roots: Vec<String>,
    /// Along the axis, in steps of [`AXIS_STEP`] out from the centre either
    /// way: the speed towards the centre summed, the pressure summed, and
    /// the cells.
    along: Vec<[f64; 3]>,
    /// The paths of the loud and the quiet ribbon.
    paths: [Vec<Path3>; 2],
    axis: Vec3,
}

fn run(gpu: &Gpu, experiment: &Experiment, kicks: bool) -> Result {
    let mut fields = Fields::new(gpu);
    // `EMBER_ITERATIONS` overrides the experiment's pressure iterations.
    let iterations = std::env::var("EMBER_ITERATIONS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(experiment.iterations);
    let base = Tuning {
        iterations,
        ..Tuning::default()
    };
    // An experiment named for no orb runs the rings' tuning in a scene
    // with no sphere, the ink's, so the swirl turns in open gas.
    let orb = !experiment.name.starts_with("no-orb");
    let mut sim = Sim::with(gpu, base, if orb { Mode::Rings } else { Mode::Ink });
    if !orb {
        sim.tune(|t| *t = tuning_for(Mode::Rings, *t));
    }
    sim.tune(experiment.tune);
    let tuning = sim.tuning();
    let radius = ORB;

    let mut step = 0u32;
    while step < WARMUP {
        step += 1;
        sim.step(&mut fields, &drive(step, kicks), DT);
    }

    stages(gpu, &mut fields, &mut sim, &drive(step + 1, kicks));
    step += 1;

    let mut bins = vec![vec![Bin::default(); LATITUDES.len() - 1]; SHELLS.len() - 1];
    let mut along = vec![[0.0; 3]; 10];
    let mut traced: Vec<Traced> = Vec::new();
    let mut roots = Vec::new();

    for t in 0..(BIRTHS - 1) * BIRTH_EVERY + TRACE {
        step += 1;
        sim.step(&mut fields, &drive(step, kicks), DT);
        let axis = sim.axis();

        // Follow every live trace one step, each until its own end.
        let live: Vec<usize> = (0..traced.len()).filter(|&k| traced[k].live).collect();
        if !live.is_empty() {
            let indices: Vec<u32> = live.iter().map(|&k| traced[k].index).collect();
            for (&k, (position, energy)) in live.iter().zip(read_some(gpu, &fields, &indices)) {
                let path = &mut traced[k];
                if energy > 0.0 && path.points.len() <= TRACE as usize {
                    path.points.push(position);
                    path.axes.push(axis);
                } else {
                    path.live = false;
                }
            }
        }

        // A new seeding every so often, so the jets' turning chords are
        // caught at many angles, not one.
        if t % BIRTH_EVERY == 0 && t / BIRTH_EVERY < BIRTHS {
            if roots.is_empty() {
                roots = describe_roots(gpu, &fields, &sim);
            }
            traced.extend(seed(gpu, &fields, &sim, step, axis));
        }

        if t % 30 == 15 {
            accumulate(gpu, &fields, &sim, &mut bins, &mut along);
        }
    }

    let targets = SHELLS
        .windows(2)
        .map(|w| {
            let r = 0.5 * (w[0] + w[1]) * radius;
            let mid = drive(0, false).mid;
            let speed = tuning.swirl_speed + tuning.mid_swirl * mid;
            let reach = if r < tuning.swirl_radius {
                r / tuning.swirl_radius
            } else {
                tuning.swirl_radius / r
            };
            speed * reach
        })
        .collect();

    let mut paths: [Vec<Path3>; 2] = [Vec::new(), Vec::new()];
    for path in traced {
        paths[path.group].push(wind(path.points, &path.axes, radius));
    }

    Result {
        bins,
        targets,
        roots,
        along,
        paths,
        axis: sim.axis(),
    }
}

/// A particle followed from its birth.
struct Traced {
    index: u32,
    /// 0 for the loud ribbon, 1 for the quiet.
    group: usize,
    points: Vec<Vec3>,
    /// The swirl's axis at each point.
    axes: Vec<Vec3>,
    live: bool,
}

/// This step's newborn particles at the two traced ribbons' roots, spread
/// evenly over each ribbon's chords.
fn seed(gpu: &Gpu, fields: &Fields, sim: &Sim, step: u32, axis: Vec3) -> Vec<Traced> {
    let born: Vec<u32> = (0..PARTICLES).filter(|i| i % 360 == step % 360).collect();
    let seeds = read_some(gpu, fields, &born);
    let emitters = sim.emitters();

    let mut groups: [Vec<(u32, Vec3)>; 2] = [Vec::new(), Vec::new()];
    for (&index, &(position, energy)) in born.iter().zip(&seeds) {
        if energy <= 0.0 {
            continue;
        }
        let nearest = (0..emitters.len())
            .min_by(|&a, &b| {
                let da = emitters[a].origin.distance(position);
                let db = emitters[b].origin.distance(position);
                da.total_cmp(&db)
            })
            .unwrap();
        for (k, jet) in [LOUD, QUIET].into_iter().enumerate() {
            if nearest == jet {
                groups[k].push((index, position));
            }
        }
    }

    let each = TRACED / BIRTHS as usize;
    let mut out = Vec::new();
    for (group, candidates) in groups.iter().enumerate() {
        let stride = (candidates.len() / each).max(1);
        for &(index, position) in candidates.iter().step_by(stride).take(each) {
            out.push(Traced {
                index,
                group,
                points: vec![position],
                axes: vec![axis],
                live: true,
            });
        }
    }
    out
}

/// Where each emitter points against the swirl and the orb's normal, and
/// how the gas moves just off its root.
fn describe_roots(gpu: &Gpu, fields: &Fields, sim: &Sim) -> Vec<String> {
    let tuning = sim.tuning();
    let axis = sim.axis();
    let velocity = read_volume(gpu, fields.velocity.read());
    sim.emitters()
        .iter()
        .enumerate()
        .map(|(i, e)| {
            let normal = e.origin.normalize();
            let swirl = axis.cross(e.origin).normalize();
            let probe = e.origin + e.direction * 0.02;
            let gas = sample(&velocity, probe);
            let speed = tuning.jet_speed
                + tuning.band_speed * e.energy.min(1.0)
                + tuning.flare_speed * (e.energy - 1.0).max(0.0);
            format!(
                "jet {i:>2}: energy {:.2}, speed {speed:.2}, along the swirl {:+.3}, off the surface {:+.3}, gas 0.02 out: azimuthal {:+.3} radial {:+.3}",
                e.energy,
                e.direction.dot(swirl),
                e.direction.dot(normal),
                gas.dot(axis.cross(probe).normalize()),
                gas.dot(probe.normalize()),
            )
        })
        .collect()
}

/// How far round the axis a path went before it left, unwrapping the
/// angle step by step, each step in the frame of the axis at its end.
fn wind(points: Vec<Vec3>, axes: &[Vec3], radius: f32) -> Path3 {
    let mut wound = 0.0;
    let mut left = false;
    let mut steps = points.len();

    for (i, pair) in points.windows(2).enumerate() {
        let (first, second) = across(axes[i + 1]);
        let angle = |p: Vec3| p.dot(second).atan2(p.dot(first));
        let mut turn = angle(pair[1]) - angle(pair[0]);
        if turn > std::f32::consts::PI {
            turn -= std::f32::consts::TAU;
        } else if turn < -std::f32::consts::PI {
            turn += std::f32::consts::TAU;
        }
        wound += turn.to_degrees();

        if pair[1].length() > LEFT * radius {
            left = true;
            steps = i + 2;
            break;
        }
    }

    Path3 {
        points,
        wound,
        left,
        seconds: steps as f32 * DT,
    }
}

/// The same frame round the axis the mode uses: two unit vectors across
/// it, the second a quarter turn on from the first the way the swirl goes.
fn across(axis: Vec3) -> (Vec3, Vec3) {
    let side = if axis.x.abs() > 0.9 { Vec3::Z } else { Vec3::X };
    let first = axis.cross(side).normalize();
    (first, axis.cross(first))
}

/// Adds one snapshot of the flow, the pressure and the divergence to the
/// bins.
fn accumulate(
    gpu: &Gpu,
    fields: &Fields,
    sim: &Sim,
    bins: &mut [Vec<Bin>],
    along: &mut [[f64; 3]],
) {
    let velocity = read_volume(gpu, fields.velocity.read());
    let smoke = read_volume(gpu, fields.smoke.read());
    let pressure = read_scalar(gpu, &fields.pressure.read().texture);
    let divergence = read_scalar(gpu, &fields.divergence.read().texture);

    let axis = sim.axis();
    let radius = ORB;
    let cells = N as f32;
    let solid = |c: [i32; 3]| centre(c).length() < sim.radius() * cells;
    let inside = |c: [i32; 3]| c.iter().all(|&v| (0..N as i32).contains(&v));
    let index = |c: [i32; 3]| ((c[2] as u32 * N + c[1] as u32) * N + c[0] as u32) as usize;

    for z in 1..N as i32 - 1 {
        for y in 1..N as i32 - 1 {
            for x in 1..N as i32 - 1 {
                let c = [x, y, z];
                let p = centre(c) / cells;
                let r = p.length() / radius;

                // The core along the axis, outside the orb.
                let height = p.dot(axis);
                let core = (p - axis * height).length();
                let slot = (height.abs() / AXIS_STEP) as usize;
                if core < AXIS_CORE && slot < along.len() && !solid(c) {
                    let i = index(c);
                    let v = Vec3::from_slice(&velocity[i][..3]) / cells;
                    along[slot][0] += f64::from(-v.dot(axis) * height.signum());
                    along[slot][1] += f64::from(pressure[i]);
                    along[slot][2] += 1.0;
                }

                let Some(shell) = SHELLS.windows(2).position(|w| r >= w[0] && r < w[1]) else {
                    continue;
                };
                if solid(c) {
                    continue;
                }

                let i = index(c);
                let v = Vec3::from_slice(&velocity[i][..3]) / cells;
                let normal = p.normalize();
                let around = axis.cross(p);
                if around.length() < 1e-4 {
                    continue;
                }
                let around = around.normalize();
                let latitude = normal.dot(axis).clamp(-1.0, 1.0).asin();
                // around x normal points away from the north pole.
                let poleward = -around.cross(normal) * latitude.signum();
                let band = LATITUDES
                    .windows(2)
                    .position(|w| {
                        let l = latitude.abs().to_degrees();
                        l >= w[0] && l <= w[1]
                    })
                    .unwrap_or(LATITUDES.len() - 2);

                // The projection's gradient as it takes it: a neighbour in
                // the orb mirrors this cell, one past a face is zero.
                let own = pressure[i];
                let at = |d: [i32; 3]| {
                    let n = [c[0] + d[0], c[1] + d[1], c[2] + d[2]];
                    if !inside(n) {
                        0.0
                    } else if solid(n) {
                        own
                    } else {
                        pressure[index(n)]
                    }
                };
                let gradient = 0.5
                    * Vec3::new(
                        at([1, 0, 0]) - at([-1, 0, 0]),
                        at([0, 1, 0]) - at([0, -1, 0]),
                        at([0, 0, 1]) - at([0, 0, -1]),
                    );
                let off = p - axis * p.dot(axis);
                let outward = off.normalize_or_zero();
                // In cells a second per step; over the step and the cells
                // it's sides a second squared.
                let push = -gradient.dot(outward) / cells / DT;
                let azimuthal = v.dot(around);
                let needed = azimuthal * azimuthal / off.length().max(1e-4);

                // The divergence the final velocity still has, the same
                // stencil as the divergence pass, against what the solve
                // was given.
                let flow = |d: [i32; 3]| {
                    let n = [c[0] + d[0], c[1] + d[1], c[2] + d[2]];
                    if solid(n) {
                        Vec3::ZERO
                    } else {
                        Vec3::from_slice(&velocity[index(n)][..3])
                    }
                };
                let left = 0.5
                    * (flow([1, 0, 0]).x - flow([-1, 0, 0]).x + flow([0, 1, 0]).y
                        - flow([0, -1, 0]).y
                        + flow([0, 0, 1]).z
                        - flow([0, 0, -1]).z);

                let gas = f64::from(smoke[i][0] + smoke[i][1]);
                let bin = &mut bins[shell][band];
                bin.cells += 1.0;
                bin.radial += f64::from(v.dot(normal));
                bin.azimuthal += f64::from(azimuthal);
                bin.polar += f64::from(v.dot(poleward));
                bin.gas += gas;
                bin.gas_radial += gas * f64::from(v.dot(normal));
                bin.gas_azimuthal += gas * f64::from(azimuthal);
                bin.gas_polar += gas * f64::from(v.dot(poleward));
                bin.push += f64::from(push);
                bin.needed += f64::from(needed);
                bin.left += f64::from(left.abs());
                bin.project_azimuthal += f64::from(-gradient.dot(around) / cells);
                bin.project_radial += f64::from(-gradient.dot(normal) / cells);
                bin.before += f64::from(divergence[i].abs());
            }
        }
    }
}

/// One step taken apart: the azimuthal speed by shell before it, after
/// the plain advection, before the projection (the final velocity with the
/// pressure's gradient put back) and after, every cell averaged.
fn stages(gpu: &Gpu, fields: &mut Fields, sim: &mut Sim, drive: &Drive) {
    let before = read_volume(gpu, fields.velocity.read());

    // With `EMBER_COAST` set the step runs with the swirl's grip at zero,
    // so where nothing else forces the gas the forced velocity is the
    // corrected advection's, less a step of drag.
    let saved = sim.tuning();
    if std::env::var_os("EMBER_COAST").is_some() {
        sim.tune(|t| t.swirl_grip = 0.0);
    }
    sim.step(fields, drive, DT);
    sim.tune(|t| *t = saved);
    let advected = read_volume(gpu, &fields.advected_velocity);
    // The projection read the forced velocity from the pair's back volume
    // and nothing has written it since.
    let forced = read_volume(gpu, fields.velocity.write());
    let after = read_volume(gpu, fields.velocity.read());
    let tuning = sim.tuning();
    let swirl = tuning.swirl_speed + tuning.mid_swirl * drive.mid;
    let pressure = read_scalar(gpu, &fields.pressure.read().texture);

    let axis = sim.axis();
    let cells = N as f32;
    let solid = |c: [i32; 3]| centre(c).length() < sim.radius() * cells;
    let inside = |c: [i32; 3]| c.iter().all(|&v| (0..N as i32).contains(&v));
    let index = |c: [i32; 3]| ((c[2] as u32 * N + c[1] as u32) * N + c[0] as u32) as usize;

    // Sums of the azimuthal speed at each stage, and the cells, by shell.
    let mut sums = vec![[0.0f64; 7]; SHELLS.len() - 1];
    for z in 1..N as i32 - 1 {
        for y in 1..N as i32 - 1 {
            for x in 1..N as i32 - 1 {
                let c = [x, y, z];
                let p = centre(c) / cells;
                let Some(shell) = SHELLS
                    .windows(2)
                    .position(|w| p.length() / ORB >= w[0] && p.length() / ORB < w[1])
                else {
                    continue;
                };
                let around = axis.cross(p);
                if solid(c) || around.length() < 1e-4 {
                    continue;
                }
                let around = around.normalize();

                let i = index(c);
                let own = pressure[i];
                let at = |d: [i32; 3]| {
                    let n = [c[0] + d[0], c[1] + d[1], c[2] + d[2]];
                    if !inside(n) {
                        0.0
                    } else if solid(n) {
                        own
                    } else {
                        pressure[index(n)]
                    }
                };
                let gradient = 0.5
                    * Vec3::new(
                        at([1, 0, 0]) - at([-1, 0, 0]),
                        at([0, 1, 0]) - at([0, -1, 0]),
                        at([0, 0, 1]) - at([0, 0, -1]),
                    );
                let az = |v: &[f32; 4]| f64::from(Vec3::from_slice(&v[..3]).dot(around) / cells);
                let final_az = az(&after[i]);

                // The swirl's target here, as the forces pass works it out.
                let across = (p - axis * p.dot(axis)).length();
                let reach = if across < tuning.swirl_radius {
                    across / tuning.swirl_radius
                } else {
                    tuning.swirl_radius / across
                };

                let sum = &mut sums[shell];
                sum[0] += az(&before[i]);
                sum[1] += az(&advected[i]);
                sum[2] += az(&forced[i]);
                sum[3] += final_az;
                sum[4] += 1.0;
                sum[5] += final_az + f64::from(gradient.dot(around) / cells);
                sum[6] += f64::from(swirl * reach);
            }
        }
    }

    println!("One step's azimuthal speed by shell, sides a second, every cell:");
    println!(
        "  {:<11} {:>8} {:>9} {:>9} {:>8} | {:>9} {:>7}",
        "radii", "before", "advected", "forced", "after", "after+dp", "target"
    );
    for (s, sum) in sums.iter().enumerate() {
        let n = sum[4].max(1.0);
        println!(
            "  {:<11} {:>+8.4} {:>+9.4} {:>+9.4} {:>+8.4} | {:>+9.4} {:>7.4}",
            format!("{:.2}-{:.2}", SHELLS[s], SHELLS[s + 1]),
            sum[0] / n,
            sum[1] / n,
            sum[2] / n,
            sum[3] / n,
            sum[5] / n,
            sum[6] / n
        );
    }
}

/// A cell's centre from the cube's, in cells.
fn centre(c: [i32; 3]) -> Vec3 {
    Vec3::new(c[0] as f32, c[1] as f32, c[2] as f32) + 0.5 - 0.5 * N as f32
}

/// The velocity at a point in sides from the centre, nearest cell, in sides
/// a second.
fn sample(velocity: &[[f32; 4]], p: Vec3) -> Vec3 {
    let c = (p * N as f32 + 0.5 * N as f32).floor();
    let c = c.clamp(Vec3::ZERO, Vec3::splat(N as f32 - 1.0)).as_uvec3();
    let i = ((c.z * N + c.y) * N + c.x) as usize;
    Vec3::from_slice(&velocity[i][..3]) / N as f32
}

/// The positions and energies of the particles at `indices`, copied out
/// one by one so a trace doesn't read the whole buffer every step.
fn read_some(gpu: &Gpu, fields: &Fields, indices: &[u32]) -> Vec<(Vec3, f32)> {
    let size = indices.len().max(1) as u64 * PARTICLE_BYTES;
    let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("traced particles"),
        size,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });

    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    for (k, &i) in indices.iter().enumerate() {
        encoder.copy_buffer_to_buffer(
            &fields.particles,
            u64::from(i) * PARTICLE_BYTES,
            &buffer,
            k as u64 * PARTICLE_BYTES,
            PARTICLE_BYTES,
        );
    }
    gpu.queue.submit([encoder.finish()]);

    let bytes = map(gpu, &buffer).expect("the trace readback");
    let words: Vec<f32> = bytemuck::pod_collect_to_vec(&bytes);
    words
        .as_chunks::<8>()
        .0
        .iter()
        .take(indices.len())
        .map(|w| (Vec3::new(w[0], w[1], w[2]), w[3]))
        .collect()
}

/// An `R16Float` volume read back, x fastest. Its rows are padded to the
/// copy's 256-byte alignment and unpadded here.
fn read_scalar(gpu: &Gpu, texture: &wgpu::Texture) -> Vec<f32> {
    let row = (N * 2).next_multiple_of(256);
    let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("scalar readback"),
        size: u64::from(row * N * N),
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });

    let mut encoder = gpu.device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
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

    let bytes = map(gpu, &buffer).expect("the scalar readback");
    bytes
        .chunks_exact(row as usize)
        .flat_map(|line| {
            line[..(N * 2) as usize]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|h| half(u16::from_le_bytes(*h)))
                .collect::<Vec<_>>()
        })
        .collect()
}

fn half(bits: u16) -> f32 {
    let sign = if bits & 0x8000 != 0 { -1.0 } else { 1.0 };
    let exponent = i32::from((bits >> 10) & 0x1f);
    let mantissa = f32::from(bits & 0x3ff);
    match exponent {
        0 => sign * mantissa * 2f32.powi(-24),
        31 => f32::NAN,
        _ => sign * (1.0 + mantissa / 1024.0) * 2f32.powi(exponent - 15),
    }
}

/// The median, the quartiles and the shares past a quarter and a whole
/// turn, of how far a group wound.
struct Winding {
    median: f32,
    quartiles: (f32, f32),
    quarter: f32,
    turn: f32,
    left: f32,
    seconds: f32,
}

fn winding(paths: &[Path3]) -> Winding {
    let mut wound: Vec<f32> = paths.iter().map(|p| p.wound).collect();
    wound.sort_by(f32::total_cmp);
    let mut seconds: Vec<f32> = paths.iter().map(|p| p.seconds).collect();
    seconds.sort_by(f32::total_cmp);
    let count = wound.len().max(1) as f32;
    let at = |v: &[f32], q: f32| {
        v.get(((v.len() as f32 - 1.0) * q) as usize)
            .copied()
            .unwrap_or(0.0)
    };

    Winding {
        median: at(&wound, 0.5),
        quartiles: (at(&wound, 0.25), at(&wound, 0.75)),
        quarter: wound.iter().filter(|&&w| w >= 90.0).count() as f32 / count,
        turn: wound.iter().filter(|&&w| w >= 360.0).count() as f32 / count,
        left: paths.iter().filter(|p| p.left).count() as f32 / count,
        seconds: at(&seconds, 0.5),
    }
}

impl std::fmt::Display for Winding {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(
            f,
            "median {:.0} deg (quartiles {:.0} to {:.0}), {:.0}% a quarter turn, {:.0}% a full turn, {:.0}% left {LEFT} radii, median {:.2} s",
            self.median,
            self.quartiles.0,
            self.quartiles.1,
            100.0 * self.quarter,
            100.0 * self.turn,
            100.0 * self.left,
            self.seconds
        )
    }
}

impl Result {
    /// A shell's bins summed over latitude.
    fn shell(&self, s: usize) -> Bin {
        self.bins[s].iter().fold(Bin::default(), |mut a, b| {
            a.cells += b.cells;
            a.radial += b.radial;
            a.azimuthal += b.azimuthal;
            a.polar += b.polar;
            a.gas += b.gas;
            a.gas_radial += b.gas_radial;
            a.gas_azimuthal += b.gas_azimuthal;
            a.gas_polar += b.gas_polar;
            a.push += b.push;
            a.needed += b.needed;
            a.left += b.left;
            a.project_azimuthal += b.project_azimuthal;
            a.project_radial += b.project_radial;
            a.before += b.before;
            a
        })
    }

    fn summary(&self) -> String {
        let near = self.shell(0);
        let next = self.shell(1);
        format!(
            "gas-weighted az/rad {:.2}/{:.2} and {:.2}/{:.2} in the first two shells; loud {}; quiet {}",
            near.gas_mean(near.gas_azimuthal),
            near.gas_mean(near.gas_radial),
            next.gas_mean(next.gas_azimuthal),
            next.gas_mean(next.gas_radial),
            winding(&self.paths[0]),
            winding(&self.paths[1]),
        )
    }

    fn print(&self) {
        println!("axis at the end {:.3}", self.axis);
        for root in &self.roots {
            println!("  {root}");
        }

        println!("\nBy shell, every latitude, sides a second (gas-weighted, then every cell):");
        println!(
            "  {:<11} {:>7} {:>7} {:>7} {:>7} | {:>7} {:>7} {:>7} | {:>8} {:>8} | {:>6} | {:>7} {:>7}",
            "radii",
            "swirl",
            "az",
            "rad",
            "polar",
            "az",
            "rad",
            "polar",
            "push",
            "needed",
            "div",
            "proj az",
            "rad"
        );
        for s in 0..SHELLS.len() - 1 {
            let b = self.shell(s);
            println!(
                "  {:<11} {:>7.3} {:>+7.3} {:>+7.3} {:>+7.3} | {:>+7.3} {:>+7.3} {:>+7.3} | {:>+8.3} {:>8.3} | {:>6.3} | {:>+7.3} {:>+7.3}",
                format!("{:.2}-{:.2}", SHELLS[s], SHELLS[s + 1]),
                self.targets[s],
                b.gas_mean(b.gas_azimuthal),
                b.gas_mean(b.gas_radial),
                b.gas_mean(b.gas_polar),
                b.mean(b.azimuthal),
                b.mean(b.radial),
                b.mean(b.polar),
                b.mean(b.push),
                b.mean(b.needed),
                b.left / b.before.max(1e-9),
                b.mean(b.project_azimuthal),
                b.mean(b.project_radial),
            );
        }
        println!(
            "  swirl: the target on the equator. push: the solve's acceleration out from the axis, sides/s^2 (negative is a pull in). needed: v_az^2 / r to hold a circle. div: divergence left over that given. proj: what the projection changed this step, sides/s"
        );

        println!("\nGas-weighted azimuthal / radial by shell and latitude:");
        print!("  {:<11}", "radii");
        for w in LATITUDES.windows(2) {
            print!(" {:>15}", format!("{:.0}-{:.0} deg", w[0], w[1]));
        }
        println!();
        for s in 0..SHELLS.len() - 1 {
            print!("  {:<11}", format!("{:.2}-{:.2}", SHELLS[s], SHELLS[s + 1]));
            for b in &self.bins[s] {
                print!(
                    " {:>15}",
                    format!(
                        "{:+.3}/{:+.3}",
                        b.gas_mean(b.gas_azimuthal),
                        b.gas_mean(b.gas_radial)
                    )
                );
            }
            println!();
        }

        println!("\nAlong the axis, the core within {AXIS_CORE} sides of it:");
        for (k, a) in self.along.iter().enumerate() {
            if a[2] > 0.0 {
                println!(
                    "  {:.2}-{:.2} sides out: towards the centre {:+.3} sides/s, pressure {:+.2}",
                    k as f32 * AXIS_STEP,
                    (k + 1) as f32 * AXIS_STEP,
                    a[0] / a[2],
                    a[1] / a[2]
                );
            }
        }

        println!(
            "\nTraced from the loud ribbon ({} particles): {}",
            self.paths[0].len(),
            winding(&self.paths[0])
        );
        println!(
            "Traced from the quiet ribbon ({} particles): {}",
            self.paths[1].len(),
            winding(&self.paths[1])
        );
        for (k, name) in ["loud", "quiet"].into_iter().enumerate() {
            let heights: Vec<String> = [0usize, 15, 30, 60]
                .iter()
                .map(|&step| {
                    let mut h: Vec<f32> = self.paths[k]
                        .iter()
                        .filter_map(|p| p.points.get(step))
                        .map(|q| q.length() / ORB - 1.0)
                        .collect();
                    h.sort_by(f32::total_cmp);
                    let at = |q: f32| {
                        h.get(((h.len() as f32 - 1.0) * q) as usize)
                            .copied()
                            .unwrap_or(f32::NAN)
                    };
                    format!(
                        "{:.2}s {:.3} ({:.3}-{:.3})",
                        step as f32 * DT,
                        at(0.5),
                        at(0.25),
                        at(0.75)
                    )
                })
                .collect();
            println!(
                "  {name} height off the skin in radii, median (quartiles): {}",
                heights.join(", ")
            );
        }
    }

    /// The paths seen down the axis and from the side, and the flow by
    /// shell as a chart, as SVG.
    fn plot(&self, out: &Path, tag: &str) {
        let (first, second) = across(self.axis);
        let views: [(&str, Projection); 2] = [
            (
                "top",
                Box::new(move |p: Vec3| (p.dot(first), p.dot(second))),
            ),
            (
                "side",
                Box::new({
                    let axis = self.axis;
                    move |p: Vec3| (p.dot(first), p.dot(axis))
                }),
            ),
        ];
        let radius = ORB;

        for (view, project) in views {
            let mut svg = String::new();
            let size = 640.0;
            let scale = size / 0.7;
            let px = |(x, y): (f32, f32)| (size / 2.0 + x * scale, size / 2.0 - y * scale);
            let _ = write!(
                svg,
                r##"<svg xmlns="http://www.w3.org/2000/svg" width="{size}" height="{h}" viewBox="0 0 {size} {h}"><rect width="100%" height="100%" fill="#111"/>"##,
                h = size + 40.0
            );
            let _ = write!(
                svg,
                r##"<circle cx="{c}" cy="{c}" r="{r}" fill="#553" stroke="#cc8"/><circle cx="{c}" cy="{c}" r="{r2}" fill="none" stroke="#666" stroke-dasharray="4 4"/>"##,
                c = size / 2.0,
                r = radius * scale,
                r2 = LEFT * radius * scale
            );
            for (k, colour) in [(0, "#ff7a3a"), (1, "#5ab0ff")] {
                for path in self.paths[k].iter().step_by(3) {
                    let points: Vec<String> = path
                        .points
                        .iter()
                        .map(|&p| {
                            let (x, y) = px(project(p));
                            format!("{x:.1},{y:.1}")
                        })
                        .collect();
                    let _ = write!(
                        svg,
                        r#"<polyline points="{}" fill="none" stroke="{colour}" stroke-opacity="0.35" stroke-width="1"/>"#,
                        points.join(" ")
                    );
                }
            }
            let what = if view == "top" {
                "down the swirl's axis"
            } else {
                "from the side, the axis up"
            };
            let _ = write!(
                svg,
                r##"<text x="10" y="{y}" fill="#ddd" font-family="sans-serif" font-size="14">{tag}, {what}: orange loud ribbon, blue quiet, dashed {LEFT} radii, {s} s</text></svg>"##,
                y = size + 26.0,
                s = TRACE as f32 * DT
            );
            std::fs::write(out.join(format!("{tag}-paths-{view}.svg")), svg)
                .expect("writing a plot");
        }

        // The chart: by shell, the gas-weighted azimuthal and radial speed
        // as bars and the swirl's target as a tick.
        let (w, h) = (720.0, 380.0);
        let shells = SHELLS.len() - 1;
        let top = 0.5f32;
        let y = |v: f32| 40.0 + (top - v) / (top + 0.2) * (h - 110.0);
        let mut svg = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}"><rect width="100%" height="100%" fill="#fff"/><text x="12" y="24" font-family="sans-serif" font-size="15">{tag}: gas-weighted speed by shell, sides a second</text>"##
        );
        for tick in [-0.2f32, 0.0, 0.2, 0.4] {
            let _ = write!(
                svg,
                r##"<line x1="60" x2="{x2}" y1="{y0}" y2="{y0}" stroke="#ccc"/><text x="54" y="{ty}" text-anchor="end" font-family="sans-serif" font-size="12">{tick:+.1}</text>"##,
                x2 = w - 20.0,
                y0 = y(tick),
                ty = y(tick) + 4.0
            );
        }
        let slot = (w - 90.0) / shells as f32;
        for s in 0..shells {
            let b = self.shell(s);
            let x0 = 70.0 + s as f32 * slot;
            for (k, (value, colour)) in [
                (b.gas_mean(b.gas_azimuthal) as f32, "#d9622b"),
                (b.gas_mean(b.gas_radial) as f32, "#2b7bd9"),
            ]
            .into_iter()
            .enumerate()
            {
                let value = value.clamp(-0.2, top);
                let (a, z) = (y(value.max(0.0)), y(value.min(0.0)));
                let _ = write!(
                    svg,
                    r#"<rect x="{x}" y="{a}" width="{bw}" height="{hh}" fill="{colour}"/>"#,
                    x = x0 + k as f32 * slot * 0.32,
                    bw = slot * 0.3,
                    hh = (z - a).max(1.0)
                );
            }
            let _ = write!(
                svg,
                r##"<line x1="{x1}" x2="{x2}" y1="{t}" y2="{t}" stroke="#000" stroke-width="2"/><text x="{tx}" y="{ly}" text-anchor="middle" font-family="sans-serif" font-size="12">{a:.2}-{b2:.2}</text>"##,
                x1 = x0 - 4.0,
                x2 = x0 + slot * 0.66,
                t = y(self.targets[s]),
                tx = x0 + slot * 0.31,
                ly = h - 50.0,
                a = SHELLS[s],
                b2 = SHELLS[s + 1]
            );
        }
        let _ = write!(
            svg,
            r##"<text x="{cx}" y="{ly}" text-anchor="middle" font-family="sans-serif" font-size="12">shell, orb radii</text><rect x="70" y="{ky}" width="12" height="12" fill="#d9622b"/><text x="88" y="{kt}" font-family="sans-serif" font-size="12">azimuthal</text><rect x="170" y="{ky}" width="12" height="12" fill="#2b7bd9"/><text x="188" y="{kt}" font-family="sans-serif" font-size="12">radial</text><line x1="260" x2="280" y1="{km}" y2="{km}" stroke="#000" stroke-width="2"/><text x="286" y="{kt}" font-family="sans-serif" font-size="12">swirl's target on the equator</text></svg>"##,
            cx = w / 2.0,
            ly = h - 32.0,
            ky = h - 22.0,
            kt = h - 12.0,
            km = h - 16.0
        );
        std::fs::write(out.join(format!("{tag}-flow.svg")), svg).expect("writing the chart");
        println!("\nplots in {}", out.display());
    }
}
