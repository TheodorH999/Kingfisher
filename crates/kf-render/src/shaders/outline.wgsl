// Outline of some objects together: draws where a pixel is not one of them but lies within `width` pixels of one.
// Reads the id picture (see `fs_pick`), so what hides an object also hides its outline.
struct Outline {
    color: vec4<f32>,
    width: i32,
    count: u32,
    _pad: vec2<u32>,
    ids: array<vec4<u32>, 2>,
};
@group(0) @binding(0) var ids: texture_2d<u32>;
@group(0) @binding(1) var<uniform> o: Outline;

@vertex fn vs(@builtin(vertex_index) vi: u32) -> @builtin(position) vec4<f32> {
    let xy = vec2<f32>(f32((vi << 1u) & 2u), f32(vi & 2u)) * 2.0 - 1.0;
    return vec4<f32>(xy, 0.0, 1.0);
}

// Whether the id picture holds one of the outlined objects at `q`.
fn selected(q: vec2<i32>) -> bool {
    let v = textureLoad(ids, q, 0).r;
    for (var i = 0u; i < o.count; i++) {
        if (o.ids[i / 4u][i % 4u] == v) { return true; }
    }
    return false;
}

@fragment fn fs(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let p = vec2<i32>(pos.xy);
    let dim = vec2<i32>(textureDimensions(ids));
    if (selected(p)) { discard; }
    var best = 1e9;
    for (var dy = -o.width; dy <= o.width; dy++) {
        for (var dx = -o.width; dx <= o.width; dx++) {
            let q = p + vec2<i32>(dx, dy);
            if (any(q < vec2<i32>(0)) || any(q >= dim)) { continue; }
            if (selected(q)) { best = min(best, length(vec2<f32>(f32(dx), f32(dy)))); }
        }
    }
    if (best > f32(o.width) + 0.5) { discard; }
    // Soft outer edge so the line is not jagged.
    let a = clamp(f32(o.width) + 0.5 - best, 0.0, 1.0);
    return vec4<f32>(o.color.rgb, o.color.a * a);
}
