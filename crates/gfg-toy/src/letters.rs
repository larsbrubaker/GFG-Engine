//! Text as solid letters: each glyph's outline given depth, with a fat round bevel, so it catches
//! the light like a moulded toy. One mesh a letter, so each can bounce on its own. A letter lies in
//! the x-y plane, facing +z, one unit high (the font's em), its middle at the origin.

use agg_gui::gl_renderer::tessellate_fill;
use agg_gui::text::Font;
use glam::{Vec2, Vec3};

use crate::mesh::{Material, Mesh};

/// One letter and where its middle belongs in the word (the word's own middle at x 0, its
/// baseline at y 0).
#[derive(Clone, Debug)]
pub struct Letter {
    pub mesh: Mesh,
    pub at: Vec2,
    pub size: Vec2,
}

/// How letters are cut.
#[derive(Clone, Copy, Debug)]
pub struct Cut {
    pub depth: f32,
    pub bevel: f32,
    /// Grows the whole letter by this, for a backing plate behind it.
    pub grow: f32,
    pub material: Material,
    pub face: Vec3,
    pub side: Vec3,
}

impl Default for Cut {
    fn default() -> Cut {
        Cut {
            depth: 0.26,
            bevel: 0.055,
            grow: 0.0,
            material: Material::Lacquer,
            face: Vec3::ONE,
            side: Vec3::splat(0.4),
        }
    }
}

/// `text` in `font` as letters; spaces only move what follows.
pub fn letters(font: &Font, text: &str, cut: &Cut) -> Vec<Letter> {
    let glyphs = agg_gui::text::shape_and_flatten_text_via_agg(font, text, 256.0, 0.0, 0.0);
    let glyphs: Vec<Vec<Vec<Vec2>>> = glyphs
        .into_iter()
        .map(|g| {
            g.iter()
                .map(|ring| tidy(ring))
                .filter(|ring| ring.len() > 2)
                .collect()
        })
        .collect();
    let all = || glyphs.iter().flatten().flatten();
    let (min, max) = all().fold((f32::MAX, f32::MIN), |(a, b), p| (a.min(p.x), b.max(p.x)));
    let middle = (min + max) / 2.0;
    glyphs
        .iter()
        .filter(|g| !g.is_empty())
        .map(|rings| {
            let points = || rings.iter().flatten();
            let low = points().fold(Vec2::MAX, |a, p| a.min(*p));
            let high = points().fold(Vec2::MIN, |a, p| a.max(*p));
            let centre = (low + high) / 2.0;
            let moved: Vec<Vec<Vec2>> = rings
                .iter()
                .map(|r| r.iter().map(|p| *p - centre).collect())
                .collect();
            Letter {
                mesh: solid(&moved, cut),
                at: Vec2::new(centre.x - middle, centre.y),
                size: high - low,
            }
        })
        .collect()
}

/// A ring in ems, without points that sit on top of each other.
fn tidy(ring: &[[f32; 2]]) -> Vec<Vec2> {
    let mut out: Vec<Vec2> = Vec::new();
    for p in ring {
        let p = Vec2::from(*p) / 256.0;
        if out.last().is_none_or(|l| l.distance(p) > 0.004) {
            out.push(p);
        }
    }
    while out.len() > 1 && out[0].distance(out[out.len() - 1]) < 0.004 {
        out.pop();
    }
    out
}

fn area(ring: &[Vec2]) -> f32 {
    (0..ring.len())
        .map(|i| ring[i].perp_dot(ring[(i + 1) % ring.len()]))
        .sum::<f32>()
        / 2.0
}

fn solid(rings: &[Vec<Vec2>], cut: &Cut) -> Mesh {
    let mut m = Mesh::new();
    // The outer ring is the biggest; a font may wind it either way.
    let outer = rings
        .iter()
        .map(|r| area(r))
        .fold(0.0f32, |a, b| if b.abs() > a.abs() { b } else { a })
        .signum();
    let half = cut.depth / 2.0;
    const STEPS: usize = 5;
    // Outward, corner by corner, with each corner's reach kept short of a spike.
    let outward = |ring: &[Vec2], i: usize| {
        let n = ring.len();
        let (a, b, c) = (ring[(i + n - 1) % n], ring[i], ring[(i + 1) % n]);
        let one = -(b - a).perp().normalize_or_zero() * outer;
        let two = -(c - b).perp().normalize_or_zero() * outer;
        let mid = (one + two).normalize_or(one);
        (mid, one, two, 1.0 / mid.dot(one).max(0.6))
    };
    let face_ring = |ring: &[Vec2], inset: f32| -> Vec<Vec2> {
        (0..ring.len())
            .map(|i| {
                let (mid, _, _, reach) = outward(ring, i);
                ring[i] + mid * reach * (cut.grow - inset)
            })
            .collect()
    };
    for ring in rings {
        let n = ring.len();
        // From the back edge, straight up the side, then over the bevel to the face.
        let mut layers = vec![
            (-half, 0.0, 0.0f32, cut.side),
            (half - cut.bevel, 0.0, 0.0, cut.side),
        ];
        for i in 0..=STEPS {
            let a = i as f32 / STEPS as f32 * std::f32::consts::FRAC_PI_2;
            let z = half - cut.bevel + cut.bevel * a.sin();
            layers.push((z, cut.bevel * (1.0 - a.cos()), a.sin(), cut.face));
        }
        for i in 0..n {
            let k = (i + 1) % n;
            let (mi, _, two_i, ri) = outward(ring, i);
            let (mk, one_k, _, rk) = outward(ring, k);
            // Smooth round a curve, crisp at a corner.
            let ni = if mi.dot(two_i) > 0.94 { mi } else { two_i };
            let nk = if mk.dot(one_k) > 0.94 { mk } else { one_k };
            for w in layers.windows(2) {
                if w[0].3 != w[1].3 {
                    continue;
                }
                let mut put =
                    |p: Vec2, mid: Vec2, reach: f32, n: Vec2, l: &(f32, f32, f32, Vec3)| {
                        let q = (p + mid * reach * (cut.grow - l.1)).extend(l.0);
                        let flat = (1.0 - l.2 * l.2).max(0.0).sqrt();
                        m.vertex(q, (n * flat).extend(l.2), q, (cut.material, l.3))
                    };
                let a = put(ring[i], mi, ri, ni, &w[0]);
                let b = put(ring[k], mk, rk, nk, &w[0]);
                let c = put(ring[k], mk, rk, nk, &w[1]);
                let d = put(ring[i], mi, ri, ni, &w[1]);
                if outer > 0.0 {
                    m.indices.extend([a, b, c, a, c, d]);
                } else {
                    m.indices.extend([a, c, b, a, d, c]);
                }
            }
        }
    }
    for (z, inset, up, color) in [
        (half, cut.bevel, 1.0, cut.face),
        (-half, 0.0, -1.0, cut.side),
    ] {
        let flat: Vec<Vec<[f32; 2]>> = rings
            .iter()
            .map(|r| {
                face_ring(r, inset)
                    .iter()
                    .map(|p| (*p * 256.0).to_array())
                    .collect()
            })
            .collect();
        let Some((points, indices)) = tessellate_fill(&flat) else {
            continue;
        };
        let first = m.vertices.len() as u32;
        for p in points.as_chunks::<2>().0 {
            let q = Vec3::new(p[0] / 256.0, p[1] / 256.0, z);
            m.vertex(q, Vec3::Z * up, q, (cut.material, color));
        }
        for t in indices.as_chunks::<3>().0 {
            let [a, b, c] = [0, 1, 2].map(|k| {
                let i = t[k] as usize * 2;
                Vec2::new(points[i], points[i + 1])
            });
            let ccw = (b - a).perp_dot(c - a) > 0.0;
            let (x, y) = if ccw == (up > 0.0) {
                (t[1], t[2])
            } else {
                (t[2], t[1])
            };
            m.indices.extend([first + t[0], first + x, first + y]);
        }
    }
    m
}
