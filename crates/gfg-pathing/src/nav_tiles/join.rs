//! How one tile's polygons are joined to its neighbours' (`nav_tiles`): each edge along one of the
//! tile's four lines split at every corner on that stretch of line, its own or the neighbour's
//! across it, so polygons on the two sides share whole edges. A tile's joined polygons depend only
//! on its own polygons and the corners its four edge neighbours have on the lines it shares with
//! them (a corner neighbour touches only at the square's corner, which no edge is split at), so a
//! rebuild joins again only the tiles cut and those four round each.

use crate::point::{Point, Polygon, Rect};

/// `polygons` of the tile `square`, split at every corner on its lines in `polygons` and in
/// `neighbours` (the polygons of the tiles beside it, any order).
pub(super) fn join_tile(
    square: Rect,
    polygons: &[Polygon],
    neighbours: &[&[Polygon]],
) -> Vec<Polygon> {
    // The corners on each of the four lines, along it: west, east (by y), south, north (by x).
    let mut on_lines: [Vec<i64>; 4] = Default::default();
    let all = std::iter::once(polygons).chain(neighbours.iter().copied());
    for p in all.flat_map(|set| set.iter().flatten()) {
        let in_y = square.min_y < p.y && p.y < square.max_y;
        let in_x = square.min_x < p.x && p.x < square.max_x;
        if p.x == square.min_x && in_y {
            on_lines[0].push(p.y);
        }
        if p.x == square.max_x && in_y {
            on_lines[1].push(p.y);
        }
        if p.y == square.min_y && in_x {
            on_lines[2].push(p.x);
        }
        if p.y == square.max_y && in_x {
            on_lines[3].push(p.x);
        }
    }
    for line in &mut on_lines {
        line.sort_unstable();
        line.dedup();
    }
    let between = |line: &[i64], from: i64, to: i64| -> Vec<i64> {
        let (lo, hi) = (from.min(to), from.max(to));
        let start = line.partition_point(|&v| v <= lo);
        let end = line.partition_point(|&v| v < hi);
        let mut out = line[start..end.max(start)].to_vec();
        if from > to {
            out.reverse();
        }
        out
    };
    polygons
        .iter()
        .map(|polygon| {
            let mut out = Vec::with_capacity(polygon.len());
            for i in 0..polygon.len() {
                let (a, b) = (polygon[i], polygon[(i + 1) % polygon.len()]);
                out.push(a);
                if a.x == b.x && (a.x == square.min_x || a.x == square.max_x) {
                    let line = &on_lines[usize::from(a.x != square.min_x)];
                    out.extend(
                        between(line, a.y, b.y)
                            .into_iter()
                            .map(|y| Point::new(a.x, y)),
                    );
                } else if a.y == b.y && (a.y == square.min_y || a.y == square.max_y) {
                    let line = &on_lines[2 + usize::from(a.y != square.min_y)];
                    out.extend(
                        between(line, a.x, b.x)
                            .into_iter()
                            .map(|x| Point::new(x, a.y)),
                    );
                }
            }
            out
        })
        .collect()
}
