struct Globals { view_proj: mat4x4<f32>, eye: vec4<f32>, viewport: vec2<f32>, grid_axis: u32, axes: u32, axes_far: f32, view_scale: f32, grid_scale: f32, grid_div: f32, bg_top: vec4<f32>, bg_bottom: vec4<f32>, inv_view_proj: mat4x4<f32>, cam_right: vec4<f32>, cam_up: vec4<f32>, specular: f32, up_axis: u32 };

// A component of a vector, by number, and the two across the up axis (the floor).
fn comp(v: vec3<f32>, i: u32) -> f32 { return select(select(v.x, v.y, i == 1u), v.z, i == 2u); }
fn floor_xy(v: vec3<f32>) -> vec2<f32> { return select(select(vec2<f32>(v.y, v.z), vec2<f32>(v.x, v.z), g.up_axis == 1u), v.xy, g.up_axis == 2u); }
// color_mode: low byte = mode (0 solid, 1 per-point rgb, 2 coordinate, 3 scalar attribute),
// second byte = coordinate axis (0 x, 1 y, 2 z)
// edge_flags: bit 0 = feature edges only, bit 1 = also show boundary edges
// clip_planes: up to 8 planes (a, b, c, d); a point p is kept while dot((a, b, c), p) + d >= 0
struct Object {
    color: vec4<f32>,
    point_size: f32,
    color_mode: u32,
    flat_shading: u32,
    colormap: u32,
    range: vec2<f32>,
    feature_cos: f32,
    edge_flags: u32,
    clip_count: u32,
    edge_r: f32,
    edge_g: f32,
    edge_b: f32,
    thr_lo: f32,
    thr_hi: f32,
    thr_on: u32,
    cmap_flags: u32,
    opacity: f32,
    face_orient: u32,
    pick_id: u32,
    point_look: u32,
    clip_planes: array<vec4<f32>, 8>,
    model: mat4x4<f32>,
    vol_from_world: mat4x4<f32>,
    // x: slot + 1 of the clip mesh's grid (0: none), y: 1 = keep what is outside it
    vol: vec4<u32>,
    // rgb: the color of a value that is no number, w: 1 if there is one
    missing: vec4<f32>,
    // rgb: the color of values below / above the range, w: 1 if there is one
    below: vec4<f32>,
    above: vec4<f32>,
};
@group(0) @binding(0) var<uniform> g: Globals;
@group(0) @binding(1) var lut: texture_2d<f32>;
@group(0) @binding(2) var lut_samp: sampler;
// The grids clip meshes are sampled on (see CLIP_VOLUME_RES, CLIP_VOLUME_SLOTS in the renderer), stacked in depth.
@group(0) @binding(3) var clip_vol: texture_3d<f32>;
const CLIP_RES: f32 = 128.0;
const CLIP_SLOTS: f32 = 4.0;
@group(1) @binding(0) var<uniform> o: Object;

// Map a value through the selected colormap over o.range.
fn cmap(value: f32) -> vec3<f32> {
    var t: f32;
    if ((o.cmap_flags & 2u) != 0u) {
        t = (log(max(value, 1e-38)) - log(o.range.x)) / max(log(o.range.y) - log(o.range.x), 1e-30);
    } else {
        t = (value - o.range.x) / max(o.range.y - o.range.x, 1e-30);
    }
    if (o.below.w > 0.5 && t < 0.0) { return o.below.rgb; }
    if (o.above.w > 0.5 && t > 1.0) { return o.above.rgb; }
    t = clamp(t, 0.0, 1.0);
    if ((o.cmap_flags & 1u) != 0u) { t = 1.0 - t; }
    let dims = vec2<f32>(textureDimensions(lut));
    let u = (t * (dims.x - 1.0) + 0.5) / dims.x;
    let v = (f32(o.colormap) + 0.5) / dims.y;
    return textureSampleLevel(lut, lut_samp, vec2<f32>(u, v), 0.0).rgb;
}

// Whether `v` is NaN, told by its bits (a comparison with NaN is not reliable on every GPU).
fn is_no_number(v: f32) -> bool {
    return (bitcast<u32>(v) & 0x7fffffffu) > 0x7f800000u;
}

// Surface color before lighting.
fn base_color(world: vec3<f32>, scalar: f32) -> vec3<f32> {
    let mode = o.color_mode & 0xffu;
    if (mode == 3u) {
        if (o.missing.w > 0.5 && is_no_number(scalar)) { return o.missing.rgb; }
        return cmap(scalar);
    }
    if (mode == 2u) { return cmap(world[o.color_mode >> 8u]); }
    return o.color.rgb;
}

// True if `p` lies on the removed side of any of the object's clip planes.
fn clipped(p: vec3<f32>) -> bool {
    for (var i = 0u; i < o.clip_count; i = i + 1u) {
        let plane = o.clip_planes[i];
        if (dot(plane.xyz, p) + plane.w < 0.0) { return true; }
    }
    if (o.vol.x != 0u) {
        let q = (o.vol_from_world * vec4<f32>(p, 1.0)).xyz;
        var inside = false;
        if (all(q >= vec3<f32>(0.0)) && all(q <= vec3<f32>(1.0))) {
            // Half a voxel in from the edges, so that the neighbouring grid is never sampled.
            let c = clamp(q, vec3<f32>(0.5 / CLIP_RES), vec3<f32>(1.0 - 0.5 / CLIP_RES));
            let uvw = vec3<f32>(c.x, c.y, (f32(o.vol.x - 1u) + c.z) / CLIP_SLOTS);
            inside = textureSampleLevel(clip_vol, lut_samp, uvw, 0.0).r > 0.5;
        }
        if (inside == (o.vol.y != 0u)) { return true; }
    }
    return false;
}

// True if a threshold is active and `v` is not what it keeps: outside its range, or inside it if it is inverted.
fn filtered(v: f32) -> bool {
    return (o.thr_on & 1u) != 0u && ((v < o.thr_lo || v > o.thr_hi) != ((o.thr_on & 2u) != 0u));
}
