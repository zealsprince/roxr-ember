// Prepended to every sim pass. It declares only binding 0; each pass binds its own from 1.

struct Params {
    n: u32,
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
    fade_power: f32,
    skin: f32,

    jet_reach: f32,
    swirl_height: f32,
    orb_grip: f32,
    orb_shell: f32,
    orb_peel: f32,
    trace: f32,
    latitude_hold: f32,
    latitude_reach: f32,
    ring: f32,
    shove: f32,
    spark_start: u32,
    spark_count: u32,

    waves: array<vec4<f32>, 2>,

    drain: vec4<f32>,
    motes: vec4<f32>,

    poke: vec4<f32>,
    sight: vec4<f32>,
    hand: vec4<f32>,
    stir: vec4<f32>,
    touch: vec4<f32>,
    seed: vec4<f32>,
    flow: vec4<f32>,
    flow_shape: vec4<f32>,

    origins: array<vec4<f32>, 64>,
    directions: array<vec4<f32>, 64>,
    colours: array<vec4<f32>, 64>,
    shapes: array<vec4<f32>, 64>,
    trails: array<vec4<f32>, 64>,
    sides: array<vec4<f32>, 64>,
    bends: array<vec4<f32>, 64>,
    extras: array<vec4<f32>, 64>,
    blasts: array<vec4<f32>, 12>,
    blast_fire: array<vec4<f32>, 12>,
    tempo: vec4<f32>,
    clock: vec4<f32>,
    burst: vec4<f32>,
    spark_shape: vec4<f32>,
    bolt: vec4<f32>,
}

@group(0) @binding(0) var<uniform> params: Params;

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

// Whether a jet is a round puff of smoke with a ragged edge, as Ink's are, and not a nozzle.
fn puffs() -> bool {
    return params.seed.x < 0.5 && params.seed.y > 0.0;
}

fn jet(e: u32, p: vec3<f32>) -> f32 {
    let d = p - params.origins[e].xyz;
    let dir = params.directions[e].xyz;
    if (puffs()) {
        let r = length(d - dir * (0.5 * params.jet_depth)) / params.jet_width;
        return exp(-r * r);
    }

    let along = dot(d, dir);
    if (along < -1.5 || along > params.jet_depth) {
        return 0.0;
    }

    let across = length(d - dir * along) / params.jet_width;
    if (params.jet_reach > 0.0 && across > params.jet_reach) {
        return 0.0;
    }

    let row = params.seed.x > 0.5 && params.seed.x < 1.5;
    let swell = select(0.0, select(0.6, 0.08, row) * params.jet_depth, params.radius <= 0.0);
    let start = smoothstep(-1.5, swell, along);
    let end = 1.0 - smoothstep(select(0.4, 0.7, row) * params.jet_depth, params.jet_depth, along);
    return exp(-across * across) * start * end;
}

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

const WAVE_WIDTH: f32 = 0.12;

fn with_jet(ab: vec2<f32>, e: u32) -> u32 {
    let bits = pack2x16float(ab) & 0xfff8fff8u;
    return bits | (e & 7u) | ((e >> 3u) & 7u) << 16u;
}

fn jet_of(colour: u32) -> u32 {
    return (colour & 7u) | ((colour >> 16u) & 7u) << 3u;
}

fn age_of(i: u32) -> f32 {
    let steps = (params.frame % params.lifetime + params.lifetime - i % params.lifetime) % params.lifetime;
    return f32(steps) / 60.0;
}

fn random3(seed: vec3<u32>) -> vec3<f32> {
    return vec3<f32>(pcg3(seed) >> vec3<u32>(8u)) / 16777216.0;
}

fn wrapped(p: vec3<f32>) -> vec3<f32> {
    return fract(p + 0.5) - 0.5;
}

// Zero what isn't finite or is beyond `limit`, so one bad value can't spread. A NaN fails the comparison.
fn tame(v: vec4<f32>, limit: f32) -> vec4<f32> {
    return select(vec4<f32>(0.0), v, abs(v) <= vec4<f32>(limit));
}
