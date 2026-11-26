// The particles, the step's last pass. Each frame a slice of the buffer
// respawns at the jets' roots, one particle in every `lifetime`, so each
// particle lives at most that many steps and the buffer is reused in a
// ring with no counters. A respawning particle picks a jet by the jets'
// shares, so loud jets fill in and quiet ones keep a few hairs, and takes
// that jet's colour and energy then. The rest ride the gas: they take up
// its velocity at their drag, finer curl noise frays them into hairs, they
// dim as they go and die past the fade or on leaving the cube.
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

const TAU: f32 = 6.283185;

// The arms a jet's particles leave along. More, finer ribbons; fewer, a
// few bold ones.
const ARMS: u32 = 5u;
// The share of particles on the arms, the rest filling the root. Up, the
// jets are all ribbons with dark gaps; down, solid beams.
const ARM_SHARE: f32 = 0.85;

fn spawn(i: u32) -> Particle {
    var q: Particle;
    q.energy = 0.0;
    if (params.count == 0u) {
        return q;
    }

    let n = f32(params.n);
    let generation = params.frame / params.lifetime;
    let a = random3(vec3<u32>(i, generation, 0x9e37u));
    let b = random3(vec3<u32>(i, generation, 0x51edu));
    let c = random3(vec3<u32>(i, generation, 0x2b79u));

    // The jet, by the shares, which sum to one.
    var e = params.count - 1u;
    var sum = 0.0;
    for (var k = 0u; k < params.count; k++) {
        sum += params.colours[k].w;
        if (a.x < sum) {
            e = k;
            break;
        }
    }

    let dir = params.directions[e].xyz;
    let side = select(vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(1.0, 0.0, 0.0), abs(dir.y) > 0.9);
    let t1 = normalize(cross(dir, side));
    let t2 = cross(dir, t1);
    // Most leave along a few thin arms across the root that turn slowly,
    // like dye from a few points: each arm's particles stay together and
    // the gas stretches them into ribbons and folds them. The rest fill the
    // disc, so the jet's body isn't hollow.
    let arm = floor(c.x * f32(ARMS));
    let turning = params.time * (0.7 + 0.13 * f32(e)) + f32(e) * 1.7;
    let on_arm = c.y < ARM_SHARE;
    let angle = select(a.y * TAU, (arm + 0.04 * (a.y - 0.5)) * TAU / f32(ARMS) + turning, on_arm);
    let out = t1 * cos(angle) + t2 * sin(angle);
    let across = sqrt(a.z) * 1.2 * params.jet_width / n;
    var position = params.origins[e].xyz / n + out * across + dir * (b.x * 0.5 * params.jet_depth / n);
    let radius = params.radius / n;
    if (radius > 0.0) {
        position = normalize(position) * max(length(position), radius * 1.01);
    }

    // Faster along the axis than at the edge, and straight out along it:
    // the gas alone bends and opens the jet, or every particle would draw
    // its own straight ray.
    let speed = params.directions[e].w / n * (0.6 + 0.6 * b.y) * (1.0 - 0.3 * a.z);
    q.position = position;
    q.velocity = dir * speed;
    q.energy = params.origins[e].w * (0.5 + 0.5 * b.z);
    q.colour = pack2x16float(params.colours[e].xy);
    return q;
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

    // Take up the gas's motion.
    let gas = textureSampleLevel(velocity_in, trilinear, q.position + 0.5, 0.0).xyz / n;
    var v = mix(q.velocity, gas, 1.0 - exp(-params.particle_drag * dt));

    // The fine curls, drifting, finer than the grid can hold.
    let drift = params.time * 0.4;
    let fine = textureSampleLevel(curl_noise, repeat, q.position / (8.0 * params.particle_scale) + vec3<f32>(0.13, 0.29, 0.07) * drift, 0.0).xyz;
    var position = q.position + (v + fine * params.particle_turbulence) * dt;

    // Off the sphere's surface, never into it.
    let radius = params.radius / n;
    let r = length(position);
    if (radius > 0.0 && r < radius * 1.005) {
        let normal = position / max(r, 1e-6);
        position = normal * radius * 1.005;
        v -= normal * min(dot(v, normal), 0.0);
    }

    // Each particle dims at its own rate, and faster in the fade.
    let rate = params.particle_decay * (0.5 + random3(vec3<u32>(i, 7u, 3u)).x)
        + params.fade_decay * faded(position * n);
    var energy = q.energy * exp(-rate * dt);

    // Gone once it's dim, leaves the cube, or anything isn't finite.
    let sane = all(abs(position) <= vec3<f32>(0.5)) && all(abs(v) <= vec3<f32>(8.0)) && energy <= 8.0;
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
