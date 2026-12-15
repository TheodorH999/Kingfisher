struct VsIn { @location(0) pos: vec3<f32>, @location(1) normal: vec3<f32>, @location(2) scalar: f32, @location(3) filt: f32 };
struct VsOut { @builtin(position) clip: vec4<f32>, @location(0) world: vec3<f32>, @location(1) normal: vec3<f32>, @location(2) scalar: f32, @location(3) filt: f32 };

// The direction a normal has after the model, also when it scales the axes unevenly: the cofactor matrix (the inverse
// transposed, times the determinant), turned back by the sign of the determinant.
fn normal_to_world(n: vec3<f32>) -> vec3<f32> {
    let c0 = o.model[0].xyz;
    let c1 = o.model[1].xyz;
    let c2 = o.model[2].xyz;
    let a = cross(c1, c2);
    let d = dot(c0, a);
    let w = a * n.x + cross(c2, c0) * n.y + cross(c0, c1) * n.z;
    return select(-w, w, d >= 0.0);
}

fn transform(in: VsIn) -> VsOut {
    var out: VsOut;
    let world = o.model * vec4<f32>(in.pos, 1.0);
    out.clip = g.view_proj * world;
    out.world = world.xyz;
    out.normal = normal_to_world(in.normal);
    out.scalar = in.scalar;
    out.filt = in.filt;
    return out;
}

@vertex fn vs(in: VsIn) -> VsOut { return transform(in); }

// Lit surface colour; discards what clip planes and the threshold remove.
fn shade(in: VsOut, front: bool) -> vec3<f32> {
    let n_flat = normalize(cross(dpdx(in.world), dpdy(in.world)));
    if (clipped(in.world) || filtered(in.filt)) { discard; }
    var n = select(normalize(in.normal), n_flat, o.flat_shading != 0u);
    let v = select(normalize(g.eye.xyz - in.world), normalize(g.eye.xyz), g.eye.w == 0.0);
    if (dot(n, v) < 0.0) { n = -n; }
    let ndl = clamp(dot(n, v), 0.0, 1.0);
    let ambient = mix(0.18, 0.34, comp(n, g.up_axis) * 0.5 + 0.5);
    let spec = pow(ndl, 48.0) * 0.25 * g.specular;
    var base = base_color(in.world, in.scalar);
    if ((o.face_orient & 1u) != 0u) {
        // Triangle winding as seen from the camera: counter-clockwise = front (the other way round in a mirror image, bit 2).
        base = select(vec3<f32>(0.90, 0.15, 0.15), vec3<f32>(0.15, 0.75, 0.25), front != ((o.face_orient & 2u) != 0u));
    }
    return base * (ambient + 0.72 * ndl) + vec3<f32>(spec);
}

@fragment fn fs(in: VsOut, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    return vec4<f32>(shade(in, front), 1.0);
}

// Picking pass: write the object's id where it is visible.
@fragment fn fs_pick(in: VsOut) -> @location(0) u32 {
    if (clipped(in.world) || filtered(in.filt)) { discard; }
    return o.pick_id;
}

struct OitOut {
    @location(0) accum: vec4<f32>,
    @location(1) reveal: f32,
};

// Translucent surfaces: first the distance of the nearest one at every sample is found (as 1 / distance,
// kept by max blending), then they are summed up. The nearest surface counts in full; the ones behind it
// count for (1 - opacity) of that, as light has to pass the nearest one first. This looks right for two
// layers and keeps nearly opaque surfaces nearly opaque. It does not depend on the drawing order.
@group(2) @binding(0) var nearest: texture_multisampled_2d<f32>;

// How near the surface is: the larger, the nearer. Perspective: 1 / distance from the viewer, relative to
// how far the camera sits from its target. (The distance is worked out here, not read from the position's w:
// that is 1 / clip.w by the WebGPU rules, but clip.w itself with Direct3D.)
// Orthographic: how many view distances it lies in front of the target (depth is linear there, and
// the projection puts the target at 0.5), which keeps the half precision store fine near the data.
fn inverse_depth(in: VsOut) -> f32 {
    let distance = (g.view_proj * vec4<f32>(in.world, 1.0)).w;
    return select(max(g.view_scale, 1e-6) / distance, (in.clip.z - 0.5) * 100.0, g.eye.w == 0.0);
}

@fragment fn fs_front(in: VsOut) -> @location(0) f32 {
    if (clipped(in.world) || filtered(in.filt)) { discard; }
    return inverse_depth(in);
}

@fragment fn fs_oit(in: VsOut, @builtin(front_facing) front: bool, @builtin(sample_index) s: u32) -> OitOut {
    let a = clamp(o.opacity, 0.0, 1.0);
    let rgb = shade(in, front);
    let nearest_inv = textureLoad(nearest, vec2<i32>(in.clip.xy), s).r;
    // The stored value has half precision: surfaces about as near as the nearest count as nearest.
    let here = inverse_depth(in);
    let is_nearest = select(here >= nearest_inv * 0.995, here >= nearest_inv - 0.02, g.eye.w == 0.0);
    let weight = a * select(1.0 - a, 1.0, is_nearest);
    var out: OitOut;
    out.accum = vec4<f32>(rgb * a, a) * weight;
    out.reveal = a;
    return out;
}
