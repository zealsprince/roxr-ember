@group(0) @binding(0) var<uniform> params: Params;
@group(0) @binding(1) var smoke: texture_3d<f32>;
@group(0) @binding(2) var filtered: sampler;
@group(0) @binding(3) var light: texture_storage_3d<rgba16float, write>;

const VENT_REACH: f32 = 0.07;

const FIRE_REACH: f32 = 0.04;

const FOCUS_REACH: f32 = 0.05;

const FOCUS_LIGHT: f32 = 0.8;

const BOLT_REACH: f32 = 0.06;
const BOLT_LIGHT: f32 = 3.0;
const BOLT_TINT: vec3<f32> = vec3<f32>(0.8, 0.86, 1.0);

const SHADOW_STEP: f32 = 0.0125;
const SHADOW_STEPS: u32 = 64u;

const SHADOW_SOFT: f32 = 0.6;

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

    if (params.bolt_from.w > 0.0) {
        // A bolt lights the smoke round its whole length, not only where it struck.
        // The bolt is as long as the world is tall and the world repeats, so each cell is
        // measured from its copy nearest the bolt's middle.
        let a = params.bolt_from.xyz;
        let span = params.bolt_to.xyz - a;
        let middle = a + 0.5 * span;
        let q = middle + (p - middle) - round(p - middle);
        let t = clamp(dot(q - a, span) / max(dot(span, span), 1e-6), 0.0, 1.0);
        let d = distance(q, a + span * t) / BOLT_REACH;
        vent += BOLT_TINT * (params.bolt_from.w * BOLT_LIGHT / (1.0 + d * d));
    }

    if (params.glow.w > 0.0) {
        let d = max(distance(p, params.focus.xyz) - params.focus.w, 0.0) / FOCUS_REACH;
        vent += params.glow.rgb * FOCUS_LIGHT / (1.0 + d * d);
    }

    var fire = smoke_at(smoke, filtered, p).y;
    for (var i = 0u; i < 6u; i++) {
        let axis = vec3<f32>(f32(i == 0u) - f32(i == 1u), f32(i == 2u) - f32(i == 3u), f32(i == 4u) - f32(i == 5u));
        fire += 0.5 * smoke_at(smoke, filtered, p + axis * FIRE_REACH).y;
    }
    textureStore(light, id, vec4<f32>(vent, fire / 4.0));
}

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

    var around = 0.0;
    for (var i = 0u; i < 6u; i++) {
        let axis = vec3<f32>(f32(i == 0u) - f32(i == 1u), f32(i == 2u) - f32(i == 3u), f32(i == 4u) - f32(i == 5u));
        around += ink_density(smoke_at(smoke, filtered, p + axis * OPEN_REACH).x);
        around += 0.5 * ink_density(smoke_at(smoke, filtered, p + axis * 2.5 * OPEN_REACH).x);
    }
    let open = exp(-around * OPEN_STRENGTH);

    textureStore(light, id, vec4<f32>(through, open, 0.0, 0.0));
}
