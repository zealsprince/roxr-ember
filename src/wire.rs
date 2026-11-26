//! rox's lines on stdin, read on a thread of their own so a frame never
//! waits on one, and mapped into a [`Drive`].
//!
//! The pool is the user's. The manifest asks for five signals and rox
//! offers to add them, but the user may say no, rename them or edit them,
//! so only the `pool` line says what each value means. An entry with a
//! `kind` (and `low` and `high` for a band) says it outright. Without one, the name is read:
//! names rox words itself (`band 30-120 Hz`, `level`, `onset ...`,
//! `trigger ...`, `total of <id>`) give their kind, and a pool of names the
//! user typed gives none, so its first three values stand in for the bands.
//!
//! Half of each band and the level is first its place in its own recent
//! range, so a loud master that holds them near 1 still moves the scene.
//! Each value is then eased on its way into the drive, quick to rise and
//! slower to fall, so one frame's reading never pops the scene. The pulse isn't:
//! it's an event, and easing would blunt it. Ember's own beat (`beat.rs`)
//! listens to the low band here and adds its pulses to rox's onset.
//!
//! The theme's lines, `palette` and `cover`, wait in the inbox for the main
//! loop, which works out the scene's colours from them.

use std::io::BufRead;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Deserializer};

use crate::beat::{Beat, Reading};
use crate::drive::Drive;
use crate::theme::{self, Palette};

/// A line from rox, as far as Ember reads it. Unknown keys are skipped, so a
/// newer rox's additions pass through.
#[derive(Debug, Default, Deserialize)]
struct Line {
    hello: Option<u32>,
    width: Option<u32>,
    height: Option<u32>,
    handle: Option<u64>,
    pool: Option<Vec<PoolEntry>>,
    signals: Option<Vec<f32>>,
    time: Option<f32>,
    pointer: Option<Pointer>,
    pause: Option<bool>,
    /// An object in hello, a counter or `null` on its own line. `null`
    /// means something here, so a key that's there is told from one that
    /// isn't.
    #[serde(default, deserialize_with = "present")]
    cover: Option<serde_json::Value>,
    texture: Option<TextureHello>,
    palette: Option<PaletteLine>,
}

fn present<'de, D: Deserializer<'de>>(d: D) -> Result<Option<serde_json::Value>, D::Error> {
    serde_json::Value::deserialize(d).map(Some)
}

/// hello's `cover`: where the cover block is.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct CoverHello {
    /// The fd on Unix.
    pub fd: Option<i32>,
    /// The section's handle value on Windows.
    pub handle: Option<u64>,
    #[serde(default)]
    pub width: u32,
    #[serde(default)]
    pub height: u32,
}

/// hello's `texture`: the image rox made, as raw Vulkan numbers, for the
/// import to repeat exactly (the guide's "hello's texture").
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct TextureHello {
    pub fd: i32,
    pub width: u32,
    pub height: u32,
    pub allocation_size: u64,
    pub memory_type: u32,
    pub handle_type: String,
    pub format: i32,
    #[serde(default)]
    pub view_formats: Vec<i32>,
    pub flags: u32,
    pub usage: u32,
    pub tiling: i32,
    pub layout: i32,
    pub device_uuid: String,
    pub driver_uuid: String,
}

/// A `palette` line's colours, as `#rrggbb`.
#[derive(Clone, Debug, Default, Deserialize)]
struct PaletteLine {
    #[serde(default)]
    background: String,
    #[serde(default)]
    text: String,
    #[serde(default)]
    accent: String,
    #[serde(default)]
    highlight: String,
    #[serde(default)]
    dark: Option<bool>,
    art_primary: Option<String>,
    art_secondary: Option<String>,
}

impl PaletteLine {
    /// The palette, or `None` when a colour Ember draws with isn't a colour.
    fn palette(&self) -> Option<Palette> {
        let optional = |text: &Option<String>| text.as_deref().and_then(theme::hex);

        Some(Palette {
            background: theme::hex(&self.background)?,
            text: theme::hex(&self.text)?,
            accent: theme::hex(&self.accent)?,
            highlight: theme::hex(&self.highlight).unwrap_or(theme::hex(&self.accent)?),
            dark: self.dark.unwrap_or(true),
            art_primary: optional(&self.art_primary),
            art_secondary: optional(&self.art_secondary),
        })
    }
}

/// One pool signal. `kind`, `low` and `high` come from a rox that sends
/// them; an older one sends the name alone.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct PoolEntry {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub low: Option<f32>,
    #[serde(default)]
    pub high: Option<f32>,
}

#[derive(Debug, Deserialize)]
struct Pointer {
    kind: String,
    x: Option<f32>,
    y: Option<f32>,
}

/// What `hello` said.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Hello {
    pub width: u32,
    pub height: u32,
    /// The mapping's handle on Windows, 0 elsewhere.
    pub handle: u64,
    /// Where the cover is, for a renderer granted it.
    pub cover: Option<CoverHello>,
    /// The GPU texture, for a session lent one.
    pub texture: Option<TextureHello>,
}

/// The theme's lines since the main loop last looked.
#[derive(Debug, Default, PartialEq)]
pub struct Themes {
    /// The newest palette, if one came. `Some(None)` is a palette line Ember
    /// couldn't read.
    pub palette: Option<Option<Palette>>,
    /// The newest `cover` line, if one came: its counter, or `None` for no
    /// cover.
    pub cover: Option<Option<u64>>,
}

/// What a pool signal is.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    /// A band, by its lower frequency.
    Band(f32),
    Level,
    Pulse,
    Total,
    /// A name the user typed, or a kind Ember doesn't know: a plain value.
    Named,
}

/// The lower frequency in a name rox worded, `band 30-120 Hz`.
fn lower_hz(name: &str) -> Option<f32> {
    let rest = name.split_once(' ')?.1;
    rest.split('-').next()?.trim().parse().ok()
}

fn kind_of(entry: &PoolEntry) -> Kind {
    let name = entry.name.as_str();

    if let Some(kind) = entry.kind.as_deref() {
        return match kind {
            "band" => Kind::Band(entry.low.or_else(|| lower_hz(name)).unwrap_or(0.0)),
            "level" => Kind::Level,
            // rox's beat is a pulse like an onset, firing on the beat it
            // tracks rather than on a jump in one band.
            "onset" | "trigger" | "beat" => Kind::Pulse,
            "aggregate" => Kind::Total,
            _ => Kind::Named,
        };
    }

    if name.starts_with("band ")
        && let Some(lo) = lower_hz(name)
    {
        Kind::Band(lo)
    } else if name == "level" {
        Kind::Level
    } else if name.starts_with("onset ")
        || name.starts_with("trigger ")
        || name.starts_with("beat ")
    {
        Kind::Pulse
    } else if name.starts_with("total of ") {
        Kind::Total
    } else {
        Kind::Named
    }
}

/// A pulse from rox this high, jumping up, counts as its onset firing.
const ONSET_FIRES: f32 = 0.15;

/// How fast each input eases toward its reading, as time constants in
/// seconds: rising, then falling. rox has already smoothed a signal by its
/// own setting, so these are short: a jet answers a hit within two frames
/// and lets go over about a beat. Longer falls hold the jets up between
/// hits and flatten them; shorter ones make them flicker.
const LOW_EASE: (f32, f32) = (0.03, 0.2);
const MID_EASE: (f32, f32) = (0.04, 0.28);
const HIGH_EASE: (f32, f32) = (0.03, 0.16);
const LEVEL_EASE: (f32, f32) = (0.04, 0.4);

/// With no signals line for this long, the readings count as silence: rox
/// stops sending a second after playback stops, and a value it left high
/// would otherwise hold the scene up forever.
const STALE: f32 = 1.0;

/// How much of an input is its place in its own recent range rather than
/// its value. rox's bands are peaks in decibels, and a loud master holds
/// its bass at or near 1 for minutes, which would pin the scene at full.
/// Two thirds place keeps a quiet passage quieter than a loud one, and
/// lets a beat inside a loud one swing a jet across most of its range. Up,
/// a steady loud passage
/// settles further back and only the swings show; zero, the scene follows
/// the raw values and saturates on a loud track.
const ADAPT: f32 = 0.65;

/// How fast the range's ceiling falls back after a peak, and its floor
/// climbs after a dip, in seconds. About a bar: long enough that the range
/// spans a few beats, short enough that it closes in on a loud master's
/// narrow swing and spreads each kick over the jet's whole range.
const CEILING_FALL: f32 = 3.0;
const FLOOR_RISE: f32 = 2.0;
/// How fast the floor follows a drop, in seconds: quick, so a quiet
/// passage after a loud one reads as quiet at once.
const FLOOR_FALL: f32 = 0.5;

/// The narrowest range an input is spread over, so the small wobble of a
/// held note isn't blown up into the scene's whole range.
const SPAN: f32 = 0.15;

/// One input's recent range, the low and high it has moved between.
#[derive(Clone, Copy, Debug, Default)]
struct Range {
    floor: f32,
    ceiling: f32,
}

impl Range {
    /// `value` with [`ADAPT`] of it replaced by its place in the range,
    /// after the range takes it in.
    fn adapt(&mut self, value: f32, dt: f32) -> f32 {
        let toward = |from: f32, to: f32, tau: f32| from + (to - from) * (1.0 - (-dt / tau).exp());

        self.ceiling = if value > self.ceiling {
            value
        } else {
            toward(self.ceiling, value, CEILING_FALL)
        };
        let tau = if value < self.floor {
            FLOOR_FALL
        } else {
            FLOOR_RISE
        };
        self.floor = toward(self.floor, value, tau);

        let span = (self.ceiling - self.floor).max(SPAN);
        let place = ((value - self.floor) / span).clamp(0.0, 1.0);
        value + (place - value) * ADAPT
    }
}

/// One input on its way to the drive.
#[derive(Clone, Copy, Debug, Default)]
struct Eased {
    value: f32,
}

impl Eased {
    fn toward(&mut self, target: f32, (rise, fall): (f32, f32), dt: f32) -> f32 {
        let target = if target.is_finite() {
            target.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let tau = if target > self.value { rise } else { fall };
        self.value += (target - self.value) * (1.0 - (-dt / tau.max(1e-3)).exp());
        self.value
    }
}

/// The pool's meaning and the newest values, turned into a [`Drive`] each
/// time the main loop takes one.
#[derive(Debug, Default)]
pub struct Mapper {
    kinds: Vec<Kind>,
    /// Pool indices feeding low, mid and high.
    bands: Vec<usize>,
    values: Vec<f32>,
    time: f32,
    pointer: Option<[f32; 2]>,
    pressed: bool,
    /// The highest pulse since the last take.
    pulse: f32,
    /// Seconds of music played, for a pool with no aggregate.
    played: f32,
    played_from: Option<f32>,
    /// The aggregate unwrapped: rox wraps it at 1, and a phase that jumps
    /// back would snap whatever it turns.
    total: f32,
    total_from: Option<f32>,
    /// Seconds since the last signals line, counted by the takes.
    quiet: f32,
    low: Eased,
    mid: Eased,
    high: Eased,
    level: Eased,
    /// The recent ranges of low, mid, high and level.
    ranges: [Range; 4],
    beat: Beat,
    /// Off, the pulse is rox's onset alone, for comparing the two.
    no_beat: bool,
    /// The pulse the last take got from rox, to tell a new one.
    last_pulse: f32,
    /// Beats of Ember's own that reached the drive, for the log.
    beats: u64,
}

impl Mapper {
    /// A mapper whose pulse is rox's onset alone, without Ember's beat.
    pub fn without_beat() -> Mapper {
        Mapper {
            no_beat: true,
            ..Mapper::default()
        }
    }

    /// How many beats of Ember's own have gone into the drive.
    pub fn beats(&self) -> u64 {
        self.beats
    }

    pub fn pool(&mut self, entries: &[PoolEntry]) {
        self.kinds = entries.iter().map(kind_of).collect();

        let mut bands: Vec<(f32, usize)> = self
            .kinds
            .iter()
            .enumerate()
            .filter_map(|(i, k)| match k {
                Kind::Band(lo) => Some((*lo, i)),
                _ => None,
            })
            .collect();
        bands.sort_by(|a, b| a.0.total_cmp(&b.0));
        self.bands = bands.into_iter().map(|(_, i)| i).take(3).collect();

        if self.bands.is_empty() {
            self.bands = (0..self.kinds.len())
                .filter(|&i| self.kinds[i] == Kind::Named)
                .take(3)
                .collect();
        }

        // Values from before the pool changed belong to other signals. The
        // eased inputs carry on from where they were, so the scene doesn't
        // jump with the edit.
        self.values.clear();
        self.total_from = None;
    }

    pub fn signals(&mut self, values: Vec<f32>, time: f32) {
        for (value, kind) in values.iter().zip(&self.kinds) {
            if *kind == Kind::Pulse && value.is_finite() {
                self.pulse = self.pulse.max(*value);
            }
        }

        // The position moving is music playing. A jump bigger than a few
        // frames is a seek, which plays nothing.
        if let Some(from) = self.played_from {
            let moved = time - from;
            if moved > 0.0 && moved < 0.25 {
                self.played += moved;
            }
        }
        self.played_from = Some(time);

        if let Some(i) = self.kinds.iter().position(|k| *k == Kind::Total)
            && let Some(&now) = values.get(i)
            && now.is_finite()
        {
            if let Some(from) = self.total_from {
                self.total += (now - from + 0.5).rem_euclid(1.0) - 0.5;
            } else if self.total == 0.0 {
                self.total = now;
            }
            self.total_from = Some(now);
        }

        self.values = values;
        self.time = time;
        self.quiet = 0.0;
    }

    fn pointer(&mut self, pointer: Pointer) {
        match pointer.kind.as_str() {
            "leave" => {
                self.pointer = None;
                self.pressed = false;
                return;
            }
            "down" => self.pressed = true,
            "up" => self.pressed = false,
            _ => {}
        }

        if let (Some(x), Some(y)) = (pointer.x, pointer.y) {
            self.pointer = Some([x, y]);
        }
    }

    /// What the newest readings say, before any easing.
    fn readings(&self) -> Drive {
        let stale = self.quiet > STALE;
        let value = |i: Option<usize>| {
            i.and_then(|i| self.values.get(i))
                .copied()
                .filter(|_| !stale)
                .unwrap_or(0.0)
        };
        let first = |kind: Kind| self.kinds.iter().position(|k| *k == kind);
        let has_total = first(Kind::Total).is_some();

        Drive {
            low: value(self.bands.first().copied()),
            mid: value(self.bands.get(1).copied()),
            high: value(self.bands.get(2).copied()),
            level: value(first(Kind::Level)),
            pulse: self.pulse,
            phase: if has_total { self.total } else { self.played },
            time: self.time,
            pointer: self.pointer,
            pressed: self.pressed,
        }
    }

    /// This step's drive, `dt` seconds after the last. The pulse starts
    /// again from nothing.
    pub fn take(&mut self, dt: f32) -> Drive {
        self.quiet += dt;
        let read = self.readings();

        let mut adapted = [read.low, read.mid, read.high, read.level];
        for (value, range) in adapted.iter_mut().zip(&mut self.ranges) {
            let clean = if value.is_finite() {
                value.clamp(0.0, 1.0)
            } else {
                0.0
            };
            *value = range.adapt(clean, dt);
        }
        let [low, mid, high, level] = adapted;

        // rox's onset fired when its pulse jumps, not while it decays.
        let onset = read.pulse >= ONSET_FIRES && read.pulse > self.last_pulse + 0.05;
        self.last_pulse = read.pulse;

        let own = self.beat.step(
            Reading {
                low: read.low,
                level: read.level,
                place: low,
                onset,
            },
            dt,
        );
        let own = if self.no_beat { 0.0 } else { own };
        if own > 0.0 {
            self.beats += 1;
        }

        let drive = Drive {
            low: self.low.toward(low, LOW_EASE, dt),
            mid: self.mid.toward(mid, MID_EASE, dt),
            high: self.high.toward(high, HIGH_EASE, dt),
            level: self.level.toward(level, LEVEL_EASE, dt),
            pulse: read.pulse.max(own),
            ..read
        };

        self.pulse = 0.0;
        drive
    }
}

#[derive(Default)]
struct Inbox {
    mapper: Mapper,
    hello: Option<Hello>,
    themes: Themes,
    paused: bool,
    closed: bool,
}

impl Inbox {
    fn take(&mut self, line: &[u8]) {
        // A line that isn't JSON, or isn't an object, is skipped as an
        // unknown one would be.
        let Ok(line) = serde_json::from_slice::<Line>(line) else {
            return;
        };

        if line.hello.is_some() {
            let cover = line
                .cover
                .and_then(|value| serde_json::from_value::<CoverHello>(value).ok());
            self.hello = Some(Hello {
                width: line.width.unwrap_or(0),
                height: line.height.unwrap_or(0),
                handle: line.handle.unwrap_or(0),
                cover,
                texture: line.texture,
            });
        } else if let Some(cover) = line.cover {
            // A counter, or null for no cover. Anything else isn't a cover
            // line this version knows.
            if cover.is_null() {
                self.themes.cover = Some(None);
            } else if let Some(seq) = cover.as_u64() {
                self.themes.cover = Some(Some(seq));
            }
        }
        if let Some(palette) = line.palette {
            self.themes.palette = Some(palette.palette());
        }
        if let Some(pool) = line.pool {
            self.mapper.pool(&pool);
        }
        if let Some(values) = line.signals {
            self.mapper.signals(values, line.time.unwrap_or(0.0));
        }
        if let Some(pointer) = line.pointer {
            self.mapper.pointer(pointer);
        }
        if let Some(paused) = line.pause {
            self.paused = paused;
        }
    }
}

type Shared = Arc<(Mutex<Inbox>, Condvar)>;

/// Reads whole lines of any length until the reader closes, then marks the
/// inbox closed.
fn pump(mut reader: impl BufRead, shared: &Shared) {
    let mut line = Vec::new();

    while matches!(reader.read_until(b'\n', &mut line), Ok(n) if n > 0) {
        let (inbox, wake) = &**shared;
        inbox.lock().unwrap().take(&line);
        wake.notify_all();
        line.clear();
    }

    let (inbox, wake) = &**shared;
    inbox.lock().unwrap().closed = true;
    wake.notify_all();
}

/// Whether the main loop goes on.
#[derive(Debug, PartialEq, Eq)]
pub enum Flow {
    Run,
    /// stdin closed: rox wants this process gone.
    Closed,
}

/// The main loop's side of the reader thread.
pub struct Wire {
    shared: Shared,
}

impl Wire {
    /// Starts reading stdin.
    pub fn stdin() -> Wire {
        Wire::spawn(|| std::io::stdin().lock())
    }

    fn spawn<R: BufRead>(open: impl FnOnce() -> R + Send + 'static) -> Wire {
        let shared = Shared::default();
        let theirs = shared.clone();
        std::thread::spawn(move || pump(open(), &theirs));
        Wire { shared }
    }

    /// Waits for `hello`, the first line rox writes.
    pub fn hello(&self, within: Duration) -> Result<Hello, String> {
        let (inbox, wake) = &*self.shared;
        let (inbox, _) = wake
            .wait_timeout_while(inbox.lock().unwrap(), within, |i| {
                i.hello.is_none() && !i.closed
            })
            .unwrap();
        inbox
            .hello
            .clone()
            .ok_or_else(|| "no hello from rox".to_string())
    }

    /// Sleeps until `until`. While paused it sleeps until rox unpauses,
    /// whatever `until` says, and the bool says it was paused.
    pub fn wait(&self, until: Instant) -> (Flow, bool) {
        let (inbox, wake) = &*self.shared;
        let mut inbox = inbox.lock().unwrap();
        let mut was_paused = false;

        loop {
            if inbox.closed {
                return (Flow::Closed, was_paused);
            }
            if inbox.paused {
                was_paused = true;
                inbox = wake.wait(inbox).unwrap();
                continue;
            }

            let now = Instant::now();
            if now >= until {
                return (Flow::Run, was_paused);
            }
            inbox = wake.wait_timeout(inbox, until - now).unwrap().0;
        }
    }

    /// This step's drive, `dt` seconds after the last.
    pub fn take(&self, dt: f32) -> Drive {
        self.shared.0.lock().unwrap().mapper.take(dt)
    }

    /// The theme's lines since the last call.
    pub fn themes(&self) -> Themes {
        std::mem::take(&mut self.shared.0.lock().unwrap().themes)
    }

    /// How many beats of Ember's own have gone into the drive.
    pub fn beats(&self) -> u64 {
        self.shared.0.lock().unwrap().mapper.beats()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mapped(lines: &[&str]) -> Inbox {
        let mut inbox = Inbox::default();
        for line in lines {
            inbox.take(line.as_bytes());
        }
        inbox
    }

    const DT: f32 = 1.0 / 60.0;

    #[test]
    fn bands_sort_by_frequency() {
        let inbox = mapped(&[
            r#"{"pool":[{"id":1,"name":"band 2000-8000 Hz"},{"id":2,"name":"level"},{"id":3,"name":"band 30-120 Hz"},{"id":4,"name":"band 250-2000 Hz"}]}"#,
            r#"{"signals":[0.9,0.5,0.1,0.4],"time":1.0}"#,
        ]);
        let drive = inbox.mapper.readings();

        assert_eq!((drive.low, drive.mid, drive.high), (0.1, 0.4, 0.9));
        assert_eq!(drive.level, 0.5);
    }

    #[test]
    fn named_signals_stand_in_for_bands() {
        let inbox = mapped(&[
            r#"{"pool":[{"id":1,"name":"Bass"},{"id":2,"name":"onset 30-120 Hz"},{"id":3,"name":"Air"}]}"#,
            r#"{"signals":[0.2,1.0,0.7],"time":0.0}"#,
        ]);
        let drive = inbox.mapper.readings();

        assert_eq!((drive.low, drive.mid, drive.high), (0.2, 0.7, 0.0));
        assert_eq!(drive.pulse, 1.0);
    }

    #[test]
    fn kinds_say_what_names_cant() {
        // Every name is the user's, so only the kinds tell them apart. The
        // bands sort by `low`, and an unknown kind is a plain value that
        // doesn't stand in for a band while real bands exist.
        let inbox = mapped(&[
            r#"{"pool":[{"id":1,"name":"Air","kind":"band","low":4000,"high":12000},{"id":2,"name":"Bass","kind":"band","low":30,"high":120},{"id":3,"name":"Hits","kind":"onset","low":30,"high":120},{"id":4,"name":"Loud","kind":"level"},{"id":5,"name":"Run","kind":"aggregate"},{"id":6,"name":"Snap","kind":"trigger"},{"id":7,"name":"Body","kind":"band","low":250,"high":2000},{"id":8,"name":"Odd","kind":"spectral flux"}]}"#,
            r#"{"signals":[0.9,0.2,0.0,0.6,0.25,0.8,0.5,0.33],"time":3.0}"#,
        ]);
        let drive = inbox.mapper.readings();

        assert_eq!((drive.low, drive.mid, drive.high), (0.2, 0.5, 0.9));
        assert_eq!(drive.level, 0.6);
        assert_eq!(drive.pulse, 0.8);
        assert_eq!(drive.phase, 0.25);
        assert_eq!(inbox.mapper.kinds[7], Kind::Named);
    }

    #[test]
    fn the_shape_rox_will_send_maps_whole() {
        let inbox = mapped(&[
            r#"{"pool":[{"id":1,"name":"Bass","kind":"band","low":30,"high":120},{"id":2,"name":"Hits","kind":"onset","low":30,"high":120},{"id":3,"name":"Loud","kind":"level"},{"id":4,"name":"Run","kind":"aggregate"},{"id":5,"name":"Snap","kind":"trigger"}]}"#,
            r#"{"signals":[0.7,0.0,0.4,0.1,0.9],"time":3.0}"#,
        ]);
        let drive = inbox.mapper.readings();

        assert_eq!(
            inbox.mapper.kinds,
            [
                Kind::Band(30.0),
                Kind::Pulse,
                Kind::Level,
                Kind::Total,
                Kind::Pulse
            ]
        );
        assert_eq!((drive.low, drive.mid, drive.high), (0.7, 0.0, 0.0));
        assert_eq!((drive.level, drive.pulse, drive.phase), (0.4, 0.9, 0.1));
    }

    #[test]
    fn a_beat_is_a_pulse() {
        let mut inbox = mapped(&[
            r#"{"pool":[{"id":1,"name":"Bass","kind":"band","low":30,"high":120},{"id":2,"name":"Pulse","kind":"beat"}]}"#,
            r#"{"signals":[0.4,0.9],"time":1.0}"#,
        ]);

        assert_eq!(inbox.mapper.kinds[1], Kind::Pulse);
        assert_eq!(inbox.mapper.take(DT).pulse, 0.9);
    }

    #[test]
    fn a_kind_without_frequencies_falls_back_to_the_name() {
        let inbox = mapped(&[
            r#"{"pool":[{"id":1,"name":"band 2000-8000 Hz","kind":"band"},{"id":2,"name":"Sub","kind":"band","low":20}]}"#,
            r#"{"signals":[0.3,0.6],"time":0.0}"#,
        ]);
        let drive = inbox.mapper.readings();

        assert_eq!((drive.low, drive.mid), (0.6, 0.3));
    }

    #[test]
    fn a_pulse_is_kept_until_taken() {
        let mut inbox = mapped(&[
            r#"{"pool":[{"id":1,"name":"onset 30-120 Hz"},{"id":2,"name":"trigger 2000-8000 Hz"}]}"#,
            r#"{"signals":[0.8,0.0],"time":1.0}"#,
            r#"{"signals":[0.1,0.3],"time":1.016}"#,
        ]);

        // Whole on the first take: a pulse isn't eased.
        assert_eq!(inbox.mapper.take(DT).pulse, 0.8);
        assert_eq!(inbox.mapper.take(DT).pulse, 0.0);

        inbox.take(br#"{"signals":[0.0,0.6],"time":1.033}"#);
        assert_eq!(inbox.mapper.take(DT).pulse, 0.6);
    }

    #[test]
    fn an_empty_pool_leaves_drive_at_rest() {
        let mut inbox = mapped(&[r#"{"pool":[]}"#, r#"{"signals":[],"time":0.0}"#]);

        assert_eq!(inbox.mapper.take(DT), Drive::default());
    }

    #[test]
    fn a_step_rises_fast_and_falls_slowly() {
        let mut inbox = mapped(&[r#"{"pool":[{"id":1,"name":"band 30-120 Hz"}]}"#]);
        let feed = |inbox: &mut Inbox, value: f32, frames: u32| {
            let mut low = 0.0;
            for _ in 0..frames {
                inbox.take(format!(r#"{{"signals":[{value}],"time":1.0}}"#).as_bytes());
                low = inbox.mapper.take(DT).low;
            }
            low
        };

        // One frame of full bass doesn't pop the scene to full.
        let first = feed(&mut inbox, 1.0, 1);
        assert!(first > 0.2 && first < 0.5, "after one frame {first}");

        // A tenth of a second in, it's nearly there.
        let risen = feed(&mut inbox, 1.0, 5);
        assert!(risen > 0.9, "after six frames {risen}");

        // Falling takes several times longer than rising did: a tenth of a
        // second after the drop, more than half is still there.
        let fallen = feed(&mut inbox, 0.0, 6);
        assert!(
            fallen > 0.5,
            "a tenth of a second after it dropped {fallen}"
        );
        let gone = feed(&mut inbox, 0.0, 120);
        assert!(gone < 0.01, "two seconds after it dropped {gone}");
    }

    #[test]
    fn a_loud_track_still_swings() {
        let mut inbox = mapped(&[r#"{"pool":[{"id":1,"name":"band 30-120 Hz"}]}"#]);
        let mut feed = |value: f32| {
            inbox.take(format!(r#"{{"signals":[{value}],"time":1.0}}"#).as_bytes());
            inbox.mapper.take(DT).low
        };

        // Twenty seconds of a master that holds the bass between 0.75 and
        // 1, a beat every half second: the scene moves with each beat
        // across a good part of its range instead of sitting at the top.
        let mut seen = (1.0f32, 0.0f32);
        for frame in 0..60 * 20 {
            let beat = (frame % 30) as f32 / 30.0;
            let low = feed(1.0 - 0.25 * beat);
            if frame > 60 * 15 {
                seen = (seen.0.min(low), seen.1.max(low));
            }
        }
        assert!(seen.1 > 0.85, "the beats peak at {}", seen.1);
        assert!(seen.1 - seen.0 > 0.3, "the beats swing only {seen:?}");

        // A quiet passage after it reads quiet at once.
        let mut low = 1.0;
        for _ in 0..60 {
            low = feed(0.3);
        }
        assert!(low < 0.25, "a second into the quiet {low}");
    }

    #[test]
    fn silence_settles_when_the_lines_stop() {
        let mut inbox = mapped(&[
            r#"{"pool":[{"id":1,"name":"band 30-120 Hz"},{"id":2,"name":"level"}]}"#,
            r#"{"signals":[0.8,0.9],"time":5.0}"#,
        ]);
        for _ in 0..30 {
            inbox.mapper.take(DT);
        }

        // No more lines, as when playback stops with the values still high:
        // within two and a half seconds the scene is back at rest.
        let mut drive = Drive::default();
        for _ in 0..150 {
            drive = inbox.mapper.take(DT);
        }
        assert!(drive.low < 0.02 && drive.level < 0.02, "{drive:?}");
    }

    #[test]
    fn phase_is_an_aggregate_or_seconds_played() {
        let mut inbox = mapped(&[
            r#"{"pool":[{"id":1,"name":"level"}]}"#,
            r#"{"signals":[0.5],"time":10.0}"#,
            r#"{"signals":[0.5],"time":10.1}"#,
            r#"{"signals":[0.5],"time":40.0}"#,
            r#"{"signals":[0.5],"time":40.1}"#,
        ]);
        let played = inbox.mapper.take(DT).phase;
        assert!((played - 0.2).abs() < 1e-4, "{played}");

        inbox.take(br#"{"pool":[{"id":1,"name":"level"},{"id":2,"name":"total of 1"}]}"#);
        inbox.take(br#"{"signals":[0.5,0.37],"time":40.2}"#);
        assert_eq!(inbox.mapper.take(DT).phase, 0.37);
    }

    #[test]
    fn a_wrapping_aggregate_keeps_counting() {
        // rox wraps a total at 1. The phase carries on past it instead of
        // snapping back.
        let mut inbox = mapped(&[r#"{"pool":[{"id":1,"name":"Run","kind":"aggregate"}]}"#]);
        let mut phases = Vec::new();
        for value in [0.9, 0.97, 0.03, 0.1] {
            inbox.take(format!(r#"{{"signals":[{value}],"time":1.0}}"#).as_bytes());
            phases.push(inbox.mapper.take(DT).phase);
        }

        let expected = [0.9, 0.97, 1.03, 1.1];
        for (phase, want) in phases.iter().zip(expected) {
            assert!((phase - want).abs() < 1e-4, "{phases:?}");
        }
    }

    #[test]
    fn the_pointer_and_pause_come_as_they_are() {
        let mut inbox = mapped(&[
            r#"{"pointer":{"kind":"move","x":0.25,"y":0.5}}"#,
            r#"{"pointer":{"kind":"down","x":0.3,"y":0.5,"button":"left"}}"#,
            r#"{"pause":true}"#,
        ]);
        let drive = inbox.mapper.take(DT);
        assert_eq!(drive.pointer, Some([0.3, 0.5]));
        assert!(drive.pressed);
        assert!(inbox.paused);

        inbox.take(br#"{"pointer":{"kind":"leave"}}"#);
        let drive = inbox.mapper.take(DT);
        assert_eq!(drive.pointer, None);
        assert!(!drive.pressed);
    }

    #[test]
    fn a_long_line_is_read_whole() {
        // A pool line far past a pipe's atomic write size.
        let names: Vec<String> = (0..4000)
            .map(|i| format!(r#"{{"id":{i},"name":"band {}-{} Hz"}}"#, 4000 - i, 5000 - i))
            .collect();
        let pool = format!("{{\"pool\":[{}]}}\n", names.join(","));
        assert!(pool.len() > 100_000);

        let values = vec!["0.5"; 4000].join(",");
        let input = format!(
            "{{\"hello\":1,\"width\":64,\"height\":32,\"handle\":0}}\n{pool}{{\"signals\":[{values}],\"time\":2.5}}\n"
        );

        let wire = Wire::spawn(move || std::io::Cursor::new(input.into_bytes()));
        assert_eq!(
            wire.wait(Instant::now() + Duration::from_secs(5)).0,
            Flow::Closed
        );

        let inbox = wire.shared.0.lock().unwrap();
        assert_eq!(inbox.mapper.kinds.len(), 4000);
        assert_eq!(inbox.mapper.values.len(), 4000);
        assert_eq!(inbox.mapper.time, 2.5);
        assert_eq!(
            inbox.hello,
            Some(Hello {
                width: 64,
                height: 32,
                ..Hello::default()
            })
        );
    }

    #[test]
    fn hello_says_where_the_cover_and_the_texture_are() {
        let inbox = mapped(&[
            r#"{"hello":1,"width":1920,"height":1080,"handle":0,"cover":{"fd":4,"width":256,"height":256},"texture":{"fd":5,"width":1920,"height":1080,"allocation_size":8847360,"memory_type":0,"handle_type":"opaque-fd","format":37,"view_formats":[43,37],"flags":8,"usage":31,"tiling":0,"layout":1,"device_uuid":"00000000100000000000000000000000","driver_uuid":"414d442d4d4553412d44525600000000"}}"#,
        ]);
        let hello = inbox.hello.unwrap();

        assert_eq!(
            hello.cover,
            Some(CoverHello {
                fd: Some(4),
                handle: None,
                width: 256,
                height: 256
            })
        );
        let texture = hello.texture.unwrap();
        assert_eq!((texture.fd, texture.format, texture.usage), (5, 37, 31));
        assert_eq!(texture.view_formats, [43, 37]);
        assert_eq!(texture.allocation_size, 8_847_360);
    }

    #[test]
    fn a_plain_hello_has_neither() {
        let inbox = mapped(&[r#"{"hello":1,"width":1280,"height":720,"handle":0}"#]);
        let hello = inbox.hello.unwrap();
        assert_eq!((hello.cover, hello.texture), (None, None));
        assert_eq!(inbox.themes, Themes::default());
    }

    #[test]
    fn cover_lines_say_a_counter_or_none() {
        let mut inbox = mapped(&[r#"{"cover":2}"#]);
        assert_eq!(std::mem::take(&mut inbox.themes).cover, Some(Some(2)));

        inbox.take(br#"{"cover":null}"#);
        assert_eq!(std::mem::take(&mut inbox.themes).cover, Some(None));
    }

    #[test]
    fn a_palette_line_is_read_whole() {
        let inbox = mapped(&[
            r##"{"palette":{"background":"#121212","surface":"#181818","text":"#c0c0c0","muted":"#808080","accent":"#ffb300","highlight":"#facc15","dark":true,"art_primary":"#3050d0"}}"##,
        ]);
        let palette = inbox.themes.palette.unwrap().unwrap();

        assert!(palette.dark);
        assert_eq!(palette.background, theme::hex("#121212").unwrap());
        assert_eq!(palette.art_primary, theme::hex("#3050d0"));
        assert_eq!(palette.art_secondary, None);
    }

    #[test]
    fn a_ringing_kick_fires_bursts_rox_onset_misses() {
        // A loud master: the low band jumps to 0.98 on each kick at 140
        // bpm and only falls to 0.86 between them, the level held high.
        // rox's onset never fires on it, so every pulse is Ember's own.
        let mut inbox = mapped(&[
            r#"{"pool":[{"id":1,"name":"band 30-120 Hz"},{"id":2,"name":"level"},{"id":3,"name":"onset 30-120 Hz"}]}"#,
        ]);
        let mut trigger = crate::sim::Trigger::default();
        let tuning = crate::sim::Tuning::default();
        let period = 60.0 / 140.0;
        let mut band = 0.86f32;
        let mut bursts = 0;

        for frame in 0..60 * 10 {
            let since = (frame as f32 * DT) % period;
            let raw = 0.86 + 0.12 * (-since / 0.25).exp();
            let rate = if raw > band { 21.5 } else { 5.7 };
            band += (raw - band) * (rate * DT).min(1.0);

            inbox.take(format!(r#"{{"signals":[{band},0.9,0.0],"time":1.0}}"#).as_bytes());
            let drive = inbox.mapper.take(DT);
            bursts += usize::from(trigger.fires(drive.pulse, &tuning, DT));
        }

        // 23 kicks in ten seconds. The first few go to the ranges settling.
        assert!((18..=24).contains(&bursts), "{bursts} bursts");
        assert_eq!(inbox.mapper.beats() as usize, bursts);
    }

    #[test]
    fn closing_stdin_ends_a_pause() {
        let wire = Wire::spawn(|| std::io::Cursor::new(b"{\"pause\":true}\n".to_vec()));

        assert_eq!(
            wire.wait(Instant::now() + Duration::from_secs(5)).0,
            Flow::Closed
        );
    }
}
