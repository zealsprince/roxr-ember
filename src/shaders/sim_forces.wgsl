@group(0) @binding(1) var velocity_in: texture_3d<f32>;
@group(0) @binding(2) var smoke_in: texture_3d<f32>;
@group(0) @binding(3) var vorticity: texture_3d<f32>;
@group(0) @binding(4) var curl_noise: texture_3d<f32>;
@group(0) @binding(5) var repeat: sampler;
@group(0) @binding(6) var velocity_out: texture_storage_3d<rgba16float, write>;
@group(0) @binding(7) var smoke_out: texture_storage_3d<rgba16float, write>;

const SKIN: f32 = 10.0;
const SKIN_DECAY: f32 = 8.0;

const RING_WIDTH: f32 = 0.12;
const RING_REACH: f32 = 2.0;

const DRAIN_DECAY: f32 = 6.0;

const EDDY_GRIP: f32 = 2.0;

const BLAST_SMOKE: f32 = 0.5;

const BLAST_LUMP: f32 = 4.0;

// A puff's smoke: how big its lumps are in cells, how fast they drift, and how big the smoke
// is beside the jet's push before the lumps.
const PUFF_LUMP: f32 = 3.0;
const PUFF_DRIFT: f32 = 0.14;
const PUFF_SIZE: f32 = 0.8;
// A puff's push is wider than its smoke and wanders off its line, so the smoke rolls out as a
// plume. A push as narrow as the smoke throws it in a straight column.
const PUFF_PUSH: f32 = 0.3;
const PUFF_WANDER: f32 = 1.3;
const PUFF_WANDER_GRAIN: f32 = 5.0;
const PUFF_WANDER_RATE: f32 = 0.11;
// How fast a puff's smoke fills in, a second. Set at once, a beat's smoke pops into view.
const PUFF_FILL: f32 = 2.2;

const CLOUD_REACH: f32 = 0.3;
const CLOUD_LUMPS: f32 = 2.5;
const CLOUD_LUMPY: f32 = 0.2;

// A fission cluster's own smoke: a lumpy ball round its centre, `trails[e].y` cells across.
fn cloud_at(e: u32, p: vec3<f32>) -> f32 {
    let size = params.trails[e].y;
    let lump = textureSampleLevel(curl_noise, repeat, p / (8.0 * CLOUD_LUMPS) + vec3<f32>(0.29 * f32(e), 0.05 * params.time, 0.11 * f32(e)), 0.0).xyz;
    let d = distance(p, params.origins[e].xyz) / max(size * (CLOUD_REACH + CLOUD_LUMPY * lump.x), 1.0);
    return exp(-d * d);
}

fn strength(id: vec3<i32>) -> f32 {
    return textureLoad(vorticity, clamped(id), 0).r;
}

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

    var colour = s.ba / max(density, 1e-4);

    var near_root = 0.0;
    for (var e = 0u; e < params.count; e++) {
        if (params.origins[e].w <= 0.0) {
            continue;
        }

        if (params.seed.x > 2.5) {
            // Dust has no smoke of its own.
            if (params.trails[e].x > 2.5 && params.trails[e].x < 3.5) {
                continue;
            }
            let cloud = cloud_at(e, p);
            if (cloud > 0.01) {
                let energy = params.origins[e].w;
                density = max(density, params.jet_smoke * min(0.3 + energy, 1.3) * cloud);
                heat = max(heat, params.jet_heat * params.colours[e].z * cloud);
                colour = mix(colour, params.colours[e].xy, min(cloud * (0.3 + 2.0 * energy), 1.0));
            }
            continue;
        }

        let w = jet(e, p);
        if (w <= 0.0) {
            continue;
        }

        let energy = params.origins[e].w;
        let dir = params.directions[e].xyz;
        let speed = params.directions[e].w * w;
        heat = max(heat, params.jet_heat * energy * params.extras[e].y * w);

        // A puff's smoke goes in through noise that drifts, so its edge is lumps that come and
        // go and the source never shows as a shape of its own.
        var smoky = w;
        if (puffs()) {
            let at = p / (8.0 * PUFF_LUMP) + vec3<f32>(0.31 * f32(e), 0.0, 0.17 * f32(e));
            let slow = textureSampleLevel(curl_noise, repeat, at + vec3<f32>(0.0, PUFF_DRIFT * params.time, 0.0), 0.0).x;
            let fine = textureSampleLevel(curl_noise, repeat, at * 2.3 - vec3<f32>(PUFF_DRIFT * params.time, 0.0, 0.0), 0.0).y;
            let size = max(PUFF_SIZE + params.seed.y * (slow + 0.5 * fine), 0.2);
            smoky = pow(w, 1.0 / (size * size));
        }
        let smoke = params.jet_smoke * min(0.25 + energy, 1.5) * smoky;
        if (puffs()) {
            density += max(smoke - density, 0.0) * (1.0 - exp(-PUFF_FILL * dt));

            let grain = p / (8.0 * PUFF_WANDER_GRAIN) + vec3<f32>(0.19 * f32(e), PUFF_WANDER_RATE * params.time, 0.23 * f32(e));
            let wander = textureSampleLevel(curl_noise, repeat, grain, 0.0).xyz;
            let aim = normalize(dir + PUFF_WANDER * wander);
            v += aim * max(params.directions[e].w * pow(w, PUFF_PUSH) - dot(v, aim), 0.0);
        } else {
            density = max(density, smoke);
            v += dir * max(speed - dot(v, dir), 0.0);
        }
        colour = mix(colour, params.colours[e].xy, min(smoky * (0.3 + 2.0 * energy), 1.0));
        near_root = max(near_root, w);
    }

    for (var b = 0u; b < u32(params.tempo.z); b++) {
        let fire = params.blast_fire[b];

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

    let hand = hand_at(p);
    if (hand > 0.01) {
        let q = p - params.poke.xyz;
        let off = q - params.sight.xyz * dot(q, params.sight.xyz);
        let turn = cross(params.sight.xyz, off) / max(length(off), 1e-3);
        v += turn * params.hand.y * hand * (1.0 - exp(-EDDY_GRIP * dt));
        v += (params.stir.xyz - v) * hand * (1.0 - exp(-params.stir.w * dt));
    }

    let fade = params.fade_decay * faded(p);

    var cold = 0.0;
    if (params.radius > 0.0) {
        cold = params.skin * SKIN_DECAY * (1.0 - smoothstep(0.0, SKIN, r - params.radius)) * (1.0 - near_root);
    }

    cold += DRAIN_DECAY * drained(p) * params.drain.w * (1.0 - near_root);
    heat *= exp(-(params.cooling + fade + cold) * dt);
    density *= exp(-(params.density_decay + fade + cold) * dt);

    // The orb's flow is separate, so the other scenes' swirl stays bit-identical.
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
