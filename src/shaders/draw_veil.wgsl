// The veil: the particles' density image, already taken down to a quarter
// of the output's size by the bloom's own downsample, blurred wide in two
// passes, across and then down. The march adds it back faintly, so the
// glow between strands comes from the strands themselves.

@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var filtered: sampler;
@group(0) @binding(2) var dest: texture_storage_2d<rgba16float, write>;

// How far apart the taps sit, in texels of the quarter image. Up, the veil
// spreads further from each strand and goes flatter; down, it hugs them.
const SPREAD: f32 = 2.0;

// A nine-tap Gaussian in five bilinear taps along `axis`.
fn blur(id: vec2<u32>, axis: vec2<f32>) {
    let size = textureDimensions(dest);
    if (any(id >= size)) {
        return;
    }

    let uv = (vec2<f32>(id) + 0.5) / vec2<f32>(size);
    let t = axis * SPREAD / vec2<f32>(textureDimensions(source));
    var sum = textureSampleLevel(source, filtered, uv, 0.0) * 0.2270270;
    sum += (textureSampleLevel(source, filtered, uv + t * 1.3846154, 0.0) + textureSampleLevel(source, filtered, uv - t * 1.3846154, 0.0)) * 0.3162162;
    sum += (textureSampleLevel(source, filtered, uv + t * 3.2307692, 0.0) + textureSampleLevel(source, filtered, uv - t * 3.2307692, 0.0)) * 0.0702703;
    textureStore(dest, vec2<i32>(id), sum);
}

@compute @workgroup_size(8, 8, 1)
fn across(@builtin(global_invocation_id) id: vec3<u32>) {
    blur(id.xy, vec2<f32>(1.0, 0.0));
}

@compute @workgroup_size(8, 8, 1)
fn down(@builtin(global_invocation_id) id: vec3<u32>) {
    blur(id.xy, vec2<f32>(0.0, 1.0));
}
