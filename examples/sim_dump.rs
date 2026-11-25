//! Steps the simulation headless with a scripted drive and writes what it
//! did: slices of the fields as binary PPM images, the GPU time of each
//! pass, and a long stress run's bounds.
//!
//! `cargo run --release --example sim_dump -- [dump] [time] [stress SECONDS]`
//! with no arguments runs dump and time. Images go to the directory in
//! `EMBER_DUMP`, or `/ramdisk/screenshots/ember/em2`.
//!
//! In a smoke slice red is temperature, green density and blue fuel, each
//! as the square root of its share of full so thin smoke shows. Full is 1
//! for temperature and fuel, 0.5 for density. Vertical slices have up at
//! the top. In a velocity slice red is the speed across, green the speed
//! up, blue the speed down, each the square root of its share of the speed
//! limit.

#[allow(dead_code, reason = "the binary's, this reads only part of it")]
#[path = "../src/drive.rs"]
mod drive;
#[path = "../src/fields.rs"]
mod fields;
#[allow(dead_code, reason = "the binary's, this reads only part of it")]
#[path = "../src/gpu.rs"]
mod gpu;
#[path = "../src/sim.rs"]
mod sim;

use std::path::{Path, PathBuf};
use std::time::Instant;

use drive::Drive;
use fields::{Fields, N, SPHERE_RADIUS};
use gpu::Gpu;
use sim::{Sim, Tuning, read_volume};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let all = args.is_empty();
    let gpu = timed_gpu();
    let out = PathBuf::from(
        std::env::var("EMBER_DUMP").unwrap_or_else(|_| "/ramdisk/screenshots/ember/em2".into()),
    );

    if all || args.iter().any(|a| a == "dump") {
        std::fs::create_dir_all(&out).expect("the dump directory");
        dump(&gpu, &out);
    }
    if all || args.iter().any(|a| a == "time") {
        time(&gpu);
    }
    if let Some(i) = args.iter().position(|a| a == "stress") {
        let seconds = args
            .get(i + 1)
            .and_then(|s| s.parse().ok())
            .unwrap_or(120.0);
        stress(&gpu, seconds);
    }
}

/// The binary's device, with timestamp queries on so the sim times its
/// passes.
fn timed_gpu() -> Gpu {
    let instance =
        wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
    let adapter = pollster::block_on(wgpu::util::initialize_adapter_from_env_or_default(
        &instance, None,
    ))
    .expect("no GPU adapter");
    let info = adapter.get_info();
    println!("{} on {:?} ({})", info.name, info.backend, info.driver_info);

    let features = wgpu::Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES
        | (adapter.features() & wgpu::Features::TIMESTAMP_QUERY);
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("sim dump"),
        required_features: features,
        ..Default::default()
    }))
    .expect("no GPU device");

    Gpu { device, queue }
}

/// Rest, then a steady bass, then a run of pulses, with slices at the end
/// of each and one just after a pulse.
fn dump(gpu: &Gpu, out: &Path) {
    let mut fields = Fields::new(gpu);
    let mut sim = Sim::new(gpu);
    let dt = 1.0 / 60.0;
    let mut phase = 0.0;

    for _ in 0..300 {
        sim.step(&mut fields, &Drive::default(), dt);
    }
    snapshot(gpu, &fields, &sim, out, "rest");

    let bass = Drive {
        low: 0.8,
        mid: 0.5,
        high: 0.3,
        level: 0.6,
        ..Default::default()
    };
    for _ in 0..300 {
        phase += dt;
        sim.step(&mut fields, &Drive { phase, ..bass }, dt);
    }
    snapshot(gpu, &fields, &sim, out, "bass");

    // Four onsets a second over a lighter bass, each one step long.
    let onsets = Drive {
        low: 0.3,
        mid: 0.4,
        high: 0.5,
        level: 0.7,
        ..Default::default()
    };
    for i in 0..180u32 {
        phase += dt;
        let pulse = if i.is_multiple_of(15) { 1.0 } else { 0.0 };
        sim.step(
            &mut fields,
            &Drive {
                phase,
                pulse,
                ..onsets
            },
            dt,
        );
        if i == 168 {
            snapshot(gpu, &fields, &sim, out, "pulse-hot");
        }
    }
    snapshot(gpu, &fields, &sim, out, "pulses");

    // The same pulses' smoke two seconds after the music stops.
    for _ in 0..120 {
        sim.step(&mut fields, &Drive::default(), dt);
    }
    snapshot(gpu, &fields, &sim, out, "after");
}

fn snapshot(gpu: &Gpu, fields: &Fields, sim: &Sim, out: &Path, name: &str) {
    let smoke = read_volume(gpu, fields.smoke.read());
    let velocity = read_volume(gpu, fields.velocity.read());
    let tuning = Tuning::default();
    let limit = tuning.max_speed * N as f32;

    let colour = |s: [f32; 4]| {
        let channel = |v: f32, full: f32| ((v / full).clamp(0.0, 1.0).sqrt() * 255.0) as u8;
        [channel(s[1], 1.0), channel(s[0], 0.5), channel(s[2], 1.0)]
    };
    let motion = |v: [f32; 4]| {
        let channel = |v: f32| ((v / limit).clamp(0.0, 1.0).sqrt() * 255.0) as u8;
        [channel(v[0].hypot(v[2])), channel(v[1]), channel(-v[1])]
    };

    // Through the centre front to back and side to side, and across above
    // the sphere and at its equator.
    let half = N / 2;
    let above = half + (SPHERE_RADIUS * N as f32) as u32 + 12;
    write_ppm(
        &out.join(format!("{name}-front.ppm")),
        &slice(&smoke, Axis::Z, half, colour),
    );
    write_ppm(
        &out.join(format!("{name}-side.ppm")),
        &slice(&smoke, Axis::X, half, colour),
    );
    write_ppm(
        &out.join(format!("{name}-above.ppm")),
        &slice(&smoke, Axis::Y, above, colour),
    );
    write_ppm(
        &out.join(format!("{name}-front-velocity.ppm")),
        &slice(&velocity, Axis::Z, half, motion),
    );
    write_ppm(
        &out.join(format!("{name}-equator-velocity.ppm")),
        &slice(&velocity, Axis::Y, half, motion),
    );

    let stats = Stats::of(&smoke, &velocity);
    let heats: Vec<String> = sim
        .emitters()
        .iter()
        .map(|e| format!("{:.2}", e.heat))
        .collect();
    println!("{name}: {stats}, emitter heat [{}]", heats.join(" "));
}

#[derive(Clone, Copy)]
enum Axis {
    X,
    Y,
    Z,
}

/// One N by N slice through a volume at `index` along `axis`, as rows of
/// rgb. Vertical slices put up at the top, the horizontal one has z down.
fn slice(
    volume: &[[f32; 4]],
    axis: Axis,
    index: u32,
    colour: impl Fn([f32; 4]) -> [u8; 3],
) -> Vec<u8> {
    let mut image = Vec::with_capacity((N * N * 3) as usize);
    for row in 0..N {
        for column in 0..N {
            let (x, y, z) = match axis {
                Axis::Z => (column, N - 1 - row, index),
                Axis::X => (index, N - 1 - row, column),
                Axis::Y => (column, index, row),
            };
            image.extend(colour(volume[((z * N + y) * N + x) as usize]));
        }
    }
    image
}

fn write_ppm(path: &Path, rgb: &[u8]) {
    let mut bytes = format!("P6\n{N} {N}\n255\n").into_bytes();
    bytes.extend_from_slice(rgb);
    std::fs::write(path, bytes).expect("writing a slice");
}

/// What a readback holds, in the cube's terms.
struct Stats {
    /// All the smoke as a share of a cube full at the most a cell holds.
    fill: f64,
    /// Cells with visible smoke, as a share of the cube.
    smoky: f64,
    max_density: f32,
    max_temperature: f32,
    max_speed: f32,
    /// The smoke's centre of mass above the sphere's centre, in sides.
    height: f64,
    finite: bool,
}

impl Stats {
    fn of(smoke: &[[f32; 4]], velocity: &[[f32; 4]]) -> Stats {
        let cells = f64::from(N * N * N);
        let mut stats = Stats {
            fill: 0.0,
            smoky: 0.0,
            max_density: 0.0,
            max_temperature: 0.0,
            max_speed: 0.0,
            height: 0.0,
            finite: true,
        };

        for (i, (s, v)) in smoke.iter().zip(velocity).enumerate() {
            stats.finite &= s.iter().chain(v).all(|x| x.is_finite());
            let y = ((i as u32 / N) % N) as f64 + 0.5 - f64::from(N) / 2.0;
            stats.fill += f64::from(s[0]);
            stats.height += f64::from(s[0]) * y;
            stats.smoky += f64::from(u8::from(s[0] > 0.02));
            stats.max_density = stats.max_density.max(s[0]);
            stats.max_temperature = stats.max_temperature.max(s[1]);
            stats.max_speed = stats
                .max_speed
                .max((v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt());
        }

        stats.height /= stats.fill.max(1e-9) * f64::from(N);
        stats.fill /= cells * f64::from(Tuning::default().max_density);
        stats.smoky /= cells;
        stats
    }
}

impl std::fmt::Display for Stats {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(
            f,
            "fill {:.4}, smoky cells {:.3}, max density {:.3}, max temperature {:.3}, max speed {:.1} cells/s, smoke height {:+.3}, finite {}",
            self.fill,
            self.smoky,
            self.max_density,
            self.max_temperature,
            self.max_speed,
            self.height,
            self.finite
        )
    }
}

/// The GPU time of each pass, averaged over two seconds of a busy drive
/// after the fluid has filled in.
fn time(gpu: &Gpu) {
    let mut fields = Fields::new(gpu);
    let mut sim = Sim::new(gpu);
    let dt = 1.0 / 60.0;
    let busy = |i: u32| Drive {
        low: 0.7,
        mid: 0.6,
        high: 0.6,
        level: 0.7,
        pulse: if i.is_multiple_of(12) { 1.0 } else { 0.0 },
        phase: i as f32 * dt,
        ..Default::default()
    };

    for i in 0..300 {
        sim.step(&mut fields, &busy(i), dt);
    }

    let runs = 120;
    let mut sums: Vec<(&str, f64)> = Vec::new();
    let mut total = 0.0;
    let mut worst = 0.0f64;
    let mut wall = 0.0;
    for i in 0..runs {
        let start = Instant::now();
        sim.step(&mut fields, &busy(300 + i), dt);
        let Some((stages, span)) = sim.timings() else {
            println!("the device has no timestamp queries, so no timings");
            return;
        };
        wall += start.elapsed().as_secs_f64() * 1e3;

        if sums.is_empty() {
            sums = stages.iter().map(|&(name, _)| (name, 0.0)).collect();
        }
        for (sum, (_, ms)) in sums.iter_mut().zip(&stages) {
            sum.1 += ms;
        }
        total += span;
        worst = worst.max(span);
    }

    let runs = f64::from(runs);
    let iterations = Tuning::default().iterations;
    println!("GPU ms a step at N = {N}, mean of {runs}:");
    for (name, sum) in &sums {
        let note = if *name == "jacobi" {
            format!(" ({iterations} iterations)")
        } else {
            String::new()
        };
        println!("  {name:<10} {:.3}{note}", sum / runs);
    }
    println!(
        "  step       {:.3} first pass start to last pass end, worst {worst:.3}",
        total / runs
    );
    println!(
        "  wall       {:.3} encode, submit and wait, on the CPU's clock",
        wall / runs
    );
}

/// Every extreme held for `seconds` of simulated time each, the step
/// jittering between 120 and 30 a second, with the bounds checked every
/// ten simulated seconds.
fn stress(gpu: &Gpu, seconds: f32) {
    let full = Drive {
        low: 1.0,
        mid: 1.0,
        high: 1.0,
        level: 1.0,
        pulse: 1.0,
        phase: 0.0,
        ..Default::default()
    };
    let mut seed = 7u32;
    let mut random = move || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 8) as f32 / (1 << 24) as f32
    };

    type Script = Box<dyn FnMut(u32, &mut dyn FnMut() -> f32) -> Drive>;
    let scenarios: Vec<(&str, Script)> = vec![
        ("full, pulse held at 1", Box::new(move |_, _| full)),
        (
            "full, pulse 1 every other step",
            Box::new(move |i, _| Drive {
                pulse: if i.is_multiple_of(2) { 1.0 } else { 0.0 },
                ..full
            }),
        ),
        (
            "random every step",
            Box::new(|i, r| Drive {
                low: r(),
                mid: r(),
                high: r(),
                level: r(),
                pulse: r(),
                phase: i as f32 * 0.02 * r(),
                ..Default::default()
            }),
        ),
        ("rest", Box::new(|_, _| Drive::default())),
    ];

    for (name, mut script) in scenarios {
        let mut fields = Fields::new(gpu);
        let mut sim = Sim::new(gpu);
        let start = Instant::now();
        let (mut clock, mut next, mut step) = (0.0f32, 10.0f32, 0u32);
        let mut worst_fill = 0.0f64;

        while clock < seconds {
            let dt = 1.0 / 120.0 + random() * (1.0 / 30.0 - 1.0 / 120.0);
            let drive = script(step, &mut random);
            sim.step(&mut fields, &drive, dt);
            clock += dt;
            step += 1;

            if clock >= next || clock >= seconds {
                next += 10.0;
                let smoke = read_volume(gpu, fields.smoke.read());
                let velocity = read_volume(gpu, fields.velocity.read());
                let stats = Stats::of(&smoke, &velocity);
                assert!(stats.finite, "{name}: not finite at {clock:.1} s");
                worst_fill = worst_fill.max(stats.fill);
                println!("{name} at {clock:5.1} s: {stats}");
            }
        }

        println!(
            "{name}: {step} steps, {seconds} s simulated in {:.1} s, {} bursts, worst fill {worst_fill:.4}",
            start.elapsed().as_secs_f64(),
            sim.fired()
        );
    }
}
