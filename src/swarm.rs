//! Swarm: a flock of points following a few roaming leaders, which bursts apart on the beat and
//! gathers again.
//!
//! The leaders wander as Ribbons' cords do, two bands each, faster while their bands sound.
//! The points are the sim's particles, steered each step towards their own leader and stirred
//! by curl noise, so the flock flows instead of sitting in a ball. A beat throws them out from
//! their leaders and the pull brings them back, and now and then a strong one scatters the whole
//! flock before it gathers again. Each flock is as strong as its two bands: louder, it holds more
//! points, brighter and looser. The camera follows the flock's middle.

use glam::Vec3;

use crate::head::Head;

pub const LEADERS: usize = 6;
pub const SLOTS: usize = LEADERS;

const BANDS: usize = 12;

const BURST_ON: f32 = 0.35;
const BURST_GAP: f32 = 0.3;
const BURST_FALL: f32 = 0.35;

const SCATTER_ON: f32 = 0.6;
const SCATTER_GAP: f32 = 4.0;
const SCATTER_FALL: f32 = 0.3;

#[derive(Clone, Copy, Debug, Default)]
pub struct Hearing {
    pub energy: [f32; BANDS],
    pub kick: f32,
    pub high: f32,
    pub playing: bool,
    pub calm: bool,
}

/// One leader as the sim needs it: where it is, where it's going, its band, how hard its flock is
/// bursting and scattering, and how loud its bands are.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Leader {
    pub position: Vec3,
    pub heading: Vec3,
    pub at: f32,
    pub burst: f32,
    pub scatter: f32,
    pub strength: f32,
}

#[derive(Clone, Debug)]
pub struct Swarm {
    leaders: [Head; LEADERS],
    bursts: [f32; LEADERS],
    since_burst: f32,
    scatter: f32,
    since_scatter: f32,
    strengths: [f32; LEADERS],
    turn: usize,
}

impl Default for Swarm {
    fn default() -> Swarm {
        Swarm {
            leaders: std::array::from_fn(Head::strand),
            bursts: [0.0; LEADERS],
            since_burst: BURST_GAP,
            scatter: 0.0,
            since_scatter: SCATTER_GAP,
            strengths: [0.0; LEADERS],
            turn: 0,
        }
    }
}

impl Swarm {
    pub fn advance(&mut self, hearing: &Hearing, dt: f32, wall: f32) {
        let dt = dt.clamp(0.0, 0.1);
        let wall = wall.clamp(0.0, 0.1);

        for (k, leader) in self.leaders.iter_mut().enumerate() {
            let energy = 0.5 * (hearing.energy[2 * k] + hearing.energy[2 * k + 1]);
            leader.advance(energy.clamp(0.0, 1.0), dt);
            self.bursts[k] *= (-wall / BURST_FALL).exp();
            self.strengths[k] = energy.clamp(0.0, 1.5);
        }

        // Now and then a strong kick scatters every flock at once.
        self.scatter *= (-wall / SCATTER_FALL).exp();
        self.since_scatter += wall;
        let kick = hearing.kick.clamp(0.0, 1.0);
        if hearing.playing
            && !hearing.calm
            && kick > SCATTER_ON
            && self.since_scatter >= SCATTER_GAP
        {
            self.scatter = kick;
            self.since_scatter = 0.0;
        }

        // A beat bursts the whole flock, its loudest leader's hardest; a high hit bursts one leader's in turn.
        self.since_burst += wall;
        if hearing.playing && !hearing.calm && self.since_burst >= BURST_GAP {
            let low = hearing.kick.clamp(0.0, 1.0);
            let high = hearing.high.clamp(0.0, 1.0);
            if low > BURST_ON {
                for (k, burst) in self.bursts.iter_mut().enumerate() {
                    let energy = 0.5 * (hearing.energy[2 * k] + hearing.energy[2 * k + 1]);
                    *burst = burst.max(low * (0.4 + 0.6 * energy.clamp(0.0, 1.0)));
                }
                self.since_burst = 0.0;
            } else if high > BURST_ON {
                self.turn = (self.turn + 1) % LEADERS;
                self.bursts[self.turn] = self.bursts[self.turn].max(high);
                self.since_burst = 0.0;
            }
        }
    }

    pub fn leaders(&self) -> [Leader; SLOTS] {
        std::array::from_fn(|k| Leader {
            position: self.leaders[k].position,
            heading: self.leaders[k].heading,
            at: (2.0 * k as f32 + 1.0) / BANDS as f32,
            burst: self.bursts[k],
            scatter: self.scatter,
            strength: self.strengths[k],
        })
    }

    pub fn middle(&self) -> Vec3 {
        self.leaders.iter().map(|l| l.position).sum::<Vec3>() / LEADERS as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 60.0;

    #[test]
    fn leaders_roam_and_stay_in_the_volume() {
        let mut swarm = Swarm::default();
        let hearing = Hearing {
            energy: [0.7; BANDS],
            playing: true,
            ..Hearing::default()
        };
        for _ in 0..60 * 300 {
            swarm.advance(&hearing, DT, DT);
            for leader in swarm.leaders() {
                assert!(leader.position.abs().max_element() < 0.5, "{leader:?}");
            }
        }
    }

    #[test]
    fn a_beat_bursts_the_flock_and_it_settles() {
        let mut swarm = Swarm::default();
        let mut hearing = Hearing {
            energy: [0.5; BANDS],
            playing: true,
            ..Hearing::default()
        };
        hearing.kick = 0.8;
        swarm.advance(&hearing, DT, DT);
        assert!(swarm.leaders().iter().all(|l| l.burst > 0.2));

        hearing.kick = 0.0;
        for _ in 0..60 * 3 {
            swarm.advance(&hearing, DT, DT);
        }
        assert!(swarm.leaders().iter().all(|l| l.burst < 0.01));
    }

    #[test]
    fn a_strong_kick_scatters_the_flock_now_and_then() {
        let mut swarm = Swarm::default();
        let mut hearing = Hearing {
            playing: true,
            kick: 0.9,
            ..Hearing::default()
        };
        swarm.advance(&hearing, DT, DT);
        assert!(swarm.leaders().iter().all(|l| l.scatter > 0.8));

        // Another strong kick right after doesn't scatter it again.
        for _ in 0..60 {
            swarm.advance(&hearing, DT, DT);
        }
        let settling = swarm.leaders()[0].scatter;
        assert!(settling < 0.3, "{settling}");

        hearing.kick = 0.0;
        for _ in 0..60 * 3 {
            swarm.advance(&hearing, DT, DT);
        }
        assert!(swarm.leaders()[0].scatter < 0.01);
    }

    #[test]
    fn each_flock_is_as_strong_as_its_bands() {
        let mut swarm = Swarm::default();
        let mut hearing = Hearing {
            playing: true,
            ..Hearing::default()
        };
        hearing.energy[0] = 1.0;
        hearing.energy[1] = 1.0;
        swarm.advance(&hearing, DT, DT);
        let leaders = swarm.leaders();
        assert!(leaders[0].strength > 0.9 && leaders[1].strength < 0.01);
    }
}
