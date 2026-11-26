//! `--bursts`: how many flares a track throws, with rox's onset alone and
//! with Ember's own beat added, worked out on the CPU from the same
//! signals, wire mapping and flare rule the scene uses, so a whole track
//! takes seconds and no GPU. Beside them, the low band's strongest repeat,
//! as a rough measure of the pulse the flares should follow, and how far
//! each band swings within a second as the jets get it, which shows whether
//! a track's dynamics reach them.

use roxr_ember::sim::{Trigger, Tuning};
use roxr_ember::wire::Mapper;

use crate::audio::Track;
use crate::scene::{DT, pool};
use crate::signals::Analyser;

/// The span each line of the timeline covers, in seconds.
const SPAN: f64 = 15.0;

pub fn report(track: &Track) {
    let tuning = Tuning::default();
    let mut analyser = Analyser::new(track.rate);
    let mut mappers = [Mapper::without_beat(), Mapper::default()];
    for mapper in &mut mappers {
        mapper.pool(&pool());
    }
    let mut triggers = [Trigger::default(); 2];

    let steps = (track.seconds() / f64::from(DT)) as usize;
    let mut counts = [0usize; 2];
    let mut spans: Vec<[usize; 2]> = Vec::new();
    // The level and low band summed over each span, and the frames summed.
    let mut loudness: Vec<[f32; 3]> = Vec::new();
    let mut climbs = Vec::with_capacity(steps);
    let mut last_low = 0.0;
    // Each second's lowest and highest low, mid and high in the drive.
    let mut seconds_ranges: Vec<[(f32, f32); 3]> = Vec::new();

    for step in 0..steps {
        let at = step as f64 * f64::from(DT);
        let values = analyser.step(track, track.frame_at(at), DT);
        climbs.push((values[0] - last_low).max(0.0));
        last_low = values[0];

        let span = (at / SPAN) as usize;
        if spans.len() <= span {
            spans.push([0; 2]);
            loudness.push([0.0; 3]);
        }
        loudness[span][0] += values[3];
        loudness[span][1] += values[0];
        loudness[span][2] += 1.0;

        for (i, (mapper, trigger)) in mappers.iter_mut().zip(&mut triggers).enumerate() {
            mapper.signals(values.to_vec(), at as f32);
            let drive = mapper.take(DT);
            if i == 1 {
                let second = at as usize;
                if seconds_ranges.len() <= second {
                    seconds_ranges.push([(1.0, 0.0); 3]);
                }
                for (range, value) in seconds_ranges[second]
                    .iter_mut()
                    .zip([drive.low, drive.mid, drive.high])
                {
                    *range = (range.0.min(value), range.1.max(value));
                }
            }
            if trigger.fires(drive.pulse, &tuning, DT) {
                counts[i] += 1;
                spans[span][i] += 1;
            }
        }
    }

    let seconds = track.seconds();
    let rate = |count: usize| count as f64 / seconds.max(1e-3);
    println!(
        "{seconds:.0} s: onset alone {} bursts ({:.2} a second), with Ember's beat {} ({:.2} a second, {} from the beat)",
        counts[0],
        rate(counts[0]),
        counts[1],
        rate(counts[1]),
        mappers[1].beats()
    );
    // The median second's swing, max less min, per band: under about 0.1
    // a band's jets look held rather than moving with the music.
    let swing = |band: usize| {
        let mut swings: Vec<f32> = seconds_ranges
            .iter()
            .map(|r| (r[band].1 - r[band].0).max(0.0))
            .collect();
        swings.sort_by(f32::total_cmp);
        swings.get(swings.len() / 2).copied().unwrap_or(0.0)
    };
    println!(
        "a typical second swings the low band {:.2}, the mids {:.2}, the highs {:.2}",
        swing(0),
        swing(1),
        swing(2)
    );
    match pulse(&climbs) {
        Some(bpm) => println!("the low band repeats about {bpm:.0} times a minute"),
        None => println!("the low band has no repeat to speak of"),
    }

    let timeline: Vec<String> = spans
        .iter()
        .zip(&loudness)
        .enumerate()
        .map(|(i, ([alone, with], [level, low, n]))| {
            format!(
                "{:>4.0} s {alone:>3} {with:>3}  {:.2} {:.2}",
                i as f64 * SPAN,
                level / n.max(1.0),
                low / n.max(1.0)
            )
        })
        .collect();
    println!(
        "every {SPAN:.0} s, bursts with the onset alone and with the beat, mean level and low band:"
    );
    for row in timeline.chunks(3) {
        println!("  {}", row.join("    "));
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
