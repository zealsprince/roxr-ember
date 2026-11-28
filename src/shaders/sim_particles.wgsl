// The particles, the step's last pass. Each frame a slice of the buffer
// respawns at the jets' roots, one particle in every `lifetime`, so each
// particle lives at most that many steps and the buffer is reused in a
// ring with no counters. The rest ride the gas: they take up its velocity
// at their drag, a fine curl noise sampled where they are adds the curls
// finer than the grid, they dim as they go and die past the fade or on
// leaving the cube.
//
// The draw shows how densely they lie, never one alone, so what matters is
// that neighbours stay neighbours. A frame's new particles are laid in
// order along a few chords across each jet's root, so every chord leaves
// a line of them each frame and the flow draws those lines out into thin
// sheets, which fold and roll where the gas does. Nothing here is random
// per particle except where along its frame's slice of motion it starts.
//
// Positions are in sides of the cube from its centre and velocities in
// sides a second, unlike the grid's cells.

struct Particle {
    position: vec3<f32>,
    energy: f32,
    velocity: vec3<f32>,
    // Oklab's a and b, as two halves.
    colour: u32,
}

@group(0) @binding(1) var velocity_in: texture_3d<f32>;
@group(0) @binding(2) var trilinear: sampler;
@group(0) @binding(3) var curl_noise: texture_3d<f32>;
@group(0) @binding(4) var repeat: sampler;
@group(0) @binding(5) var<storage, read_write> particles: array<Particle>;

const PI: f32 = 3.141593;

// The seed lines across a jet's root that its particles leave from, each
// the edge of a sheet. More, a jet fills in towards a solid fan; fewer, a
// few bold sheets with dark gaps between them.
const SHEETS: u32 = 4u;
// How far a seed line wanders off the root's centre, as a share of the
// jet's width, quiet and at full. Up, the sheets cross less at the axis and
// a loud jet splits into separate sheets; down, every sheet runs through
// the core and the jet stays one bundle.
const CHORD_WANDER: vec2<f32> = vec2<f32>(0.3, 0.75);
// How thick a sheet leaves, as a share of the jet's width. Down, sheets are
// knife-thin and face-on they break into dots; up, they blur into slabs.
const SHEET_THICKNESS: f32 = 0.04;
// How much faster a line's middle leaves than its ends. Up, each sheet
// bows forward into a tongue; zero, it leaves as a flat front.
const BOW: f32 = 0.35;

// How a seed line's length breathes, as a share of the jet's width either
// side of the root, at its shortest and longest. Its ends are where a
// sheet's edges start, so with a fixed length every sheet had the same two
// edges forever. Down on the first, a line shrinks to a tuft at times.
const LINE_REACH: vec2<f32> = vec2<f32>(0.5, 1.15);
// How far a seed line bends, as the share of a full circle its arc takes:
// at rest, and what a note at either end of the slice adds. A straight line
// draws a flat sheet with straight edges; bent, the sheet leaves as a
// curled shell, and at 1 the line closes into a ring and the jet leaves as
// a tube. Up on the note, a melody curls its jet's sheets as it climbs.
const BEND: f32 = 0.35;
const BEND_NOTE: f32 = 0.4;
// How hard a gust gathers each line into strands, 0..1, and how many. Up,
// a hit breaks its jet's sheets into filaments with dark between; zero, a
// sheet leaves whole whatever plays.
const CLUMP: f32 = 0.85;
const CLUMPS: f32 = 5.0;
// How fast a line's points leave across the jet as well as along it, as a
// share of the jet's speed: at rest, and what the band at full and a gust
// add. It ripples along the line, so the sheet folds and tears into strands
// close to the root while neighbours stay together. Up, the jets fray at
// once; zero, the sheets leave flat and the gas alone folds them.
const TEAR: vec3<f32> = vec3<f32>(0.03, 0.07, 0.2);
// How many ripples run along a line.
const TEAR_WAVES: f32 = 2.5;
// How far the root itself wanders off its place, as a share of the jet's
// width at full. Up, a loud jet's root slews about and the jet whips; zero,
// it leaves from one point.
const WOBBLE: f32 = 0.45;
// How unevenly a line's ends stop, as a share of its length, one particle
// to the next. Up, a sheet's edges fray into a fringe; zero, an edge is the
// path of one point and runs as one smooth curve.
const FRAY: f32 = 0.15;

// How much of a bar's jet leaves from the bar's lit body rather than its
// top: the rest leaves from the top as any jet does. Up, the bars are
// columns of rising light and the smoke off their tops thins; down, the
// bars go dim and the jets leave from their tops alone.
const BAR_SHARE: f32 = 0.55;
// How fast the gas leaves a bar's floor and its top, as shares of the jet's
// speed. The bar's own push carries it on.
const BAR_RISE: vec2<f32> = vec2<f32>(0.1, 0.7);
// How bright a gap between a bar's segments seeds against a lit segment:
// the forces' own gap, so the rising light keeps the meter's rungs.
const BAR_GAP: f32 = 0.35;

// A point on a seed line bent into an arc that takes `bend` of a full
// circle, at `s` from -1 to 1 along it, with `reach` either side: x along
// the line, y off it. The arc's length stays the same however far it bends,
// and its middle sits on the root.
fn arc(s: f32, reach: f32, bend: f32) -> vec2<f32> {
    let half = PI * bend;
    if (abs(half) < 1e-3) {
        return vec2<f32>(s * reach, 0.0);
    }

    let radius = reach / half;
    let angle = half * s;
    let middle = radius * (1.0 - sin(half) / half);
    return vec2<f32>(radius * sin(angle), radius * (1.0 - cos(angle)) - middle);
}

// Where along the frame's slice a particle is, how its jet is picked, and
// where within the jet's share it falls, 0..1.
//
// The shares may add up to less than the whole slice, when the music is too
// quiet to throw it all: a particle past them is left dead, x -1.
fn pick(i: u32) -> vec2<f32> {
    let slice = (params.particles + params.lifetime - 1u) / params.lifetime;
    let u = (f32(i / params.lifetime) + 0.5) / f32(slice);
    var e = params.count;
    var start = 0.0;
    for (var k = 0u; k < params.count; k++) {
        let share = params.colours[k].w;
        if (u < start + share) {
            e = k;
            break;
        }
        start += share;
    }
    // Shares that make the whole slice may round short of its last
    // particle, which the last jet takes as it always did.
    if (e == params.count) {
        if (start < 0.999) {
            return vec2<f32>(-1.0, 0.0);
        }
        e = params.count - 1u;
    }
    let local = clamp((u - start) / max(params.colours[e].w, 1e-6), 0.0, 0.9999);
    return vec2<f32>(f32(e), local);
}

fn spawn(i: u32) -> Particle {
    var q: Particle;
    q.energy = 0.0;
    if (params.count == 0u) {
        return q;
    }

    // Where this particle stands in its frame's slice: the slice is laid
    // in order over the jets by their shares, and within a jet over its
    // lines, so neighbouring indices land next to each other.
    let picked = pick(i);
    if (picked.x < 0.0) {
        return q;
    }
    var p = seeded(i, picked);
    let e = u32(picked.x);
    p.energy *= params.extras[e].y;
    p.colour = with_jet(unpack2x16float(p.colour), e);
    return p;
}

fn seeded(i: u32, picked: vec2<f32>) -> Particle {
    var q: Particle;
    q.energy = 0.0;
    let n = f32(params.n);
    let e = u32(picked.x);
    var local = picked.y;

    let dir = params.directions[e].xyz;
    let side = select(vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(1.0, 0.0, 0.0), abs(dir.y) > 0.9);
    let t1 = normalize(cross(dir, side));
    let t2 = cross(dir, t1);

    let energy = params.origins[e].w;
    let band = min(energy, 1.0);
    let flare = params.colours[e].z;
    let shape = params.shapes[e];
    let gust = clamp(max(shape.y, flare), 0.0, 1.0);
    let clock = shape.z;
    let fe = f32(e);

    // The only randomness: where in the frame's slice of motion it starts,
    // so one frame's line joins the next instead of leaving rungs, a hair
    // of thickness, and how far short of the line's end it stops.
    let generation = params.frame / params.lifetime;
    let r = random3(vec3<u32>(i, generation, 0x9e37u));
    let width = params.jet_width / n;
    let speed_full = params.directions[e].w / n;

    if (params.seed.x > 2.5) {
        return fibre(e, local, r, energy);
    }
    if (params.seed.x > 1.5) {
        return line(e, local, r, energy, dir, t1, t2);
    }

    // A bar emits from its whole lit body: vertical lines up through it,
    // from the floor to the jet's root at its top, rising slowly and
    // brighter in its segments than in the gaps between them.
    if (params.seed.x > 0.5) {
        if (local < BAR_SHARE) {
            let at = local / BAR_SHARE;
            let line = floor(at * f32(SHEETS));
            let h = fract(at * f32(SHEETS));
            let top = params.origins[e].xyz / n;
            let floor_y = params.seed.y / n;
            let height = h * max(top.y - floor_y, 0.0);

            // Each line wanders across the bar's face on its own clock.
            let sway = 0.8 * sin(clock * 0.7 + line * 2.1 + fe) + 0.25 * sin(h * 9.0 + clock * 1.3 + line);
            let depth = 0.6 * sin(clock * 0.5 + line * 1.4 + fe * 0.3);
            let across = vec3<f32>(sway * width, 0.0, (depth + SHEET_THICKNESS * (r.y - 0.5)) * width * 0.6);
            let rise = speed_full * mix(BAR_RISE.x, BAR_RISE.y, h);
            let position = vec3<f32>(top.x, floor_y + height, top.z) + across + vec3<f32>(0.0, rise * params.dt * r.x, 0.0);

            let cell = fract(height / max(params.seed.z / n, 1e-4));
            let lit = BAR_GAP + (1.0 - BAR_GAP) * smoothstep(0.1, 0.35, cell) * (1.0 - smoothstep(0.65, 0.9, cell));
            q.position = position;
            q.velocity = vec3<f32>(0.0, rise, 0.0);
            q.energy = energy * lit * (0.5 + 0.5 * h);
            q.colour = pack2x16float(params.colours[e].xy);
            return q;
        }
        local = (local - BAR_SHARE) / (1.0 - BAR_SHARE);
    }

    // On a hit each line gathers into strands: its points bunch up along
    // it in a few knots, with gaps between, and they spread out again as
    // the gust dies.
    let chord = floor(local * f32(SHEETS));
    let even = 2.0 * fract(local * f32(SHEETS)) - 1.0;
    let gather = CLUMP * gust;
    let s = even - gather * sin(PI * CLUMPS * even) / (PI * CLUMPS);

    // Each line keeps turning, wandering off the centre, breathing and
    // bending on the jet's own clock, which runs faster the louder the jet,
    // so no two moments seed the same shape.
    let k = clock + chord * 1.618 + fe * 0.37;
    let angle = clock * 0.5 + fe * 1.7 + chord * PI / f32(SHEETS) + 0.6 * sin(clock * 0.5 + chord * 2.3 + fe);
    let along_chord = t1 * cos(angle) + t2 * sin(angle);
    let off_chord = t2 * cos(angle) - t1 * sin(angle);
    let wander = mix(CHORD_WANDER.x, CHORD_WANDER.y, band) * sin(clock * 0.8 + chord * 1.9 + fe * 0.7);
    let reach = mix(LINE_REACH.x, LINE_REACH.y, 0.5 + 0.5 * sin(k * 1.3 + 0.7 * sin(k * 0.45)));
    let lean = select(-1.0, 1.0, (u32(chord) & 1u) == 0u);
    let bend = clamp(BEND * sin(k * 0.7 + chord * 2.1) + BEND_NOTE * shape.x * lean, -1.0, 1.0);

    // A fringe at the ends, and the root's own wander.
    let end = 1.0 - FRAY * r.z;
    let point = arc(s * end, reach * width, bend);
    let wobble = (t1 * sin(clock * 1.1 + fe) + t2 * cos(clock * 0.83 + 2.0 * fe)) * WOBBLE * band * width;
    let across = along_chord * point.x + off_chord * (point.y + (wander + SHEET_THICKNESS * (r.y - 0.5)) * width) + wobble;

    let speed = speed_full * (1.0 - BOW * s * s);
    var position = params.origins[e].xyz / n + across + dir * (speed * params.dt * r.x);
    let radius = params.radius / n;
    if (radius > 0.0) {
        position = normalize(position) * max(length(position), radius * 1.01);
    }

    // Out along the axis, rippling across it along the line, so the sheet
    // folds as it leaves. The line's ends are dimmer, so a sheet's edge fades
    // instead of stopping.
    let ripple = sin(PI * TEAR_WAVES * s + k * 2.0 + chord * 1.3);
    let tear = (TEAR.x + TEAR.y * band + TEAR.z * gust) * speed_full;
    q.position = position;
    q.velocity = dir * speed + (off_chord * ripple + along_chord * 0.5 * cos(PI * TEAR_WAVES * s - k)) * tear;
    q.energy = energy * (1.0 - 0.6 * s * s) * (1.0 - smoothstep(0.7, 1.0, abs(s * end)) * 0.5);
    q.colour = pack2x16float(params.colours[e].xy);
    return q;
}

// A particle of the lines a jet lays along the stretch it moved this step:
// side by side along its side line, each a thin thread, filling the whole
// stretch so one step's lines join the next with no gap however fast the jet
// moves. A jet that has stopped lays its lines in one place.
fn line(e: u32, local: f32, r: vec3<f32>, energy: f32, dir: vec3<f32>, t1: vec3<f32>, t2: vec3<f32>) -> Particle {
    var q: Particle;
    let n = f32(params.n);
    let trail = params.trails[e];
    let side = params.sides[e];

    let lines = max(trail.w, 1.0);
    let which = min(floor(local * lines), lines - 1.0);
    let even = select(0.0, 2.0 * which / max(lines - 1.0, 1.0) - 1.0, lines > 1.5);
    // Each line wanders towards and away from its neighbours and brightens
    // and dims on its jet's own clock, so a brush never lays the same comb
    // of strands twice; up to `seed.w` of the gap between two lines.
    let clock = params.shapes[e].z;
    let fe = f32(e);
    let wander = params.seed.w * sin(clock * 0.7 + which * 2.3 + fe * 1.1) / max(lines - 1.0, 1.0);
    let across = even + wander;
    let glint = 1.0 - params.seed.w * 0.4 * (0.5 + 0.5 * sin(clock * 0.9 + which * 1.7 + fe));

    // A thread is round, its particles scattered across it, thicker the
    // louder its jet.
    let band = min(energy, 1.0);
    let thick = params.seed.y * (1.0 + params.seed.z * band) / n;
    let fuzz = (t1 * (r.y - 0.5) + t2 * (r.z - 0.5)) * thick;

    // Each end lies off the middle along the side line as it lay then, so
    // lines side by side meet across a corner instead of jumping.
    let bend = params.bends[e].xyz;
    let before = select(side.xyz, bend, dot(bend, bend) > 0.25);
    let start = trail.xyz / n + before * (across * side.w / n);
    let to = params.origins[e].xyz / n + side.xyz * (across * side.w / n);
    var position = mix(start, to, r.x) + fuzz;
    position += drifted(position, r.x);
    if (params.flow_shape.w > 0.5) {
        position = wrapped(position);
    }

    // A line that doesn't ride the gas lies still, but it still streaks
    // along its own length up close, never across it.
    let laid = to - start;
    let along = select(dir, laid / max(length(laid), 1e-9), dot(laid, laid) > 1e-14);
    q.position = position;
    q.velocity = select(dir * (params.directions[e].w / n), along * STILL, params.directions[e].w <= 0.0);
    q.energy = energy * (1.0 - 0.25 * even * even) * glint * params.shapes[e].w;
    q.colour = pack2x16float(params.colours[e].xy);
    return outside_dies(q);
}

// How fast a laid line that doesn't ride the gas drifts along itself, in
// sides a second: too slow to see in its life, but enough to say which way
// its streaks lie. The draw takes a particle slower than 1e-5 as having no
// way at all and streaks it out from the middle, which beaded every line.
const STILL: f32 = 3e-5;

// How far in from its burst a fibre starts, in sides, so a burst's fibres
// don't all pile into one white knot at its heart.
const FIBRE_START: f32 = 0.012;
// How tightly a fibre curls, at its straightest and its tightest, in turns
// of a radian per side of its length. Up, the fibres hook and coil; down,
// they're straight spokes.
const FIBRE_CURL: vec2<f32> = vec2<f32>(5.0, 22.0);
// How much of a fibre's length it takes to fade in from its root.
const FIBRE_ROOT: f32 = 0.3;
// How much a fibre's length differs from its burst's reach, as a share
// either way. Up, a ragged spray; zero, an even ball.
const FIBRE_RAGGED: f32 = 0.45;

// A point `s` sides along an arc leaving along `d`, curling about `k` at
// `curl` radians a side.
fn curl_arc(d: vec3<f32>, k: vec3<f32>, curl: f32, s: f32) -> vec3<f32> {
    if (abs(curl) < 1e-3) {
        return d * s;
    }
    let a = curl * s;
    return d * (sin(a) / curl) + cross(k, d) * ((1.0 - cos(a)) / curl);
}

// A particle of a burst's fibres: each fibre a curved arc out of the burst,
// its tip moving out along it fast at first and slowing, and the particles
// a step lays lying along the stretch the tip moved, so the fibre grows from
// its root to its end as one unbroken thread. Every fibre's direction, curl
// and length come from the burst's seed, so they're the same each step.
fn fibre(e: u32, local: f32, r: vec3<f32>, energy: f32) -> Particle {
    var q: Particle;
    let n = f32(params.n);
    let trail = params.trails[e];
    let lean = params.sides[e];

    let count = max(params.seed.z, 1.0);
    let f = min(floor(local * count), count - 1.0);
    let seed = u32(trail.y);
    let h = random3(vec3<u32>(seed, u32(f), 0xf1b3u));
    let g = random3(vec3<u32>(seed, u32(f), 0x2c91u));

    // Its way out: any way at all, leaning towards the burst's own.
    let z = 2.0 * h.x - 1.0;
    let around = 6.2831853 * h.y;
    let anyway = vec3<f32>(sqrt(max(1.0 - z * z, 0.0)) * cos(around), z, sqrt(max(1.0 - z * z, 0.0)) * sin(around));
    let d = normalize(mix(lean.xyz, anyway, lean.w) + vec3<f32>(1e-4, 0.0, 0.0));
    // The line it curls about, square to its way: off a random line, or off
    // a fixed one when the random one happens to lie along its way.
    let other = select(vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(1.0, 0.0, 0.0), abs(d.y) > 0.9);
    let skew = cross(d, other + (g - 0.5));
    let k = select(normalize(cross(d, other)), skew / max(length(skew), 1e-9), length(skew) > 1e-3);
    let curl = mix(FIBRE_CURL.x, FIBRE_CURL.y, h.z * h.z) * select(-1.0, 1.0, g.x > 0.5);
    let reach = trail.z * (1.0 + FIBRE_RAGGED * (2.0 * g.y - 1.0));

    // Where the tip was a step ago and is now, and this particle between.
    let tau = max(trail.w, 1e-3);
    let now = trail.x;
    let before = max(now - params.dt, 0.0);
    let s = FIBRE_START + reach * mix(1.0 - exp(-before / tau), 1.0 - exp(-now / tau), r.x);

    let thick = params.seed.y / n;
    let other_way = normalize(cross(d, k));
    let fuzz = (k * (r.y - 0.5) + other_way * (r.z - 0.5)) * thick;

    let centre = params.origins[e].xyz / n;
    q.position = centre + curl_arc(d, k, curl, s) + fuzz;
    q.position += drifted(q.position, r.x);
    q.velocity = vec3<f32>(0.0);
    // A fibre fades in from its root, so a burst's heart isn't a knot of
    // every fibre's start.
    let root = smoothstep(0.0, FIBRE_ROOT * reach, s - FIBRE_START);
    q.energy = energy * (0.7 + 0.6 * g.z) * root * params.shapes[e].w;
    q.colour = pack2x16float(params.colours[e].xy);
    return outside_dies(q);
}

// A particle laid past the cube's faces, or anywhere that isn't a number,
// lays nothing: a spray near a face reaches past it, and the step would only
// kill it there next time round. Not a number is told by the bits, since a
// compiler may fold a NaN comparison away.
fn outside_dies(p: Particle) -> Particle {
    var q = p;
    let bits = bitcast<vec4<u32>>(vec4<f32>(q.position, q.energy)) & vec4<u32>(0x7f800000u);
    let broken = any(bits == vec4<u32>(0x7f800000u));
    if (broken || any(abs(q.position) > vec3<f32>(0.5))) {
        q.energy = 0.0;
        q.position = vec3<f32>(0.0);
        q.velocity = vec3<f32>(0.0);
    }
    return q;
}

// What a band that isn't being hit does to the gas it threw, at full
// stillness: the share of its speed it loses, then how fast its colour fades
// towards grey and how much faster it dims, each a rate a second. Up on the
// first, a quiet band's smoke hangs where it is; up on the last, it's gone
// before it reaches the edge.
const STILL_SLOW: f32 = 0.6;
const STILL_GREY: f32 = 0.6;
const STILL_DECAY: f32 = 0.5;

// How far the gas and the flow have carried a particle laid `along` the way
// through this step's stretch since its moment in the step went by: the
// particles a step earlier were carried that far by the time this step's
// were laid, so without it every joint between two steps' stretches opened
// by the drift and a line laid in a wind came out dashed. Nothing for
// particles that don't ride the gas.
fn drifted(p: vec3<f32>, along: f32) -> vec3<f32> {
    var v = vec3<f32>(0.0);
    if (params.trace > 0.0) {
        v = textureSampleLevel(velocity_in, trilinear, p + 0.5, 0.0).xyz / f32(params.n);
    }
    if (params.flow.w > 0.0 || any(params.flow.xyz != vec3<f32>(0.0))) {
        v += flow_at(p);
    }
    return v * (1.0 - along) * params.dt;
}

// The steady flow the particles ride on top of the gas, at p in sides: a
// wind and slow curls drifting through it. Nothing but for the fibres.
fn flow_at(p: vec3<f32>) -> vec3<f32> {
    let drift = params.time * params.flow_shape.y;
    let curls = textureSampleLevel(curl_noise, repeat, p / (8.0 * params.flow_shape.x) + vec3<f32>(0.21, 0.07, 0.13) * drift, 0.0).xyz;
    return params.flow.xyz + curls * params.flow.w;
}

// A tracer's velocity over the step: the gas's at the step's midpoint, so
// in a curved flow it keeps to its circle instead of stepping off it along
// the tangent every step.
fn tracer(position: vec3<f32>, dt: f32, n: f32) -> vec3<f32> {
    let here = textureSampleLevel(velocity_in, trilinear, position + 0.5, 0.0).xyz / n;
    let mid = position + 0.5 * dt * here;
    return textureSampleLevel(velocity_in, trilinear, mid + 0.5, 0.0).xyz / n;
}

@compute @workgroup_size(256)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let i = gid.x;
    if (i >= params.particles) {
        return;
    }

    if (params.frame % params.lifetime == i % params.lifetime) {
        particles[i] = spawn(i);
        return;
    }

    var q = particles[i];
    if (q.energy <= 0.0) {
        return;
    }

    let n = f32(params.n);
    let dt = params.dt;

    // Take up the gas's motion at the particle's drag, or as a tracer
    // ride it exactly.
    var v: vec3<f32>;
    if (params.trace > 0.0) {
        v = tracer(q.position, dt, n);
    } else {
        let gas = textureSampleLevel(velocity_in, trilinear, q.position + 0.5, 0.0).xyz / n;
        v = mix(q.velocity, gas, 1.0 - exp(-params.particle_drag * dt));
    }

    // A spinning orb pumps gas in at its poles and flings it out round its
    // equator, which carries every ribbon into the equator's plane as one
    // sheet. Near the orb a particle keeps the gas's speed round and out
    // but not across the circles of latitude, so each band spirals out
    // along a cone of its own. The gas itself still flows as it must.
    if (params.latitude_hold > 0.0 && params.radius > 0.0) {
        let r = length(q.position);
        let axis = params.swirl_axis.xyz;
        let towards_pole = axis - q.position * (dot(axis, q.position) / max(r * r, 1e-12));
        let reach = 1.0 - smoothstep(0.6 * params.latitude_reach, params.latitude_reach, r * n);
        if (length(towards_pole) > 1e-3 && reach > 0.0) {
            let polar = normalize(towards_pole);
            v -= polar * dot(v, polar) * params.latitude_hold * reach;
        }
    }

    // A kick's wave shoves the gas it passes along its way, so the trail
    // surges as the wave runs down it. A tracer takes the gas's velocity
    // whole each step, so it only lights.
    if (params.shove > 0.0) {
        let speed = length(v);
        if (speed > 1e-5) {
            v += v / speed * (params.shove * wave(age_of(i)) * dt);
        }
    }

    // A band that isn't being hit stills the gas it threw: it slows, its
    // colour fades towards grey and it dies sooner, so the next hit lands
    // on a calmer picture.
    let thrower = jet_of(q.colour);
    let still = select(0.0, params.extras[thrower].x, thrower < params.count);
    var pace = 1.0;
    if (still > 0.0) {
        pace = 1.0 - STILL_SLOW * min(still, 1.0) * params.extras[thrower].z;
        let ab = unpack2x16float(q.colour) * exp(-STILL_GREY * still * dt);
        q.colour = with_jet(ab, thrower);
    }

    // The fine curls, drifting, finer than the grid can hold. Sampled where
    // the particle is, so neighbours get the same push and stay together.
    let drift = params.time * 0.4;
    let fine = textureSampleLevel(curl_noise, repeat, q.position / (8.0 * params.particle_scale) + vec3<f32>(0.13, 0.29, 0.07) * drift, 0.0).xyz;
    var position = q.position + (v * pace + fine * params.particle_turbulence) * dt;
    if (params.flow.w > 0.0 || any(params.flow.xyz != vec3<f32>(0.0))) {
        position += flow_at(q.position) * dt;
    }
    if (params.flow_shape.w > 0.5) {
        position = wrapped(position);
    }

    // Into the drain, where it has one: a particle the inflow brings to the
    // hole vanishes there instead of sliding round it.
    let heart = select(-params.swirl_axis.xyz * params.drain.z / n, vec3<f32>(0.0), params.radius > 0.0);
    if (params.drain.w > 0.0 && drained(position * n) > 0.3 && dot(v, heart - position) > 0.0) {
        q.energy = 0.0;
        q.position = vec3<f32>(0.0);
        q.velocity = vec3<f32>(0.0);
        particles[i] = q;
        return;
    }

    // Off the sphere's surface, never into it.
    let radius = params.radius / n;
    let r = length(position);
    if (radius > 0.0 && r < radius * 1.005) {
        let normal = position / max(r, 1e-6);
        position = normal * radius * 1.005;
        v -= normal * min(dot(v, normal), 0.0);
    }

    // Every particle dims at the same rate, faster in the fade, so a
    // sheet dims as one.
    // A volume that repeats takes none of the fade, or every trace would dim
    // where it crosses a face. Worked out apart so the other scenes' sum is
    // the one it always was, to the bit.
    var rate = params.particle_decay + params.fade_decay * faded(position * n);
    if (params.flow_shape.z < 1.0) {
        rate = params.particle_decay + params.fade_decay * params.flow_shape.z * faded(position * n);
    }
    rate += STILL_DECAY * still * select(0.0, params.extras[thrower].w, thrower < params.count);
    var energy = q.energy * exp(-rate * dt);

    // Gone once it's dim, leaves the cube, or anything isn't finite. A laid
    // line's particles weigh up to a few tens, see the sim's laying, and
    // energy only ever decays, so the bound is for what isn't a number.
    let sane = all(abs(position) <= vec3<f32>(0.5)) && all(abs(v) <= vec3<f32>(8.0)) && energy <= 64.0;
    if (!sane || energy < 0.003) {
        energy = 0.0;
        position = vec3<f32>(0.0);
        v = vec3<f32>(0.0);
    }

    q.position = position;
    q.velocity = v;
    q.energy = energy;
    particles[i] = q;
}
