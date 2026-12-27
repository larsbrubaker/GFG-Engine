//! `Mesh`: one body of triangles in metres, each vertex with its material, its colour and where it
//! is in its piece of wood (`grain`, x along the grain). The builders add a piece at a time, so a
//! whole course is one mesh and one draw.

use bytemuck::{Pod, Zeroable};
use glam::{Mat3, Quat, Vec2, Vec3};

/// What a piece is made of. The numbers are the shader's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Material {
    /// One block of maple.
    Wood = 0,
    /// Maple laid as boards, for a floor to roll on.
    Boards = 1,
    /// Glossy lacquer.
    Lacquer = 2,
    /// Brass, or any polished metal of its colour.
    Metal = 3,
    /// Rope, wound along x.
    Rope = 4,
    /// The plain floor under everything.
    Paper = 5,
    /// Split rock of its colour, finer the nearer it is seen. `grain` is where in the rock it is,
    /// in metres.
    Stone = 6,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct Vertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub grain: [f32; 3],
    /// Linear colour, and the material's number.
    pub color: [f32; 4],
}

#[derive(Clone, Debug, Default)]
pub struct Mesh {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
}

/// Where a piece stands: its middle and its turn.
#[derive(Clone, Copy, Debug)]
pub struct At {
    pub at: Vec3,
    pub turn: Quat,
}

impl At {
    pub fn new(at: Vec3, turn: Quat) -> At {
        At { at, turn }
    }

    pub fn flat(at: Vec3) -> At {
        At::new(at, Quat::IDENTITY)
    }

    fn point(&self, p: Vec3) -> Vec3 {
        self.at + self.turn * p
    }
}

impl From<Vec3> for At {
    fn from(at: Vec3) -> At {
        At::flat(at)
    }
}

impl Mesh {
    /// The memory it takes.
    pub fn bytes(&self) -> usize {
        std::mem::size_of_val(&self.vertices[..]) + std::mem::size_of_val(&self.indices[..])
    }

    pub fn new() -> Mesh {
        Mesh::default()
    }

    /// Adds a vertex and answers its number.
    pub fn vertex(&mut self, pos: Vec3, normal: Vec3, grain: Vec3, look: (Material, Vec3)) -> u32 {
        self.vertices.push(Vertex {
            pos: pos.to_array(),
            normal: normal.normalize_or(Vec3::Z).to_array(),
            grain: grain.to_array(),
            color: look.1.extend(look.0 as u32 as f32).to_array(),
        });
        self.vertices.len() as u32 - 1
    }

    fn quad(&mut self, a: u32, b: u32, c: u32, d: u32) {
        self.indices.extend([a, b, c, a, c, d]);
    }

    /// A box `size` across with its edges rounded by `r`.
    pub fn rounded_box(&mut self, at: impl Into<At>, size: Vec3, r: f32, look: (Material, Vec3)) {
        let at = at.into();
        let half = size / 2.0;
        let r = r.min(half.min_element() * 0.98).max(0.0005);
        // Nobody sees the corners of an edge a few centimetres round.
        let steps = if r > 0.06 { 3 } else { 2 };
        let core = half - Vec3::splat(r);
        // Each face is a grid: the round edge's steps, the flat, the round edge again.
        let ring: Vec<(f32, f32)> = (0..=steps)
            .map(|i| (-1.0, -1.0 + i as f32 / steps as f32))
            .chain((0..=steps).map(|i| (1.0, i as f32 / steps as f32)))
            .collect();
        let n = ring.len() as u32;
        for axis in 0..3 {
            for side in [-1.0f32, 1.0] {
                let w = Vec3::AXES[axis] * side;
                let u = Vec3::AXES[(axis + 1) % 3];
                let v = w.cross(u);
                let first = self.vertices.len() as u32;
                for &(cv, tv) in &ring {
                    for &(cu, tu) in &ring {
                        // The cube's own point, pushed out to the sphere at its corner.
                        let angle = |t: f32| (t * std::f32::consts::FRAC_PI_4).tan();
                        let normal = (w + u * angle(tu) + v * angle(tv)).normalize();
                        let corner = (w + u * cu + v * cv) * core;
                        let p = corner + normal * r;
                        self.vertex(at.point(p), at.turn * normal, p, look);
                    }
                }
                for j in 0..n - 1 {
                    for i in 0..n - 1 {
                        let a = first + j * n + i;
                        self.quad(a, a + 1, a + n + 1, a + n);
                    }
                }
            }
        }
    }

    /// A round bar of radius `r` through `points`, its corners rounded by `bend`, its ends round.
    pub fn tube(&mut self, points: &[Vec3], r: f32, bend: f32, look: (Material, Vec3)) {
        const AROUND: u32 = 12;
        let path = rounded_path(points, bend);
        if path.len() < 2 {
            return;
        }
        let way = |i: usize| {
            let (a, b) = (path[i.saturating_sub(1)], path[(i + 1).min(path.len() - 1)]);
            (b - a).normalize_or(Vec3::X)
        };
        // Carried along from ring to ring so the bar does not twist.
        let mut side = way(0).any_orthonormal_vector();
        let mut rings: Vec<(Vec3, Vec3, Vec3, f32, f32, f32)> = Vec::new();
        let mut run = 0.0;
        for i in 0..path.len() {
            let t = way(i);
            side = (side - t * side.dot(t)).normalize_or(t.any_orthonormal_vector());
            let (s, up) = (side, t.cross(side));
            if i > 0 {
                run += path[i].distance(path[i - 1]);
            }
            let cap = |sign: f32, k: usize| {
                let a = k as f32 / 3.0 * std::f32::consts::FRAC_PI_2;
                (path[i] + t * sign * r * a.cos(), a.sin(), a.cos() * sign)
            };
            if i == 0 {
                rings.extend((0..3).map(|k| {
                    let (p, wide, lean) = cap(-1.0, k);
                    (p, s, up, wide, lean, run)
                }));
            }
            rings.push((path[i], s, up, 1.0, 0.0, run));
            if i + 1 == path.len() {
                rings.extend((0..3).rev().map(|k| {
                    let (p, wide, lean) = cap(1.0, k);
                    (p, s, up, wide, lean, run)
                }));
            }
        }
        let first = self.vertices.len() as u32;
        for (p, s, up, wide, lean, run) in &rings {
            let t = s.cross(*up);
            for k in 0..=AROUND {
                let (sin, cos) = (k as f32 / AROUND as f32 * std::f32::consts::TAU).sin_cos();
                let out = *s * cos + *up * sin;
                let grain = Vec3::new(*run, cos * r, sin * r);
                self.vertex(*p + out * r * *wide, out * *wide + t * *lean, grain, look);
            }
        }
        let n = AROUND + 1;
        for j in 0..rings.len() as u32 - 1 {
            for k in 0..AROUND {
                let a = first + j * n + k;
                self.quad(a, a + 1, a + n + 1, a + n);
            }
        }
    }

    /// Something turned on a lathe: `profile` is (radius, height) from its foot up, spun round z.
    /// A repeated point makes a hard edge.
    pub fn turned(&mut self, at: impl Into<At>, profile: &[Vec2], look: (Material, Vec3)) {
        // Finer the bigger it is, so a dish is as round as a post.
        let widest = profile.iter().map(|p| p.x).fold(0.0, f32::max);
        let around = ((26.0 * widest.sqrt()) as u32 * 2).clamp(20, 112);
        let at = at.into();
        for w in profile.windows(2) {
            let (a, b) = (w[0], w[1]);
            if a.distance(b) < 1e-6 {
                continue;
            }
            // Each stretch has its own normals unless it bends gently into the next.
            let flat = Vec2::new(b.y - a.y, a.x - b.x).normalize();
            let first = self.vertices.len() as u32;
            for p in [a, b] {
                let near = profile.windows(2).filter(|o| {
                    o[0].distance(o[1]) > 1e-6
                        && (o[0].distance(p) < 1e-6 || o[1].distance(p) < 1e-6)
                });
                let mut n = Vec2::ZERO;
                for o in near {
                    let other = Vec2::new(o[1].y - o[0].y, o[0].x - o[1].x).normalize();
                    if other.dot(flat) > 0.75 {
                        n += other;
                    }
                }
                let n = n.normalize_or(flat);
                for k in 0..=around {
                    let (sin, cos) = (k as f32 / around as f32 * std::f32::consts::TAU).sin_cos();
                    let q = Vec3::new(p.x * cos, p.x * sin, p.y);
                    let normal = Vec3::new(n.x * cos, n.x * sin, n.y);
                    // The grain runs up a post.
                    let grain = Vec3::new(q.z, q.x, q.y);
                    self.vertex(at.point(q), at.turn * normal, grain, look);
                }
            }
            for k in 0..around {
                let a = first + k;
                self.quad(a, a + 1, a + around + 2, a + around + 1);
            }
        }
    }

    /// A smooth unit sphere, fine enough to fill a screen: the glass marbles' skin.
    pub fn sphere(look: (Material, Vec3)) -> Mesh {
        const AROUND: u32 = 72;
        let mut m = Mesh::new();
        for j in 0..=AROUND / 2 {
            let (rise, flat) = (j as f32 / AROUND as f32 * std::f32::consts::TAU).sin_cos();
            for i in 0..=AROUND {
                let (sin, cos) = (i as f32 / AROUND as f32 * std::f32::consts::TAU).sin_cos();
                let p = Vec3::new(rise * cos, rise * sin, -flat);
                m.vertex(p, p, p, look);
            }
        }
        for j in 0..AROUND / 2 {
            for i in 0..AROUND {
                let a = j * (AROUND + 1) + i;
                m.quad(a, a + 1, a + AROUND + 2, a + AROUND + 1);
            }
        }
        m
    }

    /// A ball.
    pub fn ball(&mut self, at: Vec3, r: f32, look: (Material, Vec3)) {
        // As fine as `turned` goes round.
        let steps = ((26.0 * r.sqrt()) as u32).clamp(8, 16);
        let half: Vec<Vec2> = (0..=steps)
            .map(|i| {
                let a = (i as f32 / steps as f32 - 0.5) * std::f32::consts::PI;
                Vec2::new(a.cos().max(0.0) * r, a.sin() * r)
            })
            .collect();
        self.turned(at, &half, look);
    }

    /// A bar of `size` (across the bend, along the axle) with rounded edges, bent round the arc of
    /// radius `r` from angle `from` up to `to` in the piece's x-z plane: an arch, a ring, a rocker.
    pub fn band(
        &mut self,
        at: impl Into<At>,
        r: f32,
        (from, to): (f32, f32),
        size: Vec2,
        look: (Material, Vec3),
    ) {
        let at = at.into();
        let edge = (size.min_element() * 0.22).min(0.05);
        let outline = rounded_rect(size, edge);
        let steps = (((to - from).abs() / 0.11).ceil() as u32).max(2);
        let first = self.vertices.len() as u32;
        for i in 0..=steps {
            let a = from + (to - from) * i as f32 / steps as f32;
            let out = Vec3::new(a.cos(), 0.0, a.sin());
            for (p, n) in &outline {
                let q = out * (r + p.x) + Vec3::Y * p.y;
                let normal = out * n.x + Vec3::Y * n.y;
                let grain = Vec3::new(a * r, p.x, p.y);
                self.vertex(at.point(q), at.turn * normal, grain, look);
            }
        }
        let n = outline.len() as u32;
        for i in 0..steps {
            for k in 0..n {
                let (a, b) = (first + i * n + k, first + i * n + (k + 1) % n);
                self.quad(a, b, b + n, a + n);
            }
        }
        // The two flat ends.
        if (to - from).abs() < std::f32::consts::TAU - 0.01 {
            for (i, sign) in [(0, -1.0f32), (steps, 1.0)] {
                let a = from + (to - from) * i as f32 / steps as f32;
                let out = Vec3::new(a.cos(), 0.0, a.sin());
                let normal = Vec3::new(-a.sin(), 0.0, a.cos()) * sign;
                let middle = self.vertex(at.point(out * r), at.turn * normal, Vec3::ZERO, look);
                for (p, _) in &outline {
                    let q = out * (r + p.x) + Vec3::Y * p.y;
                    self.vertex(at.point(q), at.turn * normal, p.extend(0.0), look);
                }
                for k in 0..n {
                    let (a, b) = (middle + 1 + k, middle + 1 + (k + 1) % n);
                    self.indices.extend(if sign > 0.0 {
                        [middle, a, b]
                    } else {
                        [middle, b, a]
                    });
                }
            }
        }
    }

    /// A flat shape `outline` (counter-clockwise, star-shaped about its middle) made `thick` along
    /// z, its edges rounded by `r`.
    pub fn cut(
        &mut self,
        at: impl Into<At>,
        outline: &[Vec2],
        thick: f32,
        r: f32,
        look: (Material, Vec3),
    ) {
        let at = at.into();
        let n = outline.len();
        let half = thick / 2.0;
        let normal_at = |i: usize| {
            let (a, b, c) = (outline[(i + n - 1) % n], outline[i], outline[(i + 1) % n]);
            let one = (b - a).perp().normalize_or_zero();
            let two = (c - b).perp().normalize_or_zero();
            -(one + two).normalize_or(one)
        };
        const STEPS: usize = 3;
        let mut layers: Vec<(f32, f32, f32)> = Vec::new();
        for i in 0..=STEPS {
            let a = i as f32 / STEPS as f32 * std::f32::consts::FRAC_PI_2;
            layers.push((-half + r - r * a.cos(), r * (1.0 - a.sin()), -a.cos()));
        }
        for i in 0..=STEPS {
            let a = i as f32 / STEPS as f32 * std::f32::consts::FRAC_PI_2;
            layers.push((half - r + r * a.sin(), r * (1.0 - a.cos()), a.sin()));
        }
        let first = self.vertices.len() as u32;
        for &(z, inset, lean) in &layers {
            for (i, p) in outline.iter().enumerate() {
                let out = normal_at(i);
                let q = (*p - out * inset).extend(z);
                let flat = (1.0 - lean * lean).max(0.0).sqrt();
                self.vertex(at.point(q), at.turn * (out * flat).extend(lean), q, look);
            }
        }
        let count = n as u32;
        for j in 0..layers.len() as u32 - 1 {
            for k in 0..count {
                let (a, b) = (first + j * count + k, first + j * count + (k + 1) % count);
                self.quad(a, b, b + count, a + count);
            }
        }
        for (z, side) in [(-half, -1.0f32), (half, 1.0)] {
            let normal = Vec3::Z * side;
            let middle = self.vertex(at.point(Vec3::Z * z), at.turn * normal, Vec3::ZERO, look);
            for (i, p) in outline.iter().enumerate() {
                let q = (*p - normal_at(i) * r).extend(z);
                self.vertex(at.point(q), at.turn * normal, q, look);
            }
            for k in 0..count {
                let (a, b) = (middle + 1 + k, middle + 1 + (k + 1) % count);
                self.indices.extend(if side > 0.0 {
                    [middle, a, b]
                } else {
                    [middle, b, a]
                });
            }
        }
    }

    /// A gear of radius `r` with `teeth` teeth.
    pub fn gear(
        &mut self,
        at: impl Into<At>,
        r: f32,
        teeth: u32,
        thick: f32,
        look: (Material, Vec3),
    ) {
        let mut outline = Vec::new();
        let step = std::f32::consts::TAU / teeth as f32;
        for i in 0..teeth {
            let a = i as f32 * step;
            for (share, far) in [(-0.30, 0.78), (-0.17, 1.0), (0.17, 1.0), (0.30, 0.78)] {
                outline.push(Vec2::from_angle(a + share * step) * r * far);
            }
        }
        self.cut(at, &outline, thick, 0.04, look);
    }
}

/// A rectangle's outline with rounded corners, counter-clockwise, with its normals.
fn rounded_rect(size: Vec2, r: f32) -> Vec<(Vec2, Vec2)> {
    let core = size / 2.0 - Vec2::splat(r);
    let mut out = Vec::new();
    for (corner, from) in [
        (Vec2::new(1.0, 1.0), 0.0f32),
        (Vec2::new(-1.0, 1.0), 1.0),
        (Vec2::new(-1.0, -1.0), 2.0),
        (Vec2::new(1.0, -1.0), 3.0),
    ] {
        for i in 0..=3 {
            let n = Vec2::from_angle((from + i as f32 / 3.0) * std::f32::consts::FRAC_PI_2);
            out.push((corner * core + n * r, n));
        }
    }
    out
}

/// `points` with every corner replaced by an arc that starts `bend` before it.
fn rounded_path(points: &[Vec3], bend: f32) -> Vec<Vec3> {
    let mut out: Vec<Vec3> = Vec::new();
    for (i, &p) in points.iter().enumerate() {
        if i == 0 || i + 1 == points.len() || bend <= 0.0 {
            out.push(p);
            continue;
        }
        let (a, b) = (points[i - 1], points[i + 1]);
        let from = p + (a - p).clamp_length_max(bend.min(p.distance(a) / 2.0));
        let to = p + (b - p).clamp_length_max(bend.min(p.distance(b) / 2.0));
        for k in 0..=5 {
            let t = k as f32 / 5.0;
            out.push(from.lerp(p, t).lerp(p.lerp(to, t), t));
        }
    }
    out.dedup_by(|a, b| a.distance(*b) < 1e-4);
    out
}

/// The turn that takes x along `along` and keeps y level.
pub fn frame(along: Vec3) -> Quat {
    let x = along.normalize_or(Vec3::X);
    let y = Vec3::Z.cross(x).normalize_or(Vec3::Y);
    Quat::from_mat3(&Mat3::from_cols(x, y, x.cross(y)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every triangle faces the way its normals point, and nothing is a stray number.
    fn sound(m: &Mesh) {
        assert!(!m.indices.is_empty());
        let mut wrong = 0;
        for t in m.indices.chunks(3) {
            let v = [0, 1, 2].map(|k| m.vertices[t[k] as usize]);
            let [a, b, c] = v.map(|v| Vec3::from(v.pos));
            assert!(a.is_finite() && b.is_finite() && c.is_finite());
            let face = (b - a).cross(c - a);
            let n: Vec3 = v.iter().map(|v| Vec3::from(v.normal)).sum();
            if face.length() > 1e-7 && face.normalize().dot(n.normalize_or_zero()) < 0.0 {
                wrong += 1;
            }
        }
        assert_eq!(wrong, 0, "of {}", m.indices.len() / 3);
    }

    #[test]
    fn pieces_face_outward() {
        let look = (Material::Wood, Vec3::ONE);
        type Build = fn(&mut Mesh, (Material, Vec3));
        let all: [(&str, Build); 6] = [
            ("box", |m, l| {
                m.rounded_box(Vec3::ZERO, Vec3::new(3.0, 2.0, 0.4), 0.06, l)
            }),
            ("tube", |m, l| {
                m.tube(
                    &[Vec3::ZERO, Vec3::X * 2.0, Vec3::new(2.0, 2.0, 0.5)],
                    0.06,
                    0.3,
                    l,
                )
            }),
            ("ball", |m, l| m.ball(Vec3::ZERO, 0.5, l)),
            ("band", |m, l| {
                m.band(Vec3::ZERO, 1.3, (0.0, 3.1), Vec2::new(0.3, 0.6), l)
            }),
            ("gear", |m, l| m.gear(Vec3::ZERO, 1.0, 8, 0.3, l)),
            ("post", |m, l| {
                m.turned(
                    Vec3::ZERO,
                    &[
                        Vec2::new(0.0, 0.0),
                        Vec2::new(0.3, 0.0),
                        Vec2::new(0.3, 1.0),
                        Vec2::new(0.0, 1.0),
                    ],
                    l,
                )
            }),
        ];
        for (name, build) in all {
            let mut m = Mesh::new();
            build(&mut m, look);
            eprintln!("{name}: {} triangles", m.indices.len() / 3);
            sound(&m);
        }
    }
}
