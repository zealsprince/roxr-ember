// Shared by every simulation pass and prepended to each one's source: the
// step's parameters, the grid's geometry, the jets' shape and the curl.
// Declares only the uniform at binding 0. Each pass declares its own
// textures from binding 1 on.
//
// Distances are in cells and velocities in cells per second, with the
// cube's centre, which is the sphere's centre, at the grid's middle.

struct Params {
    n: u32,
    // The sphere's radius in cells, 0 for a mode without one.
    radius: f32,
    dt: f32,
    time: f32,

    count: u32,
    frame: u32,
    jet_width: f32,
    jet_depth: f32,

    jet_heat: f32,
    jet_smoke: f32,
    expansion: f32,
    cooling: f32,

    density_decay: f32,
    fade_from: f32,
    fade_to: f32,
    fade_decay: f32,

    confinement: f32,
    turbulence: f32,
    turbulence_scale: f32,
    turbulence_rate: f32,

    swirl_speed: f32,
    swirl_radius: f32,
    swirl_grip: f32,
    velocity_decay: f32,

    swirl_axis: vec4<f32>,

    max_speed: f32,
    max_density: f32,
    max_heat: f32,
    calm_root: f32,

    particle_drag: f32,
    particle_turbulence: f32,
    particle_scale: f32,
    particle_decay: f32,

    lifetime: u32,
    particles: u32,
    // The fade's norm: 2 a sphere, higher a box with rounded corners.
    fade_power: f32,
    // How hard the sphere's cold skin kills gas spreading over it: 1 for
    // the dark sphere, 0 for the orb the ribbons hug.
    skin: f32,

    // How far across a jet reaches in its widths, 0 for no limit; how far
    // along the axis the swirl reaches in cells, 0 for the whole cube; the
    // orb's grip, a rate a second; how far it reaches off the skin, in
    // cells; and how fast its flow carries gas out, a rate a second on the
    // height above the skin. The grip is 0 but for the orb.
    jet_reach: f32,
    swirl_height: f32,
    orb_grip: f32,
    orb_shell: f32,
    orb_peel: f32,
    // 1 when the particles ride the gas as tracers, 0 when they take up
    // its speed at their drag.
    trace: f32,
    // How much of the particles' motion across the circles of latitude
    // round the orb is taken out, 0..1, and how far out from the orb's
    // centre that reaches, in cells. 0 but for the orb.
    latitude_hold: f32,
    latitude_reach: f32,
    // How fast a kick throws the gas round the orb's equator straight out,
    // in cells a second, 0 with no kick and but for the orb.
    ring: f32,
    // How hard the kicks' waves shove the particles they pass, in sides a
    // second squared at full strength.
    shove: f32,
    // The sparks that start again this step: from spark_start round the
    // buffer, spark_count of them.
    spark_start: u32,
    spark_count: u32,

    // The kicks travelling down the trails, two to a vector: x and z how far
    // along the gas's age each has reached in seconds, y and w how strong.
    waves: array<vec4<f32>, 2>,

    // The drain: x how fast it draws the gas in, as convergence a second at
    // its heart; y how far it reaches, in cells, off the sphere's skin or
    // round its centre; z how far below the centre along the swirl's axis
    // its centre sits, in cells, with no sphere; w 1 when what reaches it
    // vanishes. All 0 but for the scenes with a hole.
    drain: vec4<f32>,
    // The motes: x 1 when they fly; y how fast they fall towards the drain,
    // in sides a second; z the radius they're born at, in sides; w 1 when
    // they're born round a disc across the swirl's axis, 0 over a sphere.
    motes: vec4<f32>,

    // The pointer's hand in the gas. poke: xyz the point under the pointer
    // on the scene's focus plane, in cells, w how far round the line of
    // sight through it the hand reaches, in cells. sight: xyz that line's
    // unit direction, w how far along it either way the hand reaches, in
    // cells. hand: x how hard a click bursts the gas apart, as divergence a
    // second; y how fast the eddy under a hovering pointer turns, in cells a
    // second. stir: xyz the velocity a held drag stirs the gas towards, in
    // cells a second, w how fast the gas takes it up, a rate a second.
    // touch: xy the colour of the band nearest the pointer as Oklab's a and
    // b, z a click's puff of glow, 0..1, w how many of this step's new
    // sparks leave from the poke. All 0 with no pointer.
    poke: vec4<f32>,
    sight: vec4<f32>,
    hand: vec4<f32>,
    stir: vec4<f32>,
    touch: vec4<f32>,
    // How the jets seed: x 0 for the chords across a root; 1 for the row's
    // sources, each a flat patch on the floor giving off matter upward, with
    // y the floor and z and w a patch's half width and half depth, in
    // cells; 2 for lines
    // laid along each jet's step, with y a line's thickness in cells, z how
    // much thicker its band at full makes it, as a share, and w how far the
    // lines wander, as a share of the gap between two.
    seed: vec4<f32>,
    // A flow the particles ride on top of the gas: xyz a steady wind in
    // sides a second, w how hard slow curls stir it, in sides a second.
    flow: vec4<f32>,
    // x how wide a curl of that flow is, in sides, y how fast its curls
    // drift, in curls a second; z how much of the fade towards the faces
    // the particles take, 0..1; w 1 when the volume repeats across its
    // faces.
    flow_shape: vec4<f32>,

    // xyz the origin in cells from the centre, w the energy, a flare over 1.
    origins: array<vec4<f32>, 64>,
    // xyz the unit direction, w the speed in cells a second.
    directions: array<vec4<f32>, 64>,
    // xy the colour as Oklab's a and b, z the flare, w the share of new
    // particles.
    colours: array<vec4<f32>, 64>,
    // How each jet's seeding moves: x the note in its slice, -1..1, eased; y
    // a gust, 0..1, that a rise in its band or a flare kicks and that
    // decays; z its own clock in radians, running faster the louder it is;
    // w for lines how much a particle weighs for the line it has to cover,
    // in sides a second.
    shapes: array<vec4<f32>, 64>,
    // What lines seed from: xyz where the jet was a step ago, in cells, w
    // how many lines it lays side by side.
    trails: array<vec4<f32>, 64>,
    // For lines: xyz the unit line the jet's lines lie side by side along, w
    // how far either side of the middle the outer ones lie, in cells.
    sides: array<vec4<f32>, 64>,
    // For lines: xyz the side line as it lay a step ago, so lines side by
    // side turn a corner without a gap; 0 for the same as now.
    bends: array<vec4<f32>, 64>,
    // y how bright each jet's gas leaves against its energy; x, z and w
    // unused.
    extras: array<vec4<f32>, 64>,
    // The blasts: xyz each one's centre in cells, w how hard its shell pushes
    // now, as divergence a second; and its fireball: x its radius in cells, y
    // how hot it burns, zw its colour as Oklab's a and b.
    blasts: array<vec4<f32>, 12>,
    blast_fire: array<vec4<f32>, 12>,
    // x unused; y 0 while music plays, a half once it has stopped, when a
    // slot the thinning stream leaves empty keeps the particle flying in it,
    // and 1 once nothing is thrown at all, when every slot does; z how many
    // blasts there are.
    tempo: vec4<f32>,
    // The music's clock: x 1 when the ring moved on this step, so a slot of
    // particles is born, 0 when it held; y the music's seconds since it
    // last moved, which this step's newborn particles cover; z 1 for a
    // scene whose matter keeps the heat it was born with, which the draw
    // lights, so it leaves at a weight of its own.
    clock: vec4<f32>,
}

@group(0) @binding(0) var<uniform> params: Params;

// A cell's centre relative to the cube's centre.
fn centre(id: vec3<i32>) -> vec3<f32> {
    return vec3<f32>(id) + 0.5 - 0.5 * f32(params.n);
}

fn solid(id: vec3<i32>) -> bool {
    return length(centre(id)) < params.radius;
}

fn outside(id: vec3<i32>) -> bool {
    return any(id < vec3<i32>(0)) || any(id >= vec3<i32>(i32(params.n)));
}

fn clamped(id: vec3<i32>) -> vec3<i32> {
    return clamp(id, vec3<i32>(0), vec3<i32>(i32(params.n) - 1));
}

// How much jet `e` covers the point p, 0..1: full along its axis at the
// root, falling off across its width and out to its depth. It starts a
// cell and a half behind the origin, so the root sits on the sphere with no
// gap. With no sphere to hide where it starts, it swells in over most of
// its depth instead, so the root isn't a hard-edged lump of glow.
fn jet(e: u32, p: vec3<f32>) -> f32 {
    let d = p - params.origins[e].xyz;
    let dir = params.directions[e].xyz;
    let along = dot(d, dir);
    if (along < -1.5 || along > params.jet_depth) {
        return 0.0;
    }

    let across = length(d - dir * along) / params.jet_width;
    if (params.jet_reach > 0.0 && across > params.jet_reach) {
        return 0.0;
    }
    // A row's source holds its column at full from just over the floor to
    // most of its depth, so the column stands as a wall before the gas takes
    // it; swelling in over most of the depth and fading from under half of
    // it, the hold never reached full and the columns broke up a tenth of
    // the way up the picture.
    let row = params.seed.x > 0.5 && params.seed.x < 1.5;
    let swell = select(0.0, select(0.6, 0.08, row) * params.jet_depth, params.radius <= 0.0);
    let start = smoothstep(-1.5, swell, along);
    let end = 1.0 - smoothstep(select(0.4, 0.7, row) * params.jet_depth, params.jet_depth, along);
    return exp(-across * across) * start * end;
}

// The pointer's hand at p, 0..1: full on the line of sight through the
// point under the pointer at the focus plane, falling off round that line
// and along it.
fn hand_at(p: vec3<f32>) -> f32 {
    if (params.poke.w <= 0.0) {
        return 0.0;
    }

    let q = p - params.poke.xyz;
    let along = dot(q, params.sight.xyz);
    let off = length(q - params.sight.xyz * along) / params.poke.w;
    let deep = along / max(params.sight.w, 1.0);
    return exp(-off * off - deep * deep);
}

// How much of the drain's pull lands at p, 0..1: a shell over the sphere's
// skin, or with no sphere a ball below the centre on the swirl's axis.
fn drained(p: vec3<f32>) -> f32 {
    if (params.drain.x <= 0.0) {
        return 0.0;
    }
    if (params.radius > 0.0) {
        return 1.0 - smoothstep(0.0, params.drain.y, length(p) - params.radius);
    }
    let heart = -params.swirl_axis.xyz * params.drain.z;
    return 1.0 - smoothstep(0.4 * params.drain.y, params.drain.y, distance(p, heart));
}

// How far into the fade towards the faces p is, 0..1, by the mode's norm.
fn faded(p: vec3<f32>) -> f32 {
    var d = length(p);
    if (params.fade_power > 2.0) {
        let half = 0.5 * f32(params.n);
        let a = abs(p) / half;
        let k = params.fade_power;
        d = half * pow(pow(a.x, k) + pow(a.y, k) + pow(a.z, k), 1.0 / k);
    }
    return smoothstep(params.fade_from, params.fade_to, d);
}

// The velocity's curl at a cell, by central differences, with the grid's
// edge cells standing in for the cells beyond it.
fn curl(velocity: texture_3d<f32>, id: vec3<i32>) -> vec3<f32> {
    let x = vec3<i32>(1, 0, 0);
    let y = vec3<i32>(0, 1, 0);
    let z = vec3<i32>(0, 0, 1);

    let left = textureLoad(velocity, clamped(id - x), 0).xyz;
    let right = textureLoad(velocity, clamped(id + x), 0).xyz;
    let down = textureLoad(velocity, clamped(id - y), 0).xyz;
    let up = textureLoad(velocity, clamped(id + y), 0).xyz;
    let back = textureLoad(velocity, clamped(id - z), 0).xyz;
    let front = textureLoad(velocity, clamped(id + z), 0).xyz;

    return 0.5 * vec3<f32>(
        (up.z - down.z) - (front.y - back.y),
        (front.x - back.x) - (right.z - left.z),
        (right.y - left.y) - (up.x - down.x),
    );
}

fn pcg3(seed: vec3<u32>) -> vec3<u32> {
    var v = seed * 1664525u + 1013904223u;
    v.x += v.y * v.z;
    v.y += v.z * v.x;
    v.z += v.x * v.y;
    v ^= v >> vec3<u32>(16u);
    v.x += v.y * v.z;
    v.y += v.z * v.x;
    v.z += v.x * v.y;
    return v;
}

// How strongly the kicks' waves stand at a particle `age` seconds old: each
// is a band of gas ages the wave has reached, so it travels down a trail
// from the root to the old gas at the end.
fn wave(age: f32) -> f32 {
    var sum = 0.0;
    for (var i = 0u; i < 2u; i++) {
        let w = params.waves[i];
        let a = (age - w.x) / WAVE_WIDTH;
        let b = (age - w.z) / WAVE_WIDTH;
        sum += w.y * exp(-a * a) + w.w * exp(-b * b);
    }
    return sum;
}

// How wide a wave's band of gas is, in seconds of its age. Up, a kick lights
// a long stretch of each trail at once; down, a thin ring runs down it.
const WAVE_WIDTH: f32 = 0.12;

// A particle's colour carries the jet that threw it in the three lowest
// bits of each half: Oklab's a and b as halves lose under a percent of
// their value, and the jet, 0 to 63, costs no field of its own.
fn with_jet(ab: vec2<f32>, e: u32) -> u32 {
    let bits = pack2x16float(ab) & 0xfff8fff8u;
    return bits | (e & 7u) | ((e >> 3u) & 7u) << 16u;
}

fn jet_of(colour: u32) -> u32 {
    return (colour & 7u) | ((colour >> 16u) & 7u) << 3u;
}

// A particle's age in seconds of the music's clock, from its place in the
// ring, which moves a step for each sixtieth of a second of it.
fn age_of(i: u32) -> f32 {
    let steps = (params.frame % params.lifetime + params.lifetime - i % params.lifetime) % params.lifetime;
    return f32(steps) / 60.0;
}

// Three random numbers in 0..1 from a seed.
fn random3(seed: vec3<u32>) -> vec3<f32> {
    return vec3<f32>(pcg3(seed) >> vec3<u32>(8u)) / 16777216.0;
}

// `p` in sides brought back into the volume, where it repeats across its
// faces.
fn wrapped(p: vec3<f32>) -> vec3<f32> {
    return fract(p + 0.5) - 0.5;
}

// Zero in each component that isn't finite or is beyond `limit`, so one
// bad value can't spread through the grid. A NaN fails the comparison.
fn tame(v: vec4<f32>, limit: f32) -> vec4<f32> {
    return select(vec4<f32>(0.0), v, abs(v) <= vec4<f32>(limit));
}
