//! `--bursts`: what a track does to the jets, worked out on the CPU from the
//! same signals, spectrum, wire mapping and flare rule the scene uses, so a
//! whole track takes seconds and no GPU. It runs the same passage five ways:
//! the pool's three bands with rox's onset alone and with Ember's beat added,
//! and the spectrum with each jet reading its slice's mean, its peak, and
//! the mix Ember keeps.
//!
//! For each it gives the flares, and for every jet how far its energy swings
//! in a typical second, how much of the time it sits pinned near the top,
//! how many jets are moving in a typical second, and how alike neighbouring
//! jets move. Beside them, the low band's strongest repeat, as a rough
//! measure of the pulse the flares should follow.

use roxr_ember::drive::Drive;
use roxr_ember::sim::{Trigger, Tuning};
use roxr_ember::slices::Reduce;
use roxr_ember::wire::Mapper;

use crate::audio::Track;
use crate::scene::{DT, Setup, feed, mapper};
use crate::signals::Analyser;

/// A jet that swings at least this much in a second counts as moving in
/// it. Under about 0.15 a jet looks held rather than moving with the music.
const MOVING: f32 = 0.15;

/// A jet at or above this counts as pinned at the top.
const PINNED: f32 = 0.95;

/// The span each line of the timeline covers, in seconds.
const SPAN: usize = 15;

/// One way of running the passage, and what it saw.
struct Run {
    name: &'static str,
    mapper: Mapper,
    spectrum: bool,
    seq: u64,
    triggers: [Trigger; 2],
    flares: [usize; 2],
    /// Flares low and high in each span of the timeline, and the level
    /// summed over it.
    spans: Vec<([usize; 2], f32)>,
    /// Each second's lowest and highest energy, per jet.
    seconds: Vec<Vec<(f32, f32)>>,
    /// Every step's energies, per jet.
    energies: Vec<Vec<f32>>,
}

impl Run {
    fn new(name: &'static str, setup: Setup, beat: bool, spectrum: bool, reduce: Reduce) -> Run {
        let setup = Setup {
            beat,
            spectrum,
            reduce,
            ..setup
        };
        let jets = setup.mode.jets();
        Run {
            name,
            mapper: mapper(&setup),
            spectrum,
            seq: 0,
            triggers: [Trigger::default(); 2],
            flares: [0; 2],
            spans: Vec::new(),
            seconds: Vec::new(),
            energies: vec![Vec::new(); jets],
        }
    }

    fn take(&mut self, drive: &Drive, second: Option<usize>, tuning: &Tuning) {
        let fired = [
            self.triggers[0].fires(drive.pulse, tuning, DT),
            self.triggers[1].fires(drive.high_pulse, tuning, DT),
        ];

        let Some(second) = second else { return };
        if self.spans.len() <= second / SPAN {
            self.spans.push(([0; 2], 0.0));
        }
        let span = &mut self.spans[second / SPAN];
        span.1 += drive.level;
        for ((count, spanned), fired) in self.flares.iter_mut().zip(&mut span.0).zip(fired) {
            *count += usize::from(fired);
            *spanned += usize::from(fired);
        }

        let jets = self.energies.len();
        if self.seconds.len() <= second {
            self.seconds.push(vec![(1.0, 0.0); jets]);
        }
        for (i, energies) in self.energies.iter_mut().enumerate() {
            let energy = drive.energy((i as f32 + 0.5) / jets as f32);
            energies.push(energy);
            let range = &mut self.seconds[second][i];
            *range = (range.0.min(energy), range.1.max(energy));
        }
    }

    fn report(&self) {
        let median = |mut values: Vec<f32>| {
            values.sort_by(f32::total_cmp);
            values.get(values.len() / 2).copied().unwrap_or(0.0)
        };
        let jets = self.energies.len();

        let swings: Vec<f32> = (0..jets)
            .map(|i| {
                median(
                    self.seconds
                        .iter()
                        .map(|s| (s[i].1 - s[i].0).max(0.0))
                        .collect(),
                )
            })
            .collect();
        let pinned: Vec<f32> = self
            .energies
            .iter()
            .map(|e| e.iter().filter(|&&v| v >= PINNED).count() as f32 / e.len().max(1) as f32)
            .collect();
        let moving = median(
            self.seconds
                .iter()
                .map(|s| s.iter().filter(|r| r.1 - r.0 >= MOVING).count() as f32)
                .collect(),
        );
        let alike: f32 = self
            .energies
            .windows(2)
            .map(|pair| correlation(&pair[0], &pair[1]))
            .sum::<f32>()
            / (jets - 1).max(1) as f32;

        let list = |values: &[f32]| {
            values
                .iter()
                .map(|v| format!("{v:.2}"))
                .collect::<Vec<_>>()
                .join(" ")
        };
        println!("{}:", self.name);
        println!(
            "  flares {} low, {} high; {moving:.0} of {jets} jets moving in a typical second; neighbours alike {alike:.2}",
            self.flares[0], self.flares[1]
        );
        println!(
            "  swing in a typical second [{}], mean {:.2}",
            list(&swings),
            swings.iter().sum::<f32>() / jets as f32
        );
        println!("  share of the time pinned [{}]", list(&pinned));

        let steps = (SPAN as f32 / DT).round();
        let timeline: Vec<String> = self
            .spans
            .iter()
            .map(|([low, high], level)| format!("{low}/{high} {:.2}", level / steps))
            .collect();
        println!(
            "  every {SPAN} s, flares low/high and the mean level: {}",
            timeline.join(", ")
        );
    }
}

/// Pearson's correlation of two runs of energies, 1 for jets that move as
/// one.
fn correlation(a: &[f32], b: &[f32]) -> f32 {
    let n = a.len().min(b.len()).max(1) as f32;
    let (ma, mb) = (a.iter().sum::<f32>() / n, b.iter().sum::<f32>() / n);
    let (mut ab, mut aa, mut bb) = (0.0, 0.0, 0.0);
    for (x, y) in a.iter().zip(b) {
        ab += (x - ma) * (y - mb);
        aa += (x - ma) * (x - ma);
        bb += (y - mb) * (y - mb);
    }
    ab / (aa * bb).sqrt().max(1e-9)
}

/// The report for `seconds` of `track` from `start`, or the whole of it.
/// The music before the start plays through the mappers too, so their
/// ranges have settled by the time the count begins.
pub fn report(track: &Track, setup: Setup, start: f64, seconds: Option<f64>) {
    let tuning = Tuning::default();
    let mut analyser = Analyser::new(track.rate);
    let mut runs = [
        Run::new(
            "three bands, rox's onset alone",
            setup,
            false,
            false,
            Reduce::Mean,
        ),
        Run::new(
            "three bands, with Ember's beat",
            setup,
            true,
            false,
            Reduce::Mean,
        ),
        Run::new("spectrum, slice means", setup, true, true, Reduce::Mean),
        Run::new("spectrum, slice peaks", setup, true, true, Reduce::Peak),
        Run::new(
            "spectrum, means under 150 Hz and peaks above",
            setup,
            true,
            true,
            Reduce::Mixed,
        ),
    ];

    let end = seconds.map_or(track.seconds(), |s| (start + s).min(track.seconds()));
    let steps = (end / f64::from(DT)) as usize;
    let mut climbs = Vec::new();
    let mut last_low = 0.0;

    for step in 0..steps {
        let at = step as f64 * f64::from(DT);
        let frame = track.frame_at(at);
        let values = analyser.step(track, frame, DT);
        let second = (at >= start).then_some((at - start) as usize);
        if second.is_some() {
            climbs.push((values[0] - last_low).max(0.0));
        }
        last_low = values[0];

        for run in &mut runs {
            feed(
                &mut run.mapper,
                &analyser,
                values,
                at as f32,
                frame.is_some(),
                run.spectrum,
                &mut run.seq,
            );
            let drive = run.mapper.take(DT);
            run.take(&drive, second, &tuning);
        }
    }

    println!(
        "{:.0} s from {start:.0} s, {} jets ({}):",
        end - start,
        setup.mode.jets(),
        setup.mode.name()
    );
    for run in &runs {
        run.report();
    }
    match pulse(&climbs) {
        Some(bpm) => println!("the low band repeats about {bpm:.0} times a minute"),
        None => println!("the low band has no repeat to speak of"),
    }
}

/// The repeat of the low band's climbs between 50 and 220 a minute, by
/// autocorrelation. Two and three beats repeat about as well as one, so
/// it's the quickest repeat that scores within a fifth of the best.
fn pulse(climbs: &[f32]) -> Option<f32> {
    let mean = climbs.iter().sum::<f32>() / climbs.len().max(1) as f32;
    let centred: Vec<f32> = climbs.iter().map(|c| c - mean).collect();
    let energy: f32 = centred.iter().map(|c| c * c).sum();
    if energy <= 1e-9 {
        return None;
    }

    let frames = |bpm: f32| (60.0 / bpm / DT).round() as usize;
    let scores: Vec<(usize, f32)> = (frames(220.0)..=frames(50.0))
        .filter(|&lag| lag < centred.len())
        .map(|lag| {
            let sum: f32 = centred
                .iter()
                .zip(&centred[lag..])
                .map(|(a, b)| a * b)
                .sum();
            (lag, sum / energy)
        })
        .collect();

    let best = scores.iter().map(|s| s.1).fold(0.0, f32::max);
    if best < 0.05 {
        return None;
    }
    scores
        .iter()
        .find(|&&(_, r)| r >= 0.8 * best)
        .map(|&(lag, _)| 60.0 / (lag as f32 * DT))
}
