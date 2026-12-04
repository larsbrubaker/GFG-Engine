// The shape checks `reduce.rs` runs on a mesh before and after reducing it: welding corners at
// exactly equal positions into one vertex, and counting the edges that make a surface open or
// non-manifold and the separate shells it falls into.
//
// Welding is exact (equal bits, with -0.0 taken as 0.0): a generated model's `.glb` splits a
// vertex wherever its UVs or normals change, and those copies sit at the very same position, so
// nothing nearer is joined and no fine detail is merged away. Vertices keep the order in which
// the triangles first reach them, so the same input always welds to the same numbering; the hash
// map only answers "seen before?" and its order never reaches the result.
//
// An edge is the unordered pair of its ends. On a closed, manifold surface every edge borders
// exactly two triangles: one bordering a single triangle is open (a hole's rim), one bordering
// three or more is non-manifold. Each triangle's corners run counter-clockwise seen from
// outside, so the two triangles sharing an edge run along it in opposite directions; an edge
// both run the same way is miswound, one of them turned over against the other (a reducer that
// flipped a face leaves this, and a mesh still closed and manifold can hide it). A shell is a
// set of triangles joined through shared vertices.

use std::collections::HashMap;

/// A mesh whose corners are shared: positions, and three vertex indices per triangle.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Welded {
    pub positions: Vec<[f32; 3]>,
    pub triangles: Vec<[u32; 3]>,
    /// Triangles dropped because welding left two of their corners on one vertex: they had no
    /// area, and an edge from a vertex to itself is no edge.
    pub degenerate: usize,
}

/// How a mesh's edges and triangles hang together.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Shape {
    /// Edges bordering exactly one triangle.
    pub open_edges: usize,
    /// Edges bordering three or more triangles.
    pub non_manifold_edges: usize,
    /// Edges bordering two triangles that both run along it the same way.
    pub miswound_edges: usize,
    /// Separate pieces: sets of triangles joined through shared vertices.
    pub shells: usize,
}

impl Shape {
    /// True when every edge borders exactly two triangles that run along it opposite ways.
    pub fn is_closed_manifold(&self) -> bool {
        self.open_edges == 0 && self.non_manifold_edges == 0 && self.miswound_edges == 0
    }
}

/// The bits a position is welded by: -0.0 and 0.0 are one place.
fn weld_key(p: [f32; 3]) -> [u32; 3] {
    p.map(|v| if v == 0.0 { 0 } else { v.to_bits() })
}

/// Joins the corners of `positions` (indexed three to a triangle by `indices`) that lie at
/// exactly the same place.
pub fn weld(positions: &[[f32; 3]], indices: &[u32]) -> Welded {
    let mut index_of: HashMap<[u32; 3], u32> = HashMap::new();
    let mut welded = Welded::default();
    let mut corner = |i: u32, welded: &mut Welded| -> u32 {
        let p = positions[i as usize];
        *index_of.entry(weld_key(p)).or_insert_with(|| {
            welded.positions.push(p);
            (welded.positions.len() - 1) as u32
        })
    };
    for tri in indices.as_chunks::<3>().0 {
        let [a, b, c] = tri.map(|i| corner(i, &mut welded));
        if a == b || b == c || c == a {
            welded.degenerate += 1;
        } else {
            welded.triangles.push([a, b, c]);
        }
    }
    welded
}

/// Counts `triangles`' open and non-manifold edges and their shells; `vertices` is how many
/// vertices they index.
pub fn shape(triangles: &[[u32; 3]], vertices: usize) -> Shape {
    // Each edge as its lower and higher end, and whether the triangle runs it from low to high.
    let mut edges: Vec<(u32, u32, bool)> = triangles
        .iter()
        .flat_map(|&[a, b, c]| [(a, b), (b, c), (c, a)])
        .map(|(a, b)| (a.min(b), a.max(b), a < b))
        .collect();
    edges.sort_unstable();
    let mut shape = Shape::default();
    let mut at = 0;
    while at < edges.len() {
        let (low, high, _) = edges[at];
        let run = edges[at..]
            .iter()
            .take_while(|&&(l, h, _)| (l, h) == (low, high))
            .count();
        match run {
            1 => shape.open_edges += 1,
            2 if edges[at].2 == edges[at + 1].2 => shape.miswound_edges += 1,
            2 => {}
            _ => shape.non_manifold_edges += 1,
        }
        at += run;
    }
    shape.shells = shells(triangles, vertices);
    shape
}

/// The number of separate pieces `triangles` make, joined through shared vertices.
fn shells(triangles: &[[u32; 3]], vertices: usize) -> usize {
    let mut parent: Vec<u32> = (0..vertices as u32).collect();
    fn root(parent: &mut [u32], mut v: u32) -> u32 {
        while parent[v as usize] != v {
            let up = parent[parent[v as usize] as usize];
            parent[v as usize] = up;
            v = up;
        }
        v
    }
    for &[a, b, c] in triangles {
        for (x, y) in [(a, b), (a, c)] {
            let (rx, ry) = (root(&mut parent, x), root(&mut parent, y));
            if rx != ry {
                parent[rx.max(ry) as usize] = rx.min(ry);
            }
        }
    }
    let mut used = vec![false; vertices];
    for tri in triangles {
        for &v in tri {
            used[v as usize] = true;
        }
    }
    (0..vertices as u32)
        .filter(|&v| used[v as usize] && root(&mut parent, v) == v)
        .count()
}
