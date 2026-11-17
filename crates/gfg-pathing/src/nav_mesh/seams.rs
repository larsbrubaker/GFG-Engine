//! Joining sheets along a plan segment (`NavMesh::from_sheets_along`): each [`Seam`] is a segment
//! where two sheets meet, and the two sides were cut into polygons on their own, so their corners
//! along it differ and may sit a few units off it, where each side's clipping rounded a crossing.
//! Here each side's outline edges along the segment are split at every corner of the other side
//! between their ends, so the two share whole edges there, and those are linked, as tiles are
//! joined along a tile line (`nav_tiles`'s `join`).
//!
//! Per seam, on each of its two sheets: the outline edges (no neighbour on their own sheet, not
//! linked by an earlier seam) with both ends within [`SEAM_DRIFT`] of the segment's line and along
//! its length (as far past either end), running more along it than across it, lie along it. The corners of both sides' edges are put in
//! order along the segment: each side's in the order its own edges run (its edges by where their
//! middles lie, each edge's corners by where they lie), so where a side's two edges overlap by a
//! unit at a tile line the other side follows it rather than zigzagging between them. Each edge is
//! split at every corner of the other side strictly between its own ends, in that side's order; a polygon a corner a few
//! units inside one of its edges makes no longer convex is cut again
//! (`NavMesh::convex_pieces` of its ring), together with its neighbours on its sheet when the
//! corner lands past a thin polygon's far side. Then every edge on one side whose reverse is an edge on
//! the other is linked. The seams are taken in order of their two sheets, then of where they lie,
//! so their order in the input changes nothing and of two seams over one stretch the one with the
//! lower sheets joins it; the two sheets of a seam are treated alike, so either order of them, or
//! of its ends, gives the same mesh.
//!
//! Each seam reports how much of it was joined, how far from its line the joined corners lie, and
//! every stretch left unjoined where the other side runs along it too ([`SeamJoin`]): a stretch
//! one side has and the other does not (a sliver at an end where the two sides stop a unit apart,
//! or ground interrupted by an obstacle) is not reported.
//!
//! Everything is whole numbers and exact; distances are compared squared.

use std::collections::BTreeSet;

use super::{NavMesh, Seam, Sheet};
use crate::point::{Point, Polygon};

/// How far from a seam's line, in units, a corner may lie and still be on it. A corner near a lip
/// is a lip's end, exact, or a crossing clipper2-rust rounded to the nearest whole point (at most
/// √2/2 off), which may be rounded again by a later difference or by `nav_repair` bending crossed
/// edges (another √2/2 each), or a tile line's crossing (another 1/2 on one axis). The ground goes
/// through the most of these, ≤ 3·√2/2 + 1/2 ≈ 2.62 units; a sheet's region ≤ 2·√2/2 ≈ 1.42.
pub const SEAM_DRIFT: i64 = 3;

/// What one seam joined: the length of the edges linked across it (units), the farthest any of
/// their corners lies from its line (units), and each stretch left unjoined though both sides run
/// along it there.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct SeamJoin {
    pub joined_length: f64,
    pub drift: f64,
    pub unjoined: Vec<[Point; 2]>,
}

/// Twice the signed area of `a`, `b`, `c`.
fn cross(a: Point, b: Point, c: Point) -> i128 {
    (i128::from(b.x) - i128::from(a.x)) * (i128::from(c.y) - i128::from(a.y))
        - (i128::from(b.y) - i128::from(a.y)) * (i128::from(c.x) - i128::from(a.x))
}

/// How far along `a`-`b` the point `p` lies, as the dot product with the segment.
fn along(a: Point, b: Point, p: Point) -> i128 {
    (i128::from(p.x) - i128::from(a.x)) * (i128::from(b.x) - i128::from(a.x))
        + (i128::from(p.y) - i128::from(a.y)) * (i128::from(b.y) - i128::from(a.y))
}

/// Whether `p` lies within [`SEAM_DRIFT`] of the line through `a` and `b`, and along it no
/// further than that past either end; exact.
fn near([a, b]: [Point; 2], p: Point) -> bool {
    let length2 = along(a, b, b);
    if length2 == 0 {
        return false;
    }
    let slack2 = i128::from(SEAM_DRIFT * SEAM_DRIFT) * length2;
    let off = cross(a, b, p);
    let at = along(a, b, p);
    let past = at - length2;
    off * off <= slack2 && (at >= 0 || at * at <= slack2) && (past <= 0 || past * past <= slack2)
}

/// Whether the edge `u`-`v` runs along the seam rather than across it: more along its line than
/// across it. Where a closed edge's grown strip meets the seam, each side ends in a cap a unit or
/// so long that crosses the line; its far corner lies back along the seam from where the side's
/// edge along it ends, and splitting the other side there would leave the two sharing nothing.
fn lengthwise([a, b]: [Point; 2], u: Point, v: Point) -> bool {
    let run = along(a, b, v) - along(a, b, u);
    let rise = cross(a, b, v) - cross(a, b, u);
    run * run >= rise * rise
}

/// Whether `polygon` is convex and counter-clockwise: every corner on or left of every edge.
fn convex(polygon: &Polygon) -> bool {
    let n = polygon.len();
    n >= 3
        && (0..n).all(|i| {
            let (a, b) = (polygon[i], polygon[(i + 1) % n]);
            polygon.iter().all(|&c| cross(a, b, c) >= 0)
        })
}

/// The polygons on `sheet` with a corner within reach of the seam's box: the only ones an edge
/// along it, or the reverse of one, can belong to.
fn nearby(polygons: &[(Sheet, Polygon)], sheet: Sheet, [a, b]: [Point; 2]) -> Vec<usize> {
    let reach = SEAM_DRIFT + 1;
    let (x0, x1) = (a.x.min(b.x) - reach, a.x.max(b.x) + reach);
    let (y0, y1) = (a.y.min(b.y) - reach, a.y.max(b.y) + reach);
    polygons
        .iter()
        .enumerate()
        .filter(|(_, (on, polygon))| {
            *on == sheet
                && polygon
                    .iter()
                    .any(|p| x0 <= p.x && p.x <= x1 && y0 <= p.y && p.y <= y1)
        })
        .map(|(i, _)| i)
        .collect()
}

/// The edges along `seam` on `sheet` (see the header), as (polygon, place round it), in order.
fn along_edges(
    polygons: &[(Sheet, Polygon)],
    sheet: Sheet,
    seam: [Point; 2],
    linked: &BTreeSet<(Sheet, Point, Point)>,
) -> Vec<(usize, usize)> {
    let near_polygons = nearby(polygons, sheet, seam);
    let mut edges = BTreeSet::new();
    for &i in &near_polygons {
        let polygon = &polygons[i].1;
        for k in 0..polygon.len() {
            edges.insert((polygon[k], polygon[(k + 1) % polygon.len()]));
        }
    }
    let mut found = Vec::new();
    for &i in &near_polygons {
        let polygon = &polygons[i].1;
        for k in 0..polygon.len() {
            let (u, v) = (polygon[k], polygon[(k + 1) % polygon.len()]);
            if !edges.contains(&(v, u))
                && !linked.contains(&(sheet, u, v))
                && near(seam, u)
                && near(seam, v)
                && lengthwise(seam, u, v)
            {
                found.push((i, k));
            }
        }
    }
    found
}

/// A corner's place in the one order along the seam both sides share.
fn key([a, b]: [Point; 2], p: Point) -> (i128, Point) {
    (along(a, b, p), p)
}

/// Splits each edge of `edges` at every corner of `corners` (the other side's, in the order it
/// runs along `seam`) strictly between its ends along it; a polygon left not convex is cut again, its first piece in its place and the
/// rest after the last polygon. A polygon that cannot be cut again keeps its corners.
fn split(
    polygons: &mut [(Sheet, Polygon)],
    edges: &[(usize, usize)],
    corners: &[Point],
    seam: [Point; 2],
) -> Vec<(Sheet, Polygon)> {
    let along_seam: BTreeSet<[Point; 2]> = edges.iter().map(|&e| edge_of(polygons, e)).collect();
    let mut owners: Vec<usize> = edges.iter().map(|&(i, _)| i).collect();
    owners.dedup();
    let mut added = Vec::new();
    for i in owners {
        if polygons[i].1.is_empty() {
            continue; // Merged into a polygon split before it.
        }
        let ring = polygons[i].1.clone();
        let out = threaded(&ring, &along_seam, corners, seam);
        if out.len() == ring.len() {
            continue;
        }
        if convex(&out) {
            polygons[i].1 = out;
            continue;
        }
        let sheet = polygons[i].0;
        // A corner put in a thin polygon can land past its far side: then the polygon is cut
        // again together with its neighbours on its sheet, whose union holds the corner.
        let pieces = NavMesh::convex_pieces(std::slice::from_ref(&out)).or_else(|_| {
            let (merged, with) = merged_with_neighbours(polygons, i);
            let out = threaded(&merged, &along_seam, corners, seam);
            NavMesh::convex_pieces(&[out]).inspect(|_| {
                for &j in &with {
                    polygons[j].1.clear();
                }
            })
        });
        if let Ok(mut pieces) = pieces {
            if pieces.is_empty() {
                continue;
            }
            pieces.sort();
            polygons[i].1 = pieces.remove(0);
            added.extend(pieces.into_iter().map(|p| (sheet, p)));
        }
    }
    added
}

/// `ring` with each of its edges in `along_seam` split at every corner of `corners` strictly
/// between its ends along `seam`, in the order of `corners`.
fn threaded(
    ring: &Polygon,
    along_seam: &BTreeSet<[Point; 2]>,
    corners: &[Point],
    seam: [Point; 2],
) -> Polygon {
    let n = ring.len();
    let mut out = Vec::with_capacity(n + corners.len());
    for k in 0..n {
        let (u, v) = (ring[k], ring[(k + 1) % n]);
        out.push(u);
        if !along_seam.contains(&[u, v]) {
            continue;
        }
        let (ku, kv) = (key(seam, u), key(seam, v));
        // In the order the other side runs (see `split_along`).
        let mut between: Vec<Point> = corners
            .iter()
            .copied()
            .filter(|&p| {
                let kp = key(seam, p);
                p != u && p != v && ((ku < kp && kp < kv) || (kv < kp && kp < ku))
            })
            .collect();
        if kv < ku {
            between.reverse();
        }
        out.extend(between);
    }
    out
}

/// Polygon `i` joined with every polygon on its sheet that shares an edge with it, one at a time
/// across the shared edge, and the polygons joined in.
fn merged_with_neighbours(polygons: &[(Sheet, Polygon)], i: usize) -> (Polygon, Vec<usize>) {
    let (sheet, mut ring) = (polygons[i].0, polygons[i].1.clone());
    let mut with = Vec::new();
    for (j, (on, other)) in polygons.iter().enumerate() {
        if j == i || *on != sheet || other.is_empty() {
            continue;
        }
        let n = ring.len();
        let shared = (0..n).find_map(|k| {
            let (u, v) = (ring[k], ring[(k + 1) % n]);
            let m = other.len();
            (0..m)
                .find(|&l| other[l] == v && other[(l + 1) % m] == u)
                .map(|l| (k, l))
        });
        let Some((k, l)) = shared else { continue };
        // From the shared edge's far end round this ring to its near end, then round the other.
        let m = other.len();
        let mut joined: Polygon = (1..=n).map(|d| ring[(k + d) % n]).collect();
        joined.extend((2..m).map(|d| other[(l + d) % m]));
        ring = joined;
        with.push(j);
    }
    (ring, with)
}

/// The edge `(u, v)` of `polygons`' polygon `i` at place `k`.
fn edge_of(polygons: &[(Sheet, Polygon)], (i, k): (usize, usize)) -> [Point; 2] {
    let ring = &polygons[i].1;
    [ring[k], ring[(k + 1) % ring.len()]]
}

/// `polygons` split along every seam of `seams` and the whole edges to link across each (as seams
/// `NavMesh::from_sheets` takes), with what each seam of `seams`, in its order, joined.
pub(super) fn split_along(
    mut polygons: Vec<(Sheet, Polygon)>,
    seams: &[Seam],
) -> (Vec<(Sheet, Polygon)>, Vec<Seam>, Vec<SeamJoin>) {
    let mut order: Vec<usize> = (0..seams.len()).collect();
    // By their two sheets, then where they lie, whichever way round each was given.
    order.sort_by_key(|&i| {
        let Seam { ends, sheets } = seams[i];
        let sheets = [sheets[0].min(sheets[1]), sheets[0].max(sheets[1])];
        (sheets, [ends[0].min(ends[1]), ends[0].max(ends[1])], i)
    });
    let mut linked: BTreeSet<(Sheet, Point, Point)> = BTreeSet::new();
    let mut exact = Vec::new();
    let mut joins = vec![SeamJoin::default(); seams.len()];
    for index in order {
        let seam = seams[index];
        let [s, t] = seam.sheets;
        let ends = seam.ends;
        // A side's corners in the order its own edges run along the seam: its edges by where
        // their middles lie along it, each edge's corners by where they lie. Two edges rounded a
        // unit apart at a tile line can overlap along the seam; ordered so, the other side is
        // split in the order this side visits them, not zigzagging between its edges.
        let corners = |polygons: &[(Sheet, Polygon)], edges: &[(usize, usize)]| -> Vec<Point> {
            let mut runs: Vec<(i128, Point, Point)> = edges
                .iter()
                .map(|&e| {
                    let [u, v] = edge_of(polygons, e);
                    let (u, v) = if key(ends, u) <= key(ends, v) {
                        (u, v)
                    } else {
                        (v, u)
                    };
                    (
                        along(ends[0], ends[1], u) + along(ends[0], ends[1], v),
                        u,
                        v,
                    )
                })
                .collect();
            runs.sort();
            let mut seen = BTreeSet::new();
            let mut all = Vec::new();
            for (_, u, v) in runs {
                for p in [u, v] {
                    if seen.insert(p) {
                        all.push(p);
                    }
                }
            }
            all
        };
        let (on_s, on_t) = (
            along_edges(&polygons, s, ends, &linked),
            along_edges(&polygons, t, ends, &linked),
        );
        let (corners_s, corners_t) = (corners(&polygons, &on_s), corners(&polygons, &on_t));
        let added = split(&mut polygons, &on_s, &corners_t, ends);
        let more = split(&mut polygons, &on_t, &corners_s, ends);
        polygons.extend(added.into_iter().chain(more));
        let (on_s, on_t) = (
            along_edges(&polygons, s, ends, &linked),
            along_edges(&polygons, t, ends, &linked),
        );
        let edges_s: BTreeSet<[Point; 2]> = on_s.iter().map(|&e| edge_of(&polygons, e)).collect();
        let edges_t: BTreeSet<[Point; 2]> = on_t.iter().map(|&e| edge_of(&polygons, e)).collect();
        let join = &mut joins[index];
        let length2 = along(ends[0], ends[1], ends[1]);
        let length = (length2 as f64).sqrt();
        for &[u, v] in &edges_s {
            if !edges_t.contains(&[v, u]) {
                continue;
            }
            linked.insert((s, u, v));
            linked.insert((t, v, u));
            exact.push(Seam {
                ends: [u, v],
                sheets: [s, t],
            });
            let (dx, dy) = ((v.x - u.x) as f64, (v.y - u.y) as f64);
            join.joined_length += (dx * dx + dy * dy).sqrt();
            for p in [u, v] {
                let off = cross(ends[0], ends[1], p).abs() as f64 / length;
                join.drift = join.drift.max(off);
            }
        }
        // A stretch on one side unjoined though the other side runs along it there.
        let covers = |edges: &BTreeSet<[Point; 2]>, [u, v]: [Point; 2]| {
            let (lo, hi) = {
                let (ku, kv) = (key(ends, u), key(ends, v));
                (ku.min(kv), ku.max(kv))
            };
            edges.iter().any(|&[x, y]| {
                let (kx, ky) = (key(ends, x), key(ends, y));
                kx.min(ky) <= lo && hi <= kx.max(ky)
            })
        };
        for (mine, theirs, flip) in [(&edges_s, &edges_t, false), (&edges_t, &edges_s, true)] {
            for &[u, v] in mine.iter() {
                let joined = if flip {
                    linked.contains(&(t, u, v))
                } else {
                    linked.contains(&(s, u, v))
                };
                if !joined && covers(theirs, [u, v]) {
                    join.unjoined.push([u, v]);
                }
            }
        }
        join.unjoined.sort();
        join.unjoined.dedup();
    }
    polygons.retain(|(_, polygon)| !polygon.is_empty());
    (polygons, exact, joins)
}
