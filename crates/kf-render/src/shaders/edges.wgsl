// Mesh edges drawn by vertex pulling: two vertices per edge, positions read from the
// current vertex buffer, so edges follow animated meshes. In feature mode the dihedral
// angle is evaluated here, per frame, from the current positions.
@group(2) @binding(0) var<storage, read> verts: array<f32>;       // pos(3) + normal(3) per vertex
@group(2) @binding(1) var<storage, read> tris: array<u32>;        // 3 indices per triangle
@group(2) @binding(2) var<storage, read> edges: array<vec4<u32>>; // v0, v1, triangle a, triangle b
@group(2) @binding(3) var<storage, read> scalars: array<f32>;
@group(2) @binding(4) var<storage, read> filter_values: array<f32>;

const BOUNDARY: u32 = 0xFFFFFFFFu;
const NONMANIFOLD: u32 = 0xFFFFFFFEu;

fn vpos(v: u32) -> vec3<f32> {
    let i = v * 6u;
    return (o.model * vec4<f32>(verts[i], verts[i + 1u], verts[i + 2u], 1.0)).xyz;
}

// xyz = unit normal from the winding, w = 1 if the triangle is non-degenerate.
fn tri_normal(t: u32) -> vec4<f32> {
    let a = vpos(tris[3u * t]);
    let b = vpos(tris[3u * t + 1u]);
    let c = vpos(tris[3u * t + 2u]);
    let n = cross(b - a, c - a);
    let l = length(n);
    if (l < 1e-30) { return vec4<f32>(0.0); }
    return vec4<f32>(n / l, 1.0);
}

fn edge_visible(e: vec4<u32>) -> bool {
    if ((o.edge_flags & 1u) == 0u) { return true; }
    if (e.w == BOUNDARY) { return (o.edge_flags & 2u) != 0u; }
    if (e.w == NONMANIFOLD) { return true; }
    let n1 = tri_normal(e.z);
    let n2 = tri_normal(e.w);
    if (n1.w == 0.0 || n2.w == 0.0) { return false; }
    // Small tolerance so float noise in coplanar faces (cos = 0.99999994) never counts as a crease.
    return dot(n1.xyz, n2.xyz) < o.feature_cos - 1e-5;
}

struct EdgeOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) scalar: f32,
    @location(2) filt: f32,
};

@vertex fn vs_edge(@builtin(vertex_index) vi: u32) -> EdgeOut {
    let e = edges[vi / 2u];
    var out: EdgeOut;
    if (!edge_visible(e)) {
        // Both ends outside the clip volume: the line is clipped away.
        out.clip = vec4<f32>(2.0, 2.0, 2.0, 1.0);
        out.world = vec3<f32>(0.0);
        out.scalar = 0.0;
        out.filt = 0.0;
        return out;
    }
    let v = select(e.x, e.y, (vi & 1u) == 1u);
    let p = vpos(v);
    out.clip = g.view_proj * vec4<f32>(p, 1.0);
    // Nudge toward the camera (reversed-Z: larger = closer) so edges drawn over a surface don't z-fight.
    out.clip.z = out.clip.z * 1.0005;
    out.world = p;
    out.scalar = scalars[v];
    out.filt = filter_values[v];
    return out;
}

// Edges colored like the surface (wireframe, feature edges only).
@fragment fn fs_edge_color(in: EdgeOut) -> @location(0) vec4<f32> {
    if (clipped(in.world) || filtered(in.filt)) { discard; }
    return vec4<f32>(base_color(in.world, in.scalar), 1.0);
}

// Dark overlay on top of a shaded surface.
@fragment fn fs_edge_dark(in: EdgeOut) -> @location(0) vec4<f32> {
    if (clipped(in.world) || filtered(in.filt)) { discard; }
    return vec4<f32>(o.edge_r, o.edge_g, o.edge_b, 1.0);
}
