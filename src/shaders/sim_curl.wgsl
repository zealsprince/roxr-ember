// The curl's strength, for vorticity confinement in the forces pass.
// Reads velocity, writes the length of its curl into a scalar volume (the
// divergence pair's back volume, free until the divergence pass).

@group(0) @binding(1) var velocity_in: texture_3d<f32>;
@group(0) @binding(2) var vorticity_out: texture_storage_3d<r16float, write>;

@compute @workgroup_size(4, 4, 4)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (any(gid >= vec3<u32>(params.n))) {
        return;
    }

    let id = vec3<i32>(gid);
    var strength = 0.0;
    if (!solid(id)) {
        strength = min(length(curl(velocity_in, id)), 1000.0);
    }

    textureStore(vorticity_out, id, tame(vec4<f32>(strength), 1000.0));
}
