// Shared by every draw pass and prepended to each one's source, so it is not
// a pass of its own. Holds the uniform all the passes bind, the smoke lookup,
// the colour ramp, the vents, hashing and value noise.

struct Params {
    inverse_view_projection: mat4x4<f32>,
    view_projection: mat4x4<f32>,
    // xyz the eye, w the draw's own clock in seconds.
    eye: vec4<f32>,
    size: vec2<u32>,
    frame: u32,
    emitter_count: u32,
    // The sphere's radius in sides, 0 for a mode without one.
    radius: f32,
    // A pulse's flash, 1 the frame it fires, decaying over a few frames.
    flash: f32,
    // How far the sphere has turned, in radians.
    spin: f32,
    // The level, eased.
    level: f32,
    // x glow of the sphere's threads, y its rim, z the threads' width in
    // noise, w the march's step length.
    sphere: vec4<f32>,
    // x extinction per unit of density, y emission per unit of heat, z how
    // brightly the vents light the smoke near them, w the smoke's albedo.
    shape: vec4<f32>,
    // x how steeply brightness follows heat, y heat to a place on the ramp,
    // z the glowing gas's light on smoke near it, w the vents' brightness on
    // the sphere.
    flame: vec4<f32>,
    // x threshold, y knee, z strength, w the largest value bloom takes.
    bloom: vec4<f32>,
    // x exposure, y grain, z vignette, w the upsample's tent radius in texels.
    post: vec4<f32>,
    // x a particle's weight, y its streak's length in seconds, z the
    // shortest streak in sides, w the place on the ramp its colour is taken
    // at.
    particle: vec4<f32>,
    // How the particles' density turns to light: x the brightness of one
    // unit of it, y the density past which it burns towards white, z how
    // fast it does, w the veil's brightness.
    resolve: vec4<f32>,
    // The fade's shape: x the norm's power, 2 a sphere and higher a box
    // with rounded corners, y where it starts and z where it's full, in
    // sides.
    fade: vec4<f32>,
    // xyz where a jet leaves from, in sides, w its energy, a flare over 1.
    emitters: array<vec4<f32>, 12>,
    // rgb each jet's colour, linear.
    colours: array<vec4<f32>, 12>,
    // rgb the background at the top of the image, then at the bottom.
    back: array<vec4<f32>, 2>,
}

// The smoke at p in the cube around the origin: x density, y heat, and in
// zw its colour as Oklab's a and b. Density goes through a gentle curve, so
// thin threads still read while thick plumes don't go solid.
//
// The grid's sphere is built of whole cells with zeros inside, and sampling
// across them prints the cells' stairs on the skin as thin bright lines.
// So nothing is read closer to the centre than a cell's reach outside the
// sphere, where no sample touches a solid cell.
//
// Everything fades out well inside the cube's faces, so no face ever shows
// as an edge, on the shape the mode gives.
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

// The p-norm of p, the distance the fade goes by.
fn fade_norm(p: vec3<f32>) -> f32 {
    let power = params.fade.x;
    if (power <= 2.0) {
        return length(p);
    }
    let a = abs(p) / 0.5;
    return 0.5 * pow(pow(a.x, power) + pow(a.y, power) + pow(a.z, power), 1.0 / power);
}

// How much of everything at p is left after the fade, 1 well inside, 0
// near the faces.
fn fade_at(p: vec3<f32>) -> f32 {
    return 1.0 - smoothstep(params.fade.y, params.fade.z, fade_norm(p));
}

// Oklab to linear sRGB, unclamped.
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

// Heat to colour for gas of colour `ab` (Oklab's a and b): a deep shade of
// its hue, then the hue at full, then towards white only past 1, so just
// the hottest root of a jet gets there. Intensity is the caller's.
fn ramp(t: f32, ab: vec2<f32>) -> vec3<f32> {
    let x = clamp(t, 0.0, 1.6);
    let lightness = 0.22 + 0.75 * smoothstep(0.0, 1.4, x);
    let chroma = (0.55 + 0.6 * smoothstep(0.0, 0.5, x)) * (1.0 - 0.85 * smoothstep(0.95, 1.6, x));
    return max(oklab_rgb(vec3<f32>(lightness, ab * chroma)), vec3<f32>(0.0));
}

// The colour the vents give direction n on the sphere, weighted by how
// squarely each faces it, and their summed weight in w.
fn vents(n: vec3<f32>, sharpness: f32) -> vec4<f32> {
    var sum = vec4<f32>(0.0);
    for (var i = 0u; i < params.emitter_count; i++) {
        let e = params.emitters[i];
        let facing = pow(max(dot(n, normalize(e.xyz)), 0.0), sharpness) * e.w;
        sum += vec4<f32>(params.colours[i].rgb, 1.0) * facing;
    }
    return sum;
}

// Infinity or NaN to zero, by the bits, since a compiler may fold a NaN
// comparison away. Anything else is kept.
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

// White noise in 0..1 per pixel and frame. Each frame is independent of the
// last, so it reads as grain and never as a pattern moving across the image.
fn white(pixel: vec2<u32>, frame: u32) -> f32 {
    return f32(pcg3(vec3<u32>(pixel, frame)).x >> 8u) / 16777216.0;
}

fn lattice(cell: vec3<i32>) -> f32 {
    return f32(pcg3(bitcast<vec3<u32>>(cell)).x >> 8u) / 16777216.0;
}

// Value noise in 0..1, with a quintic fade so its gradient is smooth.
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
