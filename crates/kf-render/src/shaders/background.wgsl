// Full-viewport background gradient, drawn first and behind everything (depth just above the
// cleared value, so any real geometry, including the "infinite" axes, still passes the depth test).
struct BgOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) t: f32,
};

@vertex fn vs_bg(@builtin(vertex_index) vi: u32) -> BgOut {
    let xy = vec2<f32>(f32((vi << 1u) & 2u), f32(vi & 2u)) * 2.0 - 1.0;
    var out: BgOut;
    out.clip = vec4<f32>(xy, 1e-12, 1.0);
    out.t = 0.5 - xy.y * 0.5; // 0 at the top of the screen, 1 at the bottom
    return out;
}

@fragment fn fs_bg(in: BgOut) -> @location(0) vec4<f32> {
    return mix(g.bg_top, g.bg_bottom, clamp(in.t, 0.0, 1.0));
}
