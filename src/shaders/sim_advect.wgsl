// Advection, the step's first pass. Traces each cell back along the
// velocity over one step, with a midpoint estimate so the swirl doesn't
// spiral outward, and samples velocity and smoke there. Reads velocity and
// smoke, writes the next velocity and the smoke as sampled, which the
// correction pass then sharpens. A trace that starts outside
// the cube brings in clear air, so the faces are open. Cells inside the
// sphere are written as zero.

@group(0) @binding(1) var velocity_in: texture_3d<f32>;
@group(0) @binding(2) var smoke_in: texture_3d<f32>;
@group(0) @binding(3) var trilinear: sampler;
@group(0) @binding(4) var velocity_out: texture_storage_3d<rgba16float, write>;
@group(0) @binding(5) var smoke_out: texture_storage_3d<rgba16float, write>;

@compute @workgroup_size(4, 4, 4)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (any(gid >= vec3<u32>(params.n))) {
        return;
    }

    let id = vec3<i32>(gid);
    if (solid(id)) {
        textureStore(velocity_out, id, vec4<f32>(0.0));
        textureStore(smoke_out, id, vec4<f32>(0.0));
        return;
    }

    // Positions here are in cells from the grid's corner, which over n is
    // the texture coordinate.
    let size = f32(params.n);
    let here = vec3<f32>(id) + 0.5;
    let now = textureLoad(velocity_in, id, 0).xyz;
    let mid = textureSampleLevel(velocity_in, trilinear, (here - 0.5 * params.dt * now) / size, 0.0).xyz;
    let traced = here - params.dt * mid;

    let velocity = textureSampleLevel(velocity_in, trilinear, traced / size, 0.0);
    var smoke = textureSampleLevel(smoke_in, trilinear, traced / size, 0.0);
    if (any(traced < vec3<f32>(0.0)) || any(traced > vec3<f32>(size))) {
        smoke = vec4<f32>(0.0);
    }

    let limit = max(params.max_density, params.max_temperature);
    textureStore(velocity_out, id, tame(vec4<f32>(velocity.xyz, 0.0), 2.0 * params.max_speed));
    textureStore(smoke_out, id, tame(vec4<f32>(smoke.xyz, 0.0), 2.0 * limit));
}
