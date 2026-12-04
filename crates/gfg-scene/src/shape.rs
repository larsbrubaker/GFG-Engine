//! The built-in shapes a scene is made of, each one unit across and centred on its origin, so an
//! instance's matrix places and sizes it: a `Box`, a `Cylinder` along z, a `Dome` (a half
//! sphere standing on z = 0 with its round top up, closed underneath), a `Sphere`, and a
//! `HexPrism` (a hexagonal prism along z with a flat face toward +x). Proxy art is made of
//! these; a game's final models come later through the same instances.
//!
//! A mesh's normals are its shading normals: split at hard edges (a box's corner is three
//! vertices, one per face), smooth on round surfaces. The outline pass wants one direction per
//! corner instead, so its hull does not tear open at a hard edge: `Mesh::outline_normals`
//! averages the faces meeting at each position (`mesh_prep::outline_normals`).

/// A built-in shape.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Shape {
    /// x, y and z from -0.5 to 0.5.
    Box,
    /// Radius 0.5 about the z axis, z from -0.5 to 0.5, capped.
    Cylinder,
    /// Radius 0.5, z from 0 to 0.5, flat underneath.
    Dome,
    /// Radius 0.5, centred.
    Sphere,
    /// A hexagonal prism, z from -0.5 to 0.5, its corners at radius 0.5 at ±30°, ±90° and
    /// ±150° from +x (so a flat face points along +x, √3/4 out), each face flat-shaded.
    HexPrism,
}

impl Shape {
    /// Every shape, in the order the renderer keeps them.
    pub const ALL: [Shape; 5] = [
        Shape::Box,
        Shape::Cylinder,
        Shape::Dome,
        Shape::Sphere,
        Shape::HexPrism,
    ];

    /// Its place in `ALL`.
    pub fn index(self) -> usize {
        match self {
            Shape::Box => 0,
            Shape::Cylinder => 1,
            Shape::Dome => 2,
            Shape::Sphere => 3,
            Shape::HexPrism => 4,
        }
    }

    /// Its triangles.
    pub fn mesh(self) -> Mesh {
        match self {
            Shape::Box => box_mesh(),
            Shape::Cylinder => cylinder_mesh(SIDES),
            Shape::Dome => dome_mesh(SIDES, 6),
            Shape::Sphere => sphere_mesh(SIDES, 12),
            Shape::HexPrism => prism_mesh(6, std::f32::consts::FRAC_PI_6),
        }
    }
}

/// Sides around a round shape: enough to read as round at a phone's size.
const SIDES: u32 = 20;

/// Triangles: each vertex a position and an outward normal; three indices a triangle,
/// counter-clockwise seen from outside.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mesh {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub indices: Vec<u16>,
}

impl Mesh {
    fn vertex(&mut self, p: [f32; 3], n: [f32; 3]) -> u16 {
        self.positions.push(p);
        self.normals.push(n);
        (self.positions.len() - 1) as u16
    }

    fn quad(&mut self, a: u16, b: u16, c: u16, d: u16) {
        self.indices.extend_from_slice(&[a, b, c, a, c, d]);
    }

    /// Positions and normals interleaved, as the vertex buffer holds them.
    pub fn interleaved(&self) -> Vec<f32> {
        self.positions
            .iter()
            .zip(&self.normals)
            .flat_map(|(p, n)| [p[0], p[1], p[2], n[0], n[1], n[2]])
            .collect()
    }

    /// One direction per corner for the outline pass: the faces meeting at each position,
    /// averaged (see the module header).
    pub fn outline_normals(&self) -> Vec<[f32; 3]> {
        crate::mesh_prep::outline_normals(&self.positions, &self.normals)
    }
}

fn box_mesh() -> Mesh {
    let mut m = Mesh::default();
    // Each face: its normal and two axes in it, (u, v) with u x v = n.
    let faces: [([f32; 3], [f32; 3], [f32; 3]); 6] = [
        ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]),
        ([-1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0]),
        ([0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]),
        ([0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
        ([0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
        ([0.0, 0.0, -1.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0]),
    ];
    for (n, u, v) in faces {
        let corner = |su: f32, sv: f32| {
            [
                0.5 * n[0] + 0.5 * su * u[0] + 0.5 * sv * v[0],
                0.5 * n[1] + 0.5 * su * u[1] + 0.5 * sv * v[1],
                0.5 * n[2] + 0.5 * su * u[2] + 0.5 * sv * v[2],
            ]
        };
        let a = m.vertex(corner(-1.0, -1.0), n);
        let b = m.vertex(corner(1.0, -1.0), n);
        let c = m.vertex(corner(1.0, 1.0), n);
        let d = m.vertex(corner(-1.0, 1.0), n);
        m.quad(a, b, c, d);
    }
    m
}

/// The cosine and sine of `sides + 1` angles once around from `start` (the last repeats the
/// first, closing the ring).
fn ring_from(sides: u32, start: f32) -> impl Iterator<Item = (f32, f32)> {
    (0..=sides).map(move |i| {
        let a = start + i as f32 / sides as f32 * std::f32::consts::TAU;
        (a.cos(), a.sin())
    })
}

fn ring(sides: u32) -> impl Iterator<Item = (f32, f32)> {
    ring_from(sides, 0.0)
}

fn cap(m: &mut Mesh, sides: u32, start: f32, z: f32, up: bool) {
    let n = [0.0, 0.0, if up { 1.0 } else { -1.0 }];
    let centre = m.vertex([0.0, 0.0, z], n);
    let rim: Vec<u16> = ring_from(sides, start)
        .map(|(c, s)| m.vertex([0.5 * c, 0.5 * s, z], n))
        .collect();
    for w in rim.windows(2) {
        if up {
            m.indices.extend_from_slice(&[centre, w[0], w[1]]);
        } else {
            m.indices.extend_from_slice(&[centre, w[1], w[0]]);
        }
    }
}

fn cylinder_mesh(sides: u32) -> Mesh {
    let mut m = Mesh::default();
    let mut lower = Vec::new();
    let mut upper = Vec::new();
    for (c, s) in ring(sides) {
        lower.push(m.vertex([0.5 * c, 0.5 * s, -0.5], [c, s, 0.0]));
        upper.push(m.vertex([0.5 * c, 0.5 * s, 0.5], [c, s, 0.0]));
    }
    for i in 0..sides as usize {
        m.quad(lower[i], lower[i + 1], upper[i + 1], upper[i]);
    }
    cap(&mut m, sides, 0.0, 0.5, true);
    cap(&mut m, sides, 0.0, -0.5, false);
    m
}

/// A prism of `sides` flat faces, its corners at radius 0.5 from angle `start`: each face its
/// own four vertices with the face's normal, so it shades flat.
fn prism_mesh(sides: u32, start: f32) -> Mesh {
    let mut m = Mesh::default();
    let corners: Vec<(f32, f32)> = ring_from(sides, start).collect();
    for w in corners.windows(2) {
        let ((c0, s0), (c1, s1)) = (w[0], w[1]);
        // The face's outward normal points at the middle of its edge.
        let mid = glam::Vec2::new(c0 + c1, s0 + s1).normalize_or_zero();
        let n = [mid.x, mid.y, 0.0];
        let a = m.vertex([0.5 * c0, 0.5 * s0, -0.5], n);
        let b = m.vertex([0.5 * c1, 0.5 * s1, -0.5], n);
        let c = m.vertex([0.5 * c1, 0.5 * s1, 0.5], n);
        let d = m.vertex([0.5 * c0, 0.5 * s0, 0.5], n);
        m.quad(a, b, c, d);
    }
    cap(&mut m, sides, start, 0.5, true);
    cap(&mut m, sides, start, -0.5, false);
    m
}

/// A sphere of radius 0.5: `rings` bands from pole to pole, each pole a single point so no
/// sliver triangles meet there.
fn sphere_mesh(sides: u32, rings: u32) -> Mesh {
    let mut m = Mesh::default();
    let south = m.vertex([0.0, 0.0, -0.5], [0.0, 0.0, -1.0]);
    let mut rows: Vec<Vec<u16>> = Vec::new();
    for r in 1..rings {
        let up = (r as f32 / rings as f32 - 0.5) * std::f32::consts::PI;
        let (z, w) = (up.sin(), up.cos());
        rows.push(
            ring(sides)
                .map(|(c, s)| {
                    let n = [c * w, s * w, z];
                    m.vertex([0.5 * n[0], 0.5 * n[1], 0.5 * n[2]], n)
                })
                .collect(),
        );
    }
    let north = m.vertex([0.0, 0.0, 0.5], [0.0, 0.0, 1.0]);
    if let Some(bottom) = rows.first() {
        for w in bottom.windows(2) {
            m.indices.extend_from_slice(&[south, w[1], w[0]]);
        }
    }
    for r in 0..rows.len() - 1 {
        for i in 0..sides as usize {
            m.quad(
                rows[r][i],
                rows[r][i + 1],
                rows[r + 1][i + 1],
                rows[r + 1][i],
            );
        }
    }
    if let Some(top) = rows.last() {
        for w in top.windows(2) {
            m.indices.extend_from_slice(&[w[0], w[1], north]);
        }
    }
    m
}

fn dome_mesh(sides: u32, rings: u32) -> Mesh {
    let mut m = Mesh::default();
    // Rings from the rim (r = 0) up to one below the top; the top is a single apex point, so no
    // sliver triangles meet there.
    let mut rows: Vec<Vec<u16>> = Vec::new();
    for r in 0..rings {
        let up = r as f32 / rings as f32 * std::f32::consts::FRAC_PI_2;
        let (z, w) = (up.sin(), up.cos());
        rows.push(
            ring(sides)
                .map(|(c, s)| {
                    let n = [c * w, s * w, z];
                    m.vertex([0.5 * n[0], 0.5 * n[1], 0.5 * n[2]], n)
                })
                .collect(),
        );
    }
    for r in 0..rows.len() - 1 {
        for i in 0..sides as usize {
            m.quad(
                rows[r][i],
                rows[r][i + 1],
                rows[r + 1][i + 1],
                rows[r + 1][i],
            );
        }
    }
    let apex = m.vertex([0.0, 0.0, 0.5], [0.0, 0.0, 1.0]);
    if let Some(top) = rows.last() {
        for w in top.windows(2) {
            m.indices.extend_from_slice(&[w[0], w[1], apex]);
        }
    }
    cap(&mut m, sides, 0.0, 0.0, false);
    m
}
