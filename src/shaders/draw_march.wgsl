// The volume march, at the output's size. Reads smoke and the light volume,
// writes the HDR image (rgba16float, linear, alpha 1). Per pixel a ray
// through the unit cube, cut at the sphere: the smoke in front composites
// over the sphere's surface, or over the dark background where the ray
// misses it. Density absorbs and scatters the vents' light, heat glows
// along the ramp in the gas's own colour. Each ray starts at a random
// fraction of a step, new every frame, so the steps show as grain instead
// of bands. The particles are added over this afterwards.

@group(0) @binding(0) var<uniform> params: Params;
@group(0) @binding(1) var smoke: texture_3d<f32>;
@group(0) @binding(2) var light: texture_3d<f32>;
@group(0) @binding(3) var filtered: sampler;
@group(0) @binding(4) var hdr: texture_storage_2d<rgba16float, write>;

// The heat below which gas stops glowing. Up, jets end sooner and their
// trails go dark; down, every wisp keeps a faint glow.
const FLAME_FLOOR: f32 = 0.06;

// How close to the eye the gas fades out, from gone to full, in sides.
const NEAR: vec2<f32> = vec2<f32>(0.4, 0.62);

// Enough for the ball's diameter at the shortest step.
const MAX_STEPS: u32 = u32(2.0 * FADED / CELL) + 1u;

// The radius past which everything has faded out, in sides.
const FADED: f32 = 0.49;

// Where a ray enters and leaves the ball everything visible lies in, as
// distances along it: the cube's corners hold nothing, so no step is spent
// there. A miss is an empty span.
fn cube(origin: vec3<f32>, dir: vec3<f32>) -> vec2<f32> {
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
    return body + vent + lit + rim;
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
    let hit = sphere(origin, dir);
    var span = cube(origin, dir);
    if (hit > 0.0) {
        span.y = min(span.y, hit);
        // The next pixel up's ray, for how fast the threads change.
        let up = params.inverse_view_projection * vec4<f32>(ndc + vec2<f32>(0.0, 2.0 / f32(params.size.y)), 0.0, 1.0);
        let next = normalize(up.xyz / up.w - origin);
        let n = normalize(origin + dir * hit);
        let next_hit = sphere(origin, next);
        let beside = select(n, normalize(origin + next * next_hit), next_hit > 0.0);
        behind = surface(n, dir, beside);
    }

    let step = params.sphere.w;
    let sigma = params.shape.x;
    let albedo = params.shape.w;

    var light_sum = vec3<f32>(0.0);
    var through = 1.0;
    if (span.y > span.x) {
        let count = min(u32(ceil((span.y - span.x) / step)), MAX_STEPS);
        let jitter = white(id.xy, params.frame);

        for (var i = 0u; i < count; i++) {
            let t = span.x + (f32(i) + jitter) * step;
            if (t >= span.y) {
                break;
            }
            let p = origin + dir * t;
            // Gas close to the eye fades out: there the grid's cells are
            // wider than a hand and a jet aimed at the camera would fill
            // the frame with a flat smear. The particles stay sharp there.
            let s = smoke_at(smoke, filtered, p) * vec4<f32>(vec2<f32>(smoothstep(NEAR.x, NEAR.y, t)), 1.0, 1.0);
            if (s.x + s.y < 1e-4) {
                continue;
            }

            let l = textureSampleLevel(light, filtered, p + 0.5, 0.0);

            // The vents light the smoke round them in their colours, and
            // glowing gas lights its neighbours in its own.
            let scatter = (l.rgb * params.shape.z + ramp(0.6, s.zw) * l.a * params.flame.z) * albedo;

            let flame = max(s.y - FLAME_FLOOR, 0.0) / (1.0 - FLAME_FLOOR);
            let emit = ramp(params.flame.y * s.y, s.zw) * pow(flame, params.flame.x) * params.shape.y;

            let extinction = s.x * sigma;
            let source = extinction * scatter + emit;
            let passed = exp(-extinction * step);
            // The source integrated over the step against its own absorption.
            let gathered = select(source * step, source * (1.0 - passed) / extinction, extinction > 1e-4);
            light_sum += through * gathered;
            through *= passed;

            if (through < 0.004) {
                break;
            }
        }
    }

    let colour = light_sum + through * behind;
    let safe = clamp(finite(colour), vec3<f32>(0.0), vec3<f32>(params.bloom.w));
    textureStore(hdr, vec2<i32>(id.xy), vec4<f32>(safe, 1.0));
}
