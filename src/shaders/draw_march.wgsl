@group(0) @binding(0) var<uniform> params: Params;
@group(0) @binding(1) var smoke: texture_3d<f32>;
@group(0) @binding(2) var light: texture_3d<f32>;
@group(0) @binding(3) var filtered: sampler;
@group(0) @binding(4) var hdr: texture_storage_2d<rgba16float, write>;
@group(0) @binding(5) var density: texture_2d<f32>;
@group(0) @binding(6) var veil: texture_2d<f32>;

@group(0) @binding(7) var near_layer: texture_2d<f32>;
@group(0) @binding(8) var mid_layer: texture_2d<f32>;
@group(0) @binding(9) var far_layer: texture_2d<f32>;
@group(0) @binding(10) var near_blur: texture_2d<f32>;
@group(0) @binding(11) var mid_blur: texture_2d<f32>;
@group(0) @binding(12) var far_blur: texture_2d<f32>;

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

const FLAME_FLOOR: f32 = 0.06;

const MAX_STEPS: u32 = u32(3.47 * FADED / CELL) + 1u;

const FADED: f32 = 0.49;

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

fn pattern(n: vec3<f32>) -> vec2<f32> {
    let t = params.eye.w;
    let band = 1.0 - n.y * n.y;
    // The shear has to swing, not grow: a growing one winds the threads finer than a pixel within minutes.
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

fn surface(n: vec3<f32>, dir: vec3<f32>, beside: vec3<f32>) -> vec3<f32> {
    let here = pattern(n);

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

    if (params.scene.x > 0.0) {
        let glow = params.glow.rgb * params.scene.x;

        let current = smoothstep(0.3, 0.75, here.x) * (0.65 + 0.35 * here.y);

        let right = screen_right(dir);
        let key = normalize(-dir * ORB_KEY_FRONT + cross(right, dir) * ORB_KEY_UP - right * ORB_KEY_LEFT);
        let shade = max(dot(n, key) * (1.0 - ORB_WRAP) + ORB_WRAP, 0.0);

        let body = glow * shade * (ORB_LANE + (1.0 - ORB_LANE) * current) * ORB_FACE;
        let ribbons = wide.rgb * ORB_RIBBON_LIGHT * (0.4 + 0.6 * current);
        let half_way = normalize(key - dir);
        let sheen = mix(glow, vec3<f32>(params.glow.w * params.scene.x), 0.5) * pow(max(dot(n, half_way), 0.0), ORB_SHEEN.x) * ORB_SHEEN.y;
        let edge = glow * pow(1.0 - facing, 3.0) * ORB_RIM;
        let seams = glow * threads * ORB_SEAMS;
        let burn = 0.35 + params.level + params.flash;
        let heart = glow * pow(facing, 2.0) * current * current * burn * ORB_HEART;
        return body + sheen + ribbons + edge + seams + heart + vent * 0.5;
    }
    return body + vent + lit + rim;
}

const SEAM: f32 = 0.44;

const SMOKE_TAPS: u32 = 5u;
const SMOKE_REACH: f32 = 0.018;

const SMOKE_BODY: f32 = 0.25;
const SMOKE_OPEN: f32 = 0.35;

const SMOKE_EDGE: vec2<f32> = vec2<f32>(0.1, 0.28);

fn smoke_shade(p: vec3<f32>) -> f32 {
    var depth = 0.0;
    for (var k = 1u; k <= SMOKE_TAPS; k++) {
        let q = wrapped(p + params.smoke_light.xyz * (f32(k) * SMOKE_REACH));
        depth += edged(smoke_at(smoke, filtered, q).x);
    }
    return exp(-depth * SMOKE_REACH * params.smoke.z);
}

// A threshold on the density, as ink has: without it the smoke is a wash with no edge to light.
fn edged(density: f32) -> f32 {
    return density * smoothstep(SMOKE_EDGE.x, SMOKE_EDGE.y, density);
}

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

        let unwrapped = origin + dir * t;
        let p = wrapped(unwrapped);
        var seam = 1.0;
        if (params.space.x > 0.0) {
            seam = 1.0 - smoothstep(SEAM, 0.5, max(abs(p.x), max(abs(p.y), abs(p.z))));
        }

        let near = smoothstep(params.space.z, params.space.w, distance(unwrapped, params.eye.xyz)) * seam;
        let s = smoke_at(smoke, filtered, p) * vec4<f32>(vec2<f32>(near), 1.0, 1.0);
        if (s.x + s.y < 1e-4) {
            continue;
        }

        let l = textureSampleLevel(light, filtered, p + 0.5, 0.0);

        var scatter = (l.rgb * params.shape.z + ramp(0.6, s.zw) * l.a * params.flame.z) * albedo;
        var extinction = s.x * sigma;
        if (params.smoke.x > 0.0) {
            let shade = smoke_shade(p);
            let body = ramp(SMOKE_BODY, s.zw) * params.smoke.y * (SMOKE_OPEN + (1.0 - SMOKE_OPEN) * shade);
            scatter = scatter * params.smoke.x * shade + body * albedo;
            extinction = edged(s.x) * sigma * params.smoke.w;
        }

        let flame = max(s.y - FLAME_FLOOR, 0.0) / (1.0 - FLAME_FLOOR);
        var emit = ramp(params.flame.y * s.y, s.zw) * pow(flame, params.flame.x) * params.shape.y;
        if (params.smoke.x > 0.0) {
            // Thicker smoke would swallow its own fire, since only its outer skin gets out.
            emit *= params.smoke.w;
        }

        let source = extinction * scatter + emit;
        let passed = exp(-extinction * step);

        let gathered = select(source * step, source * (1.0 - passed) / extinction, extinction > 1e-4);
        *light_sum += *through * gathered;
        *through *= passed;
    }
}

fn throat(origin: vec3<f32>, dir: vec3<f32>) -> vec3<f32> {
    let m = origin + dir * max(-dot(origin, dir), 0.0);
    let b = length(m);
    let x = clamp(b / params.radius, 0.0, 1.0);

    // Measured from the screen's right. From the world's up, the arms broke along a seam when the tumble looked down.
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

const THROAT_ARMS: f32 = 3.0;
const THROAT_WIND: f32 = 2.2;
const THROAT_TURN: f32 = 0.35;

const PHOTON_WIDTH: f32 = 0.0025;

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

const BODY_RIM: f32 = 0.5;

const ORB_FACE: f32 = 1.8;
const ORB_LANE: f32 = 0.25;

const ORB_KEY_FRONT: f32 = 0.5;
const ORB_KEY_UP: f32 = 0.7;
const ORB_KEY_LEFT: f32 = 0.5;
const ORB_WRAP: f32 = 0.15;

const ORB_SHEEN: vec2<f32> = vec2<f32>(28.0, 1.2);

const ORB_RIBBON_LIGHT: f32 = 0.05;

const ORB_RIM: f32 = 1.6;

const ORB_SEAMS: f32 = 1.0;

const ORB_HEART: f32 = 1.2;

fn screen_right(dir: vec3<f32>) -> vec3<f32> {
    let c0 = params.inverse_view_projection * vec4<f32>(0.0, 0.0, 0.0, 1.0);
    let c1 = params.inverse_view_projection * vec4<f32>(1.0, 0.0, 0.0, 1.0);
    let right = c1.xyz / c1.w - c0.xyz / c0.w;
    return normalize(right - dir * dot(right, dir));
}

const CORE_HOT: f32 = 6.0;
const CORE_HALO: f32 = 2.5;
const CORE_HALO_GLOW: f32 = 0.25;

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

// Smoke between these densities is on an edge, where the grid's cells show as facets.
const SOFT_BAND: vec3<f32> = vec3<f32>(0.03, 0.5, 0.9);

// The smoke's density through a cubic curve across four cells each way, in eight samples. The
// sampler's own straight lines between cells show the grid on an edge as sharp as ink's.
fn soft_density(p: vec3<f32>) -> f32 {
    let size = vec3<f32>(textureDimensions(smoke));
    let at = (p + 0.5) * size - 0.5;
    let i = floor(at);
    let f = at - i;

    let w0 = (1.0 - f) * (1.0 - f) * (1.0 - f) / 6.0;
    let w1 = (4.0 - 6.0 * f * f + 3.0 * f * f * f) / 6.0;
    let w2 = (1.0 + 3.0 * f + 3.0 * f * f - 3.0 * f * f * f) / 6.0;
    let w3 = f * f * f / 6.0;
    let g0 = w0 + w1;
    let g1 = w2 + w3;
    let a = (i + 0.5 + w1 / g0 - 1.0) / size;
    let b = (i + 0.5 + w3 / g1 + 1.0) / size;

    let near = (textureSampleLevel(smoke, filtered, vec3<f32>(a.x, a.y, a.z), 0.0).r * g0.x
        + textureSampleLevel(smoke, filtered, vec3<f32>(b.x, a.y, a.z), 0.0).r * g1.x) * g0.y
        + (textureSampleLevel(smoke, filtered, vec3<f32>(a.x, b.y, a.z), 0.0).r * g0.x
        + textureSampleLevel(smoke, filtered, vec3<f32>(b.x, b.y, a.z), 0.0).r * g1.x) * g1.y;
    let far = (textureSampleLevel(smoke, filtered, vec3<f32>(a.x, a.y, b.z), 0.0).r * g0.x
        + textureSampleLevel(smoke, filtered, vec3<f32>(b.x, a.y, b.z), 0.0).r * g1.x) * g0.y
        + (textureSampleLevel(smoke, filtered, vec3<f32>(a.x, b.y, b.z), 0.0).r * g0.x
        + textureSampleLevel(smoke, filtered, vec3<f32>(b.x, b.y, b.z), 0.0).r * g1.x) * g1.y;

    return pow(max(near * g0.z + far * g1.z, 0.0), 0.7) * fade_at(p);
}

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
        var body = s.x;
        if (params.radius <= 0.0 && body > SOFT_BAND.x && body < SOFT_BAND.z) {
            // Faded out toward the top of the band: a switch there shows as a crease.
            body = mix(soft_density(p), body, smoothstep(SOFT_BAND.y, SOFT_BAND.z, body));
        }
        let density = ink_density(body);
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

const RAY_STEPS: u32 = 20u;
const RAY_TINT: vec3<f32> = vec3<f32>(0.5, 0.8, 0.9);
const RAY_GAIN: f32 = 0.9;

// Shafts of light falling through the water, gathered along the view out to the scene's sight.
fn shafts(origin: vec3<f32>, dir: vec3<f32>, jitter: f32) -> vec3<f32> {
    let sight = params.space.y;
    let step = sight / f32(RAY_STEPS);

    var sum = 0.0;
    for (var i = 0u; i < RAY_STEPS; i++) {
        // A third of a step of jitter: a whole one shows as grain, and none as bands.
        let t = (f32(i) + 0.35 + 0.3 * jitter) * step;
        let p = origin + dir * t;
        let far = 1.0 - smoothstep(0.45 * sight, sight, t);
        sum += shaft_light(p) * far;
    }
    return RAY_TINT * (sum * step / sight * RAY_GAIN * params.water.z);
}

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

    let uv = (vec2<f32>(id.xy) + 0.5) / vec2<f32>(params.size);
    let ndc = vec2<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0);
    let near = params.inverse_view_projection * vec4<f32>(ndc, 0.0, 1.0);
    let origin = params.eye.xyz;
    let dir = normalize(near.xyz / near.w - origin);

    var behind = mix(params.back[0].rgb, params.back[1].rgb, uv.y);
    var hit = sphere(origin, dir);
    var span = cube(origin, dir);
    if (params.space.x > 0.0) {
        span = vec2<f32>(0.0, params.space.y);
    }

    let skin = hit;
    if (params.lens.x > 0.0) {
        let miss = length(origin + dir * max(-dot(origin, dir), 0.0));
        hit = select(-1.0, -dot(origin, dir), miss < params.radius && -dot(origin, dir) > 0.0);
    }
    if (hit > 0.0) {
        span.y = min(span.y, select(hit, skin, params.lens.x > 0.0 && skin > 0.0));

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
    let grain = white(id.xy, params.frame);
    if (lit && span.y > span.x) {
        let ink = lit_march(origin, dir, span, white(id.xy, params.frame));
        light_sum = ink.rgb;
        through = ink.a;
    } else if (params.lens.x > 0.0 && span.y > span.x) {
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

    let d = tent(vec2<i32>(id.xy));
    let count = d.a;
    let hue = faithful(d.rgb / max(count, 1e-5));
    var shine = strand_shine(count);
    var white = strand_white(count);

    var defocused = vec3<f32>(0.0);
    if (params.dof.w > 0.0) {
        if (params.dof.w < 1.5) {
            let pixel = vec2<i32>(id.xy);
            let mass = count + textureLoad(near_layer, pixel, 0).a + textureLoad(mid_layer, pixel, 0).a + textureLoad(far_layer, pixel, 0).a;
            let share = count / max(mass, 1e-5);
            shine = strand_shine(mass) * share;
            white = strand_white(mass) * share;
        }
        defocused = faithful(smooth_sample(near_blur, uv) + smooth_sample(mid_blur, uv) + smooth_sample(far_blur, uv));
    }
    let haze = faithful(textureSampleLevel(veil, filtered, uv, 0.0).rgb);
    light_sum = faithful(light_sum);

    if (params.lens.x > 0.0) {
        light_sum += photon(origin, dir, ndc);
    }

    var colour = vec3<f32>(0.0);
    if (lit) {
        let cover = (1.0 - exp(-count * params.ink.z)) * through;
        colour = mix(light_sum + through * behind, hue, cover);
    } else {
        var particles = (hue * shine + vec3<f32>(white)) * params.resolve.x + haze * params.resolve.w;
        if (params.dof.w > 0.0) {
            particles += defocused * params.resolve.x;
        }
        colour = light_sum + through * behind + particles;
        if (params.water.z > 0.0 && params.space.y > 0.0) {
            colour += shafts(origin, dir, grain);
        }
        if (params.scene.w > 0.0) {
            colour += core(origin, dir);
        }
    }

    var body = 0.0;
    if (params.radius > 0.0) {
        let up = params.inverse_view_projection * vec4<f32>(ndc + vec2<f32>(0.0, 2.0 / f32(params.size.y)), 0.0, 1.0);
        let pixel = length(normalize(up.xyz / up.w - origin) - dir);
        let b = dot(origin, dir);
        let miss = sqrt(max(dot(origin, origin) - b * b, 0.0));
        if (b < 0.0) {
            let cover = clamp(0.5 + (params.radius - miss) / max(pixel * -b, 1e-6), 0.0, 1.0);
            let r = min(miss / params.radius, 1.0);
            body = cover * (BODY_RIM + (1.0 - BODY_RIM) * (1.0 - r * r));
        }
    }
    let safe = clamp(finite(colour), vec3<f32>(0.0), vec3<f32>(params.bloom.w));
    textureStore(hdr, vec2<i32>(id.xy), vec4<f32>(safe, body));
}
