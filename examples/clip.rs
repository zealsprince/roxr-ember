//! Renders the scene without rox through a scripted piece of music, frame by
//! frame, so its motion can be watched. The script is written as rox would
//! send it: a pool line and one signals line a frame, with an onset that
//! rings and decays the way rox's does, and nothing at all once the music
//! has stopped for a second. Those lines go through Ember's own wire mapper,
//! easing included, so what's drawn is what rox would get.
//!
//! `cargo run --release --example clip -- <script> [width height] [options]`
//!
//! - `--video`: raw rgb24 frames on stdout, for `ffmpeg -f rawvideo`.
//! - `--every K`: only every Kth frame goes out, so 2 makes 30 fps.
//! - `--stills DIR t1,t2,...`: a binary PPM at each of those seconds.
//!
//! The scripts are `show` (rest, a pad, a build, a drop, sparse hits, then
//! the music stops), `kick` (a 120 bpm kick train between rests), `drag`
//! (the camera dragged across and up, then let go) and `idle` (no music at
//! all). A line a second goes to stderr with the drive the mapper made.
//! `--mode NAME` picks the mode.

use std::io::Write;
use std::path::{Path, PathBuf};

use roxr_ember::camera::Camera;
use roxr_ember::fields::Fields;
use roxr_ember::gpu::Gpu;
use roxr_ember::mode::Mode;
use roxr_ember::readback::padded_row;
use roxr_ember::render::Render;
use roxr_ember::sim::{Sim, Tuning};
use roxr_ember::theme::Look;
use roxr_ember::wire::{Mapper, PoolEntry};

const DT: f32 = 1.0 / 60.0;

/// The pool the script's values are in: the five signals Ember wants.
const POOL: [&str; 5] = [
    "band 30-120 Hz",
    "band 250-2000 Hz",
    "band 2000-8000 Hz",
    "level",
    "onset 30-120 Hz",
];

/// How fast rox's onset at its default smoothing falls, a rate a second.
const ONSET_DECAY: f32 = 7.8;

/// One frame of the script: the raw values in pool order without the onset,
/// whether a hit lands this frame and how hard, and the pointer.
struct Moment {
    values: Option<[f32; 4]>,
    hit: f32,
    pointer: Option<([f32; 2], bool)>,
}

impl Moment {
    fn music(values: [f32; 4], hit: f32) -> Moment {
        Moment {
            values: Some(values),
            hit,
            pointer: None,
        }
    }

    fn silent() -> Moment {
        Moment {
            values: None,
            hit: 0.0,
            pointer: None,
        }
    }
}

/// A beat clock: 1 on the frame a beat lands, else 0.
fn beat(t: f32, bpm: f32, offset: f32) -> bool {
    let period = 60.0 / bpm;
    let at = (t - offset).rem_euclid(period);
    at < DT
}

/// A decaying envelope since the last beat, 1 on it.
fn since_beat(t: f32, bpm: f32, offset: f32, tau: f32) -> f32 {
    let period = 60.0 / bpm;
    (-(t - offset).rem_euclid(period) / tau).exp()
}

fn ramp(t: f32, from: f32, to: f32) -> f32 {
    ((t - from) / (to - from)).clamp(0.0, 1.0)
}

/// A small deterministic wobble, so held values aren't dead flat as no real
/// signal is.
fn wobble(t: f32, seed: f32) -> f32 {
    0.03 * ((t * 3.1 + seed).sin() + 0.6 * (t * 7.3 + seed * 2.0).sin())
}

/// Rest 4 s, a pad 6 s, a build 8 s, a drop 8 s, sparse hits 6 s, stopped 8 s.
fn show(t: f32) -> Moment {
    match t {
        t if t < 4.0 => Moment::silent(),

        // A pad: no transients, the bands swell slowly.
        t if t < 10.0 => {
            let swell = ramp(t, 4.0, 7.0);
            Moment::music(
                [
                    0.25 + 0.2 * swell + wobble(t, 1.0),
                    0.35 + 0.25 * swell + wobble(t, 2.0),
                    0.15 + 0.1 * swell + wobble(t, 3.0),
                    0.3 + 0.2 * swell + wobble(t, 4.0),
                ],
                0.0,
            )
        }

        // A build: everything climbs, and the hits come faster and harder.
        t if t < 18.0 => {
            let up = ramp(t, 10.0, 18.0);
            let bpm = 60.0 + 180.0 * up * up;
            let kick = since_beat(t, bpm, 10.0, 0.12);
            let hit = if beat(t, bpm, 10.0) {
                0.4 + 0.6 * up
            } else {
                0.0
            };
            Moment::music(
                [
                    0.2 + 0.4 * up + 0.3 * up * kick + wobble(t, 1.0),
                    0.3 + 0.4 * up + wobble(t, 2.0),
                    0.1 + 0.6 * up * up + wobble(t, 3.0),
                    0.3 + 0.5 * up + 0.1 * kick + wobble(t, 4.0),
                ],
                hit,
            )
        }

        // The drop: a full 120 bpm four on the floor with hats between.
        t if t < 26.0 => {
            let kick = since_beat(t, 120.0, 18.0, 0.15);
            let hat = since_beat(t, 120.0, 18.25, 0.05);
            let hit = if beat(t, 120.0, 18.0) { 1.0 } else { 0.0 };
            Moment::music(
                [
                    0.5 + 0.45 * kick + wobble(t, 1.0),
                    0.6 + 0.1 * kick + wobble(t, 2.0),
                    0.45 + 0.3 * hat + wobble(t, 3.0),
                    0.7 + 0.25 * kick + wobble(t, 4.0),
                ],
                hit,
            )
        }

        // Sparse hits over near silence.
        t if t < 32.0 => {
            let hits = [26.5, 28.0, 28.4, 30.3];
            let since = hits
                .iter()
                .filter(|&&h| t >= h)
                .map(|h| t - h)
                .fold(f32::MAX, f32::min);
            let kick = (-since / 0.2).exp();
            let hit = if since < DT { 0.9 } else { 0.0 };
            Moment::music(
                [
                    0.08 + 0.8 * kick,
                    0.1 + 0.2 * kick,
                    0.05 + 0.1 * kick,
                    0.1 + 0.6 * kick,
                ],
                hit,
            )
        }

        // Stopped: rox lets the values settle to nothing over a second, then
        // sends no more.
        t if t < 33.0 => {
            let left = (-(t - 32.0) * 5.7).exp();
            Moment::music([0.1 * left, 0.12 * left, 0.06 * left, 0.12 * left], 0.0)
        }
        _ => Moment::silent(),
    }
}

/// Rest 3 s, a 120 bpm kick train 10 s, rest 5 s.
fn kick(t: f32) -> Moment {
    if !(3.0..13.0).contains(&t) {
        return Moment::silent();
    }

    let kick = since_beat(t, 120.0, 3.0, 0.15);
    let hit = if beat(t, 120.0, 3.0) { 1.0 } else { 0.0 };
    Moment::music(
        [
            0.3 + 0.6 * kick + wobble(t, 1.0),
            0.35 + wobble(t, 2.0),
            0.25 + wobble(t, 3.0),
            0.4 + 0.4 * kick + wobble(t, 4.0),
        ],
        hit,
    )
}

/// At rest, a camera button pressed and dragged right over two seconds, then up
/// over one, then let go.
fn drag(t: f32) -> Moment {
    let pointer = match t {
        t if t < 2.0 => None,
        t if t < 4.0 => Some(([0.3 + 0.4 * ramp(t, 2.0, 4.0), 0.5], true)),
        t if t < 5.0 => Some(([0.7, 0.5 - 0.3 * ramp(t, 4.0, 5.0)], true)),
        _ => Some(([0.7, 0.2], false)),
    };

    Moment {
        pointer,
        ..kick(t + 3.0)
    }
}

/// Nothing playing, for the scene at rest.
fn idle(_: f32) -> Moment {
    Moment::silent()
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let script_name = args.first().map_or("show", String::as_str).to_string();
    let numbers: Vec<u32> = args.iter().filter_map(|a| a.parse().ok()).collect();
    let width = numbers.first().copied().unwrap_or(960);
    let height = numbers.get(1).copied().unwrap_or(540);
    let video = args.iter().any(|a| a == "--video");
    let every = args
        .iter()
        .position(|a| a == "--every")
        .and_then(|i| args.get(i + 1)?.parse().ok())
        .unwrap_or(1u32)
        .max(1);
    let stills: Option<(PathBuf, Vec<f32>)> = args.iter().position(|a| a == "--stills").map(|i| {
        let dir = PathBuf::from(&args[i + 1]);
        let times = args[i + 2]
            .split(',')
            .filter_map(|t| t.parse().ok())
            .collect();
        (dir, times)
    });

    let (script, seconds): (fn(f32) -> Moment, f32) = match script_name.as_str() {
        "show" => (show, 40.0),
        "kick" => (kick, 18.0),
        "drag" => (drag, 9.0),
        "idle" => (idle, 20.0),
        other => panic!("no script {other}"),
    };

    let (gpu, name) = Gpu::new().expect("a GPU");
    eprintln!("{name}, {width}x{height}, {script_name}");

    let mode = args
        .iter()
        .position(|a| a == "--mode")
        .and_then(|i| Mode::from_name(args.get(i + 1)?))
        .unwrap_or_default();
    let mut fields = Fields::new(&gpu);
    let mut sim = Sim::with(&gpu, Tuning::from_env(), mode);
    let mut render = Render::new(&gpu, width, height);
    render.set_mode(sim.mode());
    let look = Look::own(mode);
    sim.set_look(&look);
    render.set_look(&look);
    let mut camera = Camera::with_view(width as f32 / height as f32, mode.view());
    let mut mapper = Mapper::default();
    mapper.set_jets(mode.jets());
    let entries: Vec<PoolEntry> = POOL
        .iter()
        .map(|name| PoolEntry {
            name: name.to_string(),
            ..PoolEntry::default()
        })
        .collect();
    mapper.pool(&entries);

    let mut out = std::io::BufWriter::new(std::io::stdout().lock());
    let mut onset = 0.0f32;
    let mut saved = 0;
    let frames = (seconds / DT).round() as u32;

    for frame in 0..frames {
        let t = frame as f32 * DT;
        let moment = script(t);

        // rox's onset: a hit sets it, then it falls at its rate.
        onset -= onset * (ONSET_DECAY * DT).min(1.0);
        onset = onset.max(moment.hit);
        if let Some([low, mid, high, level]) = moment.values {
            let values = vec![low, mid, high, level, onset];
            mapper.signals(values.into_iter().map(|v| v.clamp(0.0, 1.0)).collect(), t);
        }

        let mut drive = mapper.take(DT);
        if let Some((pointer, pressed)) = moment.pointer {
            drive.pointer = Some(pointer);
            drive.orbit = pressed;
        }

        camera.update(&drive, DT);
        sim.step(&mut fields, &drive, DT);
        render.set_emitters(sim.emitters());
        render.set_focus(sim.focus());
        if let Some(focus) = sim.focus() {
            camera.follow(focus.centre);
        }
        let buffer = render.draw(&fields, &drive, &camera);

        let want_still = stills
            .as_ref()
            .is_some_and(|(_, times)| times.get(saved).is_some_and(|&at| t + 0.5 * DT >= at));
        let want_video = video && frame.is_multiple_of(every);
        if want_still || want_video {
            let pixels = read(&gpu, buffer, width, height);
            if want_video {
                for pixel in pixels.as_chunks::<4>().0 {
                    out.write_all(&pixel[..3]).expect("stdout");
                }
            }
            if want_still && let Some((dir, times)) = &stills {
                let path = dir.join(format!("{script_name}-{:05.2}s.ppm", times[saved]));
                write_ppm(&path, width, height, &pixels);
                eprintln!("{}", path.display());
                saved += 1;
            }
        } else {
            // Waits for the GPU, so the frames don't queue up unbounded.
            gpu.device
                .poll(wgpu::PollType::wait_indefinitely())
                .expect("poll");
        }

        if frame % 60 == 0 {
            eprintln!(
                "{t:5.1} s: low {:.2} mid {:.2} high {:.2} level {:.2} pulse {:.2}",
                drive.low, drive.mid, drive.high, drive.level, drive.pulse
            );
        }
    }
    out.flush().expect("stdout");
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
        bytes.extend_from_slice(&pixel[..3]);
    }
    std::fs::write(path, bytes).expect("write the still");
}
