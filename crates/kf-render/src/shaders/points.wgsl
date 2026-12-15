struct VsIn {
    @builtin(vertex_index) vi: u32,
    @location(0) pos: vec3<f32>,
    @location(1) color: vec4<f32>,
    @location(2) scalar: f32,
    @location(3) filt: f32,
};
struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec3<f32>,
    @location(2) diameter: f32,
};

@vertex fn vs(in: VsIn) -> VsOut {
    var corners = array<vec2<f32>, 4>(vec2(-1.0, -1.0), vec2(1.0, -1.0), vec2(-1.0, 1.0), vec2(1.0, 1.0));
    let corner = corners[in.vi];
    var out: VsOut;
    let world = (o.model * vec4<f32>(in.pos, 1.0)).xyz;
    if (clipped(world) || filtered(in.filt)) {
        // Outside the clip volume: the whole point disappears.
        out.clip = vec4<f32>(2.0, 2.0, 2.0, 1.0);
        out.uv = vec2<f32>(0.0);
        out.color = vec3<f32>(0.0);
        out.diameter = 1.0;
        return out;
    }
    var c = g.view_proj * vec4<f32>(world, 1.0);
    var diameter = o.point_size;
    if ((o.point_look & 0x100u) != 0u) {
        // A size in the world: a disc facing the viewer, a hair wider than a pixel at the least so that far points do not vanish.
        let r = 0.5 * o.point_size * (length(o.model[0].xyz) + length(o.model[1].xyz) + length(o.model[2].xyz)) / 3.0;
        let c1 = g.view_proj * vec4<f32>(world + g.cam_right.xyz * r, 1.0);
        diameter = length((c1.xy / c1.w - c.xy / c.w) * 0.5 * g.viewport) * 2.0;
        let k = max(1.0, 1.5 / max(diameter, 1e-6));
        diameter = max(diameter, 1.5);
        c = g.view_proj * vec4<f32>(world + (g.cam_right.xyz * corner.x + g.cam_up.xyz * corner.y) * r * k, 1.0);
    } else {
        c = vec4<f32>(c.xy + corner * o.point_size / g.viewport * c.w, c.zw);
    }
    out.diameter = diameter;
    out.clip = c;
    out.uv = corner;
    let mode = o.color_mode & 0xffu;
    if (mode == 1u) {
        out.color = in.color.rgb;
    } else if (mode == 2u) {
        out.color = cmap(world[o.color_mode >> 8u]);
    } else if (mode == 3u) {
        out.color = base_color(world, in.scalar);
    } else {
        out.color = o.color.rgb;
    }
    return out;
}

@fragment fn fs(in: VsOut) -> @location(0) vec4<f32> {
    let r2 = dot(in.uv, in.uv);
    if (r2 > 1.0) { discard; }
    if ((o.point_look & 0xffu) == 1u) {
        // A black rim about a pixel and a half wide (at most 40% of the radius).
        let rim = min(1.5 / (in.diameter * 0.5), 0.4);
        let edge = 1.0 - rim;
        if (r2 > edge * edge) { return vec4<f32>(0.0, 0.0, 0.0, 1.0); }
    } else if ((o.point_look & 0xffu) == 2u) {
        // A ball: the normal of the sphere under this pixel, lit from the upper left of the viewer.
        let n = vec3<f32>(in.uv.x, in.uv.y, sqrt(1.0 - r2));
        let l = normalize(vec3<f32>(-0.4, 0.5, 0.75));
        let diffuse = max(dot(n, l), 0.0);
        let h = normalize(l + vec3<f32>(0.0, 0.0, 1.0));
        let spec = pow(max(dot(n, h), 0.0), 24.0) * 0.4 * g.specular;
        return vec4<f32>(in.color * (0.22 + 0.78 * diffuse) + vec3<f32>(spec), 1.0);
    }
    return vec4<f32>(in.color, 1.0);
}

// Picking pass: write the object's id where a point is.
@fragment fn fs_pick(in: VsOut) -> @location(0) u32 {
    if (dot(in.uv, in.uv) > 1.0) { discard; }
    return o.pick_id;
}

// No discard: keeps early depth rejection on tile-based GPUs. Used for small points,
// where square and round are indistinguishable.
@fragment fn fs_square(in: VsOut) -> @location(0) vec4<f32> {
    return vec4<f32>(in.color, 1.0);
}

// Depth only, for the cavity pass to know where points are: the same discs, no color.
@fragment fn fs_mask(in: VsOut) {
    if (dot(in.uv, in.uv) > 1.0) { discard; }
}
