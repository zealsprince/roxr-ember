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
//! With rox's spectrum lent, the main loop hands the mapper the newest
//! whole write once a step, and each jet reads its own slice of it
//! (`slices.rs`) with the same treatment a band gets: its place in its own
//! range, then the easing. Ember's beat then listens to the sub-bass slice
//! instead of the pool's band, and a second one to the top of the kit.
//!
//! The theme's lines, `palette` and `cover`, wait in the inbox for the main
//! loop, which works out the scene's colours from them.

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
    /// On a signals line from a rox that sends it.
    playing: Option<bool>,
    pointer: Option<Pointer>,
    pause: Option<bool>,
    /// An object in hello, a counter or `null` on its own line. `null`
    /// means something here, so a key that's there is told from one that
    /// isn't.
    #[serde(default, deserialize_with = "present")]
    cover: Option<serde_json::Value>,
    texture: Option<TextureHello>,
    spectrum: Option<SpectrumHello>,
    palette: Option<PaletteLine>,
    /// hello's `frames`, the mapping's size, from a rox told the renderer
    /// resizes.
    frames: Option<Size>,
    /// A size to draw at from the next frame on.
    size: Option<Size>,
    /// Every setting the manifest declares, in hello or on a line of its own.
    settings: Option<Values>,
    /// hello's `host`, where the picture is shown. Read as any JSON value,
    /// so one that isn't a string can't refuse the whole hello.
    host: Option<serde_json::Value>,
}

/// Where rox shows the picture, from hello's `host`: a Renderer panel, a
/// render target on a canvas, or the backdrop behind every panel. A rox too
/// old to say, or a value this version doesn't know, is taken as a panel,
/// the picture drawn as it always was.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Host {
    #[default]
    Panel,
    Target,
    /// Behind text at partial opacity, fitted with Cover and never sent the
    /// pointer, so the scene calms itself there.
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

    /// hello's value, missing or unknown as a panel.
    fn of(value: Option<&serde_json::Value>) -> Host {
        value
            .and_then(serde_json::Value::as_str)
            .and_then(Host::from_name)
            .unwrap_or_default()
    }
}

/// The settings rox sends, by key, each value as the manifest's type has it.
pub type Values = serde_json::Map<String, serde_json::Value>;

/// A width and a height, as `frames` and a `size` line carry them.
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

/// hello's `spectrum`: where the spectrum block is.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq)]
pub struct SpectrumHello {
    /// The fd on Unix, the same as `ROX_SPECTRUM_FD`.
    pub fd: Option<i32>,
    /// The section's handle value on Windows.
    pub handle: Option<u64>,
    #[serde(default)]
    pub bytes: u64,
    #[serde(default)]
    pub log_bins: u32,
    #[serde(default)]
    pub rate: f32,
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
    stage: Option<String>,
}

impl PaletteLine {
    /// The colours a scene's ground and look come from, as rox sent them.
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
            stage: optional(&self.stage),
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

/// What the pointer did since it was last told in the log: moves, each
/// button's presses and releases, scroll each way and leaves. Without it a
/// log can't say which of the pointer's events rox sent at all.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PointerTally {
    moves: u32,
    /// Left, middle, right, back, forward.
    downs: [u32; 5],
    ups: [u32; 5],
    /// Lines scrolled with a positive `dy` and with a negative one.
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

    /// One phrase for the log, or None when the pointer did nothing.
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

/// What `hello` said.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Hello {
    pub width: u32,
    pub height: u32,
    /// The mapping's handle on Windows, 0 elsewhere.
    pub handle: u64,
    /// Where the cover is, for a renderer granted it.
    pub cover: Option<CoverHello>,
    /// The GPU texture, for a session lent one.
    pub texture: Option<TextureHello>,
    /// Where the spectrum is, for a renderer granted it.
    pub spectrum: Option<SpectrumHello>,
    /// The mapping's size, the most a frame can be drawn at, from a rox
    /// that knows Ember resizes. None from an older rox, whose mapping is
    /// `width` by `height`.
    pub frames: Option<Size>,
    /// The target's settings, every one the manifest declares. None from a
    /// rox that doesn't send them.
    pub settings: Option<Values>,
    /// Where the picture is shown.
    pub host: Host,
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

/// How fast the music's loudness follows the level, rising then falling, to
/// 1/e in seconds. The fall is slow enough that the gap between two kicks
/// isn't a quiet passage, quick enough that a break reads at once.
const LOUD_EASE: (f32, f32) = (0.05, 0.8);

/// The loudness, the level as rox sends it on its -66 to -12 dB scale, at
/// which the scene opens fully at the middle of Sensitivity, and how far
/// under that it's shut: the adaptation lifts nothing there and no hit
/// fires. 0.86 is about -20 dB in the loudest bin, which a mastered track's
/// drop reaches and its quiet passages don't; a track peaking at -20 dBFS
/// opens about three quarters of the way, one at -35 dBFS not at all. Each
/// step of Sensitivity away from its middle moves both by
/// [`SENSITIVITY_STEP`].
const OPEN_AT: f32 = 0.86;
const OPEN_SPAN: f32 = 0.4;
const SENSITIVITY_STEP: f32 = 0.006;

/// The loudness over which music counts as audibly playing, from not at all
/// to fully, and how far that alone opens the scene. On rox's scale 0.2 is
/// about -55 dB in the loudest bin and 0.4 about -44: a track mastered
/// twenty or thirty dB down sits well over it. Without the floor a -35 dBFS
/// master opened the scene not at all and read as broken. Up on the floor,
/// a quiet master draws fuller and its hits flare harder.
const AUDIBLE: (f32, f32) = (0.2, 0.4);
const QUIET_FLOOR: f32 = 0.3;

/// How fast a jet eases toward its slice's reading, rising then falling, in
/// seconds. The spectrum is each FFT as it is, with no Response on it, so
/// this is the only smoothing a jet gets: about what the pool's default
/// Response does to a band. Up, the jets glide and blur fast notes
/// together; down, they flicker with the FFT's own ripple.
const JET_EASE: (f32, f32) = (0.035, 0.2);

/// The narrowest range a jet's slice is spread over. A slice is narrower
/// than a band and its FFT ripples, so it's wider than a band's [`SPAN`]:
/// down, a quiet jet's noise floor flickers across its whole range; up,
/// soft parts barely move their jets.
const JET_SPAN: f32 = 0.2;

/// How far a slice's recent ceiling may sit below the loudest slice's before
/// its jet loses its adaptation, in the window's units: from the first, -32
/// dB, it has none, and from the second, -16 dB, all of it. Without this a
/// slice that only catches a kick's click or a note's faint overtone has
/// that blip spread over its jet's whole range, and the mids flash on a
/// kick. Down, faint slices swing harder; up, only the loudest few adapt.
const PRESENCE: (f32, f32) = (-0.6, -0.3);

/// How fast a jet's note follows the loudest note in its slice, to 1/e in
/// seconds. Down, a note's colour lands on the first frame it sounds and an
/// FFT's ripple between two bins flickers it; up, a fast run of notes blurs
/// into one colour along the trail.
const NOTE_EASE: f32 = 0.03;

/// How high in its own recent range a jet's slice has to sound before its
/// note counts, 0..1. Under it the jet keeps the last note it heard, so a
/// note dying away keeps its colour instead of wandering off with the noise
/// floor. Up, only the loud notes recolour a jet; down, its colour follows
/// whatever is left in the slice.
const NOTE_GATE: f32 = 0.35;

/// How old the newest write may be while its playing bit is set before it
/// counts as nothing playing: rox writes about every 16 ms while it plays,
/// so this is a rox that stopped writing without saying so.
const SPECTRUM_STALE: f32 = 0.5;

/// How far a camera button may move between down and up, in shares of the
/// picture, and for how long it may be held, in seconds, and still count as
/// a click that puts the view back. Up, a short careless drag resets too;
/// down, only a dead still click does.
const CLICK_SLOP: f32 = 0.01;
const CLICK_TIME: f32 = 0.35;

/// The most lines scroll counts between two steps, so a flung wheel or a
/// trackpad's burst moves the zoom a few notches and not to its end at once.
const SCROLL_HELD: f32 = 6.0;

/// One input's recent range, the low and high it has moved between.
#[derive(Clone, Copy, Debug, Default)]
struct Range {
    floor: f32,
    ceiling: f32,
}

impl Range {
    /// `value` with `share` of [`ADAPT`] of it replaced by its place in the
    /// range, after the range takes it in.
    fn adapt(&mut self, value: f32, share: f32, dt: f32) -> f32 {
        self.adapt_over(value, SPAN, share, dt)
    }

    /// The same, spread over at least `narrowest`.
    fn adapt_over(&mut self, value: f32, narrowest: f32, share: f32, dt: f32) -> f32 {
        let place = self.place(value, narrowest, dt);
        value + (place - value) * ADAPT * share
    }

    /// Takes `value` in and returns its place in the range, 0..1, spread
    /// over at least `narrowest`.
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
#[derive(Debug)]
pub struct Mapper {
    kinds: Vec<Kind>,
    /// Pool indices feeding low, mid and high.
    bands: Vec<usize>,
    values: Vec<f32>,
    time: f32,
    pointer: Option<[f32; 2]>,
    /// The camera's buttons held, the left held, a left press and a camera
    /// click since the last take, and the lines scrolled since then.
    orbit: bool,
    stir: bool,
    poke: Option<[f32; 2]>,
    reset: bool,
    scroll: f32,
    /// Where a camera button went down and the seconds since, to tell a
    /// click from a drag when it comes up.
    orbit_from: Option<([f32; 2], f32)>,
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
    /// Beats of Ember's own that reached the drive, for the log: on the
    /// low band or the sub slice, and on the kit's top.
    beats: u64,
    high_beats: u64,

    /// What the newest signals line said of playback, from a rox that says.
    line_playing: Option<bool>,
    /// The newest whole write of the spectrum and its age in seconds, once
    /// one has been handed over.
    spectrum: Option<(Snapshot, Option<f32>)>,
    /// How each jet's slice becomes one value.
    reduce: Reduce,
    /// The jets the mode throws, their slices, and each one's range and
    /// easing.
    slices: Vec<Slice>,
    jets: Vec<(Range, Eased)>,
    /// Each jet's note, -1..1 across its slice, eased and held.
    notes: Vec<f32>,
    /// The beats on the spectrum, with the slices they hear and their
    /// ranges.
    sub: Slice,
    kit: Slice,
    sub_beat: Beat,
    kit_beat: Beat,
    sub_range: Range,
    kit_range: Range,

    /// The music's loudness, eased, and the Sensitivity setting, 0..100,
    /// which together say how far the scene opens.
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
    /// A mapper whose pulse is rox's onset alone, without Ember's beat.
    pub fn without_beat() -> Mapper {
        Mapper {
            no_beat: true,
            ..Mapper::default()
        }
    }

    /// How many beats of Ember's own have gone into the drive, on the low
    /// band or the sub slice.
    pub fn beats(&self) -> u64 {
        self.beats
    }

    /// How many on the kit's top.
    pub fn high_beats(&self) -> u64 {
        self.high_beats
    }

    /// The jets the mode throws, each of which gets a slice of the
    /// spectrum. At most [`MAX_JETS`].
    pub fn set_jets(&mut self, count: usize) {
        let count = count.min(MAX_JETS);
        if count != self.slices.len() {
            self.slices = slices::slices(count);
            self.jets = vec![(Range::default(), Eased::default()); count];
            self.notes = vec![0.0; count];
        }
    }

    /// How loud the music has to be for the scene to open fully: the
    /// Sensitivity setting, 0..100, 50 as designed.
    pub fn set_sensitivity(&mut self, sensitivity: f32) {
        self.sensitivity = if sensitivity.is_finite() {
            sensitivity.clamp(0.0, 100.0)
        } else {
            50.0
        };
    }

    /// How far the music's loudness opens the scene, 0..1: none in silence
    /// or on a quiet master, all of it on a loud one.
    fn opening(&self) -> f32 {
        let full = OPEN_AT - SENSITIVITY_STEP * (self.sensitivity - 50.0);
        let open = smoothstep((full - OPEN_SPAN, full), self.loud);

        // Music that can be heard at all keeps the scene a little open, so
        // a quiet master draws sparse and soft instead of nothing.
        let audible = smoothstep(AUDIBLE, self.loud);
        open.max(QUIET_FLOOR * audible)
    }

    /// How each jet's slice becomes one value: its loudest bin or its mean.
    pub fn set_reduce(&mut self, reduce: Reduce) {
        self.reduce = reduce;
    }

    /// Each jet's slice, low to high.
    pub fn slices(&self) -> &[Slice] {
        &self.slices
    }

    /// The newest whole write of the spectrum, read once a step, and how
    /// old it is in seconds where that can be told. An unchanged counter
    /// holds the last values: rox writes on its own clock, and a step that
    /// comes between two writes has heard nothing new, not silence.
    pub fn spectrum(&mut self, snapshot: Snapshot, age: Option<f32>) {
        self.spectrum = Some((snapshot, age));
    }

    /// What the newest signals line said of playback.
    pub fn playing(&mut self, playing: bool) {
        self.line_playing = Some(playing);
    }

    /// Whether music plays: as the signals line says, or the spectrum's
    /// playing bit while its writes are fresh, or None for an older rox
    /// lending neither, which leaves the scene to infer it from the lines
    /// stopping.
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

    /// One pointer event. The left button plays with the gas: a press bursts
    /// it apart and a held drag stirs it. The middle and the right turn the
    /// camera, and one clicked without a drag puts the view back. A press
    /// rox sends with no button, which the contract doesn't, turns the camera
    /// as every press did before the buttons were told apart. The back and
    /// forward buttons do nothing.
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

    /// What the newest readings say, before any easing.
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

    /// This step's drive, `dt` seconds after the last. The pulse starts
    /// again from nothing.
    pub fn take(&mut self, dt: f32) -> Drive {
        self.quiet += dt;
        let read = self.readings();
        let playing = self.is_playing();

        // The level comes from the pool, or the spectrum's loudest bin when
        // the pool has none: the same measure across the whole row.
        let has = |kind: Kind| self.kinds.contains(&kind);
        let row = self.row(playing);
        let raw_level = match &row {
            Some(row) if !has(Kind::Level) => row.iter().copied().fold(0.0, f32::max),
            _ => read.level,
        };

        // How loud the music really is. Each input's place in its own range
        // lifts it only as far as that opens the scene, so a quiet master
        // stays quiet instead of swinging as hard as a loud one.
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
        // A pool with no level and no spectrum says nothing of loudness, so
        // the scene isn't held shut for want of it.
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

        // rox's onset fired when its pulse jumps, not while it decays.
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

        // The music as it sounds, for Auto.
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

        // A hit lands only as far as the music is loud: rox's onset fires on
        // a jump of the band whatever its level, and on a quiet master every
        // kick flared the scene as hard as on a loud one.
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

        // A pool with no bands leaves the swirl and the curls to the jets:
        // the low, middle and top thirds of them.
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

        // The pointer's one-off events are this step's alone.
        self.pulse = 0.0;
        self.poke = None;
        self.reset = false;
        self.scroll = 0.0;
        if let Some((_, held)) = &mut self.orbit_from {
            *held += dt;
        }
        drive
    }

    /// The log row this step reads, or None with no spectrum. Zeros once
    /// nothing plays, whatever the last write held.
    fn row(&self, playing: Option<bool>) -> Option<[f32; LOG_BINS]> {
        let (snapshot, _) = self.spectrum?;
        Some(if playing == Some(false) {
            [0.0; LOG_BINS]
        } else {
            snapshot.log
        })
    }

    /// Each jet's energy from its slice, and the beats on the sub and the
    /// kit, from one log row.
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

        // Each jet adapts to its own range as far as its slice is present
        // in the music, its ceiling against the loudest slice's, and as far
        // as the music is loud enough to open the scene.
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

        // Each jet's note, while its slice sounds loud enough to have one.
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
    /// The newest `size` and `settings` lines the main loop hasn't taken.
    size: Option<Size>,
    settings: Option<Values>,
    paused: bool,
    closed: bool,
    pointers: PointerTally,
    /// The last palette line as the log said it, so a repeat isn't said.
    palette_said: String,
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
                spectrum: line.spectrum,
                frames: line.frames,
                settings: line.settings,
                host: Host::of(line.host.as_ref()),
            });
        } else if let Some(size) = line.size {
            self.size = Some(size);
        } else if let Some(settings) = line.settings {
            // Always the whole set, so the newest replaces any unread one.
            self.settings = Some(settings);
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
            // Each new palette goes to the log once, the stage with it: the
            // ground a scene lies on comes from these, and a wrong one is
            // otherwise only seen as a panel that doesn't match its window.
            let said = palette.describe();
            if said != self.palette_said {
                log::info!("palette: {said}");
                self.palette_said = said;
            }
            self.themes.palette = Some(palette.palette());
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

    /// How many beats of Ember's own have gone into the drive, on the low
    /// end and on the kit's top.
    pub fn beats(&self) -> (u64, u64) {
        let inbox = self.shared.0.lock().unwrap();
        (inbox.mapper.beats(), inbox.mapper.high_beats())
    }

    /// How loud the music has to be for the scene to open fully, 0..100.
    pub fn set_sensitivity(&self, sensitivity: f32) {
        self.shared
            .0
            .lock()
            .unwrap()
            .mapper
            .set_sensitivity(sensitivity);
    }

    /// The jets the mode throws, for the spectrum's slices.
    pub fn set_jets(&self, count: usize) {
        self.shared.0.lock().unwrap().mapper.set_jets(count);
    }

    /// The newest whole write of the spectrum, for the next take.
    pub fn spectrum(&self, snapshot: Snapshot, age: Option<f32>) {
        self.shared.0.lock().unwrap().mapper.spectrum(snapshot, age);
    }

    /// The newest size rox told since the last call, if it told one.
    pub fn size(&self) -> Option<Size> {
        self.shared.0.lock().unwrap().size.take()
    }

    /// The newest settings since the last call, if any came.
    pub fn settings(&self) -> Option<Values> {
        self.shared.0.lock().unwrap().settings.take()
    }

    /// What the pointer did since the last call.
    pub fn pointers(&self) -> PointerTally {
        std::mem::take(&mut self.shared.0.lock().unwrap().pointers)
    }

    /// Takes `line` as if rox had written it, on this thread and at once,
    /// for a test or a preview standing in for rox.
    pub fn line(&self, line: &[u8]) {
        let (inbox, wake) = &*self.shared;
        inbox.lock().unwrap().take(line);
        wake.notify_all();
    }

    /// A wire that reads `reader` in place of stdin.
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

        // A pool that says nothing of loudness doesn't hold the scene shut.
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
    fn a_quiet_master_stays_quiet_and_its_kicks_dont_flare() {
        // The same kick pattern at two loudnesses, with rox's onset firing
        // on every kick at both, as it does: it reads a jump, not a level.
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

        // Sensitivity up opens the same quiet master again.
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
        assert!(drive.stir && !drive.orbit);
        assert_eq!(drive.poke, Some([0.3, 0.5]));
        assert!(inbox.paused);

        // The click is the one step's; the button stays held.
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

        // Let go where it went down: a click, which puts the view back.
        inbox.take(br#"{"pointer":{"kind":"up","x":0.5,"y":0.5,"button":"middle"}}"#);
        let drive = inbox.mapper.take(DT);
        assert!(!drive.orbit && drive.reset);
        assert!(!inbox.mapper.take(DT).reset);

        // A drag with the right isn't a click.
        inbox.take(br#"{"pointer":{"kind":"down","x":0.2,"y":0.5,"button":"right"}}"#);
        inbox.take(br#"{"pointer":{"kind":"move","x":0.6,"y":0.5}}"#);
        assert!(inbox.mapper.take(DT).orbit);
        inbox.take(br#"{"pointer":{"kind":"up","x":0.6,"y":0.5,"button":"right"}}"#);
        assert!(!inbox.mapper.take(DT).reset);

        // A press and release between two steps still clicks; back and
        // forward do nothing; scroll adds up, held to a few notches.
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

        // Nothing past the picture or not a number gets through.
        inbox.take(br#"{"pointer":{"kind":"move","x":7.0,"y":-3.0}}"#);
        assert_eq!(inbox.mapper.take(DT).pointer, Some([1.0, 0.0]));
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
        // An older rox says nothing; a later one may say a host this
        // version doesn't know, or something that isn't a name at all, and
        // the rest of hello still holds.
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

    /// A write of the spectrum with `lit` bins at their values over a
    /// floor of `floor`.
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

        // A tone held half a second at each of five pitches, low to high:
        // the loudest jet climbs with it.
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

        // Three notes climbing inside jet 6's slice, each held a beat.
        let low = play(&mut mapper, slice.0 + 2, 0.9, 30);
        let middle = play(&mut mapper, (slice.0 + slice.1) / 2, 0.9, 30);
        let high = play(&mut mapper, slice.1 - 3, 0.9, 30);
        assert!(low < middle && middle < high, "{low} {middle} {high}");
        assert!(low < -0.3 && high > 0.3, "{low} {high}");

        // The top note dying away to nothing keeps its place.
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

        // Ten steps with no new write: rox's clock hasn't ticked, which
        // isn't silence. The jets stay where they were.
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

        // The playing bit still set, but nothing written for a second.
        mapper.spectrum(write(2, &[(29, 0.9)]), Some(1.0));
        let drive = mapper.take(DT);
        assert_eq!(drive.playing, Some(false));
    }

    #[test]
    fn playing_comes_from_the_line_then_the_spectrum() {
        // An older rox: no key and no spectrum, so nothing to go on.
        let mut inbox = mapped(&[
            r#"{"pool":[{"id":1,"name":"level"}]}"#,
            r#"{"signals":[0.5],"time":1.0}"#,
        ]);
        assert_eq!(inbox.mapper.take(DT).playing, None);

        // The line says so, and stopping zeroes the readings at once
        // instead of a second later.
        inbox.take(br#"{"signals":[0.5],"time":1.0,"playing":true}"#);
        assert_eq!(inbox.mapper.take(DT).playing, Some(true));
        inbox.take(br#"{"signals":[0.5],"time":1.0,"playing":false}"#);
        assert_eq!(inbox.mapper.take(DT).playing, Some(false));
        assert_eq!(inbox.mapper.readings().level, 0.0);
    }

    #[test]
    fn a_pinned_bass_still_moves_its_jets() {
        // A loud master: the pool's bass band sits at 1 for good, and the
        // spectrum's sub swings by 6 dB with each kick at 120 bpm under a
        // bass note held at the top of the window.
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
