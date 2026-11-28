// Depth of field for the particles. The particle pass splits each particle
// between four density images by how out of focus it is: the sharp one,
// which the march resolves as it always did, and three blurred layers. The
// blurred layers are resolved here into light at the output's size, the
// knee and the white reading every particle on the pixel as the march does,
// and averaged down to each layer's working size; then a soft disc spreads
// each by its layer's radius. The march adds the three back.
//
// Particles are light that nothing hides, so blurring each layer on its own
// and adding them is exact: a post blur by a depth image would smear the
// sharp strands in front of a soft background, and here nothing smears.
// The gas is left alone. It's soft already, and as a medium round
// everything it reads as the air the focus sits in.

@group(0) @binding(0) var<uniform> params: Params;

// The resolve's: what it writes, each layer's light at the near layer's
// working size; the layers' density it reads is the veil's, below.
@group(0) @binding(1) var lit_near: texture_storage_2d<rgba16float, write>;
@group(0) @binding(2) var lit_mid: texture_storage_2d<rgba16float, write>;
@group(0) @binding(3) var lit_far: texture_storage_2d<rgba16float, write>;

// The light of the blurred layers, at the near layer's working size: for
// each pixel of the texel, each layer's share of the light every particle on
// the pixel gives, averaged over the texel. Each pixel's four layers are
// read once for the three, since reading them is most of the cost.
@compute @workgroup_size(8, 8, 1)
fn resolve(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = textureDimensions(lit_near);
    if (any(id.xy >= size)) {
        return;
    }

    let scale = u32(params.dof_scale.x);
    let last = vec2<i32>(params.size) - 1;
    var sums = array<vec3<f32>, 3>(vec3<f32>(0.0), vec3<f32>(0.0), vec3<f32>(0.0));
    for (var y = 0u; y < scale; y++) {
        for (var x = 0u; x < scale; x++) {
            let pixel = min(vec2<i32>(id.xy * scale + vec2<u32>(x, y)), last);
            let layers = array<vec4<f32>, 3>(textureLoad(near, pixel, 0), textureLoad(mid, pixel, 0), textureLoad(far, pixel, 0));
            let defocused = layers[0].a + layers[1].a + layers[2].a;
            if (defocused <= 0.0) {
                continue;
            }
            let mass = defocused + textureLoad(sharp, pixel, 0).a;
            let shine = strand_shine(mass) / max(mass, 1e-5);
            let white = strand_white(mass) / max(mass, 1e-5);
            for (var k = 0; k < 3; k++) {
                sums[k] += layers[k].rgb * shine + vec3<f32>(layers[k].a * white);
            }
        }
    }
    let n = f32(scale * scale);
    textureStore(lit_near, vec2<i32>(id.xy), vec4<f32>(sums[0] / n, 1.0));
    textureStore(lit_mid, vec2<i32>(id.xy), vec4<f32>(sums[1] / n, 1.0));
    textureStore(lit_far, vec2<i32>(id.xy), vec4<f32>(sums[2] / n, 1.0));
}

// The middle and far layers' light taken down from the near layer's
// working size to their own, a box over each of their texels.
@group(0) @binding(4) var fine: texture_2d<f32>;
@group(0) @binding(5) var coarse: texture_storage_2d<rgba16float, write>;

fn shrink(id: vec2<u32>, ratio: u32) {
    let size = textureDimensions(coarse);
    if (any(id >= size)) {
        return;
    }

    let last = vec2<i32>(textureDimensions(fine)) - 1;
    var sum = vec3<f32>(0.0);
    for (var y = 0u; y < ratio; y++) {
        for (var x = 0u; x < ratio; x++) {
            sum += textureLoad(fine, min(vec2<i32>(id * ratio + vec2<u32>(x, y)), last), 0).rgb;
        }
    }
    textureStore(coarse, vec2<i32>(id), vec4<f32>(sum / f32(ratio * ratio), 1.0));
}

@compute @workgroup_size(8, 8, 1)
fn shrink_mid(@builtin(global_invocation_id) id: vec3<u32>) {
    shrink(id.xy, u32(params.dof_scale.y / params.dof_scale.x));
}

@compute @workgroup_size(8, 8, 1)
fn shrink_far(@builtin(global_invocation_id) id: vec3<u32>) {
    shrink(id.xy, u32(params.dof_scale.z / params.dof_scale.x));
}

// The blur's: a layer's light and where its blurred copy goes.
@group(0) @binding(6) var source: texture_2d<f32>;
@group(0) @binding(7) var blurred: texture_storage_2d<rgba16float, write>;

// Where a disc's edge starts to soften, as a share of its radius. Down, an
// out-of-focus point is a soft blob with no edge; up, a flat disc with a
// crisp rim, which on a dense layer reads as a pattern of coins.
const DISC_SOFT: f32 = 0.45;

// A soft disc `radius` texels wide over the layer's light round `id`,
// normalised by the weight it took in, so an edge of the image doesn't
// darken.
fn disc(id: vec2<u32>, radius: f32) {
    let size = textureDimensions(blurred);
    if (any(id >= size)) {
        return;
    }

    let reach = i32(ceil(radius + 0.5));
    let last = vec2<i32>(size) - 1;
    var sum = vec3<f32>(0.0);
    var weight = 0.0;
    for (var y = -reach; y <= reach; y++) {
        for (var x = -reach; x <= reach; x++) {
            let d = length(vec2<f32>(f32(x), f32(y)));
            let w = 1.0 - smoothstep(DISC_SOFT * radius, radius + 0.5, d);
            if (w <= 0.0) {
                continue;
            }
            let at = vec2<i32>(id) + vec2<i32>(x, y);
            if (any(at < vec2<i32>(0)) || any(at > last)) {
                continue;
            }
            sum += textureLoad(source, at, 0).rgb * w;
            weight += w;
        }
    }
    textureStore(blurred, vec2<i32>(id), vec4<f32>(sum / max(weight, 1e-5), 1.0));
}

@compute @workgroup_size(8, 8, 1)
fn blur_near(@builtin(global_invocation_id) id: vec3<u32>) {
    disc(id.xy, params.dof_layers.x / params.dof_scale.x);
}

@compute @workgroup_size(8, 8, 1)
fn blur_mid(@builtin(global_invocation_id) id: vec3<u32>) {
    disc(id.xy, params.dof_layers.y / params.dof_scale.y);
}

@compute @workgroup_size(8, 8, 1)
fn blur_far(@builtin(global_invocation_id) id: vec3<u32>) {
    disc(id.xy, params.dof_layers.z / params.dof_scale.z);
}

// The layers' density at the output's size, which the resolve reads too,
// and the veil's first step with depth of field on: every layer's density
// together, taken down to half the output's size, so a strand out of focus
// keeps the faint glow round it it had in focus.
@group(0) @binding(8) var sharp: texture_2d<f32>;
@group(0) @binding(9) var near: texture_2d<f32>;
@group(0) @binding(10) var mid: texture_2d<f32>;
@group(0) @binding(11) var far: texture_2d<f32>;
@group(0) @binding(12) var half_size: texture_storage_2d<rgba16float, write>;

@compute @workgroup_size(8, 8, 1)
fn veil_sum(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = textureDimensions(half_size);
    if (any(id.xy >= size)) {
        return;
    }

    let last = vec2<i32>(textureDimensions(sharp)) - 1;
    var sum = vec3<f32>(0.0);
    for (var y = 0; y < 2; y++) {
        for (var x = 0; x < 2; x++) {
            let pixel = min(vec2<i32>(id.xy) * 2 + vec2<i32>(x, y), last);
            sum += textureLoad(sharp, pixel, 0).rgb + textureLoad(near, pixel, 0).rgb + textureLoad(mid, pixel, 0).rgb + textureLoad(far, pixel, 0).rgb;
        }
    }
    textureStore(half_size, vec2<i32>(id.xy), vec4<f32>(sum * 0.25, 1.0));
}
