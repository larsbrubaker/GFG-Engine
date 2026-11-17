//! Sheets: walk surfaces that may lie over one another in plan (a bridge over a path, the turns
//! of a spiral ramp), all in one [`NavMesh`]. Every polygon carries its sheet, and a corner is
//! identified by its sheet and its plan point, so two polygons on different sheets never share a
//! corner or an edge by lying over each other. They meet only along a [`Seam`] stated by the
//! caller: a plan segment and the two sheets it joins, the way a ramp's lip meets the ground.
//!
//! Seams are given as plan segments with their two sheets, not as pairs of polygons, because a
//! polygon's number is only known once the mesh is put in its canonical form, and because what
//! states a seam (a sheet's lip, baked with its asset) knows where it lies and what it joins, not
//! how either side was cut into polygons. A seam must be a whole edge of the outline on each of
//! its two sheets, running opposite ways in plan as two neighbours' shared edge does; each side
//! is then told the other is its neighbour across it. The seams' order changes nothing: each
//! joins one edge pair, and an edge already joined is refused.
//!
//! [`NavMesh::from_sheets_along`] takes seams as segments the two sides were cut along on their own:
//! their edges there are split at each other's corners and joined (`seams`).
//!
//! Everything a one-plan mesh does carries over unchanged: on one sheet the corners, polygons,
//! neighbours and regions are exactly those `from_convex_polygons` gives. A region (a part no
//! route leaves) runs across seams.

use std::collections::BTreeMap;

use super::seams::{split_along, SeamJoin};
use super::{cross, lowest_first, number_regions, NavMesh, NavPolygon};
use crate::nav_triangulate::LARGEST_COORDINATE;
use crate::point::{Point, Polygon};

/// Which walk surface a polygon lies on. Sheet 0 is the ground, and a mesh of one plan has
/// every polygon on it.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Default)]
pub struct Sheet(pub u32);

impl Sheet {
    /// The ground: the sheet of every polygon of a mesh built from one plan.
    pub const GROUND: Sheet = Sheet(0);
}

/// Where two sheets meet: the plan segment between `ends`, an outline edge on each of `sheets`.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct Seam {
    pub ends: [Point; 2],
    pub sheets: [Sheet; 2],
}

/// Why polygons and seams given to [`NavMesh::from_sheets`] make no mesh.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MeshInputError {
    /// The polygon at this place in the input is not convex and counter-clockwise with at least
    /// three corners and some area.
    NotConvex(usize),
    /// The polygon at this place in the input reaches further out than
    /// [`LARGEST_COORDINATE`].
    OutOfRange(usize),
    /// The seam is not an unjoined outline edge on each of its two (different) sheets, running
    /// opposite ways in plan.
    UnmatchedSeam(Seam),
}

impl std::fmt::Display for MeshInputError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MeshInputError::NotConvex(i) => write!(
                f,
                "polygon {i} is not convex and counter-clockwise with some area"
            ),
            MeshInputError::OutOfRange(i) => {
                write!(f, "polygon {i} reaches further out than any mesh may")
            }
            MeshInputError::UnmatchedSeam(seam) => write!(
                f,
                "the seam from ({}, {}) to ({}, {}) between sheets {} and {} is not an unjoined \
                 outline edge of both",
                seam.ends[0].x,
                seam.ends[0].y,
                seam.ends[1].x,
                seam.ends[1].y,
                seam.sheets[0].0,
                seam.sheets[1].0
            ),
        }
    }
}

impl std::error::Error for MeshInputError {}

/// Whether `polygon` is convex and counter-clockwise, with at least three corners, all distinct,
/// and some area: every corner lies left of every edge or on its line. Turning left at every
/// corner is not enough: a star (a pentagon's corners taken every second one) does, winding
/// twice. Nor is that with a positive area: a square listed round twice has both, and would put
/// each of its edges in the mesh twice; no corner repeating rules it out.
fn convex(polygon: &Polygon) -> bool {
    let n = polygon.len();
    let mut distinct = polygon.clone();
    distinct.sort();
    distinct.dedup();
    if n < 3 || distinct.len() != n {
        return false;
    }
    let turns_left = (0..n).all(|i| {
        let (a, b) = (polygon[i], polygon[(i + 1) % n]);
        polygon.iter().all(|&c| cross(a, b, c) >= 0)
    });
    let area: i128 = (0..n)
        .map(|i| cross(polygon[0], polygon[i], polygon[(i + 1) % n]))
        .sum();
    turns_left && area > 0
}

impl NavMesh {
    /// The mesh of convex polygons, each counter-clockwise and on its sheet, polygons on one
    /// sheet sharing whole edges where they meet, and sheets joined along `seams` (see the
    /// header). The same polygons and seams in any order give the same mesh.
    pub fn from_sheets(
        polygons: Vec<(Sheet, Polygon)>,
        seams: &[Seam],
    ) -> Result<NavMesh, MeshInputError> {
        for (index, (_, polygon)) in polygons.iter().enumerate() {
            if polygon.iter().any(|p| {
                [p.x, p.y]
                    .iter()
                    .any(|v| v.unsigned_abs() >= LARGEST_COORDINATE as u64)
            }) {
                return Err(MeshInputError::OutOfRange(index));
            }
            if !convex(polygon) {
                return Err(MeshInputError::NotConvex(index));
            }
        }
        assemble(polygons, seams)
    }

    /// The mesh of convex polygons, each counter-clockwise and on its sheet, polygons on one sheet
    /// sharing whole edges where they meet, and sheets joined wherever each sheet's outline runs
    /// along a seam's segment, the two sides' edges split at each other's corners there
    /// (`seams`): what each seam joined, in the order of `seams`. Refused only for a polygon
    /// [`NavMesh::from_sheets`] refuses or a seam joining a sheet to itself. The same polygons
    /// and seams in any order give the same mesh.
    pub fn from_sheets_along(
        polygons: Vec<(Sheet, Polygon)>,
        seams: &[Seam],
    ) -> Result<(NavMesh, Vec<SeamJoin>), MeshInputError> {
        for (index, (_, polygon)) in polygons.iter().enumerate() {
            if polygon.iter().any(|p| {
                [p.x, p.y]
                    .iter()
                    .any(|v| v.unsigned_abs() >= LARGEST_COORDINATE as u64)
            }) {
                return Err(MeshInputError::OutOfRange(index));
            }
            if !convex(polygon) {
                return Err(MeshInputError::NotConvex(index));
            }
        }
        if let Some(seam) = seams.iter().find(|s| s.sheets[0] == s.sheets[1]) {
            return Err(MeshInputError::UnmatchedSeam(*seam));
        }
        let (polygons, exact, joins) = split_along(polygons, seams);
        Ok((assemble(polygons, &exact)?, joins))
    }
}

/// The canonical mesh of `polygons` joined across `seams`: corners numbered in order of sheet
/// then point, each polygon put to start at its lowest corner, the list sorted, each polygon told
/// its neighbours (on its own sheet by shared edges, across sheets by the seams) and its region.
pub(super) fn assemble(
    polygons: Vec<(Sheet, Polygon)>,
    seams: &[Seam],
) -> Result<NavMesh, MeshInputError> {
    let mut keys: Vec<(Sheet, Point)> = polygons
        .iter()
        .flat_map(|(sheet, polygon)| polygon.iter().map(move |&p| (*sheet, p)))
        .collect();
    keys.sort();
    keys.dedup();
    let index = |key: (Sheet, Point)| keys.binary_search(&key).unwrap_or_default();
    let mut numbered: Vec<(Vec<usize>, Sheet)> = polygons
        .iter()
        .map(|(sheet, polygon)| {
            let corners = polygon.iter().map(|&p| index((*sheet, p))).collect();
            (lowest_first(corners), *sheet)
        })
        .collect();
    numbered.sort();

    // Each directed edge and the polygon it belongs to, with the edge's place round it.
    let mut owner = BTreeMap::new();
    for (polygon, (corners, _)) in numbered.iter().enumerate() {
        let n = corners.len();
        for i in 0..n {
            owner.insert((corners[i], corners[(i + 1) % n]), (polygon, i));
        }
    }
    let mut nav_polygons: Vec<NavPolygon> = numbered
        .into_iter()
        .map(|(corners, sheet)| {
            let n = corners.len();
            let neighbours = (0..n)
                .map(|i| {
                    owner
                        .get(&(corners[(i + 1) % n], corners[i]))
                        .map(|&(p, _)| p)
                })
                .collect();
            NavPolygon {
                corners,
                neighbours,
                sheet,
                region: usize::MAX,
            }
        })
        .collect();

    for seam in seams {
        let unmatched = MeshInputError::UnmatchedSeam(*seam);
        let [a, b] = seam.ends;
        let [s, t] = seam.sheets;
        let at = |sheet: Sheet, p: Point| keys.binary_search(&(sheet, p)).ok();
        let edge = |from: Option<usize>, to: Option<usize>| owner.get(&(from?, to?)).copied();
        if s == t {
            return Err(unmatched);
        }
        // The edge on the first sheet either way round, and on the second the opposite way.
        let pair = match edge(at(s, a), at(s, b)) {
            Some(first) => edge(at(t, b), at(t, a)).map(|second| (first, second)),
            None => edge(at(s, b), at(s, a))
                .and_then(|first| edge(at(t, a), at(t, b)).map(|second| (first, second))),
        };
        let Some(((p, i), (q, j))) = pair else {
            return Err(unmatched);
        };
        if nav_polygons[p].neighbours[i].is_some() || nav_polygons[q].neighbours[j].is_some() {
            return Err(unmatched);
        }
        nav_polygons[p].neighbours[i] = Some(q);
        nav_polygons[q].neighbours[j] = Some(p);
    }

    let region_count = number_regions(&mut nav_polygons);
    Ok(NavMesh {
        search: Default::default(),
        locate: Default::default(),
        vertices: keys.into_iter().map(|(_, p)| p).collect(),
        polygons: nav_polygons,
        region_count,
    })
}
