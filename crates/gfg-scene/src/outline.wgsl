// gfg-scene's outline shader: the inverted hull. Each outlined mesh (a shape's or a model part's)
// is drawn a second time by `outline.rs`, after the main pass, with its front faces culled and
// every corner pushed outward, so only a thin rim of its back faces shows around the silhouette,
// in the outline's flat colour. The scene's uniforms (`U`) go in front of this text, as for the
// other shaders; `u.outline` is the colour (already as the frame wants it) and the width in the
// picture's pixels, `u.viewport` the picture's size.
//
// A corner is pushed along its outline normal (one per position, so a hard edge does not tear;
// see `mesh_prep::outline_normals`), turned to the world by the instance's normal matrix, then
// projected: the push is made in clip space, along the direction that normal runs across the
// screen, a fixed number of pixels long whatever the distance, so near and far things, and a
// phone and a desktop, carry the same line. 9 vertex attributes (2 per vertex, 7 per instance).

struct VIn {
    @location(0) pos: vec3<f32>,
    @location(1) outline_normal: vec3<f32>,
    @location(2) m0: vec4<f32>,
    @location(3) m1: vec4<f32>,
    @location(4) m2: vec4<f32>,
    @location(5) m3: vec4<f32>,
    @location(6) n0: vec4<f32>,
    @location(7) n1: vec4<f32>,
    @location(8) n2: vec4<f32>,
}

@vertex fn vs_main(v: VIn) -> @builtin(position) vec4<f32> {
    let model = mat4x4<f32>(v.m0, v.m1, v.m2, v.m3);
    let normal_m = mat3x3<f32>(v.n0.xyz, v.n1.xyz, v.n2.xyz);
    var clip = u.view_proj * (model * vec4<f32>(v.pos, 1.0));
    let n = u.view_proj * vec4<f32>(normal_m * v.outline_normal, 0.0);
    // How the corner's screen position moves as it steps along the normal (the derivative of
    // xy / w), in pixels.
    let across = (n.xy - clip.xy * (n.w / clip.w)) * u.viewport.xy;
    let length_px = length(across);
    if (clip.w > 0.0 && length_px > 1e-6) {
        let push = across / length_px * u.outline.w * 2.0 / u.viewport.xy;
        clip = vec4<f32>(clip.xy + push * clip.w, clip.zw);
    }
    return clip;
}

@fragment fn fs_main() -> @location(0) vec4<f32> {
    return vec4<f32>(u.outline.rgb, 1.0);
}
