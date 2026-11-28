// The velocity's divergence, what the pressure solve cancels. Reads
// velocity, writes the divergence into a scalar volume. The sphere is a
// wall at rest, so a neighbour inside it counts as zero velocity. Past the
// cube's faces the flow carries on as it is, so the faces are open.
//
// A flaring jet takes some divergence away at its root, which the solve
// then keeps as an outward push: a hit throws the gas out.

@group(0) @binding(1) var velocity_in: texture_3d<f32>;
@group(0) @binding(2) var divergence_out: texture_storage_3d<r16float, write>;

fn neighbour(id: vec3<i32>, own: vec3<f32>) -> vec3<f32> {
    if (outside(id)) {
        return own;
    }
    if (solid(id)) {
        return vec3<f32>(0.0);
    }
    return textureLoad(velocity_in, id, 0).xyz;
}

@compute @workgroup_size(4, 4, 4)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (any(gid >= vec3<u32>(params.n))) {
        return;
    }

    let id = vec3<i32>(gid);
    if (solid(id)) {
        textureStore(divergence_out, id, vec4<f32>(0.0));
        return;
    }

    let own = textureLoad(velocity_in, id, 0).xyz;
    let x = vec3<i32>(1, 0, 0);
    let y = vec3<i32>(0, 1, 0);
    let z = vec3<i32>(0, 0, 1);
    var divergence = 0.5 * (
        neighbour(id + x, own).x - neighbour(id - x, own).x
        + neighbour(id + y, own).y - neighbour(id - y, own).y
        + neighbour(id + z, own).z - neighbour(id - z, own).z
    );

    let p = centre(id);
    for (var e = 0u; e < params.count; e++) {
        let flare = params.colours[e].z;
        if (flare > 0.0) {
            divergence -= params.expansion * flare * max(jet(e, p), column(e, p).x);
        }
    }

    // A click bursts the gas apart round the line of sight under the
    // pointer, as a flare throws it out of a root.
    if (params.hand.x > 0.0) {
        divergence -= params.hand.x * hand_at(p);
    }

    // A blast's shell: a source at its centre the solve turns into a push
    // outward through the whole volume, falling off with the distance, so
    // the gas already there, older blasts' smoke too, is shoved and torn.
    for (var b = 0u; b < u32(params.tempo.z); b++) {
        let blast = params.blasts[b];
        let r = max(params.blast_fire[b].x, 2.0);
        let d = distance(p, blast.xyz) / r;
        divergence -= blast.w * exp(-d * d);
    }

    // The drain draws the gas in: a sink the solve feeds from all round,
    // kept off the jets' roots so they still leave whole.
    let sink = drained(p);
    if (sink > 0.0) {
        var cover = 0.0;
        for (var e = 0u; e < params.count; e++) {
            cover = max(cover, jet(e, p));
        }
        divergence += params.drain.x * sink * (1.0 - min(cover, 1.0));
    }

    textureStore(divergence_out, id, tame(vec4<f32>(divergence), 1000.0));
}
