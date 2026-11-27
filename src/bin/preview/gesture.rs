//! Scripted pointer input for a headless render, from `--pointer`, standing
//! in for rox's pointer lines so a click, a stir, an orbit and a zoom can be
//! rendered and looked at. Each gesture starts at a second of the render:
//!
//! - `hover@S=X,Y` moves the pointer to X,Y over the picture, 0..1 from its
//!   top-left, and leaves it there.
//! - `click@S=X,Y` moves there and clicks the left button.
//! - `stir@S=X,Y,X2,Y2,SECONDS` holds the left button and drags from the
//!   first point to the second over that long, then lets go.
//! - `orbit@S=X,Y,X2,Y2,SECONDS` does the same with the middle button.
//! - `scroll@S=LINES` scrolls that many lines, positive away from the user.
//! - `reset@S` clicks the middle button without moving.
//! - `leave@S` takes the pointer off the picture.

use crate::scene::Pointer;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Gesture {
    Hover([f32; 2]),
    Click([f32; 2]),
    Stir([f32; 2], [f32; 2], f32),
    Orbit([f32; 2], [f32; 2], f32),
    Scroll(f32),
    Reset,
    Leave,
}

/// The gestures in order, and where the pointer was left.
#[derive(Clone, Debug, Default)]
pub struct Script {
    gestures: Vec<(f64, Gesture)>,
    at: Option<[f32; 2]>,
}

impl Script {
    pub fn is_empty(&self) -> bool {
        self.gestures.is_empty()
    }

    /// Reads one `--pointer` value into the script.
    pub fn add(&mut self, text: &str) -> Result<(), String> {
        let bad = || format!("--pointer is KIND@SECONDS[=ARGS], not {text}");
        let (kind, rest) = text.split_once('@').ok_or_else(bad)?;
        let (at, args) = match rest.split_once('=') {
            Some((at, args)) => (at, args),
            None => (rest, ""),
        };
        let at: f64 = at.parse().map_err(|_| bad())?;
        let numbers: Vec<f32> = if args.is_empty() {
            Vec::new()
        } else {
            args.split(',')
                .map(|n| n.trim().parse::<f32>().map_err(|_| bad()))
                .collect::<Result<_, _>>()?
        };

        let gesture = match (kind, numbers.as_slice()) {
            ("hover", [x, y]) => Gesture::Hover([*x, *y]),
            ("click", [x, y]) => Gesture::Click([*x, *y]),
            ("stir", [x, y, x2, y2, seconds]) => {
                Gesture::Stir([*x, *y], [*x2, *y2], seconds.max(0.0))
            }
            ("orbit", [x, y, x2, y2, seconds]) => {
                Gesture::Orbit([*x, *y], [*x2, *y2], seconds.max(0.0))
            }
            ("scroll", [lines]) => Gesture::Scroll(*lines),
            ("reset", []) => Gesture::Reset,
            ("leave", []) => Gesture::Leave,
            _ => return Err(bad()),
        };
        self.gestures.push((at, gesture));
        self.gestures.sort_by(|a, b| a.0.total_cmp(&b.0));
        Ok(())
    }

    /// The pointer for the step at `into` seconds of the render, `dt` long.
    pub fn step(&mut self, into: f64, dt: f64) -> Pointer {
        let mut pointer = Pointer {
            at: self.at,
            ..Pointer::default()
        };

        for &(start, gesture) in &self.gestures {
            // Whether this gesture starts at this step, the nearest step to
            // its second.
            let near = |t: f64| (into - t) >= -0.5 * dt && (into - t) < 0.5 * dt;
            let begins = near(start);
            match gesture {
                Gesture::Hover(at) if begins => pointer.at = Some(at),
                Gesture::Click(at) if begins => {
                    pointer.at = Some(at);
                    pointer.poke = true;
                }
                Gesture::Stir(from, to, seconds) | Gesture::Orbit(from, to, seconds) => {
                    let end = start + f64::from(seconds);
                    let held = into >= start - 0.5 * dt && into < end - 0.5 * dt;
                    let ends = near(end);
                    if held {
                        let t =
                            ((into - start) / f64::from(seconds).max(1e-6)).clamp(0.0, 1.0) as f32;
                        pointer.at = Some([
                            from[0] + (to[0] - from[0]) * t,
                            from[1] + (to[1] - from[1]) * t,
                        ]);
                        match gesture {
                            Gesture::Stir(..) => {
                                pointer.stir = true;
                                pointer.poke |= begins;
                            }
                            _ => pointer.orbit = true,
                        }
                    } else if ends {
                        pointer.at = Some(to);
                    }
                }
                Gesture::Scroll(lines) if begins => pointer.scroll += lines,
                Gesture::Reset if begins => pointer.reset = true,
                Gesture::Leave if begins => pointer.at = None,
                _ => {}
            }
        }

        self.at = pointer.at;
        if pointer.at.is_none() {
            pointer = Pointer::default();
        }
        pointer
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_script_reads_and_plays() {
        let mut script = Script::default();
        for text in [
            "hover@0=0.5,0.5",
            "click@1=0.4,0.4",
            "stir@2=0.2,0.5,0.8,0.5,1",
            "scroll@4=3",
            "leave@5",
        ] {
            script.add(text).unwrap();
        }
        assert!(script.add("wave@1").is_err());

        let dt = 1.0 / 60.0;
        let mut seen = Vec::new();
        for step in 0..360 {
            seen.push(script.step(step as f64 * dt, dt));
        }
        assert_eq!(seen[10].at, Some([0.5, 0.5]));
        assert!(seen[60].poke && seen.iter().filter(|p| p.poke).count() == 2);
        assert!(seen[150].stir && !seen[200].stir);
        assert!(seen[240].scroll == 3.0);
        assert_eq!(seen[330], Pointer::default());
    }
}
