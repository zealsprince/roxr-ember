//! Measures what a jet's velocity floor does far from the jet, in the scenes
//! that still run with a jet's cover uncut: the jets, the row, the head and
//! the ink. A jet holds the gas it covers to at least its own speed along
//! it, `v += dir * max(speed * w - dot(v, dir), 0)`, and its cover `w` only
//! fades across it as a Gaussian, so that floor reaches across a slab as
//! deep as the jet through the whole volume.
//!
//! `cargo run --release --example jet_floor -- [MODE...]`
//!
//! Each mode runs twice through the same scripted drive `sim_dump hash`
//! uses, once as it ships and once with the cover cut at three widths, as
//! the rings run. The cut is set on the sim in this example alone; the
//! scenes' own tuning is untouched. After a warm-up the velocity is read
//! back five times and the floor worked out again on the CPU, cell by cell,
//! from the jets as they stood for that step.
//!
//! - slab: the share of the cells outside the sphere where some jet's cover
//!   isn't zero although the cell is more than three widths off its axis.
//!   Any cover at all counts: out there the target `speed * w` is next to
//!   nothing, but the floor still lifts the flow along the jet to it, so it
//!   deletes all of any flow running against the jet, however small `w`.
//!   In f32 the Gaussian stays above zero out to some nine widths.
//! - touched: the share where, out there, the floor actually adds speed.
//! - added: the kinetic energy of what the floor adds out there in one step,
//!   as a share of the whole field's.
//! - against: the kinetic energy of the flow running against a jet that the
//!   floor deletes out there in one step, as a share of the whole field's.
//!
//! In the run with the cut the floor never acts out there, so those columns
//! say what it would take out of the flow that grew without it. The jets
//! also run a third time on `jets_cut`, the cut with the scene retuned
//! round it, which is what `EMBER_JETS_CUT=1` draws.
//!
//! Then the flow itself: its kinetic energy, the flux out and in through
//! two spheres round the centre, the share of each sphere's cells where the
//! gas runs inward, the mean curl, and the smoke-weighted mean distance of
//! the gas from the centre, and the share of the gas past where the fade
//! starts. Every speed is in sides a second. The floor is
//! worked out on the velocity a step ends on, which the next step advects
//! before its forces run, so it's close to what the next floor meets, not
//! exactly it.

use glam::Vec3;
use roxr_ember::drive::{Drive, Jets};
use roxr_ember::fields::{Fields, N};
use roxr_ember::gpu::Gpu;
use roxr_ember::mode::{MAX_JETS, Mode};
use roxr_ember::sim::{Sim, Tuning, read_volume};

const DT: f32 = 1.0 / 60.0;

/// Steps before the first sample, and between samples.
const WARMUP: u32 = 360;
const EVERY: u32 = 30;
const SAMPLES: u32 = 5;

/// How far across the cut reaches, in widths.
const REACH: f32 = 3.0;

/// The spheres the flux is taken through, in sides from the centre, and
/// how thick a shell of cells stands for each.
const SPHERES: [f32; 2] = [0.15, 0.3];
const SHELL: f32 = 0.0125;

/// The drive `sim_dump hash` runs: every band moving on its own clock, the
/// spectrum's slices too, a kick every 29 steps and a hit on the kit every
/// 17.
fn drive(step: u32, jets: usize) -> Drive {
    let t = step as f32 / 60.0;
    let mut energy = [0.0; MAX_JETS];
    for (k, e) in energy.iter_mut().enumerate() {
        *e = 0.5 + 0.5 * (t * (0.7 + 0.13 * k as f32) + k as f32).sin();
    }

    Drive {
        low: 0.5 + 0.5 * (t * 1.3).sin(),
        mid: 0.5 + 0.5 * (t * 0.9).cos(),
        high: 0.5 + 0.5 * (t * 2.1).sin(),
        level: 0.7,
        open: 1.0,
        pulse: if step.is_multiple_of(29) { 1.0 } else { 0.0 },
        high_pulse: if step.is_multiple_of(17) { 0.8 } else { 0.0 },
        jets: Some(Jets {
            count: jets,
            energy,
            ..Jets::default()
        }),
        playing: Some(true),
        phase: t,
        ..Default::default()
    }
}

fn smoothstep(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A jet as the forces pass sees it, in cells and cells a second.
struct Jet {
    origin: Vec3,
    direction: Vec3,
    speed: f32,
}

/// The cover of `jet` at `p` and how many widths off its axis `p` is, as
/// `jet()` in `sim_common.wgsl` works them out with no cut.
fn cover(jet: &Jet, p: Vec3, width: f32, depth: f32, open: bool) -> (f32, f32) {
    let d = p - jet.origin;
    let along = d.dot(jet.direction);
    if !(-1.5..=depth).contains(&along) {
        return (0.0, 0.0);
    }

    let across = (d - jet.direction * along).length() / width;
    let swell = if open { 0.6 * depth } else { 0.0 };
    let start = smoothstep(-1.5, swell, along);
    let end = 1.0 - smoothstep(0.4 * depth, depth, along);
    ((-across * across).exp() * start * end, across)
}

#[derive(Default)]
struct Totals {
    cells: f64,
    slab: f64,
    touched: f64,
    energy: f64,
    added: f64,
    against: f64,
    out: [f64; 2],
    inward: [f64; 2],
    inward_cells: [f64; 2],
    shell_cells: [f64; 2],
    curl: f64,
    smoke: f64,
    smoke_radius: f64,
    smoke_past: f64,
}

/// How a run's jets hold the gas.
#[derive(Clone, Copy, PartialEq)]
enum Cover {
    /// As the scene ships.
    Ships,
    /// Cut at [`REACH`], the scene's tuning otherwise untouched.
    Cut,
    /// On the jets' cut tuning.
    Retuned,
}

impl Cover {
    fn name(self) -> &'static str {
        match self {
            Cover::Ships => "ships",
            Cover::Cut => "cut",
            Cover::Retuned => "tuned",
        }
    }
}

fn run(gpu: &Gpu, mode: Mode, cover_by: Cover) -> Totals {
    let mut fields = Fields::new(gpu);
    let base = Tuning {
        jets_cut: cover_by == Cover::Retuned,
        ..Tuning::default()
    };
    let mut sim = Sim::with(gpu, base, mode);
    if cover_by == Cover::Cut {
        sim.tune(|t| t.jet_reach = REACH);
    }

    let cells = N as f32;
    let tuning = sim.tuning();
    let width = tuning.jet_width * cells;
    let depth = tuning.jet_depth * cells;
    let radius = sim.radius() * cells;
    let open = radius <= 0.0;
    let fade = tuning.fade.0;
    let mut totals = Totals::default();

    for step in 0..WARMUP + EVERY * (SAMPLES - 1) + 1 {
        sim.step(&mut fields, &drive(step, mode.jets()), DT);
        let sample = step >= WARMUP && (step - WARMUP).is_multiple_of(EVERY);
        if !sample {
            continue;
        }

        let jets: Vec<Jet> = sim
            .emitters()
            .iter()
            .map(|e| {
                let band = e.energy.min(1.0);
                let flare = (e.energy - band).max(0.0);
                let speed =
                    tuning.jet_speed + tuning.band_speed * band + tuning.flare_speed * flare;
                Jet {
                    origin: e.origin * cells,
                    direction: e.direction,
                    speed: speed * cells,
                }
            })
            .collect();

        let velocity = read_volume(gpu, fields.velocity.read());
        let smoke = read_volume(gpu, fields.smoke.read());
        let at = |x: u32, y: u32, z: u32| velocity[(x + N * (y + N * z)) as usize];
        let n = N as usize;

        for (i, (v, s)) in velocity.iter().zip(&smoke).enumerate() {
            let (x, y, z) = (i % n, (i / n) % n, i / (n * n));
            let p = Vec3::new(x as f32, y as f32, z as f32) + 0.5 - 0.5 * cells;
            let r = p.length();
            if r < radius {
                continue;
            }

            let v = Vec3::new(v[0], v[1], v[2]) / cells;
            totals.cells += 1.0;
            totals.energy += 0.5 * f64::from(v.length_squared());
            totals.smoke += f64::from(s[0]);
            totals.smoke_radius += f64::from(s[0] * r / cells);
            if r / cells > fade {
                totals.smoke_past += f64::from(s[0]);
            }

            // The floor out past the cut, jet by jet in order, as the pass
            // applies it.
            let mut floored = v;
            let mut in_slab = false;
            for jet in &jets {
                let (w, across) = cover(jet, p, width, depth, open);
                if w <= 0.0 {
                    continue;
                }

                let along = floored.dot(jet.direction);
                let lift = (jet.speed / cells * w - along).max(0.0);
                if across > REACH {
                    in_slab = true;
                    if lift > 0.0 {
                        totals.added += 0.5 * f64::from(lift * lift);
                        totals.against += 0.5 * f64::from(along.min(0.0).powi(2));
                    }
                }
                floored += jet.direction * lift;
            }
            if in_slab {
                totals.slab += 1.0;
                if floored != v {
                    totals.touched += 1.0;
                }
            }

            // The flux through each sphere, from a shell of cells round it.
            for (k, sphere) in SPHERES.iter().enumerate() {
                if (r / cells - sphere).abs() < SHELL {
                    let radial = v.dot(p / r);
                    totals.shell_cells[k] += 1.0;
                    if radial > 0.0 {
                        totals.out[k] += f64::from(radial);
                    } else {
                        totals.inward[k] += f64::from(-radial);
                        totals.inward_cells[k] += 1.0;
                    }
                }
            }

            // The curl, by central differences, away from the faces.
            let (xi, yi, zi) = (x as u32, y as u32, z as u32);
            if (1..N - 1).contains(&xi) && (1..N - 1).contains(&yi) && (1..N - 1).contains(&zi) {
                let d = |a: [f32; 4], b: [f32; 4]| Vec3::new(a[0] - b[0], a[1] - b[1], a[2] - b[2]);
                let dx = d(at(xi + 1, yi, zi), at(xi - 1, yi, zi));
                let dy = d(at(xi, yi + 1, zi), at(xi, yi - 1, zi));
                let dz = d(at(xi, yi, zi + 1), at(xi, yi, zi - 1));
                let curl = 0.5 * Vec3::new(dy.z - dz.y, dz.x - dx.z, dx.y - dy.x);
                totals.curl += f64::from(curl.length());
            }
        }
    }
    totals
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let modes: Vec<Mode> = if args.is_empty() {
        vec![Mode::Jets, Mode::Row, Mode::Head, Mode::Ink]
    } else {
        args.iter().filter_map(|a| Mode::from_name(a)).collect()
    };

    let (gpu, name) = Gpu::new().expect("a GPU");
    println!("{name}, N = {N}, {SAMPLES} samples after {WARMUP} steps");
    println!(
        "{:<6} {:<5} {:>7} {:>8} {:>8} {:>8} {:>9} {:>17} {:>17} {:>14} {:>8} {:>7} {:>9}",
        "mode",
        "cover",
        "slab",
        "touched",
        "added",
        "against",
        "KE",
        "out/in at 0.15",
        "out/in at 0.30",
        "inward cells",
        "curl",
        "reach",
        "past fade"
    );

    for mode in modes {
        let covers: &[Cover] = if mode == Mode::Jets {
            &[Cover::Ships, Cover::Cut, Cover::Retuned]
        } else {
            &[Cover::Ships, Cover::Cut]
        };
        for &cover_by in covers {
            let t = run(&gpu, mode, cover_by);
            let s = f64::from(SAMPLES);
            let cells = t.cells.max(1.0);
            let flux = |k: usize| {
                let shell = t.shell_cells[k].max(1.0);
                format!("{:.4}/{:.4}", t.out[k] / shell, t.inward[k] / shell)
            };
            println!(
                "{:<6} {:<5} {:>6.1}% {:>7.1}% {:>7.2}% {:>7.2}% {:>9.5} {:>17} {:>17} {:>6.0}%/{:>5.0}% {:>8.3} {:>7.3} {:>8.2}%",
                mode.name(),
                cover_by.name(),
                100.0 * t.slab / cells,
                100.0 * t.touched / cells,
                100.0 * t.added / t.energy.max(1e-12),
                100.0 * t.against / t.energy.max(1e-12),
                t.energy / s,
                flux(0),
                flux(1),
                100.0 * t.inward_cells[0] / t.shell_cells[0].max(1.0),
                100.0 * t.inward_cells[1] / t.shell_cells[1].max(1.0),
                t.curl / cells,
                t.smoke_radius / t.smoke.max(1e-12),
                100.0 * t.smoke_past / t.smoke.max(1e-12),
            );
        }
    }
}
