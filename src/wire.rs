use std::io::BufRead;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Deserializer};

use crate::beat::{self, Beat, Reading};
use crate::drive::{Drive, Jets};
use crate::mode::{MAX_JETS, Mode};
use crate::slices::{self, Reduce, Slice};
use crate::spectrum::{LOG_BINS, Snapshot};
use crate::theme::{self, Palette};

#[derive(Debug, Default, Deserialize)]
struct Line {
    hello: Option<u32>,
    width: Option<u32>,
    height: Option<u32>,
    handle: Option<u64>,
    pool: Option<Vec<PoolEntry>>,
    signals: Option<Vec<f32>>,
    time: Option<f32>,
    playing: Option<bool>,
    pointer: Option<Pointer>,
    pause: Option<bool>,
    #[serde(default, deserialize_with = "present")]
    max_fps: Option<serde_json::Value>,
    /// `null` means something here, so a key that's there is told from one that isn't.
    #[serde(default, deserialize_with = "present")]
    cover: Option<serde_json::Value>,
    texture: Option<serde_json::Value>,
    spectrum: Option<SpectrumHello>,
    palette: Option<PaletteLine>,
    frames: Option<Size>,
    size: Option<Size>,
    settings: Option<Values>,
    /// Read as any JSON value, so one that isn't a string can't refuse the whole hello.
    host: Option<serde_json::Value>,
    #[serde(default, deserialize_with = "present")]
    tempo: Option<serde_json::Value>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Host {
    #[default]
    Panel,
    Target,
    Backdrop,
}

impl Host {
    pub fn name(self) -> &'static str {
        match self {
            Host::Panel => "panel",
            Host::Target => "target",
            Host::Backdrop => "backdrop",
        }
    }

    pub fn from_name(name: &str) -> Option<Host> {
        [Host::Panel, Host::Target, Host::Backdrop]
            .into_iter()
            .find(|host| host.name() == name)
    }

    fn of(value: Option<&serde_json::Value>) -> Host {
        value
            .and_then(serde_json::Value::as_str)
            .and_then(Host::from_name)
            .unwrap_or_default()
    }
}

pub type Values = serde_json::Map<String, serde_json::Value>;

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct Size {
    #[serde(default)]
    pub width: u32,
    #[serde(default)]
    pub height: u32,
}

fn present<'de, D: Deserializer<'de>>(d: D) -> Result<Option<serde_json::Value>, D::Error> {
    serde_json::Value::deserialize(d).map(Some)
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct CoverHello {
    pub fd: Option<i32>,
    pub handle: Option<u64>,
    #[serde(default)]
    pub width: u32,
    #[serde(default)]
    pub height: u32,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq)]
pub struct SpectrumHello {
    pub fd: Option<i32>,
    pub handle: Option<u64>,
    #[serde(default)]
    pub bytes: u64,
    #[serde(default)]
    pub log_bins: u32,
    #[serde(default)]
    pub rate: f32,
}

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

/// The texture rox lends on Windows: a Direct3D 11 texture shared by NT handle.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct D3dTextureHello {
    pub handle: u64,
    pub width: u32,
    pub height: u32,
    pub handle_type: String,
    pub format: i32,
    #[serde(default)]
    pub view_formats: Vec<i32>,
    pub bind_flags: u32,
    pub misc_flags: u32,
    pub adapter_luid: String,
}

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
    stage: Option<String>,
}

impl PaletteLine {
    fn describe(&self) -> String {
        format!(
            "{}, background {}, stage {}, accent {}",
            match self.dark {
                Some(false) => "light",
                _ => "dark",
            },
            self.background,
            self.stage.as_deref().unwrap_or("none"),
            self.accent
        )
    }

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
            stage: optional(&self.stage),
        })
    }
}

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

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PointerTally {
    moves: u32,
    downs: [u32; 5],
    ups: [u32; 5],
    scroll: (f32, f32),
    leaves: u32,
}

impl PointerTally {
    const BUTTONS: [&str; 5] = ["left", "middle", "right", "back", "forward"];

    fn note(&mut self, pointer: &Pointer) {
        let button = pointer
            .button
            .as_deref()
            .and_then(|b| Self::BUTTONS.iter().position(|name| *name == b));
        match (pointer.kind.as_str(), button) {
            ("move", _) => self.moves += 1,
            ("down", Some(b)) => self.downs[b] += 1,
            ("up", Some(b)) => self.ups[b] += 1,
            ("leave", _) => self.leaves += 1,
            ("scroll", _) => match pointer.dy.filter(|d| d.is_finite()) {
                Some(dy) if dy > 0.0 => self.scroll.0 += dy,
                Some(dy) => self.scroll.1 += dy,
                None => {}
            },
            _ => {}
        }
    }

    pub fn describe(&self) -> Option<String> {
        if *self == PointerTally::default() {
            return None;
        }

        let mut parts = vec![format!("{} moves", self.moves)];
        for (i, name) in Self::BUTTONS.iter().enumerate() {
            if self.downs[i] + self.ups[i] > 0 {
                parts.push(format!("{name} {} down {} up", self.downs[i], self.ups[i]));
            }
        }
        if self.scroll != (0.0, 0.0) {
            parts.push(format!(
                "scroll {:+.1} and {:+.1} lines",
                self.scroll.0, self.scroll.1
            ));
        }
        if self.leaves > 0 {
            parts.push(format!("{} leaves", self.leaves));
        }
        Some(parts.join(", "))
    }
}

#[derive(Debug, Deserialize)]
struct Pointer {
    kind: String,
    x: Option<f32>,
    y: Option<f32>,
    #[serde(default)]
    button: Option<String>,
    #[serde(default)]
    dy: Option<f32>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Hello {
    pub width: u32,
    pub height: u32,
    pub handle: u64,
    pub cover: Option<CoverHello>,
    pub texture: Option<TextureHello>,
    pub d3d_texture: Option<D3dTextureHello>,
    pub spectrum: Option<SpectrumHello>,
    pub frames: Option<Size>,
    pub settings: Option<Values>,
    pub host: Host,
}

#[derive(Debug, Default, PartialEq)]
pub struct Themes {
    pub palette: Option<Option<Palette>>,
    pub cover: Option<Option<u64>>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Band(f32),
    Level,
    Pulse,
    Total,
    Named,
}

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

const ONSET_FIRES: f32 = 0.15;

const LOW_EASE: (f32, f32) = (0.03, 0.2);
const MID_EASE: (f32, f32) = (0.04, 0.28);
const HIGH_EASE: (f32, f32) = (0.03, 0.16);
const LEVEL_EASE: (f32, f32) = (0.04, 0.4);

/// rox stops sending a second after playback stops, and a value left high would hold the scene up.
const STALE: f32 = 1.0;

const ADAPT: f32 = 0.65;

const CEILING_FALL: f32 = 3.0;
const FLOOR_RISE: f32 = 2.0;

const FLOOR_FALL: f32 = 0.5;

const SPAN: f32 = 0.15;

const LOUD_EASE: (f32, f32) = (0.05, 0.8);

const OPEN_AT: f32 = 0.86;
const OPEN_SPAN: f32 = 0.4;
const SENSITIVITY_STEP: f32 = 0.006;

const AUDIBLE: (f32, f32) = (0.2, 0.4);
const QUIET_FLOOR: f32 = 0.3;

const JET_EASE: (f32, f32) = (0.035, 0.2);

const JET_SPAN: f32 = 0.2;

const PRESENCE: (f32, f32) = (-0.6, -0.3);

const NOTE_EASE: f32 = 0.03;

const NOTE_GATE: f32 = 0.35;

const SPECTRUM_STALE: f32 = 0.5;

const CLICK_SLOP: f32 = 0.01;
const CLICK_TIME: f32 = 0.35;

const SCROLL_HELD: f32 = 6.0;

#[derive(Clone, Copy, Debug, Default)]
struct Range {
    floor: f32,
    ceiling: f32,
}

impl Range {
    fn adapt(&mut self, value: f32, share: f32, dt: f32) -> f32 {
        self.adapt_over(value, SPAN, share, dt)
    }

    fn adapt_over(&mut self, value: f32, narrowest: f32, share: f32, dt: f32) -> f32 {
        let place = self.place(value, narrowest, dt);
        value + (place - value) * ADAPT * share
    }

    fn place(&mut self, value: f32, narrowest: f32, dt: f32) -> f32 {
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

        let span = (self.ceiling - self.floor).max(narrowest);
        ((value - self.floor) / span).clamp(0.0, 1.0)
    }
}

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

#[derive(Debug)]
pub struct Mapper {
    kinds: Vec<Kind>,
    bands: Vec<usize>,
    values: Vec<f32>,
    time: f32,
    pointer: Option<[f32; 2]>,
    orbit: bool,
    stir: bool,
    poke: Option<[f32; 2]>,
    reset: bool,
    scroll: f32,
    orbit_from: Option<([f32; 2], f32)>,
    pulse: f32,
    played: f32,
    played_from: Option<f32>,
    /// rox wraps the aggregate at 1, and a phase that jumps back would snap whatever it turns.
    total: f32,
    total_from: Option<f32>,
    quiet: f32,
    low: Eased,
    mid: Eased,
    high: Eased,
    level: Eased,
    ranges: [Range; 4],
    beat: Beat,
    no_beat: bool,
    last_pulse: f32,
    beats: u64,
    high_beats: u64,

    line_playing: Option<bool>,
    spectrum: Option<(Snapshot, Option<f32>)>,
    reduce: Reduce,
    slices: Vec<Slice>,
    jets: Vec<(Range, Eased)>,
    notes: Vec<f32>,
    sub: Slice,
    kit: Slice,
    sub_beat: Beat,
    kit_beat: Beat,
    sub_range: Range,
    kit_range: Range,

    loud: f32,
    sensitivity: f32,
}

impl Default for Mapper {
    fn default() -> Mapper {
        let count = Mode::default().jets();
        Mapper {
            kinds: Vec::new(),
            bands: Vec::new(),
            values: Vec::new(),
            time: 0.0,
            pointer: None,
            orbit: false,
            stir: false,
            poke: None,
            reset: false,
            scroll: 0.0,
            orbit_from: None,
            pulse: 0.0,
            played: 0.0,
            played_from: None,
            total: 0.0,
            total_from: None,
            quiet: 0.0,
            low: Eased::default(),
            mid: Eased::default(),
            high: Eased::default(),
            level: Eased::default(),
            ranges: [Range::default(); 4],
            beat: Beat::default(),
            no_beat: false,
            last_pulse: 0.0,
            beats: 0,
            high_beats: 0,
            line_playing: None,
            spectrum: None,
            reduce: Reduce::default(),
            slices: slices::slices(count),
            jets: vec![(Range::default(), Eased::default()); count],
            notes: vec![0.0; count],
            sub: slices::sub(),
            kit: slices::kit(),
            sub_beat: Beat::with(beat::Tuning::SUB),
            kit_beat: Beat::with(beat::Tuning::KIT),
            sub_range: Range::default(),
            kit_range: Range::default(),
            loud: 0.0,
            sensitivity: 50.0,
        }
    }
}

impl Mapper {
    pub fn without_beat() -> Mapper {
        Mapper {
            no_beat: true,
            ..Mapper::default()
        }
    }

    pub fn beats(&self) -> u64 {
        self.beats
    }

    pub fn high_beats(&self) -> u64 {
        self.high_beats
    }

    pub fn set_jets(&mut self, count: usize) {
        let count = count.min(MAX_JETS);
        if count != self.slices.len() {
            self.slices = slices::slices(count);
            self.jets = vec![(Range::default(), Eased::default()); count];
            self.notes = vec![0.0; count];
        }
    }

    pub fn set_sensitivity(&mut self, sensitivity: f32) {
        self.sensitivity = if sensitivity.is_finite() {
            sensitivity.clamp(0.0, 100.0)
        } else {
            50.0
        };
    }

    fn opening(&self) -> f32 {
        let full = OPEN_AT - SENSITIVITY_STEP * (self.sensitivity - 50.0);
        let open = smoothstep((full - OPEN_SPAN, full), self.loud);

        let audible = smoothstep(AUDIBLE, self.loud);
        open.max(QUIET_FLOOR * audible)
    }

    pub fn set_reduce(&mut self, reduce: Reduce) {
        self.reduce = reduce;
    }

    pub fn slices(&self) -> &[Slice] {
        &self.slices
    }

    pub fn spectrum(&mut self, snapshot: Snapshot, age: Option<f32>) {
        self.spectrum = Some((snapshot, age));
    }

    pub fn playing(&mut self, playing: bool) {
        self.line_playing = Some(playing);
    }

    fn is_playing(&self) -> Option<bool> {
        if let Some(playing) = self.line_playing {
            return Some(playing && self.quiet <= STALE);
        }

        self.spectrum
            .map(|(snapshot, age)| snapshot.playing && age.is_none_or(|age| age <= SPECTRUM_STALE))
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

        self.values.clear();
        self.total_from = None;
    }

    pub fn signals(&mut self, values: Vec<f32>, time: f32) {
        for (value, kind) in values.iter().zip(&self.kinds) {
            if *kind == Kind::Pulse && value.is_finite() {
                self.pulse = self.pulse.max(*value);
            }
        }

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
        let at = match (pointer.x, pointer.y) {
            (Some(x), Some(y)) if x.is_finite() && y.is_finite() => {
                Some([x.clamp(0.0, 1.0), y.clamp(0.0, 1.0)])
            }
            _ => None,
        };
        if let Some(at) = at {
            self.pointer = Some(at);
        }

        let button = pointer.button.as_deref().unwrap_or("middle");
        match (pointer.kind.as_str(), button) {
            ("leave", _) => {
                self.pointer = None;
                self.orbit = false;
                self.stir = false;
                self.orbit_from = None;
            }
            ("down", "left") => {
                self.stir = true;
                self.poke = at.or(self.pointer);
            }
            ("up", "left") => self.stir = false,
            ("down", "middle" | "right") => {
                self.orbit = true;
                self.orbit_from = at.or(self.pointer).map(|p| (p, 0.0));
            }
            ("up", "middle" | "right") => {
                self.orbit = false;
                if let (Some((from, held)), Some(to)) =
                    (self.orbit_from.take(), at.or(self.pointer))
                {
                    let moved = (to[0] - from[0]).hypot(to[1] - from[1]);
                    self.reset |= moved < CLICK_SLOP && held < CLICK_TIME;
                }
            }
            ("scroll", _) => {
                if let Some(dy) = pointer.dy.filter(|d| d.is_finite()) {
                    self.scroll = (self.scroll + dy).clamp(-SCROLL_HELD, SCROLL_HELD);
                }
            }
            _ => {}
        }
    }

    fn readings(&self) -> Drive {
        let stale = self.quiet > STALE || self.line_playing == Some(false);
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
            orbit: self.orbit,
            stir: self.stir,
            poke: self.poke,
            reset: self.reset,
            scroll: self.scroll,
            ..Drive::default()
        }
    }

    pub fn take(&mut self, dt: f32) -> Drive {
        self.quiet += dt;
        let read = self.readings();
        let playing = self.is_playing();

        let has = |kind: Kind| self.kinds.contains(&kind);
        let row = self.row(playing);
        let raw_level = match &row {
            Some(row) if !has(Kind::Level) => row.iter().copied().fold(0.0, f32::max),
            _ => read.level,
        };

        let clean_level = if raw_level.is_finite() {
            raw_level.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let tau = if clean_level > self.loud {
            LOUD_EASE.0
        } else {
            LOUD_EASE.1
        };
        self.loud += (clean_level - self.loud) * (1.0 - (-dt / tau).exp());

        let open = if has(Kind::Level) || row.is_some() {
            self.opening()
        } else {
            1.0
        };

        let mut adapted = [read.low, read.mid, read.high, raw_level];
        for (value, range) in adapted.iter_mut().zip(&mut self.ranges) {
            let clean = if value.is_finite() {
                value.clamp(0.0, 1.0)
            } else {
                0.0
            };
            *value = range.adapt(clean, open, dt);
        }
        let [low, mid, high, level] = adapted;

        let onset = read.pulse >= ONSET_FIRES && read.pulse > self.last_pulse + 0.05;
        self.last_pulse = read.pulse;

        let (jets, own, kit) = match &row {
            Some(row) => self.spectrum_step(row, raw_level, open, onset, dt),
            None => {
                let own = self.beat.step(
                    Reading {
                        low: read.low,
                        level: read.level,
                        place: low,
                        onset,
                    },
                    dt,
                );
                (None, own, 0.0)
            }
        };
        let (own, kit) = if self.no_beat { (0.0, 0.0) } else { (own, kit) };
        if own > 0.0 {
            self.beats += 1;
        }
        if kit > 0.0 {
            self.high_beats += 1;
        }

        let mut tone = [0.0; crate::drive::TONES];
        match &row {
            Some(row) => {
                let width = LOG_BINS / crate::drive::TONES;
                for (band, bins) in tone.iter_mut().zip(row.chunks(width)) {
                    *band = bins.iter().sum::<f32>() / width as f32;
                }
            }
            None => tone[..3].copy_from_slice(&[read.low, read.mid, read.high]),
        }
        let heard = crate::drive::Hearing {
            loudness: if raw_level.is_finite() {
                raw_level.clamp(0.0, 1.0)
            } else {
                0.0
            },
            tone,
            beat: own > 0.0 || onset,
        };

        let hits = open * open;

        let mut drive = Drive {
            low: self.low.toward(low, LOW_EASE, dt),
            mid: self.mid.toward(mid, MID_EASE, dt),
            high: self.high.toward(high, HIGH_EASE, dt),
            level: self.level.toward(level, LEVEL_EASE, dt),
            pulse: read.pulse.max(own) * hits,
            high_pulse: kit * hits,
            open,
            jets,
            playing,
            heard,
            ..read
        };

        if let Some(jets) = &jets
            && jets.count > 0
            && !self.kinds.iter().any(|k| matches!(k, Kind::Band(_)))
        {
            let third = |part: usize| {
                let from = (part * jets.count / 3).min(jets.count - 1);
                let to = ((part + 1) * jets.count / 3).clamp(from + 1, jets.count);
                jets.energy[from..to].iter().sum::<f32>() / (to - from) as f32
            };
            drive.low = third(0);
            drive.mid = third(1);
            drive.high = third(2);
        }

        self.pulse = 0.0;
        self.poke = None;
        self.reset = false;
        self.scroll = 0.0;
        if let Some((_, held)) = &mut self.orbit_from {
            *held += dt;
        }
        drive
    }

    fn row(&self, playing: Option<bool>) -> Option<[f32; LOG_BINS]> {
        let (snapshot, _) = self.spectrum?;
        Some(if playing == Some(false) {
            [0.0; LOG_BINS]
        } else {
            snapshot.log
        })
    }

    fn spectrum_step(
        &mut self,
        row: &[f32; LOG_BINS],
        level: f32,
        open: f32,
        onset: bool,
        dt: f32,
    ) -> (Option<Jets>, f32, f32) {
        let mut jets = Jets {
            count: self.slices.len(),
            ..Jets::default()
        };
        let mut raw = [0.0; MAX_JETS];
        let mut places = [0.0; MAX_JETS];
        for ((slice, (range, _)), (raw, place)) in self
            .slices
            .iter()
            .zip(&mut self.jets)
            .zip(raw.iter_mut().zip(&mut places))
        {
            *raw = slice.read(row, self.reduce);
            *place = range.place(*raw, JET_SPAN, dt);
        }

        let loudest = self
            .jets
            .iter()
            .map(|(range, _)| range.ceiling)
            .fold(0.0, f32::max);
        for (i, (range, eased)) in self.jets.iter_mut().enumerate() {
            let present = smoothstep(PRESENCE, range.ceiling - loudest);
            let adapted = raw[i] + (places[i] - raw[i]) * ADAPT * present * open;
            jets.energy[i] = eased.toward(adapted, JET_EASE, dt);
        }

        for (i, (slice, note)) in self.slices.iter().zip(&mut self.notes).enumerate() {
            if places[i] >= NOTE_GATE
                && let Some(pitch) = slice.pitch(row)
            {
                *note += (pitch - *note) * (1.0 - (-dt / NOTE_EASE).exp());
            }
            jets.pitch[i] = *note;
        }

        let sub = self.sub.read(row, Reduce::Mean);
        let sub_place = self.sub_range.adapt_over(sub, JET_SPAN, 1.0, dt);
        let own = self.sub_beat.step(
            Reading {
                low: sub,
                level,
                place: sub_place,
                onset,
            },
            dt,
        );

        let kit = self.kit.read(row, Reduce::Mean);
        let kit_place = self.kit_range.adapt_over(kit, JET_SPAN, 1.0, dt);
        let hit = self.kit_beat.step(
            Reading {
                low: kit,
                level,
                place: kit_place,
                onset: false,
            },
            dt,
        );

        (Some(jets), own, hit)
    }
}

fn smoothstep((from, to): (f32, f32), x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[derive(Default)]
struct Inbox {
    mapper: Mapper,
    hello: Option<Hello>,
    themes: Themes,
    size: Option<Size>,
    settings: Option<Values>,
    paused: bool,
    max_fps: Option<f32>,
    closed: bool,
    pointers: PointerTally,
    palette_said: String,
    tempo: Option<Option<f32>>,
}

impl Inbox {
    fn take(&mut self, line: &[u8]) {
        let Ok(line) = serde_json::from_slice::<Line>(line) else {
            return;
        };

        if line.hello.is_some() {
            let cover = line
                .cover
                .and_then(|value| serde_json::from_value::<CoverHello>(value).ok());
            // Linux's Vulkan texture and Windows' Direct3D one share no required key.
            let texture = line
                .texture
                .as_ref()
                .and_then(|value| serde_json::from_value::<TextureHello>(value.clone()).ok());
            let d3d_texture = line
                .texture
                .and_then(|value| serde_json::from_value::<D3dTextureHello>(value).ok());
            self.hello = Some(Hello {
                width: line.width.unwrap_or(0),
                height: line.height.unwrap_or(0),
                handle: line.handle.unwrap_or(0),
                cover,
                texture,
                d3d_texture,
                spectrum: line.spectrum,
                frames: line.frames,
                settings: line.settings,
                host: Host::of(line.host.as_ref()),
            });
        } else if let Some(size) = line.size {
            self.size = Some(size);
        } else if let Some(settings) = line.settings {
            self.settings = Some(settings);
        } else if let Some(cover) = line.cover {
            if cover.is_null() {
                self.themes.cover = Some(None);
            } else if let Some(seq) = cover.as_u64() {
                self.themes.cover = Some(Some(seq));
            }
        }
        if let Some(palette) = line.palette {
            let said = palette.describe();
            if said != self.palette_said {
                log::info!("palette: {said}");
                self.palette_said = said;
            }
            self.themes.palette = Some(palette.palette());
        }
        if let Some(tempo) = line.tempo {
            if tempo.is_null() {
                self.tempo = Some(None);
            } else if let Some(bpm) = tempo.as_f64().map(|bpm| bpm as f32)
                && bpm.is_finite()
                && bpm > 0.0
            {
                self.tempo = Some(Some(bpm));
            }
        }
        if let Some(pool) = line.pool {
            self.mapper.pool(&pool);
        }
        if let Some(values) = line.signals {
            self.mapper.signals(values, line.time.unwrap_or(0.0));
            if let Some(playing) = line.playing {
                self.mapper.playing(playing);
            }
        }
        if let Some(pointer) = line.pointer {
            self.pointers.note(&pointer);
            self.mapper.pointer(pointer);
        }
        if let Some(paused) = line.pause {
            self.paused = paused;
        }
        if let Some(limit) = line.max_fps {
            self.max_fps = limit
                .as_f64()
                .map(|fps| fps as f32)
                .filter(|fps| fps.is_finite() && *fps > 0.0);
        }
    }
}

type Shared = Arc<(Mutex<Inbox>, Condvar)>;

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

#[derive(Debug, PartialEq, Eq)]
pub enum Flow {
    Run,
    Closed,
}

pub struct Wire {
    shared: Shared,
}

impl Wire {
    pub fn stdin() -> Wire {
        Wire::spawn(|| std::io::stdin().lock())
    }

    fn spawn<R: BufRead>(open: impl FnOnce() -> R + Send + 'static) -> Wire {
        let shared = Shared::default();
        let theirs = shared.clone();
        std::thread::spawn(move || pump(open(), &theirs));
        Wire { shared }
    }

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

    /// The most frames a second rox will show, or None when nothing holds it.
    pub fn max_fps(&self) -> Option<f32> {
        self.shared.0.lock().unwrap().max_fps
    }

    pub fn take(&self, dt: f32) -> Drive {
        self.shared.0.lock().unwrap().mapper.take(dt)
    }

    pub fn themes(&self) -> Themes {
        std::mem::take(&mut self.shared.0.lock().unwrap().themes)
    }

    pub fn beats(&self) -> (u64, u64) {
        let inbox = self.shared.0.lock().unwrap();
        (inbox.mapper.beats(), inbox.mapper.high_beats())
    }

    pub fn set_sensitivity(&self, sensitivity: f32) {
        self.shared
            .0
            .lock()
            .unwrap()
            .mapper
            .set_sensitivity(sensitivity);
    }

    pub fn set_jets(&self, count: usize) {
        self.shared.0.lock().unwrap().mapper.set_jets(count);
    }

    pub fn spectrum(&self, snapshot: Snapshot, age: Option<f32>) {
        self.shared.0.lock().unwrap().mapper.spectrum(snapshot, age);
    }

    pub fn size(&self) -> Option<Size> {
        self.shared.0.lock().unwrap().size.take()
    }

    pub fn settings(&self) -> Option<Values> {
        self.shared.0.lock().unwrap().settings.take()
    }

    /// What rox last said of the playing track's tempo, once: `Some(None)` when it has none.
    pub fn tempo(&self) -> Option<Option<f32>> {
        self.shared.0.lock().unwrap().tempo.take()
    }

    pub fn pointers(&self) -> PointerTally {
        std::mem::take(&mut self.shared.0.lock().unwrap().pointers)
    }

    pub fn line(&self, line: &[u8]) {
        let (inbox, wake) = &*self.shared;
        inbox.lock().unwrap().take(line);
        wake.notify_all();
    }

    pub fn reading(reader: impl BufRead + Send + 'static) -> Wire {
        Wire::spawn(move || reader)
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

        assert_eq!(inbox.mapper.take(DT).pulse, 0.8);
        assert_eq!(inbox.mapper.take(DT).pulse, 0.0);

        inbox.take(br#"{"signals":[0.0,0.6],"time":1.033}"#);
        assert_eq!(inbox.mapper.take(DT).pulse, 0.6);
    }

    #[test]
    fn an_empty_pool_leaves_drive_at_rest() {
        let mut inbox = mapped(&[r#"{"pool":[]}"#, r#"{"signals":[],"time":0.0}"#]);

        assert_eq!(
            inbox.mapper.take(DT),
            Drive {
                open: 1.0,
                ..Drive::default()
            }
        );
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

        let first = feed(&mut inbox, 1.0, 1);
        assert!(first > 0.2 && first < 0.5, "after one frame {first}");

        let risen = feed(&mut inbox, 1.0, 5);
        assert!(risen > 0.9, "after six frames {risen}");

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

        let mut low = 1.0;
        for _ in 0..60 {
            low = feed(0.3);
        }
        assert!(low < 0.25, "a second into the quiet {low}");
    }

    #[test]
    fn a_quiet_master_stays_quiet_and_its_kicks_dont_flare() {
        let run = |offset: f32, sensitivity: f32| {
            let mut inbox = mapped(&[
                r#"{"pool":[{"id":1,"name":"Bass","kind":"band","low":30,"high":120},{"id":2,"name":"Level","kind":"level"},{"id":3,"name":"Kick","kind":"onset","low":30,"high":120}]}"#,
            ]);
            inbox.mapper.set_sensitivity(sensitivity);
            let (mut top, mut pulse) = (0.0f32, 0.0f32);
            for frame in 0..60 * 12 {
                let beat = (frame % 30) as f32 / 30.0;
                let low = (1.0 - 0.25 * beat - offset).max(0.0);
                let onset = if frame % 30 == 0 { 1.0 } else { 0.0 };
                let line = format!(
                    r#"{{"signals":[{low},{},{onset}],"time":1.0,"playing":true}}"#,
                    low.min(1.0)
                );
                inbox.take(line.as_bytes());
                let drive = inbox.mapper.take(DT);
                if frame > 60 * 8 {
                    top = top.max(drive.low);
                    pulse = pulse.max(drive.pulse);
                }
            }
            (top, pulse)
        };

        let (loud, loud_pulse) = run(0.0, 50.0);
        let (quiet, quiet_pulse) = run(0.55, 50.0);
        assert!(loud > 0.8 && loud_pulse > 0.9, "{loud} {loud_pulse}");
        assert!(quiet < 0.5, "a quiet master's bass still reaches {quiet}");
        assert!(quiet_pulse < 0.15, "its kicks still flare at {quiet_pulse}");

        let (opened, opened_pulse) = run(0.55, 100.0);
        assert!(
            opened > quiet + 0.1 && opened_pulse > 0.3,
            "{opened} {opened_pulse}"
        );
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
    fn rox_says_the_tempo_or_that_it_has_none() {
        let mut inbox = mapped(&[r#"{"pool":[]}"#]);
        assert_eq!(inbox.tempo, None, "nothing said yet, as from an older rox");

        inbox.take(br#"{"tempo":128.0}"#);
        assert_eq!(inbox.tempo.take(), Some(Some(128.0)));
        inbox.take(br#"{"tempo":null}"#);
        assert_eq!(inbox.tempo.take(), Some(None));

        for odd in [r#"{"tempo":"fast"}"#, r#"{"tempo":-4}"#, r#"{"tempo":0}"#] {
            inbox.take(odd.as_bytes());
            assert_eq!(inbox.tempo, None, "{odd}");
        }
        inbox.take(br#"{"tempo":96,"later":true}"#);
        assert_eq!(inbox.tempo.take(), Some(Some(96.0)));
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
        assert!(drive.stir && !drive.orbit);
        assert_eq!(drive.poke, Some([0.3, 0.5]));
        assert!(inbox.paused);

        let drive = inbox.mapper.take(DT);
        assert!(drive.stir && drive.poke.is_none());

        inbox.take(br#"{"pointer":{"kind":"leave"}}"#);
        let drive = inbox.mapper.take(DT);
        assert_eq!(drive.pointer, None);
        assert!(!drive.stir && !drive.orbit);
    }

    #[test]
    fn each_button_does_its_own_thing() {
        let mut inbox = mapped(&[
            r#"{"pointer":{"kind":"move","x":0.5,"y":0.5}}"#,
            r#"{"pointer":{"kind":"down","x":0.5,"y":0.5,"button":"middle"}}"#,
        ]);
        let drive = inbox.mapper.take(DT);
        assert!(drive.orbit && !drive.stir && drive.poke.is_none());

        inbox.take(br#"{"pointer":{"kind":"up","x":0.5,"y":0.5,"button":"middle"}}"#);
        let drive = inbox.mapper.take(DT);
        assert!(!drive.orbit && drive.reset);
        assert!(!inbox.mapper.take(DT).reset);

        inbox.take(br#"{"pointer":{"kind":"down","x":0.2,"y":0.5,"button":"right"}}"#);
        inbox.take(br#"{"pointer":{"kind":"move","x":0.6,"y":0.5}}"#);
        assert!(inbox.mapper.take(DT).orbit);
        inbox.take(br#"{"pointer":{"kind":"up","x":0.6,"y":0.5,"button":"right"}}"#);
        assert!(!inbox.mapper.take(DT).reset);

        inbox.take(br#"{"pointer":{"kind":"down","x":0.7,"y":0.3,"button":"left"}}"#);
        inbox.take(br#"{"pointer":{"kind":"up","x":0.7,"y":0.3,"button":"left"}}"#);
        inbox.take(br#"{"pointer":{"kind":"down","x":0.7,"y":0.3,"button":"back"}}"#);
        for _ in 0..40 {
            inbox.take(br#"{"pointer":{"kind":"scroll","x":0.7,"y":0.3,"dx":0.0,"dy":1.0}}"#);
        }
        let drive = inbox.mapper.take(DT);
        assert_eq!(drive.poke, Some([0.7, 0.3]));
        assert!(!drive.stir && !drive.orbit);
        assert_eq!(drive.scroll, SCROLL_HELD);

        inbox.take(br#"{"pointer":{"kind":"move","x":7.0,"y":-3.0}}"#);
        assert_eq!(inbox.mapper.take(DT).pointer, Some([1.0, 0.0]));
    }

    #[test]
    fn a_long_line_is_read_whole() {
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
        assert_eq!(hello.d3d_texture, None);
        let texture = hello.texture.unwrap();
        assert_eq!((texture.fd, texture.format, texture.usage), (5, 37, 31));
        assert_eq!(texture.view_formats, [43, 37]);
        assert_eq!(texture.allocation_size, 8_847_360);
    }

    /// Copied from rox's examples/renderers/hello, which rox holds its own code to.
    #[test]
    fn hello_reads_as_each_system_writes_it() {
        for (system, lines, texture) in [
            ("linux", include_str!("../tests/hello/linux.jsonl"), true),
            ("macos", include_str!("../tests/hello/macos.jsonl"), false),
            (
                "windows",
                include_str!("../tests/hello/windows.jsonl"),
                false,
            ),
            ("later", include_str!("../tests/hello/later.jsonl"), false),
        ] {
            for line in lines.lines() {
                let inbox = mapped(&[line]);
                let hello = inbox.hello.unwrap_or_else(|| panic!("{system}: {line}"));
                assert!(hello.width > 0 && hello.height > 0, "{system}");

                if hello.cover.is_some() {
                    assert_eq!(hello.texture.is_some(), texture, "{system}");
                    assert_eq!(hello.d3d_texture.is_some(), system == "windows", "{system}");
                    assert_eq!(inbox.max_fps, Some(30.0), "{system}");
                }
            }
        }
    }

    #[test]
    fn the_limit_comes_in_hello_and_moves_after_it() {
        let hello = r#"{"hello":1,"width":640,"height":360,"handle":0,"max_fps":30}"#;

        assert_eq!(mapped(&[hello]).max_fps, Some(30.0));
        assert_eq!(mapped(&[hello, r#"{"max_fps":15}"#]).max_fps, Some(15.0));
        assert_eq!(mapped(&[hello, r#"{"max_fps":null}"#]).max_fps, None);
        assert_eq!(mapped(&[hello, r#"{"max_fps":"a"}"#]).max_fps, None);
        assert_eq!(mapped(&[hello, r#"{"pause":true}"#]).max_fps, Some(30.0));
    }

    #[test]
    fn a_direct3d_texture_is_read_apart_from_a_vulkan_one() {
        let inbox = mapped(&[
            r#"{"hello":1,"width":1920,"height":1080,"handle":420,"texture":{"handle":424,"width":1920,"height":1080,"handle_type":"d3d11-texture","format":27,"view_formats":[29,28],"bind_flags":168,"misc_flags":2050,"adapter_luid":"1032547601000000"}}"#,
        ]);
        let hello = inbox.hello.unwrap();

        assert_eq!((hello.width, hello.height, hello.handle), (1920, 1080, 420));
        assert_eq!(hello.texture, None);

        let texture = hello.d3d_texture.unwrap();
        assert_eq!((texture.handle, texture.format), (424, 27));
        assert_eq!(texture.view_formats, [29, 28]);
        assert_eq!((texture.bind_flags, texture.misc_flags), (168, 2050));
        assert_eq!(texture.adapter_luid, "1032547601000000");
    }

    #[test]
    fn hello_says_where_the_picture_is_shown() {
        for (host, want) in [
            (r#""panel""#, Host::Panel),
            (r#""target""#, Host::Target),
            (r#""backdrop""#, Host::Backdrop),
        ] {
            let line = format!(r#"{{"hello":1,"width":64,"height":32,"handle":0,"host":{host}}}"#);
            assert_eq!(mapped(&[&line]).hello.unwrap().host, want, "{host}");
        }
    }

    #[test]
    fn a_missing_or_unknown_host_is_a_panel() {
        for line in [
            r#"{"hello":1,"width":64,"height":32,"handle":0}"#,
            r#"{"hello":1,"width":64,"height":32,"handle":0,"host":"wallpaper"}"#,
            r#"{"hello":1,"width":64,"height":32,"handle":0,"host":"Backdrop"}"#,
            r#"{"hello":1,"width":64,"height":32,"handle":0,"host":3}"#,
            r#"{"hello":1,"width":64,"height":32,"handle":0,"host":null}"#,
        ] {
            let hello = mapped(&[line]).hello.expect(line);
            assert_eq!(hello.host, Host::Panel, "{line}");
            assert_eq!((hello.width, hello.height), (64, 32), "{line}");
        }
        assert_eq!(Hello::default().host, Host::Panel);
    }

    #[test]
    fn the_pointer_tally_says_what_came() {
        let mut inbox = mapped(&[
            r#"{"pointer":{"kind":"move","x":0.5,"y":0.5}}"#,
            r#"{"pointer":{"kind":"move","x":0.6,"y":0.5}}"#,
            r#"{"pointer":{"kind":"down","x":0.6,"y":0.5,"button":"middle"}}"#,
            r#"{"pointer":{"kind":"up","x":0.6,"y":0.5,"button":"middle"}}"#,
            r#"{"pointer":{"kind":"scroll","x":0.6,"y":0.5,"dx":0.0,"dy":1.0}}"#,
            r#"{"pointer":{"kind":"scroll","x":0.6,"y":0.5,"dx":0.0,"dy":-2.0}}"#,
            r#"{"pointer":{"kind":"leave"}}"#,
        ]);
        let tally = std::mem::take(&mut inbox.pointers);
        assert_eq!(
            tally.describe().unwrap(),
            "2 moves, middle 1 down 1 up, scroll +1.0 and -2.0 lines, 1 leaves"
        );
        assert_eq!(inbox.pointers.describe(), None);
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

        assert!((18..=24).contains(&bursts), "{bursts} bursts");
        assert_eq!(inbox.mapper.beats() as usize, bursts);
    }

    fn write_over(floor: f32, seq: u64, lit: &[(usize, f32)]) -> Snapshot {
        let mut log = [floor; LOG_BINS];
        for &(bin, value) in lit {
            log[bin] = value;
        }
        Snapshot {
            seq,
            playing: true,
            log,
            ..Snapshot::default()
        }
    }

    fn write(seq: u64, lit: &[(usize, f32)]) -> Snapshot {
        write_over(0.2, seq, lit)
    }

    fn loudest(drive: &Drive) -> usize {
        let jets = drive.jets.unwrap();
        (0..jets.count)
            .max_by(|&a, &b| jets.energy[a].total_cmp(&jets.energy[b]))
            .unwrap()
    }

    #[test]
    fn hello_says_where_the_spectrum_is() {
        let inbox = mapped(&[
            r#"{"hello":1,"width":1280,"height":720,"handle":0,"spectrum":{"fd":4,"bytes":4096,"log_bins":128,"linear_bins":512,"rate":62.5}}"#,
        ]);
        let spectrum = inbox.hello.unwrap().spectrum.unwrap();

        assert_eq!(spectrum.fd, Some(4));
        assert_eq!((spectrum.bytes, spectrum.log_bins), (4096, 128));
        assert_eq!(spectrum.rate, 62.5);
    }

    #[test]
    fn with_no_spectrum_the_jets_read_the_bands() {
        let mut inbox = mapped(&[
            r#"{"hello":1,"width":1280,"height":720,"handle":0}"#,
            r#"{"pool":[{"id":1,"name":"band 30-120 Hz"}]}"#,
            r#"{"signals":[0.8],"time":1.0}"#,
        ]);
        assert_eq!(inbox.hello.as_ref().unwrap().spectrum, None);

        let drive = inbox.mapper.take(DT);
        assert_eq!(drive.jets, None);
        assert!(drive.low > 0.0);
        assert!((drive.energy(0.05) - drive.low).abs() < 1e-5);
    }

    #[test]
    fn a_sweep_walks_up_the_jets() {
        let mut mapper = Mapper::default();
        mapper.pool(&[]);
        let mut seq = 0;
        let mut feed = |mapper: &mut Mapper, bin: usize| {
            let mut drive = Drive::default();
            let lit: Vec<(usize, f32)> = (bin.saturating_sub(2)..=bin + 2)
                .map(|b| (b, 0.9))
                .collect();
            for _ in 0..30 {
                seq += 2;
                mapper.spectrum(write_over(0.0, seq, &lit), Some(0.005));
                drive = mapper.take(DT);
            }
            drive
        };

        let mut last = 0;
        for (i, hz) in [40.0, 100.0, 440.0, 2000.0, 9000.0].into_iter().enumerate() {
            let jet = loudest(&feed(&mut mapper, crate::spectrum::bin_of(hz)));
            if i > 0 {
                assert!(jet > last, "{hz} Hz lit jet {jet}, below {last}");
            }
            last = jet;
        }
        assert_eq!(last, mapper.slices().len() - 1);
    }

    #[test]
    fn a_melody_inside_one_jet_moves_its_note_and_a_dying_note_keeps_it() {
        let mut mapper = Mapper::default();
        mapper.pool(&[]);
        let slice = mapper.slices()[5].bins;
        let mut seq = 0;
        let mut play = |mapper: &mut Mapper, bin: usize, level: f32, steps: usize| {
            let mut drive = Drive::default();
            for _ in 0..steps {
                seq += 2;
                let lit = [(bin - 1, level * 0.5), (bin, level), (bin + 1, level * 0.5)];
                mapper.spectrum(write_over(0.0, seq, &lit), Some(0.005));
                drive = mapper.take(DT);
            }
            drive.jets.expect("the spectrum's jets").pitch[5]
        };

        let low = play(&mut mapper, slice.0 + 2, 0.9, 30);
        let middle = play(&mut mapper, (slice.0 + slice.1) / 2, 0.9, 30);
        let high = play(&mut mapper, slice.1 - 3, 0.9, 30);
        assert!(low < middle && middle < high, "{low} {middle} {high}");
        assert!(low < -0.3 && high > 0.3, "{low} {high}");

        let dying = play(&mut mapper, slice.1 - 3, 0.05, 60);
        assert!((dying - high).abs() < 0.05, "{dying} against {high}");
    }

    #[test]
    fn an_unchanged_counter_holds_the_jets() {
        let mut mapper = Mapper::default();
        mapper.pool(&[]);
        for seq in 1..=30 {
            mapper.spectrum(write(seq * 2, &[(29, 0.9)]), Some(0.005));
            mapper.take(DT);
        }
        let held = mapper.take(DT).jets.unwrap().energy;

        for _ in 0..10 {
            mapper.spectrum(write(60, &[(29, 0.9)]), Some(0.02));
        }
        let after = mapper.take(DT).jets.unwrap().energy;
        for (a, b) in held.iter().zip(&after) {
            assert!((a - b).abs() < 0.05, "{held:?} then {after:?}");
        }
        assert_eq!(mapper.take(DT).playing, Some(true));
    }

    #[test]
    fn a_write_gone_stale_counts_as_stopped() {
        let mut mapper = Mapper::default();
        mapper.spectrum(write(2, &[(29, 0.9)]), Some(0.01));
        assert_eq!(mapper.take(DT).playing, Some(true));

        mapper.spectrum(write(2, &[(29, 0.9)]), Some(1.0));
        let drive = mapper.take(DT);
        assert_eq!(drive.playing, Some(false));
    }

    #[test]
    fn playing_comes_from_the_line_then_the_spectrum() {
        let mut inbox = mapped(&[
            r#"{"pool":[{"id":1,"name":"level"}]}"#,
            r#"{"signals":[0.5],"time":1.0}"#,
        ]);
        assert_eq!(inbox.mapper.take(DT).playing, None);

        inbox.take(br#"{"signals":[0.5],"time":1.0,"playing":true}"#);
        assert_eq!(inbox.mapper.take(DT).playing, Some(true));
        inbox.take(br#"{"signals":[0.5],"time":1.0,"playing":false}"#);
        assert_eq!(inbox.mapper.take(DT).playing, Some(false));
        assert_eq!(inbox.mapper.readings().level, 0.0);
    }

    #[test]
    fn a_pinned_bass_still_moves_its_jets() {
        let pool = r#"{"pool":[{"id":1,"name":"band 30-120 Hz"},{"id":2,"name":"level"}]}"#;
        let mut bands = mapped(&[pool]);
        let mut heard = mapped(&[pool]);
        let mut seen = [(1.0f32, 0.0f32); 2];

        for frame in 0..60 * 40 {
            let line = br#"{"signals":[1.0,1.0],"time":1.0,"playing":true}"#;
            bands.take(line);
            heard.take(line);

            let kick = (-((frame % 30) as f32 * DT) / 0.12).exp();
            let mut lit: Vec<(usize, f32)> = (0..20).map(|b| (b, 0.85 + 0.12 * kick)).collect();
            lit.push((26, 1.0));
            heard
                .mapper
                .spectrum(write(2 * frame + 2, &lit), Some(0.005));

            let jets = [bands.mapper.take(DT), heard.mapper.take(DT)];
            if frame > 60 * 35 {
                for (seen, drive) in seen.iter_mut().zip(&jets) {
                    let sub = drive.energy(0.5 / 9.0);
                    *seen = (seen.0.min(sub), seen.1.max(sub));
                }
            }
        }

        assert!(seen[0].1 - seen[0].0 < 0.05, "the bands moved: {seen:?}");
        assert!(seen[1].1 - seen[1].0 > 0.15, "the sub jet held: {seen:?}");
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
