//! A mesh patched where some of its polygons were replaced, giving exactly the mesh
//! `NavMesh::from_convex_polygons` gives for the polygons it holds then: the same vertices, ids,
//! order, neighbours and regions. What a mesh kept in tiles (`nav_tiles`) does when a few tiles
//! change, so a rebuild costs a pass over flat lists rather than numbering the whole mesh afresh.
//! A mesh kept in tiles is one plan, so every polygon it patches in lies on the ground sheet.
//!
//! The polygons replaced are every polygon lying within one of the given squares (a tile's square:
//! a polygon of positive area lies in exactly one). The rest are kept, and the canonical form
//! makes keeping them cheap: vertices are numbered in sorted order, so the kept ones keep their
//! order and are renumbered by a merge with the new ones; a polygon starts at its lowest corner and
//! the list is sorted by corners, both of which a renumbering in order keeps, so the kept polygons
//! keep their order and the new ones are merged in. A neighbour across an edge can only have
//! changed where both ends of the edge lie in one of the squares (only there do replaced or new
//! polygons have edges), and every polygon with such an edge has a corner in a square, so those
//! edges are looked up again among those polygons alone, the last polygon in order holding the
//! edge winning as it does in a fresh numbering. Regions are numbered again whole: a flat walk.

use std::sync::OnceLock;

use super::{lowest_first, number_regions, NavMesh, NavPolygon, Sheet};
use crate::point::{Point, Polygon, Rect};

/// Whether `inner` lies within `outer`, edges included.
fn within(inner: &Rect, outer: &Rect) -> bool {
    outer.min_x <= inner.min_x
        && inner.max_x <= outer.max_x
        && outer.min_y <= inner.min_y
        && inner.max_y <= outer.max_y
}

fn inside(rect: &Rect, p: Point) -> bool {
    rect.min_x <= p.x && p.x <= rect.max_x && rect.min_y <= p.y && p.y <= rect.max_y
}

impl NavMesh {
    /// This mesh with every polygon inside one of `squares` replaced by the polygons of `added` (each convex,
    /// counter-clockwise, inside one of the squares): equal to `from_convex_polygons` of the
    /// polygons kept and `added` (see the header).
    pub(crate) fn patched(self, squares: &[Rect], added: &[&[Polygon]]) -> NavMesh {
        let NavMesh {
            vertices: old_vertices,
            polygons: old_polygons,
            region_count: self_regions,
            search,
            locate,
        } = self;
        // Every square within one box, so most points are passed over at once.
        let all = squares.iter().fold(None, |acc: Option<Rect>, s| {
            Some(acc.map_or(*s, |a| {
                Rect::new(
                    a.min_x.min(s.min_x),
                    a.min_y.min(s.min_y),
                    a.max_x.max(s.max_x),
                    a.max_y.max(s.max_y),
                )
            }))
        });
        let Some(all) = all else {
            // Nothing replaced: the same mesh, its setup and its grid still true of it.
            return NavMesh {
                vertices: old_vertices,
                polygons: old_polygons,
                region_count: self_regions,
                search,
                locate,
            };
        };
        let in_one = |points: &mut dyn Iterator<Item = Point>| -> bool {
            let mut bounds: Option<Rect> = None;
            for p in points {
                bounds = Some(bounds.map_or(Rect::new(p.x, p.y, p.x, p.y), |b| {
                    Rect::new(
                        b.min_x.min(p.x),
                        b.min_y.min(p.y),
                        b.max_x.max(p.x),
                        b.max_y.max(p.y),
                    )
                }));
            }
            bounds.is_some_and(|b| within(&b, &all) && squares.iter().any(|s| within(&b, s)))
        };
        let keep: Vec<bool> = old_polygons
            .iter()
            .map(|p| !in_one(&mut p.corners.iter().map(|&c| old_vertices[c])))
            .collect();

        // The vertices: those of the kept polygons merged with the new ones, sorted, no repeats.
        let mut used = vec![false; old_vertices.len()];
        for (polygon, _) in old_polygons.iter().zip(&keep).filter(|(_, k)| **k) {
            for &c in &polygon.corners {
                used[c] = true;
            }
        }
        let mut fresh: Vec<Point> = added
            .iter()
            .flat_map(|set| set.iter())
            .flatten()
            .copied()
            .collect();
        fresh.sort();
        fresh.dedup();
        let mut vertices = Vec::with_capacity(old_vertices.len() + fresh.len());
        let mut renumber = vec![usize::MAX; old_vertices.len()];
        let mut next_fresh = fresh.iter().peekable();
        for (old, &p) in old_vertices.iter().enumerate() {
            if !used[old] {
                continue;
            }
            while let Some(&&f) = next_fresh.peek() {
                if f >= p {
                    break;
                }
                vertices.push(f);
                next_fresh.next();
            }
            if next_fresh.peek().is_some_and(|&&f| f == p) {
                next_fresh.next();
            }
            renumber[old] = vertices.len();
            vertices.push(p);
        }
        vertices.extend(next_fresh);
        let index = |p: &Point| vertices.binary_search(p).unwrap_or_default();

        // The polygons: the kept ones renumbered (still in order), the new ones merged in.
        let mut new_polygons: Vec<Vec<usize>> = added
            .iter()
            .flat_map(|set| set.iter())
            .map(|polygon| lowest_first(polygon.iter().map(index).collect()))
            .collect();
        new_polygons.sort();
        let kept_count = keep.iter().filter(|k| **k).count();
        let mut polygons: Vec<NavPolygon> = Vec::with_capacity(kept_count + new_polygons.len());
        // Where each old polygon went (usize::MAX when replaced), and which polygons are new.
        let mut moved = vec![usize::MAX; old_polygons.len()];
        let mut is_new: Vec<bool> = Vec::with_capacity(polygons.capacity());
        let mut new_iter = new_polygons.into_iter().peekable();
        for (old, (mut polygon, kept)) in old_polygons.into_iter().zip(&keep).enumerate() {
            if !kept {
                continue;
            }
            for c in &mut polygon.corners {
                *c = renumber[*c];
            }
            while new_iter.peek().is_some_and(|n| *n < polygon.corners) {
                if let Some(corners) = new_iter.next() {
                    polygons.push(NavPolygon {
                        neighbours: vec![None; corners.len()],
                        corners,
                        sheet: Sheet::GROUND,
                        region: usize::MAX,
                    });
                    is_new.push(true);
                }
            }
            moved[old] = polygons.len();
            polygons.push(polygon);
            is_new.push(false);
        }
        for corners in new_iter {
            polygons.push(NavPolygon {
                neighbours: vec![None; corners.len()],
                corners,
                sheet: Sheet::GROUND,
                region: usize::MAX,
            });
            is_new.push(true);
        }

        // Neighbours: kept ones follow their polygon; an edge with both ends in one square is
        // looked up again among the polygons with a corner in a square.
        let in_a_square = |p: Point| inside(&all, p) && squares.iter().any(|s| inside(s, p));
        let edge_near = |a: Point, b: Point| squares.iter().any(|s| inside(s, a) && inside(s, b));
        // Each directed edge of a polygon near the squares and its polygon, sorted: the last of a
        // repeated edge is the polygon latest in order, the one a fresh numbering keeps.
        let mut owner: Vec<((usize, usize), usize)> = Vec::new();
        let mut near: Vec<usize> = Vec::new();
        for (i, polygon) in polygons.iter().enumerate() {
            if is_new[i] || polygon.corners.iter().any(|&c| in_a_square(vertices[c])) {
                near.push(i);
                let n = polygon.corners.len();
                for k in 0..n {
                    owner.push(((polygon.corners[k], polygon.corners[(k + 1) % n]), i));
                }
            }
        }
        owner.sort_unstable();
        let owner_of = |edge: (usize, usize)| {
            let end = owner.partition_point(|&(e, _)| e <= edge);
            owner[..end]
                .last()
                .filter(|(e, _)| *e == edge)
                .map(|&(_, i)| i)
        };
        for polygon in polygons.iter_mut() {
            for neighbour in polygon.neighbours.iter_mut() {
                *neighbour = neighbour.map(|old| moved[old]).filter(|&i| i != usize::MAX);
            }
        }
        for i in near {
            let n = polygons[i].corners.len();
            for k in 0..n {
                let (a, b) = (polygons[i].corners[k], polygons[i].corners[(k + 1) % n]);
                if edge_near(vertices[a], vertices[b]) {
                    polygons[i].neighbours[k] = owner_of((b, a));
                }
            }
        }
        let region_count = number_regions(&mut polygons);
        NavMesh {
            vertices,
            polygons,
            region_count,
            search: OnceLock::new(),
            locate: OnceLock::new(),
        }
    }
}
