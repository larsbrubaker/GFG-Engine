// The toy-box look. World is z up, metres; colours are linear until `finish`.
struct Ball {
    at: vec4<f32>,      // centre, radius
    color: vec4<f32>,   // rgb, glow
    ground: vec4<f32>,  // the plane under it: normal, height along it
};
struct Lamp {
    at: vec4<f32>,      // place, reach
    color: vec4<f32>,
};
struct U {
    view_proj: mat4x4<f32>,
    sun_proj: mat4x4<f32>,
    sky_proj: mat4x4<f32>,
    eye: vec4<f32>,       // w: 1 when the shader encodes sRGB itself
    sun_dir: vec4<f32>,   // w: 1 with shadows, 0 for lettering
    sun: vec4<f32>,       // w: balls in use
    sky: vec4<f32>,       // w: the sky map's span, metres
    back: vec4<f32>,      // w: the floor's height
    view: vec4<f32>,      // this view in the picture: x, y, w, h as shares of it
    misc: vec4<f32>,      // time; where the fade to the background starts and ends (z);
                          // lamps in use
    balls: array<Ball, 8>,
    lamps: array<Lamp, 16>,
};
@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(1) var sun_map: texture_depth_2d;
@group(0) @binding(2) var sun_cmp: sampler_comparison;
@group(0) @binding(3) var sky_map: texture_depth_2d;
// `rock.rs`: smooth noise (a) and its slope (rgb, halves and quarters of what it is), round and
// round every ROCK cells.
@group(0) @binding(4) var rock_map: texture_3d<f32>;
@group(0) @binding(5) var rock_s: sampler;
const ROCK: f32 = 16.0;
@group(1) @binding(0) var behind: texture_2d<f32>;
@group(1) @binding(1) var smooth_s: sampler;
// How many places a pixel asks the maps at: the sun's, and the sky's.
override SUN_TAPS: i32 = 9;
override SKY_TAPS: i32 = 10;
// The golden angle, as a turn: each tap's direction from the last one's.
const TURN: mat2x2<f32> = mat2x2<f32>(-0.7373688, 0.6754903, -0.6754903, -0.7373688);

struct VIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) grain: vec3<f32>,
    @location(3) color: vec4<f32>,   // a: the material
    @location(4) m0: vec4<f32>,
    @location(5) m1: vec4<f32>,
    @location(6) m2: vec4<f32>,
    @location(7) m3: vec4<f32>,
    @location(8) tint: vec4<f32>,    // a: glow
};
struct VOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) grain: vec3<f32>,
    @location(3) color: vec4<f32>,
    @location(4) glow: f32,
    // On stone, the lamps' light and where it comes from (`lamps_here`).
    @location(5) lamps: vec3<f32>,
    @location(6) toward: vec3<f32>,
};

@vertex fn vs_main(v: VIn) -> VOut {
    let m = mat4x4<f32>(v.m0, v.m1, v.m2, v.m3);
    let w = m * vec4<f32>(v.pos, 1.0);
    var o: VOut;
    o.clip = u.view_proj * w;
    o.world = w.xyz;
    // Parts are turned and stretched along their own axes; the inverse square undoes the stretch.
    let s = vec3<f32>(dot(v.m0.xyz, v.m0.xyz), dot(v.m1.xyz, v.m1.xyz), dot(v.m2.xyz, v.m2.xyz));
    o.normal = (m * vec4<f32>(v.normal / max(s, vec3<f32>(1e-8)), 0.0)).xyz;
    o.grain = v.grain;
    o.color = vec4<f32>(v.color.rgb * v.tint.rgb, v.color.a);
    o.glow = v.tint.a;
    o.lamps = vec3<f32>(0.0);
    o.toward = vec3<f32>(0.0);
    if (v.color.a > 5.5 && u.sun_dir.w > 0.5) {
        let here = lamps_here(w.xyz);
        o.lamps = here.light;
        o.toward = here.toward;
    }
    return o;
}
@vertex fn vs_sun(v: VIn) -> @builtin(position) vec4<f32> {
    return u.sun_proj * (mat4x4<f32>(v.m0, v.m1, v.m2, v.m3) * vec4<f32>(v.pos, 1.0));
}
@vertex fn vs_sky(v: VIn) -> @builtin(position) vec4<f32> {
    return u.sky_proj * (mat4x4<f32>(v.m0, v.m1, v.m2, v.m3) * vec4<f32>(v.pos, 1.0));
}

// ---- noise ----
fn hash3(p: vec3<f32>) -> f32 {
    var q = fract(p * vec3<f32>(0.1031, 0.1030, 0.0973));
    q += dot(q, q.yxz + 33.33);
    return fract((q.x + q.y) * q.z);
}
fn noise(p: vec3<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let w = f * f * (3.0 - 2.0 * f);
    let a = mix(hash3(i), hash3(i + vec3<f32>(1.0, 0.0, 0.0)), w.x);
    let b = mix(hash3(i + vec3<f32>(0.0, 1.0, 0.0)), hash3(i + vec3<f32>(1.0, 1.0, 0.0)), w.x);
    let c = mix(hash3(i + vec3<f32>(0.0, 0.0, 1.0)), hash3(i + vec3<f32>(1.0, 0.0, 1.0)), w.x);
    let d = mix(hash3(i + vec3<f32>(0.0, 1.0, 1.0)), hash3(i + vec3<f32>(1.0, 1.0, 1.0)), w.x);
    return mix(mix(a, b, w.y), mix(c, d, w.y), w.z);
}

// ---- the room the shiny things reflect: a warm studio with one big window ----
fn room(d: vec3<f32>, rough: f32) -> vec3<f32> {
    let up = d.z;
    let bounce = u.back.rgb * 0.55 + vec3<f32>(0.16, 0.10, 0.05);
    let wall = vec3<f32>(0.80, 0.74, 0.68);
    let ceiling = vec3<f32>(1.10, 1.08, 1.05);
    var c = mix(bounce, wall, smoothstep(-0.35 - rough, 0.30 + rough, up));
    c = mix(c, ceiling, smoothstep(0.35 - rough, 0.95, up));
    // A dark band at the horizon gives metal its contrast.
    c *= 1.0 - 0.50 * (1.0 - rough) * exp(-pow((up - 0.02) / 0.20, 2.0));
    // The window, four panes, toward the sun.
    let s = u.sun_dir.xyz;
    let r = normalize(cross(vec3<f32>(0.0, 0.0, 1.0), s));
    let t = cross(s, r);
    let k = dot(d, s);
    if (k > 0.05) {
        let q = vec2<f32>(dot(d, r), dot(d, t)) / k;
        let e = 0.035 + rough * 0.55;
        let box = max(abs(q.x) / 0.36, abs(q.y) / 0.46);
        var pane = 1.0 - smoothstep(1.0 - e, 1.0 + e, box);
        let bar = min(abs(q.x), abs(q.y));
        pane *= mix(smoothstep(0.012, 0.030, bar), 1.0, min(rough * 5.0, 1.0));
        c += u.sun.rgb * pane * mix(4.2, 0.9, min(rough * 1.8, 1.0));
    }
    return c;
}

// ---- light and shadow ----
fn sun_shadow(p: vec3<f32>, n: vec3<f32>, clip: vec2<f32>) -> f32 {
    let q = u.sun_proj * vec4<f32>(p + n * 0.02, 1.0);
    let uv = vec2<f32>(q.x * 0.5 + 0.5, 0.5 - q.y * 0.5);
    let texel = 1.0 / vec2<f32>(textureDimensions(sun_map));
    let a = fract(52.9829189 * fract(dot(clip, vec2<f32>(0.06711056, 0.00583715)))) * 6.2831853;
    var lit = 0.0;
    var toward = vec2<f32>(cos(a), sin(a));
    for (var i = 0; i < SUN_TAPS; i++) {
        let r = sqrt((f32(i) + 0.5) / f32(SUN_TAPS)) * 2.6;
        lit += textureSampleCompareLevel(
            sun_map, sun_cmp, uv + toward * r * texel, q.z - 0.0006);
        toward = TURN * toward;
    }
    let edge = max(abs(q.x), abs(q.y));
    return mix(lit / f32(SUN_TAPS), 1.0, smoothstep(0.94, 1.0, edge));
}
// How much of the sky things standing over or beside this point hide.
fn sky_open(p: vec3<f32>, n: vec3<f32>, clip: vec2<f32>) -> f32 {
    let a = fract(52.9829189 * fract(dot(clip.yx, vec2<f32>(0.06711056, 0.00583715)))) * 6.2831853;
    // The map is straight, so each tap's place in it is the first one's and a step.
    let m = u.sky_proj;
    let q = m * vec4<f32>(p + n * 0.10, 1.0);
    let step_x = vec2<f32>(m[0].x, m[1].x);
    let step_y = vec2<f32>(m[0].y, m[1].y);
    var shut = 0.0;
    var toward = vec2<f32>(cos(a), sin(a));
    for (var i = 0; i < SKY_TAPS; i++) {
        let r = sqrt((f32(i) + 0.5) / f32(SKY_TAPS)) * 0.62;
        let off = toward * r;
        toward = TURN * toward;
        let at = q.xy + vec2<f32>(dot(step_x, off), dot(step_y, off));
        let uv = vec2<f32>(at.x * 0.5 + 0.5, 0.5 - at.y * 0.5);
        let high = q.z + m[2].z * (0.03 + r * 0.30);
        shut += (1.0 - textureSampleCompareLevel(sky_map, sun_cmp, uv, high)) * (1.0 - 0.5 * r);
    }
    return 1.0 - 0.80 * shut / f32(SKY_TAPS);
}
struct Cast { sun: vec3<f32>, open: f32 };
// What the marbles do to the light here: soft shade, colour thrown through the glass, contact.
fn ball_light(p: vec3<f32>, n: vec3<f32>, skip: i32) -> Cast {
    var c: Cast;
    c.sun = vec3<f32>(1.0);
    c.open = 1.0;
    let s = u.sun_dir.xyz;
    for (var i = 0; i < i32(u.sun.w); i++) {
        if (i == skip) { continue; }
        let b = u.balls[i];
        let r = b.at.w;
        let to = b.at.xyz - p;
        let along = dot(to, s);
        if (along > 0.0) {
            let off = length(to - s * along) / r;
            let soft = 0.05 + 0.05 * along;
            let shade = 1.0 - smoothstep(1.0 - soft, 1.0 + soft, off);
            // The glass gathers the light: dim at the rim of the shadow, bright in the middle.
            let fade = 1.0 / (1.0 + max(along - r, 0.0) * 0.55);
            let star = exp(-off * off * 11.0) * 3.4 + exp(-off * off * 60.0) * 5.0;
            let vein = 0.75 + 0.5 * sin(off * 9.0 + atan2(to.y, to.x) * 3.0);
            let through = b.color.rgb * (0.20 + star * fade * vein) + vec3<f32>(0.10);
            c.sun *= mix(vec3<f32>(1.0), through, shade);
        }
        let d2 = max(dot(to, to), r * r);
        c.open *= 1.0 - 0.85 * clamp(dot(n, to) / sqrt(d2), 0.0, 1.0) * r * r / d2;
    }
    return c;
}

// The coloured lamps' light here: gone at each one's reach, and a little of it round corners.
fn lamp_light(p: vec3<f32>, n: vec3<f32>) -> vec3<f32> {
    var sum = vec3<f32>(0.0);
    for (var i = 0; i < i32(u.misc.w); i++) {
        let l = u.lamps[i];
        let to = l.at.xyz - p;
        let far = length(to);
        let near = max(1.0 - far / l.at.w, 0.0);
        let face = 0.18 + 0.82 * max(dot(n, to) / max(far, 0.001), 0.0);
        sum += l.color.rgb * near * near * face;
    }
    return sum;
}

// The same added up for a place, whichever way it faces: how much light, and from where, longer the
// more it is all from one side. A sheet of rock has its corners close together, so this is done at
// those and only turned to the ridges in each pixel; the lamps in every pixel are a third of a
// phone's frame.
struct Here { light: vec3<f32>, toward: vec3<f32> };
fn lamps_here(p: vec3<f32>) -> Here {
    var h: Here;
    h.light = vec3<f32>(0.0);
    h.toward = vec3<f32>(0.0);
    var all = 0.0;
    for (var i = 0; i < i32(u.misc.w); i++) {
        let l = u.lamps[i];
        let to = l.at.xyz - p;
        let far = length(to);
        let near = max(1.0 - far / l.at.w, 0.0);
        let light = l.color.rgb * near * near;
        let much = dot(light, vec3<f32>(0.33));
        h.light += light;
        h.toward += to / max(far, 0.001) * much;
        all += much;
    }
    h.toward /= max(all, 0.0001);
    return h;
}

// ---- finish: exposure, a soft shoulder, sRGB ----
fn finish(c: vec3<f32>) -> vec3<f32> {
    let x = max(c, vec3<f32>(0.0));
    // Straight to 0.6, then bends to 1, so lacquer keeps its colour and glints roll off.
    let over = max(x - vec3<f32>(0.6), vec3<f32>(0.0));
    var y = min(x, vec3<f32>(0.6)) + 0.4 * (vec3<f32>(1.0) - exp(-over / 0.4));
    if (u.eye.w > 0.5) {
        y = select(1.055 * pow(y, vec3<f32>(1.0 / 2.4)) - 0.055, y * 12.92, y < vec3<f32>(0.0031308));
    }
    return y;
}
fn unfinish(c: vec3<f32>) -> vec3<f32> {
    var y = c;
    if (u.eye.w > 0.5) {
        y = select(pow((y + 0.055) / 1.055, vec3<f32>(2.4)), y / 12.92, y < vec3<f32>(0.04045));
    }
    let over = min(max(y - vec3<f32>(0.6), vec3<f32>(0.0)) / 0.4, vec3<f32>(0.985));
    return min(y, vec3<f32>(0.6)) - 0.4 * log(vec3<f32>(1.0) - over);
}

// ---- materials ----
struct Surface { base: vec3<f32>, rough: f32, metal: f32, coat: f32 };

fn maple(g: vec3<f32>, base: vec3<f32>, seed: f32) -> vec3<f32> {
    let p = g + vec3<f32>(seed * 17.3, seed * 5.1, seed * 9.7);
    let warp = noise(vec3<f32>(p.x * 0.55, p.y * 1.6, p.z * 1.6)) - 0.5;
    let rings = noise(vec3<f32>(p.x * 0.35, (p.y + warp * 0.55) * 7.0, (p.z + warp * 0.4) * 7.0));
    let fibre = noise(vec3<f32>(p.x * 2.6, p.y * 62.0, p.z * 62.0));
    let line = pow(abs(sin((p.y * 3.1 + p.z * 2.3 + warp * 2.4 + rings * 0.35) * 5.5)), 9.0);
    var c = base * (0.90 + 0.17 * rings);
    c = mix(c, base * vec3<f32>(0.83, 0.68, 0.50), line * 0.28);
    c *= 0.955 + 0.075 * fibre;
    return c * (0.95 + 0.10 * hash3(vec3<f32>(seed, 3.0, 7.0)));
}

// Split rock at a point: which way its ridges rise there, and how high on them it is, 0 to 1.
// Slanted layers, each octave finer; those smaller than a pixel (`wide` metres) are left out, or
// they would crawl.
fn crag(g: vec3<f32>, wide: f32) -> vec4<f32> {
    var q = vec3<f32>(g.x + g.y * 0.45, g.y * 1.5 - g.x * 0.25, g.z) * 1.7;
    // How q changes with g, to carry each octave's slope back.
    var x = vec3<f32>(1.7, -0.425, 0.0);
    var y = vec3<f32>(0.765, 2.55, 0.0);
    var z = 1.7;
    var sum = vec4<f32>(0.0);
    var size = 0.5;
    var fine = 1.7;
    for (var i = 0; i < 4; i++) {
        let seen = 1.0 - smoothstep(0.25, 0.7, wide * fine);
        let here = textureSampleLevel(rock_map, rock_s, q / ROCK, 0.0);
        let side = here.a * 2.0 - 1.0;
        let ridge = 1.0 - abs(side);
        let slope = (here.rgb - 128.0 / 255.0) * 4.0 * (-4.0 * ridge * sign(side)) * seen;
        sum += vec4<f32>(dot(slope, x), dot(slope, y), slope.z * z, mix(0.45, ridge * ridge, seen)) * size;
        size *= 0.52;
        fine *= 2.3;
        q = vec3<f32>(q.x * 2.3 + q.y * 0.5, q.y * 2.3 - q.x * 0.5, q.z * 2.3) + 5.7;
        x = vec3<f32>(x.x * 2.3 + x.y * 0.5, x.y * 2.3 - x.x * 0.5, 0.0);
        y = vec3<f32>(y.x * 2.3 + y.y * 0.5, y.y * 2.3 - y.x * 0.5, 0.0);
        z *= 2.3;
    }
    return sum;
}
// The normal of rock with those ridges on it, and how high on them this is.
fn stone(g: vec3<f32>, n: vec3<f32>, wide: f32) -> vec4<f32> {
    let here = crag(g, wide);
    let along = here.xyz - n * dot(here.xyz, n);
    return vec4<f32>(normalize(n - along * 0.16), here.w);
}

fn surface(v: VOut, wide: f32) -> Surface {
    var s: Surface;
    let kind = i32(v.color.a + 0.5);
    let g = v.grain;
    if (kind == 0) {
        s.base = maple(g, v.color.rgb, floor(v.color.r * 91.0));
        s.rough = 0.42; s.metal = 0.0; s.coat = 0.45;
    } else if (kind == 1) {
        // Planking: boards a metre and a half long, half a metre wide, staggered.
        let row = floor(g.y / 0.5);
        let x = g.x + hash3(vec3<f32>(row, 1.0, 2.0)) * 1.5;
        let col = floor(x / 1.5);
        let seed = hash3(vec3<f32>(row, col, 4.0)) * 40.0;
        s.base = maple(g, v.color.rgb, floor(seed));
        let fy = abs(fract(g.y / 0.5) - 0.5) * 0.5;
        let fx = abs(fract(x / 1.5) - 0.5) * 1.5;
        let w = wide + 0.004;
        let seam = max(smoothstep(0.25 - w - 0.006, 0.25, fy), smoothstep(0.75 - w - 0.006, 0.75, fx));
        s.base *= 1.0 - 0.32 * seam * clamp(0.014 / w, 0.25, 1.0);
        s.base *= 0.93 + 0.14 * hash3(vec3<f32>(row, col, 9.0));
        s.rough = 0.36; s.metal = 0.0; s.coat = 0.55 * (1.0 - seam);
    } else if (kind == 2) {
        s.base = v.color.rgb * (0.97 + 0.05 * noise(g * 5.0));
        s.rough = 0.10; s.metal = 0.0; s.coat = 1.0;
    } else if (kind == 3) {
        s.base = v.color.rgb; s.rough = 0.17; s.metal = 1.0; s.coat = 0.0;
    } else if (kind == 4) {
        // Rope: strands winding along x.
        let turn = atan2(g.z, g.y);
        let strand = sin(turn * 3.0 + g.x * 90.0);
        s.base = v.color.rgb * (0.62 + 0.38 * smoothstep(-0.9, 0.5, strand));
        s.base *= 0.9 + 0.2 * noise(g * 160.0);
        s.rough = 0.95; s.metal = 0.0; s.coat = 0.0;
    } else {
        // The floor: seamless paper. Stone too, until its ridges are put on it.
        s.base = v.color.rgb; s.rough = 1.0; s.metal = 0.0; s.coat = 0.0;
    }
    return s;
}

@fragment fn fs_main(v: VOut) -> @location(0) vec4<f32> {
    // Taken here because a browser refuses a derivative inside a branch.
    let across = fwidth(v.grain);
    var n = normalize(v.normal);
    let to_eye = normalize(u.eye.xyz - v.world);
    if (dot(n, to_eye) < 0.0 && v.color.a < 4.5) { n = -n; }
    var s = surface(v, max(across.x, across.y));
    if (v.color.a > 5.5) {
        let rock = stone(v.grain, n, max(across.x, across.y));
        n = rock.xyz;
        s.base *= 0.30 + 1.25 * rock.w;
    }
    let sun = u.sun_dir.xyz;
    let face = max(dot(n, sun), 0.0);
    var lit = vec3<f32>(face);
    var open = 1.0;
    if (u.sun_dir.w > 0.5) {
        let ball = ball_light(v.world, n, -1);
        lit *= sun_shadow(v.world, n, v.clip.xy) * ball.sun;
        open = sky_open(v.world, n, v.clip.xy) * ball.open;
    }
    let up = n.z * 0.5 + 0.5;
    // Light off the coloured floor reaches undersides and sides.
    let fill = max(dot(n, normalize(vec3<f32>(to_eye.xy, 0.3))), 0.0) * 0.30;
    let sky = (mix(u.back.rgb * 0.40 + vec3<f32>(0.08), u.sky.rgb, up * 0.85 + 0.15 * up * up) + vec3<f32>(fill)) * open;
    let mirror = reflect(-to_eye, n);
    let edge = pow(1.0 - max(dot(n, to_eye), 0.0), 5.0);
    let shaded = 0.30 + 0.70 * clamp(dot(lit, vec3<f32>(0.4)), 0.0, 1.0);
    var lamps = vec3<f32>(0.0);
    if (v.color.a > 5.5) {
        lamps = v.lamps * (0.18 + 0.82 * max(dot(n, v.toward), 0.0));
    } else if (u.sun_dir.w > 0.5) {
        lamps = lamp_light(v.world, n);
    }
    var c: vec3<f32>;
    if (s.metal > 0.5) {
        let f = s.base + (vec3<f32>(1.0) - s.base) * edge;
        let brushed = 0.03 * (noise(v.grain * vec3<f32>(6.0, 90.0, 90.0)) - 0.5);
        c = room(normalize(mirror + vec3<f32>(brushed)), s.rough) * f * (0.35 + 0.65 * open) * shaded * 1.18;
        c += s.base * (lit * u.sun.rgb * 0.22 + lamps * 0.4);
    } else {
        c = s.base * (lit * u.sun.rgb + sky + lamps);
        let f = (0.045 + 0.70 * edge) * s.coat;
        c += room(mirror, s.rough) * f * open * shaded;
        // The sun's own glint on lacquer.
        let h = max(dot(n, normalize(sun + to_eye)), 0.0);
        let sharp = 2.0 / (s.rough * s.rough + 0.004);
        c += u.sun.rgb * lit * s.coat * pow(h, sharp) * sharp * 0.006;
    }
    c = mix(c, v.color.rgb * 1.15, clamp(v.glow, 0.0, 1.0));
    c += v.color.rgb * max(v.glow - 1.0, 0.0);
    if (u.sun_dir.w > 0.5) {
        // Legs sink into the floor's colour, so the eye stays on the course.
        let far = 1.0 - smoothstep(u.misc.z, u.misc.y, v.world.z);
        c = mix(c, u.back.rgb * (0.55 + 0.55 * lit.g * open), far * 0.30 * step(v.color.a, 4.5));
    }
    return vec4<f32>(finish(c), 1.0);
}

// ---- glows: added light round a point or a line ----
struct LOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) at: vec2<f32>,                             // from the line's middle, in sizes
    @location(1) @interpolate(flat) halfway: f32,              // half the line, in sizes
    @location(2) @interpolate(flat) color: vec3<f32>,
};
@vertex fn vs_glow(
    @location(0) pos: vec3<f32>,
    @location(4) a: vec4<f32>,   // w: the size
    @location(5) b: vec4<f32>,
    @location(8) color: vec4<f32>,
) -> LOut {
    let middle = (a.xyz + b.xyz) * 0.5;
    let line = b.xyz - a.xyz;
    let toward = normalize(u.eye.xyz - middle);
    // Across the view, so that a line coming at the eye becomes a disc.
    var side = line - toward * dot(line, toward);
    let long = length(side);
    if (long < 0.0001) {
        side = cross(toward, vec3<f32>(0.31, 0.95, 0.05));
    }
    let x = normalize(side);
    let y = cross(toward, x);
    var o: LOut;
    o.halfway = long * 0.5 / a.w;
    o.at = vec2<f32>(pos.x * (o.halfway + 1.0), pos.y);
    o.clip = u.view_proj * vec4<f32>(middle + (x * o.at.x + y * o.at.y) * a.w, 1.0);
    o.color = color.rgb;
    return o;
}
@fragment fn fs_glow(v: LOut) -> @location(0) vec4<f32> {
    let off = length(vec2<f32>(max(abs(v.at.x) - v.halfway, 0.0), v.at.y));
    let near = max(1.0 - off, 0.0);
    return vec4<f32>(finish(v.color * near * near * near), 0.0);
}

// ---- the glass marbles, traced ----
struct GOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) @interpolate(flat) q0: vec4<f32>,
    @location(2) @interpolate(flat) q1: vec4<f32>,
    @location(3) @interpolate(flat) q2: vec4<f32>,
    @location(4) @interpolate(flat) color: vec4<f32>,
    @location(5) @interpolate(flat) who: vec4<f32>,
};
@vertex fn vs_glass(
    @location(0) pos: vec3<f32>,
    @location(4) m0: vec4<f32>, @location(5) m1: vec4<f32>,
    @location(6) m2: vec4<f32>, @location(7) m3: vec4<f32>,
    @location(8) tint: vec4<f32>,
) -> GOut {
    // The columns are unit axes; m3 is the centre and radius, m0.w the ball's number, m1.w its
    // pattern.
    var o: GOut;
    let r = m3.w;
    let turned = m0.xyz * pos.x + m1.xyz * pos.y + m2.xyz * pos.z;
    o.world = m3.xyz + turned * r * 1.004;
    o.clip = u.view_proj * vec4<f32>(o.world, 1.0);
    o.q0 = m0; o.q1 = m1; o.q2 = m2;
    o.color = tint;
    o.who = m3;
    return o;
}
// How much coloured glass is at `p` in the marble's own frame (radius 1), and its shade.
fn swirl(p: vec3<f32>, pattern: f32) -> vec2<f32> {
    // Two ribbons that wind about z, one fat and one thin, folding as they go.
    let a = p.z * (1.9 + 0.4 * pattern) + 0.5 * sin(p.z * 2.1 + pattern);
    let q = vec2<f32>(p.x * cos(a) - p.y * sin(a), p.x * sin(a) + p.y * cos(a));
    let body = 1.0 - smoothstep(0.72, 0.88, length(p));
    let fold = q.y - 0.34 * sin(q.x * 2.9);
    let thick = 0.15 - 0.10 * abs(q.x);
    let ribbon = 1.0 - smoothstep(0.50, 0.64, abs(q.x + 0.10));
    let fat = (1.0 - smoothstep(thick * 0.45, thick, abs(fold))) * ribbon;
    let thin = 1.0 - smoothstep(0.02, 0.07, abs(fold - 0.44 + 0.30 * q.x)) * (1.0 - smoothstep(0.30, 0.46, abs(q.x - 0.12)));
    // Milky streaks running along the ribbon.
    let streak = 0.5 + 0.5 * sin(q.x * 9.0 + fold * 5.0 + pattern * 1.7);
    return vec2<f32>(max(fat, thin * 0.7) * body, streak);
}
@fragment fn fs_glass(v: GOut) -> @location(0) vec4<f32> {
    let centre = v.who.xyz;
    let r = v.who.w;
    let who = i32(v.q0.w + 0.5);
    let ro = (u.eye.xyz - centre) / r;
    let rd = normalize(v.world - u.eye.xyz);
    let b = dot(ro, rd);
    let h = max(b * b - dot(ro, ro) + 1.0, 0.0);
    let n = normalize(ro + rd * (-b - sqrt(h)));
    let hit = centre + n * r;
    let facing = max(-dot(n, rd), 0.0);
    let turn = mat3x3<f32>(v.q0.xyz, v.q1.xyz, v.q2.xyz);
    let glow = v.color.a;
    let sun = u.sun_dir.xyz;

    // Is this marble itself in the shade?
    var lit = 1.0;
    if (u.sun_dir.w > 0.5) {
        lit = 0.25 + 0.75 * sun_shadow(centre + sun * r * 1.1, vec3<f32>(0.0), v.clip.xy);
    }

    let inside = refract(rd, n, 1.0 / 1.45);
    let path = max(-2.0 * dot(n, inside), 0.02);
    let out_n = n + inside * path;

    // What is behind, bent through the ball: where the leaving ray meets the road.
    var bent = refract(inside, -out_n, 1.45);
    if (dot(bent, bent) < 0.01) { bent = reflect(inside, -out_n); }
    let leave = centre + out_n * r;
    let g = u.balls[who].ground;
    var back = room(bent, 0.12) * (0.55 + 0.45 * lit);
    let toward = dot(bent, g.xyz);
    if (toward < -0.02) {
        let t = min((g.w - dot(leave, g.xyz)) / toward, 3.0 * r);
        let on = leave + bent * max(t, 0.0);
        let q = u.view_proj * vec4<f32>(on, 1.0);
        let ndc = q.xy / max(q.w, 0.01);
        let off = max(abs(ndc.x), abs(ndc.y));
        let inside_view = clamp(vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5), vec2<f32>(0.002), vec2<f32>(0.998));
        let uv = u.view.xy + inside_view * u.view.zw;
        // Past the picture's edge there is nothing to see: the room's own colour, faded in.
        back = mix(unfinish(textureSampleLevel(behind, smooth_s, uv, 0.0).rgb), back, smoothstep(0.9, 1.0, off));
    }
    // Thin colour in the clear glass.
    let clear = mix(vec3<f32>(1.0), v.color.rgb * 0.85 + vec3<f32>(0.25), 0.30);
    back *= pow(clear, vec3<f32>(path));

    // Through the swirl, front to back.
    var sum = vec3<f32>(0.0);
    var left = 1.0;
    let steps = 26;
    let dt = path / f32(steps);
    let l = sun * turn;
    for (var i = 0; i < steps; i++) {
        let p = (n + inside * (f32(i) + 0.5) * dt) * turn;
        let d = swirl(p, v.q1.w);
        if (d.x > 0.01) {
            // The ribbon is brightest where the light reaches it first.
            let toward_sun = swirl(p + l * 0.17, v.q1.w).x;
            let light = 0.42 + 0.80 * (1.0 - toward_sun) * lit;
            let milk = 0.42 * d.y * d.y * d.y * (1.0 - 0.6 * toward_sun);
            let hue = mix(v.color.rgb * (0.55 + 0.45 * v.color.rgb), vec3<f32>(1.0), milk);
            let a = 1.0 - exp(-d.x * dt * 17.0);
            sum += left * a * hue * light;
            left *= 1.0 - a;
        }
        if (left < 0.02) { break; }
    }
    var c = sum + back * left;

    // Light gathered on the far side from the sun, the glow a glass ball has at its foot.
    let far = max(dot(out_n, -sun), 0.0);
    c += (v.color.rgb * 0.75 + vec3<f32>(0.25)) * pow(far, 9.0) * 1.0 * lit * (0.35 + 0.65 * left);

    // The skin: the window, the room, a dark rim just inside the edge.
    let fresnel = 0.04 + 0.96 * pow(1.0 - facing, 5.0);
    c *= 1.0 - 0.38 * smoothstep(0.50, 0.12, facing);
    let mirror = reflect(rd, n);
    let shine = room(mirror, 0.015) * (0.45 + 0.55 * lit);
    c = mix(c, shine, clamp(fresnel, 0.0, 0.80));
    // The window itself, brighter than any reflection of a wall.
    c += max(shine - vec3<f32>(1.6), vec3<f32>(0.0)) * 0.30;
    c = mix(c, v.color.rgb * 1.4 + vec3<f32>(0.4), glow * (0.30 + 0.45 * pow(1.0 - facing, 2.0)));
    return vec4<f32>(finish(c), 1.0);
}
