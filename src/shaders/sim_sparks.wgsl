struct Particle {
    position: vec3<f32>,
    energy: f32,
    velocity: vec3<f32>,
    colour: u32,
}

@group(0) @binding(1) var velocity_in: texture_3d<f32>;
@group(0) @binding(2) var trilinear: sampler;
@group(0) @binding(3) var<storage, read_write> sparks: array<Particle>;

const SPARK_CONE: f32 = 0.85;

const SPARK_GRIP: f32 = 2.5;
const SPARK_DRAG: f32 = 1.0;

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

const BURST_START: f32 = 0.01;

const BOLT_JOINTS: f32 = 28.0;
const BOLT_WANDER: f32 = 0.16;
const BOLT_WANDER_EVERY: f32 = 7.0;
const BOLT_JAG: f32 = 0.03;
const BOLT_FORK: f32 = 0.3;

// Where a bolt's joint k sits off its straight line, as a share of its length: a slow wander
// and a fine jitter on top, both fading to nothing at the ends.
fn joint(k: f32, salt: u32) -> vec2<f32> {
    if (k <= 0.0 || k >= BOLT_JOINTS) {
        return vec2<f32>(0.0);
    }
    let slow = k / BOLT_WANDER_EVERY;
    let s0 = random3(vec3<u32>(u32(floor(slow)), params.frame, salt ^ 0x51u)).xy - 0.5;
    let s1 = random3(vec3<u32>(u32(floor(slow)) + 1u, params.frame, salt ^ 0x51u)).xy - 0.5;
    let f = fract(slow);
    let wander = mix(s0, s1, f * f * (3.0 - 2.0 * f)) * 2.0 * BOLT_WANDER;
    let jag = (random3(vec3<u32>(u32(k), params.frame, salt)).xy - 0.5) * 2.0 * BOLT_JAG;
    return (wander + jag) * sin(3.141593 * k / BOLT_JOINTS);
}

// A spark on a bolt of lightning from the burst's centre to `bolt`, or on a fork off it.
fn bolt(i: u32) -> Particle {
    var q: Particle;
    let n = f32(params.n);
    let r = random3(vec3<u32>(i, params.frame, 0xb017u));
    let origin = params.burst.xyz / n;
    let main = params.bolt.xyz / n - origin;
    let reach = max(length(main), 1e-4);
    let way = main / reach;

    var a = origin;
    var b = origin + main;
    var salt = 0xa11u;
    if (r.z < BOLT_FORK) {
        let fork = random3(vec3<u32>(params.frame, 1u, 0xf0cu));
        let side = select(vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(1.0, 0.0, 0.0), abs(way.y) > 0.9);
        let t1 = normalize(cross(way, side));
        let t2 = cross(way, t1);
        a = origin + main * (0.25 + 0.4 * fork.x);
        b = a + normalize(way + (t1 * (fork.y - 0.5) + t2 * (fork.z - 0.5)) * 2.0) * reach * 0.45;
        salt = 0xb22u;
    }

    let span = b - a;
    let along = max(length(span), 1e-4);
    let dir = span / along;
    let side = select(vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(1.0, 0.0, 0.0), abs(dir.y) > 0.9);
    let t1 = normalize(cross(dir, side));
    let t2 = cross(dir, t1);

    let at = r.x * BOLT_JOINTS;
    let k = floor(at);
    let off = mix(joint(k, salt), joint(k + 1.0, salt), at - k) * along;
    q.position = mix(a, b, r.x) + t1 * off.x + t2 * off.y;
    q.velocity = (random3(vec3<u32>(i, params.frame, 0x7e1u)) - 0.5) * 0.02;
    q.energy = 1.2 + 0.4 * r.y;
    let newest = max(u32(params.tempo.z), 1u) - 1u;
    q.colour = pack2x16float(params.blast_fire[newest].zw * 0.3);
    return q;
}

// A spark from the newest blast, out every way from its centre.
fn burst(i: u32) -> Particle {
    var q: Particle;
    let r = random3(vec3<u32>(i, params.frame, 0x4b1du));
    let s = random3(vec3<u32>(i, params.frame, 0x2e9fu));
    let z = 2.0 * r.x - 1.0;
    let angle = 6.2831853 * r.y;
    let ring = sqrt(max(1.0 - z * z, 0.0));
    let heading = vec3<f32>(ring * cos(angle), ring * sin(angle), z);

    let newest = max(u32(params.tempo.z), 1u) - 1u;
    q.position = params.burst.xyz / f32(params.n) + heading * (BURST_START * s.x);
    q.velocity = heading * params.spark_shape.z * (0.3 + 0.9 * s.y * s.y);
    q.energy = 0.7 + 0.6 * s.z;
    q.colour = pack2x16float(params.blast_fire[newest].zw);
    return q;
}

fn spawn(i: u32, run: u32) -> Particle {
    var q: Particle;
    q.energy = 0.0;
    if (run < u32(params.burst.w)) {
        if (params.bolt.w > 0.5) {
            return bolt(i);
        }
        return burst(i);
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
    var heading = normalize(dir + (t1 * cos(angle) + t2 * sin(angle)) * spread);
    if (params.spark_shape.w > 0.5) {
        let z = 2.0 * r.z - 1.0;
        let ring = sqrt(max(1.0 - z * z, 0.0));
        heading = vec3<f32>(ring * cos(angle), ring * sin(angle), z);
    }
    let speed = params.spark_shape.z * (0.45 + 0.55 * s.x) * (1.0 - 0.5 * spread) * (0.6 + 0.4 * min(flare, 1.0));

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
    if (params.spark_shape.w > 1.5) {
        v = vec3<f32>(0.0);
    }
    var position = q.position + v * dt;
    if (params.flow_shape.w > 0.5) {
        position = wrapped(position);
    }

    let radius = params.radius / n;
    let r = length(position);
    if (radius > 0.0 && r < radius * 1.01) {
        let normal = position / max(r, 1e-6);
        position = normal * radius * 1.01;
        v -= 1.6 * normal * min(dot(v, normal), 0.0);
    }

    let life = mix(params.spark_shape.x, params.spark_shape.y, random3(vec3<u32>(i, 0u, 0x2b1cu)).x);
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
