//! Cutting a walkable region (from `nav_region`) into triangles: a constrained Delaunay
//! triangulation whose edges include every edge of the region's outlines, keeping only the
//! triangles inside the region. `nav_mesh` merges the triangles into convex polygons.
//!
//! The triangulation is the `spade` crate's. Its geometric tests are exact (adaptive-precision
//! orientation and in-circle tests on `f64`), and every whole-number coordinate this crate uses
//! is exactly an `f64`, so the triangles depend on the points alone, never on
//! rounding. To make the result canonical, the points go in sorted by position and the outline
//! edges sorted by their end points: the same region, whatever order its outlines were listed
//! in, gives the same triangles in the same order.
//!
//! Which triangles are inside is decided by winding number: inside where it is above zero, as
//! clipper2-rust winds its output (outer loops count one, holes minus one). Each outline edge (split where a point of the triangulation lies on it) adds one
//! to the winding number crossing it from right to left, counted as often as outlines run along
//! it, so a hole sharing part of an edge with the outer loop, or a spike walked out and back,
//! cancels as it should, and a sliver where a hole's edge strays a fraction of a unit past the
//! outer loop's (a crossing `nav_repair` bent) counts minus one and stays outside. A flood over the triangles from the edge of the triangulation, where
//! the number is zero, labels every triangle exactly, with no point tests. An edge counts as
//! outline where no walkable triangle lies beyond it.

use std::collections::{BTreeMap, VecDeque};

use spade::{ConstrainedDelaunayTriangulation, Point2, Triangulation};

use crate::point::{Point, Polygon};

/// The largest coordinate, either way, the mesh takes (over two million metres): every whole
/// number below it is an exact `f64` for the triangulation, and every product the search and the
/// nearest-point tests take of such coordinates fits in 128 bits.
pub const LARGEST_COORDINATE: i64 = 1 << 31;

/// Why a region could not be triangulated.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TriangulateError {
    /// A point lies further from the origin than [`LARGEST_COORDINATE`].
    CoordinateTooLarge(Point),
    /// Two outline edges cross: the region was not one clipper2-rust put into simple form.
    OutlinesCross(Point, Point),
    /// The triangulation refused a point (it reports why).
    Insertion(String),
}

impl std::fmt::Display for TriangulateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TriangulateError::CoordinateTooLarge(p) => {
                write!(
                    f,
                    "point ({}, {}) is too far from the origin to triangulate",
                    p.x, p.y
                )
            }
            TriangulateError::OutlinesCross(a, b) => write!(
                f,
                "the outline edge ({}, {}) to ({}, {}) crosses another outline edge",
                a.x, a.y, b.x, b.y
            ),
            TriangulateError::Insertion(why) => {
                write!(f, "a point could not be triangulated: {why}")
            }
        }
    }
}

impl std::error::Error for TriangulateError {}

/// The triangles inside a region.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Triangles {
    /// Every corner of the region's outlines once, sorted by position.
    pub points: Vec<Point>,
    /// Each triangle's three corners (indices into `points`), counter-clockwise.
    pub triangles: Vec<[usize; 3]>,
    /// For each triangle, whether its edge from corner `i` to corner `i + 1` lies on an outline.
    pub on_outline: Vec<[bool; 3]>,
}

fn sorted_points(region: &[Polygon]) -> Result<Vec<Point>, TriangulateError> {
    let mut points: Vec<Point> = region.iter().flatten().copied().collect();
    if let Some(far) = points
        .iter()
        .find(|p| p.x.abs() >= LARGEST_COORDINATE || p.y.abs() >= LARGEST_COORDINATE)
    {
        return Err(TriangulateError::CoordinateTooLarge(*far));
    }
    points.sort();
    points.dedup();
    Ok(points)
}

/// Every outline edge once, as a pair of indices into `points` with the smaller first, sorted.
fn index_of(points: &[Point], point: &Point) -> usize {
    points.binary_search(point).unwrap_or_default()
}

fn sorted_edges(region: &[Polygon], points: &[Point]) -> Vec<(usize, usize)> {
    let index = |p: &Point| index_of(points, p);
    let mut edges = Vec::new();
    for polygon in region {
        for i in 0..polygon.len() {
            let (a, b) = (index(&polygon[i]), index(&polygon[(i + 1) % polygon.len()]));
            if a != b {
                edges.push((a.min(b), a.max(b)));
            }
        }
    }
    edges.sort();
    edges.dedup();
    edges
}

/// The triangles inside `region`, whose outer loops and holes must not cross one another (what
/// `nav_region::walkable_region` returns). An empty region gives no triangles.
pub fn triangulate_region(region: &[Polygon]) -> Result<Triangles, TriangulateError> {
    let points = sorted_points(region)?;
    if points.len() < 3 {
        return Ok(Triangles::default());
    }
    let edges = sorted_edges(region, &points);

    let mut cdt: ConstrainedDelaunayTriangulation<Point2<f64>> =
        ConstrainedDelaunayTriangulation::new();
    let mut handles = Vec::with_capacity(points.len());
    for point in &points {
        let handle = cdt
            .insert(Point2::new(point.x as f64, point.y as f64))
            .map_err(|error| TriangulateError::Insertion(format!("{error:?}")))?;
        handles.push(handle);
    }
    // The triangulation's own numbering of the points, back to the sorted order.
    let mut point_of_vertex = vec![usize::MAX; cdt.num_vertices()];
    for (index, handle) in handles.iter().enumerate() {
        point_of_vertex[handle.index()] = index;
    }
    for &(a, b) in &edges {
        if cdt.exists_constraint(handles[a], handles[b]) {
            continue;
        }
        if cdt.try_add_constraint(handles[a], handles[b]).is_empty() {
            return Err(TriangulateError::OutlinesCross(points[a], points[b]));
        }
    }

    // How the winding number changes across each piece of outline: an outline edge, split
    // where the triangulation put a point on it, adds one crossing it from its right to its
    // left. Edges two outlines share, or one walks both ways, sum their counts.
    let mut jump: BTreeMap<(usize, usize), i64> = BTreeMap::new();
    for polygon in region {
        for i in 0..polygon.len() {
            let (a, b) = (
                index_of(&points, &polygon[i]),
                index_of(&points, &polygon[(i + 1) % polygon.len()]),
            );
            if a == b {
                continue;
            }
            let direction = points[b] - points[a];
            let mut at = a;
            while at != b {
                let next = cdt
                    .vertex(handles[at])
                    .out_edges()
                    .map(|edge| point_of_vertex[edge.to().fix().index()])
                    .find(|&v| {
                        let step = points[v] - points[at];
                        let (dx, dy) = (direction.x as i128, direction.y as i128);
                        let (sx, sy) = (step.x as i128, step.y as i128);
                        dx * sy - dy * sx == 0 && dx * sx + dy * sy > 0
                    })
                    .ok_or(TriangulateError::OutlinesCross(points[a], points[b]))?;
                *jump.entry((at, next)).or_default() += 1;
                *jump.entry((next, at)).or_default() -= 1;
                at = next;
            }
        }
    }

    // Every triangle the triangulation made, in its own order, which the sorted input fixes.
    let faces: Vec<_> = cdt.inner_faces().collect();
    let mut triangle_of_face = vec![usize::MAX; cdt.num_all_faces()];
    for (index, face) in faces.iter().enumerate() {
        triangle_of_face[face.fix().index()] = index;
    }
    let mut corners = Vec::with_capacity(faces.len());
    // Across each edge: the neighbouring triangle, or None at the edge of the triangulation.
    let mut across: Vec<[Option<usize>; 3]> = Vec::with_capacity(faces.len());
    for face in &faces {
        let mut triangle = [0usize; 3];
        let mut neighbours = [None; 3];
        for (i, edge) in face.adjacent_edges().iter().enumerate() {
            triangle[i] = point_of_vertex[edge.from().fix().index()];
            neighbours[i] = edge
                .rev()
                .face()
                .as_inner()
                .map(|inner| triangle_of_face[inner.fix().index()]);
        }
        corners.push(triangle);
        across.push(neighbours);
    }
    let jump_across = |triangle: usize, i: usize| {
        let (u, v) = (corners[triangle][i], corners[triangle][(i + 1) % 3]);
        jump.get(&(u, v)).copied().unwrap_or(0)
    };

    // Winding flood: outside the triangulation the winding number is zero; a triangle's is its
    // neighbour's plus the jump over the edge between them (the triangle lies on the edge's left).
    let mut winding: Vec<Option<i64>> = vec![None; corners.len()];
    let mut queue = VecDeque::new();
    for (index, neighbours) in across.iter().enumerate() {
        if let Some(edge) = neighbours.iter().position(Option::is_none) {
            winding[index] = Some(jump_across(index, edge));
            queue.push_back(index);
        }
    }
    while let Some(index) = queue.pop_front() {
        let here = winding[index].unwrap_or(0);
        for (edge, beyond) in across[index].iter().enumerate() {
            if let Some(next) = *beyond {
                if winding[next].is_none() {
                    // Seen from `next` the edge runs the other way, so its jump is the negative.
                    winding[next] = Some(here - jump_across(index, edge));
                    queue.push_back(next);
                }
            }
        }
    }
    let inside: Vec<bool> = winding.iter().map(|w| w.is_some_and(|w| w > 0)).collect();

    let mut result = Triangles {
        points,
        ..Triangles::default()
    };
    for index in 0..corners.len() {
        if inside[index] {
            result.triangles.push(corners[index]);
            // An edge is outline where nothing walkable lies beyond it.
            result.on_outline.push(std::array::from_fn(|i| {
                !across[index][i].is_some_and(|n| inside[n])
            }));
        }
    }
    Ok(result)
}
