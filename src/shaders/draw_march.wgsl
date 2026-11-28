// The volume march, at the output's size. Reads smoke and the light volume,
// writes the HDR image (rgba16float, linear, alpha 1). Per pixel a ray
// through the unit cube, cut at the sphere: the smoke in front composites
// over the sphere's surface, or over the dark background where the ray
// misses it. Density absorbs and scatters the vents' light, heat glows
// along the ramp in the gas's own colour. Each ray starts at a random
// fraction of a step, new every frame, so the steps show as grain instead
// of bands. The particles' light, resolved from their density image and
// its veil, is added over the result.

@group(0) @binding(0) var<uniform> params: Params;
@group(0) @binding(1) var smoke: texture_3d<f32>;
@group(0) @binding(2) var light: texture_3d<f32>;
@group(0) @binding(3) var filtered: sampler;
@group(0) @binding(4) var hdr: texture_storage_2d<rgba16float, write>;
@group(0) @binding(5) var density: texture_2d<f32>;
@group(0) @binding(6) var veil: texture_2d<f32>;
// Depth of field: the three out-of-focus layers' density at the output's
// size, which the knee reads, and each layer's light blurred at its own
// working size. Blank images while it's off.
@group(0) @binding(7) var near_layer: texture_2d<f32>;
@group(0) @binding(8) var mid_layer: texture_2d<f32>;
@group(0) @binding(9) var far_layer: texture_2d<f32>;
@group(0) @binding(10) var near_blur: texture_2d<f32>;
@group(0) @binding(11) var mid_blur: texture_2d<f32>;
@group(0) @binding(12) var far_blur: texture_2d<f32>;

// A layer's blurred light at uv through a cubic B-spline, from four
// bilinear taps. A quarter- or eighth-size image read bilinearly shows its
// texels as diamonds round a lone bright point; the spline leaves a round
// soft disc.
fn smooth_sample(image: texture_2d<f32>, uv: vec2<f32>) -> vec3<f32> {
    let size = vec2<f32>(textureDimensions(image));
    let p = uv * size - 0.5;
    let i = floor(p);
    let f = p - i;

    let w0 = (1.0 - f) * (1.0 - f) * (1.0 - f) / 6.0;
    let w1 = (4.0 - 6.0 * f * f + 3.0 * f * f * f) / 6.0;
    let w2 = (1.0 + 3.0 * f + 3.0 * f * f - 3.0 * f * f * f) / 6.0;
    let w3 = f * f * f / 6.0;
    let g0 = w0 + w1;
    let g1 = w2 + w3;
    let a = (i + 0.5 + w1 / g0 - 1.0) / size;
    let b = (i + 0.5 + w3 / g1 + 1.0) / size;

    return (textureSampleLevel(image, filtered, vec2<f32>(a.x, a.y), 0.0).rgb * g0.x
        + textureSampleLevel(image, filtered, vec2<f32>(b.x, a.y), 0.0).rgb * g1.x) * g0.y
        + (textureSampleLevel(image, filtered, vec2<f32>(a.x, b.y), 0.0).rgb * g0.x
        + textureSampleLevel(image, filtered, vec2<f32>(b.x, b.y), 0.0).rgb * g1.x) * g1.y;
}

// The heat below which gas stops glowing. Up, jets end sooner and their
// trails go dark; down, every wisp keeps a faint glow.
const FLAME_FLOOR: f32 = 0.06;

// Enough for the box's diagonal at the shortest step.
const MAX_STEPS: u32 = u32(3.47 * FADED / CELL) + 1u;

// The radius past which everything has faded out, in sides.
const FADED: f32 = 0.49;

// Where a ray enters and leaves the shape everything visible lies in, as
// distances along it: a ball for a round fade, so the cube's corners cost
// no steps, and the box itself for a boxy one. A miss is an empty span.
fn cube(origin: vec3<f32>, dir: vec3<f32>) -> vec2<f32> {
    if (params.fade.x > 2.0) {
        let inverse = 1.0 / dir;
        let a = (vec3<f32>(-FADED) - origin) * inverse;
        let b = (vec3<f32>(FADED) - origin) * inverse;
        let near = max(max(min(a.x, b.x), min(a.y, b.y)), min(a.z, b.z));
        let far = min(min(max(a.x, b.x), max(a.y, b.y)), max(a.z, b.z));
        return vec2<f32>(max(near, 0.0), far);
    }

    let b = dot(origin, dir);
    let h = b * b - (dot(origin, origin) - FADED * FADED);
    if (h < 0.0) {
        return vec2<f32>(1.0, 0.0);
    }
    let root = sqrt(h);
    return vec2<f32>(max(-b - root, 0.0), -b + root);
}

// The distance to the sphere, or -1 for a miss or no sphere.
fn sphere(origin: vec3<f32>, dir: vec3<f32>) -> f32 {
    if (params.radius <= 0.0) {
        return -1.0;
    }
    let b = dot(origin, dir);
    let c = dot(origin, origin) - params.radius * params.radius;
    let h = b * b - c;
    if (h < 0.0) {
        return -1.0;
    }
    return -b - sqrt(h);
}

// The noise the sphere's threads are drawn from at the point facing n: x
// the coarse layer, y the fine one. Threads wound round its axis in a
// spiral, the equator swinging ahead of the poles and back so they shear
// as it spins.
fn pattern(n: vec3<f32>) -> vec2<f32> {
    let t = params.eye.w;
    let band = 1.0 - n.y * n.y;
    // The shear has to swing, not grow: one that grows with the spin winds
    // the threads into rings finer than a pixel after a few minutes.
    let shear = 1.3 * sin(params.spin * 0.23 + t * 0.11);
    let turn = params.spin + band * shear + n.y * 2.4;
    let c = cos(turn);
    let s = sin(turn);
    let m = vec3<f32>(c * n.x - s * n.z, n.y, s * n.x + c * n.z);

    let q = vec3<f32>(m.x * 1.4, m.y * 4.5, m.z * 1.4);
    let w = q * 0.9 + vec3<f32>(0.0, t * 0.3, 0.0);
    let warp = vec3<f32>(noise(w), noise(w + vec3<f32>(5.2, 1.3, -2.7)), noise(w + vec3<f32>(-3.1, 7.7, 2.0))) - 0.5;
    return vec2<f32>(fbm(q + warp * 0.9), fbm(q * 1.6 + warp * 1.4 + 17.0));
}

// The sphere's surface at n, seen along dir: a near-black body lit by its
// own jets. Each vent is a hot spot in its jet's colour with a wider glow
// round it, faint threads carry that light a little way over the body, and
// a thin rim catches the jets behind. `beside` is where the next pixel's
// ray meets the sphere.
fn surface(n: vec3<f32>, dir: vec3<f32>, beside: vec3<f32>) -> vec3<f32> {
    let here = pattern(n);

    // The threads are where the noise crosses its middle value, so they
    // stay lines however the noise flows, and at least as wide as the
    // noise changes from this pixel to the next, dimmer by as much.
    let step = abs(pattern(beside) - here);
    let width = max(vec2<f32>(params.sphere.z), step);
    let a = (here - 0.5) / width;
    let strength = exp(-a * a) * params.sphere.z / width;
    let threads = strength.x + 0.5 * strength.y;

    let hot = vents(n, 160.0);
    let wide = vents(n, 10.0);
    let tint = wide.rgb / max(wide.w, 1e-4);
    let facing = max(dot(n, -dir), 0.0);

    let body = tint * 0.004 * (0.3 + facing) + vec3<f32>(0.0015);
    let vent = hot.rgb * params.flame.w + wide.rgb * 0.012;
    let lit = tint * threads * params.sphere.x * (0.15 + min(wide.w, 1.5));
    let rim = tint * pow(1.0 - facing, 4.0) * params.sphere.y * min(wide.w + 0.2, 1.0);

    // An orb burns by itself in the colour of where the music sits, like a
    // shell of plasma: a dim face, a bright rim where it turns away, its
    // threads as brighter seams, and a hot heart seen through the middle.
    if (params.scene.x > 0.0) {
        let glow = params.glow.rgb * params.scene.x;
        let face = glow * ORB_FACE;
        let edge = glow * pow(1.0 - facing, 2.0) * ORB_RIM;
        let seams = glow * threads * ORB_SEAMS;
        let heart = mix(glow, vec3<f32>(params.glow.w * params.strands.z), 0.5) * pow(facing, 10.0) * ORB_HEART;
        return face + edge + seams + heart + vent * 0.5;
    }
    return body + vent + lit + rim;
}

// Where the gas starts fading out towards the faces of a volume that
// repeats, in sides from its centre.
const SEAM: f32 = 0.44;

// Glowing gas along a ray over `span`, front to back, adding to `light_sum`
// what reaches the eye and taking from `through` what it absorbs.
fn glow_march(origin: vec3<f32>, dir: vec3<f32>, span: vec2<f32>, jitter: f32, light_sum: ptr<function, vec3<f32>>, through: ptr<function, f32>) {
    let step = params.sphere.w;
    let sigma = params.shape.x;
    let albedo = params.shape.w;
    let count = min(u32(ceil((span.y - span.x) / step)), MAX_STEPS);

    for (var i = 0u; i < count; i++) {
        let t = span.x + (f32(i) + jitter) * step;
        if (t >= span.y || *through < 0.004) {
            break;
        }
        // Inside a volume that repeats, the gas is read at the copy in the
        // cube, and fades out towards its faces so where the copies meet
        // never shows as a cut.
        let unwrapped = origin + dir * t;
        let p = wrapped(unwrapped);
        var seam = 1.0;
        if (params.space.x > 0.0) {
            seam = 1.0 - smoothstep(SEAM, 0.5, max(abs(p.x), max(abs(p.y), abs(p.z))));
        }
        // Gas close to the eye fades out: there the grid's cells are wider
        // than a hand and a jet aimed at the camera would fill the frame
        // with a flat smear. The particles stay sharp there.
        let near = smoothstep(params.space.z, params.space.w, distance(unwrapped, params.eye.xyz)) * seam;
        let s = smoke_at(smoke, filtered, p) * vec4<f32>(vec2<f32>(near), 1.0, 1.0);
        if (s.x + s.y < 1e-4) {
            continue;
        }

        let l = textureSampleLevel(light, filtered, p + 0.5, 0.0);

        // The vents light the smoke round them in their colours, and glowing
        // gas lights its neighbours in its own.
        let scatter = (l.rgb * params.shape.z + ramp(0.6, s.zw) * l.a * params.flame.z) * albedo;

        let flame = max(s.y - FLAME_FLOOR, 0.0) / (1.0 - FLAME_FLOOR);
        let emit = ramp(params.flame.y * s.y, s.zw) * pow(flame, params.flame.x) * params.shape.y;

        let extinction = s.x * sigma;
        let source = extinction * scatter + emit;
        let passed = exp(-extinction * step);
        // The source integrated over the step against its own absorption.
        let gathered = select(source * step, source * (1.0 - passed) / extinction, extinction > 1e-4);
        *light_sum += *through * gathered;
        *through *= passed;
    }
}

// The hole's throat along a ray that falls into it: dim arms of gas winding
// in towards the middle and going dark there, in the colours of the jets
// round that side, turning slowly. Soft and curved all over, so close up
// it's gas falling in and not a picture with edges.
fn throat(origin: vec3<f32>, dir: vec3<f32>) -> vec3<f32> {
    let m = origin + dir * max(-dot(origin, dir), 0.0);
    let b = length(m);
    let x = clamp(b / params.radius, 0.0, 1.0);

    // Round the line of sight: an angle, and arms that wind tighter towards
    // the middle and turn with the clock and the music's phase. The angle is
    // measured from the screen's right, which every ray in a frame shares
    // and which moves only as the camera does. Measured from the world's up,
    // swapped for its x where a ray ran steep, the arms broke along a
    // straight seam across the hole whenever the tumble looked down at it.
    let c0 = params.inverse_view_projection * vec4<f32>(0.0, 0.0, 0.0, 1.0);
    let c1 = params.inverse_view_projection * vec4<f32>(1.0, 0.0, 0.0, 1.0);
    let right = c1.xyz / c1.w - c0.xyz / c0.w;
    let a1 = normalize(right - dir * dot(right, dir));
    let a2 = cross(dir, a1);
    let angle = atan2(dot(m, a2), dot(m, a1));
    let wind = angle + THROAT_WIND * log(max(x, 0.03)) - params.eye.w * THROAT_TURN - 0.3 * params.spin;
    let wisps = fbm(m / params.radius * 2.5 + vec3<f32>(params.eye.w * 0.15));
    let arms = pow(0.5 + 0.5 * cos(THROAT_ARMS * wind + 3.0 * wisps), 2.0);

    let tint = vents(m / max(b, 1e-5), 2.0);
    let colour = tint.rgb / max(max(tint.r, max(tint.g, tint.b)), 1e-4);
    return colour * arms * x * x * (1.0 - smoothstep(0.9, 1.0, x)) * params.lens.z * (0.6 + params.level);
}

// How many arms fall down the throat, how tightly they wind, in radians a
// halving of the distance to the middle, and how fast they turn, radians a
// second. Up on the winding, the arms coil like a whirlpool; down, they fall
// nearly straight in.
const THROAT_ARMS: f32 = 3.0;
const THROAT_WIND: f32 = 2.2;
const THROAT_TURN: f32 = 0.35;

// How wide the photon ring is, in sides, before it's widened to a pixel.
// Up, a soft halo round the hole; down, a hairline.
const PHOTON_WIDTH: f32 = 0.0025;

// The photon ring round the hole: light that has wound round it, a thin
// circle just outside its rim in the colours of the jets nearest that side.
fn photon(origin: vec3<f32>, dir: vec3<f32>, ndc: vec2<f32>) -> vec3<f32> {
    let nearest = -dot(origin, dir);
    if (nearest <= 0.0) {
        return vec3<f32>(0.0);
    }
    let m = origin + dir * nearest;
    let b = length(m);

    let up = params.inverse_view_projection * vec4<f32>(ndc + vec2<f32>(0.0, 2.0 / f32(params.size.y)), 0.0, 1.0);
    let pixel = length(normalize(up.xyz / up.w - origin) - dir) * nearest;
    let width = max(PHOTON_WIDTH, 1.2 * pixel);
    let a = (b - params.radius * 1.04) / width;
    let ring = exp(-a * a) * PHOTON_WIDTH / width;

    let tint = vents(m / max(b, 1e-5), 3.0);
    let colour = tint.rgb / max(max(tint.r, max(tint.g, tint.b)), 1e-4);
    return colour * ring * params.lens.w;
}

// The meter's bars along a ray: the light they give it. A bar is a column of
// glowing gas inside its own smoke, not a solid: soft across, lit in
// segments up to its band's level with dim gaps between, a hotter core
// down its middle, and flickering with its band. It hides nothing behind
// it, and the smoke in front dims it as it dims any gas.
fn meter(origin: vec3<f32>, dir: vec3<f32>) -> vec3<f32> {
    let floor_y = params.bars.x;
    let half = params.bars.y;
    let segment = params.bars.z;
    let flat = dir.xz;
    let flat2 = dot(flat, flat);
    if (flat2 < 1e-6) {
        return vec3<f32>(0.0);
    }

    var light = vec3<f32>(0.0);
    for (var i = 0u; i < params.emitter_count; i++) {
        let e = params.emitters[i];

        // Where the ray passes nearest the bar's upright axis, and how far
        // off it, in the bar's soft widths.
        let t = dot(e.xz - origin.xz, flat) / flat2;
        if (t <= 0.0) {
            continue;
        }
        let miss = length(origin.xz + flat * t - e.xz) / (half * BAR_SOFT);
        let body = exp(-miss * miss);
        if (body < 1e-3) {
            continue;
        }

        // Up the bar: its segments, lit up to its root at the top with the
        // highest the hottest, fading in off the floor.
        let y = origin.y + dir.y * t - floor_y;
        let top = e.y - floor_y;
        let cell = fract(y / segment);
        let rung = smoothstep(0.04, 0.3, cell) * (1.0 - smoothstep(0.7, 0.96, cell));
        let seg = BAR_GAP_GLOW + (1.0 - BAR_GAP_GLOW) * rung;
        let below = 1.0 - smoothstep(top - 0.5 * segment, top + 0.3 * segment, y);
        let floor_in = smoothstep(-0.5 * segment, 0.6 * segment, y);
        let peak = smoothstep(top - 2.0 * segment, top, y);

        // Each bar flickers on its own, faster and deeper the louder its band.
        let energy = min(e.w, 1.5);
        let flutter = noise(vec3<f32>(params.eye.w * (4.0 + 6.0 * energy), f32(i) * 7.3, y * 40.0));
        let flicker = 1.0 - BAR_FLICKER * energy * flutter;

        let colour = params.colours[i].rgb;
        let core = exp(-miss * miss * 6.0);
        let lit = seg * below * floor_in * (0.45 + 0.55 * peak) * flicker * params.bars.w * (0.35 + 0.65 * min(energy, 1.0));
        light += (colour * body + mix(colour, vec3<f32>(1.0), 0.5) * core * BAR_CORE) * lit;

        // The glass the bar stands in, up to full, dim: the meter at rest.
        let full = segment * BAR_STEPS;
        light += colour * body * BAR_GLASS * floor_in * (1.0 - smoothstep(full - segment, full, y));
    }
    return light;
}

// How many segments a bar stands at most, its glass's full height. And how
// bright the unlit glass is against the lit segments. Up, the whole meter
// shows dimly at rest; zero, only what's lit.
const BAR_STEPS: f32 = 9.0;
const BAR_GLASS: f32 = 0.02;
// How soft a bar's sides are, as a multiple of its half width. Up, the bars
// melt into their smoke; down, they harden towards blocks.
const BAR_SOFT: f32 = 0.85;
// How bright a gap between segments glows against a lit segment. Up, the
// bar reads as one column of light; down, the rungs stand apart.
const BAR_GAP_GLOW: f32 = 0.35;
// How much brighter a bar's core burns, going half towards white. Up, each
// bar has a white-hot filament; zero, it's one colour across.
const BAR_CORE: f32 = 0.8;
// How deep a loud bar flickers, 0..1. Up, the lit segments sputter like
// flame; zero, they hold steady.
const BAR_FLICKER: f32 = 0.35;

// How deep the sphere's limb prints against its middle, 0..1. Down, it
// prints as a bowl, pale at the rim and deep in the middle; at 1, flat.
const BODY_RIM: f32 = 0.5;

// How bright the orb's face is, against the colour it burns. Up, it's a
// solid ball of light; down, a dark glass the rim and seams draw.
const ORB_FACE: f32 = 0.22;
// How bright its rim is. Up, a hard ring of light round it.
const ORB_RIM: f32 = 1.8;
// How much brighter its threads burn than its face. Up, it's veined with
// plasma; down, it's smooth.
const ORB_SEAMS: f32 = 1.6;
// How bright the hot heart seen through its middle is, going half towards
// white.
const ORB_HEART: f32 = 1.4;

// The head's core: how bright the ball itself burns and how far its halo
// spreads as a multiple of its radius. Up on the halo, a soft glow round
// the head; down, a hard spark.
const CORE_HOT: f32 = 6.0;
const CORE_HALO: f32 = 2.5;
const CORE_HALO_GLOW: f32 = 0.25;

// The head's core along a ray: a ball of light at the focus, white at its
// heart and its colour outside, with a halo round it. Light, so nothing
// hides it but the frame.
fn core(origin: vec3<f32>, dir: vec3<f32>) -> vec3<f32> {
    let to = params.focus.xyz - origin;
    let along = dot(to, dir);
    if (along <= 0.0) {
        return vec3<f32>(0.0);
    }

    let r = params.focus.w;
    let miss = length(to - dir * along) / r;
    let ball = 1.0 - smoothstep(0.4, 1.0, miss);
    let halo = exp(-miss * miss / (CORE_HALO * CORE_HALO)) * CORE_HALO_GLOW + 0.02 / (1.0 + miss * miss);
    let hot = mix(params.glow.rgb, vec3<f32>(params.glow.w), 0.7);
    return (hot * ball * CORE_HOT + params.glow.rgb * halo) * params.scene.w;
}

// Lit smoke along a ray, front to back: each step's ink lit by the light
// volume's key light and ambient occlusion, absorbing what's behind it.
// Returns the light gathered in rgb and what passes through in a.
fn lit_march(origin: vec3<f32>, dir: vec3<f32>, span: vec2<f32>, jitter: f32) -> vec4<f32> {
    let step = params.sphere.w;
    let sigma = params.shape.x;
    var gathered = vec3<f32>(0.0);
    var through = 1.0;

    let count = min(u32(ceil((span.y - span.x) / step)), MAX_STEPS);
    for (var i = 0u; i < count; i++) {
        let t = span.x + (f32(i) + jitter) * step;
        if (t >= span.y) {
            break;
        }
        let p = origin + dir * t;
        let s = smoke_at(smoke, filtered, p);
        let density = ink_density(s.x);
        if (density < 1e-4) {
            continue;
        }

        let l = textureSampleLevel(light, filtered, p + 0.5, 0.0).xy;
        let passed = exp(-density * sigma * step);
        gathered += through * (1.0 - passed) * lit_ink(s.zw, l, dir);
        through *= passed;

        if (through < 0.004) {
            break;
        }
    }
    return vec4<f32>(gathered, through);
}

// The density image over a 3x3 tent round a pixel, so one particle spreads
// over its neighbours and reads as glow instead of a dot.
fn tent(pixel: vec2<i32>) -> vec4<f32> {
    let last = vec2<i32>(params.size) - 1;
    var sum = vec4<f32>(0.0);
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let w = f32((2 - abs(x)) * (2 - abs(y)));
            sum += textureLoad(density, clamp(pixel + vec2<i32>(x, y), vec2<i32>(0), last), 0) * w;
        }
    }
    return sum / 16.0;
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    if (id.x >= params.size.x || id.y >= params.size.y) {
        return;
    }

    // Top row first, as rox reads the slot.
    let uv = (vec2<f32>(id.xy) + 0.5) / vec2<f32>(params.size);
    let ndc = vec2<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0);
    let near = params.inverse_view_projection * vec4<f32>(ndc, 0.0, 1.0);
    let origin = params.eye.xyz;
    let dir = normalize(near.xyz / near.w - origin);

    // What the ray ends on: the sphere, or the dark behind everything.
    var behind = mix(params.back[0].rgb, params.back[1].rgb, uv.y);
    var hit = sphere(origin, dir);
    var span = cube(origin, dir);
    if (params.space.x > 0.0) {
        span = vec2<f32>(0.0, params.space.y);
    }
    var bars = vec3<f32>(0.0);
    if (params.bars.w > 0.0) {
        bars = meter(origin, dir);
    }
    // Through a lens the sphere is a hole, ending every ray that passes
    // inside its rim, and a void: nothing on it but the photon ring round
    // its edge, which `photon` adds.
    // The gas in front of it is marched only to its skin: past that the
    // grid's sphere is sampled from its shell along each ray, which drew
    // the shell's gas as wedges converging on the middle of the hole.
    let skin = hit;
    if (params.lens.x > 0.0) {
        let miss = length(origin + dir * max(-dot(origin, dir), 0.0));
        hit = select(-1.0, -dot(origin, dir), miss < params.radius && -dot(origin, dir) > 0.0);
    }
    if (hit > 0.0) {
        span.y = min(span.y, select(hit, skin, params.lens.x > 0.0 && skin > 0.0));
        // The next pixel up's ray, for how fast the threads change.
        let up = params.inverse_view_projection * vec4<f32>(ndc + vec2<f32>(0.0, 2.0 / f32(params.size.y)), 0.0, 1.0);
        let next = normalize(up.xyz / up.w - origin);
        let n = normalize(origin + dir * hit);
        let next_hit = sphere(origin, next);
        let beside = select(n, normalize(origin + next * next_hit), next_hit > 0.0);
        behind = surface(n, dir, beside);
        if (params.lens.x > 0.0) {
            behind = throat(origin, dir);
        }
    }

    let step = params.sphere.w;
    let sigma = params.shape.x;
    let albedo = params.shape.w;

    var light_sum = vec3<f32>(0.0);
    var through = 1.0;
    let lit = params.scene.y > 0.5;
    if (lit && span.y > span.x) {
        let ink = lit_march(origin, dir, span, white(id.xy, params.frame));
        light_sum = ink.rgb;
        through = ink.a;
    } else if (params.lens.x > 0.0 && span.y > span.x) {
        // Through the lens the ray runs straight to where it passes nearest
        // the hole, bends towards it there, and runs on from that point. One
        // passing inside the rim falls in and ends at the void.
        let jitter = white(id.xy, params.frame);
        let nearest = -dot(origin, dir);
        let m = origin + dir * nearest;
        let b = length(m);
        if (nearest <= span.x || nearest >= span.y || b < params.radius) {
            glow_march(origin, dir, span, jitter, &light_sum, &through);
        } else {
            glow_march(origin, dir, vec2<f32>(span.x, nearest), jitter, &light_sum, &through);
            let bend = params.lens.x / b;
            let bent = normalize(dir * cos(bend) - (m / b) * sin(bend));
            let rest = cube(m, bent);
            glow_march(m, bent, vec2<f32>(0.0, rest.y), jitter, &light_sum, &through);
        }
    } else if (span.y > span.x) {
        glow_march(origin, dir, span, white(id.xy, params.frame), &light_sum, &through);
    }

    // The particles' light, from how densely they lie on this pixel: their
    // average colour times their count, burning towards white where the
    // count runs past the resolve's knee, and the blurred count as a veil
    // round them. They're light in the gas, so the smoke doesn't hide
    // them, and the sphere already left out the ones behind it.
    let d = tent(vec2<i32>(id.xy));
    let count = d.a;
    let hue = d.rgb / max(count, 1e-5);
    var shine = strand_shine(count);
    var white = strand_white(count);

    // With depth of field the sharp particles here are only some of those
    // on the pixel: the knee and the white read all of them, and the sharp
    // ones take their share of the light, so moving a particle between the
    // layers never changes how much light it gives.
    // In a picture taller than the lean height the sharp ones keep their
    // own knee, which saves reading the three layers at every pixel.
    var defocused = vec3<f32>(0.0);
    if (params.dof.w > 0.0) {
        if (params.dof.w < 1.5) {
            let pixel = vec2<i32>(id.xy);
            let mass = count + textureLoad(near_layer, pixel, 0).a + textureLoad(mid_layer, pixel, 0).a + textureLoad(far_layer, pixel, 0).a;
            let share = count / max(mass, 1e-5);
            shine = strand_shine(mass) * share;
            white = strand_white(mass) * share;
        }
        defocused = smooth_sample(near_blur, uv) + smooth_sample(mid_blur, uv) + smooth_sample(far_blur, uv);
    }
    let haze = textureSampleLevel(veil, filtered, uv, 0.0).rgb;

    if (params.lens.x > 0.0) {
        light_sum += photon(origin, dir, ndc);
    }

    var colour = vec3<f32>(0.0);
    if (lit) {
        // Ink particles cover what's behind them by how densely they lie,
        // in their own lit colour: they're the fine edges of the plumes the
        // grid is too coarse to hold. They aren't sorted against the grid's
        // ink, so a sheet deep inside a plume, lit dark by the plume's own
        // shadow, would paint over its lit face as a thin dark arc. Where
        // the grid's ink already hides what's behind it, they're hidden as
        // much; at a plume's thin edges, where they belong, they show whole.
        let cover = (1.0 - exp(-count * params.ink.z)) * through;
        colour = mix(light_sum + through * behind, hue, cover);
    } else {
        var particles = (hue * shine + vec3<f32>(white)) * params.resolve.x + haze * params.resolve.w;
        if (params.dof.w > 0.0) {
            particles += defocused * params.resolve.x;
        }
        colour = light_sum + through * behind + particles + bars * (0.4 + 0.6 * through);
        if (params.scene.w > 0.0) {
            colour += core(origin, dir);
        }
    }
    // Alpha says how much of the pixel the sphere's body covers, for the
    // print, which inks the body in. Thin gas in front of it doesn't thin the
    // ink: its own light prints over it. The limb is covered by how far
    // inside it the ray passes, in pixels, so it prints smooth.
    var body = 0.0;
    if (params.radius > 0.0) {
        let up = params.inverse_view_projection * vec4<f32>(ndc + vec2<f32>(0.0, 2.0 / f32(params.size.y)), 0.0, 1.0);
        let pixel = length(normalize(up.xyz / up.w - origin) - dir);
        let b = dot(origin, dir);
        let miss = sqrt(max(dot(origin, origin) - b * b, 0.0));
        if (b < 0.0) {
            // Covered at the limb by how far inside it the ray passes, and
            // deeper towards the middle, so the print can shade it as a
            // bowl sunk in the page and not a flat disc.
            let cover = clamp(0.5 + (params.radius - miss) / max(pixel * -b, 1e-6), 0.0, 1.0);
            let r = min(miss / params.radius, 1.0);
            body = cover * (BODY_RIM + (1.0 - BODY_RIM) * (1.0 - r * r));
        }
    }
    let safe = clamp(finite(colour), vec3<f32>(0.0), vec3<f32>(params.bloom.w));
    textureStore(hdr, vec2<i32>(id.xy), vec4<f32>(safe, body));
}
