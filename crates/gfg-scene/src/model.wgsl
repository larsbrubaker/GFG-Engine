// gfg-scene's model shader: a model's parts, textured and lit by the scene's sun and sky, drawn
// instanced by `model_gpu.rs` beside the shapes `renderer.rs` draws. The scene's uniforms (`U`,
// group 0) and the style's shading (`style::STYLE_WGSL`) are put in front of this text by
// `model_gpu.rs` (`renderer::shader_source`), so every pipeline reads one buffer. Group 1 is a part's material: its factors and four textures
// sharing one sampler (base colour and emissive sRGB, normal and ORM as data).
//
// Cheap enough for a mid-range phone at 60 frames a second: four texture reads, a sun with a
// normalised Blinn-Phong highlight whose sharpness comes from roughness, the sky's hemisphere
// light as ambient (darkened by occlusion), a reflection of the same hemisphere so metal is not
// black, then the emissive added unlit. The instance's colour multiplies the base colour, and its
// glow mixes toward that colour unlit, as a shape's does. In cel style the sun's light is banded
// and the ambient flat (`cel_light`), the highlight is cut hard where the lobe passes half its
// height, and the hemisphere's reflection is its flat mean. 12 vertex attributes (4 per vertex, 8 per
// instance) and 16 interpolated components, inside WebGL2's 16 and 60.

struct M {
    base: vec4<f32>,
    // rgb: emissive light (its strength folded in).
    emissive: vec4<f32>,
    // roughness, metallic, occlusion strength, normal scale.
    surface: vec4<f32>,
}
@group(1) @binding(0) var<uniform> m: M;
@group(1) @binding(1) var base_tex: texture_2d<f32>;
@group(1) @binding(2) var normal_tex: texture_2d<f32>;
@group(1) @binding(3) var orm_tex: texture_2d<f32>;
@group(1) @binding(4) var emissive_tex: texture_2d<f32>;
@group(1) @binding(5) var samp: sampler;

struct VIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) tangent: vec4<f32>,
    @location(4) m0: vec4<f32>,
    @location(5) m1: vec4<f32>,
    @location(6) m2: vec4<f32>,
    @location(7) m3: vec4<f32>,
    @location(8) n0: vec4<f32>,
    @location(9) n1: vec4<f32>,
    @location(10) n2: vec4<f32>,
    @location(11) color: vec4<f32>,
}
struct VOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) tangent: vec4<f32>,
    @location(3) uv: vec2<f32>,
    @location(4) color: vec4<f32>,
}

@vertex fn vs_main(v: VIn) -> VOut {
    let model = mat4x4<f32>(v.m0, v.m1, v.m2, v.m3);
    let normal_m = mat3x3<f32>(v.n0.xyz, v.n1.xyz, v.n2.xyz);
    let basis = mat3x3<f32>(v.m0.xyz, v.m1.xyz, v.m2.xyz);
    // A mirroring instance turns the tangent frame's handedness over.
    let mirror = select(1.0, -1.0, dot(cross(v.m0.xyz, v.m1.xyz), v.m2.xyz) < 0.0);
    let world = model * vec4<f32>(v.pos, 1.0);
    var out: VOut;
    out.clip = u.view_proj * world;
    out.world = world.xyz;
    out.normal = normal_m * v.normal;
    out.tangent = vec4<f32>(basis * v.tangent.xyz, v.tangent.w * mirror);
    out.uv = v.uv;
    out.color = v.color;
    return out;
}

@fragment fn fs_main(v: VOut) -> @location(0) vec4<f32> {
    let albedo = textureSample(base_tex, samp, v.uv).rgb * m.base.rgb * v.color.rgb;
    let orm = textureSample(orm_tex, samp, v.uv).rgb;
    let ao = mix(1.0, orm.r, m.surface.z);
    let rough = clamp(orm.g * m.surface.x, 0.05, 1.0);
    let metal = clamp(orm.b * m.surface.y, 0.0, 1.0);

    // The normal map, in glTF's tangent frame: bitangent = cross(normal, tangent) * w.
    let ng = normalize(v.normal);
    let t = normalize(v.tangent.xyz - ng * dot(ng, v.tangent.xyz));
    let b = cross(ng, t) * v.tangent.w;
    var tn = textureSample(normal_tex, samp, v.uv).xyz * 2.0 - 1.0;
    tn = vec3<f32>(tn.xy * m.surface.w, tn.z);
    let n = normalize(t * tn.x + b * tn.y + ng * tn.z);

    let l = u.sun_dir.xyz;
    let view = normalize(u.eye.xyz - v.world);
    let ndl = max(dot(n, l), 0.0);
    let h = normalize(l + view);
    let ndh = max(dot(n, h), 0.0);
    let a = rough * rough;
    let power = clamp(2.0 / max(a * a, 1e-4) - 2.0, 1.0, 2048.0);
    let f0 = mix(vec3<f32>(0.04), albedo, metal);
    let spec = f0 * ((power + 8.0) / 8.0) * pow(ndh, power) * ndl;
    let diffuse = albedo * (1.0 - metal);
    var lit: vec3<f32>;
    if (cel_on()) {
        let soft = max(u.style.z, 0.001) * 0.5;
        let gloss = smoothstep(0.5 - soft, 0.5 + soft, pow(ndh, power)) * cel_band(dot(n, l));
        lit = diffuse * cel_light(n, view, ao) + u.sun.rgb * f0 * gloss
            + f0 * flat_ambient() * ao * (1.0 - 0.5 * rough);
    } else {
        let sky = mix(u.ground.rgb, u.sky.rgb, n.z * 0.5 + 0.5);
        let r = reflect(-view, n);
        let sky_seen = mix(u.ground.rgb, u.sky.rgb, r.z * 0.5 + 0.5);
        lit = diffuse * (u.sun.rgb * ndl + sky * ao) + u.sun.rgb * spec
            + f0 * sky_seen * ao * (1.0 - 0.5 * rough);
    }
    let emissive = textureSample(emissive_tex, samp, v.uv).rgb * m.emissive.rgb;
    var c = mix(lit, albedo, v.color.a) + emissive;
    if (u.sun.w > 0.5) {
        c = pow(max(c, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.2));
    }
    return vec4<f32>(c, 1.0);
}
