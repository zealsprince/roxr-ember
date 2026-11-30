struct Particle {
    position: vec3<f32>,
    energy: f32,
    velocity: vec3<f32>,
    colour: u32,
}

@group(0) @binding(1) var velocity_in: texture_3d<f32>;
@group(0) @binding(2) var trilinear: sampler;
@group(0) @binding(3) var<storage, read_write> sparks: array<Particle>;

const SPARK_SPEED: f32 = 0.85;

const SPARK_CONE: f32 = 0.85;

const SPARK_GRIP: f32 = 2.5;
const SPARK_DRAG: f32 = 1.0;

const SPARK_FADE: vec2<f32> = vec2<f32>(3.5, 8.0);

const SPARK_GONE: f32 = 0.05;

const SPARK_START: f32 = 0.015;
const SPARK_SPREAD: f32 = 2.0;

fn flaring(u: f32) -> u32 {
    var total = 0.0;
    for (var k = 0u; k < params.count; k++) {
        total += params.colours[k].z;
    }

    var walked = 0.0;
    for (var k = 0u; k < params.count; k++) {
        walked += params.colours[k].z;
        if (u * total < walked) {
            return k;
        }
    }
    return params.count - 1u;
}

const POKE_SPEED: f32 = 0.45;

fn poke(i: u32) -> Particle {
    var q: Particle;
    let r = random3(vec3<u32>(i, params.frame, 0x6f1du));
    let n = f32(params.n);
    let sight = params.sight.xyz;
    let side = select(vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(1.0, 0.0, 0.0), abs(sight.y) > 0.9);
    let t1 = normalize(cross(sight, side));
    let t2 = cross(sight, t1);

    let angle = 6.2831853 * r.x;
    let heading = normalize(t1 * cos(angle) + t2 * sin(angle) + sight * (r.y - 0.5));
    q.position = params.poke.xyz / n + heading * 0.004 * r.z;
    q.velocity = heading * POKE_SPEED * (0.4 + 0.6 * r.z);
    q.energy = 0.6 + 0.4 * r.y;
    q.colour = pack2x16float(params.touch.xy);
    return q;
}

fn spawn(i: u32, run: u32) -> Particle {
    var q: Particle;
    q.energy = 0.0;
    if (run < u32(params.touch.w)) {
        return poke(i);
    }
    if (params.count == 0u) {
        return q;
    }

    let r = random3(vec3<u32>(i, params.frame, 0x51edu));
    let s = random3(vec3<u32>(i, params.frame, 0x7a3bu));
    let e = flaring(r.x);
    let flare = params.colours[e].z;
    if (flare <= 0.0) {
        return q;
    }

    let n = f32(params.n);
    let dir = params.directions[e].xyz;
    let side = select(vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(1.0, 0.0, 0.0), abs(dir.y) > 0.9);
    let t1 = normalize(cross(dir, side));
    let t2 = cross(dir, t1);

    let angle = 6.2831853 * r.y;
    let spread = SPARK_CONE * sqrt(r.z);
    let heading = normalize(dir + (t1 * cos(angle) + t2 * sin(angle)) * spread);
    let speed = SPARK_SPEED * (0.45 + 0.55 * s.x) * (1.0 - 0.5 * spread) * (0.6 + 0.4 * min(flare, 1.0));

    let width = params.jet_width / n;
    let ahead = heading * (SPARK_START * random3(vec3<u32>(i, params.frame, 0x3c6eu)).x);
    var position = params.origins[e].xyz / n + (t1 * (s.y - 0.5) + t2 * (s.z - 0.5)) * width * SPARK_SPREAD + ahead;
    let radius = params.radius / n;
    if (radius > 0.0) {
        position = normalize(position) * max(length(position), radius * 1.02);
    }

    q.position = position;
    q.velocity = heading * speed;
    q.energy = (0.6 + 0.4 * s.x) * min(0.5 + flare, 1.5);
    q.colour = pack2x16float(params.colours[e].xy);
    return q;
}

@compute @workgroup_size(256)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let i = gid.x;
    let total = arrayLength(&sparks);
    if (i >= total) {
        return;
    }

    let run = (i + total - params.spark_start) % total;
    if (run < params.spark_count) {
        sparks[i] = spawn(i, run);
        return;
    }

    var q = sparks[i];
    if (q.energy <= 0.0) {
        return;
    }

    let n = f32(params.n);
    let dt = params.dt;

    let gas = textureSampleLevel(velocity_in, trilinear, q.position + 0.5, 0.0).xyz / n;
    var v = mix(q.velocity, gas, 1.0 - exp(-SPARK_GRIP * dt)) * exp(-SPARK_DRAG * dt);
    var position = q.position + v * dt;

    let radius = params.radius / n;
    let r = length(position);
    if (radius > 0.0 && r < radius * 1.01) {
        let normal = position / max(r, 1e-6);
        position = normal * radius * 1.01;
        v -= 1.6 * normal * min(dot(v, normal), 0.0);
    }

    let life = mix(SPARK_FADE.x, SPARK_FADE.y, random3(vec3<u32>(i, 0u, 0x2b1cu)).x);
    let rate = life + params.fade_decay * faded(position * n);
    var energy = q.energy * exp(-rate * dt);

    let sane = all(abs(position) <= vec3<f32>(0.5)) && all(abs(v) <= vec3<f32>(8.0)) && energy <= 8.0;
    if (!sane || energy < SPARK_GONE) {
        energy = 0.0;
        position = vec3<f32>(0.0);
        v = vec3<f32>(0.0);
    }

    q.position = position;
    q.velocity = v;
    q.energy = energy;
    sparks[i] = q;
}
