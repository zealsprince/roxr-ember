// Shared by every draw pass and prepended to each one's source, so it is not
// a pass of its own. Holds the uniform all the passes bind, the smoke lookup,
// the fire ramp, the emitter lobes, hashing and value noise.

struct Params {
    inverse_view_projection: mat4x4<f32>,
    // xyz the eye, w the draw's own clock in seconds.
    eye: vec4<f32>,
    size: vec2<u32>,
    frame: u32,
    emitter_count: u32,
    radius: f32,
    // The sphere's light, in units of its idle power.
    lamp: f32,
    // A pulse's flash, 1 the frame it fires, decaying over a few frames.
    flash: f32,
    // How far the sphere has turned, in radians.
    spin: f32,
    // rgb multiplies the fire ramp, w the high band.
    fire_tint: vec4<f32>,
    // rgb the lamp's colour, w the strength of the faint light from above.
    lamp_colour: vec4<f32>,
    // x glow of the sphere's threads, y its rim, z the threads' width in noise,
    // w the march's step length.
    sphere: vec4<f32>,
    // x extinction per unit of density, y emission per unit of heat, z the
    // extinction the light volume uses, w the smoke's albedo.
    shape: vec4<f32>,
    // x how steeply flame brightness follows heat, y heat to a place on the
    // fire ramp, z the fire's light on nearby smoke, w the share of the
    // sphere's light the smoke scatters.
    flame: vec4<f32>,
    // x threshold, y knee, z strength, w the largest value bloom takes.
    bloom: vec4<f32>,
    // x exposure, y grain, z vignette, w the upsample's tent radius in texels.
    post: vec4<f32>,
    // xyz a unit direction from the centre, w its heat 0..1.
    emitters: array<vec4<f32>, 8>,
    // The look, from the cover and the theme. rgb of each: the fire ramp's
    // stops after black, coolest first, and the sphere's own.
    fire_stops: array<vec4<f32>, 5>,
    glow_stops: array<vec4<f32>, 5>,
    // rgb the light from above, which tints smoke away from the fire.
    sky: vec4<f32>,
    // rgb the background at the top of the image, then at the bottom.
    back: array<vec4<f32>, 2>,
}

// The smoke at p in the cube around the origin: r density, g temperature,
// b fuel, never negative. Density goes through a gentle curve, so the
// fluid's thin threads (about 0.15) still read while its thick plumes
// (about 0.65) don't go solid.
//
// The grid's sphere is built of whole cells with zeros inside, and sampling
// across them prints the cells' stairs on the hot skin as thin bright lines.
// So nothing is read closer to the centre than a cell's reach outside the
// sphere, where no sample touches a solid cell.
//
// Everything fades out well inside the cube's faces, in a cylinder round
// the axis and widest at the top, so neither a face nor smoke pooled under
// one ever shows as an edge.
fn smoke_at(smoke: texture_3d<f32>, filtered: sampler, p: vec3<f32>) -> vec3<f32> {
    let r = length(p);
    let reach = params.radius + 0.9 * CELL;
    let q = select(p, p * (reach / max(r, 1e-5)), r < reach);

    // Round across, so the swirl's smoke fades in a cylinder and no face of
    // the box ever shows as a straight edge.
    let side = length(p.xz);
    let fade = (1.0 - smoothstep(0.28, 0.48, side))
        * (1.0 - smoothstep(0.3, 0.5, p.y))
        * (1.0 - smoothstep(0.36, 0.5, -p.y));
    let s = max(textureSampleLevel(smoke, filtered, q + 0.5, 0.0).rgb, vec3<f32>(0.0));
    return vec3<f32>(pow(s.r, 0.7), s.g, s.b) * fade;
}

// Heat to colour, blackbody-like: black, a deep shade, the saturated
// colour, then lighter, reaching near-white only past 1.1 so just the
// hottest base of a burst gets there. Built in, that's deep red, orange,
// yellow. Intensity is the caller's.
fn fire(t: f32) -> vec3<f32> {
    let x = clamp(t, 0.0, 1.5);
    let s = params.fire_stops;
    var c = mix(vec3<f32>(0.0), s[0].rgb, smoothstep(0.0, 0.18, x));
    c = mix(c, s[1].rgb, smoothstep(0.15, 0.42, x));
    c = mix(c, s[2].rgb, smoothstep(0.38, 0.68, x));
    c = mix(c, s[3].rgb, smoothstep(0.62, 0.95, x));
    c = mix(c, s[4].rgb, smoothstep(1.1, 1.5, x));
    return c * params.fire_tint.rgb;
}

// The sphere's own colour for its threads and rim, lighter than the flames'
// ramp, so the sphere reads as gold beside orange fire.
fn glow(t: f32) -> vec3<f32> {
    let x = clamp(t, 0.0, 1.6);
    let s = params.glow_stops;
    var c = mix(vec3<f32>(0.0), s[0].rgb, smoothstep(0.0, 0.25, x));
    c = mix(c, s[1].rgb, smoothstep(0.2, 0.5, x));
    c = mix(c, s[2].rgb, smoothstep(0.45, 0.78, x));
    c = mix(c, s[3].rgb, smoothstep(0.72, 1.05, x));
    c = mix(c, s[4].rgb, smoothstep(1.0, 1.6, x));
    return c * params.fire_tint.rgb;
}

// How much the emitters face direction n: each a lobe around its direction,
// weighted by its heat.
fn emitter_lobes(n: vec3<f32>, sharpness: f32) -> f32 {
    var sum = 0.0;
    for (var i = 0u; i < params.emitter_count; i++) {
        let e = params.emitters[i];
        sum += e.w * pow(max(dot(n, e.xyz), 0.0), sharpness);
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
