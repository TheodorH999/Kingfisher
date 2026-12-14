// Arrows at vertices or points: one instance per arrow, the canonical arrow (unit length along +X)
// is rotated onto the instance's vector and scaled by its length.
struct GOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) normal: vec3<f32>,
    @location(1) world: vec3<f32>,
    @location(2) color: vec3<f32>,
};

@vertex fn vs(
    @location(0) p: vec3<f32>,
    @location(1) n: vec3<f32>,
    @location(2) ipos: vec3<f32>,
    @location(3) idir: vec3<f32>,
    @location(4) icol: vec3<f32>,
    @location(5) ifilt: f32,
) -> GOut {
    var out: GOut;
    // The arrows are placed in object space: move them with the object.
    let wpos = (o.model * vec4<f32>(ipos, 1.0)).xyz;
    let wdir = (o.model * vec4<f32>(idir, 0.0)).xyz;
    let len = length(wdir);
    if (len < 1e-30 || clipped(wpos) || filtered(ifilt)) {
        out.clip = vec4<f32>(2.0, 2.0, 2.0, 1.0);
        out.normal = vec3<f32>(0.0, 0.0, 1.0);
        out.world = vec3<f32>(0.0);
        out.color = vec3<f32>(0.0);
        return out;
    }
    let ex = wdir / len;
    let helper = select(vec3<f32>(0.0, 0.0, 1.0), vec3<f32>(1.0, 0.0, 0.0), abs(ex.z) > 0.9);
    let ey = normalize(cross(helper, ex));
    let ez = cross(ex, ey);
    let world = wpos + (ex * p.x + ey * p.y + ez * p.z) * len;
    out.clip = g.view_proj * vec4<f32>(world, 1.0);
    out.normal = ex * n.x + ey * n.y + ez * n.z;
    out.world = world;
    out.color = icol;
    return out;
}

@fragment fn fs(in: GOut) -> @location(0) vec4<f32> {
    let n = normalize(in.normal);
    let v = select(normalize(g.eye.xyz - in.world), normalize(g.eye.xyz), g.eye.w == 0.0);
    let ndl = abs(dot(n, v));
    let ambient = mix(0.18, 0.34, comp(n, g.up_axis) * 0.5 + 0.5);
    return vec4<f32>(in.color * (ambient + 0.72 * ndl), 1.0);
}
