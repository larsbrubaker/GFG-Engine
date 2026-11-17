//! xrpg-pathing: finding a way through polygons. Given the outlines of a region (outer
//! boundaries and the holes in them) it plans routes between two points that stay inside the
//! region, on whole-number coordinates, so a route is the same on every machine. It holds two
//! planners over the same outlines: the navigation mesh with its shortest-route search
//! (`nav_*`), which characters walk by (Docs/Technical/PATHING.md), and the path finder below,
//! which the game keeps only to test a point against outlines (what breaks a line of sight).
//!
//! This is a Rust port of the path finder Lars Brubaker wrote for MatterSlice (its `Pathfinding`
//! project and the polygon helpers under `QuadTree` and `MSClipperLib` that it stands on),
//! brought here to become how characters walk (Docs/PLAN.md, "Decisions made").
//!
//! - `point`: whole-number points, polygons and rectangles, and their text form.
//! - `segments`: two segments, and one polygon against a segment or a point.
//! - `polygons`: a set of outlines against a segment or a point.
//! - `clean`: dropping the corners of a polygon or a route that add nothing.
//! - `winding`: outlines put into a known form (clipper2-rust does the clipping).
//! - `network`: the waypoint network and the search through it.
//! - `distance_map`: a coarse picture of the region, for quick inside tests and for easing
//!   routes away from the outlines.
//! - `pathing_data`: one set of outlines with its network and distance map.
//! - `path_finder`: the path finder itself. Start there.
//! - `nav_region`: where a walker of a given radius may stand: boundaries shrunk, obstacles
//!   (each solid whatever its winding, its holes stated) grown (clipper2-rust), and areas
//!   cut out exactly after (so an edge can lie on another surface's lip).
//! - `nav_repair`: edges clipper2-rust's rounding left crossing, bent to meet at whole-number
//!   points.
//! - `nav_triangulate`: that region cut into triangles, constrained Delaunay with exact tests.
//! - `nav_mesh`: the triangles merged into convex polygons that know their neighbours, and the
//!   region's separate parts; polygons on sheets that lie over one another, joined along seams.
//!   Start there for the mesh.
//! - `nav_tiles`: the mesh kept in square tiles that meet edge to edge, so a change rebuilds
//!   only the tiles it reaches and gives the mesh a full build does.
//! - `nav_search`: the truly shortest route across the mesh (after Polyanya), or to the
//!   reachable point nearest a goal that cannot be reached, from a point on one sheet to a point
//!   on another, each route point with its sheet.
//! - `nav_turn`: the corners where that route can turn, and which way it can go on from them.
//!
//! What was left behind, and why: the original's quadtrees and k-d tree only sped up the path
//! finder's lookups, which are done here by walking the polygons in order and give the same
//! answers; the navigation mesh finds the polygons a point is in by a grid of its own
//! (`nav_mesh`). Its debug file writing and its thin-wall merging, which the path finder does not use, were not
//! brought over.
//!
//! Rules that span the files: the navigation mesh decides every geometric question by exact
//! orientation tests on whole numbers (128-bit products), keeps lengths as `f64` square roots of
//! exact whole numbers, and is canonical: the same outlines in any order give the same mesh and
//! the same routes. For the path finder's files, coordinates are `i64` and the arithmetic keeps the original's
//! meaning (division truncates, a length is a truncated square root), because the tolerances
//! are written in those terms. Nothing here reads a clock, a random number or a thread, and
//! every list is walked in a fixed order: the same outlines and requests give the same routes.
//! A `PathFinder` remembers straight links it proved between corners while answering earlier
//! requests (`network::PathNetwork::clear_temporary`), so the order of requests is part of
//! "the same requests", unless the caller asks it to forget (`PathFinder::forget_requests`),
//! so that a route depends only on the outlines it is asked over. A `MeshSearch` remembers
//! nothing between requests; the setup it searches with is the mesh's own, made on the mesh's
//! first search from the mesh alone, so keeping it changes no route.

pub mod clean;
pub mod distance_map;
pub mod nav_mesh;
pub mod nav_region;
pub mod nav_repair;
pub mod nav_search;
pub mod nav_tiles;
pub mod nav_triangulate;
mod nav_turn;
pub mod network;
pub mod path_finder;
pub mod pathing_data;
pub mod point;
pub mod polygons;
pub mod segments;
pub mod winding;

pub use nav_mesh::{MeshInputError, NavMesh, NavPolygon, Seam, SeamJoin, Sheet, SEAM_DRIFT};
pub use nav_region::Solid;
pub use nav_search::{MeshRoute, MeshSearch, SearchError};
pub use nav_tiles::{Rebuilt, TiledNavMesh};
pub use nav_triangulate::TriangulateError;
pub use path_finder::PathFinder;
pub use pathing_data::PathingData;
pub use point::{
    polygons_bounds, polygons_from_string, polygons_to_string, Point, Polygon, Polygons, Rect,
};
pub use polygons::{InsideState, PolyPoint};
pub use segments::Intersection;
