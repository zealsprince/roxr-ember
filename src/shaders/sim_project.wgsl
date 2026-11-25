// The projection, the step's last pass. Subtracts the pressure's gradient
// from the velocity so what's left is close to divergence free, then takes
// out any flow into the sphere along its surface. Reads velocity and
// pressure, writes the step's final velocity. Pressure across the sphere's
// wall and past the top and bottom faces mirrors this cell's, past the side
// faces it's zero.

@group(0) @binding(1) var velocity_in: texture_3d<f32>;
@group(0) @binding(2) var pressure_in: texture_3d<f32>;
@group(0) @binding(3) var velocity_out: texture_storage_3d<rgba16float, write>;

fn pressure(id: vec3<i32>, own: f32) -> f32 {
    if (capped(id)) {
        return own;
    }
    if (outside(id)) {
        return 0.0;
    }
    if (solid(id)) {
        return own;
    }
    return textureLoad(pressure_in, id, 0).r;
}

@compute @workgroup_size(4, 4, 4)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (any(gid >= vec3<u32>(params.n))) {
        return;
    }

    let id = vec3<i32>(gid);
    if (solid(id)) {
        textureStore(velocity_out, id, vec4<f32>(0.0));
        return;
    }

    let own = textureLoad(pressure_in, id, 0).r;
    let x = vec3<i32>(1, 0, 0);
    let y = vec3<i32>(0, 1, 0);
    let z = vec3<i32>(0, 0, 1);
    let gradient = 0.5 * vec3<f32>(
        pressure(id + x, own) - pressure(id - x, own),
        pressure(id + y, own) - pressure(id - y, own),
        pressure(id + z, own) - pressure(id - z, own),
    );
    var v = textureLoad(velocity_in, id, 0).xyz - gradient;

    // In the cells touching the wall, nothing heads inward.
    let p = centre(id);
    let r = length(p);
    if (r < params.radius + 1.5) {
        let normal = p / r;
        v -= normal * min(dot(v, normal), 0.0);
    }

    let speed = length(v);
    if (speed > params.max_speed) {
        v *= params.max_speed / speed;
    }

    textureStore(velocity_out, id, tame(vec4<f32>(v, 0.0), 2.0 * params.max_speed));
}
