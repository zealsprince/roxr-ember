//! The music the preview shows: a file decoded whole into memory, or a
//! synthetic piece made here, and the clock that says where in it the
//! listener is. With a sound card the clock is the samples the card has
//! taken; without one it's the wall clock; in the headless mode it's the
//! frame count.

use std::f32::consts::TAU;
use std::fs::File;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Instant;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::errors::Error;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::{MetadataOptions, StandardVisualKey, Visual};

/// Decoded audio, interleaved.
pub struct Track {
    pub rate: u32,
    pub channels: usize,
    pub samples: Vec<f32>,
    /// The synthetic piece loops; a file plays once and then is silent.
    pub looped: bool,
}

impl Track {
    pub fn frames(&self) -> usize {
        self.samples.len() / self.channels.max(1)
    }

    pub fn seconds(&self) -> f64 {
        self.frames() as f64 / f64::from(self.rate)
    }

    /// Where `at` seconds falls, as a frame index, or `None` past the end
    /// of a track that doesn't loop.
    pub fn frame_at(&self, at: f64) -> Option<usize> {
        let frame = (at.max(0.0) * f64::from(self.rate)) as usize;
        if self.looped {
            Some(frame % self.frames().max(1))
        } else {
            (frame < self.frames()).then_some(frame)
        }
    }

    /// The mono mix of frame `i`, or silence outside the track.
    pub fn mono(&self, i: isize) -> f32 {
        let frames = self.frames() as isize;
        let i = if self.looped && frames > 0 {
            i.rem_euclid(frames)
        } else {
            i
        };
        if i < 0 || i >= frames {
            return 0.0;
        }

        let at = i as usize * self.channels;
        let frame = &self.samples[at..at + self.channels];
        frame.iter().sum::<f32>() / self.channels as f32
    }
}

/// Decodes a whole file, and returns its embedded front cover's bytes too
/// when it has one. The formats are the ones symphonia is built with in
/// Cargo.toml.
pub fn decode(path: &Path) -> Result<(Track, Option<Vec<u8>>), String> {
    let file = File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let stream = MediaSourceStream::new(Box::new(file), Default::default());

    let mut hint = Hint::new();
    if let Some(extension) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(extension);
    }

    let mut format = symphonia::default::get_probe()
        .probe(
            &hint,
            stream,
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .map_err(|e| format!("{}: {e}", path.display()))?;

    // An ID3v2 tag, a FLAC picture block or an MP4 cover, whichever the
    // file holds, read as the probe found it.
    let art = format.metadata().skip_to_latest().and_then(|revision| {
        let per_track = revision.per_track.iter().flat_map(|t| &t.metadata.visuals);
        front_cover(revision.media.visuals.iter().chain(per_track))
    });

    let track = format
        .default_track(TrackType::Audio)
        .ok_or_else(|| format!("{}: no audio track", path.display()))?;
    let id = track.id;
    let params = track
        .codec_params
        .as_ref()
        .and_then(|p| p.audio())
        .ok_or_else(|| format!("{}: no audio codec", path.display()))?;
    let mut decoder = symphonia::default::get_codecs()
        .make_audio_decoder(params, &AudioDecoderOptions::default())
        .map_err(|e| format!("{}: {e}", path.display()))?;

    let mut samples = Vec::new();
    let mut chunk: Vec<f32> = Vec::new();
    let mut rate = 0;
    let mut channels = 0;

    loop {
        let packet = match format.next_packet() {
            Ok(Some(packet)) => packet,
            Ok(None) => break,
            Err(Error::IoError(_)) => break,
            Err(e) => return Err(format!("{}: {e}", path.display())),
        };
        if packet.track_id != id {
            continue;
        }

        // A bad packet is skipped, as a player would.
        let Ok(buffer) = decoder.decode(&packet) else {
            continue;
        };
        rate = buffer.spec().rate();
        channels = buffer.spec().channels().count();
        chunk.resize(buffer.samples_interleaved(), 0.0);
        buffer.copy_to_slice_interleaved(&mut chunk);
        samples.extend_from_slice(&chunk);
    }

    if rate == 0 || channels == 0 || samples.is_empty() {
        return Err(format!("{}: no audio decoded", path.display()));
    }

    Ok((
        Track {
            rate,
            channels,
            samples,
            looped: false,
        },
        art,
    ))
}

/// The front cover among a file's pictures, or the first one.
fn front_cover<'a>(visuals: impl Iterator<Item = &'a Visual> + Clone) -> Option<Vec<u8>> {
    visuals
        .clone()
        .find(|v| v.usage == Some(StandardVisualKey::FrontCover))
        .or_else(|| visuals.into_iter().next())
        .map(|v| v.data.to_vec())
}

/// A 48 second loop, stereo at 48 kHz, in the shape of the clip example's
/// scripted show: silence, a pad swelling, a build of quickening kicks and
/// a noise riser, a 120 bpm drop with bass and hats, sparse hits, silence.
pub fn synthetic() -> Track {
    const RATE: u32 = 48_000;
    let seconds = 48.0;
    let frames = (seconds * RATE as f32) as usize;
    let mut samples = Vec::with_capacity(frames * 2);
    let mut noise = Lcg(0x2545_f491);

    for i in 0..frames {
        let t = i as f32 / RATE as f32;
        let n = noise.next();
        let mut s = 0.0;

        // The pad: a minor chord swelling in and out.
        let pad = match t {
            t if (4.0..32.0).contains(&t) => {
                let swell = ((t - 4.0) / 3.0).min(1.0) * (0.75 + 0.25 * (t * 0.7).sin());
                swell * if t >= 20.0 { 0.5 } else { 1.0 }
            }
            _ => 0.0,
        };
        for (f, a) in [(220.0, 0.06), (261.6, 0.05), (329.6, 0.045), (440.0, 0.03)] {
            s += pad * a * (TAU * f * t + 0.3 * (t * 4.0).sin()).sin();
        }

        // The build: kicks from one a second to four, and a riser of noise.
        if (12.0..20.0).contains(&t) {
            let up = (t - 12.0) / 8.0;
            let bpm = 60.0 + 180.0 * up * up;
            let since = beat_age(t - 12.0, bpm);
            s += (0.4 + 0.5 * up) * kick(since);
            s += 0.12 * up * up * n;
        }

        // The drop: four on the floor, a bass line, hats off the beat.
        if (20.0..32.0).contains(&t) {
            let since = beat_age(t - 20.0, 120.0);
            s += 0.9 * kick(since);
            let step = ((t - 20.0) * 2.0) as usize % 4;
            let bass = [55.0, 55.0, 65.4, 49.0][step];
            // Ducked under each kick, as a mix would, so the kick still
            // stands out of the low band and fires an onset.
            s += 0.04 * (TAU * bass * t).sin() * (1.0 - (-since / 0.15).exp());
            let hat = beat_age(t - 20.25, 120.0);
            s += 0.15 * n * (-hat / 0.03).exp();
        }

        // Sparse hits over near silence.
        for hit in [33.0, 34.5, 34.9, 37.0] {
            if t >= hit {
                s += 0.8 * kick(t - hit);
            }
        }

        let s = s.clamp(-1.0, 1.0);
        samples.push(s);
        samples.push(s);
    }

    Track {
        rate: RATE,
        channels: 2,
        samples,
        looped: true,
    }
}

/// Seconds since the last beat at `bpm`, counting from `t = 0`.
fn beat_age(t: f32, bpm: f32) -> f32 {
    t.max(0.0) % (60.0 / bpm)
}

/// A kick drum `since` seconds after it struck: a sine falling from 150 Hz
/// to 50 Hz under a quick decay. Tight, as a dance kick is: one that rings
/// for most of a beat stays near the top of the band in decibels and never
/// jumps far enough above its average to fire an onset.
fn kick(since: f32) -> f32 {
    if since > 0.6 {
        return 0.0;
    }

    let phase = TAU * (50.0 * since + 100.0 * 0.04 * (1.0 - (-since / 0.04).exp()));
    phase.sin() * (-since / 0.07).exp()
}

/// White noise in -1..1, the same every run.
struct Lcg(u32);

impl Lcg {
    fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (self.0 >> 8) as f32 / (1 << 23) as f32 - 1.0
    }
}

/// Where the listener is in the track, and whether it's paused.
pub enum Clock {
    /// The sound card's own count of what it has played.
    Device(Player),
    /// The wall clock, for a machine with no sound card.
    Wall {
        since: Instant,
        before: f64,
        paused: bool,
    },
}

impl Clock {
    pub fn wall() -> Clock {
        Clock::Wall {
            since: Instant::now(),
            before: 0.0,
            paused: false,
        }
    }

    /// Seconds into the track.
    pub fn position(&self) -> f64 {
        match self {
            Clock::Device(player) => player.position(),
            Clock::Wall {
                since,
                before,
                paused,
            } => {
                if *paused {
                    *before
                } else {
                    before + since.elapsed().as_secs_f64()
                }
            }
        }
    }

    pub fn paused(&self) -> bool {
        match self {
            Clock::Device(player) => player.shared.paused.load(Ordering::Relaxed),
            Clock::Wall { paused, .. } => *paused,
        }
    }

    pub fn toggle(&mut self) {
        let position = self.position();
        match self {
            Clock::Device(player) => {
                player.shared.paused.fetch_xor(true, Ordering::Relaxed);
            }
            Clock::Wall {
                since,
                before,
                paused,
            } => {
                *paused = !*paused;
                *before = position;
                *since = Instant::now();
            }
        }
    }
}

/// What the audio callback and the preview share.
struct Shared {
    /// The position in the track's frames, as the bits of an f64, so the
    /// callback can step through it at another sample rate.
    position: AtomicU64,
    paused: AtomicBool,
    muted: bool,
    rate: f64,
}

/// The track playing on the default output. The stream stops when this is
/// dropped.
pub struct Player {
    _stream: cpal::Stream,
    shared: Arc<Shared>,
}

impl Player {
    /// Starts `track` on the default output device. Muted, it plays
    /// silence but still keeps the card's time.
    pub fn start(track: Arc<Track>, muted: bool) -> Result<Player, String> {
        let host = cpal::default_host();
        let device = host
            .default_output_device()
            .ok_or("no audio output device; try --no-audio-device")?;
        let config = device
            .default_output_config()
            .map_err(|e| format!("audio output: {e}"))?;

        let shared = Arc::new(Shared {
            position: AtomicU64::new(0f64.to_bits()),
            paused: AtomicBool::new(false),
            muted,
            rate: f64::from(track.rate),
        });
        let format = config.sample_format();
        let config: cpal::StreamConfig = config.into();

        let stream = match format {
            cpal::SampleFormat::F32 => stream::<f32>(&device, &config, track, shared.clone()),
            cpal::SampleFormat::I16 => stream::<i16>(&device, &config, track, shared.clone()),
            cpal::SampleFormat::I32 => stream::<i32>(&device, &config, track, shared.clone()),
            other => Err(format!(
                "the output wants {other} samples; try --no-audio-device"
            )),
        }?;
        stream.play().map_err(|e| format!("audio output: {e}"))?;

        Ok(Player {
            _stream: stream,
            shared,
        })
    }

    fn position(&self) -> f64 {
        f64::from_bits(self.shared.position.load(Ordering::Relaxed)) / self.shared.rate
    }
}

/// An output stream that steps through the track at its own rate,
/// interpolating between frames when the card runs at another.
fn stream<T>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    track: Arc<Track>,
    shared: Arc<Shared>,
) -> Result<cpal::Stream, String>
where
    T: cpal::SizedSample + cpal::FromSample<f32>,
{
    let out_channels = usize::from(config.channels);
    let step = f64::from(track.rate) / f64::from(config.sample_rate);
    let frames = track.frames() as f64;

    let callback = move |data: &mut [T], _: &cpal::OutputCallbackInfo| {
        let paused = shared.paused.load(Ordering::Relaxed);
        let mut position = f64::from_bits(shared.position.load(Ordering::Relaxed));

        for frame in data.chunks_mut(out_channels) {
            if paused {
                frame.fill(T::from_sample(0.0));
                continue;
            }
            if track.looped && position >= frames {
                position -= frames;
            }

            let i = position as usize;
            let fraction = (position - i as f64) as f32;
            for (c, out) in frame.iter_mut().enumerate() {
                let channel = c.min(track.channels - 1);
                let at = |i: usize| {
                    track
                        .samples
                        .get(i * track.channels + channel)
                        .copied()
                        .unwrap_or(0.0)
                };
                let value = at(i) + (at(i + 1) - at(i)) * fraction;
                *out = T::from_sample(if shared.muted { 0.0 } else { value });
            }
            position += step;
        }

        shared.position.store(position.to_bits(), Ordering::Relaxed);
    };

    device
        .build_output_stream(*config, callback, |e| eprintln!("audio: {e}"), None)
        .map_err(|e| format!("audio output: {e}"))
}
