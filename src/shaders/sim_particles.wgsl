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

// The chords across a jet's root that its particles leave from, each the
// edge of a sheet. More, a jet fills in towards a solid fan; fewer, a few
// bold sheets with dark gaps between them.
const SHEETS: u32 = 4u;
// How far a chord wanders off the root's centre, as a share of the jet's
// width. Up, the sheets cross less at the axis and the root's white core
// thins; down, every sheet runs through the core.
const CHORD_WANDER: f32 = 0.45;
// How thick a sheet leaves, as a share of the jet's width. Down, sheets are
// knife-thin and face-on they break into dots; up, they blur into slabs.
const SHEET_THICKNESS: f32 = 0.04;
// How much faster a chord's middle leaves than its ends. Up, each sheet
// bows forward into a tongue; zero, it leaves as a flat front.
const BOW: f32 = 0.35;

fn spawn(i: u32) -> Particle {
    var q: Particle;
    q.energy = 0.0;
    if (params.count == 0u) {
        return q;
    }

    let n = f32(params.n);

    // Where this particle stands in its frame's slice: the slice is laid
    // in order over the jets by their shares, and within a jet over its
    // chords, so neighbouring indices land next to each other.
    let slice = (params.particles + params.lifetime - 1u) / params.lifetime;
    let u = (f32(i / params.lifetime) + 0.5) / f32(slice);
    var e = params.count - 1u;
    var start = 0.0;
    for (var k = 0u; k < params.count; k++) {
        let share = params.colours[k].w;
        if (u < start + share) {
            e = k;
            break;
        }
        start += share;
    }
    let local = clamp((u - start) / max(params.colours[e].w, 1e-6), 0.0, 0.9999);
    let chord = floor(local * f32(SHEETS));
    let s = 2.0 * fract(local * f32(SHEETS)) - 1.0;

    let dir = params.directions[e].xyz;
    let side = select(vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(1.0, 0.0, 0.0), abs(dir.y) > 0.9);
    let t1 = normalize(cross(dir, side));
    let t2 = cross(dir, t1);

    // Each chord turns slowly and drifts off the centre on its own clock,
    // so the sheets it draws twist as they're carried out.
    let fe = f32(e);
    let angle = params.time * (0.35 + 0.07 * fe) + fe * 1.7 + chord * PI / f32(SHEETS)
        + 0.6 * sin(params.time * 0.5 + chord * 2.3 + fe);
    let along_chord = t1 * cos(angle) + t2 * sin(angle);
    let off_chord = t2 * cos(angle) - t1 * sin(angle);
    let wander = CHORD_WANDER * sin(params.time * 0.8 + chord * 1.9 + fe * 0.7);

    // The only randomness: where in the frame's slice of motion it starts,
    // so one frame's line joins the next instead of leaving rungs, and a
    // hair of thickness.
    let generation = params.frame / params.lifetime;
    let r = random3(vec3<u32>(i, generation, 0x9e37u));
    let width = params.jet_width / n;
    let speed = params.directions[e].w / n * (1.0 - BOW * s * s);
    let across = along_chord * s * width + off_chord * (wander + SHEET_THICKNESS * (r.y - 0.5)) * width;
    var position = params.origins[e].xyz / n + across + dir * (speed * params.dt * r.x);
    let radius = params.radius / n;
    if (radius > 0.0) {
        position = normalize(position) * max(length(position), radius * 1.01);
    }

    // Straight out along the axis: the gas alone bends and opens the jet.
    // The chord's ends are dimmer, so a sheet's edge fades instead of
    // stopping.
    q.position = position;
    q.velocity = dir * speed;
    q.energy = params.origins[e].w * (1.0 - 0.6 * s * s);
    q.colour = pack2x16float(params.colours[e].xy);
    return q;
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

    // The fine curls, drifting, finer than the grid can hold. Sampled where
    // the particle is, so neighbours get the same push and stay together.
    let drift = params.time * 0.4;
    let fine = textureSampleLevel(curl_noise, repeat, q.position / (8.0 * params.particle_scale) + vec3<f32>(0.13, 0.29, 0.07) * drift, 0.0).xyz;
    var position = q.position + (v + fine * params.particle_turbulence) * dt;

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
    let rate = params.particle_decay + params.fade_decay * faded(position * n);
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
