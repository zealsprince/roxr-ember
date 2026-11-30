// MacCormack correction. `LIMIT` is prepended per field.
// Out of the old cells' range the plain answer stands: clamping there leaves combs of stripes across fast flames.

@group(0) @binding(1) var velocity_in: texture_3d<f32>;
@group(0) @binding(2) var smoke_in: texture_3d<f32>;
@group(0) @binding(3) var advected: texture_3d<f32>;
@group(0) @binding(4) var trilinear: sampler;
@group(0) @binding(5) var smoke_out: texture_storage_3d<rgba16float, write>;

@compute @workgroup_size(4, 4, 4)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (any(gid >= vec3<u32>(params.n))) {
        return;
    }

    let id = vec3<i32>(gid);
    let plain = textureLoad(advected, id, 0);
    if (solid(id)) {
        textureStore(smoke_out, id, vec4<f32>(0.0));
        return;
    }

    let size = f32(params.n);
    let here = vec3<f32>(id) + 0.5;
    let now = textureLoad(velocity_in, id, 0).xyz;
    let mid = textureSampleLevel(velocity_in, trilinear, (here - 0.5 * params.dt * now) / size, 0.0).xyz;
    let traced = here - params.dt * mid;

    let base = vec3<i32>(floor(traced - 0.5));
    if (any(base < vec3<i32>(0)) || any(base + 1 >= vec3<i32>(i32(params.n)))) {
        textureStore(smoke_out, id, plain);
        return;
    }

    let back_mid = textureSampleLevel(velocity_in, trilinear, (here + 0.5 * params.dt * now) / size, 0.0).xyz;
    let ahead = textureSampleLevel(advected, trilinear, (here + params.dt * back_mid) / size, 0.0);
    let original = textureLoad(smoke_in, id, 0);
    var corrected = plain + 0.5 * (original - ahead);

    var low = vec4<f32>(1e4);
    var high = vec4<f32>(-1e4);
    for (var i = 0; i < 8; i++) {
        let corner = base + vec3<i32>(i & 1, (i >> 1) & 1, (i >> 2) & 1);
        if (solid(corner)) {
            textureStore(smoke_out, id, plain);
            return;
        }
        let s = textureLoad(smoke_in, corner, 0);
        low = min(low, s);
        high = max(high, s);
    }
    let outside = any(corrected < low) || any(corrected > high);
    corrected = select(corrected, plain, outside);

    textureStore(smoke_out, id, tame(corrected, LIMIT));
}
