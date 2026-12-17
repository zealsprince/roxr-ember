@group(0) @binding(1) var pressure_in: texture_3d<f32>;
@group(0) @binding(2) var divergence_in: texture_3d<f32>;
@group(0) @binding(3) var pressure_out: texture_storage_3d<r16float, write>;

// One neighbour's share of the sum, and whether it counts as open. A neighbour past the edge is open
// and adds nothing, one inside the sphere is neither.
fn neighbour(next: vec3<i32>, top: vec3<i32>, half: f32, radius: f32) -> vec2<f32> {
    let at = clamp(next, vec3<i32>(0), top);
    let past = any(next != at);
    let wall = length(vec3<f32>(at) + 0.5 - half) < radius;

    let pressure = textureLoad(pressure_in, at, 0).r;
    return vec2<f32>(select(0.0, pressure, !past && !wall), select(0.0, 1.0, past || !wall));
}

// Written flat on purpose. As a loop over an array of steps with a branch for each neighbour, Metal
// on an M1 Pro took 31 ms for the 30 passes at 160 cells. This takes 18.
@compute @workgroup_size(4, 4, 4)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let n = i32(params.n);
    let id = vec3<i32>(gid);
    let top = vec3<i32>(n - 1);
    if (any(id > top)) {
        return;
    }

    let half = 0.5 * f32(params.n);
    let radius = params.radius;

    var sum = vec2<f32>(0.0);
    sum += neighbour(id + vec3<i32>(1, 0, 0), top, half, radius);
    sum += neighbour(id + vec3<i32>(-1, 0, 0), top, half, radius);
    sum += neighbour(id + vec3<i32>(0, 1, 0), top, half, radius);
    sum += neighbour(id + vec3<i32>(0, -1, 0), top, half, radius);
    sum += neighbour(id + vec3<i32>(0, 0, 1), top, half, radius);
    sum += neighbour(id + vec3<i32>(0, 0, -1), top, half, radius);

    let divergence = textureLoad(divergence_in, id, 0).r;
    let pressure = (sum.x - divergence) / max(sum.y, 1.0);
    let wall = length(vec3<f32>(id) + 0.5 - half) < radius;
    textureStore(pressure_out, id, select(tame(vec4<f32>(pressure), 10000.0), vec4<f32>(0.0), wall));
}
