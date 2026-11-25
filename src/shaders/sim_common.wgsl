// Shared by every simulation pass and prepended to each one's source: the
// step's parameters, the grid's geometry, the emitters' spots and the curl.
// Declares only the uniform at binding 0. Each pass declares its own
// textures from binding 1 on.
//
// Distances are in cells and velocities in cells per second, with the
// cube's centre, which is the sphere's centre, at the grid's middle.

struct Params {
    n: u32,
    radius: f32,
    dt: f32,
    time: f32,

    seep: f32,
    spot: f32,
    shell: f32,
    seep_speed: f32,

    burst_speed: f32,
    seep_fuel: f32,
    seep_heat: f32,
    seep_smoke: f32,

    burst_fuel: f32,
    burst_heat: f32,
    expansion: f32,
    ignition: f32,

    burn_rate: f32,
    heat_per_fuel: f32,
    smoke_per_fuel: f32,
    cooling: f32,

    density_decay: f32,
    fuel_decay: f32,
    wall: f32,
    wall_decay: f32,

    buoyancy: f32,
    weight: f32,
    swirl_speed: f32,
    swirl_radius: f32,

    swirl_grip: f32,
    confinement: f32,
    velocity_decay: f32,
    max_speed: f32,

    max_density: f32,
    max_temperature: f32,
    count: u32,
    turbulence: f32,

    turbulence_scale: f32,
    turbulence_rate: f32,
    smoke_turbulence: f32,
    fingers: f32,

    finger_cover: f32,
    updraft: f32,
    updraft_from: f32,
    rise_thinning: f32,

    burst_spot: f32,
    burst_shell: f32,
    _pad0: f32,
    _pad1: f32,

    // xyz the unit direction from the sphere's centre, w the burst 0..1.
    emitters: array<vec4<f32>, 8>,
}

@group(0) @binding(0) var<uniform> params: Params;

// A cell's centre relative to the sphere's centre.
fn centre(id: vec3<i32>) -> vec3<f32> {
    return vec3<f32>(id) + 0.5 - 0.5 * f32(params.n);
}

fn solid(id: vec3<i32>) -> bool {
    return length(centre(id)) < params.radius;
}

fn outside(id: vec3<i32>) -> bool {
    return any(id < vec3<i32>(0)) || any(id >= vec3<i32>(i32(params.n)));
}

// Past the top or bottom face. Pressure there mirrors the cell inside,
// since a fixed zero would let the swirl's low core suck air in along the
// axis from both ends.
fn capped(id: vec3<i32>) -> bool {
    return id.y < 0 || id.y >= i32(params.n);
}

fn clamped(id: vec3<i32>) -> vec3<i32> {
    return clamp(id, vec3<i32>(0), vec3<i32>(i32(params.n) - 1));
}

// How deep into the shell above the surface the seep (x) and a burst (y)
// inject at a distance r from the centre: 1 at the surface, easing to 0 at
// each one's depth.
fn shell(r: f32) -> vec2<f32> {
    let above = r - params.radius;
    return 1.0 - smoothstep(vec2<f32>(0.0), vec2<f32>(params.shell, params.burst_shell), vec2<f32>(above));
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

fn lattice(cell: vec3<i32>) -> f32 {
    return f32(pcg3(bitcast<vec3<u32>>(cell)).x >> 8u) / 16777216.0;
}

// Value noise in 0..1, with a quintic fade so its gradient is smooth.
fn noise(p: vec3<f32>) -> f32 {
    let cell = vec3<i32>(floor(p));
    let f = fract(p);
    let u = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);

    let a = mix(lattice(cell), lattice(cell + vec3<i32>(1, 0, 0)), u.x);
    let b = mix(lattice(cell + vec3<i32>(0, 1, 0)), lattice(cell + vec3<i32>(1, 1, 0)), u.x);
    let c = mix(lattice(cell + vec3<i32>(0, 0, 1)), lattice(cell + vec3<i32>(1, 0, 1)), u.x);
    let d = mix(lattice(cell + vec3<i32>(0, 1, 1)), lattice(cell + vec3<i32>(1, 1, 1)), u.x);
    return mix(mix(a, b, u.y), mix(c, d, u.y), u.z);
}

// How much of the seep and how much of the bursts reach the point on the
// sphere in direction `dir`, each 0..1. A burst fires through a mask of
// noise over its spot, so it leaves as separate tongues instead of one
// smooth blob. The mask drifts, so no two bursts break the same way.
fn spots(dir: vec3<f32>) -> vec2<f32> {
    var seep = 0.0;
    var burst = 0.0;
    let edge = 1.0 - params.finger_cover;
    for (var i = 0u; i < params.count; i++) {
        let emitter = params.emitters[i];
        let facing = dot(dir, emitter.xyz) - 1.0;
        seep += exp(facing * params.spot);

        let at = dir * params.fingers + vec3<f32>(f32(i) * 17.31, params.time * 1.7, f32(i) * 5.7);
        let mask = smoothstep(edge - 0.06, edge + 0.06, noise(at));
        burst += exp(facing * params.burst_spot) * emitter.w * mask;
    }

    return min(vec2<f32>(seep * params.seep, burst), vec2<f32>(1.0));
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

// Zero in each component that isn't finite or is beyond `limit`, so one
// bad value can't spread through the grid. A NaN fails the comparison.
fn tame(v: vec4<f32>, limit: f32) -> vec4<f32> {
    return select(vec4<f32>(0.0), v, abs(v) <= vec4<f32>(limit));
}
