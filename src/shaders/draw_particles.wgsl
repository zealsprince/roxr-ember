struct Particle {
    position: vec3<f32>,
    energy: f32,
    velocity: vec3<f32>,
    colour: u32,
}

@group(0) @binding(0) var<uniform> params: Params;
@group(0) @binding(1) var<storage, read> particles: array<Particle>;
@group(0) @binding(2) var light: texture_3d<f32>;
@group(0) @binding(3) var filtered: sampler;

@group(0) @binding(4) var<storage, read> births: array<vec4<f32>>;
@group(0) @binding(5) var smoke: texture_3d<f32>;

const BEHIND_TAPS: u32 = 10u;
const BEHIND_REACH: f32 = 0.5;

// How much of a particle gets through the shaded smoke between it and the eye. Only scenes
// whose smoke is shaded have smoke thick enough to hide anything, so the rest skip it.
fn through_smoke(p: vec3<f32>) -> f32 {
    if (params.smoke.x <= 0.0) {
        return 1.0;
    }
    let to = params.eye.xyz - p;
    let far = min(length(to), BEHIND_REACH);
    let way = to / max(length(to), 1e-5);
    let step = far / f32(BEHIND_TAPS);
    var depth = 0.0;
    for (var k = 0u; k < BEHIND_TAPS; k++) {
        let q = wrapped(p + way * (step * (f32(k) + 0.5)));
        depth += smoke_at(smoke, filtered, q).x;
    }
    return exp(-depth * step * params.shape.x * params.smoke.w);
}

const ROOT_REACH: f32 = 0.025;

const ROOT_GLOW: f32 = 2.0;

const ROOT_RAMP: f32 = 0.6;

const OPEN_ROOT: f32 = 0.05;

const JET_ROOT_REACH: f32 = 0.02;

const WAVE_WIDTH: f32 = 0.12;

fn age_at(i: u32) -> f32 {
    let ring = u32(params.pulse.x);
    let lifetime = max(u32(params.pulse.y), 1u);
    return f32((ring + lifetime - i % lifetime) % lifetime) / 60.0;
}

fn wave_at(i: u32) -> f32 {
    let age = age_at(i);

    var sum = 0.0;
    for (var k = 0u; k < 2u; k++) {
        let w = params.waves[k];
        let a = (age - w.x) / WAVE_WIDTH;
        let b = (age - w.z) / WAVE_WIDTH;
        sum += w.y * exp(-a * a) + w.w * exp(-b * b);
    }
    return sum;
}

struct Out {
    @builtin(position) clip: vec4<f32>,
    @location(0) colour: vec4<f32>,
    @location(1) layers: vec4<f32>,
}

fn layers_at(depth: f32) -> vec4<f32> {
    if (params.dof.w <= 0.0) {
        return vec4<f32>(1.0, 0.0, 0.0, 0.0);
    }

    let blur = min(params.dof.y * abs(1.0 - params.dof.x / max(depth, 1e-4)), params.dof.z);
    let r = params.dof_layers;
    if (blur < r.x) {
        let t = clamp((blur - r.w) / (r.x - r.w), 0.0, 1.0);
        return vec4<f32>(1.0 - t, t, 0.0, 0.0);
    }
    if (blur < r.y) {
        let t = (blur - r.x) / (r.y - r.x);
        return vec4<f32>(0.0, 1.0 - t, t, 0.0);
    }
    let t = clamp((blur - r.y) / (r.z - r.y), 0.0, 1.0);
    return vec4<f32>(0.0, 0.0, 1.0 - t, t);
}

fn hidden(p: vec3<f32>) -> bool {
    if (params.radius <= 0.0) {
        return false;
    }
    let origin = params.eye.xyz;
    let to = p - origin;
    let far = length(to);
    let dir = to / far;
    let b = dot(origin, dir);
    let h = b * b - (dot(origin, origin) - params.radius * params.radius);
    return h > 0.0 && -b - sqrt(h) < far;
}

fn place(q: Particle, tail: f32, streak: f32, cap: f32) -> vec4<f32> {
    if (q.energy <= 0.0) {
        return vec4<f32>(0.0);
    }

    let e = params.eye.xyz;
    let in_front = params.lens.x <= 0.0 || dot(q.position - e, -e) <= dot(e, e);
    if (in_front && hidden(q.position)) {
        return vec4<f32>(0.0);
    }

    let speed = length(q.velocity);
    let dir = select(normalize(q.position), q.velocity / speed, speed > 1e-5);
    let end = q.position - dir * clamp(speed * streak, params.particle.z, max(cap, params.particle.z)) * tail;

    return seen(end + nearest_copy(q.position) - q.position);
}

const EYE_NEAR: vec2<f32> = vec2<f32>(0.012, 0.045);

const DEPTH_AT: f32 = 0.15;

const SIGHT_FADE: f32 = 0.45;

fn depth_weight(p: vec3<f32>) -> f32 {
    let sight = params.space.y;
    if (sight <= 0.0) {
        return 1.0;
    }
    let z = distance(p, params.eye.xyz);
    let near = smoothstep(EYE_NEAR.x, EYE_NEAR.y, z);
    let far = 1.0 - smoothstep(SIGHT_FADE * sight, sight, z);
    return near * far * DEPTH_AT / max(z, 0.25 * DEPTH_AT);
}

// How much brighter a strand is in the middle of a shaft.
const CAUSTIC: f32 = 1.6;

const SHIMMER_GRAIN: f32 = 70.0;
const SHIMMER_RATE: f32 = 3.0;

const STREAK_CAP: f32 = 0.008;
const SPARK_CAP: f32 = 0.03;
const MOTE_CAP: f32 = 0.015;
const RAIN_CAP: f32 = 0.07;
const RAIN_HUE: vec3<f32> = vec3<f32>(0.62, 0.7, 0.85);
const RAIN_FLASH: f32 = 6.0;
const RAIN_SHARE: f32 = 0.45;
const RAIN_DRIFT: vec2<f32> = vec2<f32>(0.05, 0.035);

// Showers through the wrapped world: whole waves across it so there's no seam, drifting so they pass.
fn shower(p: vec3<f32>) -> f32 {
    let t = params.eye.w;
    let a = sin(6.2831853 * (2.0 * p.x + RAIN_DRIFT.x * t)) * sin(6.2831853 * (p.z - RAIN_DRIFT.y * t) + 1.3);
    let b = sin(6.2831853 * (p.x + p.z + 0.5 * RAIN_DRIFT.y * t));
    return smoothstep(0.15, 0.7, 0.5 + 0.35 * a + 0.25 * b);
}

const NOWHERE: vec4<f32> = vec4<f32>(2.0, 2.0, 2.0, 1.0);

@vertex
fn vs(@builtin(vertex_index) vertex: u32) -> Out {
    var out: Out;
    let q = particles[vertex / 2u];
    let tail = f32(vertex % 2u);

    let head = place(q, 0.0, params.particle.y, STREAK_CAP);
    if (head.w <= 0.0) {
        out.clip = NOWHERE;
        out.colour = vec4<f32>(0.0);
        return out;
    }
    let at = place(q, tail, params.particle.y, STREAK_CAP);
    out.clip = params.view_projection * vec4<f32>(at.xyz, 1.0);
    out.layers = layers_at(out.clip.w);

    let roots = u32(params.scene.z);
    var heat = 0.0;
    var start = 1.0;
    if (roots == 0u) {
        heat = exp(-(length(q.position) - params.radius) / ROOT_REACH);
    } else if (roots == 1u || roots == 2u) {
        var near = 1e3;
        for (var i = 0u; i < params.emitter_count; i++) {
            near = min(near, distance(q.position, params.emitters[i].xyz));
        }
        if (roots == 1u) {
            heat = exp(-near / JET_ROOT_REACH);
        } else {
            start = smoothstep(0.0, OPEN_ROOT, near);
        }
    }

    var w = q.energy * fade_at(q.position) * params.particle.x * (1.0 - 0.6 * tail) * (1.0 + ROOT_GLOW * heat) * start * head.w;
    w *= depth_weight(at.xyz) * through_smoke(at.xyz);

    if (params.water.y > 0.0) {
        let floor = params.eye.y - params.water.x;
        w *= smoothstep(floor, floor + params.water.y, at.y);
    }

    // The shafts fall on what they cross: a strand inside one is lit by it.
    if (params.water.z > 0.0) {
        w *= 1.0 + CAUSTIC * params.water.z * shaft_light(at.xyz);
    }

    if (params.change.y > 0.0 && age_at(vertex / 2u) > params.change.x) {
        w *= max(1.0 - params.change.x / params.change.y, 0.0);
    }

    if (params.extra.y > 0.0) {
        w *= 1.0 + params.extra.y * exp(-age_at(vertex / 2u) / max(params.extra.z, 1e-3));
    }
    if (params.extra.x > 0.0) {
        let grain = noise(q.position * SHIMMER_GRAIN + vec3<f32>(0.0, params.eye.w * SHIMMER_RATE, 0.0));
        w *= max(1.0 + params.extra.x * (2.0 * grain - 1.0) * 1.6, 0.0);
    }

    if (params.pulse.z > 0.0 && (params.waves[0].y + params.waves[0].w + params.waves[1].y + params.waves[1].w) > 0.0) {
        w *= 1.0 + params.pulse.z * wave_at(vertex / 2u);
    }

    if (params.hand.z > 0.0) {
        let ndc = out.clip.xy / max(out.clip.w, 1e-6);
        let aspect = f32(params.size.x) / f32(params.size.y);
        let off = (vec2<f32>(0.5 + 0.5 * ndc.x, 0.5 - 0.5 * ndc.y) - params.hand.xy) * vec2<f32>(aspect, 1.0);
        let d = length(off) / params.hand.w;
        w *= 1.0 + HOVER_GLOW * params.hand.z * exp(-d * d);
    }

    var ab = unpack2x16float(q.colour);

    var burnt = 0.0;
    if (params.burn.x > 0.0) {
        let lit = burning(vertex / 2u, q.colour);
        burnt = min(lit.x, 1.6);
        var floor = params.burn.y;
        if (params.burn_look.z > 0.0) {
            floor *= exp(-age_at(vertex / 2u) / params.burn_look.z);
        }
        w *= floor + burnt;
        ab = lit.yz * mix(params.burn_look.x, 1.0, smoothstep(0.0, 0.6, burnt));
    }
    var hue = ramp(params.particle.w + ROOT_RAMP * heat + params.burn_look.y * burnt, ab);
    if (params.scene.y > 0.5) {
        let l = textureSampleLevel(light, filtered, q.position + 0.5, 0.0).xy;
        hue = lit_ink(ab, l, normalize(q.position - params.eye.xyz));
    }
    out.colour = vec4<f32>(hue * w, w);
    return out;
}

const BURN_EDGE: f32 = 0.25;

fn burning(i: u32, colour: u32) -> vec3<f32> {
    let age = age_at(i);
    let lifetime = max(u32(params.pulse.y), 1u);
    let jet = min((colour & 7u) | ((colour >> 16u) & 7u) << 3u, 63u);
    let cool = params.burn.x;

    let born = births[(i % lifetime) * 64u + jet];
    var heat = born.x * exp(-age / cool);

    var ab = unpack2x16float(colour);
    if (born.w > 0.5) {
        let now = params.bands[jet].xy;
        let keep = clamp(length(now) / max(length(born.yz), 1e-3), 0.0, 1.0);
        ab = now + (ab - born.yz) * keep;
    }
    for (var k = 0u; k < 4u; k++) {
        let hit = params.hits[jet * 4u + k];

        let then = age - hit.x;
        if (hit.y <= 0.0 || then < 0.0) {
            continue;
        }

        let since = hit.x - then / params.burn.z;
        let reach = hit.y * exp(-then / params.burn.w);
        let shape = select(exp(-since / cool), exp(-(since * params.burn.z / BURN_EDGE) * (since * params.burn.z / BURN_EDGE)), since < 0.0);
        let lit = reach * shape;
        if (lit > heat) {
            ab = mix(ab, hit.zw, lit / (lit + heat + 1e-4));
            heat = lit;
        }
    }
    return vec3<f32>(heat, ab);
}

const HOVER_GLOW: f32 = 0.8;

@vertex
fn vs_sparks(@builtin(vertex_index) vertex: u32) -> Out {
    var out: Out;
    let q = particles[vertex / 2u];
    let tail = f32(vertex % 2u);

    let head = place(q, 0.0, params.particle.y * params.sparks.y, SPARK_CAP);
    if (head.w <= 0.0) {
        out.clip = NOWHERE;
        out.colour = vec4<f32>(0.0);
        return out;
    }
    let at = place(q, tail, params.particle.y * params.sparks.y, SPARK_CAP);
    out.clip = params.view_projection * vec4<f32>(at.xyz, 1.0);
    out.layers = layers_at(out.clip.w);

    let w = q.energy * fade_at(q.position) * params.sparks.x * (1.0 - tail) * head.w * depth_weight(at.xyz) * through_smoke(at.xyz);
    let ab = unpack2x16float(q.colour);
    var hue = ramp(params.sparks.z, ab);
    if (params.scene.y > 0.5) {
        let l = textureSampleLevel(light, filtered, q.position + 0.5, 0.0).xy;
        hue = lit_ink(ab, l, normalize(q.position - params.eye.xyz));
    }
    out.colour = vec4<f32>(hue * w, w);
    return out;
}

@vertex
fn vs_motes(@builtin(vertex_index) vertex: u32) -> Out {
    var out: Out;
    let i = vertex / 2u;
    let q = particles[i];
    let tail = f32(vertex % 2u);

    let rain = params.motes.w > 0.5;
    let cap = select(MOTE_CAP, RAIN_CAP, rain);
    let head = place(q, 0.0, params.motes.z, cap);
    if (head.w <= 0.0) {
        out.clip = NOWHERE;
        out.colour = vec4<f32>(0.0);
        return out;
    }
    let at = place(q, tail, params.motes.z, cap);
    out.clip = params.view_projection * vec4<f32>(at.xyz, 1.0);
    out.layers = layers_at(out.clip.w);

    let r = f32(pcg3(vec3<u32>(i, 3u, 9u)).x >> 8u) / 16777216.0;
    let twinkle = 0.5 + 0.5 * sin(params.eye.w * (2.0 + 5.0 * r) + r * 40.0);
    var shine = 0.3 + params.motes.y * twinkle * twinkle;
    if (rain) {
        shine = (1.0 + RAIN_FLASH * params.bolt_from.w) * shower(q.position) * select(0.0, 1.0, r < RAIN_SHARE);
    }
    let w = q.energy * fade_at(q.position) * params.motes.x * shine * (1.0 - 0.7 * tail) * head.w * through_smoke(at.xyz);
    let l = textureSampleLevel(light, filtered, q.position + 0.5, 0.0).rgb;
    var hue = mix(vec3<f32>(0.9, 0.86, 0.8), l / max(max(l.r, max(l.g, l.b)), 1e-3), 0.65);
    if (rain) {
        hue = RAIN_HUE;
    }
    out.colour = vec4<f32>(hue * w, w);
    return out;
}

@fragment
fn fs(in: Out) -> @location(0) vec4<f32> {
    return in.colour;
}

struct Layered {
    @location(0) sharp: vec4<f32>,
    @location(1) near: vec4<f32>,
    @location(2) mid: vec4<f32>,
    @location(3) far: vec4<f32>,
}

@fragment
fn fs_layers(in: Out) -> Layered {
    return Layered(in.colour * in.layers.x, in.colour * in.layers.y, in.colour * in.layers.z, in.colour * in.layers.w);
}
