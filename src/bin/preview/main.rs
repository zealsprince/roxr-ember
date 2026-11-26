//! Ember without rox: a window showing the scene driven by an audio file
//! it plays and analyses itself, or by a synthetic piece with no file. The
//! analysis imitates the five signals rox would send (see `signals.rs`),
//! and they reach the scene through the renderer's own wire mapping.
//!
//! `--frames N --out DIR` renders N frames to numbered PPM images without
//! a window or a sound card, on a clock of its own, so the same command
//! works on any track. `--bursts` counts the bursts a track throws, with and
//! without Ember's own beat, without drawing anything.
//!
//! The scene takes its colours from `--cover`, or else from the track's own
//! embedded cover, the way the renderer takes them from rox's. It hears the
//! spectrum rox would lend, worked out from the same FFT, unless
//! `--no-spectrum` leaves it out.

mod art;
mod audio;
mod bursts;
mod scene;
mod signals;
mod window;

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use roxr_ember::gpu::Gpu;
use roxr_ember::readback::padded_row;

use audio::{Clock, Player, Track};
use scene::{DT, Scene, Setup};

const USAGE: &str = "usage: roxr-ember-preview [FILE] [--mute] [--no-audio-device] [LOOK]
       roxr-ember-preview [FILE] --frames N --out DIR [--size WxH] [--start SECONDS] [--every K] [LOOK]
       roxr-ember-preview FILE --bursts
       roxr-ember-preview FILE --bursts [--start SECONDS] [--frames N] [--mode MODE]
       roxr-ember-preview FILE --row SECONDS
LOOK:  [--cover IMAGE | --no-cover] [--palette #ACCENT,#HIGHLIGHT[,#BACKGROUND]] [--colours cover|palette|own]
       [--mode MODE] [--no-beat] [--no-spectrum] [--reduce peak|mean]
MODE:  jets|row|ribbons|head|ink";

/// What the command line asked for.
struct Options {
    file: Option<PathBuf>,
    cover: Option<PathBuf>,
    no_cover: bool,
    no_beat: bool,
    no_spectrum: bool,
    reduce: roxr_ember::slices::Reduce,
    colours: roxr_ember::theme::Colours,
    palette: Option<roxr_ember::theme::Palette>,
    mode: roxr_ember::mode::Mode,
    bursts: bool,
    row: Option<f64>,
    mute: bool,
    no_device: bool,
    frames: Option<u32>,
    out: Option<PathBuf>,
    size: (u32, u32),
    start: f64,
    every: u32,
}

fn options() -> Result<Options, String> {
    let mut options = Options {
        file: None,
        cover: None,
        no_cover: false,
        no_beat: false,
        no_spectrum: false,
        reduce: roxr_ember::slices::Reduce::default(),
        colours: roxr_ember::theme::Colours::Cover,
        palette: None,
        mode: roxr_ember::mode::Mode::Jets,
        bursts: false,
        row: None,
        mute: false,
        no_device: false,
        frames: None,
        out: None,
        size: (1280, 720),
        start: 0.0,
        every: 1,
    };

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let mut value = |name: &str| args.next().ok_or(format!("{name} needs a value"));
        match arg.as_str() {
            "--cover" => options.cover = Some(PathBuf::from(value("--cover")?)),
            "--no-cover" => options.no_cover = true,
            "--no-beat" => options.no_beat = true,
            "--no-spectrum" => options.no_spectrum = true,
            "--reduce" => {
                options.reduce = match value("--reduce")?.as_str() {
                    "peak" => roxr_ember::slices::Reduce::Peak,
                    "mean" => roxr_ember::slices::Reduce::Mean,
                    other => return Err(format!("--reduce is peak or mean, not {other}")),
                }
            }
            "--colours" => {
                let name = value("--colours")?;
                options.colours = roxr_ember::theme::Colours::from_name(&name)
                    .ok_or(format!("--colours is cover, palette or own, not {name}"))?;
            }
            "--palette" => options.palette = Some(palette(&value("--palette")?)?),
            "--mode" => {
                let name = value("--mode")?;
                options.mode = roxr_ember::mode::Mode::from_name(&name).ok_or(format!(
                    "--mode is one of {}, not {name}",
                    roxr_ember::mode::Mode::names()
                ))?;
            }
            "--bursts" => options.bursts = true,
            "--row" => options.row = Some(number(&value("--row")?)?),
            "--mute" => options.mute = true,
            "--no-audio-device" => options.no_device = true,
            "--frames" => options.frames = Some(number(&value("--frames")?)?),
            "--out" => options.out = Some(PathBuf::from(value("--out")?)),
            "--start" => options.start = number(&value("--start")?)?,
            "--every" => options.every = number::<u32>(&value("--every")?)?.max(1),
            "--size" => {
                let size = value("--size")?;
                let (w, h) = size.split_once('x').ok_or("--size is WxH")?;
                options.size = (number(w)?, number(h)?);
            }
            "-h" | "--help" => return Err(USAGE.into()),
            flag if flag.starts_with("--") => return Err(format!("no option {flag}\n{USAGE}")),
            file => options.file = Some(PathBuf::from(file)),
        }
    }

    let (w, h) = options.size;
    if !(16..=3840).contains(&w) || !(16..=2160).contains(&h) {
        return Err("--size runs from 16x16 to 3840x2160, as a render target's does".into());
    }
    if options.frames.is_some() != options.out.is_some() && !options.bursts {
        return Err(format!("--frames and --out go together\n{USAGE}"));
    }
    if (options.bursts || options.row.is_some()) && options.file.is_none() {
        return Err(format!("--bursts needs a file\n{USAGE}"));
    }
    if options.cover.is_some() && options.no_cover {
        return Err(format!("--cover and --no-cover don't go together\n{USAGE}"));
    }
    Ok(options)
}

/// A theme with this accent and highlight, standing in for the `palette`
/// line rox sends: dark, or on the background a third colour gives, which
/// is light when its lightness is over half.
fn palette(text: &str) -> Result<roxr_ember::theme::Palette, String> {
    let colours: Vec<_> = text.split(',').map(roxr_ember::theme::hex).collect();
    let bad = || format!("--palette is #accent,#highlight[,#background] as #rrggbb, not {text}");
    let (Some(Some(accent)), Some(Some(highlight))) = (colours.first(), colours.get(1)) else {
        return Err(bad());
    };
    let background = match colours.get(2) {
        Some(Some(background)) => *background,
        Some(None) => return Err(bad()),
        None => glam::Vec3::splat(0.006),
    };
    let dark = roxr_ember::theme::oklab(background).x < 0.5;

    Ok(roxr_ember::theme::Palette {
        background,
        text: glam::Vec3::splat(if dark { 0.5 } else { 0.02 }),
        accent: *accent,
        highlight: *highlight,
        dark,
        art_primary: None,
        art_secondary: None,
    })
}

fn number<T: std::str::FromStr>(text: &str) -> Result<T, String> {
    text.parse().map_err(|_| format!("{text} isn't a number"))
}

fn main() {
    if let Err(why) = run() {
        eprintln!("{why}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let options = options()?;

    let (track, embedded) = match &options.file {
        Some(path) => audio::decode(path)?,
        None => (audio::synthetic(), None),
    };
    let track = Arc::new(track);
    eprintln!(
        "{}: {:.1} s, {} Hz, {} channels",
        options
            .file
            .as_deref()
            .map_or("synthetic drive".into(), |p| p.display().to_string()),
        track.seconds(),
        track.rate,
        track.channels
    );

    if let Some(at) = options.row {
        let row = signals::row_at(&track, at);
        let values: Vec<String> = row.iter().map(|v| format!("{v:.4}")).collect();
        println!("{}", values.join(" "));
        return Ok(());
    }

    let setup = Setup {
        cover: None,
        beat: !options.no_beat,
        spectrum: !options.no_spectrum,
        reduce: options.reduce,
        colours: options.colours,
        palette: options.palette,
        mode: options.mode,
    };

    if options.bursts {
        let seconds = options.frames.map(|n| f64::from(n) * f64::from(DT));
        bursts::report(&track, setup, options.start, seconds);
        return Ok(());
    }
    let setup = Setup {
        cover: cover(&options, embedded)?,
        ..setup
    };

    if let (Some(frames), Some(out)) = (options.frames, &options.out) {
        return headless(&track, &options, setup, frames, out);
    }

    let clock = if options.no_device {
        Clock::wall()
    } else {
        Clock::Device(Player::start(track.clone(), options.mute)?)
    };

    eprintln!(
        "drag to orbit, space pauses the audio, R resets the smoke, M or 1 to 5 change the mode, Escape quits"
    );
    window::run(track, clock, setup)
}

/// The cover's hues: `--cover`'s image, or the track's own, or none.
fn cover(
    options: &Options,
    embedded: Option<Vec<u8>>,
) -> Result<Option<roxr_ember::theme::Hues>, String> {
    if options.no_cover {
        return Ok(None);
    }

    let (bytes, from) = match &options.cover {
        Some(path) => (
            std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?,
            path.display().to_string(),
        ),
        None => match embedded {
            Some(bytes) => (bytes, "the track's own cover".to_string()),
            None => return Ok(None),
        },
    };

    let square = art::square(&art::decode(&bytes)?);
    let hues = roxr_ember::theme::cover_hues(&square);
    match &hues {
        Some(hues) => {
            let degrees: Vec<String> = hues
                .iter()
                .map(|c| format!("{:.0}", c.h.to_degrees().rem_euclid(360.0)))
                .collect();
            eprintln!(
                "colours from {from}: hues [{}] degrees, strength {:.2}",
                degrees.join(" "),
                hues.strength
            );
        }
        None => eprintln!("{from} has no colour to take"),
    }
    Ok(hues)
}

/// Renders `frames` frames from `--start` to numbered PPM images in `out`,
/// on a clock that's the frame count. The scene runs up to five seconds
/// before the start first, so smoke from the music before it is there, and
/// the mapper hears up to thirty before that.
fn headless(
    track: &Track,
    options: &Options,
    setup: Setup,
    frames: u32,
    out: &Path,
) -> Result<(), String> {
    std::fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
    let (width, height) = options.size;

    let (gpu, name) = Gpu::new()?;
    eprintln!("{name}, {width}x{height}");
    let mut scene = Scene::new(&gpu, track, width, height, setup);

    // A file stops three seconds after it ends, long enough to watch the
    // scene settle.
    let frames = if track.looped {
        frames
    } else {
        let left = (track.seconds() - options.start + 3.0).max(0.0);
        frames.min((left / f64::from(DT)) as u32)
    };

    let warm = (options.start.min(5.0) / f64::from(DT)).round() as u32;
    let first = options.start - f64::from(warm) * f64::from(DT);

    // Up to thirty seconds before that the mapper listens alone, so a jet's
    // range is the music's and not the render's own start.
    let listen = (first.min(30.0) / f64::from(DT)).round() as u32;
    for step in 0..listen {
        scene.listen(track, first - f64::from(listen - step) * f64::from(DT));
    }
    let mut written = 0;
    let mut ranges = [(1.0f32, 0.0f32); 4];
    let started = Instant::now();
    // GPU milliseconds of the sim and the draw, and the readback's, summed
    // over the frames sampled, as the renderer's timing line reports them.
    let mut costs = [0.0f64; 4];
    let mut sampled = 0u32;

    for step in 0..warm + frames {
        let at = first + f64::from(step) * f64::from(DT);
        let drive = scene.step(track, Some(at), None, false);
        let buffer = scene.draw(&drive);

        let index = step.checked_sub(warm);
        let Some(index) = index.filter(|i| i.is_multiple_of(options.every)) else {
            gpu.device
                .poll(wgpu::PollType::wait_indefinitely())
                .map_err(|e| format!("GPU wait: {e}"))?;
            continue;
        };

        let (pixels, readback) = read(&gpu, buffer, width, height)?;
        written += 1;

        // Reading the timestamps maps a buffer, so not every frame.
        if index.is_multiple_of(30)
            && let (Some(sim), Some((draw, particles))) = scene.timings()
        {
            costs[0] += sim;
            costs[1] += draw;
            costs[2] += readback;
            costs[3] += particles;
            sampled += 1;
        }
        let path = out.join(format!("frame-{written:05}.ppm"));
        write_ppm(&path, width, height, &pixels)?;

        for (range, value) in ranges
            .iter_mut()
            .zip([drive.low, drive.mid, drive.high, drive.level])
        {
            *range = (range.0.min(value), range.1.max(value));
        }
        if index.is_multiple_of(60) {
            let jets = drive.jets.map_or(String::new(), |jets| {
                let energy: Vec<String> = jets.energy[..jets.count]
                    .iter()
                    .map(|e| format!("{e:.2}"))
                    .collect();
                format!(", jets {}", energy.join(" "))
            });
            eprintln!(
                "{at:6.1} s: low {:.2} mid {:.2} high {:.2} level {:.2} pulse {:.2}{jets}",
                drive.low, drive.mid, drive.high, drive.level, drive.pulse
            );
        }
    }

    if sampled > 0 {
        let n = f64::from(sampled);
        eprintln!(
            "sim {:.2} ms, draw {:.2} ms (particles {:.2}), readback copy {:.2} ms, over {sampled} frames",
            costs[0] / n,
            costs[1] / n,
            costs[3] / n,
            costs[2] / n
        );
    }

    let range = |(low, high): (f32, f32)| format!("{:.2}-{:.2}", low.min(high), high);
    eprintln!(
        "{written} images in {} in {:.1} s, low {} mid {} high {} level {}, flares {:?} ({:?} on Ember's beat), low then high",
        out.display(),
        started.elapsed().as_secs_f32(),
        range(ranges[0]),
        range(ranges[1]),
        range(ranges[2]),
        range(ranges[3]),
        scene.bursts(),
        scene.beats()
    );
    Ok(())
}

/// The frame's rgba rows, unpadded, and the milliseconds the copy out of
/// the mapped buffer took once the GPU was done.
fn read(
    gpu: &Gpu,
    buffer: &wgpu::Buffer,
    width: u32,
    height: u32,
) -> Result<(Vec<u8>, f64), String> {
    let slice = buffer.slice(..);
    slice.map_async(wgpu::MapMode::Read, |_| {});
    gpu.device
        .poll(wgpu::PollType::wait_indefinitely())
        .map_err(|e| format!("GPU wait: {e}"))?;

    let copying = Instant::now();
    let pixels = {
        let data = slice
            .get_mapped_range()
            .map_err(|e| format!("readback: {e}"))?;
        let row = (width * 4) as usize;
        let mut pixels = Vec::with_capacity(row * height as usize);
        for line in data
            .chunks_exact(padded_row(width) as usize)
            .take(height as usize)
        {
            pixels.extend_from_slice(&line[..row]);
        }
        pixels
    };
    let copy = copying.elapsed().as_secs_f64() * 1e3;
    buffer.unmap();
    Ok((pixels, copy))
}

fn write_ppm(path: &Path, width: u32, height: u32, rgba: &[u8]) -> Result<(), String> {
    let mut file = std::io::BufWriter::new(
        std::fs::File::create(path).map_err(|e| format!("{}: {e}", path.display()))?,
    );
    let mut bytes = format!("P6\n{width} {height}\n255\n").into_bytes();
    for pixel in rgba.as_chunks::<4>().0 {
        bytes.extend_from_slice(&pixel[..3]);
    }
    file.write_all(&bytes)
        .and_then(|_| file.flush())
        .map_err(|e| format!("{}: {e}", path.display()))
}
