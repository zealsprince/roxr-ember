// Bloom, a chain of compute passes over rgba16float images. `prefilter`
// reads the HDR image and writes the first level at half its size, keeping
// what passes a soft threshold. `down` reads a level and writes the next at
// half its size again. `up` reads the smaller level, spreads it with a tent
// and adds it to the level of its own size, writing the result. Sizes floor
// at one texel, so any output size has a chain.

@group(0) @binding(0) var<uniform> params: Params;
@group(0) @binding(1) var source: texture_2d<f32>;
@group(0) @binding(2) var filtered: sampler;
@group(0) @binding(3) var dest: texture_storage_2d<rgba16float, write>;
@group(0) @binding(4) var base: texture_2d<f32>;

fn luma(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
}

fn at(uv: vec2<f32>) -> vec3<f32> {
    return textureSampleLevel(source, filtered, uv, 0.0).rgb;
}

// A group of four weighted by the inverse of its brightness, so a single
// very bright texel can't flicker the whole bloom.
fn karis(a: vec3<f32>, b: vec3<f32>, c: vec3<f32>, d: vec3<f32>) -> vec3<f32> {
    let s = (a + b + c + d) * 0.25;
    return s / (1.0 + luma(s));
}

// Thirteen bilinear taps over a 4x4 footprint of the source: five
// overlapping groups of four, the centre group weighted most.
fn gather(id: vec2<u32>, weigh: bool) -> vec3<f32> {
    let size = vec2<f32>(textureDimensions(dest));
    let uv = (vec2<f32>(id) + 0.5) / size;
    let t = 1.0 / vec2<f32>(textureDimensions(source));

    let a = at(uv + t * vec2<f32>(-2.0, -2.0));
    let b = at(uv + t * vec2<f32>(0.0, -2.0));
    let c = at(uv + t * vec2<f32>(2.0, -2.0));
    let d = at(uv + t * vec2<f32>(-1.0, -1.0));
    let e = at(uv + t * vec2<f32>(1.0, -1.0));
    let f = at(uv + t * vec2<f32>(-2.0, 0.0));
    let g = at(uv);
    let h = at(uv + t * vec2<f32>(2.0, 0.0));
    let i = at(uv + t * vec2<f32>(-1.0, 1.0));
    let j = at(uv + t * vec2<f32>(1.0, 1.0));
    let k = at(uv + t * vec2<f32>(-2.0, 2.0));
    let l = at(uv + t * vec2<f32>(0.0, 2.0));
    let m = at(uv + t * vec2<f32>(2.0, 2.0));

    if (weigh) {
        let sum = karis(d, e, i, j) * 0.5
            + karis(a, b, f, g) * 0.125
            + karis(b, c, g, h) * 0.125
            + karis(f, g, k, l) * 0.125
            + karis(g, h, l, m) * 0.125;
        // Undo the weighting's darkening on average.
        return sum / max(1.0 - luma(sum), 0.05);
    }

    return (d + e + i + j) * 0.125 + g * 0.125 + (a + c + k + m) * 0.03125 + (b + f + h + l) * 0.0625;
}

@compute @workgroup_size(8, 8, 1)
fn prefilter(@builtin(global_invocation_id) id: vec3<u32>) {
    if (any(id.xy >= textureDimensions(dest))) {
        return;
    }

    let c = min(gather(id.xy, true), vec3<f32>(params.bloom.w));

    // A soft knee around the threshold.
    let threshold = params.bloom.x;
    let knee = params.bloom.y;
    let peak = max(c.r, max(c.g, c.b));
    var soft = clamp(peak - threshold + knee, 0.0, 2.0 * knee);
    soft = soft * soft / (4.0 * knee + 1e-4);
    let kept = max(soft, peak - threshold) / max(peak, 1e-4);

    textureStore(dest, vec2<i32>(id.xy), vec4<f32>(c * kept, 1.0));
}

@compute @workgroup_size(8, 8, 1)
fn down(@builtin(global_invocation_id) id: vec3<u32>) {
    if (any(id.xy >= textureDimensions(dest))) {
        return;
    }

    let c = min(gather(id.xy, false), vec3<f32>(params.bloom.w));
    textureStore(dest, vec2<i32>(id.xy), vec4<f32>(c, 1.0));
}

@compute @workgroup_size(8, 8, 1)
fn up(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = textureDimensions(dest);
    if (any(id.xy >= size)) {
        return;
    }

    let uv = (vec2<f32>(id.xy) + 0.5) / vec2<f32>(size);
    let t = params.post.w / vec2<f32>(textureDimensions(source));

    // A 3x3 tent over the smaller level.
    var spread = at(uv) * 4.0;
    spread += (at(uv + vec2<f32>(t.x, 0.0)) + at(uv - vec2<f32>(t.x, 0.0)) + at(uv + vec2<f32>(0.0, t.y)) + at(uv - vec2<f32>(0.0, t.y))) * 2.0;
    spread += at(uv + t) + at(uv - t) + at(uv + vec2<f32>(t.x, -t.y)) + at(uv + vec2<f32>(-t.x, t.y));

    let own = textureLoad(base, vec2<i32>(id.xy), 0).rgb;
    textureStore(dest, vec2<i32>(id.xy), vec4<f32>(own + spread / 16.0, 1.0));
}
