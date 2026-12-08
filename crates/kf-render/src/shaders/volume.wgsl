// Volume rendering: for every pixel, step along the view ray through the grid's box and collect colour and
// opacity front to back, up to the first opaque surface. Comes after common.wgsl.
struct Vol {
    inv_model: mat4x4<f32>,
    // The box of the grid in object space.
    lo: vec4<f32>,
    hi: vec4<f32>,
    // x: extinction per world unit, y: where opacity starts, z: where it is full (both as places in the colour
    // range), w: step length in world units
    params: vec4<f32>,
};
@group(2) @binding(0) var<uniform> vol: Vol;
// r: place of the value in the colour range, times g; g: 1 where there is data.
@group(2) @binding(1) var grid: texture_3d<f32>;
@group(2) @binding(2) var scene: texture_depth_multisampled_2d;

@vertex fn vs(@builtin(vertex_index) vi: u32) -> @builtin(position) vec4<f32> {
    let xy = vec2<f32>(f32((vi << 1u) & 2u), f32(vi & 2u)) * 2.0 - 1.0;
    return vec4<f32>(xy, 0.0, 1.0);
}

fn unproject(ndc: vec3<f32>) -> vec3<f32> {
    let h = g.inv_view_proj * vec4<f32>(ndc, 1.0);
    return h.xyz / h.w;
}

fn ramp(t: f32) -> f32 {
    let width = vol.params.z - vol.params.y;
    if (abs(width) < 1e-4) { return step(vol.params.y, t); }
    return clamp((t - vol.params.y) / width, 0.0, 1.0);
}

@fragment fn fs(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let ndc = vec2<f32>(pos.x / g.viewport.x * 2.0 - 1.0, 1.0 - pos.y / g.viewport.y * 2.0);
    // Depth is reversed: 1 is the near plane.
    let origin = unproject(vec3<f32>(ndc, 1.0));
    let dir = normalize(unproject(vec3<f32>(ndc, 0.5)) - origin);
    // Where the ray is inside the box; the parameter is the same in object space.
    let start_at = (vol.inv_model * vec4<f32>(origin, 1.0)).xyz;
    var along = (vol.inv_model * vec4<f32>(dir, 0.0)).xyz;
    along = select(along, vec3<f32>(1e-20), abs(along) < vec3<f32>(1e-20));
    let a = (vol.lo.xyz - start_at) / along;
    let b = (vol.hi.xyz - start_at) / along;
    let near = min(a, b);
    let far = max(a, b);
    let t0 = max(max(near.x, near.y), max(near.z, 0.0));
    var t1 = min(far.x, min(far.y, far.z));
    let z = textureLoad(scene, vec2<i32>(pos.xy), 0);
    if (z > 0.0) { t1 = min(t1, dot(unproject(vec3<f32>(ndc, z)) - origin, dir)); }
    if (t1 <= t0) { discard; }

    let mode = o.color_mode & 0xffu;
    let lut_size = vec2<f32>(textureDimensions(lut));
    let dt = max(vol.params.w, (t1 - t0) / 4096.0);
    let count = u32(ceil((t1 - t0) / dt));
    // Starting each ray a little differently turns the rings of equal steps into fine grain.
    let jitter = fract(52.9829189 * fract(dot(pos.xy, vec2<f32>(0.06711056, 0.00583715))));
    var color = vec3<f32>(0.0);
    var alpha = 0.0;
    for (var i = 0u; i < count; i = i + 1u) {
        let start = t0 + f32(i) * dt;
        let len = min(dt, t1 - start);
        let t = start + jitter * len;
        let p = start_at + t * (vol.inv_model * vec4<f32>(dir, 0.0)).xyz;
        let s = textureSampleLevel(grid, lut_samp, (p - vol.lo.xyz) / (vol.hi.xyz - vol.lo.xyz), 0.0).rg;
        if (s.g < 0.5) { continue; }
        let world = origin + t * dir;
        if (clipped(world)) { continue; }
        var rgb = o.color.rgb;
        var strength = 1.0;
        if (mode == 3u || mode == 2u) {
            var v: f32;
            if (mode == 3u) {
                v = clamp(s.r / s.g, 0.0, 1.0);
            } else {
                v = clamp((world[o.color_mode >> 8u] - o.range.x) / max(o.range.y - o.range.x, 1e-30), 0.0, 1.0);
            }
            strength = ramp(v);
            if ((o.cmap_flags & 1u) != 0u) { v = 1.0 - v; }
            let uv = vec2<f32>((v * (lut_size.x - 1.0) + 0.5) / lut_size.x, (f32(o.colormap) + 0.5) / lut_size.y);
            rgb = textureSampleLevel(lut, lut_samp, uv, 0.0).rgb;
        }
        let here = 1.0 - exp(-vol.params.x * strength * len);
        color = color + (1.0 - alpha) * here * rgb;
        alpha = alpha + (1.0 - alpha) * here;
        if (alpha > 0.995) { break; }
    }
    if (alpha <= 0.0) { discard; }
    // Premultiplied.
    return vec4<f32>(color, alpha);
}
