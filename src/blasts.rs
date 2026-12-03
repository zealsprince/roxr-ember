use glam::Vec3;

pub const BANDS: usize = 12;

pub const MOST: usize = 12;

const BURN: (f32, f32) = (0.6, 0.25);

const SIZE: (f32, f32) = (0.06, 0.03);

const PUSH: f32 = 140.0;

const GUST_ON: f32 = 0.75;
const GAP: f32 = 9.0;
const GUST_RISE: f32 = 0.25;
const GUST_TIME: f32 = 0.3;

const KICK_ON: f32 = 0.85;

const WEAKEST: f32 = 0.55;

const FULL: f32 = 0.4;

const ONE_AT_A_TIME: f32 = 1.5;

const REACH: f32 = 0.3;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Blast {
    pub centre: Vec3,
    pub age: f32,
    pub band: usize,
    pub strength: f32,
    /// A small one on the beat, which never holds a big one back.
    pub beat: bool,
}

impl Blast {
    pub fn at(&self) -> f32 {
        (self.band as f32 + 0.5) / BANDS as f32
    }

    fn high(&self) -> f32 {
        self.band as f32 / (BANDS - 1) as f32
    }

    pub fn burn(&self) -> f32 {
        lerp(BURN, self.high())
    }

    pub fn alive(&self) -> bool {
        self.age < 4.0 * self.burn()
    }

    pub fn radius(&self) -> f32 {
        let size = lerp(SIZE, self.high()) * (0.4 + 0.6 * self.strength.min(1.2));
        size * (1.0 - (-self.age / (0.35 * self.burn())).exp())
    }

    pub fn push(&self) -> f32 {
        PUSH * self.strength.min(1.2) * (-self.age / (0.5 * self.burn())).exp()
    }

    pub fn heat(&self) -> f32 {
        let held = 1.0 - smoothstep(0.5 * self.burn(), self.burn(), self.age);
        1.8 * self.strength.min(1.2) * held
    }
}

fn smoothstep(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn lerp(a: (f32, f32), t: f32) -> f32 {
    a.0 + (a.1 - a.0) * t.clamp(0.0, 1.0)
}

fn jitter(seed: u32) -> Vec3 {
    let mut v = seed.wrapping_mul(747_796_405).wrapping_add(2_891_336_453);
    let mut next = || {
        v ^= v >> 16;
        v = v.wrapping_mul(0x7feb_352d);
        v ^= v >> 15;
        v = v.wrapping_mul(0x846c_a68b);
        v ^= v >> 16;
        (v >> 8) as f32 / (1u32 << 23) as f32 - 1.0
    };
    Vec3::new(next(), next(), next())
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Hearing {
    pub energy: [f32; BANDS],
    pub open: f32,
    pub kick: f32,
    pub high: f32,
    pub playing: bool,
    pub at: Option<Vec3>,
}

#[derive(Clone, Debug)]
pub struct Blasts {
    blasts: Vec<Blast>,
    gust: [f32; BANDS],
    energy: [f32; BANDS],
    since: f32,
    count: u32,
    fresh: f32,
}

impl Default for Blasts {
    fn default() -> Blasts {
        Blasts {
            blasts: Vec::new(),
            gust: [0.0; BANDS],
            energy: [0.0; BANDS],
            since: GAP,
            count: 0,
            fresh: 0.0,
        }
    }
}

impl Blasts {
    pub fn advance(&mut self, hearing: &Hearing, dt: f32, wall: f32) {
        let dt = dt.clamp(0.0, 0.1);
        let wall = wall.clamp(0.0, 0.1);
        self.fresh = 0.0;
        for blast in &mut self.blasts {
            blast.age += dt;
        }
        self.blasts.retain(Blast::alive);
        self.since += wall;

        let busy = self
            .blasts
            .iter()
            .any(|b| !b.beat && b.age < ONE_AT_A_TIME * b.burn());

        let open = hearing.open.clamp(0.0, 1.0);
        let full = hearing
            .energy
            .iter()
            .map(|e| e.clamp(0.0, 1.0))
            .sum::<f32>()
            / BANDS as f32;
        let mut best: Option<(usize, f32)> = None;
        for k in 0..BANDS {
            let energy = hearing.energy[k].clamp(0.0, 1.0);
            let rise = (energy - self.energy[k]).max(0.0) / wall.max(1e-4);
            self.energy[k] = energy;
            self.gust[k] =
                (self.gust[k] * (-wall / GUST_TIME).exp()).max((rise * GUST_RISE).min(1.0));

            if !hearing.playing || busy || self.since < GAP || full < FULL {
                continue;
            }
            let kicked =
                (k < 2 && hearing.kick > KICK_ON) || (k >= BANDS - 2 && hearing.high > KICK_ON);
            let hit = self.gust[k] > GUST_ON || kicked;
            if !hit {
                continue;
            }

            let struck = if k < 2 {
                hearing.kick
            } else if k >= BANDS - 2 {
                hearing.high
            } else {
                0.0
            };
            let strength =
                (self.gust[k].max(struck) * (0.5 + 0.5 * energy) * (0.3 + 0.7 * open)).min(1.2);
            if strength < WEAKEST {
                continue;
            }
            if best.is_none_or(|(_, s)| strength > s) {
                best = Some((k, strength));
            }
        }

        if let Some((k, strength)) = best {
            self.since = 0.0;
            self.gust[k] = 0.0;
            self.go_off(k, strength, None);
        }

        if let Some(point) = hearing.at {
            let loudest = (0..BANDS)
                .max_by(|&a, &b| self.energy[a].total_cmp(&self.energy[b]))
                .unwrap_or(0);
            let point = point.clamp(Vec3::splat(-REACH), Vec3::splat(REACH));
            self.since = 0.0;
            self.go_off(loudest, 0.9, Some(point));
        }
    }

    fn go_off(&mut self, band: usize, strength: f32, at: Option<Vec3>) {
        self.count = (self.count + 1) & 0x00ff_ffff;
        let seed = self.count;

        let high = band as f32 / (BANDS - 1) as f32;
        let centre = at.unwrap_or_else(|| {
            let mut p = jitter(seed);
            if p.length() > 1.0 {
                p = p.normalize() * jitter(seed ^ 0x55).x.abs();
            }
            p * REACH * (0.6 + 0.4 * high)
        });

        if self.blasts.len() >= MOST {
            self.blasts.remove(0);
        }
        self.fresh += strength;
        self.blasts.push(Blast {
            centre,
            age: 0.0,
            band,
            strength,
            beat: false,
        });
    }

    /// Sets a small one off on the beat, at a given spot.
    pub fn pop(&mut self, band: usize, strength: f32, at: Vec3) {
        self.go_off(band.min(BANDS - 1), strength, Some(at));
        if let Some(blast) = self.blasts.last_mut() {
            blast.beat = true;
        }
    }

    pub fn fresh(&self) -> f32 {
        self.fresh
    }

    pub fn blasts(&self) -> &[Blast] {
        &self.blasts
    }

    pub fn newest(&self) -> Option<&Blast> {
        self.blasts.last()
    }

    pub fn newest_mut(&mut self) -> Option<&mut Blast> {
        self.blasts.last_mut()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 60.0;

    fn loud() -> Hearing {
        Hearing {
            open: 1.0,
            playing: true,
            ..Hearing::default()
        }
    }

    #[test]
    fn a_hit_sets_its_band_off_and_it_burns_out() {
        let mut blasts = Blasts::default();
        let mut hearing = Hearing {
            energy: [0.5; BANDS],
            ..loud()
        };
        for _ in 0..(2.0 * GAP * 60.0) as usize {
            blasts.advance(&hearing, DT, DT);
        }
        hearing.energy[6] = 1.0;
        hearing.energy[7] = 0.6;
        blasts.advance(&hearing, DT, DT);
        assert_eq!(blasts.blasts().len(), 1);
        let blast = blasts.blasts()[0];
        assert_eq!(blast.band, 6);
        assert!(blast.centre.length() <= REACH * 1.01, "{blast:?}");

        for _ in 0..60 * 4 {
            blasts.advance(&hearing, DT, DT);
        }
        assert!(blasts.blasts().is_empty());
    }

    #[test]
    fn the_bass_goes_big_and_slow_and_the_highs_small_and_sharp() {
        let at = |band| Blast {
            centre: Vec3::ZERO,
            age: 1.0,
            band,
            strength: 1.0,
            beat: false,
        };
        assert!(at(0).radius() > 1.8 * at(11).radius());
        assert!(at(0).burn() > at(11).burn());
    }

    #[test]
    fn quiet_or_paused_music_sets_nothing_off() {
        let mut blasts = Blasts::default();
        let mut hearing = Hearing {
            open: 0.0,
            playing: true,
            ..Hearing::default()
        };
        for step in 0..600 {
            hearing.energy = [if step % 20 < 10 { 0.15 } else { 0.0 }; BANDS];
            blasts.advance(&hearing, DT, DT);
        }
        assert!(blasts.blasts().is_empty());

        let mut hearing = Hearing {
            playing: false,
            ..loud()
        };
        for step in 0..600 {
            hearing.energy = [if step % 20 < 10 { 1.0 } else { 0.0 }; BANDS];
            hearing.kick = 1.0;
            blasts.advance(&hearing, DT, DT);
        }
        assert!(blasts.blasts().is_empty());
    }

    #[test]
    fn a_busy_track_sets_one_off_every_several_seconds_at_most() {
        let mut blasts = Blasts::default();
        let mut hearing = loud();
        let mut gone_off = 0;

        for step in 0..60 * 60u32 {
            hearing.energy = std::array::from_fn(|k| {
                if (step + k as u32 * 5) % 15 < 3 {
                    1.0
                } else {
                    0.4
                }
            });
            hearing.kick = if step.is_multiple_of(30) { 1.0 } else { 0.0 };
            hearing.high = if step.is_multiple_of(15) { 1.0 } else { 0.0 };
            blasts.advance(&hearing, DT, DT);
            if blasts.fresh() > 0.0 {
                gone_off += 1;
                let young = blasts.blasts().iter().filter(|b| b.age < b.burn()).count();
                assert_eq!(young, 1);
            }
        }
        assert!((4..=7).contains(&gone_off), "{gone_off}");
    }

    #[test]
    fn a_lone_note_sets_nothing_off_however_hard() {
        let mut blasts = Blasts::default();
        let mut hearing = loud();
        for step in 0..60 * 60u32 {
            hearing.energy = [0.05; BANDS];
            if step % 50 < 3 {
                hearing.energy[(step / 50) as usize % BANDS] = 1.0;
            }
            blasts.advance(&hearing, DT, DT);
        }
        assert!(blasts.blasts().is_empty());
    }

    #[test]
    fn the_pointer_sets_one_off_where_it_says() {
        let mut blasts = Blasts::default();
        let hearing = Hearing {
            at: Some(Vec3::new(0.1, -0.05, 0.2)),
            ..loud()
        };
        blasts.advance(&hearing, DT, DT);
        assert_eq!(blasts.blasts().len(), 1);
        assert!(
            blasts.blasts()[0]
                .centre
                .distance(Vec3::new(0.1, -0.05, 0.2))
                < 1e-6
        );
    }
}
