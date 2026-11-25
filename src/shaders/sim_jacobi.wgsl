// One Jacobi iteration of the pressure solve, run as many times as the
// tuning asks, each in its own pass. Reads pressure and divergence, writes
// the next pressure. A neighbour inside the sphere or past the top or
// bottom face mirrors this cell's pressure, so no flow crosses the sphere's
// wall. Past the side faces pressure is zero, so the gas can leave. The
// previous step's answer is the start.

@group(0) @binding(1) var pressure_in: texture_3d<f32>;
@group(0) @binding(2) var divergence_in: texture_3d<f32>;
@group(0) @binding(3) var pressure_out: texture_storage_3d<r16float, write>;

@compute @workgroup_size(4, 4, 4)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (any(gid >= vec3<u32>(params.n))) {
        return;
    }

    let id = vec3<i32>(gid);
    if (solid(id)) {
        textureStore(pressure_out, id, vec4<f32>(0.0));
        return;
    }

    let steps = array<vec3<i32>, 6>(
        vec3<i32>(1, 0, 0),
        vec3<i32>(-1, 0, 0),
        vec3<i32>(0, 1, 0),
        vec3<i32>(0, -1, 0),
        vec3<i32>(0, 0, 1),
        vec3<i32>(0, 0, -1),
    );

    // Mirrored cells drop out of both the sum and the count, the ones past
    // the side faces stay in the count at zero.
    var sum = 0.0;
    var open = 0.0;
    for (var i = 0; i < 6; i++) {
        let next = id + steps[i];
        if (capped(next)) {
            continue;
        }
        if (outside(next)) {
            open += 1.0;
        } else if (!solid(next)) {
            sum += textureLoad(pressure_in, next, 0).r;
            open += 1.0;
        }
    }

    let divergence = textureLoad(divergence_in, id, 0).r;
    let pressure = (sum - divergence) / max(open, 1.0);
    textureStore(pressure_out, id, tame(vec4<f32>(pressure), 10000.0));
}
