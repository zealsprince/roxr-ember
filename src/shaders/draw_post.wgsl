// The last pass, at the output's size. Reads the HDR image and the bloom
// chain's top level, writes the rgba8unorm image the readback copies, top
// row first, alpha 1. Adds the bloom, applies exposure and a vignette,
// clamps away anything not finite, tonemaps with an ACES fit, applies the
// sRGB curve itself (storage images can't be sRGB) and dithers with grain
// that is new every frame.
//
// Under a light theme the same light prints instead: what the dark would
// show becomes pigment on the theme's ground, its hue soaking the rest of
// the spectrum out of the paper and its brightness setting how much, so a
// faint wisp is a pale wash and a bright jet a deep saturated stroke. What
// burns white on the dark burns dark here, and the sphere's body is inked
// in the ground's deepest shade. Where there's no light at all the ground
// comes out exactly, so the panel sits flush in the window round it. A
// change of theme fades from one to the other.

@group(0) @binding(0) var<uniform> params: Params;
@group(0) @binding(1) var hdr: texture_2d<f32>;
@group(0) @binding(2) var bloom: texture_2d<f32>;
@group(0) @binding(3) var filtered: sampler;
@group(0) @binding(4) var output: texture_storage_2d<rgba8unorm, write>;

// Narkowicz's fit of the ACES film curve.
fn aces(x: vec3<f32>) -> vec3<f32> {
    return clamp((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14), vec3<f32>(0.0), vec3<f32>(1.0));
}

fn srgb(c: vec3<f32>) -> vec3<f32> {
    let clamped = clamp(c, vec3<f32>(0.0), vec3<f32>(1.0));
    let low = clamped * 12.92;
    let high = 1.055 * pow(clamped, vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(high, low, clamped <= vec3<f32>(0.0031308));
}

@compute @workgroup_size(8, 8, 1)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    if (id.x >= params.size.x || id.y >= params.size.y) {
        return;
    }

    let uv = (vec2<f32>(id.xy) + 0.5) / vec2<f32>(params.size);
    let scene = textureLoad(hdr, vec2<i32>(id.xy), 0).rgb;
    let glow = textureSampleLevel(bloom, filtered, uv, 0.0).rgb;

    let aspect = f32(params.size.x) / f32(params.size.y);
    let centred = (uv - 0.5) * vec2<f32>(sqrt(aspect), 1.0 / sqrt(aspect));
    let vignette = 1.0 - params.post.z * dot(centred, centred);

    // A ground that is the colour round the target stays out of the
    // vignette, so the panel's edges meet the window; the light over it is
    // vignetted as ever.
    let ground = mix(params.back[0].rgb, params.back[1].rgb, uv.y) * params.fade.w;
    let lit = scene - ground + glow * params.bloom.z;
    var colour = (ground + lit * max(vignette, 0.0)) * params.post.x;
    colour = clamp(finite(colour), vec3<f32>(0.0), vec3<f32>(64.0));

    // Grain in the encoded values, a little over one step of eight bits, so
    // the dark gradients dither instead of banding.
    let grain = (white(id.xy, params.frame ^ 0x9e3779b9u) - 0.5) * params.post.y;
    var encoded = srgb(aces(colour)) + vec3<f32>(grain);

    let paper = params.ground.w;
    if (paper > 0.0) {
        let body = textureLoad(hdr, vec2<i32>(id.xy), 0).a;
        let light = (scene + glow * params.bloom.z * params.print.w) * params.post.x * max(vignette, 0.0);
        let printed = print(clamp(finite(light), vec3<f32>(0.0), vec3<f32>(64.0)), glow, body);
        encoded = mix(encoded, srgb(printed) + vec3<f32>(grain), paper);
    }

    textureStore(output, vec2<i32>(id.xy), vec4<f32>(clamp(encoded, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0));
}

// How faint light lifts into a wash: the light's strength is raised to this
// before it soaks the paper. Down, the faintest wisps print as visible
// stains; at 1, a thin veil that glows on the dark is all but lost on paper.
const PRINT_LIFT: f32 = 0.7;
// The light at which the pigment is half as deep as it gets. The strength
// is light over light plus this, which never reaches 1, so a dense stroke
// keeps getting deeper by less and less and its strands still show in it.
// Taken from the film curve's output, which tops out at 1, every stroke past
// a modest brightness printed as one flat tone. Up, the print is paler and
// only the densest gas goes deep; down, more of it does.
const PRINT_KNEE: f32 = 0.6;
// The strength past which light that burns towards white on the dark burns
// dark on paper instead. Down, more of each jet's body darkens; up, only
// the hottest roots.
const PRINT_CORE: f32 = 0.6;
// How deep grey light prints, against a coloured stroke's soak. Light with
// no hue has nothing to soak out of the paper, so a black and white cover's
// gas printed as next to nothing; it prints as a grey ink instead, as deep
// as it has little colour. Up, a grey scene prints darker; at 0, it's lost.
const NEUTRAL_INK: f32 = 1.4;

// What `lit`, the linear light the dark would show, prints as on the ground,
// with `glow` the bloom round it and `body` the share of the sphere's own
// body under it, deeper towards its middle. What burns white on the dark has
// lost its hue to the white, so there the pigment takes the hue of the glow
// round it: a jet's hot root prints as the deepest shade of its own colour,
// not a grey blot.
fn print(lit: vec3<f32>, glow: vec3<f32>, body: f32) -> vec3<f32> {
    let peak = max(lit.r, max(lit.g, lit.b));
    let strength = pow(peak / (peak + PRINT_KNEE), PRINT_LIFT);
    let around = glow / max(max(glow.r, max(glow.g, glow.b)), 1e-4);
    let hot = smoothstep(PRINT_CORE, 1.0, strength);
    let hue = mix(lit / max(peak, 1e-4), around, hot);

    let soak = (vec3<f32>(1.0) - hue) * strength * params.print.x;
    let colourless = min(lit.r, min(lit.g, lit.b)) / max(peak, 1e-4);
    let neutral = NEUTRAL_INK * colourless * colourless * strength * (1.0 - hot);
    let grey = strength * params.print.y + params.print.z * hot * hot + neutral;

    // The sphere is the ground sunk into the page: its own colour deepened
    // and richer, more so towards its middle, never a black disc.
    let sunk = params.pulse.w * body;
    let ground = pow(params.ground.rgb, vec3<f32>(1.0 + 3.0 * sunk)) * (1.0 - 0.45 * sunk);
    return ground * exp(-(soak + vec3<f32>(grey)));
}
