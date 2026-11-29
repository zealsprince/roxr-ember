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
//! `--set key=value` stands in for the target's settings as rox sends them,
//! and in a render `--set key=value@SECONDS` and `--resize WxH@SECONDS`
//! change a setting or the size partway through, as a `settings` or a
//! `size` line would.
//!
//! The scene takes its colours from `--cover`, or else from the track's own
//! embedded cover, the way the renderer takes them from rox's. It hears the
//! spectrum rox would lend, worked out from the same FFT, unless
//! `--no-spectrum` leaves it out.

mod art;
mod audio;
mod bursts;
mod gesture;
mod scene;
mod sections;
mod signals;
mod window;

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use roxr_ember::gpu::Gpu;
use roxr_ember::readback::padded_row;
use roxr_ember::settings::Chosen;
use roxr_ember::wire::Values;

use audio::{Clock, Player, Track};
use scene::{DT, Scene, Setup};

const USAGE: &str = "usage: roxr-ember-preview [FILE] [--mute] [--no-audio-device] [LOOK]
       roxr-ember-preview [FILE] --frames N --out DIR [--size WxH] [--resize WxH@SECONDS]... [--pointer GESTURE]... [--pause FROM-TO]... [--start SECONDS] [--every K] [LOOK]
       roxr-ember-preview FILE --bursts
       roxr-ember-preview FILE --bursts [--start SECONDS] [--frames N] [--mode MODE]
       roxr-ember-preview FILE --sections
       roxr-ember-preview FILE --row SECONDS
LOOK:  [--cover IMAGE | --no-cover] [--palette #ACCENT,#HIGHLIGHT[,#BACKGROUND][@SECONDS]]... [--colours cover|palette|own]
       [--mode MODE] [--no-beat] [--no-spectrum] [--reduce peak|mean] [--set KEY=VALUE[@SECONDS]]...
MODE:  jets|row|vortex|rings|head|ribbons|loom|circuit|fibres|ink|blasts
KEY:   mode (auto or a MODE), colours (cover, palette, own), colour_range (faithful, wide),
       ground (theme, dark), wild (0 to 100), music_clock (0 to 100),
       trail_colour (note, band), trail_length (0 to 100), pulse (0 to 100), sparks (0 to 100),
       emitter_drift (0 to 100), camera_drift (true or false), depth_of_field (off, soft, strong)
GESTURE: hover@S=X,Y  click@S=X,Y  stir@S=X,Y,X2,Y2,SECONDS  orbit@S=X,Y,X2,Y2,SECONDS
       scroll@S=LINES  reset@S  leave@S";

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
    /// The scene `--mode` pins, or none for the Scene setting's Auto.
    mode: Option<roxr_ember::mode::Mode>,
    bursts: bool,
    sections: bool,
    row: Option<f64>,
    mute: bool,
    no_device: bool,
    frames: Option<u32>,
    out: Option<PathBuf>,
    size: (u32, u32),
    start: f64,
    every: u32,
    /// Settings from `--set`, each with the second of the render it comes
    /// at, or none for the start.
    sets: Vec<(Option<f64>, Values)>,
    /// Sizes from `--resize` and the second each comes at.
    resizes: Vec<(f64, (u32, u32))>,
    /// Themes from `--palette ...@SECONDS` and the second each comes at.
    palettes: Vec<(f64, roxr_ember::theme::Palette)>,
    /// How many frames apart the render's log lines come.
    log_every: u32,
    /// Pointer gestures from `--pointer`, for a render.
    pointer: gesture::Script,
    /// Spans of a render, in its seconds from `--start`, that the music is
    /// paused for, as rox pausing playback: the track picks up after each
    /// where it stopped.
    pauses: Vec<(f64, f64)>,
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
        mode: None,
        bursts: false,
        sections: false,
        row: None,
        mute: false,
        no_device: false,
        frames: None,
        out: None,
        size: (1280, 720),
        start: 0.0,
        every: 1,
        sets: Vec::new(),
        resizes: Vec::new(),
        palettes: Vec::new(),
        log_every: 60,
        pointer: gesture::Script::default(),
        pauses: Vec::new(),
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
            "--palette" => {
                let text = value("--palette")?;
                match text.split_once('@') {
                    Some((colours, at)) => options.palettes.push((number(at)?, palette(colours)?)),
                    None => options.palette = Some(palette(&text)?),
                }
            }
            "--mode" => {
                let name = value("--mode")?;
                options.mode = Some(roxr_ember::mode::Mode::from_name(&name).ok_or(format!(
                    "--mode is one of {}, not {name}",
                    roxr_ember::mode::Mode::names()
                ))?);
            }
            "--bursts" => options.bursts = true,
            "--sections" => options.sections = true,
            "--row" => options.row = Some(number(&value("--row")?)?),
            "--mute" => options.mute = true,
            "--no-audio-device" => options.no_device = true,
            "--frames" => options.frames = Some(number(&value("--frames")?)?),
            "--out" => options.out = Some(PathBuf::from(value("--out")?)),
            "--start" => options.start = number(&value("--start")?)?,
            "--every" => options.every = number::<u32>(&value("--every")?)?.max(1),
            "--log-every" => options.log_every = number::<u32>(&value("--log-every")?)?.max(1),
            "--size" => options.size = size(&value("--size")?)?,
            "--resize" => {
                let text = value("--resize")?;
                let (to, at) = text.split_once('@').ok_or("--resize is WxH@SECONDS")?;
                options.resizes.push((number(at)?, size(to)?));
            }
            "--set" => options.sets.push(set(&value("--set")?)?),
            "--pointer" => options.pointer.add(&value("--pointer")?)?,
            "--pause" => {
                let text = value("--pause")?;
                let (from, to) = text
                    .split_once('-')
                    .ok_or("--pause is FROM-TO in seconds")?;
                options.pauses.push((number(from)?, number(to)?));
            }
            "-h" | "--help" => return Err(USAGE.into()),
            flag if flag.starts_with("--") => return Err(format!("no option {flag}\n{USAGE}")),
            file => options.file = Some(PathBuf::from(file)),
        }
    }

    let fits = |(w, h): (u32, u32)| (16..=3840).contains(&w) && (16..=2160).contains(&h);
    if !fits(options.size) || !options.resizes.iter().all(|(_, size)| fits(*size)) {
        return Err(
            "--size and --resize run from 16x16 to 3840x2160, as a render target's does".into(),
        );
    }
    if !(options.resizes.is_empty()
        && options.palettes.is_empty()
        && options.pointer.is_empty()
        && options.pauses.is_empty())
        && options.frames.is_none()
    {
        return Err(format!(
            "--resize, --pointer, --pause and a timed --palette go with --frames\n{USAGE}"
        ));
    }
    options.resizes.sort_by(|a, b| a.0.total_cmp(&b.0));
    options.palettes.sort_by(|a, b| a.0.total_cmp(&b.0));
    options
        .sets
        .sort_by(|a, b| a.0.unwrap_or(0.0).total_cmp(&b.0.unwrap_or(0.0)));
    if options.frames.is_some() != options.out.is_some() && !options.bursts {
        return Err(format!("--frames and --out go together\n{USAGE}"));
    }
    if (options.bursts || options.sections || options.row.is_some()) && options.file.is_none() {
        return Err(format!("--bursts and --sections need a file\n{USAGE}"));
    }
    if options.cover.is_some() && options.no_cover {
        return Err(format!("--cover and --no-cover don't go together\n{USAGE}"));
    }
    Ok(options)
}

/// A theme with this accent and highlight, standing in for the `palette`
/// line rox sends: dark, or on the background a third colour gives, which
/// is light when its lightness is over half. A background given is the
/// stage too, as a Renderer panel at full Surface Opacity sends it.
fn palette(text: &str) -> Result<roxr_ember::theme::Palette, String> {
    let colours: Vec<_> = text.split(',').map(roxr_ember::theme::hex).collect();
    let bad = || format!("--palette is #accent,#highlight[,#background] as #rrggbb, not {text}");
    let (Some(Some(accent)), Some(Some(highlight))) = (colours.first(), colours.get(1)) else {
        return Err(bad());
    };
    let (background, stage) = match colours.get(2) {
        Some(Some(background)) => (*background, Some(*background)),
        Some(None) => return Err(bad()),
        None => (glam::Vec3::splat(0.006), None),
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
        stage,
    })
}

fn size(text: &str) -> Result<(u32, u32), String> {
    let (w, h) = text
        .split_once('x')
        .ok_or(format!("a size is WxH, not {text}"))?;
    Ok((number(w)?, number(h)?))
}

/// `--set key=value[@SECONDS]` as one key of a settings line. A value that
/// reads as JSON is taken as it reads, so `wild=80` is a number and
/// `camera_drift=false` a bool; anything else is a string, so `mode=ink`.
fn set(text: &str) -> Result<(Option<f64>, Values), String> {
    let (key, rest) = text
        .split_once('=')
        .ok_or(format!("--set is KEY=VALUE[@SECONDS], not {text}"))?;
    let (value, at) = match rest.rsplit_once('@') {
        Some((value, at)) => (value, Some(number(at)?)),
        None => (rest, None),
    };

    let value = serde_json::from_str(value).unwrap_or_else(|_| value.into());
    let mut values = Values::new();
    values.insert(key.to_string(), value);
    Ok((at, values))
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
        seed: 0,
        beat: !options.no_beat,
        spectrum: !options.no_spectrum,
        reduce: options.reduce,
        colours: options.colours,
        palette: options.palette,
        mode: options.mode.unwrap_or_default(),
        wild: roxr_ember::settings::WILD,
        drift: true,
        rest: roxr_ember::settings::Settings {
            auto: options.mode.is_none(),
            ..roxr_ember::settings::Settings::default()
        },
    };

    // The settings at the start go through the renderer's reading of
    // hello's, so a key or a value it wouldn't take is said and left out.
    let mut chosen = Chosen::default();
    chosen.take(&scene::values(&setup.settings()));
    for (_, values) in options.sets.iter().filter(|(at, _)| at.is_none()) {
        chosen.take(values);
    }
    let start = chosen.now();
    let setup = Setup {
        mode: start.mode,
        colours: start.colours,
        wild: start.wild,
        drift: start.drift,
        rest: start,
        ..setup
    };

    if options.bursts {
        let seconds = options.frames.map(|n| f64::from(n) * f64::from(DT));
        bursts::report(&track, setup, options.start, seconds);
        return Ok(());
    }
    let (hues, seed) = cover(&options, embedded)?;
    let setup = Setup {
        cover: hues,
        seed,
        ..setup
    };
    if options.sections {
        sections::report(&track, setup, seed);
        return Ok(());
    }

    if let (Some(frames), Some(out)) = (options.frames, &options.out) {
        return headless(&track, &options, setup, frames, out);
    }

    let clock = if options.no_device {
        Clock::wall()
    } else {
        Clock::Device(Player::start(track.clone(), options.mute)?)
    };

    eprintln!(
        "click or drag with the left button to play with the gas, drag with the middle or right to turn the camera, scroll to zoom, space pauses the audio, R resets the smoke, M or the digits change the mode, Escape quits"
    );
    window::run(track, clock, setup)
}

/// The cover's hues: `--cover`'s image, or the track's own, or none. And
/// its pixels as Auto's seed, 0 with no cover, as the renderer seeds it from
/// the cover rox lends.
fn cover(
    options: &Options,
    embedded: Option<Vec<u8>>,
) -> Result<(Option<roxr_ember::theme::Hues>, u64), String> {
    if options.no_cover {
        return Ok((None, 0));
    }

    let (bytes, from) = match &options.cover {
        Some(path) => (
            std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?,
            path.display().to_string(),
        ),
        None => match embedded {
            Some(bytes) => (bytes, "the track's own cover".to_string()),
            None => return Ok((None, 0)),
        },
    };

    let square = art::square(&art::decode(&bytes)?);
    let seed = roxr_ember::auto::fingerprint(&square);
    let hues = roxr_ember::theme::cover_hues(&square);
    match &hues {
        Some(hues) => {
            let degrees: Vec<String> = hues
                .iter()
                .map(|c| format!("{:.0}", c.h.to_degrees().rem_euclid(360.0)))
                .collect();
            let parts: Vec<String> = hues
                .parts()
                .iter()
                .map(|p| {
                    format!(
                        "{:.0}% L {:.2} C {:.3} at {:.0}",
                        p.area * 100.0,
                        p.colour.l,
                        p.colour.c,
                        p.colour.h.to_degrees().rem_euclid(360.0)
                    )
                })
                .collect();
            eprintln!(
                "colours from {from}: hues [{}] degrees, strength {:.2}; parts {}",
                degrees.join(" "),
                hues.strength,
                parts.join(", ")
            );
        }
        None => eprintln!("{from} has no colour to take"),
    }
    Ok((hues, seed))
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
    let (mut width, mut height) = options.size;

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

    // What --resize and --set change partway through, in the render's
    // seconds from --start, each taken at the first step at or past it.
    let mut resizes = options.resizes.iter().peekable();
    let mut palettes = options.palettes.iter().peekable();
    let mut script = options.pointer.clone();
    let mut sets = options
        .sets
        .iter()
        .filter_map(|(at, values)| Some((at.as_ref()?, values)))
        .peekable();

    // Seconds the music has spent paused so far, which the track's own
    // position doesn't move through.
    let mut held = 0.0;
    for step in 0..warm + frames {
        let into = first + f64::from(step) * f64::from(DT) - options.start;
        let paused = options
            .pauses
            .iter()
            .any(|&(from, to)| (from..to).contains(&into));
        if paused {
            held += f64::from(DT);
        }
        let at = first + f64::from(step) * f64::from(DT) - held;
        while let Some((_, size)) = resizes.next_if(|(when, _)| *when <= into) {
            scene.resize(size.0, size.1);
            (width, height) = *size;
            eprintln!("{into:6.1} s: drawing at {width}x{height}");
        }
        while let Some((_, values)) = sets.next_if(|(when, _)| **when <= into) {
            scene.take_settings(values);
            eprintln!("{into:6.1} s: {}", scene.settings().describe());
        }
        while let Some((_, palette)) = palettes.next_if(|(when, _)| *when <= into) {
            scene.palette(Some(*palette));
            eprintln!(
                "{into:6.1} s: a {} theme",
                if palette.dark { "dark" } else { "light" }
            );
        }

        // The pointer's gestures run from --start, with nothing before it.
        let mut pointer = scene::Pointer::default();
        if into >= -0.5 * f64::from(DT) {
            pointer = script.step(into, f64::from(DT));
        }
        let changes = scene.changes.len();
        let drive = scene.step(track, (!paused).then_some(at), &pointer);
        if let Some((when, mode, cause)) = scene.changes.get(changes) {
            eprintln!(
                "{into:6.1} s: auto at {when:.2} s into the track ({cause:?}), now {}",
                mode.name()
            );
        }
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
        if index.is_multiple_of(options.log_every) {
            let jets = drive.jets.map_or(String::new(), |jets| {
                let energy: Vec<String> = jets.energy[..jets.count]
                    .iter()
                    .map(|e| format!("{e:.2}"))
                    .collect();
                let notes: Vec<String> = jets.pitch[..jets.count]
                    .iter()
                    .map(|p| format!("{p:+.2}"))
                    .collect();
                format!(", jets {}, notes {}", energy.join(" "), notes.join(" "))
            });
            eprintln!(
                "{at:6.1} s: low {:.2} mid {:.2} high {:.2} level {:.2} pulse {:.2} loud {:.2} open {:.2} clock {:.2}{jets}",
                drive.low,
                drive.mid,
                drive.high,
                drive.level,
                drive.pulse,
                drive.heard.loudness,
                drive.open,
                scene.pace()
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
