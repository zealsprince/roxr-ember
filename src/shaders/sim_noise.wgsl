// The curl noise texture, written once when the simulation starts. Its own
// shader, with no uniform: each texel is the curl of a vector potential of
// value noise on a lattice that wraps, so the texture tiles and a repeating
// sampler can read it at any scale. Two octaves, the finer at half
// strength. The curl of anything is divergence free, so stirring with it
// swirls the gas without squeezing it.

@group(0) @binding(0) var curl_out: texture_storage_3d<rgba16float, write>;

// Lattice cells across the texture in the coarser octave.
const PERIOD: i32 = 8;

fn pcg3(seed: vec3<u32>) -> vec3<u32> {
    var v = seed * 1664525u + 1013904223u;
    v.x += v.y * v.z;
    v.y += v.z * v.x;
    v.z += v.x * v.y;
    v ^= v >> vec3<u32>(16u);
    v.x += v.y * v.z;
    v.y += v.z * v.x;
    v.z += v.x * v.y;
    return v;
}

// Three values in -1..1 at a lattice point, wrapped every `period` cells.
fn lattice(cell: vec3<i32>, period: i32) -> vec3<f32> {
    let wrapped = ((cell % period) + period) % period;
    return vec3<f32>(pcg3(bitcast<vec3<u32>>(wrapped)) >> vec3<u32>(8u)) / 8388608.0 - 1.0;
}

// The potential: three value noises at once, with a quintic fade.
fn potential(p: vec3<f32>, period: i32) -> vec3<f32> {
    let cell = vec3<i32>(floor(p));
    let f = fract(p);
    let u = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);

    let a = mix(lattice(cell, period), lattice(cell + vec3<i32>(1, 0, 0), period), u.x);
    let b = mix(lattice(cell + vec3<i32>(0, 1, 0), period), lattice(cell + vec3<i32>(1, 1, 0), period), u.x);
    let c = mix(lattice(cell + vec3<i32>(0, 0, 1), period), lattice(cell + vec3<i32>(1, 0, 1), period), u.x);
    let d = mix(lattice(cell + vec3<i32>(0, 1, 1), period), lattice(cell + vec3<i32>(1, 1, 1), period), u.x);
    return mix(mix(a, b, u.y), mix(c, d, u.y), u.z);
}

fn curl_at(p: vec3<f32>, period: i32) -> vec3<f32> {
    let h = 0.05;
    let dx = (potential(p + vec3<f32>(h, 0.0, 0.0), period) - potential(p - vec3<f32>(h, 0.0, 0.0), period)) / (2.0 * h);
    let dy = (potential(p + vec3<f32>(0.0, h, 0.0), period) - potential(p - vec3<f32>(0.0, h, 0.0), period)) / (2.0 * h);
    let dz = (potential(p + vec3<f32>(0.0, 0.0, h), period) - potential(p - vec3<f32>(0.0, 0.0, h), period)) / (2.0 * h);
    return vec3<f32>(dy.z - dz.y, dz.x - dx.z, dx.y - dy.x);
}

@compute @workgroup_size(4, 4, 4)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = textureDimensions(curl_out);
    if (any(id >= size)) {
        return;
    }

    // In lattice cells of the coarse octave.
    let p = (vec3<f32>(id) + 0.5) / vec3<f32>(size) * f32(PERIOD);
    // A value noise's curl runs to about 2 on a side; this keeps the sum
    // around 1.
    let c = (curl_at(p, PERIOD) + 0.5 * curl_at(p * 2.0, 2 * PERIOD)) * 0.4;
    textureStore(curl_out, id, vec4<f32>(c, 0.0));
}
