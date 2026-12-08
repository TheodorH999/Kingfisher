// Puts the translucent surfaces (see `fs_oit` in mesh.wgsl) over the opaque picture, sample by sample.
@group(0) @binding(0) var accum: texture_multisampled_2d<f32>;
@group(0) @binding(1) var reveal: texture_multisampled_2d<f32>;

@vertex fn vs(@builtin(vertex_index) vi: u32) -> @builtin(position) vec4<f32> {
    let xy = vec2<f32>(f32((vi << 1u) & 2u), f32(vi & 2u)) * 2.0 - 1.0;
    return vec4<f32>(xy, 0.0, 1.0);
}

@fragment fn fs(@builtin(position) pos: vec4<f32>, @builtin(sample_index) s: u32) -> @location(0) vec4<f32> {
    let p = vec2<i32>(pos.xy);
    let r = textureLoad(reveal, p, s).r;
    if (r >= 0.9999) { discard; } // nothing translucent at this sample
    let a = textureLoad(accum, p, s);
    return vec4<f32>(a.rgb / max(a.a, 1e-5), 1.0 - r);
}
