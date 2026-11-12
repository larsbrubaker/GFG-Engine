//! Whole-number points and the polygons made of them: the coordinates every other file of this
//! crate works in. Whole numbers are what make a route the same on every machine: nothing here
//! rounds differently between targets. `segments` and `polygons` build the geometry on these.
//!
//! The arithmetic follows the original's `long` arithmetic exactly, including that a division
//! truncates toward zero and a length is the truncated square root, because the path finder's
//! tolerances are written in those terms. Coordinates up to about a thousand million each way
//! are safe; products of coordinates are taken in 128 bits where the original could overflow.

use std::ops::{Add, Div, Mul, Sub};

/// A point, or a vector between two points.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Default)]
pub struct Point {
    pub x: i64,
    pub y: i64,
}

/// A closed polygon: its corners in order, the last joined back to the first.
pub type Polygon = Vec<Point>;

/// Several polygons that together bound a region: outlines, and the holes in them.
pub type Polygons = Vec<Polygon>;

impl Point {
    pub const fn new(x: i64, y: i64) -> Self {
        Self { x, y }
    }

    pub fn length_squared(self) -> i64 {
        self.x
            .wrapping_mul(self.x)
            .wrapping_add(self.y.wrapping_mul(self.y))
    }

    /// The length, truncated to a whole number.
    pub fn length(self) -> i64 {
        // `as` truncates toward zero, as the original's cast does.
        (self.length_squared() as f64).sqrt() as i64
    }

    pub fn dot(self, other: Point) -> i64 {
        self.x
            .wrapping_mul(other.x)
            .wrapping_add(self.y.wrapping_mul(other.y))
    }

    /// The vector turned a quarter turn counter-clockwise.
    pub fn perpendicular_left(self) -> Point {
        Point::new(-self.y, self.x)
    }
}

impl Add for Point {
    type Output = Point;
    fn add(self, other: Point) -> Point {
        Point::new(self.x + other.x, self.y + other.y)
    }
}

impl Sub for Point {
    type Output = Point;
    fn sub(self, other: Point) -> Point {
        Point::new(self.x - other.x, self.y - other.y)
    }
}

impl Mul<i64> for Point {
    type Output = Point;
    fn mul(self, scale: i64) -> Point {
        Point::new(self.x.wrapping_mul(scale), self.y.wrapping_mul(scale))
    }
}

impl Div<i64> for Point {
    type Output = Point;
    /// Each coordinate divided, truncating toward zero.
    fn div(self, divisor: i64) -> Point {
        Point::new(self.x / divisor, self.y / divisor)
    }
}

/// An axis-aligned rectangle.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Rect {
    pub min_x: i64,
    pub min_y: i64,
    pub max_x: i64,
    pub max_y: i64,
}

impl Rect {
    pub const fn new(min_x: i64, min_y: i64, max_x: i64, max_y: i64) -> Self {
        Self {
            min_x,
            min_y,
            max_x,
            max_y,
        }
    }

    pub fn width(&self) -> i64 {
        self.max_x - self.min_x
    }

    pub fn height(&self) -> i64 {
        self.max_y - self.min_y
    }

    /// The rectangle as a counter-clockwise polygon.
    pub fn to_polygon(&self) -> Polygon {
        vec![
            Point::new(self.min_x, self.min_y),
            Point::new(self.max_x, self.min_y),
            Point::new(self.max_x, self.max_y),
            Point::new(self.min_x, self.max_y),
        ]
    }

    fn include(&mut self, other: Rect) {
        self.min_x = self.min_x.min(other.min_x);
        self.min_y = self.min_y.min(other.min_y);
        self.max_x = self.max_x.max(other.max_x);
        self.max_y = self.max_y.max(other.max_y);
    }
}

/// The rectangle around one polygon; the origin for a polygon with no points.
pub fn polygon_bounds(polygon: &[Point]) -> Rect {
    let Some(first) = polygon.first() else {
        return Rect::default();
    };
    let mut bounds = Rect::new(first.x, first.y, first.x, first.y);
    for point in &polygon[1..] {
        bounds.include(Rect::new(point.x, point.y, point.x, point.y));
    }
    bounds
}

/// The rectangle around several polygons. As in the original, a polygon with no points counts
/// as a point at the origin; with no polygons at all the rectangle is inside out.
pub fn polygons_bounds(polygons: &[Polygon]) -> Rect {
    let mut bounds = Rect::new(i64::MAX, i64::MAX, i64::MIN, i64::MIN);
    for polygon in polygons {
        bounds.include(polygon_bounds(polygon));
    }
    bounds
}

/// Reads polygons from the text form the original's tests and debug dumps use:
/// `x:0, y:0,x:10, y:0,x:10, y:10,|x:2, y:2,...|`, each polygon ended by `|`. Points may also
/// carry `z:` and `width:` values, which are skipped.
pub fn polygons_from_string(text: &str) -> Polygons {
    text.split('|')
        .map(polygon_from_string)
        .filter(|polygon| !polygon.is_empty())
        .collect()
}

fn polygon_from_string(text: &str) -> Polygon {
    let mut polygon = Polygon::new();
    let mut x: Option<i64> = None;
    for element in text.split(',') {
        let Some((name, value)) = element.split_once(':') else {
            continue;
        };
        // The original reads each number as a double and truncates it.
        let Ok(number) = value.trim().parse::<f64>() else {
            continue;
        };
        match name.trim() {
            "x" => x = Some(number as i64),
            "y" => {
                if let Some(x) = x.take() {
                    polygon.push(Point::new(x, number as i64));
                }
            }
            _ => {}
        }
    }
    polygon
}

/// Writes polygons in the form [`polygons_from_string`] reads.
pub fn polygons_to_string(polygons: &[Polygon]) -> String {
    let mut text = String::new();
    for polygon in polygons {
        for point in polygon {
            text.push_str(&format!("x:{}, y:{},", point.x, point.y));
        }
        text.push('|');
    }
    text
}
