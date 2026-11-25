// The light volume, at half the grid's resolution, rebuilt every frame.
// Reads smoke, writes light. Per cell: r the transmittance from the sphere's
// surface out to the cell along its radius, g the transmittance from the top
// of the cube down to the cell for the faint light from above, b how much the
// emitters aim the lamp at the cell's direction, a the heat round the cell,
// which lights the smoke near a flame. The march samples it, so
// smoke near the sphere glows and smoke behind smoke falls dark.

@group(0) @binding(0) var<uniform> params: Params;
@group(0) @binding(1) var smoke: texture_3d<f32>;
@group(0) @binding(2) var filtered: sampler;
@group(0) @binding(3) var light: texture_storage_3d<rgba16float, write>;

const LAMP_STEPS: u32 = 24u;
const SKY_STEPS: u32 = 12u;
// How far the fire's light reaches into the smoke round it, in sides. Up,
// smoke further from a flame warms; down, only smoke touching it does.
const FIRE_REACH: f32 = 0.04;

@compute @workgroup_size(4, 4, 4)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = textureDimensions(light);
    if (any(id >= size)) {
        return;
    }

    let p = (vec3<f32>(id) + 0.5) / vec3<f32>(size) - 0.5;
    let r = length(p);
    let outward = select(vec3<f32>(0.0, 1.0, 0.0), p / r, r > 1e-4);
    let sigma = params.shape.z;

    // Out from the surface to the cell. A cell inside the sphere gets the
    // surface's full light, so cells straddling it interpolate cleanly.
    let ds = max(r - params.radius, 0.0) / f32(LAMP_STEPS);
    var depth = 0.0;
    for (var i = 0u; i < LAMP_STEPS; i++) {
        let q = outward * (params.radius + ds * (f32(i) + 0.5));
        depth += smoke_at(smoke, filtered, q).r;
    }
    let lamp = exp(-depth * ds * sigma);

    // Up to the cube's top, with the sphere's own shadow below it.
    let dy = (0.5 - p.y) / f32(SKY_STEPS);
    var above = 0.0;
    for (var i = 0u; i < SKY_STEPS; i++) {
        let q = p + vec3<f32>(0.0, dy * (f32(i) + 0.5), 0.0);
        above += smoke_at(smoke, filtered, q).r;
    }
    let under = select(0.0, 1.0 - smoothstep(params.radius * 0.7, params.radius * 1.15, length(p.xz)), p.y < 0.0);
    let sky = exp(-above * dy * sigma) * (1.0 - under);

    let aim = 0.6 + 0.6 * emitter_lobes(outward, 5.0);

    // The fire's light here: the heat around the cell, nearer counting
    // more and below counting most, since flame lights the smoke it rises
    // into. Seven taps, so it stays a soft glow and never a shape.
    var fire = smoke_at(smoke, filtered, p).g;
    for (var i = 0u; i < 6u; i++) {
        let axis = vec3<f32>(f32(i == 0u) - f32(i == 1u), f32(i == 2u) - f32(i == 3u), f32(i == 4u) - f32(i == 5u));
        let down = select(1.0, 1.6, i == 3u);
        fire += 0.5 * down * smoke_at(smoke, filtered, p + axis * FIRE_REACH).g;
    }
    textureStore(light, id, vec4<f32>(lamp, sky, aim, fire / 4.3));
}
