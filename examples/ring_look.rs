//! Measures how the rings scene reads as a picture: where the image burns
//! to white, how much colour it keeps, how many ribbons lie on each pixel
//! round the orb's limb, and where the gas goes once it's left the orb.
//!
//! `cargo run --release --example ring_look -- [--kicks] [width height]`
//!
//! It runs the rings through the same steady drive `ring_flow` uses,
//! loud and quiet bands side by side, draws it from the scene's own camera
//! in Ember's own colours and samples five frames a second apart once the
//! gas has filled in. Each table is by distance from the orb's centre on
//! screen, in the orb's radii there.
//!
//! - white: the share of lit pixels whose every channel is at 235 or more.
//! - chroma: the lit pixels' mean spread between their brightest and dimmest
//!   channel, 0 grey to 255 a pure primary.
//! - count: the particles on a pixel, each weighted by its brightness, the
//!   sum the draw's density image holds before its streaks and blur.
//! - bands: how many of the six bands put at least a tenth of that pixel's
//!   count there, over the pixels with any count.
//!
//! The last table is the particles more than one and a half radii out, by
//! latitude round the swirl's axis, with their share and mean radial and
//! along-axis speed: where the gas that leaves the orb goes.

use glam::{Vec3, Vec4Swizzles};
use roxr_ember::camera::Camera;
use roxr_ember::drive::{Drive, Jets};
use roxr_ember::fields::Fields;
use roxr_ember::gpu::Gpu;
use roxr_ember::mode::{MAX_JETS, Mode};
use roxr_ember::readback::padded_row;
use roxr_ember::render::Render;
use roxr_ember::sim::{Sim, Tuning, read_particles};
use roxr_ember::theme::{Look, oklab};

const DT: f32 = 1.0 / 60.0;

/// The same loud and quiet bands as `ring_flow`.
const BANDS: [f32; 6] = [0.9, 0.3, 0.8, 0.2, 0.7, 0.4];

/// Steps before the first sample, and between samples.
const WARMUP: u32 = 480;
const EVERY: u32 = 60;
const SAMPLES: u32 = 5;

/// The screen's rings round the orb, in its radii there.
const RINGS: [f32; 6] = [0.0, 0.9, 1.0, 1.3, 2.0, 3.0];

/// The latitudes the far gas is binned by, in degrees, south to north.
const LATITUDES: [f32; 7] = [-90.0, -50.0, -25.0, -8.0, 8.0, 25.0, 50.0];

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

#[derive(Default, Clone, Copy)]
struct Ring {
    lit: f64,
    white: f64,
    chroma: f64,
    covered: f64,
    count: f64,
    bands: f64,
}

#[derive(Default, Clone, Copy)]
struct Far {
    weight: f64,
    radial: f64,
    along: f64,
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let kicks = args.iter().any(|a| a == "--kicks");
    let numbers: Vec<u32> = args.iter().filter_map(|a| a.parse().ok()).collect();
    let width = numbers.first().copied().unwrap_or(960);
    let height = numbers.get(1).copied().unwrap_or(540);

    let (gpu, name) = Gpu::new().expect("a GPU");
    println!("{name}, {width}x{height}, kicks {kicks}");

    let mode = Mode::Rings;
    let mut fields = Fields::new(&gpu);
    let mut sim = Sim::with_mode(&gpu, mode);
    sim.tune(custom);
    let mut render = Render::new(&gpu, width, height);
    render.set_mode(mode);
    let look = Look::own(mode);
    sim.set_look(&look);
    render.set_look(&look);
    let mut camera = Camera::with_view(width as f32 / height as f32, mode.view());

    // Each band's colour as the particles carry it, to tell them apart.
    let band_ab: Vec<(f32, f32)> = (0..BANDS.len())
        .map(|k| {
            let lab = oklab(look.jet((k as f32 + 0.5) / BANDS.len() as f32));
            (lab.y, lab.z)
        })
        .collect();

    let mut rings = [Ring::default(); RINGS.len()];
    let mut far = [Far::default(); LATITUDES.len()];
    let mut far_total = 0.0f64;
    // Each band's latitude near the orb: weight, sum, sum of squares.
    let mut near = [[0.0f64; 3]; 6];
    let pixels = (width * height) as usize;

    for step in 0..WARMUP + EVERY * (SAMPLES - 1) + 1 {
        let drive = drive(step, kicks);
        camera.update(&drive, DT);
        sim.step(&mut fields, &drive, DT);
        render.set_emitters(sim.emitters());
        render.set_focus(sim.focus());
        let buffer = render.draw(&fields, &drive, &camera);

        let sample = step >= WARMUP && (step - WARMUP).is_multiple_of(EVERY);
        if !sample {
            gpu.device
                .poll(wgpu::PollType::wait_indefinitely())
                .expect("poll");
            continue;
        }

        let image = read(&gpu, buffer, width, height);
        let particles = read_particles(&gpu, &fields);
        let radius = sim.radius();
        let axis = sim.axis();
        let view_projection = camera.view_projection();

        // The orb's centre and radius on screen, in pixels.
        let project = |p: Vec3| {
            let clip = view_projection * p.extend(1.0);
            let ndc = clip.xy() / clip.w;
            (
                (ndc.x * 0.5 + 0.5) * width as f32,
                (0.5 - ndc.y * 0.5) * height as f32,
            )
        };
        let (cx, cy) = project(Vec3::ZERO);
        let right = (camera.target - camera.eye).cross(camera.up).normalize();
        let (ex, ey) = project(right * radius);
        let orb_px = ((ex - cx).powi(2) + (ey - cy).powi(2)).sqrt();
        let ring_of = |x: f32, y: f32| {
            let d = ((x - cx).powi(2) + (y - cy).powi(2)).sqrt() / orb_px;
            RINGS.iter().rposition(|&r| d >= r).unwrap_or(0)
        };

        // The particles onto the pixels, by band, skipping those the orb
        // hides as the draw does.
        let mut count = vec![[0.0f32; 6]; pixels];
        for p in particles.iter().filter(|p| p.energy > 0.0) {
            let to = p.position - camera.eye;
            let far_d = to.length();
            let dir = to / far_d;
            let b = camera.eye.dot(dir);
            let h = b * b - (camera.eye.length_squared() - radius * radius);
            if h > 0.0 && -b - h.sqrt() < far_d {
                continue;
            }

            let (x, y) = project(p.position);
            if x < 0.0 || y < 0.0 || x >= width as f32 || y >= height as f32 {
                continue;
            }
            let band = band_ab
                .iter()
                .enumerate()
                .min_by(|a, b| {
                    let da = (a.1.0 - p.colour.x).powi(2) + (a.1.1 - p.colour.y).powi(2);
                    let db = (b.1.0 - p.colour.x).powi(2) + (b.1.1 - p.colour.y).powi(2);
                    da.total_cmp(&db)
                })
                .map_or(0, |(k, _)| k);
            count[y as usize * width as usize + x as usize][band] += p.energy;

            // Where the gas that left the orb goes, round the swirl's axis.
            let r = p.position.length();
            if r < 1.5 * radius {
                let latitude = f64::from((p.position.dot(axis) / r).asin().to_degrees());
                let weight = f64::from(p.energy);
                near[band][0] += weight;
                near[band][1] += weight * latitude;
                near[band][2] += weight * latitude * latitude;
            }
            if r > 1.5 * radius {
                let along = p.position.dot(axis);
                let latitude = (along / r).asin().to_degrees();
                let bin = LATITUDES.iter().rposition(|&l| latitude >= l).unwrap_or(0);
                let weight = f64::from(p.energy);
                far[bin].weight += weight;
                far[bin].radial += weight * f64::from(p.velocity.dot(p.position / r));
                far[bin].along += weight * f64::from(p.velocity.dot(axis));
                far_total += weight;
            }
        }

        for i in 0..pixels {
            let (x, y) = ((i % width as usize) as f32, (i / width as usize) as f32);
            let ring = &mut rings[ring_of(x + 0.5, y + 0.5)];

            let px = &image[4 * i..4 * i + 3];
            let (hi, lo) = (*px.iter().max().unwrap(), *px.iter().min().unwrap());
            if hi > 40 {
                ring.lit += 1.0;
                ring.chroma += f64::from(hi - lo);
                if lo >= 235 {
                    ring.white += 1.0;
                }
            }

            let total: f32 = count[i].iter().sum();
            if total > 0.0 {
                ring.covered += 1.0;
                ring.count += f64::from(total);
                ring.bands += count[i].iter().filter(|&&c| c >= 0.1 * total).count() as f64;
            }
        }
    }

    println!("By distance from the orb's centre on screen, in its radii:");
    println!("  ring       lit px   white  chroma   count/px  bands/px");
    for (i, ring) in rings.iter().enumerate() {
        let to = RINGS
            .get(i + 1)
            .map_or("    ".into(), |r| format!("{r:<4}"));
        let lit = ring.lit.max(1.0);
        let covered = ring.covered.max(1.0);
        println!(
            "  {:>3}-{}  {:>8.0}  {:>5.1}%  {:>6.1}  {:>9.2}  {:>8.2}",
            RINGS[i],
            to,
            ring.lit / f64::from(SAMPLES),
            100.0 * ring.white / lit,
            ring.chroma / lit,
            ring.count / covered,
            ring.bands / covered,
        );
    }

    println!("Each band's particles within 1.5 radii: latitude, mean and spread, degrees:");
    for (k, [w, sum, squares]) in near.iter().enumerate() {
        let w = w.max(1e-9);
        let mean = sum / w;
        let spread = (squares / w - mean * mean).max(0.0).sqrt();
        println!("  band {k}  {mean:>+6.1}  {spread:>5.1}");
    }

    println!("Particles past 1.5 radii, by latitude round the swirl's axis:");
    println!("  latitude     share   radial  along-axis (sides/s)");
    for (i, bin) in far.iter().enumerate() {
        let to = LATITUDES.get(i + 1).copied().unwrap_or(90.0);
        let w = bin.weight.max(1e-9);
        println!(
            "  {:>4} to {:>3}  {:>5.1}%  {:>+7.3}  {:>+7.3}",
            LATITUDES[i],
            to,
            100.0 * bin.weight / far_total.max(1e-9),
            bin.radial / w,
            bin.along / w,
        );
    }
}

/// Sets the tuning's fields `EMBER_TUNE` names, as `name=value,name=value`,
/// for trying a change before it goes in.
fn custom(t: &mut Tuning) {
    let Ok(pairs) = std::env::var("EMBER_TUNE") else {
        return;
    };
    for pair in pairs.split(',').filter(|p| !p.is_empty()) {
        let (name, value) = pair.split_once('=').expect("name=value");
        let value: f32 = value.parse().expect("a number");
        let field = match name {
            "latitude_hold" => &mut t.latitude_hold,
            "latitude_reach" => &mut t.latitude_reach,
            "orb_peel" => &mut t.orb_peel,
            "orb_shell" => &mut t.orb_shell,
            "turbulence" => &mut t.turbulence,
            "kick_turbulence" => &mut t.kick_turbulence,
            "particle_decay" => &mut t.particle_decay,
            "jet_width" => &mut t.jet_width,
            "jet_depth" => &mut t.jet_depth,
            "band_speed" => &mut t.band_speed,
            "swirl_grip" => &mut t.swirl_grip,
            "swirl_speed" => &mut t.swirl_speed,
            "mid_swirl" => &mut t.mid_swirl,
            "orb_grip" => &mut t.orb_grip,
            "cooling" => &mut t.cooling,
            other => panic!("no tuning field {other} here"),
        };
        *field = value;
    }
}

/// The frame's rgba rows, unpadded.
fn read(gpu: &Gpu, buffer: &wgpu::Buffer, width: u32, height: u32) -> Vec<u8> {
    let slice = buffer.slice(..);
    slice.map_async(wgpu::MapMode::Read, |result| result.expect("map"));
    gpu.device
        .poll(wgpu::PollType::wait_indefinitely())
        .expect("poll");

    let pixels = {
        let data = slice.get_mapped_range().expect("mapped");
        let row = (width * 4) as usize;
        data.chunks_exact(padded_row(width) as usize)
            .take(height as usize)
            .flat_map(|line| line[..row].to_vec())
            .collect()
    };
    buffer.unmap();
    pixels
}
