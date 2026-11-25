// Injection, burning and forces, one pass since each cell needs only itself
// and its six neighbours' velocity. Reads velocity, smoke and the curl's
// strength, writes the next velocity and smoke.
//
// In order: the emitters hold the shell above their spots at a floor of
// fuel, heat and smoke and push it outward; fuel that's hot enough burns
// into heat and smoke; heat cools, smoke and fuel thin, and both fade near
// the cube's faces; heat lifts and smoke weighs; the swirl pulls the gas
// round the vertical axis toward a set speed; a field of noise shakes the
// hot gas; vorticity confinement feeds the small curls; high up, a draft
// carries what's left out of the top. Everything is clamped before it's
// stored.

@group(0) @binding(1) var velocity_in: texture_3d<f32>;
@group(0) @binding(2) var smoke_in: texture_3d<f32>;
@group(0) @binding(3) var vorticity: texture_3d<f32>;
@group(0) @binding(4) var velocity_out: texture_storage_3d<rgba16float, write>;
@group(0) @binding(5) var smoke_out: texture_storage_3d<rgba16float, write>;

fn strength(id: vec3<i32>) -> f32 {
    return textureLoad(vorticity, clamped(id), 0).r;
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
    let normal = p / r;

    var v = textureLoad(velocity_in, id, 0).xyz;
    let s = textureLoad(smoke_in, id, 0);
    var density = s.r;
    var temperature = s.g;
    var fuel = s.b;

    // Inject. Floors, so a held emitter can't pile up more than its target.
    let at = shell(r);
    if (max(at.x, at.y) > 0.0) {
        let spot = spots(normal) * at;
        fuel = max(fuel, params.seep_fuel * spot.x + params.burst_fuel * spot.y);
        temperature = max(temperature, params.seep_heat * spot.x + params.burst_heat * spot.y);
        density = max(density, params.seep_smoke * spot.x);

        let speed = params.seep_speed * spot.x + params.burst_speed * spot.y;
        v += normal * max(speed - dot(v, normal), 0.0);
    }

    // Burn: past the ignition temperature fuel goes at its rate, giving
    // heat and smoke.
    let lit = smoothstep(params.ignition, 2.0 * params.ignition, temperature);
    let burned = fuel * (1.0 - exp(-params.burn_rate * dt)) * lit;
    fuel -= burned;
    temperature += burned * params.heat_per_fuel;
    density += burned * params.smoke_per_fuel;

    // Cool and thin, faster in the layer along the cube's faces so smoke
    // that reaches them goes instead of piling up.
    // The layer is measured from a cylinder round the axis and from the
    // floor, so what the swirl flings out fades on a round edge, not on the
    // box's. Smoke also thins as it climbs into the cube's top, so a rising
    // plume fades out on its way up instead of pooling under the top face.
    let half = 0.5 * f32(params.n);
    let edge = min(half - length(p.xz), p.y + half);
    let near_wall = 1.0 - smoothstep(0.0, params.wall, edge);
    let wall = params.wall_decay * near_wall;
    let high = smoothstep(params.updraft_from, 0.5 * f32(params.n), p.y);
    temperature *= exp(-(params.cooling + wall) * dt);
    density *= exp(-(params.density_decay + wall + params.rise_thinning * high) * dt);
    fuel *= exp(-(params.fuel_decay + wall) * dt);

    // Heat rises, smoke sinks a little.
    v.y += (params.buoyancy * temperature - params.weight * density) * dt;

    // The swirl, a Rankine vortex round the vertical axis through the
    // sphere: solid turning inside its radius, falling off outside.
    let across = length(p.xz);
    if (across > 0.5) {
        let around = vec3<f32>(-p.z, 0.0, p.x) / across;
        let reach = select(params.swirl_radius / across, across / params.swirl_radius, across < params.swirl_radius);
        let target_speed = params.swirl_speed * reach;
        v += around * (target_speed - dot(v, around)) * (1.0 - exp(-params.swirl_grip * dt));
    }

    // Turbulence: a slowly changing field of noise, hardest in hot gas and
    // gentler in smoke. The pressure solve keeps only its curl, so it stirs
    // rather than squeezes, and a flame breaks into licks.
    let stir = clamp(temperature, 0.0, 1.0) + params.smoke_turbulence * clamp(2.0 * density, 0.0, 1.0);
    if (stir > 0.01) {
        let drift = params.time * params.turbulence_rate;
        let q = p / params.turbulence_scale + vec3<f32>(0.0, -drift, 0.6 * drift);
        let shake = vec3<f32>(
            noise(q),
            noise(q + vec3<f32>(31.4, 7.1, 3.3)),
            noise(q + vec3<f32>(-12.7, 19.9, 41.0)),
        ) - 0.5;
        v += shake * (2.0 * params.turbulence * stir * dt);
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
    let confinement = params.confinement * cross(towards, curl(velocity_in, id));
    v += confinement * dt;

    // The draft: high in the cube, the gas is drawn up toward a speed, so
    // smoke leaves through the open top instead of spreading under it.
    if (high > 0.0) {
        v.y += max(params.updraft - v.y, 0.0) * high * (1.0 - exp(-2.0 * dt));
    }

    // Drag, then the speed limit.
    v *= exp(-params.velocity_decay * dt);
    let speed = length(v);
    if (speed > params.max_speed) {
        v *= params.max_speed / speed;
    }

    density = clamp(density, 0.0, params.max_density);
    temperature = clamp(temperature, 0.0, params.max_temperature);
    fuel = clamp(fuel, 0.0, 1.0);

    let limit = max(params.max_density, params.max_temperature);
    textureStore(velocity_out, id, tame(vec4<f32>(v, 0.0), 2.0 * params.max_speed));
    textureStore(smoke_out, id, tame(vec4<f32>(density, temperature, fuel, 0.0), 2.0 * limit));
}
