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
    // sides; w how much of `back` the post pass keeps out of its vignette,
    // 1 where it's the colour round the target.
    fade: vec4<f32>,
    // xyz where a jet leaves from, in sides, w its energy, a flare over 1.
    emitters: array<vec4<f32>, 64>,
    // rgb each jet's colour, linear.
    colours: array<vec4<f32>, 64>,
    // rgb the background at the top of the image, then at the bottom.
    back: array<vec4<f32>, 2>,
    // What the mode draws besides the gas: x how bright the sphere glows
    // itself, 0 for a dark one; y 1 for lit smoke in place of glowing gas;
    // z how a particle's root is found, 0 by the sphere's skin, 1 by the
    // nearest jet, 2 fading in from the nearest jet, 3 not at all; w how
    // bright the head's core burns, 0 for none.
    scene: vec4<f32>,
    // xyz what the scene centres on, the orb or the head, in sides, w its
    // radius.
    focus: vec4<f32>,
    // rgb the colour it burns, times how hard, w how hard alone.
    glow: vec4<f32>,
    // For lit smoke: xyz the unit direction towards the key light, w its
    // strength.
    key: vec4<f32>,
    // For lit smoke: x the ambient light's strength, y the ink's
    // lightness, z how fast the particles cover what's behind them per
    // unit of their density, w the light's forward scattering.
    ink: vec4<f32>,
    // x the brightest the particles' light gets however densely they lie,
    // in units of their density, 0 for no limit; y the density below which
    // they fade faster than their count, 0 for the march's own; z a
    // multiple of the orb's hot heart.
    strands: vec4<f32>,
    // rgb the paper a glowing scene prints on under a light theme, linear,
    // w how far it has gone over to print, 0 glowing on the dark.
    ground: vec4<f32>,
    // On paper: x how hard light's hue soaks the rest of the ground's colour
    // out, y how much any light darkens it, z how dark what burns white goes,
    // w a multiple of the bloom.
    print: vec4<f32>,
    // x where the sim's ring of particles stands, y the steps a particle
    // lives, z how much brighter a kick's wave makes the gas it passes, w
    // how dark the sphere's body prints on paper.
    pulse: vec4<f32>,
    // The kicks travelling down the trails, two to a vector: x and z how far
    // along the gas's age each has reached in seconds, y and w how strong.
    waves: array<vec4<f32>, 2>,
    // x a spark's weight, y its streak against a particle's, z the place on
    // the ramp its colour is taken at.
    sparks: vec4<f32>,
    // The hole's lens: x how far it bends a ray grazing a point a side from
    // its centre, in radians, 0 for no lens; y the hole's radius in sides;
    // z how bright the gas spiralling down its throat glows; w how bright the
    // photon ring round it burns.
    lens: vec4<f32>,
    // x a mote's weight, y how much the highs lift it, z its streak in
    // seconds of its motion.
    motes: vec4<f32>,
    // The pointer over the picture: xy where, 0..1 from its top-left, z how
    // far in its hover is, 0..1, w how far round it the particles light up,
    // as a share of the picture's height.
    hand: vec4<f32>,
    // Seeing from inside: x how far apart the copies of a field that
    // repeats lie, in sides, each particle drawn at its copy nearest the
    // eye, 0 for none; y how far the eye
    // sees in sides, 0 for no limit, z and w how near the eye the gas fades
    // out, from gone to full, in sides.
    space: vec4<f32>,
    // x how much the particles shimmer now, the highs' share in it; y how
    // much brighter the newest particles are and z for how long, in
    // seconds.
    extra: vec4<f32>,
    // Depth of field: x the focus's distance along the line of sight, in
    // sides; y a particle's blur in pixels for each unit of |1 - x / its
    // depth|; z the widest blur in pixels; w 1 while it's drawn, 2 drawn
    // lean, 0 for the plain draw.
    dof: vec4<f32>,
    // The blur radius of each of the three out-of-focus layers, in pixels,
    // and in w the blur under which a particle stays wholly sharp.
    dof_layers: vec4<f32>,
    // How many pixels a side each layer's working image takes per texel.
    dof_scale: vec4<f32>,
    // A change of scene: x seconds since it, y how long the particles from
    // before it take to fade out, 0 for not at all.
    change: vec4<f32>,
    // Matter that keeps the heat it was born with and lights again, as
    // `glow.rs` has it: x how fast heat cools, to 1/e in seconds of the
    // music's clock, 0 for a scene whose gas glows by its energy alone; y
    // how bright cold matter is against a hit's; z how fast a hit's light
    // runs back through a jet's matter, in seconds of its age a second; w
    // how far back it reaches, to 1/e in seconds of age.
    burn: vec4<f32>,
    // x how much of its colour cold matter keeps; y how far up the ramp
    // heat takes it.
    burn_look: vec4<f32>,
    // Each jet's band's last hits, four to a jet: x seconds of the music's
    // clock since it, y its strength, 0 for none, zw its colour as Oklab's
    // a and b.
    hits: array<vec4<f32>, 256>,
    // The look's own hues, when the scene keeps to them: xy each stop's hue
    // as a unit direction in Oklab's a and b, z 1 while it keeps to them, w 1
    // for a stop with a hue of its own and 0 for a grey.
    hues: array<vec4<f32>, 12>,
    // Each jet's band's colour now as Oklab's a and b in xy, eased, which
    // the matter of a scene that keeps its birth heat is carried over to
    // from the band's colour it was laid in.
    bands: array<vec4<f32>, 64>,
}

// The density below which particles fade faster than their count: a lone
// particle or a thin scatter sinks into the dark while a fold, where many
// lie, shines at its full count. Up, more black between strands; down,
// every grain shows.
const KNEE: f32 = 0.6;

// How bright `mass` of particles lying on one pixel shine, in units of their
// density, before their colour: past the knee at their full count, a
// shoulder holding piled strands to their hue where the mode has one.
fn strand_shine(mass: f32) -> f32 {
    let knee = select(KNEE, params.strands.y, params.strands.y > 0.0);
    var shine = mass * mass / (mass + knee);
    let shoulder = params.strands.x;
    if (shoulder > 0.0) {
        shine = shoulder * (1.0 - exp(-shine / shoulder));
    }
    return shine;
}

// How far towards white `mass` of particles on one pixel burns. It grows
// with the count past the knee but levels off, so a few pixels where
// strands happen to cross can't flare into specks.
fn strand_white(mass: f32) -> f32 {
    let over = max(mass - params.resolve.y, 0.0);
    return over / (1.0 + over) * params.resolve.z;
}

// Where p is drawn: in a field that repeats, at its copy nearest the eye.
fn nearest_copy(p: vec3<f32>) -> vec3<f32> {
    let period = params.space.x;
    if (period <= 0.0) {
        return p;
    }
    let d = p - params.eye.xyz;
    return params.eye.xyz + d - round(d / period) * period;
}

// `p` in sides brought back into the volume, which repeats across its faces
// whenever the field does.
fn wrapped(p: vec3<f32>) -> vec3<f32> {
    if (params.space.x <= 0.0) {
        return p;
    }
    return fract(p + 0.5) - 0.5;
}

// Where the eye sees p through the hole's lens, in xyz, and how much of it in
// w, 0 for hidden. A thin lens in the plane through the hole across the line
// of sight: a ray passing the centre at b in that plane bends towards it by
// lens.x / b, so gas behind the hole is seen pushed out from it and wrapped
// round the rim in a ring. Gas in front of that plane is seen where it is.
//
// The lens's second image, the far side seen down the throat, was drawn as
// particles too. It put every particle just behind the plane at the hole's
// middle and stretched streaks across the rim, so close up the throat was a
// fan of straight spokes meeting at a point. The throat is the march's now.
fn seen(p: vec3<f32>) -> vec4<f32> {
    let e = params.eye.xyz;
    let near = length(e);
    let u = -e / near;
    let rel = p - e;
    let z = dot(rel, u);
    if (params.lens.x <= 0.0 || z <= near) {
        return vec4<f32>(p, 1.0);
    }

    // The ray's offset b in the lens plane, from the offset q it has to
    // reach at p's depth: b z / near - (z - near) lens / b = |q|.
    let q = rel - u * z;
    let across = length(q);
    let side = select(normalize(cross(u, vec3<f32>(0.31, 0.95, 0.1))), q / across, across > 1e-6);
    let a = z / near;
    let root = sqrt(across * across + 4.0 * a * (z - near) * params.lens.x);
    let b = (across + root) / (2.0 * a);

    // Bent inside the rim, it has fallen in.
    let w = select(1.0, 0.0, b < params.lens.y);
    return vec4<f32>(e + u * near + side * b, w);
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

// How much of the gas's hue its ink keeps. Up, the plumes are saturated
// dyes; down, they go grey and only their shading reads.
const INK_CHROMA: f32 = 0.9;

// The key light's colour on lit smoke: a little warm, so the shadowed
// sides, lit by the cooler ambient, read as cool by contrast.
const KEY_TINT: vec3<f32> = vec3<f32>(1.0, 0.94, 0.86);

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

// Linear sRGB to Oklab.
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

// How near a mixed colour's hue has to lie to one of the look's own for it
// to keep its colour, and how far off it's all grey, as the cosine of the
// angle between them. Light of two far apart colours summed on a pixel, a
// cover's blue and orange, comes out a pink or a violet the cover doesn't
// hold; past these it's drawn as the grey it nearly is.
const KEEP_NEAR: f32 = 0.9;
const KEEP_FAR: f32 = 0.55;

// `rgb`, linear, kept to the look's own hues where the scene keeps to them:
// a hue none of them has goes towards grey, as far as it's from the nearest.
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

// Where thin ink stops counting, as the smoke lookup's density: under the
// first it's clear water, past the second it's all there. The grid's
// gradients are soft at its size, and cutting the thin fringe off gives a
// plume an edge where the density climbs. Up, plumes shrink to their cores
// and their edges harden; down, they're wrapped in haze.
const INK_EDGE: vec2<f32> = vec2<f32>(0.14, 0.3);

// The smoke lookup's density as ink: its thin fringe cut away.
fn ink_density(density: f32) -> f32 {
    return density * smoothstep(INK_EDGE.x, INK_EDGE.y, density);
}

// The colour of ink of colour `ab` (Oklab's a and b) before it's lit, at
// the mode's lightness.
fn ink_colour(ab: vec2<f32>) -> vec3<f32> {
    return max(oklab_rgb(vec3<f32>(params.ink.y, ab * INK_CHROMA)), vec3<f32>(0.0));
}

// How much more of the key light a point sends towards the eye, looking
// along `dir`: Henyey-Greenstein, so smoke between the eye and the light
// glows at its edges. Normalised so light from the side is 1.
fn forward(dir: vec3<f32>) -> f32 {
    let g = params.ink.w;
    let c = dot(params.key.xyz, dir);
    let side = pow(1.0 + g * g, 1.5);
    return side / pow(max(1.0 + g * g - 2.0 * g * c, 1e-3), 1.5);
}

// Ink at a point lit by the light volume's `l`: x the key light let through
// from its side, y how open the point is to the ambient light round it.
fn lit_ink(ab: vec2<f32>, l: vec2<f32>, dir: vec3<f32>) -> vec3<f32> {
    let key = params.key.w * l.x * forward(dir);
    return ink_colour(ab) * (KEY_TINT * key + vec3<f32>(params.ink.x * l.y));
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
