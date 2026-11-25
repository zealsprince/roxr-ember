// The volume march, at the output's size. Reads smoke and the light volume,
// writes the HDR image (rgba16float, linear, alpha 1). Per pixel a ray
// through the unit cube, cut at the sphere: the smoke in front composites
// over the sphere's surface, or over the dark background where the ray
// misses it. Density absorbs and scatters the sphere's light, heat emits
// along the fire ramp. Each ray starts at a random fraction of a step, new
// every frame, so the steps show as grain instead of bands.

@group(0) @binding(0) var<uniform> params: Params;
@group(0) @binding(1) var smoke: texture_3d<f32>;
@group(0) @binding(2) var light: texture_3d<f32>;
@group(0) @binding(3) var filtered: sampler;
@group(0) @binding(4) var hdr: texture_storage_2d<rgba16float, write>;

// The heat below which gas stops glowing. Up, flames end sooner and
// cooling smoke stays grey; down, smoke keeps a red glow long after the
// flame, which over pale smoke reads pink.
const FLAME_FLOOR: f32 = 0.15;

// Enough for the cube's longest diagonal at a step a cell.
const MAX_STEPS: u32 = u32(1.75 / CELL) + 1u;

// Where a ray enters and leaves the unit cube, as distances along it.
fn cube(origin: vec3<f32>, dir: vec3<f32>) -> vec2<f32> {
    let inverse = 1.0 / dir;
    let a = (vec3<f32>(-0.5) - origin) * inverse;
    let b = (vec3<f32>(0.5) - origin) * inverse;
    let near = min(a, b);
    let far = max(a, b);
    return vec2<f32>(max(max(near.x, near.y), max(near.z, 0.0)), min(min(far.x, far.y), far.z));
}

// The distance to the sphere, or -1 for a miss.
fn sphere(origin: vec3<f32>, dir: vec3<f32>) -> f32 {
    let b = dot(origin, dir);
    let c = dot(origin, origin) - params.radius * params.radius;
    let h = b * b - c;
    if (h < 0.0) {
        return -1.0;
    }
    return -b - sqrt(h);
}

// Henyey-Greenstein, scaled so an even spread is 1.
fn forward(cosine: f32, g: f32) -> f32 {
    let g2 = g * g;
    return (1.0 - g2) / pow(1.0 + g2 - 2.0 * g * cosine, 1.5);
}

// The noise the sphere's threads are drawn from at the point facing n: x
// the coarse layer, y the fine one. Threads of light wound around its axis
// in a spiral, the equator swinging ahead of the poles and back so they
// shear as it spins.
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

    // Squeezed along the axis so the noise lies in streaks round it, then
    // warped so the streaks flow.
    let q = vec3<f32>(m.x * 1.4, m.y * 4.5, m.z * 1.4);
    let w = q * 0.9 + vec3<f32>(0.0, t * 0.3, 0.0);
    let warp = vec3<f32>(noise(w), noise(w + vec3<f32>(5.2, 1.3, -2.7)), noise(w + vec3<f32>(-3.1, 7.7, 2.0))) - 0.5;
    return vec2<f32>(fbm(q + warp * 0.9), fbm(q * 1.6 + warp * 1.4 + 17.0));
}

// The sphere's surface at n, seen along dir: the threads, brighter where the
// emitters face, a dark body with a dull red core showing between them, and
// a fresnel rim. `beside` is where the next pixel's ray meets the sphere.
fn surface(n: vec3<f32>, dir: vec3<f32>, beside: vec3<f32>) -> vec3<f32> {
    let here = pattern(n);

    // The threads are where the noise crosses its middle value, so they
    // stay lines however the noise flows. Where the spiral winds tight a
    // thread can come out thinner than a pixel and show as a broken bright
    // line, so each is at least as wide as its noise changes from this
    // pixel to the next, and dimmer by as much.
    let step = abs(pattern(beside) - here);
    let width = max(vec2<f32>(params.sphere.z), step);
    let a = (here - 0.5) / width;
    let strength = exp(-a * a) * params.sphere.z / width;
    let threads = strength.x + 0.5 * strength.y;

    // Tight lobes, capped: with six hot emitters wide ones would light the
    // whole body and the threads would drown.
    let lobes = min(emitter_lobes(n, 14.0), 1.5);
    let heat = threads * (0.5 + 0.9 * lobes) + 0.08 * lobes;
    let facing = max(dot(n, -dir), 0.0);

    let body = glow(0.3) * 0.025 * (0.3 + facing) + vec3<f32>(0.003, 0.002, 0.003);
    let lit = glow(0.45 + 0.6 * heat) * heat * params.sphere.x * (0.6 + 0.4 * facing);
    let rim = glow(0.65) * pow(1.0 - facing, 3.0) * params.sphere.y;
    return body + lit + rim;
}

// The faint glow of the lamp in clear air along the ray, from 0 to `far`:
// the inverse square from the centre integrated analytically.
fn haze(origin: vec3<f32>, dir: vec3<f32>, far: f32) -> vec3<f32> {
    let along = -dot(origin, dir);
    let closest = max(length(origin + dir * along), params.radius * 0.5);
    let swept = atan((far - along) / closest) - atan(-along / closest);
    let r2 = params.radius * params.radius;
    return params.lamp_colour.rgb * params.lamp * 0.012 * r2 / closest * swept;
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
    var behind = mix(vec3<f32>(0.0015, 0.0012, 0.0024), vec3<f32>(0.0045, 0.003, 0.006), uv.y);
    let hit = sphere(origin, dir);
    var span = cube(origin, dir);
    var far = 4.0;
    if (hit > 0.0) {
        span.y = min(span.y, hit);
        far = hit;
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
    let r2 = params.radius * params.radius;
    let lamp = params.lamp_colour.rgb * params.lamp;
    let sky = vec3<f32>(0.3, 0.42, 0.75) * params.lamp_colour.w;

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
            let s = smoke_at(smoke, filtered, p);
            if (s.r + s.g + s.b < 1e-4) {
                continue;
            }

            let l = textureSampleLevel(light, filtered, p + 0.5, 0.0);
            let d2 = dot(p, p);
            let reach = lamp * l.b * r2 / max(d2, r2) * params.flame.w;

            // Light leaves the centre along p: smoke between the eye and the
            // sphere scatters it forward and glows, smoke beside it less.
            let cosine = dot(p, -dir) * inverseSqrt(max(d2, 1e-6));
            let single = reach * l.r * forward(cosine, 0.15);
            // Light scattered more than once reaches further into the smoke
            // than the shadow says, and the softer shadow fakes it.
            let multiple = reach * sqrt(l.r) * 0.2;
            // The flames nearby light the smoke in their own colour.
            let firelight = fire(0.72) * l.a * params.flame.z;
            let scatter = (single + multiple + sky * l.g + firelight) * albedo;

            // Temperature runs to about 1.2 in a burst, and unburnt fuel at a
            // flame's base adds a little. No white or blue core: over a wide
            // burst facing the eye one reads as a flat pale patch.
            let heat = s.g + 0.3 * s.b;
            let flame = max(heat - FLAME_FLOOR, 0.0) / (1.0 - FLAME_FLOOR);
            let emit = fire(params.flame.y * heat) * pow(flame, params.flame.x) * params.shape.y;

            let extinction = s.r * sigma;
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

    let colour = light_sum + through * (behind + haze(origin, dir, far));
    let safe = clamp(finite(colour), vec3<f32>(0.0), vec3<f32>(params.bloom.w));
    textureStore(hdr, vec2<i32>(id.xy), vec4<f32>(safe, 1.0));
}
