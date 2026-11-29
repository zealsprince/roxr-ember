//! The nebula: a web of filaments filling the volume, strands that meet at
//! nodes and thin out between them, grown by walkers that run the web's
//! edges and lay long-lived matter as they go. The web is a fixed graph:
//! nodes spread evenly through a ball, each joined to its nearest few by a
//! gently bowed edge. Its matter sits cold and dim, the cover's colours
//! greyed, and lives for most of a minute of the music's clock, so the web
//! renews itself by the walkers going round it again rather than fading
//! out or filling in.
//!
//! Each walker belongs to a slice of the spectrum. The bass walkers keep to
//! the lower part of the web and lay thick strands, the highs keep to the
//! upper part and lay fine ones, so a band's light shows where it lives. A
//! hit in a band lights its walkers' matter again from the newest back to
//! the oldest (`glow.rs`), which runs along the strands they last walked,
//! node to node.
//!
//! A rare strong hit sets a blast off at a node (`blasts.rs`): the sim
//! shoves the gas round it, which carries the web's matter outward, and
//! runners leave the node along its edges, laying hot matter that cools as
//! they run on outward through the web. A click sends a few small runners
//! out of the node under the pointer, and a drag let go sets a blast off
//! there. On the CPU alone, so it's tested without a GPU.

use glam::Vec3;

use crate::blasts::{self, Blasts};
use crate::hand::Touch;

/// The walkers, the runners, and every jet the nebula throws.
pub const WALKERS: usize = 48;
pub const RUNNERS: usize = 16;
pub const SLOTS: usize = WALKERS + RUNNERS;

/// The slices of the spectrum the walkers share out, four to a slice.
const BANDS: usize = 12;

/// How many nodes the web has and how many of its nearest each joins. Up
/// on the first, a finer mesh with shorter strands; up on the second, a
/// tangle with no open cells.
const NODES: usize = 90;
const LINKS: usize = 3;
/// How far from the middle the nodes reach, in sides: inside the fade, so
/// the web's edge thins out on the fade and never on a face.
const REACH: f32 = 0.38;
/// The longest an edge may be, in sides: a node with no near neighbour
/// keeps fewer links rather than a strand across the whole web.
const LONGEST: f32 = 0.3;
/// How far an edge bows off straight at most, as a share of its length.
/// Up, the web reads as hung silk; down, as struts.
const BOW: f32 = 0.18;

/// How fast a walker runs, in sides a second of the music's clock, at rest
/// and what its band at full adds. Up, the web renews sooner and a hit's
/// light runs further along it in the same age.
const SPEED: f32 = 0.014;
const MUSIC_SPEED: f32 = 0.02;
/// How much faster the walkers run while the web is first built, and for
/// how long, in seconds of the music's clock: the web grows in over the
/// first several seconds instead of a minute.
const BUILD_SPEED: f32 = 7.0;
const BUILD_TIME: f32 = 9.0;

/// How strongly a walker keeps to its band's height when it picks the next
/// edge at a node, against chance. Up, each band's strands keep to one
/// layer of the web; down, every band wanders all of it.
const KEEP_HEIGHT: f32 = 3.0;
/// The height a bass walker keeps to and a top one, in sides.
const HOME: (f32, f32) = (-0.24, 0.24);

/// How far a node's bright knot reaches along its strands, in sides. Up,
/// fat knots; down, the strands hardly swell where they meet.
const KNOT: f32 = 0.035;

/// How long a blast's runners run and how fast, in seconds and sides a
/// second, and how far out they carry their heat, to 1/e in sides. Up on
/// the last, a blast lights the web further out round it.
const RUN_LIFE: f32 = 2.6;
const RUN_SPEED: f32 = 0.16;
const RUN_REACH: f32 = 0.18;
/// How hot a full blast's runners leave the node, against a hit at full.
const RUN_HEAT: f32 = 3.0;
/// How hot a click's runners are, how long they run and how fast.
const POKE_HEAT: f32 = 0.9;
const POKE_LIFE: f32 = 1.2;
const POKE_SPEED: f32 = 0.08;

/// How far a drag has to travel, in sides, for letting it go to set a
/// blast off.
const FLING: f32 = 0.08;

/// One edge of the web: its two nodes and how it bows.
#[derive(Clone, Copy, Debug)]
struct Edge {
    a: usize,
    b: usize,
    bow: Vec3,
    length: f32,
}

/// A walker or a runner on the web.
#[derive(Clone, Copy, Debug)]
struct Walker {
    edge: usize,
    /// Running from the edge's a to its b, or back.
    forward: bool,
    /// How far along the edge, 0..1.
    t: f32,
    position: Vec3,
    last: Vec3,
    band: usize,
    /// For a runner: seconds it has left, its heat as it left, how far it
    /// has run, its speed and the blast's centre it runs out from.
    life: f32,
    heat: f32,
    run: f32,
    speed: f32,
    from: Vec3,
}

/// What the music and the pointer say this step, as the nebula hears it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Hearing {
    /// Each slice's loudness, 0..1.
    pub energy: [f32; BANDS],
    pub open: f32,
    pub kick: f32,
    pub high: f32,
    pub playing: bool,
    /// As the backdrop: no blasts, so nothing flashes under text.
    pub calm: bool,
    pub touch: Touch,
}

/// Where a jet of the nebula is this step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tip {
    pub position: Vec3,
    pub last: Vec3,
    pub heading: Vec3,
    /// Across its strand, square to its heading.
    pub side: Vec3,
    pub at: f32,
    /// How much a node swells it here, 0 midway along an edge and 1 at a
    /// node.
    pub knot: f32,
    /// How hot what it lays leaves, for a runner; none for a walker, whose
    /// band says.
    pub heat: Option<f32>,
    pub alive: bool,
}

#[derive(Clone, Debug)]
pub struct Nebula {
    nodes: Vec<Vec3>,
    edges: Vec<Edge>,
    /// Each node's edges.
    links: Vec<Vec<usize>>,
    walkers: [Walker; WALKERS],
    runners: [Walker; RUNNERS],
    blasts: Blasts,
    /// Seconds of the music's clock since the web started growing.
    age: f32,
    /// A number that moves on with every choice, so the walk never repeats.
    luck: u32,
    /// How far the held drag has travelled, and where it was.
    flung: f32,
    held: Option<Vec3>,
}

impl Default for Nebula {
    fn default() -> Nebula {
        let nodes = spread_nodes();
        let (edges, links) = join(&nodes);

        let walkers = std::array::from_fn(|k| {
            // Every walker starts at a node of its own, spread through the
            // web, each band's four apart.
            let node = (k * 7 + k / BANDS) % NODES;
            let edge = links[node].first().copied().unwrap_or(0);
            let forward = edges[edge].a == node;
            let start = nodes[node];
            Walker {
                edge,
                forward,
                t: 0.0,
                position: start,
                last: start,
                band: k % BANDS,
                life: 1.0,
                heat: 0.0,
                run: 0.0,
                speed: SPEED,
                from: start,
            }
        });
        let runners = std::array::from_fn(|k| Walker {
            life: 0.0,
            ..walkers[k]
        });

        Nebula {
            nodes,
            edges,
            links,
            walkers,
            runners,
            blasts: Blasts::default(),
            age: 0.0,
            luck: 1,
            flung: 0.0,
            held: None,
        }
    }
}

impl Nebula {
    /// Grows the web in again from the next step, as a scene starting.
    pub fn regrow(&mut self) {
        self.age = 0.0;
    }

    /// Moves the walkers, the runners and the blasts on by `dt` seconds of
    /// the music's clock, hearing over `wall` seconds of the wall's.
    pub fn advance(&mut self, hearing: &Hearing, dt: f32, wall: f32) {
        let dt = dt.clamp(0.0, 0.1);
        self.age += dt;
        let build = if self.age < BUILD_TIME {
            1.0 + (BUILD_SPEED - 1.0) * (1.0 - self.age / BUILD_TIME)
        } else {
            1.0
        };

        for k in 0..WALKERS {
            let energy = hearing.energy[self.walkers[k].band].clamp(0.0, 1.0);
            let speed = (SPEED + MUSIC_SPEED * energy) * build;
            let mut walker = self.walkers[k];
            self.walk(&mut walker, speed * dt);
            self.walkers[k] = walker;
        }

        for k in 0..RUNNERS {
            let mut runner = self.runners[k];
            if runner.life <= 0.0 {
                runner.last = runner.position;
                self.runners[k] = runner;
                continue;
            }
            runner.life -= dt;
            let step = runner.speed * dt;
            runner.run += step;
            self.walk(&mut runner, step);
            self.runners[k] = runner;
        }

        // The blasts, heard on the wall's time; none as the backdrop. A new
        // one lands on the node nearest where it went off.
        let touch = hearing.touch;
        let flung = self.fling(&touch);
        let blast_hearing = blasts::Hearing {
            energy: hearing.energy,
            open: hearing.open,
            kick: hearing.kick,
            high: hearing.high,
            playing: hearing.playing && !hearing.calm,
            at: flung,
        };
        self.blasts.advance(&blast_hearing, dt, wall);
        if self.blasts.fresh() > 0.0 {
            let node = self.nearest(self.blasts.newest().map_or(Vec3::ZERO, |b| b.centre));
            let centre = self.nodes[node];
            if let Some(blast) = self.blasts.newest_mut() {
                blast.centre = centre;
                let (band, strength) = (blast.band, blast.strength);
                self.burst(
                    node,
                    band,
                    RUN_HEAT * strength.min(1.2),
                    RUN_LIFE,
                    RUN_SPEED,
                );
            }
        }

        // A click lights the strands round the node under it.
        if touch.sparks > 0.0 && touch.reach > 0.0 && flung.is_none() {
            let node = self.nearest(touch.point);
            let band = self.loudest(&hearing.energy);
            self.burst(node, band, POKE_HEAT, POKE_LIFE, POKE_SPEED);
        }
    }

    /// Where a drag let go after travelling far enough lands, the step it's
    /// let go.
    fn fling(&mut self, touch: &Touch) -> Option<Vec3> {
        if touch.reach > 0.0 && touch.grip > 0.0 && touch.stir.length() > 0.05 {
            if let Some(was) = self.held {
                self.flung += was.distance(touch.point);
            }
            self.held = Some(touch.point);
            return None;
        }

        let flung = (self.flung > FLING).then_some(self.held).flatten();
        self.flung = 0.0;
        self.held = None;
        flung
    }

    /// Sends runners out of `node` along each of its edges, as many as
    /// there are free, in `band`'s colour.
    fn burst(&mut self, node: usize, band: usize, heat: f32, life: f32, speed: f32) {
        let centre = self.nodes[node];
        let edges = self.links[node].clone();
        for edge in edges {
            let slot = (0..RUNNERS)
                .min_by(|&a, &b| self.runners[a].life.total_cmp(&self.runners[b].life))
                .unwrap_or(0);
            self.runners[slot] = Walker {
                edge,
                forward: self.edges[edge].a == node,
                t: 0.0,
                position: centre,
                last: centre,
                band,
                life,
                heat,
                run: 0.0,
                speed,
                from: centre,
            };
        }
    }

    /// Runs `walker` on `step` sides along the web, onto the next edge at
    /// each node it reaches.
    fn walk(&mut self, walker: &mut Walker, step: f32) {
        walker.last = walker.position;
        let mut left = step;

        // A fast walker can pass a node in a step; a short edge twice.
        for _ in 0..4 {
            let edge = self.edges[walker.edge];
            let room = (1.0 - walker.t) * edge.length;
            if left < room {
                walker.t += left / edge.length.max(1e-4);
                break;
            }
            left -= room;
            let node = if walker.forward { edge.b } else { edge.a };
            let next = self.choose(walker, node);
            walker.edge = next;
            walker.forward = self.edges[next].a == node;
            walker.t = 0.0;
        }

        walker.position = self.point(walker.edge, walker.forward, walker.t);
    }

    /// The edge a walker takes out of `node`: a runner the one heading most
    /// out from its blast, a walker one towards its band's height, by
    /// chance among the rest. Never straight back, unless there's no other.
    fn choose(&mut self, walker: &Walker, node: usize) -> usize {
        let here = self.nodes[node];
        let home = HOME.0 + (HOME.1 - HOME.0) * walker.band as f32 / (BANDS - 1) as f32;
        let runner = walker.heat > 0.0;

        let mut best = (walker.edge, f32::MIN);
        for &edge in &self.links[node] {
            if edge == walker.edge && self.links[node].len() > 1 {
                continue;
            }
            let e = self.edges[edge];
            let far = self.nodes[if e.a == node { e.b } else { e.a }];
            self.luck = hash(self.luck);
            let chance = (self.luck >> 8) as f32 / (1u32 << 24) as f32;
            let score = if runner {
                (far - walker.from).length() - (here - walker.from).length() + 0.02 * chance
            } else {
                chance - KEEP_HEIGHT * (far.y - home).abs()
            };
            if score > best.1 {
                best = (edge, score);
            }
        }
        best.0
    }

    /// The point `t` along edge `edge`, from its a or its b.
    fn point(&self, edge: usize, forward: bool, t: f32) -> Vec3 {
        let e = self.edges[edge];
        let t = if forward { t } else { 1.0 - t };
        let (a, b) = (self.nodes[e.a], self.nodes[e.b]);
        let middle = 0.5 * (a + b) + e.bow;
        a * (1.0 - t) * (1.0 - t) + middle * 2.0 * t * (1.0 - t) + b * t * t
    }

    fn nearest(&self, point: Vec3) -> usize {
        (0..self.nodes.len())
            .min_by(|&a, &b| {
                self.nodes[a]
                    .distance(point)
                    .total_cmp(&self.nodes[b].distance(point))
            })
            .unwrap_or(0)
    }

    fn loudest(&self, energy: &[f32; BANDS]) -> usize {
        (0..BANDS)
            .max_by(|&a, &b| energy[a].total_cmp(&energy[b]))
            .unwrap_or(0)
    }

    /// Every jet this step: the walkers, then the runners.
    pub fn tips(&self) -> [Tip; SLOTS] {
        std::array::from_fn(|i| {
            let (walker, runner) = if i < WALKERS {
                (&self.walkers[i], false)
            } else {
                (&self.runners[i - WALKERS], true)
            };
            let edge = self.edges[walker.edge];
            let ahead = walker.position - walker.last;
            let heading = ahead
                .try_normalize()
                .unwrap_or_else(|| (self.nodes[edge.b] - self.nodes[edge.a]).normalize_or(Vec3::X));
            let side = heading.cross(Vec3::Y).try_normalize().unwrap_or(Vec3::X);
            let from_node = (walker.t.min(1.0 - walker.t) * edge.length).max(0.0);
            let alive = !runner || walker.life > 0.0;
            Tip {
                position: walker.position,
                last: walker.last,
                heading,
                side,
                at: (walker.band as f32 + 0.5) / BANDS as f32,
                knot: (-from_node / KNOT).exp(),
                heat: runner.then(|| {
                    walker.heat * (-walker.run / RUN_REACH).exp() * (walker.life / 0.4).min(1.0)
                }),
                alive,
            }
        })
    }

    pub fn blasts(&self) -> &Blasts {
        &self.blasts
    }
}

/// The web's nodes, spread evenly through a ball: each the best of a few
/// candidates, the one furthest from those already placed. The same every
/// time.
fn spread_nodes() -> Vec<Vec3> {
    let mut nodes: Vec<Vec3> = Vec::with_capacity(NODES);
    let mut luck = 0x2545_f491u32;
    let mut next = || {
        luck = hash(luck);
        (luck >> 8) as f32 / (1u32 << 23) as f32 - 1.0
    };

    while nodes.len() < NODES {
        let mut best = (Vec3::ZERO, -1.0);
        for _ in 0..12 {
            let p = Vec3::new(next(), next(), next());
            if p.length() > 1.0 {
                continue;
            }
            let p = p * REACH;
            let room = nodes.iter().map(|n| n.distance(p)).fold(f32::MAX, f32::min);
            if room > best.1 {
                best = (p, room);
            }
        }
        if best.1 >= 0.0 {
            nodes.push(best.0);
        }
    }
    nodes
}

/// Joins each node to its nearest few, no edge twice and none too long, each
/// bowed a way of its own; and each node's edges.
fn join(nodes: &[Vec3]) -> (Vec<Edge>, Vec<Vec<usize>>) {
    let mut edges: Vec<Edge> = Vec::new();
    let mut links = vec![Vec::new(); nodes.len()];

    for (a, &p) in nodes.iter().enumerate() {
        let mut near: Vec<usize> = (0..nodes.len()).filter(|&b| b != a).collect();
        near.sort_by(|&x, &y| nodes[x].distance(p).total_cmp(&nodes[y].distance(p)));

        for (n, &b) in near.iter().take(LINKS).enumerate() {
            let length = nodes[b].distance(p);
            // The nearest is always joined, so no node is left alone.
            if n > 0 && length > LONGEST {
                continue;
            }
            if edges.iter().any(|e| (e.a, e.b) == (a.min(b), a.max(b))) {
                continue;
            }

            let way = (nodes[b] - p) / length.max(1e-4);
            let seed = hash((a * 131 + b) as u32);
            let turn = (seed >> 8) as f32 / (1u32 << 24) as f32 * std::f32::consts::TAU;
            let (first, second) = across(way);
            let amount = BOW * (0.3 + 0.7 * ((hash(seed) >> 8) as f32 / (1u32 << 24) as f32));
            let bow = (first * turn.cos() + second * turn.sin()) * amount * length;

            links[a].push(edges.len());
            links[b].push(edges.len());
            edges.push(Edge {
                a: a.min(b),
                b: a.max(b),
                bow,
                // The bow lengthens the curve a little; near enough.
                length: length * (1.0 + 0.6 * amount * amount),
            });
        }
    }
    (edges, links)
}

fn across(axis: Vec3) -> (Vec3, Vec3) {
    let side = if axis.x.abs() > 0.9 { Vec3::Z } else { Vec3::X };
    let first = axis.cross(side).normalize_or(Vec3::Y);
    (first, axis.cross(first))
}

fn hash(v: u32) -> u32 {
    let mut v = v.wrapping_mul(747_796_405).wrapping_add(2_891_336_453);
    v ^= v >> 16;
    v = v.wrapping_mul(0x7feb_352d);
    v ^= v >> 15;
    v = v.wrapping_mul(0x846c_a68b);
    v ^ (v >> 16)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 60.0;

    fn playing() -> Hearing {
        Hearing {
            open: 1.0,
            playing: true,
            ..Hearing::default()
        }
    }

    #[test]
    fn the_web_is_one_piece_with_strands_meeting_at_nodes() {
        let nebula = Nebula::default();
        assert_eq!(nebula.nodes.len(), NODES);
        assert!(nebula.nodes.iter().all(|n| n.length() <= REACH + 1e-5));
        assert!(nebula.links.iter().all(|l| !l.is_empty()));

        // Every node reaches every other along the edges.
        let mut seen = [false; NODES];
        let mut todo = vec![0];
        while let Some(n) = todo.pop() {
            if std::mem::replace(&mut seen[n], true) {
                continue;
            }
            for &e in &nebula.links[n] {
                let edge = nebula.edges[e];
                todo.push(if edge.a == n { edge.b } else { edge.a });
            }
        }
        let reached = seen.iter().filter(|&&s| s).count();
        assert!(reached > NODES * 9 / 10, "{reached} of {NODES}");

        let meeting = nebula.links.iter().filter(|l| l.len() >= 3).count();
        assert!(meeting > NODES / 3, "{meeting} nodes where three meet");
    }

    #[test]
    fn walkers_keep_to_the_strands_and_their_bands_height() {
        let mut nebula = Nebula::default();
        let hearing = playing();
        let mut heights = [0.0f32; BANDS];
        let steps = 60 * 120;
        for _ in 0..steps {
            nebula.advance(&hearing, DT, DT);
            for tip in &nebula.tips()[..WALKERS] {
                let step = tip.position.distance(tip.last);
                assert!(step < 0.01, "a jump of {step}");
                assert!(tip.position.length() < REACH + 0.06, "{tip:?}");
            }
            for w in &nebula.walkers {
                heights[w.band] += w.position.y / steps as f32 / 4.0;
            }
        }
        assert!(heights[0] < heights[11] - 0.1, "{heights:?}");
    }

    #[test]
    fn a_blast_lands_on_a_node_and_sends_hot_runners_out_that_cool() {
        let mut nebula = Nebula::default();
        let mut hearing = playing();
        for _ in 0..60 * 10 {
            nebula.advance(&hearing, DT, DT);
        }
        hearing.kick = 1.0;
        hearing.energy = [1.0; BANDS];
        nebula.advance(&hearing, DT, DT);
        let blast = nebula.blasts().blasts()[0];
        assert!(nebula.nodes.iter().any(|n| n.distance(blast.centre) < 1e-6));

        let hot = |n: &Nebula| {
            n.tips()[WALKERS..]
                .iter()
                .filter(|t| t.alive)
                .filter_map(|t| t.heat)
                .fold(0.0, f32::max)
        };
        let first = hot(&nebula);
        assert!(first > 1.0, "{first}");
        hearing.kick = 0.0;
        for _ in 0..60 {
            nebula.advance(&hearing, DT, DT);
        }
        let later = hot(&nebula);
        assert!(later < first * 0.7, "{first} to {later}");

        // Gone a while on, and the runners out from the node.
        for _ in 0..60 * 3 {
            nebula.advance(&hearing, DT, DT);
        }
        assert!(nebula.tips()[WALKERS..].iter().all(|t| !t.alive));
    }

    #[test]
    fn the_backdrop_sets_no_blast_off() {
        let mut nebula = Nebula::default();
        let mut hearing = Hearing {
            calm: true,
            ..playing()
        };
        for step in 0..60 * 30u32 {
            hearing.kick = if step.is_multiple_of(30) { 1.0 } else { 0.0 };
            hearing.energy = [if step % 20 < 3 { 1.0 } else { 0.1 }; BANDS];
            nebula.advance(&hearing, DT, DT);
            assert_eq!(nebula.blasts().fresh(), 0.0);
        }
    }
}
