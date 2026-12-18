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

// A bolt's trunk is this many straight pieces, and a fork has a share of them by its length.
const BOLT_JOINTS: f32 = 64.0;
const BOLT_WANDER: f32 = 0.07;
const BOLT_WANDER_EVERY: f32 = 11.0;
const BOLT_JAG: f32 = 0.012;

// A spark on a bolt is drawn as a stroke along the bolt, this fast so the strokes overlap
// into a line. The draw turns speed into length.
const BOLT_STROKE: f32 = 0.1;

// The share of a bolt's sparks that go on its forks, and how many forks there are.
const BOLT_FORK: f32 = 0.42;

// How far along its line a spark looks to find the way the line runs there.
const BOLT_AHEAD: f32 = 0.002;
const BOLT_FORKS: f32 = 5.0;

// Where joint k of `joints` sits off the straight line, as a share of the trunk's length: a
// slow wander and a fine jitter on top, both fading to nothing at the ends.
fn joint(k: f32, joints: f32, salt: u32) -> vec2<f32> {
    if (k <= 0.0 || k >= joints) {
        return vec2<f32>(0.0);
    }
    let slow = k / BOLT_WANDER_EVERY;
    let s0 = random3(vec3<u32>(u32(floor(slow)), params.frame, salt ^ 0x51u)).xy - 0.5;
    let s1 = random3(vec3<u32>(u32(floor(slow)) + 1u, params.frame, salt ^ 0x51u)).xy - 0.5;
    let f = fract(slow);
    let wander = mix(s0, s1, f * f * (3.0 - 2.0 * f)) * 2.0 * BOLT_WANDER;
    let jag = (random3(vec3<u32>(u32(k), params.frame, salt)).xy - 0.5) * 2.0 * BOLT_JAG;
    return (wander + jag) * sin(3.141593 * k / joints);
}

// The point a share `t` along a jagged line from a to b. `scale` is the trunk's length, which
// sizes the jags, so a fork is as ragged as the trunk it leaves.
fn jagged(a: vec3<f32>, b: vec3<f32>, t: f32, scale: f32, salt: u32) -> vec3<f32> {
    let span = b - a;
    let along = max(length(span), 1e-4);
    let dir = span / along;
    let side = select(vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(1.0, 0.0, 0.0), abs(dir.y) > 0.9);
    let t1 = normalize(cross(dir, side));
    let t2 = cross(dir, t1);

    let joints = max(ceil(BOLT_JOINTS * along / scale), 3.0);
    let at = t * joints;
    let k = floor(at);
    let off = mix(joint(k, joints, salt), joint(k + 1.0, joints, salt), at - k) * scale;
    return a + span * t + t1 * off.x + t2 * off.y;
}

// A spark on a bolt of lightning from the burst's centre to `bolt`, or on one of the forks
// that leave it.
fn bolt(i: u32) -> Particle {
    var q: Particle;
    let n = f32(params.n);
    let r = random3(vec3<u32>(i, params.frame, 0xb017u));
    let origin = params.burst.xyz / n;
    let end = params.bolt.xyz / n;
    let main = end - origin;
    let reach = max(length(main), 1e-4);
    let way = main / reach;

    var position = jagged(origin, end, r.x, reach, 0xa11u);
    var ahead = jagged(origin, end, r.x + BOLT_AHEAD, reach, 0xa11u);
    var energy = 1.3 + 0.4 * r.y;
    if (r.z < BOLT_FORK) {
        let which = u32(floor(r.z / BOLT_FORK * BOLT_FORKS));
        let fork = random3(vec3<u32>(params.frame, which, 0xf0cu));
        let lean = random3(vec3<u32>(params.frame, which, 0x1eau));
        let side = select(vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(1.0, 0.0, 0.0), abs(way.y) > 0.9);
        let t1 = normalize(cross(way, side));
        let t2 = cross(way, t1);

        // A fork leaves the trunk where the trunk is, keeps falling, and dies out sooner.
        let a = jagged(origin, end, 0.12 + 0.68 * fork.x, reach, 0xa11u);
        let b = a + normalize(way + (t1 * (lean.x - 0.5) + t2 * (lean.y - 0.5)) * 1.7) * reach * (0.1 + 0.22 * fork.y);
        position = jagged(a, b, r.x, reach, 0xb22u + which);
        ahead = jagged(a, b, r.x + BOLT_AHEAD, reach, 0xb22u + which);
        energy = (0.95 + 0.3 * r.y) * (1.0 - 0.6 * r.x);
    }

    let heading = ahead - position;
    q.position = position;
    q.velocity = heading / max(length(heading), 1e-6) * BOLT_STROKE;
    q.energy = energy;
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
    var position = q.position + v * dt;
    if (params.spark_shape.w > 1.5) {
        // A spark that hangs where it's laid keeps its velocity as the way its streak points.
        v = q.velocity;
        position = q.position;
    }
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
