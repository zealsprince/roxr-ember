//! Draws stills of the scene without rox: runs the simulation and the draw
//! through a scripted drive (rest, the low band up, a pulse as it fires and
//! a few frames after) and writes each as a binary PPM. Run it with
//! `cargo run --release --example still -- [width height [dir]]`; the
//! default is 1920x1080 into the current directory.

#![allow(dead_code, reason = "the binary's modules, of which this uses a part")]

#[path = "../src/camera.rs"]
mod camera;
#[path = "../src/drive.rs"]
mod drive;
#[path = "../src/fields.rs"]
mod fields;
#[path = "../src/frames.rs"]
mod frames;
#[path = "../src/gpu.rs"]
mod gpu;
#[path = "../src/readback.rs"]
mod readback;
#[path = "../src/render.rs"]
mod render;
#[path = "../src/sim.rs"]
mod sim;

use std::path::{Path, PathBuf};

use camera::Camera;
use drive::Drive;
use fields::Fields;
use gpu::Gpu;
use readback::padded_row;
use render::Render;
use sim::Sim;

const DT: f32 = 1.0 / 60.0;

/// What the music does, frame by frame, and the frames that are saved.
fn script(frame: u32, phase: f32) -> (Drive, Option<&'static str>) {
    let bass = Drive {
        low: 0.8,
        mid: 0.4,
        high: 0.3,
        level: 0.6,
        phase,
        ..Drive::default()
    };

    match frame {
        0..180 => (Drive::default(), (frame == 179).then_some("rest")),
        180..300 => (bass, (frame == 299).then_some("bass")),
        300 => (Drive { pulse: 1.0, ..bass }, Some("pulse")),
        _ => (bass, (frame == 305).then_some("pulse-old")),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let width = args.first().and_then(|a| a.parse().ok()).unwrap_or(1920);
    let height = args.get(1).and_then(|a| a.parse().ok()).unwrap_or(1080);
    let dir = PathBuf::from(args.get(2).map_or(".", String::as_str));

    let (gpu, name) = Gpu::new().expect("a GPU");
    println!("{name}, {width}x{height}");

    let mut fields = Fields::new(&gpu);
    let mut sim = Sim::new(&gpu);
    let mut render = Render::new(&gpu, width, height);
    let mut camera = Camera::new(width as f32 / height as f32);
    // Two minutes into a song, so whatever the phase winds up shows.
    let mut phase = 120.0;

    for frame in 0..306 {
        let (drive, save) = script(frame, phase);
        phase += DT * if drive.low > 0.0 { 1.0 } else { 0.0 };

        camera.update(&drive, DT);
        sim.step(&mut fields, &drive, DT);
        let emitters: Vec<_> = sim
            .emitters()
            .iter()
            .map(|e| (e.direction, e.heat))
            .collect();
        render.set_emitters(&emitters);
        let buffer = render.draw(&fields, &drive, &camera);

        let pixels = read(&gpu, buffer, width, height);
        if let Some(name) = save {
            let path = dir.join(format!("{name}-{width}x{height}.ppm"));
            write_ppm(&path, width, height, &pixels);
            println!("{}", path.display());
        }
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

fn write_ppm(path: &Path, width: u32, height: u32, rgba: &[u8]) {
    let mut bytes = format!("P6\n{width} {height}\n255\n").into_bytes();
    for pixel in rgba.as_chunks::<4>().0 {
        assert_eq!(pixel[3], 255, "a pixel isn't opaque");
        bytes.extend_from_slice(&pixel[..3]);
    }
    std::fs::write(path, bytes).expect("write the still");
}
