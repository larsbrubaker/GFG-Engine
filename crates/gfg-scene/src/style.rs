//! How a scene is drawn: `Style::Lit`, the plain sun-and-sky shading (the default), or
//! `Style::Cel`, an anime look: the sun's light cut into a few flat bands, a flat ambient tinted
//! in shadow, an optional thin rim light, and a dark outline around every instance that has not
//! opted out (`Instance::outline`). A game sets it on the renderer (`SceneRenderer::set_style`),
//! and it holds for every frame after.
//!
//! The renderer hands a style to the shaders in the scene's uniform buffer (`uniform_words`);
//! `STYLE_WGSL` is the shading both the shape shader and `model.wgsl` call, put in front of
//! each after the uniforms, so a shape and a model in one scene band and tint alike. The outline
//! itself is `outline.rs` and `outline.wgsl`.
//!
//! The bands. The sun's diffuse share, `max(n·l, 0)`, is cut into `bands - 1` equal steps above
//! the terminator, so two bands are lit and shadowed, three add a half-lit band, and so on.
//! Each step is eased over `softness` of a band, so a band's edge does not stair-step across a
//! curved surface. The sky and ground's ambient is flat (their mean, whatever way a face turns),
//! so a band reads as one colour, and in shadow it is multiplied by `shadow`, a tint that keeps
//! shadow coloured rather than grey.

use glam::Vec3;

/// The look of a whole scene.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Style {
    /// Smooth shading by the sun and the sky's hemisphere; no outlines.
    #[default]
    Lit,
    /// Anime cel shading and outlines (`Cel`).
    Cel(Cel),
}

/// Cel shading's settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cel {
    /// How many flat tones the sun makes, shadow included (2 or more; fewer is taken as 2).
    pub bands: u32,
    /// How far a band's edge eases into the next, as a share of a band (0 to 1): a little, so
    /// the edges do not alias.
    pub softness: f32,
    /// Linear colour the flat ambient is multiplied by in shadow (white: no tint).
    pub shadow: Vec3,
    /// A thin light along the silhouette, in the sun's colour: 0 none, 1 the sun's full light.
    pub rim: f32,
    pub outline: Outline,
}

impl Default for Cel {
    /// Three tones, softly edged, a cool lavender shadow, no rim, and the default outline.
    fn default() -> Cel {
        Cel {
            bands: 3,
            softness: 0.08,
            shadow: Vec3::new(0.62, 0.58, 0.85),
            rim: 0.0,
            outline: Outline::default(),
        }
    }
}

/// The dark line drawn around every instance that keeps its outline (`Instance::outline`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Outline {
    /// Linear colour.
    pub color: Vec3,
    /// Screen pixels, in agg-gui's logical units (so a phone's dense screen draws it as wide to
    /// the eye as a desktop's; the renderer scales by the device scale and the supersampling).
    /// 0 draws no outline.
    pub width: f32,
}

impl Default for Outline {
    /// Near black with a touch of violet, two pixels wide.
    fn default() -> Outline {
        Outline {
            color: Vec3::new(0.01, 0.007, 0.018),
            width: 2.0,
        }
    }
}

impl Style {
    /// Cel shading with its defaults (`Cel::default`).
    pub fn cel() -> Style {
        Style::Cel(Cel::default())
    }

    /// The outline to draw, if any: cel's, when it is wider than nothing.
    pub fn outline(&self) -> Option<Outline> {
        match self {
            Style::Lit => None,
            Style::Cel(cel) => (cel.outline.width > 0.0).then_some(cel.outline),
        }
    }

    /// The style's three uniform words, as `STYLE_WGSL` reads them: `style` (cel on, bands,
    /// softness, rim), `shadow` (the tint) and `outline` (its colour, already as the frame
    /// wants it, and its width in the picture's pixels, `pixels_per_unit` to a logical pixel).
    pub(crate) fn uniform_words(
        &self,
        outline_color: impl Fn(Vec3) -> Vec3,
        pixels_per_unit: f32,
    ) -> [[f32; 4]; 3] {
        match self {
            Style::Lit => [[0.0; 4], [1.0, 1.0, 1.0, 0.0], [0.0; 4]],
            Style::Cel(cel) => {
                let line = outline_color(cel.outline.color);
                [
                    [
                        1.0,
                        cel.bands.max(2) as f32,
                        cel.softness.clamp(0.0, 1.0),
                        cel.rim.max(0.0),
                    ],
                    cel.shadow.extend(0.0).to_array(),
                    line.extend(cel.outline.width.max(0.0) * pixels_per_unit)
                        .to_array(),
                ]
            }
        }
    }
}

/// The shading both shaders share in cel style, after the uniforms (`U`). `cel_band` is the
/// sun's banded share; `flat_ambient` the sky and ground's mean; `cel_light` the whole light
/// on a face of normal `n` seen along `view` (toward the eye), `ao` darkening the ambient.
pub(crate) const STYLE_WGSL: &str = "
fn cel_on() -> bool {
    return u.style.x > 0.5;
}

fn cel_band(ndl: f32) -> f32 {
    let steps = max(u.style.y, 2.0) - 1.0;
    let x = max(ndl, 0.0) * steps;
    let k = floor(x);
    let soft = max(u.style.z, 0.001);
    let eased = k + smoothstep(0.0, soft, x - k);
    return clamp(eased, 0.0, steps) / steps;
}

fn flat_ambient() -> vec3<f32> {
    return 0.5 * (u.sky.rgb + u.ground.rgb);
}

fn cel_light(n: vec3<f32>, view: vec3<f32>, ao: f32) -> vec3<f32> {
    let lit = cel_band(dot(n, u.sun_dir.xyz));
    let ambient = flat_ambient() * mix(u.shadow.rgb, vec3<f32>(1.0), lit) * ao;
    let edge = 1.0 - max(dot(n, view), 0.0);
    let rim = u.style.w * smoothstep(0.72, 0.72 + max(u.style.z, 0.01), edge);
    return u.sun.rgb * (lit + rim) + ambient;
}
";
