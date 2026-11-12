//! Everything the path finder keeps about one set of outlines: the polygons themselves, the
//! waypoint `network` built on their corners, and, when asked for, the `distance_map` that
//! answers "is this point inside?" quickly and lets route points be nudged inward.
//! `path_finder` builds one from the outlines it is given and routes through it.

use crate::distance_map::{good_units_per_pixel, DistanceMap};
use crate::network::PathNetwork;
use crate::point::{polygons_bounds, Point, Polygon, Rect};
use crate::polygons::{self, InsideState, PolyPoint};

/// The outlines and what is built on them.
#[derive(Clone, Debug)]
pub struct PathingData {
    polygons: Vec<Polygon>,
    bounds: Rect,
    /// A node at every corner, linked along the edges, plus one request's temporary nodes.
    pub waypoints: PathNetwork,
    distance_map: Option<DistanceMap>,
}

impl PathingData {
    /// `polygons` are the outlines, already wound consistently. With `use_distance_map` a
    /// picture of the region is drawn at about `units_per_pixel` units to the pixel.
    pub fn new(polygons: Vec<Polygon>, units_per_pixel: f64, use_distance_map: bool) -> Self {
        let bounds = polygons_bounds(&polygons);
        let mut waypoints = PathNetwork::new();
        for polygon in &polygons {
            waypoints.add_polygon(polygon);
        }
        let distance_map = if use_distance_map && !polygons.is_empty() {
            let units = good_units_per_pixel(&bounds, units_per_pixel);
            DistanceMap::new(&polygons, bounds, units)
        } else {
            None
        };
        Self {
            polygons,
            bounds,
            waypoints,
            distance_map,
        }
    }

    pub fn polygons(&self) -> &[Polygon] {
        &self.polygons
    }

    pub fn bounds(&self) -> Rect {
        self.bounds
    }

    /// The picture of the region, when one was asked for and the outlines have an area.
    pub fn distance_map(&self) -> Option<&DistanceMap> {
        self.distance_map.as_ref()
    }

    /// Whether a point is inside the region: never `Unknown`. The distance map answers for
    /// points clear of the outlines; the polygons are asked for the rest.
    pub fn point_is_inside(&self, test_point: Point) -> InsideState {
        if let Some(map) = &self.distance_map {
            match map.state_at(test_point) {
                InsideState::Unknown => {}
                known => return known,
            }
        }
        if polygons::point_is_inside(&self.polygons, test_point, None) {
            InsideState::Inside
        } else {
            InsideState::Outside
        }
    }

    /// Where a point outside the region lands when moved onto the outlines; None when it is
    /// already inside.
    pub fn move_point_inside_boundary(&self, position: Point) -> Option<PolyPoint> {
        let fast = |point: Point| self.point_is_inside(point);
        polygons::move_point_inside_boundary(&self.polygons, position, Some(&fast))
    }

    /// Moves a point away from the outlines toward the middle of the space, by about
    /// `distance` units. Returns where it ended and whether it moved; without a distance map
    /// nothing moves.
    pub fn move_point_away_from_edge(&self, test_point: Point, distance: i64) -> (bool, Point) {
        match &self.distance_map {
            Some(map) => map.move_point_away_from_edge(test_point, distance),
            None => (false, test_point),
        }
    }
}
