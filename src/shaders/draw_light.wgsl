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
// How far the orb's or the head's light carries off its skin, in sides,
// before it's fallen to half. Up, the gas round it glows its colour further
// out; down, only gas touching it.
const FOCUS_REACH: f32 = 0.05;
// How brightly the orb or the head lights the gas round it, per unit of its
// strength. Up, the ribbons near the orb and the trail near the head wash in
// its colour; down, the gas only glows by its own heat.
const FOCUS_LIGHT: f32 = 0.8;

// The shadow march towards the key light: its step in sides and its most
// steps, enough to cross the visible ball from anywhere in it. Down on the
// step, sharper shadow edges for more cost.
const SHADOW_STEP: f32 = 0.0125;
const SHADOW_STEPS: u32 = 64u;
// How much softer the shadows are than the smoke's own extinction. Up,
// light reaches deeper into a plume and the folds go pale; down, every
// fold behind another is black.
const SHADOW_SOFT: f32 = 0.6;
// How far round a point the ambient occlusion looks, in sides, and how hard
// the smoke there shuts the ambient out. Up on either, the hollows in a
// plume darken.
const OPEN_REACH: f32 = 0.02;
const OPEN_STRENGTH: f32 = 0.9;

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

    // The orb or the head lights the gas round it in its own colour.
    if (params.glow.w > 0.0) {
        let d = max(distance(p, params.focus.xyz) - params.focus.w, 0.0) / FOCUS_REACH;
        vent += params.glow.rgb * FOCUS_LIGHT / (1.0 + d * d);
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

// For lit smoke, in place of `main`: per cell, x how much of the key light
// gets through the smoke between it and the light, y how open it is to the
// ambient light round it. One march a cell towards the light, at half the
// grid's resolution, so the shadows are soft but every fold is shaded by
// the folds in front of it.
@compute @workgroup_size(4, 4, 4)
fn shadow(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = textureDimensions(light);
    if (any(id >= size)) {
        return;
    }

    let p = (vec3<f32>(id) + 0.5) / vec3<f32>(size) - 0.5;
    let towards = params.key.xyz;

    var depth = 0.0;
    for (var i = 1u; i <= SHADOW_STEPS; i++) {
        let q = p + towards * (f32(i) * SHADOW_STEP);
        if (dot(q, q) > 0.25) {
            break;
        }
        depth += ink_density(smoke_at(smoke, filtered, q).x);
    }
    let through = exp(-depth * SHADOW_STEP * params.shape.x * SHADOW_SOFT);

    // Twelve taps round the cell, the near ones counting double: smoke
    // all round shuts out the ambient light, smoke on one side half of it.
    var around = 0.0;
    for (var i = 0u; i < 6u; i++) {
        let axis = vec3<f32>(f32(i == 0u) - f32(i == 1u), f32(i == 2u) - f32(i == 3u), f32(i == 4u) - f32(i == 5u));
        around += ink_density(smoke_at(smoke, filtered, p + axis * OPEN_REACH).x);
        around += 0.5 * ink_density(smoke_at(smoke, filtered, p + axis * 2.5 * OPEN_REACH).x);
    }
    let open = exp(-around * OPEN_STRENGTH);

    textureStore(light, id, vec4<f32>(through, open, 0.0, 0.0));
}
