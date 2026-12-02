struct Particle {
    position: vec3<f32>,
    energy: f32,
    velocity: vec3<f32>,
    colour: u32,
}

@group(0) @binding(1) var velocity_in: texture_3d<f32>;
@group(0) @binding(2) var trilinear: sampler;
@group(0) @binding(3) var<storage, read_write> motes: array<Particle>;

const MOTE_GRIP: f32 = 1.5;

const MOTE_SINK: f32 = 12.0;

const MOTE_BIRTH: f32 = 1.2;

fn born(i: u32) -> Particle {
    var q: Particle;
    let r = random3(vec3<u32>(i, params.frame, 0x6d07u));
    let axis = params.swirl_axis.xyz;
    let side = select(vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(1.0, 0.0, 0.0), abs(axis.y) > 0.9);
    let t1 = normalize(cross(axis, side));
    let t2 = cross(axis, t1);

    var position: vec3<f32>;
    if (params.motes.w > 1.5) {
        // Snow through a space that wraps, with no middle to gather round.
        position = (random3(vec3<u32>(i, params.frame, 0x5a0du)) - 0.5) * 0.98;
    } else if (params.motes.w > 0.5) {
        let angle = 6.2831853 * r.x;
        let radius = params.motes.z * (0.75 + 0.25 * r.y);
        position = (t1 * cos(angle) + t2 * sin(angle)) * radius + axis * (r.z - 0.5) * 0.12;
    } else {
        let z = 2.0 * r.x - 1.0;
        let ring = sqrt(max(1.0 - z * z, 0.0));
        let angle = 6.2831853 * r.y;
        position = (t1 * (ring * cos(angle)) + t2 * (ring * sin(angle)) + axis * z) * params.motes.z * (0.8 + 0.2 * r.z);
    }

    q.position = position;
    q.velocity = vec3<f32>(0.0);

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

    let heart = select(-params.swirl_axis.xyz * params.drain.z / n, vec3<f32>(0.0), params.radius > 0.0);
    let towards = heart - q.position;
    var fall = towards / max(length(towards), 1e-4) * params.motes.y;
    if (params.motes.w > 1.5) {
        fall = vec3<f32>(0.0, -params.motes.y, 0.0);
    }

    if (params.radius <= 0.0) {
        fall *= 1.0 + MOTE_SINK * drained(q.position * n);
    }

    let gas = textureSampleLevel(velocity_in, trilinear, q.position + 0.5, 0.0).xyz / n;
    let v = mix(q.velocity, gas, 1.0 - exp(-MOTE_GRIP * dt));
    var position = q.position + (v + fall) * dt;
    if (params.motes.w > 1.5) {
        position = wrapped(position);
    }

    let own = 0.4 + 0.6 * random3(vec3<u32>(i, 7u, 0x11u)).x;
    var energy = min(q.energy + MOTE_BIRTH * own * dt, own);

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
