@group(0) @binding(0) var<uniform> params: Params;
@group(0) @binding(1) var hdr: texture_2d<f32>;
@group(0) @binding(2) var bloom: texture_2d<f32>;
@group(0) @binding(3) var filtered: sampler;
@group(0) @binding(4) var output: texture_storage_2d<rgba8unorm, write>;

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

    let ground = mix(params.back[0].rgb, params.back[1].rgb, uv.y) * params.fade.w;
    let lit = scene - ground + glow * params.bloom.z;
    var colour = (ground + lit * max(vignette, 0.0)) * params.post.x;
    colour = clamp(finite(colour), vec3<f32>(0.0), vec3<f32>(64.0));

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

const PRINT_LIFT: f32 = 0.7;

const PRINT_KNEE: f32 = 0.6;

const PRINT_CORE: f32 = 0.6;

const NEUTRAL_INK: f32 = 1.4;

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

    let sunk = params.pulse.w * body;
    let ground = pow(params.ground.rgb, vec3<f32>(1.0 + 3.0 * sunk)) * (1.0 - 0.45 * sunk);
    return ground * exp(-(soak + vec3<f32>(grey)));
}
