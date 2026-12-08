// Screen space cavity (as in Blender's solid view): creases darken ("valley"), edges that stick out
// lighten ("ridge"). Found from how much the depth around a pixel bends away from a flat surface,
// measured in slope so that it does not depend on the zoom. Drawn over the finished picture.
struct Params {
    ridge: f32,
    valley: f32,
    view_scale: f32,
    ortho: u32,
    height: f32,
    // 1 when there are points in the picture (see points_depth)
    has_points: f32,
    _p1: f32,
    _p2: f32,
};
@group(0) @binding(0) var depth: texture_depth_multisampled_2d;
@group(0) @binding(1) var<uniform> c: Params;
// The depth of the points alone: where it is as near as the picture's, a point is what is seen.
@group(0) @binding(2) var points_depth: texture_depth_multisampled_2d;

@vertex fn vs(@builtin(vertex_index) vi: u32) -> @builtin(position) vec4<f32> {
    let xy = vec2<f32>(f32((vi << 1u) & 2u), f32(vi & 2u)) * 2.0 - 1.0;
    return vec4<f32>(xy, 0.0, 1.0);
}

fn z_at(p: vec2<i32>) -> f32 {
    let dim = vec2<i32>(textureDimensions(depth));
    let q = clamp(p, vec2<i32>(0), dim - vec2<i32>(1));
    let z = textureLoad(depth, q, 0);
    // Points get no cavity, and neither do the pixels next to them: they count as nothing drawn.
    if (c.has_points > 0.5) {
        let zp = textureLoad(points_depth, q, 0);
        if (zp > 0.0 && zp >= z * 0.99999) { return 0.0; }
    }
    return z;
}

@fragment fn fs(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let p = vec2<i32>(pos.xy);
    let r = 2;
    let zc = z_at(p);
    let a = z_at(p + vec2<i32>(r, 0));
    let b = z_at(p - vec2<i32>(r, 0));
    let u = z_at(p + vec2<i32>(0, r));
    let d = z_at(p - vec2<i32>(0, r));
    // Reversed depth: 0 is nothing drawn. Silhouettes against the background are left alone.
    if (zc <= 0.0 || a <= 0.0 || b <= 0.0 || u <= 0.0 || d <= 0.0) { discard; }
    let around = (a + b + u + d) * 0.25;
    var slope: f32;
    if (c.ortho == 0u) {
        // Perspective: depth is 1 / distance, which is flat on a flat surface. The relative change is the
        // change of distance over the distance; a pixel is 2 tan(fov / 2) / height of it wide.
        slope = (around - zc) / zc * c.height / (2.0 * 0.41421356 * f32(r));
    } else {
        // Orthographic: depth is linear, 100 view distances over its whole range.
        let pixel = 2.0 * c.view_scale * 0.41421356 / c.height;
        slope = (around - zc) * 100.0 * c.view_scale / (pixel * f32(r));
    }
    // Jumps in depth between separate surfaces are not creases.
    if (abs(slope) > 6.0) { discard; }
    // Positive: the surroundings are nearer than the pixel, a valley.
    let valley = clamp(slope, 0.0, 1.5) * c.valley * 0.6;
    let ridge = clamp(-slope, 0.0, 1.5) * c.ridge * 0.45;
    // Blended as: result = ridge + picture * (1 - valley).
    return vec4<f32>(vec3<f32>(ridge), 1.0 - valley);
}
