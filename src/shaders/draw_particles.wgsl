// The particles, drawn as short streaks of light added over the march's
// image before the bloom, so the brightest of them glow. One line per
// particle, from where it is back along its velocity, bright at the head
// and fading to the tail, in its jet's colour on the same ramp as the gas.
// A particle behind the sphere from the eye is left out; smoke doesn't
// hide them, they're light in it.

struct Particle {
    position: vec3<f32>,
    energy: f32,
    velocity: vec3<f32>,
    colour: u32,
}

@group(0) @binding(0) var<uniform> params: Params;
@group(0) @binding(1) var<storage, read> particles: array<Particle>;

struct Out {
    @builtin(position) clip: vec4<f32>,
    @location(0) colour: vec3<f32>,
}

// Whether the sphere stands between the eye and p.
fn hidden(p: vec3<f32>) -> bool {
    if (params.radius <= 0.0) {
        return false;
    }
    let origin = params.eye.xyz;
    let to = p - origin;
    let far = length(to);
    let dir = to / far;
    let b = dot(origin, dir);
    let h = b * b - (dot(origin, origin) - params.radius * params.radius);
    return h > 0.0 && -b - sqrt(h) < far;
}

@vertex
fn vs(@builtin(vertex_index) vertex: u32) -> Out {
    var out: Out;
    let q = particles[vertex / 2u];
    let tail = f32(vertex % 2u);

    // Off the screen: a dead particle or one behind the sphere draws
    // nothing.
    if (q.energy <= 0.0 || hidden(q.position)) {
        out.clip = vec4<f32>(2.0, 2.0, 2.0, 1.0);
        out.colour = vec3<f32>(0.0);
        return out;
    }

    // A streak is never shorter than about a pixel, or a slow particle
    // would draw nothing at all.
    let speed = length(q.velocity);
    let dir = select(normalize(q.position), q.velocity / speed, speed > 1e-5);
    let streak = max(speed * params.particle.y, params.particle.z);
    let p = q.position - dir * streak * tail;
    out.clip = params.view_projection * vec4<f32>(p, 1.0);

    let fade = 1.0 - smoothstep(0.37, 0.485, length(q.position));
    let ab = unpack2x16float(q.colour);
    let glow = ramp(q.energy * params.particle.w, ab) * sqrt(q.energy) * fade * params.particle.x;
    out.colour = glow * (1.0 - 0.85 * tail);
    return out;
}

@fragment
fn fs(in: Out) -> @location(0) vec4<f32> {
    return vec4<f32>(in.colour, 1.0);
}
