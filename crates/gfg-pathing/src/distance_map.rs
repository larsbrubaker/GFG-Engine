//! A coarse picture of the region the outlines bound. `pathing_data` builds one when asked to
//! and uses it two ways: as a quick answer to "is this point inside?" for points away from any
//! outline, and as a slope to climb when a route's points are nudged away from the outlines
//! toward the middle of the space.
//!
//! Each pixel holds two things. One is whether an outline passes through it or within the one
//! unit by which `segments` counts a point as on an edge: there the picture cannot say whether
//! a point is inside, and the polygons are asked. Every other pixel is wholly inside the region
//! or wholly outside it, so its answer is certain. The other is how many pixels it is from the
//! outside, counted along rows and columns (0 outside, at most 255): the slope.
//!
//! This is where the port departs furthest from the original, which drew the picture with an
//! anti-aliased rasterizer, read the pixel whose corner was nearest a point (half a pixel off),
//! and took any pixel more than one step from the outside as certainly inside, which along a
//! slanted outline it is not. Here the quick answer is only given where it is certain, so it
//! never disagrees with the polygons.

use crate::point::{Point, Polygon, Rect};
use crate::polygons::InsideState;

/// The largest the picture is allowed to be on its longer side, in pixels.
const MAX_IMAGE_SIZE: i64 = 4096;

/// The margin of pixels kept around the outlines: one the outermost outline's own band can
/// reach into, and beyond it always a pixel that is outside, for distance to be measured from.
const MARGIN: usize = 3;

/// A hair added to the band's reach, so a pixel the band only just touches is not missed to
/// rounding in the mapping from outline coordinates.
const REACH_SLACK: f64 = 1e-7;

/// Rounds half to even, as the original's `Math.Round` does.
fn round(value: f64) -> f64 {
    value.round_ties_even()
}

/// The picture and the mapping between outline coordinates and its pixels.
#[derive(Clone, Debug)]
pub struct DistanceMap {
    width: usize,
    height: usize,
    /// Distance from the outside, row by row from y = 0.
    pixels: Vec<u8>,
    /// Whether an outline passes through or within a unit of each pixel.
    near_outline: Vec<bool>,
    bounds: Rect,
    scale_x: f64,
    scale_y: f64,
    units_per_pixel: f64,
}

/// The size of a pixel that gives a useful picture of outlines with these bounds: the size
/// asked for, made larger when the picture would pass the size limit and smaller when either
/// side would be under 32 pixels, and never under one unit.
pub fn good_units_per_pixel(bounds: &Rect, units_per_pixel: f64) -> f64 {
    let (width, height) = (bounds.width(), bounds.height());
    let mut units = units_per_pixel.max(1.0);
    if width as f64 / units > MAX_IMAGE_SIZE as f64 {
        units = ((width / MAX_IMAGE_SIZE) as f64).max(1.0);
    }
    if height as f64 / units > MAX_IMAGE_SIZE as f64 {
        units = ((height / MAX_IMAGE_SIZE) as f64).max(1.0);
    }
    if (width as f64 / units) < 32.0 {
        units = (width / 32) as f64;
    }
    if (height as f64 / units) < 32.0 {
        units = (height / 32) as f64;
    }
    units.max(1.0)
}

impl DistanceMap {
    /// Draws the region bounded by `polygons` (outer boundaries and holes, already wound
    /// consistently and not crossing) at `units_per_pixel` units to the pixel. None when the
    /// outlines have no width or no height, so there is no region to draw.
    pub fn new(polygons: &[Polygon], bounds: Rect, units_per_pixel: f64) -> Option<DistanceMap> {
        if bounds.width() <= 0 || bounds.height() <= 0 {
            return None;
        }
        let inner_width = round(bounds.width() as f64 / units_per_pixel).max(1.0);
        let inner_height = round(bounds.height() as f64 / units_per_pixel).max(1.0);
        let mut map = DistanceMap {
            width: inner_width as usize + MARGIN * 2,
            height: inner_height as usize + MARGIN * 2,
            pixels: Vec::new(),
            near_outline: Vec::new(),
            bounds,
            scale_x: inner_width / bounds.width() as f64,
            scale_y: inner_height / bounds.height() as f64,
            units_per_pixel,
        };
        map.pixels = vec![0; map.width * map.height];
        map.near_outline = vec![false; map.width * map.height];
        map.fill_inside(polygons);
        map.mark_outlines(polygons);
        map.measure_distance();
        Some(map)
    }

    /// The pixels across and down.
    pub fn size(&self) -> (usize, usize) {
        (self.width, self.height)
    }

    /// A point of the outlines' coordinates in the picture's.
    fn to_image(&self, x: f64, y: f64) -> (f64, f64) {
        (
            (x - self.bounds.min_x as f64) * self.scale_x + MARGIN as f64,
            (y - self.bounds.min_y as f64) * self.scale_y + MARGIN as f64,
        )
    }

    /// A point of the picture's coordinates in the outlines'.
    fn to_outline(&self, x: f64, y: f64) -> (f64, f64) {
        (
            (x - MARGIN as f64) / self.scale_x + self.bounds.min_x as f64,
            (y - MARGIN as f64) / self.scale_y + self.bounds.min_y as f64,
        )
    }

    /// Turns on every pixel whose centre is inside an odd number of the polygons. A pixel no
    /// outline comes near is wholly inside or wholly outside, so its centre speaks for it.
    fn fill_inside(&mut self, polygons: &[Polygon]) {
        let mut crossings: Vec<f64> = Vec::new();
        for row in 0..self.height {
            let y = row as f64 + 0.5;
            crossings.clear();
            for polygon in polygons {
                for i in 0..polygon.len() {
                    let (a, b) = (polygon[i], polygon[(i + 1) % polygon.len()]);
                    let (ax, ay) = self.to_image(a.x as f64, a.y as f64);
                    let (bx, by) = self.to_image(b.x as f64, b.y as f64);
                    // Half-open in y, so a corner is counted for exactly one of its two edges.
                    if (ay <= y) != (by <= y) {
                        crossings.push(ax + (y - ay) * (bx - ax) / (by - ay));
                    }
                }
            }
            crossings.sort_by(f64::total_cmp);
            for pair in crossings.as_chunks::<2>().0 {
                // Pixel x has its centre at x + 0.5.
                let from = (pair[0] - 0.5).ceil().max(0.0) as usize;
                let to = (pair[1] - 0.5).floor();
                if to < 0.0 {
                    continue;
                }
                let to = (to as usize).min(self.width - 1);
                for x in from..=to {
                    self.pixels[row * self.width + x] = 255;
                }
            }
        }
    }

    /// Marks every pixel an outline passes through or within a unit of, and turns it on. The
    /// unit is the tolerance by which a point counts as on an edge; in pixels it is the scale,
    /// at most one. What is marked is a little more than that band (the band's bounding boxes
    /// row by row), which only sends a few more points to the polygons.
    fn mark_outlines(&mut self, polygons: &[Polygon]) {
        let (reach_x, reach_y) = (self.scale_x + REACH_SLACK, self.scale_y + REACH_SLACK);
        for polygon in polygons {
            for i in 0..polygon.len() {
                let (a, b) = (polygon[i], polygon[(i + 1) % polygon.len()]);
                let (ax, ay) = self.to_image(a.x as f64, a.y as f64);
                let (bx, by) = self.to_image(b.x as f64, b.y as f64);
                let (top, bottom) = (ay.min(by), ay.max(by));
                let x_at = |y: f64| {
                    if by == ay {
                        ax
                    } else {
                        ax + (y - ay) * (bx - ax) / (by - ay)
                    }
                };
                let first_row = (top - reach_y).floor().max(0.0) as usize;
                let last_row = ((bottom + reach_y).floor().max(0.0) as usize).min(self.height - 1);
                for row in first_row..=last_row {
                    // The part of the edge within reach of this row of pixels, and the columns
                    // within reach of that part.
                    let y0 = (row as f64 - reach_y).max(top);
                    let y1 = (row as f64 + 1.0 + reach_y).min(bottom);
                    if y0 > y1 {
                        continue;
                    }
                    let (x0, x1) = if by == ay {
                        (ax.min(bx), ax.max(bx))
                    } else {
                        (x_at(y0).min(x_at(y1)), x_at(y0).max(x_at(y1)))
                    };
                    let first = (x0 - reach_x).floor().max(0.0) as usize;
                    let last = ((x1 + reach_x).floor().max(0.0) as usize).min(self.width - 1);
                    for x in first..=last {
                        self.pixels[row * self.width + x] = 255;
                        self.near_outline[row * self.width + x] = true;
                    }
                }
            }
        }
    }

    /// Replaces each inside pixel with its distance from the nearest outside pixel, counted
    /// along rows and columns and capped at 255: two sweeps, one from each corner.
    fn measure_distance(&mut self) {
        let (width, height) = (self.width, self.height);
        let max_dist = (width + height).min(255) as u8;
        let pixels = &mut self.pixels;
        for y in 0..height {
            for x in 0..width {
                let offset = y * width + x;
                if pixels[offset] == 0 {
                    continue;
                }
                // Beyond the picture is outside, so a pixel on its rim is one step from it.
                let mut value = max_dist as u32;
                value = value.min(if x > 0 {
                    pixels[offset - 1] as u32 + 1
                } else {
                    1
                });
                value = value.min(if y > 0 {
                    pixels[offset - width] as u32 + 1
                } else {
                    1
                });
                pixels[offset] = value as u8;
            }
        }
        for y in (0..height).rev() {
            for x in (0..width).rev() {
                let offset = y * width + x;
                if pixels[offset] == 0 {
                    continue;
                }
                let mut value = pixels[offset] as u32;
                value = value.min(if x + 1 < width {
                    pixels[offset + 1] as u32 + 1
                } else {
                    1
                });
                value = value.min(if y + 1 < height {
                    pixels[offset + width] as u32 + 1
                } else {
                    1
                });
                pixels[offset] = value as u8;
            }
        }
    }

    /// The distance at a pixel; 0 off the picture.
    fn value(&self, xi: i64, yi: i64) -> i32 {
        if xi >= 0 && (xi as usize) < self.width && yi >= 0 && (yi as usize) < self.height {
            self.pixels[yi as usize * self.width + xi as usize] as i32
        } else {
            0
        }
    }

    /// The pixel a point of the picture's coordinates is in.
    fn pixel_of(x: f64, y: f64) -> (i64, i64) {
        // `as` saturates; a point that far off the picture reads as outside either way.
        (x.floor() as i64, y.floor() as i64)
    }

    /// What the picture knows about a point of the outlines' coordinates: inside or outside
    /// when the pixel it is in is wholly one or the other, unknown when an outline is near.
    pub fn state_at(&self, point: Point) -> InsideState {
        let (x, y) = self.to_image(point.x as f64, point.y as f64);
        let (xi, yi) = Self::pixel_of(x, y);
        if xi < 0 || xi as usize >= self.width || yi < 0 || yi as usize >= self.height {
            return InsideState::Outside;
        }
        let offset = yi as usize * self.width + xi as usize;
        if self.near_outline[offset] {
            InsideState::Unknown
        } else if self.pixels[offset] == 0 {
            InsideState::Outside
        } else {
            InsideState::Inside
        }
    }

    /// The distance from outside, in pixels, at a point of the outlines' coordinates: the
    /// value of the pixel the point is in.
    pub fn distance_at(&self, point: Point) -> i32 {
        let (x, y) = self.to_image(point.x as f64, point.y as f64);
        let (xi, yi) = Self::pixel_of(x, y);
        self.value(xi, yi)
    }

    /// Moves a point up the slope of the picture, away from the outlines, until it is
    /// `distance` units (and half as much again) inside or can climb no further. Returns where
    /// it ended and whether it moved at all.
    pub fn move_point_away_from_edge(&self, test_point: Point, distance: i64) -> (bool, Point) {
        let distance_in_pixels = round(distance as f64 / self.units_per_pixel) as i32;
        let far_enough = distance_in_pixels + distance_in_pixels / 2;
        let mut result = test_point;
        let mut moved = false;

        for _ in 0..far_enough {
            let (mut x, mut y) = self.to_image(result.x as f64, result.y as f64);
            let (xi, yi) = Self::pixel_of(x, y);
            let current = self.value(xi, yi);
            if current > far_enough {
                return (moved, result);
            }

            // Lean toward every neighbour that is further inside than this pixel.
            let mut offset = (0i64, 0i64);
            for (ox, oy) in [
                (-1, 0),
                (-1, -1),
                (0, -1),
                (1, -1),
                (1, 0),
                (1, 1),
                (0, 1),
                (-1, 1),
            ] {
                if self.value(xi + ox, yi + oy) > current {
                    offset = (offset.0 + ox, offset.1 + oy);
                    moved = true;
                }
            }
            x += offset.0.signum() as f64;
            y += offset.1.signum() as f64;
            if offset == (0, 0) {
                return (moved, result);
            }
            let (px, py) = self.to_outline(x, y);
            result = Point::new(round(px) as i64, round(py) as i64);
        }
        (moved, result)
    }
}
