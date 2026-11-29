// The particles, added into the density image the march resolves. Each is
// a short line from where it is back along its velocity, far too faint to
// see alone: rgb its jet's colour at full hue times its weight, alpha the
// weight, so the image holds how many particles lie on each pixel and what
// colour they average to. Where a sheet of them is seen edge on or folds
// over itself the count climbs and the pixel lights; face on it stays a
// faint veil. A particle behind the sphere from the eye is left out.
//
// For lit smoke each particle is ink instead of light: its colour is its
// gas's ink lit by the light volume where it is, which the last frame's
// shadow pass left there, so the shading lags a frame behind the gas.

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
// How hot each jet's particles were born and its band's colour then, a row
// of 64 for each step of the ring: see `glow.rs`. Only the gas's own
// particles read it.
@group(0) @binding(4) var<storage, read> births: array<vec4<f32>>;

// How far from the sphere a jet's root stays hot, in sides. Up, a longer
// white stretch out of each vent; down, only the vent itself.
const ROOT_REACH: f32 = 0.025;
// How much more a particle weighs at the vent itself. Up, the roots blaze
// against the jets' bodies; down, a jet is as bright at its root as along.
const ROOT_GLOW: f32 = 2.0;
// How far up the ramp, towards white, a particle's colour goes at the vent.
const ROOT_RAMP: f32 = 0.6;
// How far a jet with no sphere behind it takes to fade in from its root, in
// sides. Up, the row's columns rise out of the dark softly; down, they
// start at a hard line.
const OPEN_ROOT: f32 = 0.05;
// How far from a ribbon's or a strand's root it stays hot, in sides, where
// roots are found by the nearest jet. Up, a longer white stretch out of the
// orb or the head; down, the jets go to their colour at once.
const JET_ROOT_REACH: f32 = 0.02;

// How wide a wave's band of gas is, in seconds of its age: the sim's own.
const WAVE_WIDTH: f32 = 0.12;

// Particle `i`'s age in seconds, from where the sim's ring stands.
fn age_at(i: u32) -> f32 {
    let ring = u32(params.pulse.x);
    let lifetime = max(u32(params.pulse.y), 1u);
    return f32((ring + lifetime - i % lifetime) % lifetime) / 60.0;
}

// How strongly the kicks' waves stand at particle `i`, by its age.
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
    // How much of the particle each depth-of-field layer takes: the sharp
    // one, then the near, middle and far blurs. The plain draw reads none.
    @location(1) layers: vec4<f32>,
}

// How a particle `depth` from the eye along its line of sight splits
// between the sharp layer and the three blurred ones: by its blur, a share
// to the two layers whose radii it falls between, so its light passes from
// one to the next as it moves and never jumps.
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

// Whether the sphere stands between the eye and p.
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

// Where a particle's end is drawn through the lens and how much of it, or a
// weight of 0 for a particle drawing nothing: dead, behind the sphere, or
// fallen into the hole.
fn place(q: Particle, tail: f32, streak: f32, cap: f32) -> vec4<f32> {
    if (q.energy <= 0.0) {
        return vec4<f32>(0.0);
    }
    // Without a lens, or in front of its plane, the sphere hides what's
    // behind it on a straight line; past the plane `seen` says.
    let e = params.eye.xyz;
    let in_front = params.lens.x <= 0.0 || dot(q.position - e, -e) <= dot(e, e);
    if (in_front && hidden(q.position)) {
        return vec4<f32>(0.0);
    }

    // A streak is never shorter than about a pixel, or a slow particle
    // would draw nothing at all, and never longer than `cap`, or the fast
    // gas at a root or racing into the hole draws long straight rays that
    // read as the edges of a solid.
    let speed = length(q.velocity);
    let dir = select(normalize(q.position), q.velocity / speed, speed > 1e-5);
    let end = q.position - dir * clamp(speed * streak, params.particle.z, max(cap, params.particle.z)) * tail;
    // Both ends move to the head's copy nearest the eye, so a streak is
    // never torn across the repeat.
    return seen(end + nearest_copy(q.position) - q.position);
}

// How near the eye inside the volume a particle fades out, from gone to
// full, in sides: closer, a line a hair from the eye would sweep across the
// whole frame.
const EYE_NEAR: vec2<f32> = vec2<f32>(0.012, 0.045);
// The distance from the eye at which a particle inside the volume weighs as
// it would anywhere: nearer it weighs more and further less, so a trace's
// brightness on the screen holds at any depth instead of piling up into the
// far ones, where its particles crowd onto fewer pixels.
const DEPTH_AT: f32 = 0.15;
// How far along the eye's sight the far traces start to fade, as a share of
// how far it sees.
const SIGHT_FADE: f32 = 0.45;

// How a particle at p weighs as the eye inside the volume sees it: by its
// depth, faded near the eye and towards how far the eye sees. 1 for an eye
// outside.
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

// How much the highs make a particle glint, by where it is: a fine grain of
// noise drifting along every line, so a fibre shimmers along its length.
const SHIMMER_GRAIN: f32 = 70.0;
const SHIMMER_RATE: f32 = 3.0;

// The longest a streak is drawn, in sides: a particle's, a spark's and a
// mote's. Up, fast gas draws rays; down, everything is dashes. A spark is
// meant to read as a streak, so it gets more.
const STREAK_CAP: f32 = 0.008;
const SPARK_CAP: f32 = 0.03;
const MOTE_CAP: f32 = 0.015;

const NOWHERE: vec4<f32> = vec4<f32>(2.0, 2.0, 2.0, 1.0);

@vertex
fn vs(@builtin(vertex_index) vertex: u32) -> Out {
    var out: Out;
    let q = particles[vertex / 2u];
    let tail = f32(vertex % 2u);

    // Off the screen: a dead particle, one behind the sphere, or one fallen
    // into the hole, draws nothing. Both ends are judged by the head, so a
    // streak isn't cut in half at the rim.
    let head = place(q, 0.0, params.particle.y, STREAK_CAP);
    if (head.w <= 0.0) {
        out.clip = NOWHERE;
        out.colour = vec4<f32>(0.0);
        return out;
    }
    let at = place(q, tail, params.particle.y, STREAK_CAP);
    out.clip = params.view_projection * vec4<f32>(at.xyz, 1.0);
    out.layers = layers_at(out.clip.w);

    // Near the sphere a jet is white-hot: the first stretch out of a vent
    // weighs more and takes its colour further up the ramp. With no sphere
    // to hide where they start, the row's jets fade in from their roots
    // instead of starting at full light.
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
    w *= depth_weight(at.xyz);
    // Particles from the scene before a change fade out, where the new
    // scene asks.
    if (params.change.y > 0.0 && age_at(vertex / 2u) > params.change.x) {
        w *= max(1.0 - params.change.x / params.change.y, 0.0);
    }
    // The newest particles burn: the head of a line still being laid.
    if (params.extra.y > 0.0) {
        w *= 1.0 + params.extra.y * exp(-age_at(vertex / 2u) / max(params.extra.z, 1e-3));
    }
    if (params.extra.x > 0.0) {
        let grain = noise(q.position * SHIMMER_GRAIN + vec3<f32>(0.0, params.eye.w * SHIMMER_RATE, 0.0));
        w *= max(1.0 + params.extra.x * (2.0 * grain - 1.0) * 1.6, 0.0);
    }
    // A kick's wave lights the gas it's passing on its way down the trail.
    if (params.pulse.z > 0.0 && (params.waves[0].y + params.waves[0].w + params.waves[1].y + params.waves[1].w) > 0.0) {
        w *= 1.0 + params.pulse.z * wave_at(vertex / 2u);
    }
    // A hovering pointer lights the gas round it a little, so the scene shows
    // it sees the pointer before anything is pressed.
    if (params.hand.z > 0.0) {
        let ndc = out.clip.xy / max(out.clip.w, 1e-6);
        let aspect = f32(params.size.x) / f32(params.size.y);
        let off = (vec2<f32>(0.5 + 0.5 * ndc.x, 0.5 - 0.5 * ndc.y) - params.hand.xy) * vec2<f32>(aspect, 1.0);
        let d = length(off) / params.hand.w;
        w *= 1.0 + HOVER_GLOW * params.hand.z * exp(-d * d);
    }

    var ab = unpack2x16float(q.colour);
    // Matter that keeps its birth heat: as bright as it's hot over the dim
    // of cold matter, its colour greying as it cools and climbing towards
    // white as it burns, and the colour of the hit that lit it last.
    var burnt = 0.0;
    if (params.burn.x > 0.0) {
        let lit = burning(vertex / 2u, q.colour);
        burnt = min(lit.x, 1.6);
        w *= params.burn.y + burnt;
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

// How far ahead of a hit's light the matter starts to catch it, in seconds
// of its age: the light's leading edge. Up, a soft dawn runs ahead of it;
// down, a hard front.
const BURN_EDGE: f32 = 0.25;

// How hot particle `i` is now, and its colour as Oklab's a and b: the heat
// it was born with, cooled by its age, or the light of one of its band's
// hits that has reached it, cooled since, whichever burns hotter, in that
// one's colour. A hit's light reaches matter as late as the matter was old
// when it struck, so it runs from the newest to the oldest.
fn burning(i: u32, colour: u32) -> vec3<f32> {
    let age = age_at(i);
    let lifetime = max(u32(params.pulse.y), 1u);
    let jet = min((colour & 7u) | ((colour >> 16u) & 7u) << 3u, 63u);
    let cool = params.burn.x;

    let born = births[(i % lifetime) * 64u + jet];
    var heat = born.x * exp(-age / cool);
    // Carried from its band's colour as it was laid to its band's colour
    // now, keeping how far its note walked it, so a new cover reaches old
    // matter. A row no glowing scene wrote, w 0, leaves it as it was.
    // The walk keeps as much of itself as the band keeps of its chroma, so
    // a grey cover takes old matter to grey and not to the last cover's
    // accent.
    var ab = unpack2x16float(colour);
    if (born.w > 0.5) {
        let now = params.bands[jet].xy;
        let keep = clamp(length(now) / max(length(born.yz), 1e-3), 0.0, 1.0);
        ab = now + (ab - born.yz) * keep;
    }
    for (var k = 0u; k < 4u; k++) {
        let hit = params.hits[jet * 4u + k];
        // How old the particle was when the hit struck: one born since was
        // born in its heat.
        let then = age - hit.x;
        if (hit.y <= 0.0 || then < 0.0) {
            continue;
        }

        // Seconds since the light passed it, negative while still coming.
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

// How much brighter the gas right under a hovering pointer is. Up, the
// pointer carries a lamp through the smoke; zero, a hover only stirs it.
const HOVER_GLOW: f32 = 0.8;

// A spark, from the sparks' buffer bound in the particles' place: a long
// thin streak back along its flight, weighing enough to show alone, hotter
// up the ramp than the gas it crosses.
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

    // The tail fades to nothing, so the streak tapers instead of ending.
    let w = q.energy * fade_at(q.position) * params.sparks.x * (1.0 - tail) * head.w * depth_weight(at.xyz);
    let ab = unpack2x16float(q.colour);
    var hue = ramp(params.sparks.z, ab);
    if (params.scene.y > 0.5) {
        let l = textureSampleLevel(light, filtered, q.position + 0.5, 0.0).xy;
        hue = lit_ink(ab, l, normalize(q.position - params.eye.xyz));
    }
    out.colour = vec4<f32>(hue * w, w);
    return out;
}

// A mote, from the motes' buffer bound in the particles' place: a short
// speck in the colour of the light where it drifts, twinkling on its own
// clock as the highs lift it.
@vertex
fn vs_motes(@builtin(vertex_index) vertex: u32) -> Out {
    var out: Out;
    let i = vertex / 2u;
    let q = particles[i];
    let tail = f32(vertex % 2u);

    let head = place(q, 0.0, params.motes.z, MOTE_CAP);
    if (head.w <= 0.0) {
        out.clip = NOWHERE;
        out.colour = vec4<f32>(0.0);
        return out;
    }
    let at = place(q, tail, params.motes.z, MOTE_CAP);
    out.clip = params.view_projection * vec4<f32>(at.xyz, 1.0);
    out.layers = layers_at(out.clip.w);

    let r = f32(pcg3(vec3<u32>(i, 3u, 9u)).x >> 8u) / 16777216.0;
    let twinkle = 0.5 + 0.5 * sin(params.eye.w * (2.0 + 5.0 * r) + r * 40.0);
    let w = q.energy * fade_at(q.position) * params.motes.x * (0.3 + params.motes.y * twinkle * twinkle) * (1.0 - 0.7 * tail) * head.w;
    let l = textureSampleLevel(light, filtered, q.position + 0.5, 0.0).rgb;
    let hue = mix(vec3<f32>(0.9, 0.86, 0.8), l / max(max(l.r, max(l.g, l.b)), 1e-3), 0.65);
    out.colour = vec4<f32>(hue * w, w);
    return out;
}

@fragment
fn fs(in: Out) -> @location(0) vec4<f32> {
    return in.colour;
}

// With depth of field the particle goes into four images at once, each
// taking its layer's share.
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
