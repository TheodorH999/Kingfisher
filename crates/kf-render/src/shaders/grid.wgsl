// The floor: an endless grid in the XY plane, found per pixel by intersecting the view ray with z = 0.
// Lines every `grid_scale / grid_div` (faint) and every `grid_scale` (stronger). Depth-tested against the
// scene by writing the depth of the floor point.
struct GridOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) ndc: vec2<f32>,
};

@vertex fn vs_grid(@builtin(vertex_index) vi: u32) -> GridOut {
    var p = array<vec2<f32>, 3>(vec2<f32>(-1.0, -1.0), vec2<f32>(3.0, -1.0), vec2<f32>(-1.0, 3.0));
    var out: GridOut;
    out.clip = vec4<f32>(p[vi], 0.0, 1.0);
    out.ndc = p[vi];
    return out;
}

struct GridFrag {
    @location(0) color: vec4<f32>,
    @builtin(frag_depth) depth: f32,
};

fn unproject(ndc: vec2<f32>, z: f32) -> vec3<f32> {
    let w = g.inv_view_proj * vec4<f32>(ndc, z, 1.0);
    return w.xyz / w.w;
}

// 1 on a line of the grid with cells of size `cell`, fading to 0 within a pixel; `fade` dims the
// lines when the cells get too small to tell apart.
fn lines(xy: vec2<f32>, cell: f32) -> vec2<f32> {
    let c = xy / cell;
    let d = max(fwidth(c), vec2<f32>(1e-6));
    let dist = abs(fract(c - 0.5) - 0.5) / d;
    let line = 1.0 - min(min(dist.x, dist.y), 1.0);
    let px = cell / max(max(d.x, d.y) * cell, 1e-9); // cell size in pixels
    return vec2<f32>(line, clamp((px - 3.0) / 10.0, 0.0, 1.0));
}

@fragment fn fs_grid(in: GridOut) -> GridFrag {
    let near = unproject(in.ndc, 1.0);
    let far = unproject(in.ndc, 0.001);
    let dir = normalize(far - near);
    let up_dir = comp(dir, g.up_axis);
    let t = -comp(near, g.up_axis) / select(up_dir, 1e-9, abs(up_dir) < 1e-9);
    let hit = near + dir * t;
    let major = lines(floor_xy(hit), g.grid_scale);
    let minor = lines(floor_xy(hit), g.grid_scale / max(g.grid_div, 1.0));
    var a = max(major.x * major.y * 0.55, minor.x * minor.y * 0.22);
    // Not behind the viewer, and dimmer towards the horizon and far away.
    let away = length(hit - near) / max(g.view_scale, 1e-6);
    a = a * select(0.0, 1.0, t > 0.0) * smoothstep(0.0, 0.08, abs(up_dir)) * (1.0 - smoothstep(6.0, 40.0, away));
    let clip = g.view_proj * vec4<f32>(hit, 1.0);
    var out: GridFrag;
    out.color = vec4<f32>(0.62, 0.64, 0.7, a);
    out.depth = clamp(clip.z / clip.w, 0.0, 1.0);
    return out;
}

// The grid of an orthographic view along an axis: lines in the screen plane, every 1 / 10 / 100 ... units
// (`grid_div` times as far apart each step) so that the cells stay a readable size at any zoom. Drawn
// behind everything. `grid_axis` is the view axis plus one.
@fragment fn fs_view_grid(in: GridOut) -> @location(0) vec4<f32> {
    // The plane through the camera target (orthographic depth: 0.5 at the eye, a hundredth less per view distance).
    let p = unproject(in.ndc, 0.49);
    let axis = g.grid_axis - 1u;
    var xy = vec2<f32>(p.y, p.z);
    if (axis == 1u) { xy = vec2<f32>(p.x, p.z); }
    if (axis == 2u) { xy = vec2<f32>(p.x, p.y); }
    let per_px = max(fwidth(xy.x), max(fwidth(xy.y), 1e-12)); // world units per pixel
    let div = max(g.grid_div, 2.0);
    // The main cell is the smallest power of `div` that is at least about 60 pixels wide.
    let cell = pow(div, ceil(log(per_px * 60.0) / log(div)));
    let major = lines(xy, cell);
    let minor = lines(xy, cell / div);
    let a = max(major.x * major.y * 0.35, minor.x * minor.y * 0.16);
    return vec4<f32>(0.75, 0.77, 0.82, a);
}
