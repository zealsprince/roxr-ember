// The last pass, at the output's size. Reads the HDR image and the bloom
// chain's top level, writes the rgba8unorm image the readback copies, top
// row first, alpha 1. Adds the bloom, applies exposure and a vignette,
// clamps away anything not finite, tonemaps with an ACES fit, applies the
// sRGB curve itself (storage images can't be sRGB) and dithers with grain
// that is new every frame.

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

    var colour = (scene + glow * params.bloom.z) * params.post.x * max(vignette, 0.0);
    colour = clamp(finite(colour), vec3<f32>(0.0), vec3<f32>(64.0));

    // Grain in the encoded values, a little over one step of eight bits, so
    // the dark gradients dither instead of banding.
    let grain = (white(id.xy, params.frame ^ 0x9e3779b9u) - 0.5) * params.post.y;
    let encoded = srgb(aces(colour)) + vec3<f32>(grain);

    textureStore(output, vec2<i32>(id.xy), vec4<f32>(clamp(encoded, vec3<f32>(0.0), vec3<f32>(1.0)), 1.0));
}
