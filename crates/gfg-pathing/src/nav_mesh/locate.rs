//! Finding the mesh polygons a point is in without walking them all: a grid laid over the box of
//! the mesh's corners, each cell listing, in order, the polygons whose box reaches it. Asking
//! where a point is tests only the polygons of its cell, so where a walker can stand costs the
//! same on a mesh of thousands of polygons as on one of ten.
//!
//! The answer is exactly the one walking every polygon gives (`NavMesh::contains` of each, in
//! order). A polygon whose corners are not all on one line holds no point outside the box of its
//! corners (a point outside their hull sees every edge turn by an angle of zero or more, and
//! those angles sum to nothing, so every edge would lie along one ray from it), and a cell holds
//! every polygon whose box reaches it, so the cell of any point lists every polygon that can
//! hold it. A polygon whose corners are all on one line can hold points along that line past its
//! box, so it is listed in every cell and tried for points outside the grid as well; a mesh built
//! from a region has none, and the rule costs nothing then. Each cell lists its polygons in
//! ascending order, so the answer comes in the order the full walk gives.
//!
//! The grid is made from the mesh alone, on the mesh's first such question, and kept by the
//! mesh as its search setup is (`nav_mesh`'s header): a mesh is never changed in place, so the
//! grid is never stale.
//!
//! What it costs: no more cells than polygons, and each polygon listed once in every cell its box
//! reaches, so the lists grow with how many cells a polygon's box spans; a long thin sliver
//! across the level would be listed in many. On the shipped dock's mesh (3,687 polygons whose
//! corners span about 100 by 109 tiles) the grid is 56 by 61 cells of 1.8 tiles, listing 21,411
//! entries in all: under six a polygon, about six a cell, 63 in the longest cell, about 194 KiB
//! with its starts, made in about 0.55 ms in the test profile.

use super::{cross, NavMesh};
use crate::point::Point;

/// The polygons of a [`NavMesh`] by grid cell.
#[derive(Clone, Debug, Default)]
pub(crate) struct PointIndex {
    /// The grid's south-west corner: the least `x` and `y` of the mesh's corners.
    min: [i64; 2],
    /// The greatest `x` and `y` of the mesh's corners.
    max: [i64; 2],
    /// Each cell's side, at least one unit.
    cell: i64,
    /// How many cells the grid has across and up.
    columns: usize,
    rows: usize,
    /// Where each cell's list starts in `listed`, row by row from the south-west; one more
    /// entry than there are cells, the last marking the end.
    starts: Vec<usize>,
    /// Every cell's polygons, ascending, one cell after another.
    listed: Vec<usize>,
    /// The polygons whose corners all lie on one line, ascending: tried wherever the point is.
    everywhere: Vec<usize>,
}

/// Whether every corner of `points` lies on one line (fewer than three corners always do).
fn on_one_line(points: &[Point]) -> bool {
    let Some(&first) = points.first() else {
        return true;
    };
    let Some(&other) = points.iter().find(|&&p| p != first) else {
        return true;
    };
    points.iter().all(|&p| cross(first, other, p) == 0)
}

impl PointIndex {
    /// The grid of `mesh`'s polygons: about as many cells as polygons.
    pub(crate) fn new(mesh: &NavMesh) -> PointIndex {
        let vertices = mesh.vertices();
        let polygons = mesh.polygons().len();
        let (Some(first), false) = (vertices.first(), polygons == 0) else {
            return PointIndex {
                starts: vec![0],
                everywhere: (0..polygons).collect(),
                ..PointIndex::default()
            };
        };
        let mut min = [first.x, first.y];
        let mut max = min;
        for v in vertices {
            min = [min[0].min(v.x), min[1].min(v.y)];
            max = [max[0].max(v.x), max[1].max(v.y)];
        }
        // Square cells, the square root of the polygon count of them along the longer side, so
        // no more cells than polygons and a polygon in only a few.
        let side = (polygons as f64).sqrt().ceil().max(1.0) as i64;
        let extent = (max[0] - min[0]).max(max[1] - min[1]).max(1);
        let cell = ((extent + side - 1) / side).max(1);
        let columns = ((max[0] - min[0]) / cell + 1) as usize;
        let rows = ((max[1] - min[1]) / cell + 1) as usize;
        // Each polygon's cells as a span of columns and rows, None for one listed everywhere.
        let spans: Vec<Option<[usize; 4]>> = mesh
            .polygons()
            .iter()
            .map(|polygon| {
                let points: Vec<Point> = polygon.corners.iter().map(|&c| vertices[c]).collect();
                if on_one_line(&points) {
                    return None;
                }
                let (mut low, mut high) = ([i64::MAX; 2], [i64::MIN; 2]);
                for p in &points {
                    low = [low[0].min(p.x), low[1].min(p.y)];
                    high = [high[0].max(p.x), high[1].max(p.y)];
                }
                let at = |v: i64, axis: usize| ((v - min[axis]) / cell) as usize;
                Some([at(low[0], 0), at(high[0], 0), at(low[1], 1), at(high[1], 1)])
            })
            .collect();
        let everywhere: Vec<usize> = (0..polygons).filter(|&p| spans[p].is_none()).collect();
        let cell_count = columns * rows;
        // Two passes: count each cell's polygons, then fill the lists, each in ascending order.
        let mut starts = vec![0; cell_count + 1];
        for span in &spans {
            match span {
                Some([x0, x1, y0, y1]) => {
                    for row in *y0..=*y1 {
                        for column in *x0..=*x1 {
                            starts[row * columns + column + 1] += 1;
                        }
                    }
                }
                None => starts.iter_mut().skip(1).for_each(|count| *count += 1),
            }
        }
        for i in 1..=cell_count {
            starts[i] += starts[i - 1];
        }
        let mut next = starts.clone();
        let mut listed = vec![0; starts[cell_count]];
        for (polygon, span) in spans.iter().enumerate() {
            let mut put = |cell: usize| {
                listed[next[cell]] = polygon;
                next[cell] += 1;
            };
            match span {
                Some([x0, x1, y0, y1]) => {
                    for row in *y0..=*y1 {
                        for column in *x0..=*x1 {
                            put(row * columns + column);
                        }
                    }
                }
                None => (0..cell_count).for_each(&mut put),
            }
        }
        PointIndex {
            min,
            max,
            cell,
            columns,
            rows,
            starts,
            listed,
            everywhere,
        }
    }

    /// The polygons that can hold `point`, ascending: its cell's, or only the ones listed
    /// everywhere when it is outside the grid.
    pub(crate) fn candidates(&self, point: Point) -> &[usize] {
        let inside = self.columns > 0
            && (self.min[0]..=self.max[0]).contains(&point.x)
            && (self.min[1]..=self.max[1]).contains(&point.y);
        if !inside {
            return &self.everywhere;
        }
        let column = (((point.x - self.min[0]) / self.cell) as usize).min(self.columns - 1);
        let row = (((point.y - self.min[1]) / self.cell) as usize).min(self.rows - 1);
        let cell = row * self.columns + column;
        &self.listed[self.starts[cell]..self.starts[cell + 1]]
    }
}
