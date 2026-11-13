//! Outlines whose edges cross, made into outlines whose edges only meet, keeping every corner a
//! whole number. clipper2-rust rounds the points where outlines cross to whole numbers, and a
//! rounded point can leave two edges of its output crossing by less than a unit (turned props
//! do it readily), which no triangulation can take as edges. `nav_region` runs its result
//! through here before `nav_triangulate` sees it.
//!
//! The repair: where two edges cross, the crossing point is rounded to the nearest whole-number
//! point and both edges are bent through it, so they meet there instead of crossing. Bending an
//! edge moves it by less than a unit, which can make a new crossing with an edge just as close,
//! so the search repeats until none is left (in practice one or two rounds). The area changes by
//! slivers under a unit wide; which side is walkable never changes by more than that.
//!
//! Crossings are found by sorting edges into the cells of a grid over the outlines and testing
//! the pairs that share a cell, in cell order: the same outlines give the same repair.

use std::collections::BTreeSet;

use crate::point::{Point, Polygon, Polygons};

/// How many rounds of bending edges are tried before the outlines are handed on as they are
/// (the triangulation then reports the crossing that is left).
const MOST_ROUNDS: usize = 16;

fn orient(a: Point, b: Point, c: Point) -> i128 {
    (b.x as i128 - a.x as i128) * (c.y as i128 - a.y as i128)
        - (b.y as i128 - a.y as i128) * (c.x as i128 - a.x as i128)
}

/// `numerator / denominator` rounded to the nearest whole number, halves away from zero.
fn round_div(numerator: i128, denominator: i128) -> i128 {
    let (n, d) = if denominator < 0 {
        (-numerator, -denominator)
    } else {
        (numerator, denominator)
    };
    if n >= 0 {
        (2 * n + d) / (2 * d)
    } else {
        -((-2 * n + d) / (2 * d))
    }
}

/// Where the segment `a`-`b` crosses `c`-`d`, rounded to a whole-number point, when they cross
/// properly (each strictly separates the other's ends).
fn proper_crossing(a: Point, b: Point, c: Point, d: Point) -> Option<Point> {
    let (o1, o2) = (orient(a, b, c), orient(a, b, d));
    let (o3, o4) = (orient(c, d, a), orient(c, d, b));
    if !(o1.signum() * o2.signum() < 0 && o3.signum() * o4.signum() < 0) {
        return None;
    }
    // Along a-b at t = o3 / (o3 - o4).
    let denominator = o3 - o4;
    let x = a.x as i128 * denominator + (b.x as i128 - a.x as i128) * o3;
    let y = a.y as i128 * denominator + (b.y as i128 - a.y as i128) * o3;
    Some(Point::new(
        round_div(x, denominator) as i64,
        round_div(y, denominator) as i64,
    ))
}

/// Every pair of edges (as indices into `edges`) that cross properly, with the rounded point.
fn crossings(edges: &[(Point, Point)]) -> Vec<(usize, usize, Point)> {
    let Some(first) = edges.first() else {
        return Vec::new();
    };
    let (mut min, mut max) = (first.0, first.0);
    for &(a, b) in edges {
        for p in [a, b] {
            min = Point::new(min.x.min(p.x), min.y.min(p.y));
            max = Point::new(max.x.max(p.x), max.y.max(p.y));
        }
    }
    let across = ((edges.len() as f64).sqrt() as i64).clamp(1, 256);
    let cell_x = ((max.x as i128 - min.x as i128) / across as i128 + 1) as i64;
    let cell_y = ((max.y as i128 - min.y as i128) / across as i128 + 1) as i64;
    let mut cells: Vec<Vec<usize>> = vec![Vec::new(); (across * across) as usize];
    for (index, &(a, b)) in edges.iter().enumerate() {
        let column = |x: i64| ((x as i128 - min.x as i128) / cell_x as i128) as i64;
        let row = |y: i64| ((y as i128 - min.y as i128) / cell_y as i128) as i64;
        for r in row(a.y.min(b.y))..=row(a.y.max(b.y)).min(across - 1) {
            for c in column(a.x.min(b.x))..=column(a.x.max(b.x)).min(across - 1) {
                cells[(r * across + c) as usize].push(index);
            }
        }
    }
    let mut found = BTreeSet::new();
    for cell in &cells {
        for (i, &e) in cell.iter().enumerate() {
            for &f in &cell[i + 1..] {
                let ((a, b), (c, d)) = (edges[e], edges[f]);
                if let Some(point) = proper_crossing(a, b, c, d) {
                    found.insert((e.min(f), e.max(f), point));
                }
            }
        }
    }
    found.into_iter().collect()
}

/// `region` with every proper crossing of two edges bent into a meeting at a whole-number point.
pub fn repair_crossings(region: &[Polygon]) -> Polygons {
    let mut region: Polygons = region.to_vec();
    for _ in 0..MOST_ROUNDS {
        let mut edges = Vec::new();
        for polygon in &region {
            for i in 0..polygon.len() {
                edges.push((polygon[i], polygon[(i + 1) % polygon.len()]));
            }
        }
        let found = crossings(&edges);
        if found.is_empty() {
            break;
        }
        // The points each edge is bent through.
        let mut bends: Vec<Vec<Point>> = vec![Vec::new(); edges.len()];
        for (e, f, point) in found {
            bends[e].push(point);
            bends[f].push(point);
        }
        let mut edge = 0;
        for polygon in region.iter_mut() {
            let mut bent = Vec::with_capacity(polygon.len());
            for _ in 0..polygon.len() {
                let (a, b) = edges[edge];
                bent.push(a);
                let along = |p: &Point| {
                    (p.x as i128 - a.x as i128) * (b.x as i128 - a.x as i128)
                        + (p.y as i128 - a.y as i128) * (b.y as i128 - a.y as i128)
                };
                let mut points = std::mem::take(&mut bends[edge]);
                points.sort_by_key(|p| (along(p), *p));
                points.dedup();
                bent.extend(points.into_iter().filter(|p| *p != a && *p != b));
                edge += 1;
            }
            bent.dedup();
            while bent.len() > 1 && bent.first() == bent.last() {
                bent.pop();
            }
            *polygon = bent;
        }
    }
    region.retain(|polygon| polygon.len() >= 3);
    region
}
