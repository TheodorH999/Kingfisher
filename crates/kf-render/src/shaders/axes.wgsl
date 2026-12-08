// World axes through the origin, drawn as half-lines out to a very distant point so they read as
// infinite. They are depth-tested like any geometry. Vertices: 3 axes x 2 halves x 2 ends.
struct AxesOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) color: vec3<f32>,
};

@vertex fn vs_axes(@builtin(vertex_index) vi: u32) -> AxesOut {
    let axis = vi / 4u;
    let half = (vi / 2u) & 1u;
    let far_end = (vi & 1u) == 1u;
    var out: AxesOut;
    if ((g.axes & (1u << axis)) == 0u) {
        out.clip = vec4<f32>(2.0, 2.0, 2.0, 1.0);
        out.color = vec3<f32>(0.0);
        return out;
    }
    // (Not `dir[axis] = ...`: the Direct3D compiler cannot write at an index found at run time.)
    let unit = vec3<f32>(f32(axis == 0u), f32(axis == 1u), f32(axis == 2u));
    let dir = unit * select(1.0, -1.0, half == 1u);
    let p = select(vec3<f32>(0.0), dir * g.axes_far, far_end);
    out.clip = g.view_proj * vec4<f32>(p, 1.0);
    var colors = array<vec3<f32>, 3>(vec3<f32>(0.90, 0.31, 0.31), vec3<f32>(0.43, 0.78, 0.35), vec3<f32>(0.35, 0.55, 0.94));
    // The negative half is dimmer.
    out.color = colors[axis] * select(1.0, 0.5, half == 1u);
    return out;
}

@fragment fn fs_axes(in: AxesOut) -> @location(0) vec4<f32> {
    return vec4<f32>(in.color, 1.0);
}
