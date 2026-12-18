struct Params {
    inverse_view_projection: mat4x4<f32>,
    view_projection: mat4x4<f32>,
    eye: vec4<f32>,
    size: vec2<u32>,
    frame: u32,
    emitter_count: u32,
    radius: f32,
    flash: f32,
    spin: f32,
    level: f32,
    sphere: vec4<f32>,
    shape: vec4<f32>,
    flame: vec4<f32>,
    bloom: vec4<f32>,
    post: vec4<f32>,
    particle: vec4<f32>,
    resolve: vec4<f32>,
    fade: vec4<f32>,
    emitters: array<vec4<f32>, 64>,
    colours: array<vec4<f32>, 64>,
    back: array<vec4<f32>, 2>,
    scene: vec4<f32>,
    focus: vec4<f32>,
    glow: vec4<f32>,
    key: vec4<f32>,
    ink: vec4<f32>,
    strands: vec4<f32>,
    ground: vec4<f32>,
    print: vec4<f32>,
    pulse: vec4<f32>,
    waves: array<vec4<f32>, 2>,
    sparks: vec4<f32>,
    lens: vec4<f32>,
    motes: vec4<f32>,
    hand: vec4<f32>,
    space: vec4<f32>,
    extra: vec4<f32>,
    dof: vec4<f32>,
    dof_layers: vec4<f32>,
    dof_scale: vec4<f32>,
    change: vec4<f32>,
    burn: vec4<f32>,
    burn_look: vec4<f32>,
    hits: array<vec4<f32>, 256>,
    hues: array<vec4<f32>, 12>,
    bands: array<vec4<f32>, 64>,
    smoke: vec4<f32>,
    smoke_light: vec4<f32>,
    bolt_from: vec4<f32>,
    bolt_to: vec4<f32>,
    water: vec4<f32>,
}

const KNEE: f32 = 0.6;

fn strand_shine(mass: f32) -> f32 {
    let knee = select(KNEE, params.strands.y, params.strands.y > 0.0);
    var shine = mass * mass / (mass + knee);
    let shoulder = params.strands.x;
    if (shoulder > 0.0) {
        shine = shoulder * (1.0 - exp(-shine / shoulder));
    }
    return shine;
}

fn strand_white(mass: f32) -> f32 {
    let over = max(mass - params.resolve.y, 0.0);
    return over / (1.0 + over) * params.resolve.z;
}

fn nearest_copy(p: vec3<f32>) -> vec3<f32> {
    let period = params.space.x;
    if (period <= 0.0) {
        return p;
    }
    let d = p - params.eye.xyz;
    return params.eye.xyz + d - round(d / period) * period;
}

fn wrapped(p: vec3<f32>) -> vec3<f32> {
    if (params.space.x <= 0.0) {
        return p;
    }
    return fract(p + 0.5) - 0.5;
}

fn seen(p: vec3<f32>) -> vec4<f32> {
    let e = params.eye.xyz;
    let near = length(e);
    let u = -e / near;
    let rel = p - e;
    let z = dot(rel, u);
    if (params.lens.x <= 0.0 || z <= near) {
        return vec4<f32>(p, 1.0);
    }

    let q = rel - u * z;
    let across = length(q);
    let side = select(normalize(cross(u, vec3<f32>(0.31, 0.95, 0.1))), q / across, across > 1e-6);
    let a = z / near;
    let root = sqrt(across * across + 4.0 * a * (z - near) * params.lens.x);
    let b = (across + root) / (2.0 * a);

    let w = select(1.0, 0.0, b < params.lens.y);
    return vec4<f32>(e + u * near + side * b, w);
}

fn smoke_at(smoke: texture_3d<f32>, filtered: sampler, p: vec3<f32>) -> vec4<f32> {
    let r = length(p);
    let reach = params.radius + 0.9 * CELL;
    let q = select(p, p * (reach / max(r, 1e-5)), params.radius > 0.0 && r < reach);

    let fade = fade_at(p);
    let s = textureSampleLevel(smoke, filtered, q + 0.5, 0.0);
    let density = max(s.r, 0.0);
    let colour = s.ba / max(density, 1e-3);
    return vec4<f32>(pow(density, 0.7) * fade, max(s.g, 0.0) * fade, colour);
}

fn fade_norm(p: vec3<f32>) -> f32 {
    let power = params.fade.x;
    if (power <= 2.0) {
        return length(p);
    }
    let a = abs(p) / 0.5;
    return 0.5 * pow(pow(a.x, power) + pow(a.y, power) + pow(a.z, power), 1.0 / power);
}

fn fade_at(p: vec3<f32>) -> f32 {
    return 1.0 - smoothstep(params.fade.y, params.fade.z, fade_norm(p));
}

const INK_CHROMA: f32 = 0.9;

const KEY_TINT: vec3<f32> = vec3<f32>(1.0, 0.94, 0.86);

fn oklab_rgb(lab: vec3<f32>) -> vec3<f32> {
    let l = lab.x + 0.3963378 * lab.y + 0.2158038 * lab.z;
    let m = lab.x - 0.1055613 * lab.y - 0.0638542 * lab.z;
    let s = lab.x - 0.0894842 * lab.y - 1.2914855 * lab.z;
    let c = vec3<f32>(l * l * l, m * m * m, s * s * s);
    return vec3<f32>(
        4.0767417 * c.x - 3.3077116 * c.y + 0.2309700 * c.z,
        -1.2684380 * c.x + 2.6097574 * c.y - 0.3413194 * c.z,
        -0.0041961 * c.x - 0.7034186 * c.y + 1.7076147 * c.z,
    );
}

fn rgb_oklab(rgb: vec3<f32>) -> vec3<f32> {
    let c = max(rgb, vec3<f32>(0.0));
    let l = pow(0.4122214708 * c.r + 0.5363325363 * c.g + 0.0514459929 * c.b + 1e-9, 1.0 / 3.0);
    let m = pow(0.2119034982 * c.r + 0.6806995451 * c.g + 0.1073969566 * c.b + 1e-9, 1.0 / 3.0);
    let s = pow(0.0883024619 * c.r + 0.2817188376 * c.g + 0.6299787005 * c.b + 1e-9, 1.0 / 3.0);
    return vec3<f32>(
        0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s,
        1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s,
        0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s,
    );
}

const KEEP_NEAR: f32 = 0.9;
const KEEP_FAR: f32 = 0.55;

fn faithful(rgb: vec3<f32>) -> vec3<f32> {
    if (params.hues[0].z <= 0.0) {
        return rgb;
    }
    let lab = rgb_oklab(rgb);
    let c = length(lab.yz);
    if (c < 1e-4) {
        return rgb;
    }

    let way = lab.yz / c;
    var best = -1.0;
    for (var i = 0u; i < 12u; i++) {
        let h = params.hues[i];
        if (h.w > 0.0) {
            best = max(best, dot(way, h.xy));
        }
    }
    let keep = smoothstep(KEEP_FAR, KEEP_NEAR, best);
    if (keep >= 1.0) {
        return rgb;
    }
    return max(oklab_rgb(vec3<f32>(lab.x, lab.yz * keep)), vec3<f32>(0.0));
}

fn ramp(t: f32, ab: vec2<f32>) -> vec3<f32> {
    let x = clamp(t, 0.0, 1.6);
    let lightness = 0.22 + 0.75 * smoothstep(0.0, 1.4, x);
    let chroma = (0.55 + 0.6 * smoothstep(0.0, 0.5, x)) * (1.0 - 0.85 * smoothstep(0.95, 1.6, x));
    return max(oklab_rgb(vec3<f32>(lightness, ab * chroma)), vec3<f32>(0.0));
}

fn vents(n: vec3<f32>, sharpness: f32) -> vec4<f32> {
    var sum = vec4<f32>(0.0);
    for (var i = 0u; i < params.emitter_count; i++) {
        let e = params.emitters[i];
        let facing = pow(max(dot(n, normalize(e.xyz)), 0.0), sharpness) * e.w;
        sum += vec4<f32>(params.colours[i].rgb, 1.0) * facing;
    }
    return sum;
}

const INK_EDGE: vec2<f32> = vec2<f32>(0.09, 0.3);

fn ink_density(density: f32) -> f32 {
    return density * smoothstep(INK_EDGE.x, INK_EDGE.y, density);
}

fn ink_colour(ab: vec2<f32>) -> vec3<f32> {
    return max(oklab_rgb(vec3<f32>(params.ink.y, ab * INK_CHROMA)), vec3<f32>(0.0));
}

fn forward(dir: vec3<f32>) -> f32 {
    let g = params.ink.w;
    let c = dot(params.key.xyz, dir);
    let side = pow(1.0 + g * g, 1.5);
    return side / pow(max(1.0 + g * g - 2.0 * g * c, 1e-3), 1.5);
}

fn lit_ink(ab: vec2<f32>, l: vec2<f32>, dir: vec3<f32>) -> vec3<f32> {
    let key = params.key.w * l.x * forward(dir);
    return ink_colour(ab) * (KEY_TINT * key + vec3<f32>(params.ink.x * l.y));
}

fn finite(c: vec3<f32>) -> vec3<f32> {
    let bits = bitcast<vec3<u32>>(c) & vec3<u32>(0x7f800000u);
    return select(c, vec3<f32>(0.0), bits == vec3<u32>(0x7f800000u));
}

fn pcg3(seed: vec3<u32>) -> vec3<u32> {
    var v = seed * 1664525u + 1013904223u;
    v.x += v.y * v.z;
    v.y += v.z * v.x;
    v.z += v.x * v.y;
    v ^= v >> vec3<u32>(16u);
    v.x += v.y * v.z;
    v.y += v.z * v.x;
    v.z += v.x * v.y;
    return v;
}

fn white(pixel: vec2<u32>, frame: u32) -> f32 {
    return f32(pcg3(vec3<u32>(pixel, frame)).x >> 8u) / 16777216.0;
}

fn lattice(cell: vec3<i32>) -> f32 {
    return f32(pcg3(bitcast<vec3<u32>>(cell)).x >> 8u) / 16777216.0;
}

fn noise(p: vec3<f32>) -> f32 {
    let cell = vec3<i32>(floor(p));
    let f = fract(p);
    let u = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);

    let a = mix(lattice(cell), lattice(cell + vec3<i32>(1, 0, 0)), u.x);
    let b = mix(lattice(cell + vec3<i32>(0, 1, 0)), lattice(cell + vec3<i32>(1, 1, 0)), u.x);
    let c = mix(lattice(cell + vec3<i32>(0, 0, 1)), lattice(cell + vec3<i32>(1, 0, 1)), u.x);
    let d = mix(lattice(cell + vec3<i32>(0, 1, 1)), lattice(cell + vec3<i32>(1, 1, 1)), u.x);
    return mix(mix(a, b, u.y), mix(c, d, u.y), u.z);
}

fn fbm(p: vec3<f32>) -> f32 {
    return 0.55 * noise(p) + 0.3 * noise(p * 2.03 + 11.7) + 0.15 * noise(p * 4.11 - 5.3);
}

// How far the water's top is above the camera, and how fast the light dies on the way down.
const RAY_TOP: f32 = 0.22;
const RAY_SINK: f32 = 6.5;

// How bright the shafts are at p. They lean a quarter of the way over for each unit they
// fall, and every wave is a whole number of turns across the world, a multiple of four for
// the lean's sake, so the pattern meets itself where the world repeats. The waves cross at
// different speeds, so a shaft swells, thins and goes out the way light under a swell does.
fn shaft_at(p: vec3<f32>) -> f32 {
    let t = params.eye.w;
    let a = 6.2831853 * (p.x + 0.25 * p.y);
    let b = 6.2831853 * (p.z - 0.25 * p.y);
    let waves = sin(8.0 * a + 1.6 * sin(0.9 * t) + 0.35 * t)
        + 0.7 * sin(4.0 * a + 8.0 * b - 0.6 * t + 2.0)
        + 0.6 * sin(12.0 * b + 0.8 * t + 1.1 * sin(0.37 * t))
        + 0.4 * sin(16.0 * a - 8.0 * b + 1.3 * t);
    let lit = clamp(0.5 + waves / 5.4, 0.0, 1.0);
    let narrow = lit * lit * lit;
    return narrow * narrow;
}

// The shafts at p with the water's depth taken off.
fn shaft_light(p: vec3<f32>) -> f32 {
    let sunk = max(params.eye.y + RAY_TOP - p.y, 0.0);
    return shaft_at(p) * exp(-RAY_SINK * sunk);
}
