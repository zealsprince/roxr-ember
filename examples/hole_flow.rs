//! Measures whether the scenes with a hole draw gas in: the jets' wormhole
//! and the vortex's funnel. Each run steps a scene through the drive
//! `sim_dump hash` uses, then reads the velocity, the smoke and the particles
//! back five times and prints, by distance from the hole, how fast the gas
//! runs in, how much of it does, and how fast it turns.
//!
//! `cargo run --release --example hole_flow -- [jets|vortex]...`
//!
//! The jets run four ways: as they shipped (the jets' cover uncut, no
//! drain), cut alone, the drain with the cover uncut, and the wormhole as it
//! is (cut and drained), to show what the drain needs from the cut. The
//! vortex runs as it is and with no drain.
//!
//! - in: the mean speed towards the hole, in sides a second, over the cells
//!   at that distance, outward flow counting against it.
//! - share in: the share of those cells where the gas runs towards the hole.
//! - round: the mean speed round the swirl's axis, the way it turns.
//! - smoke: the share of all the smoke at that distance.
//!
//! For the jets the distance is from the sphere's centre over every cell;
//! for the vortex it's from its axis, over the cells within a few
//! hundredths of the disc's height, and how fast the gas falls down the
//! axis under the middle is printed beside it.

use glam::Vec3;
use roxr_ember::drive::{Drive, Jets};
use roxr_ember::fields::{Fields, N};
use roxr_ember::gpu::Gpu;
use roxr_ember::mode::{MAX_JETS, Mode};
use roxr_ember::sim::{Sim, Tuning, read_particles, read_volume};

const DT: f32 = 1.0 / 60.0;
const WARMUP: u32 = 360;
const EVERY: u32 = 30;
const SAMPLES: u32 = 5;

/// The distances the cells are binned by, in sides.
const BINS: [f32; 7] = [0.1, 0.13, 0.17, 0.21, 0.26, 0.31, 0.36];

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

#[derive(Default, Clone, Copy)]
struct Bin {
    cells: f64,
    inward: f64,
    inward_cells: f64,
    round: f64,
    smoke: f64,
}

fn run(gpu: &Gpu, mode: Mode, name: &str, change: impl Fn(&mut Tuning)) {
    let base = Tuning {
        jets_cut: !name.starts_with("as shipped") && !name.starts_with("drain, uncut"),
        ..Tuning::default()
    };
    let mut fields = Fields::new(gpu);
    let mut sim = Sim::with(gpu, base, mode);
    sim.tune(change);

    let mut bins = [Bin::default(); BINS.len()];
    let (mut fall, mut fall_cells, mut total_smoke) = (0.0f64, 0.0f64, 0.0f64);
    let mut alive = 0usize;
    let half = N as f32 / 2.0;
    let cells = N as f32;

    for step in 0..WARMUP + EVERY * SAMPLES {
        sim.step(&mut fields, &drive(step, mode.jets()), DT);
        if step < WARMUP || !(step - WARMUP + 1).is_multiple_of(EVERY) {
            continue;
        }

        let axis = sim.axis();
        let velocity = read_volume(gpu, fields.velocity.read());
        let smoke = read_volume(gpu, fields.smoke.read());
        alive += read_particles(gpu, &fields)
            .iter()
            .filter(|p| p.energy > 0.0)
            .count();

        for (i, (v, s)) in velocity.iter().zip(&smoke).enumerate() {
            let i = i as u32;
            let p = (Vec3::new((i % N) as f32, ((i / N) % N) as f32, (i / (N * N)) as f32) + 0.5
                - half)
                / cells;
            let v = Vec3::new(v[0], v[1], v[2]) / cells;
            total_smoke += f64::from(s[0]);

            let height = p.dot(axis);
            let across = p - axis * height;
            let (distance, towards) = if mode == Mode::Vortex {
                // Under the middle, the fall down the axis.
                if across.length() < 0.06 && (-0.15..-0.03).contains(&height) {
                    fall += f64::from(-v.dot(axis));
                    fall_cells += 1.0;
                }
                if height.abs() > 0.04 {
                    continue;
                }
                (across.length(), -across.normalize_or_zero())
            } else {
                (p.length(), -p.normalize_or_zero())
            };

            let Some(k) = BINS.iter().position(|&edge| distance < edge) else {
                continue;
            };
            let round = axis.cross(across).normalize_or_zero();
            let bin = &mut bins[k];
            let speed_in = v.dot(towards);
            bin.cells += 1.0;
            bin.inward += f64::from(speed_in);
            bin.inward_cells += f64::from(u8::from(speed_in > 0.0));
            bin.round += f64::from(v.dot(round));
            bin.smoke += f64::from(s[0]);
        }
    }

    println!(
        "{} {name}: particles alive {}",
        mode.name(),
        alive / SAMPLES as usize
    );
    println!("  within   in      share in  round   smoke");
    for (bin, edge) in bins.iter().zip(BINS) {
        let n = bin.cells.max(1.0);
        println!(
            "  {edge:.2}    {:+.4}  {:.2}      {:+.4}  {:.3}",
            bin.inward / n,
            bin.inward_cells / n,
            bin.round / n,
            bin.smoke / total_smoke.max(1e-9)
        );
    }
    if mode == Mode::Vortex {
        println!(
            "  falling down the axis under the middle: {:+.4} sides a second",
            fall / fall_cells.max(1.0)
        );
    }
}

fn main() {
    let gpu = Gpu::new().expect("this needs a GPU").0;
    let args: Vec<String> = std::env::args().skip(1).collect();
    let modes: Vec<Mode> = if args.is_empty() {
        vec![Mode::Jets, Mode::Vortex]
    } else {
        args.iter().filter_map(|a| Mode::from_name(a)).collect()
    };

    for mode in modes {
        match mode {
            Mode::Jets => {
                // As shipped is the uncut base with the wormhole's own
                // additions taken off; the drain alone keeps them on.
                let undrained = |t: &mut Tuning| {
                    t.drain = 0.0;
                    t.mote_radius = 0.0;
                };
                run(&gpu, mode, "as shipped", undrained);
                run(&gpu, mode, "cut, no drain", undrained);
                run(&gpu, mode, "drain, uncut", |t| {
                    *t = roxr_ember::sim::wormhole(*t);
                    t.jet_reach = 0.0;
                });
                run(&gpu, mode, "wormhole", |_| {});
            }
            Mode::Vortex => {
                run(&gpu, mode, "as it is", |_| {});
                run(&gpu, mode, "no drain", |t| t.drain = 0.0);
            }
            _ => println!("{} has no hole", mode.name()),
        }
    }
}
