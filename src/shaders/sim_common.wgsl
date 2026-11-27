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

    // xyz the origin in cells from the centre, w the energy, a flare over 1.
    origins: array<vec4<f32>, 12>,
    // xyz the unit direction, w the speed in cells a second.
    directions: array<vec4<f32>, 12>,
    // xy the colour as Oklab's a and b, z the flare, w the share of new
    // particles.
    colours: array<vec4<f32>, 12>,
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
    let swell = select(0.0, 0.6 * params.jet_depth, params.radius <= 0.0);
    let start = smoothstep(-1.5, swell, along);
    let end = 1.0 - smoothstep(0.4 * params.jet_depth, params.jet_depth, along);
    return exp(-across * across) * start * end;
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

// A particle's age in seconds, from its place in the ring.
fn age_of(i: u32) -> f32 {
    let steps = (params.frame % params.lifetime + params.lifetime - i % params.lifetime) % params.lifetime;
    return f32(steps) * params.dt;
}

// Three random numbers in 0..1 from a seed.
fn random3(seed: vec3<u32>) -> vec3<f32> {
    return vec3<f32>(pcg3(seed) >> vec3<u32>(8u)) / 16777216.0;
}

// Zero in each component that isn't finite or is beyond `limit`, so one
// bad value can't spread through the grid. A NaN fails the comparison.
fn tame(v: vec4<f32>, limit: f32) -> vec4<f32> {
    return select(vec4<f32>(0.0), v, abs(v) <= vec4<f32>(limit));
}
