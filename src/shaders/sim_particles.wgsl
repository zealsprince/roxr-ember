struct Particle {
    position: vec3<f32>,
    energy: f32,
    velocity: vec3<f32>,
    colour: u32,
}

@group(0) @binding(1) var velocity_in: texture_3d<f32>;
@group(0) @binding(2) var trilinear: sampler;
@group(0) @binding(3) var curl_noise: texture_3d<f32>;
@group(0) @binding(4) var repeat: sampler;
@group(0) @binding(5) var<storage, read_write> particles: array<Particle>;

const PI: f32 = 3.141593;

const SHEETS: u32 = 4u;

const CHORD_WANDER: vec2<f32> = vec2<f32>(0.3, 0.75);

const SHEET_THICKNESS: f32 = 0.04;

const BOW: f32 = 0.35;

const LINE_REACH: vec2<f32> = vec2<f32>(0.5, 1.15);

const BEND: f32 = 0.35;
const BEND_NOTE: f32 = 0.4;

const CLUMP: f32 = 0.85;
const CLUMPS: f32 = 5.0;

const TEAR: vec3<f32> = vec3<f32>(0.03, 0.07, 0.2);

const TEAR_WAVES: f32 = 2.5;

const WOBBLE: f32 = 0.45;

const FRAY: f32 = 0.15;

const SOURCE_SHEETS: f32 = 14.0;
const SOURCE_WANDER: f32 = 0.2;

const SOURCE_FILL: f32 = 1.0;

fn arc(s: f32, reach: f32, bend: f32) -> vec2<f32> {
    let half = PI * bend;
    if (abs(half) < 1e-3) {
        return vec2<f32>(s * reach, 0.0);
    }

    let radius = reach / half;
    let angle = half * s;
    let middle = radius * (1.0 - sin(half) / half);
    return vec2<f32>(radius * sin(angle), radius * (1.0 - cos(angle)) - middle);
}

fn pick(i: u32) -> vec2<f32> {
    let slice = (params.particles + params.lifetime - 1u) / params.lifetime;
    let u = (f32(i / params.lifetime) + 0.5) / f32(slice);
    var e = params.count;
    var start = 0.0;
    for (var k = 0u; k < params.count; k++) {
        let share = params.colours[k].w;
        if (u < start + share) {
            e = k;
            break;
        }
        start += share;
    }

    if (e == params.count) {
        if (start < 0.999) {
            return vec2<f32>(-1.0, 0.0);
        }
        e = params.count - 1u;
    }
    let local = clamp((u - start) / max(params.colours[e].w, 1e-6), 0.0, 0.9999);
    return vec2<f32>(f32(e), local);
}

fn spawn(i: u32) -> Particle {
    var q: Particle;
    q.energy = 0.0;
    if (params.count == 0u) {
        return q;
    }

    let picked = pick(i);
    if (picked.x < 0.0) {
        return q;
    }
    var p = seeded(i, picked);
    let e = u32(picked.x);
    p.energy *= params.extras[e].y;
    p.colour = with_jet(unpack2x16float(p.colour), e);
    return p;
}

fn seeded(i: u32, picked: vec2<f32>) -> Particle {
    var q: Particle;
    q.energy = 0.0;
    let n = f32(params.n);
    let e = u32(picked.x);
    var local = picked.y;

    let dir = params.directions[e].xyz;
    let side = select(vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(1.0, 0.0, 0.0), abs(dir.y) > 0.9);
    let t1 = normalize(cross(dir, side));
    let t2 = cross(dir, t1);

    let energy = params.origins[e].w;
    let band = min(energy, 1.0);
    let flare = params.colours[e].z;
    let shape = params.shapes[e];
    let gust = clamp(max(shape.y, flare), 0.0, 1.0);
    let clock = shape.z;
    let fe = f32(e);

    let generation = params.frame / params.lifetime;
    let r = random3(vec3<u32>(i, generation, 0x9e37u));
    let width = params.jet_width / n;
    let speed_full = params.directions[e].w / n;

    if (params.extras[e].z > 2.5) {
        return splat(i, e, local, r);
    }
    if (params.seed.x > 3.5) {
        return flock_born(e, r);
    }
    if (params.seed.x > 2.5) {
        return splat(i, e, local, r);
    }
    if (params.seed.x > 1.5) {
        return line(e, local, r, energy, dir, t1, t2);
    }
    if (params.seed.x > 0.5) {
        return source(e, local, r, dir);
    }

    let chord = floor(local * f32(SHEETS));
    let even = 2.0 * fract(local * f32(SHEETS)) - 1.0;
    let gather = CLUMP * gust;
    let s = even - gather * sin(PI * CLUMPS * even) / (PI * CLUMPS);

    let k = clock + chord * 1.618 + fe * 0.37;
    let angle = clock * 0.5 + fe * 1.7 + chord * PI / f32(SHEETS) + 0.6 * sin(clock * 0.5 + chord * 2.3 + fe);
    let along_chord = t1 * cos(angle) + t2 * sin(angle);
    let off_chord = t2 * cos(angle) - t1 * sin(angle);
    let wander = mix(CHORD_WANDER.x, CHORD_WANDER.y, band) * sin(clock * 0.8 + chord * 1.9 + fe * 0.7);
    let reach = mix(LINE_REACH.x, LINE_REACH.y, 0.5 + 0.5 * sin(k * 1.3 + 0.7 * sin(k * 0.45)));
    let lean = select(-1.0, 1.0, (u32(chord) & 1u) == 0u);
    let bend = clamp(BEND * sin(k * 0.7 + chord * 2.1) + BEND_NOTE * shape.x * lean, -1.0, 1.0);

    let end = 1.0 - FRAY * r.z;
    let point = arc(s * end, reach * width, bend);
    let wobble = (t1 * sin(clock * 1.1 + fe) + t2 * cos(clock * 0.83 + 2.0 * fe)) * WOBBLE * band * width;
    let across = along_chord * point.x + off_chord * (point.y + (wander + SHEET_THICKNESS * (r.y - 0.5)) * width) + wobble;

    let speed = speed_full * (1.0 - BOW * s * s);
    var position = params.origins[e].xyz / n + across + dir * (speed * params.clock.y * r.x);
    let radius = params.radius / n;
    if (radius > 0.0) {
        position = normalize(position) * max(length(position), radius * 1.01);
    }

    let ripple = sin(PI * TEAR_WAVES * s + k * 2.0 + chord * 1.3);
    let tear = (TEAR.x + TEAR.y * band + TEAR.z * gust) * speed_full;
    q.position = position;
    q.velocity = dir * speed + (off_chord * ripple + along_chord * 0.5 * cos(PI * TEAR_WAVES * s - k)) * tear;
    q.energy = energy * (1.0 - 0.6 * s * s) * (1.0 - smoothstep(0.7, 1.0, abs(s * end)) * 0.5);
    q.colour = pack2x16float(params.colours[e].xy);
    return q;
}

fn source(e: u32, local: f32, r: vec3<f32>, dir: vec3<f32>) -> Particle {
    var q: Particle;
    let n = f32(params.n);
    let clock = params.shapes[e].z;
    let fe = f32(e);

    let sheet = min(floor(local * SOURCE_SHEETS), SOURCE_SHEETS - 1.0);
    let along = fract(local * SOURCE_SHEETS);
    let wander = SOURCE_WANDER * sin(clock * 0.6 + sheet * 2.3 + fe * 1.7);

    let x = ((sheet + 0.5 + wander + SOURCE_FILL * (r.y - 0.5)) / SOURCE_SHEETS * 2.0 - 1.0) * params.seed.z / n;
    let z = (2.0 * along - 1.0) * params.seed.w / n;

    let speed = params.directions[e].w / n;
    let base = params.origins[e].xyz / n;
    q.position = base + vec3<f32>(x, 0.0, z) + dir * (speed * params.clock.y * r.x);
    q.velocity = dir * speed;

    let edge = abs(2.0 * (sheet + 0.5) / SOURCE_SHEETS - 1.0);
    q.energy = select(0.0, 1.0 - 0.4 * edge * edge, params.origins[e].w > 0.0);
    q.colour = pack2x16float(params.colours[e].xy);
    return outside_dies(q);
}

fn line(e: u32, local: f32, r: vec3<f32>, energy: f32, dir: vec3<f32>, t1: vec3<f32>, t2: vec3<f32>) -> Particle {
    var q: Particle;
    let n = f32(params.n);
    let trail = params.trails[e];
    let side = params.sides[e];

    let lines = max(trail.w, 1.0);
    let which = min(floor(local * lines), lines - 1.0);
    let even = select(0.0, 2.0 * which / max(lines - 1.0, 1.0) - 1.0, lines > 1.5);

    let clock = params.shapes[e].z;
    let fe = f32(e);
    let wander = params.seed.w * sin(clock * 0.7 + which * 2.3 + fe * 1.1) / max(lines - 1.0, 1.0);
    let across = even + wander;
    let glint = 1.0 - params.seed.w * 0.4 * (0.5 + 0.5 * sin(clock * 0.9 + which * 1.7 + fe));

    let band = min(energy, 1.0);
    let thick = params.seed.y * (1.0 + params.seed.z * band) / n;
    let fuzz = (t1 * (r.y - 0.5) + t2 * (r.z - 0.5)) * thick;

    let bend = params.bends[e].xyz;
    let before = select(side.xyz, bend, dot(bend, bend) > 0.25);
    let start = trail.xyz / n + before * (across * side.w / n);
    let to = params.origins[e].xyz / n + side.xyz * (across * side.w / n);
    var position = mix(start, to, r.x) + fuzz;
    position += drifted(position, r.x);
    if (params.flow_shape.w > 0.5) {
        position = wrapped(position);
    }

    let laid = to - start;
    let along = select(dir, laid / max(length(laid), 1e-9), dot(laid, laid) > 1e-14);
    q.position = position;
    q.velocity = select(dir * (params.directions[e].w / n), along * STILL, params.directions[e].w <= 0.0);

    let lit = select(energy, select(0.0, 1.0, energy > 0.0), params.clock.z > 0.5);
    q.energy = lit * (1.0 - 0.25 * even * even) * glint * params.shapes[e].w;
    q.colour = pack2x16float(params.colours[e].xy);
    return outside_dies(q);
}

const STILL: f32 = 3e-5;

const SPLAT_CLUMPS: f32 = 7.0;

const SPLAT_SPIN: f32 = 0.25;

const SPLAT_GLINT: f32 = 0.035;

const HANG_STRANDS: f32 = 8.0;

const SCHOOL_SPREAD: f32 = 0.05;
const SCHOOL_TAIL: f32 = 0.25;
const HANG_LENGTH: f32 = 3.0;

// A dust cluster's particles are spread wide and lit low, so it reads as fine grain.
const SPLAT_DUST: f32 = 0.35;
const SPLAT_GLINT_GAIN: f32 = 4.0;

// One of a cluster's particles. `trails` holds its kind, size in cells and seed, `sides` its axis.
fn splat(i: u32, e: u32, local: f32, r: vec3<f32>) -> Particle {
    var q: Particle;
    let n = f32(params.n);
    let shape = params.trails[e];
    let size = shape.y / n;
    let seed = u32(shape.z);
    let axis = normalize(params.sides[e].xyz + vec3<f32>(0.0, 1e-4, 0.0));
    let centre = params.origins[e].xyz / n;

    let generation = params.frame / params.lifetime;
    let s = random3(vec3<u32>(i, generation, 0x5a17u));
    let t = random3(vec3<u32>(i, generation, 0x1f3du));
    let g = r + s + t - 1.5;

    let clump = floor(local * SPLAT_CLUMPS);
    let along = (clump + fract(local * SPLAT_CLUMPS)) / SPLAT_CLUMPS;
    let c = random3(vec3<u32>(seed, u32(clump), e)) * 2.0 - 1.0;
    let tight = 0.12 + 0.22 * random3(vec3<u32>(seed, u32(clump), 0x77u)).x;
    let bend = random3(vec3<u32>(seed, 0u, 0x99u)) * 2.0 - 1.0;

    let side = select(vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(1.0, 0.0, 0.0), abs(axis.y) > 0.9);
    let a1 = normalize(cross(axis, side));
    let a2 = cross(axis, a1);

    var offset: vec3<f32>;
    var core = 1.0;
    if (shape.x < 0.5) {
        offset = c * 0.45 * size + g * tight * size;
        core = exp(-0.8 * dot(c, c));
    } else if (shape.x < 1.5) {
        let u = 2.0 * along - 1.0;
        offset = axis * (u * 1.8 * size) + (a1 * bend.x + a2 * bend.y) * ((1.0 - u * u) * 0.8 * size) + g * (tight * 0.5 * (1.2 - abs(u)) * size);
        core = 1.0 - 0.5 * abs(u);
    } else if (shape.x < 2.5) {
        let angle = 6.2831853 * along + 0.3 * c.x;
        let ring = a1 * cos(angle) + a2 * sin(angle);
        offset = ring * ((0.9 + 0.1 * c.y) * size) + g * (0.08 * size) + axis * (g.z * 0.15 * size);
        core = 0.8;
    } else if (shape.x < 4.5) {
        offset = c * (1.1 * size) + g * (0.9 * size);
        core = SPLAT_DUST;
    } else if (shape.x < 5.5) {
        // A dome: even over its area, a frill on its rim, brightest there.
        let up = 1.0 - r.x;
        let round = sqrt(max(1.0 - up * up, 0.0));
        let angle = 6.2831853 * r.y;
        let frill = 1.0 + 0.06 * sin(angle * 9.0 + params.time * 2.0) * round;
        offset = ((a1 * cos(angle) + a2 * sin(angle)) * round * frill + axis * (up * 0.75)) * size;
        core = 0.45 + 0.9 * pow(round, 4.0);
    } else if (shape.x < 6.5) {
        // Strands hanging from the rim, waving more the further down they hang.
        let strand = floor(local * HANG_STRANDS);
        let down = r.x;
        let angle = 6.2831853 * (strand + 0.5) / HANG_STRANDS + 0.2 * c.x;
        let out = a1 * cos(angle) + a2 * sin(angle);
        let across_way = a2 * cos(angle) - a1 * sin(angle);
        let wave = sin(down * 7.0 - params.time * 2.5 + strand * 1.7) * 0.15 * down;
        offset = (out * (0.85 - 0.3 * down) + across_way * wave - axis * (down * HANG_LENGTH)) * size + g * (0.01 * size);
        core = 1.0 - 0.7 * down;
    } else if (shape.x < 7.5) {
        // Petals round a ring: `bends` holds their length, width and curl, `trails.z` how many.
        let count = max(shape.z, 1.0);
        let petal = floor(local * count);
        let out_by = r.x;
        let edge = 2.0 * r.y - 1.0;
        let curl = params.bends[e].z;
        let angle = shape.w + 6.2831853 * (petal + 0.5) / count + curl * out_by;
        let out = a1 * cos(angle) + a2 * sin(angle);
        let across_way = a2 * cos(angle) - a1 * sin(angle);
        let width = params.bends[e].y * pow(sin(3.141593 * out_by), 0.8);
        offset = out * (size + out_by * params.bends[e].x) + across_way * (edge * width) + axis * ((r.z - 0.5) * 0.008);
        core = (0.6 + 0.4 * sin(3.141593 * out_by)) * select(1.0, 1.6, abs(edge) > 0.85);
    } else if (shape.x < 8.5) {
        let angle = 6.2831853 * r.x;
        offset = (a1 * cos(angle) + a2 * sin(angle)) * (size * (1.0 + 0.02 * (r.y - 0.5)));
        core = 1.0;
    } else {
        // A school of `trails.w` fish heading along the axis: each a slim body with a waggling tail.
        let count = max(shape.w, 1.0);
        let fish = floor(local * count);
        let h = random3(vec3<u32>(seed, u32(fish), 0xf15u)) * 2.0 - 1.0;
        let bob = sin(params.time * 1.3 + h.x * 5.0);
        let spot = (a1 * h.x + a2 * (0.4 * h.y + 0.15 * bob) + axis * h.z) * SCHOOL_SPREAD;
        let wag = sin(params.time * 9.0 + fish * 1.7);
        var body: vec3<f32>;
        if (r.z < SCHOOL_TAIL) {
            let back = r.y;
            body = axis * (-0.5 - 0.35 * back) * size + a1 * ((2.0 * r.x - 1.0) * 0.25 * back + 0.15 * wag * back) * size;
        } else {
            let along = 2.0 * r.x - 1.0;
            let round = 0.18 * sqrt(max(1.0 - along * along, 0.0)) * r.y;
            let turn = 6.2831853 * fract(r.y * 7.13);
            body = axis * (0.5 * along) * size + (a1 * (cos(turn) + 0.1 * wag * (1.0 - along)) + a2 * sin(turn) * 0.6) * round * size;
        }
        offset = spot + body;
        core = 1.0;
    }

    var position = centre + offset;
    if (params.flow_shape.w > 0.5) {
        position = wrapped(position);
    }
    q.position = position;
    q.velocity = cross(axis, offset) * (SPLAT_SPIN * (0.5 + 0.5 * c.z));
    if (shape.x > 4.5) {
        // A shape that moves: its own pace, and a turn about its axis.
        q.velocity = params.bends[e].xyz * select(1.0, 0.0, shape.x > 6.5) + cross(axis, offset) * params.sides[e].w;
    }

    let energy = params.origins[e].w;
    let lit = select(energy, select(0.0, 1.0, energy > 0.0), params.clock.z > 0.5);
    let glint = select(1.0, SPLAT_GLINT_GAIN, t.z < SPLAT_GLINT && shape.x < 2.5);
    q.energy = lit * core * glint;
    q.colour = pack2x16float(params.colours[e].xy);
    return outside_dies(q);
}

// NaN is told by the bits, since a compiler may fold a NaN comparison away.
fn outside_dies(p: Particle) -> Particle {
    var q = p;
    let bits = bitcast<vec4<u32>>(vec4<f32>(q.position, q.energy)) & vec4<u32>(0x7f800000u);
    let broken = any(bits == vec4<u32>(0x7f800000u));
    if (broken || any(abs(q.position) > vec3<f32>(0.5))) {
        q.energy = 0.0;
        q.position = vec3<f32>(0.0);
        q.velocity = vec3<f32>(0.0);
    }
    return q;
}

fn drifted(p: vec3<f32>, along: f32) -> vec3<f32> {
    var v = vec3<f32>(0.0);
    if (params.trace > 0.0) {
        v = textureSampleLevel(velocity_in, trilinear, p + 0.5, 0.0).xyz / f32(params.n);
    }
    if (params.flow.w > 0.0 || any(params.flow.xyz != vec3<f32>(0.0))) {
        v += flow_at(p);
    }
    return v * (1.0 - along) * params.clock.y;
}

fn flow_at(p: vec3<f32>) -> vec3<f32> {
    let drift = params.time * params.flow_shape.y;
    let curls = textureSampleLevel(curl_noise, repeat, p / (8.0 * params.flow_shape.x) + vec3<f32>(0.21, 0.07, 0.13) * drift, 0.0).xyz;
    return params.flow.xyz + curls * params.flow.w;
}

const FLOCK_BORN: f32 = 0.03;
const FLOCK_SPEED: f32 = 0.12;
const FLOCK_PULL: f32 = 14.0;
const FLOCK_SWIRL: f32 = 1.0;
const FLOCK_SCALE: f32 = 0.12;
const FLOCK_BURST: f32 = 6.0;
const FLOCK_PACE: vec2<f32> = vec2<f32>(0.12, 0.45);
const FLOCK_SCATTER: f32 = 8.0;
const FLOCK_SCATTER_PACE: f32 = 0.25;
const FLOCK_LET_GO: f32 = 0.6;

// One of a swarm's points, born about its leader and heading where the leader heads.
fn flock_born(e: u32, r: vec3<f32>) -> Particle {
    var q: Particle;
    let n = f32(params.n);
    q.position = params.origins[e].xyz / n + (r - 0.5) * 2.0 * FLOCK_BORN;
    q.velocity = params.directions[e].xyz * FLOCK_SPEED;
    q.energy = select(0.0, 0.6 + 0.4 * min(params.trails[e].z, 1.0), params.origins[e].w > 0.0);
    q.colour = pack2x16float(params.colours[e].xy);
    return outside_dies(q);
}

// A swarm's point pulled towards its own leader, stirred, thrown out while its flock bursts, and kept to a pace.
fn flocked(q: Particle, v_in: vec3<f32>, dt: f32) -> vec3<f32> {
    let e = jet_of(q.colour);
    if (e >= params.count) {
        return v_in;
    }
    let to = params.origins[e].xyz / f32(params.n) - q.position;
    let far = max(length(to), 1e-4);
    let stir = textureSampleLevel(curl_noise, repeat, q.position / (8.0 * FLOCK_SCALE) + vec3<f32>(0.11, 0.23, 0.07) * params.time, 0.0).xyz;

    let burst = params.trails[e].x;
    let scatter = params.trails[e].y;
    let strength = params.trails[e].z;

    // A scatter lets go of the leader and throws the flock out, past its usual pace.
    let pull = FLOCK_PULL * (1.0 - FLOCK_LET_GO * min(scatter, 1.0));
    var v = v_in + to * (pull * dt) + stir * (FLOCK_SWIRL * (0.4 + strength) * dt);
    v -= to / far * ((burst * FLOCK_BURST + scatter * FLOCK_SCATTER) * dt);

    // A loud band's flock runs looser and quicker, a quiet one tight and slow.
    let most = FLOCK_PACE.y * (0.6 + 0.6 * strength) + scatter * FLOCK_SCATTER_PACE;
    let speed = max(length(v), 1e-5);
    return v / speed * clamp(speed, FLOCK_PACE.x, most);
}

const BLAST_KICK: f32 = 0.014;
const BLAST_KICK_REACH: f32 = 2.5;

// A fission blast throws the particles round it straight out, without waiting for the gas to.
fn blown(position: vec3<f32>) -> vec3<f32> {
    let n = f32(params.n);
    var v = vec3<f32>(0.0);
    for (var b = 0u; b < u32(params.tempo.z); b++) {
        let push = params.blasts[b].w;
        if (push <= 0.0) {
            continue;
        }
        var d = position - params.blasts[b].xyz / n;
        d -= round(d);
        let reach = BLAST_KICK_REACH * max(params.blast_fire[b].x, 2.0) / n;
        let along = length(d) / reach;
        v += d / max(length(d), 1e-5) * (push * BLAST_KICK * exp(-along * along));
    }
    return v;
}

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

    let born_now = params.clock.x > 0.5 && params.frame % params.lifetime == i % params.lifetime;
    if (born_now && params.tempo.y < 0.75) {
        let born = spawn(i);
        if (born.energy > 0.0 || params.tempo.y < 0.25) {
            particles[i] = born;
            return;
        }
    }

    var q = particles[i];
    if (q.energy <= 0.0) {
        return;
    }

    let n = f32(params.n);
    let dt = params.dt;

    var v: vec3<f32>;
    if (params.trace > 0.0) {
        v = tracer(q.position, dt, n);
    } else {
        let gas = textureSampleLevel(velocity_in, trilinear, q.position + 0.5, 0.0).xyz / n;
        v = mix(q.velocity, gas, 1.0 - exp(-params.particle_drag * dt));
    }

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

    if (params.tempo.z > 0.5) {
        v += blown(q.position) * dt;
    }
    if (params.seed.x > 3.5) {
        v = flocked(q, v, dt);
    }

    if (params.shove > 0.0) {
        let speed = length(v);
        if (speed > 1e-5) {
            v += v / speed * (params.shove * wave(age_of(i)) * dt);
        }
    }

    let drift = params.time * 0.4;
    let fine = textureSampleLevel(curl_noise, repeat, q.position / (8.0 * params.particle_scale) + vec3<f32>(0.13, 0.29, 0.07) * drift, 0.0).xyz;
    var position = q.position + (v + fine * params.particle_turbulence) * dt;
    if (params.flow.w > 0.0 || any(params.flow.xyz != vec3<f32>(0.0))) {
        position += flow_at(q.position) * dt;
    }
    if (params.flow_shape.w > 0.5) {
        position = wrapped(position);
    }

    let heart = select(-params.swirl_axis.xyz * params.drain.z / n, vec3<f32>(0.0), params.radius > 0.0);
    if (params.drain.w > 0.0 && drained(position * n) > 0.3 && dot(v, heart - position) > 0.0) {
        q.energy = 0.0;
        q.position = vec3<f32>(0.0);
        q.velocity = vec3<f32>(0.0);
        particles[i] = q;
        return;
    }

    let radius = params.radius / n;
    let r = length(position);
    if (radius > 0.0 && r < radius * 1.005) {
        let normal = position / max(r, 1e-6);
        position = normal * radius * 1.005;
        v -= normal * min(dot(v, normal), 0.0);
    }

    // Worked out apart so the other scenes' sum stays bit-identical.
    var rate = params.particle_decay + params.fade_decay * faded(position * n);
    if (params.flow_shape.z < 1.0) {
        rate = params.particle_decay + params.fade_decay * params.flow_shape.z * faded(position * n);
    }
    let own = jet_of(q.colour);
    if (own < params.count) {
        rate += params.extras[own].w;
    }
    var energy = q.energy * exp(-rate * dt);

    let sane = all(abs(position) <= vec3<f32>(0.5)) && all(abs(v) <= vec3<f32>(8.0)) && energy <= 64.0;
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
