// The motes, flown in the particles' pass from a buffer of their own: dust
// drifting into a scene's hole. Each is born at the edge, over a sphere or
// round a disc across the swirl's axis, rides the gas loosely and falls
// slowly towards the drain, and the hole takes it. Then it's born again, so
// the dust never runs out and never piles up.
//
// Positions are in sides of the cube from its centre and velocities in
// sides a second, as the particles' are.

struct Particle {
    position: vec3<f32>,
    energy: f32,
    velocity: vec3<f32>,
    // Oklab's a and b, as two halves.
    colour: u32,
}

@group(0) @binding(1) var velocity_in: texture_3d<f32>;
@group(0) @binding(2) var trilinear: sampler;
@group(0) @binding(3) var<storage, read_write> motes: array<Particle>;

// How fast a mote takes up the gas's speed, a rate a second. Up, the dust
// streams with the gas; down, it drifts across it on its own fall.
const MOTE_GRIP: f32 = 1.5;
// How much faster a mote falls at a drain's mouth than at the rim.
const MOTE_SINK: f32 = 12.0;
// How fast a new mote fades in, a rate a second, so the dust never pops
// into being at the edge.
const MOTE_BIRTH: f32 = 1.2;

fn born(i: u32) -> Particle {
    var q: Particle;
    let r = random3(vec3<u32>(i, params.frame, 0x6d07u));
    let axis = params.swirl_axis.xyz;
    let side = select(vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(1.0, 0.0, 0.0), abs(axis.y) > 0.9);
    let t1 = normalize(cross(axis, side));
    let t2 = cross(axis, t1);

    var position: vec3<f32>;
    if (params.motes.w > 0.5) {
        // Round the disc's rim, a little above and below it.
        let angle = 6.2831853 * r.x;
        let radius = params.motes.z * (0.75 + 0.25 * r.y);
        position = (t1 * cos(angle) + t2 * sin(angle)) * radius + axis * (r.z - 0.5) * 0.12;
    } else {
        // Anywhere over a sphere.
        let z = 2.0 * r.x - 1.0;
        let ring = sqrt(max(1.0 - z * z, 0.0));
        let angle = 6.2831853 * r.y;
        position = (t1 * (ring * cos(angle)) + t2 * (ring * sin(angle)) + axis * z) * params.motes.z * (0.8 + 0.2 * r.z);
    }

    q.position = position;
    q.velocity = vec3<f32>(0.0);
    // Starts all but dark and grows to its own brightness.
    q.energy = 1e-3;
    q.colour = 0u;
    return q;
}

@compute @workgroup_size(256)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let i = gid.x;
    if (i >= arrayLength(&motes)) {
        return;
    }

    var q = motes[i];
    if (q.energy == 0.0) {
        motes[i] = born(i);
        return;
    }

    let n = f32(params.n);
    let dt = params.dt;

    // The fall: towards the sphere's centre, or the drain's heart.
    let heart = select(-params.swirl_axis.xyz * params.drain.z / n, vec3<f32>(0.0), params.radius > 0.0);
    let towards = heart - q.position;
    var fall = towards / max(length(towards), 1e-4) * params.motes.y;
    // In a drain with no sphere the fall quickens at the mouth, so debris
    // spirals down it instead of circling the mouth: seen from above, the
    // circling motes summed into one hard white ring.
    if (params.radius <= 0.0) {
        fall *= 1.0 + MOTE_SINK * drained(q.position * n);
    }

    let gas = textureSampleLevel(velocity_in, trilinear, q.position + 0.5, 0.0).xyz / n;
    let v = mix(q.velocity, gas, 1.0 - exp(-MOTE_GRIP * dt));
    let position = q.position + (v + fall) * dt;

    // Fading in, then holding at its own brightness.
    let own = 0.4 + 0.6 * random3(vec3<u32>(i, 7u, 0x11u)).x;
    var energy = min(q.energy + MOTE_BIRTH * own * dt, own);

    // Swallowed by the hole, or lost off the cube.
    let gone = drained(position * n) > 0.5 || (params.radius > 0.0 && length(position) < params.radius / n * 1.05);
    let sane = all(abs(position) <= vec3<f32>(0.49)) && all(abs(v) <= vec3<f32>(8.0));
    if (gone || !sane) {
        energy = 0.0;
    }

    q.position = position;
    q.velocity = v + fall;
    q.energy = energy;
    motes[i] = q;
}
