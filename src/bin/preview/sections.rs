//! `--sections`: where a track's sections fall, worked out on the CPU from
//! the same signals, spectrum and wire mapping the scene hears, so a whole
//! track takes seconds and no GPU. It gives the sections Auto finds, the
//! scenes it would change to and when, and beside them the sections the
//! circuit and the fibres turn on, so the two can be held against each
//! other and against the music.

use roxr_ember::auto::{Auto, Cause, Heard, Sections};
use roxr_ember::mode::Mode;

use crate::audio::Track;
use crate::scene::{DT, Setup, feed, mapper};
use crate::signals::Analyser;

/// The circuit's and the fibres' section rule, `circuit.rs`'s and
/// `sim.rs`'s, copied here to measure it: the level eased to the phrase,
/// held against its eight-second mean, a section once it rises well over
/// after sinking under, and the circuit's turn after forty seconds without.
struct Surge {
    swell: f32,
    mean: f32,
    sunk: bool,
    since: f32,
}

impl Surge {
    fn step(&mut self, level: f32, playing: bool) -> Option<&'static str> {
        let toward = |from: f32, to: f32, tau: f32| from + (to - from) * (1.0 - (-DT / tau).exp());
        let rise = if level > self.swell { 0.8 } else { 2.5 };
        self.swell = toward(self.swell, level, rise);
        self.mean = toward(self.mean, self.swell, 8.0);
        let surge = ((self.swell - self.mean) * 4.0).clamp(-1.0, 1.0);

        if playing {
            self.since += DT;
        }
        if surge < 0.0 {
            self.sunk = true;
        }
        let risen = self.sunk && surge > 0.5;
        if risen || self.since > 40.0 {
            self.since = 0.0;
            self.sunk = false;
            return Some(if risen { "rise" } else { "40 s" });
        }
        None
    }
}

pub fn report(track: &Track, setup: Setup, seed: u64) {
    let mut analyser = Analyser::new(track.rate);
    let mut mapper = mapper(&Setup {
        spectrum: true,
        ..setup
    });
    let mut seq = 0;
    let mut surge = Surge {
        swell: 0.0,
        mean: 0.0,
        sunk: false,
        since: 0.0,
    };
    let mut sections = Sections::default();
    let mut auto = Auto::new(Mode::Jets);
    auto.seed(seed);

    let steps = (track.seconds() / f64::from(DT)) as usize;
    let mut old = Vec::new();
    let mut found = Vec::new();
    let mut changes = Vec::new();
    let mut line = (0.0f32, 0.0f32, 0u32, 0.0f32);

    println!("second  level  bass  novelty  energy  marks");
    for step in 0..steps {
        let at = step as f64 * f64::from(DT);
        let frame = track.frame_at(at);
        let values = analyser.step(track, frame, DT);
        feed(
            &mut mapper,
            &analyser,
            values,
            at as f32,
            frame.is_some(),
            true,
            &mut seq,
        );
        let drive = mapper.take(DT);
        let playing = drive.playing.unwrap_or(true);
        let t = at as f32;

        let mut marks = String::new();
        if let Some(why) = surge.step(drive.level, playing) {
            old.push(t);
            marks += &format!(" old section ({why})");
        }
        if let Some(cause) = sections.hear(&drive.heard, DT) {
            found.push((t, cause));
            marks += &format!(" section ({cause:?})");
        }
        let heard = Heard {
            playing,
            hearing: drive.heard,
            track: false,
        };
        if let Some(scene) = auto.step(&heard, DT) {
            let cause = auto.cause().unwrap_or(Cause::Ceiling);
            changes.push((t, scene, cause));
            marks += &format!(" AUTO -> {} ({cause:?})", scene.name());
        }

        line.0 += drive.heard.loudness;
        line.1 += drive.heard.tone[0];
        line.2 += 1;
        line.3 = line.3.max(sections.novelty());
        if !marks.is_empty() {
            println!("{t:7.2}{marks}");
        }
        if step % 120 == 119 {
            let n = line.2 as f32;
            let (beats, flux, full) = auto.mood();
            println!(
                "{:6.0}  {:5.2}  {:4.2}  {:7.2}  {:6.2}  beats {beats:4.2} flux {flux:5.2} full {full:4.2}",
                t,
                line.0 / n,
                line.1 / n,
                line.3,
                auto.energy()
            );
            line = (0.0, 0.0, 0, 0.0);
        }
    }

    let list = |times: &[f32]| {
        times
            .iter()
            .map(|t| format!("{t:.1}"))
            .collect::<Vec<_>>()
            .join(" ")
    };
    println!(
        "track {:.1} s; old sections {}: {}",
        track.seconds(),
        old.len(),
        list(&old)
    );
    println!(
        "sections {}: {}",
        found.len(),
        found
            .iter()
            .map(|(t, c)| format!("{t:.1} {c:?}"))
            .collect::<Vec<_>>()
            .join(", ")
    );
    println!(
        "auto changes {}: {}",
        changes.len(),
        changes
            .iter()
            .map(|(t, m, c)| format!("{t:.1} {} ({c:?})", m.name()))
            .collect::<Vec<_>>()
            .join(", ")
    );
}
