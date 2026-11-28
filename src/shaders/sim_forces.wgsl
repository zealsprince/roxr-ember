// Injection and forces, one pass since each cell needs only itself and its
// six neighbours' velocity. Reads velocity, smoke, the curl's strength and
// the curl noise, writes the next velocity and smoke.
//
// In order: each jet holds the cells at its root at a floor of heat and
// smoke in its own colour and pushes them out along its direction; heat
// cools and smoke thins, both faster towards the cube's faces; the swirl
// pulls the gas round a tumbling axis; curl noise stirs it once it's left
// the roots; vorticity confinement feeds the small curls. Nothing pulls in
// any one direction, so there is no up. Everything is clamped before it's
// stored.

@group(0) @binding(1) var velocity_in: texture_3d<f32>;
@group(0) @binding(2) var smoke_in: texture_3d<f32>;
@group(0) @binding(3) var vorticity: texture_3d<f32>;
@group(0) @binding(4) var curl_noise: texture_3d<f32>;
@group(0) @binding(5) var repeat: sampler;
@group(0) @binding(6) var velocity_out: texture_storage_3d<rgba16float, write>;
@group(0) @binding(7) var smoke_out: texture_storage_3d<rgba16float, write>;

// How thick the cold skin over the sphere is, in cells, and how fast gas
// dies in it, a rate a second. Up, the sphere stays darker between its
// vents; down, the jets' glow spreads over it.
const SKIN: f32 = 10.0;
const SKIN_DECAY: f32 = 8.0;

// How thick the band round the orb's equator a kick throws out is, as the
// sine of its latitude, and how far out the throw reaches, in the orb's
// radii. Up on the first, the ring is a fat belt; up on the second, it's
// pushed further before it coasts.
const RING_WIDTH: f32 = 0.12;
const RING_REACH: f32 = 2.0;

// How fast gas dies in the drain's heart, a rate a second. Up, what the hole
// swallows goes dark the moment it arrives; down, it piles up glowing there.
const DRAIN_DECAY: f32 = 6.0;

// How bright a gap between a bar's segments burns against a lit segment.
// Up, a bar is one solid column of glow; down, its segments stand apart as
// rungs of light.
const SEGMENT_GAP: f32 = 0.3;

// The heat and smoke a click's puff holds the gas at, at its middle. Up, a
// click flashes a ball of glow; down, it only pushes.
const PUFF_HEAT: f32 = 0.9;
const PUFF_SMOKE: f32 = 0.3;

// How fast the gas under a hovering pointer takes up the eddy's speed, a
// rate a second. Up, the gas wheels round the pointer at once; down, it
// leans into the turn slowly.
const EDDY_GRIP: f32 = 2.0;

// The smoke a blast's fireball lays, at full heat. Up, every blast leaves a
// thick cloud; down, the smoke is its jets' alone.
const BLAST_SMOKE: f32 = 0.5;
// How wide a lump of a fireball's boiling edge is, in cells.
const BLAST_LUMP: f32 = 4.0;

fn strength(id: vec3<i32>) -> f32 {
    return textureLoad(vorticity, clamped(id), 0).r;
}

// The orb's flow: the same swirl, held off the cube's faces along its
// axis, and near the orb's skin the gas taken up whole, round it and slowly
// out, away from the jets' roots.
fn orb_flow(v_in: vec3<f32>, p: vec3<f32>, near_root: f32, dt: f32) -> vec3<f32> {
    var v = v_in;
    let axis = params.swirl_axis.xyz;
    let off = p - axis * dot(p, axis);
    let across = length(off);
    if (across <= 0.5 || params.swirl_speed <= 0.0) {
        return v;
    }

    let around = cross(axis, off) / across;
    let reach = select(params.swirl_radius / across, across / params.swirl_radius, across < params.swirl_radius);
    let target_speed = params.swirl_speed * reach;
    var grip = params.swirl_grip;
    if (params.swirl_height > 0.0) {
        grip *= 1.0 - smoothstep(params.swirl_height, 2.0 * params.swirl_height, abs(dot(p, axis)));
    }
    v += around * (target_speed - dot(v, around)) * (1.0 - exp(-grip * dt));

    let r = length(p);
    if (params.orb_grip > 0.0 && params.radius > 0.0) {
        let height = max(r - params.radius, 0.0);
        let hold = (1.0 - smoothstep(0.4 * params.orb_shell, params.orb_shell, height)) * (1.0 - near_root);
        let goal = around * target_speed + (p / r) * params.orb_peel * height;
        v += (goal - v) * (1.0 - exp(-params.orb_grip * hold * dt));
    }

    // A kick throws the gas round the equator straight out as one ring:
    // a floor on its outward speed in a thin band round the equator, fading
    // out a little way off the orb so the ring leaves rather than streams.
    if (params.ring > 0.0 && params.radius > 0.0) {
        let out = p / r;
        let latitude = dot(out, axis) / RING_WIDTH;
        let near = 1.0 - smoothstep(params.radius, RING_REACH * params.radius, r);
        let w = exp(-latitude * latitude) * near;
        v += out * max(params.ring * w - dot(v, out), 0.0);
    }
    return v;
}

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

    let dt = params.dt;
    let p = centre(id);
    let r = length(p);

    var v = textureLoad(velocity_in, id, 0).xyz;
    let s = textureLoad(smoke_in, id, 0);
    var density = s.r;
    var heat = s.g;
    // The colour rides the smoke premultiplied, so it's divided out to mix.
    var colour = s.ba / max(density, 1e-4);

    // The jets. Floors, so a held jet can't pile up more than its target,
    // and a pull towards its speed along its direction. Where a jet is
    // loud it repaints the gas in its own colour.
    var near_root = 0.0;
    for (var e = 0u; e < params.count; e++) {
        // A jet that lays nothing, a dead branch or a finished burst, gives
        // the gas nothing either.
        if (params.origins[e].w <= 0.0) {
            continue;
        }

        // A bar gives off gas along its whole lit height, its segments
        // hotter than the gaps between them, so the smoke over it carries
        // their light up as it rolls.
        let bar = column(e, p);
        let w = max(jet(e, p), bar.x);
        if (w <= 0.0) {
            continue;
        }

        let energy = params.origins[e].w;
        let dir = params.directions[e].xyz;
        let push = select(w, max(jet(e, p), bar.x * bar.y), bar.x > 0.0);
        let speed = params.directions[e].w * push;
        var lit = 1.0;
        if (bar.x > 0.0) {
            let cell = fract((p.y - params.seed.y) / max(params.seed.z, 1.0));
            lit = SEGMENT_GAP + (1.0 - SEGMENT_GAP) * smoothstep(0.1, 0.35, cell) * (1.0 - smoothstep(0.65, 0.9, cell));
        }
        heat = max(heat, params.jet_heat * energy * params.extras[e].y * w * lit);
        density = max(density, params.jet_smoke * min(0.25 + energy, 1.5) * w);
        colour = mix(colour, params.colours[e].xy, min(w * (0.3 + 2.0 * energy), 1.0));
        v += dir * max(speed - dot(v, dir), 0.0);
        near_root = max(near_root, w);
    }

    // A blast's fireball: its heat held over a ball that grows as it
    // burns, white past 1 at the heart, and smoke in its colour that stays
    // once the fire has cooled.
    for (var b = 0u; b < u32(params.tempo.z); b++) {
        let fire = params.blast_fire[b];
        // Lumpy, so the ball boils at its edge instead of growing as a
        // smooth sphere: the curl noise's own swirl, drifting.
        let lump = textureSampleLevel(curl_noise, repeat, p / (8.0 * BLAST_LUMP) + vec3<f32>(0.37 * f32(b), 0.1 * params.time, 0.0), 0.0).xyz;
        let d = distance(p, params.blasts[b].xyz) / (fire.x * (0.75 + 0.35 * length(lump)));
        let w = exp(-d * d * d * d);
        if (w > 0.01) {
            heat = max(heat, fire.y * w);
            density = max(density, BLAST_SMOKE * min(fire.y, 1.0) * w);
            colour = mix(colour, fire.zw, min(w * 2.0 * fire.y, 1.0));
            near_root = max(near_root, w * min(fire.y, 1.0));
        }
    }

    // The pointer's hand. A click puffs glow of the nearest band's colour
    // where it lands, a hovering pointer turns a slow eddy round its line
    // of sight, and a held drag pulls the gas along with it. The click's
    // push itself is a divergence, in the divergence pass.
    let hand = hand_at(p);
    if (hand > 0.01) {
        let puff = params.touch.z * hand;
        if (puff > 0.0) {
            heat = max(heat, PUFF_HEAT * puff);
            density = max(density, PUFF_SMOKE * puff);
            colour = mix(colour, params.touch.xy, min(puff, 1.0));
        }

        let q = p - params.poke.xyz;
        let off = q - params.sight.xyz * dot(q, params.sight.xyz);
        let turn = cross(params.sight.xyz, off) / max(length(off), 1e-3);
        v += turn * params.hand.y * hand * (1.0 - exp(-EDDY_GRIP * dt));
        v += (params.stir.xyz - v) * hand * (1.0 - exp(-params.stir.w * dt));
    }

    // Cool and thin, faster on a sphere towards the faces so nothing ever
    // reaches one: the gas leaves through any side and no face shows.
    let fade = params.fade_decay * faded(p);

    // The sphere is cold: gas that spreads over it away from a jet's root
    // dies fast, so the body stays dark between its vents.
    var cold = 0.0;
    if (params.radius > 0.0) {
        cold = params.skin * SKIN_DECAY * (1.0 - smoothstep(0.0, SKIN, r - params.radius)) * (1.0 - near_root);
    }
    // What the drain draws in goes: the gas there thins as it arrives.
    cold += DRAIN_DECAY * drained(p) * params.drain.w * (1.0 - near_root);
    heat *= exp(-(params.cooling + fade + cold) * dt);
    density *= exp(-(params.density_decay + fade + cold) * dt);

    // The swirl, a Rankine vortex round an axis through the centre that
    // tumbles slowly: solid turning inside its radius, falling off outside.
    // The orb's flow is its own, so the other scenes' swirl stays as it was
    // built, to the bit.
    let axis = params.swirl_axis.xyz;
    let off = p - axis * dot(p, axis);
    let across = length(off);
    if (params.swirl_height > 0.0 || params.orb_grip > 0.0) {
        v = orb_flow(v, p, near_root, dt);
    } else if (across > 0.5 && params.swirl_speed > 0.0) {
        let around = cross(axis, off) / across;
        let reach = select(params.swirl_radius / across, across / params.swirl_radius, across < params.swirl_radius);
        let target_speed = params.swirl_speed * reach;
        v += around * (target_speed - dot(v, around)) * (1.0 - exp(-params.swirl_grip * dt));
    }

    // Stirring: the curl noise, drifting, wherever there's gas, held off at
    // the roots so a jet leaves straight before it breaks. Being a curl it
    // stirs rather than squeezes, and the jet tears into folding ribbons.
    let gas = clamp(heat + 2.0 * density, 0.0, 1.0);
    let from_root = select(r - params.radius, length(p) + params.calm_root, params.radius <= 0.0);
    let calm = smoothstep(0.0, params.calm_root, from_root) * (1.0 - near_root);
    if (gas * calm > 0.01) {
        let drift = params.time * params.turbulence_rate;
        let q = p / (8.0 * params.turbulence_scale);
        let a = textureSampleLevel(curl_noise, repeat, q + vec3<f32>(0.0, 0.31, 0.17) * drift, 0.0).xyz;
        let b = textureSampleLevel(curl_noise, repeat, q * 1.9 - vec3<f32>(0.23, 0.0, 0.41) * drift, 0.0).xyz;
        v += (a + 0.5 * b) * (params.turbulence * gas * calm * dt);
    }

    // Vorticity confinement: push along the curl's gradient, crossed with
    // the curl, to put back the small curls the advection blurs away.
    let x = vec3<i32>(1, 0, 0);
    let y = vec3<i32>(0, 1, 0);
    let z = vec3<i32>(0, 0, 1);
    let gradient = 0.5 * vec3<f32>(
        strength(id + x) - strength(id - x),
        strength(id + y) - strength(id - y),
        strength(id + z) - strength(id - z),
    );
    let towards = gradient / (length(gradient) + 1e-4);
    v += params.confinement * cross(towards, curl(velocity_in, id)) * dt;

    // Drag, then the speed limit.
    v *= exp(-params.velocity_decay * dt);
    let speed = length(v);
    if (speed > params.max_speed) {
        v *= params.max_speed / speed;
    }

    density = clamp(density, 0.0, params.max_density);
    heat = clamp(heat, 0.0, params.max_heat);
    colour = clamp(colour, vec2<f32>(-0.4), vec2<f32>(0.4));

    let limit = max(params.max_density, params.max_heat);
    textureStore(velocity_out, id, tame(vec4<f32>(v, 0.0), 2.0 * params.max_speed));
    textureStore(smoke_out, id, tame(vec4<f32>(density, heat, colour * density), 2.0 * limit));
}
