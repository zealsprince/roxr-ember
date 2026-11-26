// The light volume, at half the grid's resolution, rebuilt every frame.
// Reads smoke, writes light. Per cell: rgb the light the jets' roots throw
// on it, each in its own colour and falling off with distance, so smoke by
// a vent glows the vent's colour; a the heat round the cell, which lights
// the smoke near glowing gas. The sphere is dark and lights nothing itself.

@group(0) @binding(0) var<uniform> params: Params;
@group(0) @binding(1) var smoke: texture_3d<f32>;
@group(0) @binding(2) var filtered: sampler;
@group(0) @binding(3) var light: texture_storage_3d<rgba16float, write>;

// How far a vent's light carries, in sides, before it's fallen to half.
// Up, the smoke round each root washes in its colour further out; down,
// only smoke at the root itself glows.
const VENT_REACH: f32 = 0.07;
// How far the glowing gas's light reaches into the smoke round it, in
// sides. Up, smoke further from a jet warms; down, only smoke touching it.
const FIRE_REACH: f32 = 0.04;

@compute @workgroup_size(4, 4, 4)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = textureDimensions(light);
    if (any(id >= size)) {
        return;
    }

    let p = (vec3<f32>(id) + 0.5) / vec3<f32>(size) - 0.5;

    var vent = vec3<f32>(0.0);
    for (var i = 0u; i < params.emitter_count; i++) {
        let e = params.emitters[i];
        let d = distance(p, e.xyz) / VENT_REACH;
        vent += params.colours[i].rgb * e.w / (1.0 + d * d);
    }

    // Seven taps of heat round the cell, nearer counting more, so it stays
    // a soft glow and never a shape.
    var fire = smoke_at(smoke, filtered, p).y;
    for (var i = 0u; i < 6u; i++) {
        let axis = vec3<f32>(f32(i == 0u) - f32(i == 1u), f32(i == 2u) - f32(i == 3u), f32(i == 4u) - f32(i == 5u));
        fire += 0.5 * smoke_at(smoke, filtered, p + axis * FIRE_REACH).y;
    }
    textureStore(light, id, vec4<f32>(vent, fire / 4.0));
}
