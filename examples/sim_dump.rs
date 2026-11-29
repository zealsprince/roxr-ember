//! Steps the simulation headless with a scripted drive and writes what it
//! did: slices of the fields as binary PPM images, the GPU time of each
//! pass, and a long stress run's bounds.
//!
//! `cargo run --release --example sim_dump -- [dump] [time [MODE]] [stress SECONDS] [auto [SECONDS]] [hash [new]]`
//! with no arguments runs dump and time, the time in the jets. `stress` ends
//! with Auto choosing the scenes for five times as long, twenty minutes at
//! the least. `hash` runs every mode through
//! the same scripted drive and prints a hash of its gas, its velocity and
//! its particles, colours and jets included, so a change can be shown to
//! leave a mode alone. `hash new` runs it again with the settings a sim
//! doesn't start with on: trails by note, the beat pulse at its middle,
//! sparks, and time follows music and emitter drift at their defaults. Images go to
//! the directory in `EMBER_DUMP`, or `target/dump`.
//!
//! In a smoke slice red is heat, green density and blue the colour's
//! chroma, each as the square root of its share of full so thin smoke
//! shows. Full is 1 for heat, 0.5 for density and 0.3 for chroma. In a
//! velocity slice red is the speed along x and z, green along +y and blue
//! along -y, each the square root of its share of the speed limit.

use std::path::{Path, PathBuf};
use std::time::Instant;

use roxr_ember::drive::Drive;
use roxr_ember::fields::{Fields, N, SPHERE_RADIUS};
use roxr_ember::gpu::Gpu;
use roxr_ember::mode::Mode;
use roxr_ember::sim::{Particle, Sim, Tuning, read_particles, read_volume};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let all = args.is_empty();
    let gpu = timed_gpu();
    let out = PathBuf::from(std::env::var("EMBER_DUMP").unwrap_or_else(|_| "target/dump".into()));

    if all || args.iter().any(|a| a == "dump") {
        std::fs::create_dir_all(&out).expect("the dump directory");
        dump(&gpu, &out);
    }
    if let Some(i) = args
        .iter()
        .position(|a| a == "time")
        .or(all.then_some(usize::MAX))
    {
        // An optional mode after it: `time ribbons`.
        let mode = args
            .get(i.wrapping_add(1))
            .and_then(|name| Mode::from_name(name))
            .unwrap_or_default();
        time(&gpu, mode);
    }
    if let Some(i) = args.iter().position(|a| a == "stress") {
        let seconds = args
            .get(i + 1)
            .and_then(|s| s.parse().ok())
            .unwrap_or(120.0);
        stress(&gpu, seconds);
    }
    if let Some(i) = args.iter().position(|a| a == "stress") {
        let seconds = args
            .get(i + 1)
            .and_then(|s| s.parse().ok())
            .unwrap_or(120.0f32);
        auto(&gpu, (5.0 * seconds).max(1200.0));
    }
    // Auto's run alone: `auto [SECONDS]`.
    if let Some(i) = args.iter().position(|a| a == "auto") {
        let seconds = args
            .get(i + 1)
            .and_then(|s| s.parse().ok())
            .unwrap_or(1200.0f32);
        auto(&gpu, seconds);
    }
    if let Some(i) = args.iter().position(|a| a == "hash") {
        hash(&gpu, args.get(i + 1).is_some_and(|a| a == "new"));
    }
}

/// Every mode through ten seconds of a drive that moves every band, the
/// spectrum's own slices included, with kicks and hits on the kit, then a
/// hash of the whole state. Each mode runs twice, to show the run itself
/// repeats.
fn hash(gpu: &Gpu, new: bool) {
    use std::hash::{Hash, Hasher};

    let script = |step: u32| {
        let t = step as f32 / 60.0;
        let mut energy = [0.0; roxr_ember::mode::MAX_JETS];
        let mut pitch = [0.0; roxr_ember::mode::MAX_JETS];
        for (k, (e, p)) in energy.iter_mut().zip(&mut pitch).enumerate() {
            *e = 0.5 + 0.5 * (t * (0.7 + 0.13 * k as f32) + k as f32).sin();
            if new {
                *p = (t * (1.1 + 0.3 * k as f32)).sin();
            }
        }
        Drive {
            low: 0.5 + 0.5 * (t * 1.3).sin(),
            mid: 0.5 + 0.5 * (t * 0.9).cos(),
            high: 0.5 + 0.5 * (t * 2.1).sin(),
            level: 0.7,
            open: 1.0,
            pulse: if step.is_multiple_of(29) { 1.0 } else { 0.0 },
            high_pulse: if step.is_multiple_of(17) { 0.8 } else { 0.0 },
            jets: Some(roxr_ember::drive::Jets {
                count: 12,
                energy,
                pitch,
            }),
            playing: Some(true),
            phase: t,
            ..Default::default()
        }
    };

    if Tuning::from_env().jets_cut {
        println!("the jets on their cut tuning");
    }
    if new {
        println!(
            "trails by note, the beat pulse at its middle, sparks on, time follows music and emitter drift at their defaults"
        );
    }
    for mode in Mode::ALL {
        let mut sums = Vec::new();
        for _ in 0..2 {
            let mut fields = Fields::new(gpu);
            let mut sim = Sim::with(gpu, Tuning::from_env(), mode);
            if new {
                sim.set_trail_colour(roxr_ember::theme::TrailColour::Note);
                sim.set_beat(1.0);
                sim.set_sparks(1.0);
                sim.set_music_clock(roxr_ember::settings::MUSIC_CLOCK / 100.0);
                sim.set_emitter_drift(1.0);
            }
            for step in 0..600 {
                let mut drive = script(step);
                if let Some(jets) = &mut drive.jets {
                    jets.count = mode.jets();
                }
                sim.step(&mut fields, &drive, 1.0 / 60.0);
            }

            let mut hash = std::collections::hash_map::DefaultHasher::new();
            for volume in [fields.smoke.read(), fields.velocity.read()] {
                for texel in read_volume(gpu, volume) {
                    texel.map(f32::to_bits).hash(&mut hash);
                }
            }
            for p in read_particles(gpu, &fields) {
                p.position.to_array().map(f32::to_bits).hash(&mut hash);
                p.velocity.to_array().map(f32::to_bits).hash(&mut hash);
                p.energy.to_bits().hash(&mut hash);
                p.colour.to_array().map(f32::to_bits).hash(&mut hash);
                p.jet.hash(&mut hash);
            }
            sums.push(hash.finish());
        }
        let repeats = if sums[0] == sums[1] {
            "repeats"
        } else {
            "DIFFERS RUN TO RUN"
        };
        println!("hash {:<8} {:016x} ({repeats})", mode.name(), sums[0]);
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
        open: 1.0,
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
        open: 1.0,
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
        let chroma = s[2].hypot(s[3]) / s[0].max(1e-3);
        [
            channel(s[1], 1.0),
            channel(s[0], 0.5),
            channel(chroma * s[0].min(0.05) / 0.05, 0.3),
        ]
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

    let stats = Stats::of(&smoke, &velocity, &read_particles(gpu, fields));
    let heats: Vec<String> = sim
        .emitters()
        .iter()
        .map(|e| format!("{:.2}", e.energy))
        .collect();
    println!("{name}: {stats}, jet energy [{}]", heats.join(" "));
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
    max_heat: f32,
    max_speed: f32,
    /// The smoke's centre of mass from the cube's centre, in sides.
    centre: [f64; 3],
    /// Particles alive.
    particles: usize,
    /// Whether every value, the particles' included, is finite and every
    /// live particle inside the cube.
    finite: bool,
}

impl Stats {
    fn of(smoke: &[[f32; 4]], velocity: &[[f32; 4]], particles: &[Particle]) -> Stats {
        let cells = f64::from(N * N * N);
        let mut stats = Stats {
            fill: 0.0,
            smoky: 0.0,
            max_density: 0.0,
            max_heat: 0.0,
            max_speed: 0.0,
            centre: [0.0; 3],
            particles: 0,
            finite: true,
        };

        for (i, (s, v)) in smoke.iter().zip(velocity).enumerate() {
            stats.finite &= s.iter().chain(v).all(|x| x.is_finite());
            let i = i as u32;
            let at =
                [i % N, (i / N) % N, i / (N * N)].map(|c| f64::from(c) + 0.5 - f64::from(N) / 2.0);
            stats.fill += f64::from(s[0]);
            for (centre, at) in stats.centre.iter_mut().zip(at) {
                *centre += f64::from(s[0]) * at;
            }
            stats.smoky += f64::from(u8::from(s[0] > 0.02));
            stats.max_density = stats.max_density.max(s[0]);
            stats.max_heat = stats.max_heat.max(s[1]);
            stats.max_speed = stats
                .max_speed
                .max((v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt());
        }

        for p in particles.iter().filter(|p| p.energy != 0.0) {
            stats.particles += 1;
            stats.finite &=
                p.position.is_finite() && p.velocity.is_finite() && p.energy.is_finite();
            stats.finite &= p.position.abs().max_element() <= 0.5;
        }

        for centre in &mut stats.centre {
            *centre /= stats.fill.max(1e-9) * f64::from(N);
        }
        stats.fill /= cells * f64::from(Tuning::default().max_density);
        stats.smoky /= cells;
        stats
    }
}

impl std::fmt::Display for Stats {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(
            f,
            "fill {:.4}, smoky cells {:.3}, max density {:.3}, max heat {:.3}, max speed {:.1} cells/s, smoke centre ({:+.3} {:+.3} {:+.3}), particles {}, finite {}",
            self.fill,
            self.smoky,
            self.max_density,
            self.max_heat,
            self.max_speed,
            self.centre[0],
            self.centre[1],
            self.centre[2],
            self.particles,
            self.finite
        )
    }
}

/// The GPU time of each pass, averaged over two seconds of a busy drive
/// after the fluid has filled in.
fn time(gpu: &Gpu, mode: Mode) {
    let mut fields = Fields::new(gpu);
    let mut sim = Sim::with(gpu, Tuning::from_env(), mode);
    let dt = 1.0 / 60.0;
    let busy = |i: u32| Drive {
        low: 0.7,
        mid: 0.6,
        high: 0.6,
        level: 0.7,
        open: 1.0,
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
    println!(
        "GPU ms a step at N = {N} in {}, mean of {runs}:",
        mode.name()
    );
    for (name, sum) in &sums {
        let note = if *name == "jacobi" {
            format!(" ({iterations} iterations)")
        } else {
            String::new()
        };
        println!("  {name:<16} {:.3}{note}", sum / runs);
    }
    println!(
        "  step             {:.3} first pass start to last pass end, worst {worst:.3}",
        total / runs
    );
    println!(
        "  wall             {:.3} encode, submit and wait, on the CPU's clock",
        wall / runs
    );
}

/// Auto choosing the scenes for `seconds` of simulated music against the
/// random drive, with the step jittering as the stress runs' does: a new
/// track every minute, each calm or dense by turns so every scene suits
/// one, beats as often as the track is dense, and a pause partway that
/// must change nothing. The bounds are checked every ten seconds, and every
/// scene has to have been shown by the end.
fn auto(gpu: &Gpu, seconds: f32) {
    use roxr_ember::auto::{Auto, Heard};
    use roxr_ember::drive::Hearing;

    let mut seed = 11u32;
    let mut random = move || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 8) as f32 / (1 << 24) as f32
    };
    let name = "auto against the random drive, a new track a minute";

    let mut fields = Fields::new(gpu);
    let mut sim = Sim::with(gpu, Tuning::from_env(), Mode::Jets);
    sim.set_trail_colour(roxr_ember::theme::TrailColour::Note);
    sim.set_beat(1.0);
    sim.set_sparks(1.0);
    let mut auto = Auto::new(Mode::Jets);
    let mut shown = vec![Mode::Jets];
    let mut changes = Vec::new();

    let start = Instant::now();
    let (mut clock, mut next, mut step) = (0.0f32, 10.0f32, 0u32);
    let (mut track, mut paused) = (0u32, false);
    let mut tone = [0.0f32; roxr_ember::drive::TONES];
    while clock < seconds {
        let dt = 1.0 / 120.0 + random() * (1.0 / 30.0 - 1.0 / 120.0);

        // A minute a track, its seed its number, calm and dense by turns
        // through the moods between.
        let now_track = (clock / 60.0) as u32;
        let new_track = now_track != track;
        if new_track {
            track = now_track;
            auto.seed(u64::from(track) * 7919);
        }
        let mood = [0.1, 0.9, 0.4, 0.75, 0.2, 1.0, 0.55][track as usize % 7];
        // Twenty seconds' pause in the third minute.
        let pausing = (150.0..170.0).contains(&clock);
        if pausing != paused {
            paused = pausing;
            println!(
                "{name} at {clock:5.1} s: {}",
                if paused { "paused" } else { "playing" }
            );
        }

        let mut drive = random_drive(step, &mut random);
        drive.playing = Some(!paused);
        // The spectrum about the mood's fullness, flickering as busily as
        // the mood is dense: a band's jitter of `a` a step climbs `a / 6` a
        // step on average, so this climbs 0.4 to 1.8 a second.
        let jitter = (0.4 + 1.4 * mood) * 6.0 * dt;
        for band in &mut tone {
            *band = 0.15 + 0.5 * mood + jitter * random();
        }
        drive.heard = Hearing {
            loudness: 0.4 + 0.5 * mood + 0.1 * random(),
            tone,
            beat: random() < 6.0 * mood * dt,
        };
        let heard = Heard {
            playing: !paused,
            hearing: drive.heard,
            track: new_track,
        };
        let before = auto.scene();
        if let Some(scene) = auto.step(&heard, dt) {
            assert!(!paused, "{name}: changed while paused");
            assert_ne!(scene, before, "{name}: changed to the scene it was on");
            sim.set_mode(scene);
            changes.push((clock, scene));
            if !shown.contains(&scene) {
                shown.push(scene);
            }
        }

        sim.step(&mut fields, &drive, dt);
        clock += dt;
        step += 1;

        if clock >= next || clock >= seconds {
            next += 10.0;
            let smoke = read_volume(gpu, fields.smoke.read());
            let velocity = read_volume(gpu, fields.velocity.read());
            let stats = Stats::of(&smoke, &velocity, &read_particles(gpu, &fields));
            assert!(stats.finite, "{name}: not finite at {clock:.1} s");
            println!("{name} at {clock:5.1} s, {}: {stats}", sim.mode().name());
        }
    }

    // Every change came after the floor, or after the track floor on a
    // new track.
    for pair in changes.windows(2) {
        let held = pair[1].0 - pair[0].0;
        assert!(
            held >= roxr_ember::auto::TRACK_FLOOR - 0.1,
            "{name}: {held:.1} s on {:?}",
            pair[0].1
        );
    }
    let list: Vec<String> = changes
        .iter()
        .map(|(at, mode)| format!("{at:.0} {}", mode.name()))
        .collect();
    println!(
        "{name}: {step} steps, {seconds} s simulated in {:.1} s, {} changes: {}",
        start.elapsed().as_secs_f64(),
        changes.len(),
        list.join(", ")
    );
    assert_eq!(
        shown.len(),
        roxr_ember::auto::SCENES.len(),
        "{name}: only {:?} shown",
        shown
    );
}

/// Every signal at random, the spectrum's slices and their notes too, for
/// the switching runs.
fn random_drive(i: u32, r: &mut dyn FnMut() -> f32) -> Drive {
    let mut energy = [0.0; roxr_ember::mode::MAX_JETS];
    let mut pitch = [0.0; roxr_ember::mode::MAX_JETS];
    for (e, p) in energy.iter_mut().zip(&mut pitch) {
        *e = r();
        *p = 2.0 * r() - 1.0;
    }
    Drive {
        low: r(),
        mid: r(),
        high: r(),
        level: r(),
        open: r(),
        pulse: r(),
        high_pulse: r(),
        jets: Some(roxr_ember::drive::Jets {
            count: roxr_ember::mode::MAX_JETS,
            energy,
            pitch,
        }),
        phase: i as f32 * 0.02 * r(),
        ..Default::default()
    }
}

/// Every extreme held for `seconds` of simulated time each, the step
/// jittering between 120 and 30 a second, with the bounds checked every
/// ten simulated seconds. A flare every other step holds the expansion,
/// the swirl's kick and the stirring at their most. Every mode runs, and a
/// last run switches between them every five seconds, as a mode changed
/// while Ember runs would. The runs named with the pointer click, stir, turn
/// and zoom at random through the camera and the hand as rox's lines would.
fn stress(gpu: &Gpu, seconds: f32) {
    let full = Drive {
        low: 1.0,
        mid: 1.0,
        high: 1.0,
        level: 1.0,
        open: 1.0,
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
    let scenarios: Vec<(&str, Mode, Script)> = vec![
        (
            "full, pulse held at 1",
            Mode::Jets,
            Box::new(move |_, _| full),
        ),
        (
            "full, pulse 1 every other step",
            Mode::Jets,
            Box::new(move |i, _| Drive {
                pulse: if i.is_multiple_of(2) { 1.0 } else { 0.0 },
                ..full
            }),
        ),
        (
            "random every step",
            Mode::Jets,
            Box::new(|i, r| Drive {
                low: r(),
                mid: r(),
                high: r(),
                level: r(),
                open: r(),
                pulse: r(),
                phase: i as f32 * 0.02 * r(),
                ..Default::default()
            }),
        ),
        ("rest", Mode::Jets, Box::new(|_, _| Drive::default())),
        (
            "row mode, full, pulse 1 every other step",
            Mode::Row,
            Box::new(move |i, _| Drive {
                pulse: if i.is_multiple_of(2) { 1.0 } else { 0.0 },
                ..full
            }),
        ),
        (
            "ribbons, full, pulse 1 every other step",
            Mode::Ribbons,
            Box::new(move |i, _| Drive {
                pulse: if i.is_multiple_of(2) { 1.0 } else { 0.0 },
                high_pulse: if i.is_multiple_of(3) { 1.0 } else { 0.0 },
                ..full
            }),
        ),
        (
            "rings, full, pulse 1 every other step",
            Mode::Rings,
            Box::new(move |i, _| Drive {
                pulse: if i.is_multiple_of(2) { 1.0 } else { 0.0 },
                high_pulse: if i.is_multiple_of(3) { 1.0 } else { 0.0 },
                ..full
            }),
        ),
        (
            "head, full, pulse 1 every other step",
            Mode::Head,
            Box::new(move |i, _| Drive {
                pulse: if i.is_multiple_of(2) { 1.0 } else { 0.0 },
                high_pulse: if i.is_multiple_of(3) { 1.0 } else { 0.0 },
                ..full
            }),
        ),
        (
            "ink, full, pulse 1 every other step",
            Mode::Ink,
            Box::new(move |i, _| Drive {
                pulse: if i.is_multiple_of(2) { 1.0 } else { 0.0 },
                high_pulse: if i.is_multiple_of(3) { 1.0 } else { 0.0 },
                ..full
            }),
        ),
        (
            "blasts, full, pulse 1 every other step",
            Mode::Blasts,
            Box::new(move |i, _| Drive {
                pulse: if i.is_multiple_of(2) { 1.0 } else { 0.0 },
                high_pulse: if i.is_multiple_of(3) { 1.0 } else { 0.0 },
                ..full
            }),
        ),
        (
            "jets wormhole, features on, full, pulse 1 every other step",
            Mode::Jets,
            Box::new(move |i, _| Drive {
                pulse: if i.is_multiple_of(2) { 1.0 } else { 0.0 },
                high_pulse: if i.is_multiple_of(3) { 1.0 } else { 0.0 },
                ..full
            }),
        ),
        (
            "vortex, features on, full, pulse 1 every other step",
            Mode::Vortex,
            Box::new(move |i, _| Drive {
                pulse: if i.is_multiple_of(2) { 1.0 } else { 0.0 },
                high_pulse: if i.is_multiple_of(3) { 1.0 } else { 0.0 },
                ..full
            }),
        ),
        (
            "ribbons, features on, full, pulse 1 every other step",
            Mode::Ribbons,
            Box::new(move |i, _| Drive {
                pulse: if i.is_multiple_of(2) { 1.0 } else { 0.0 },
                high_pulse: if i.is_multiple_of(3) { 1.0 } else { 0.0 },
                ..full
            }),
        ),
        (
            "row, features on, random every step",
            Mode::Row,
            Box::new(random_drive),
        ),
        (
            "vortex, features on, rest",
            Mode::Vortex,
            Box::new(|_, _| Drive::default()),
        ),
        (
            "every mode in turn, features on, switched every 5 s, random",
            Mode::Jets,
            Box::new(random_drive),
        ),
        (
            "every mode in turn, switched every 5 s, random",
            Mode::Jets,
            Box::new(random_drive),
        ),
        (
            "rings and every other mode by turns, switched every 5 s, random",
            Mode::Rings,
            Box::new(random_drive),
        ),
        (
            "every mode in turn, features on, pointer clicking and stirring, switched every 5 s, random",
            Mode::Jets,
            Box::new(random_drive),
        ),
        (
            "row, features on, pointer held stirring and clicking, full, pulse 1 every other step",
            Mode::Row,
            Box::new(move |i, _| Drive {
                pulse: if i.is_multiple_of(2) { 1.0 } else { 0.0 },
                ..full
            }),
        ),
        (
            "ribbons, features on, pointer held stirring and clicking, random every step",
            Mode::Ribbons,
            Box::new(random_drive),
        ),
        (
            "loom, features on, pointer held stirring and clicking, full, pulse 1 every other step",
            Mode::Loom,
            Box::new(move |i, _| Drive {
                pulse: if i.is_multiple_of(2) { 1.0 } else { 0.0 },
                high_pulse: if i.is_multiple_of(3) { 1.0 } else { 0.0 },
                ..full
            }),
        ),
        (
            "loom, features on, pointer held stirring and clicking, random every step",
            Mode::Loom,
            Box::new(random_drive),
        ),
        (
            "circuit, features on, pointer held stirring and clicking, full, pulse 1 every other step",
            Mode::Circuit,
            Box::new(move |i, _| Drive {
                pulse: if i.is_multiple_of(2) { 1.0 } else { 0.0 },
                high_pulse: if i.is_multiple_of(3) { 1.0 } else { 0.0 },
                ..full
            }),
        ),
        (
            "circuit, features on, pointer held stirring and clicking, random every step",
            Mode::Circuit,
            Box::new(random_drive),
        ),
        (
            "fibres, features on, pointer held stirring and clicking, full, pulse 1 every other step",
            Mode::Fibres,
            Box::new(move |i, _| Drive {
                pulse: if i.is_multiple_of(2) { 1.0 } else { 0.0 },
                high_pulse: if i.is_multiple_of(3) { 1.0 } else { 0.0 },
                ..full
            }),
        ),
        (
            "fibres, features on, pointer held stirring and clicking, random every step",
            Mode::Fibres,
            Box::new(random_drive),
        ),
        (
            "circuit, features on, rest",
            Mode::Circuit,
            Box::new(|_, _| Drive::default()),
        ),
        (
            "fibres, features on, rest",
            Mode::Fibres,
            Box::new(|_, _| Drive::default()),
        ),
    ];

    // The rings handed to and from every other mode: rings, jets, rings,
    // row, and so on, so each switch either way is run.
    let by_turns: Vec<Mode> = Mode::ALL
        .into_iter()
        .filter(|&m| m != Mode::Rings)
        .flat_map(|m| [Mode::Rings, m])
        .collect();

    for (name, mode, mut script) in scenarios {
        let mut fields = Fields::new(gpu);
        let mut sim = Sim::with(gpu, Tuning::from_env(), mode);
        // The settings a sim doesn't start with, at their strongest: trails
        // by note, the beat pulse at its top and sparks at their most.
        if name.contains("features on") {
            sim.set_trail_colour(roxr_ember::theme::TrailColour::Note);
            sim.set_beat(2.0);
            sim.set_sparks(2.0);
            sim.set_persistence(4.0);
        }
        // The pointer, for the runs that have it: a camera to see through
        // and the hand it drives.
        let pointer = name.contains("pointer");
        let mut camera = roxr_ember::camera::Camera::with_view(16.0 / 9.0, mode.view());
        let mut hand = roxr_ember::hand::Hand::default();

        let start = Instant::now();
        let (mut clock, mut next, mut step) = (0.0f32, 10.0f32, 0u32);
        let mut worst_fill = 0.0f64;

        let order: &[Mode] = if name.starts_with("every mode") {
            &Mode::ALL
        } else if name.starts_with("rings and") {
            &by_turns
        } else {
            &[]
        };
        while clock < seconds {
            if !order.is_empty() {
                let turn = order[(clock / 5.0) as usize % order.len()];
                if sim.mode() != turn {
                    sim.set_mode(turn);
                }
            }
            let dt = 1.0 / 120.0 + random() * (1.0 / 30.0 - 1.0 / 120.0);
            let mut drive = script(step, &mut random);
            if pointer {
                // Anywhere over the picture and a little past it, a click
                // every fourth step, the left held most of the time and
                // jumping across the picture, a camera drag now and then and
                // scroll both ways.
                let at = [1.2 * random() - 0.1, 1.2 * random() - 0.1];
                drive.pointer = Some(at);
                drive.poke = step.is_multiple_of(4).then_some(at);
                drive.stir = random() < 0.8;
                drive.orbit = random() < 0.1;
                drive.scroll = 12.0 * random() - 6.0;
                drive.reset = random() < 0.02;
                camera.set_view(sim.mode().view());
                camera.update(&drive, dt);
                sim.touch(hand.update(&drive, &camera, dt));
            }
            sim.step(&mut fields, &drive, dt);
            clock += dt;
            step += 1;

            if clock >= next || clock >= seconds {
                next += 10.0;
                let smoke = read_volume(gpu, fields.smoke.read());
                let velocity = read_volume(gpu, fields.velocity.read());
                let stats = Stats::of(&smoke, &velocity, &read_particles(gpu, &fields));
                assert!(stats.finite, "{name}: not finite at {clock:.1} s");
                worst_fill = worst_fill.max(stats.fill);
                println!("{name} at {clock:5.1} s: {stats}");
            }
        }

        println!(
            "{name}: {step} steps, {seconds} s simulated in {:.1} s, {} flares, worst fill {worst_fill:.4}",
            start.elapsed().as_secs_f64(),
            sim.fired()
        );
    }
}
