//! `MoveIntent`: where the player wants to go, as a direction on the ground (x east, y north)
//! whose length, 0 to 1, is how hard they push. Every source (stick, keys, pad) makes one, so
//! the walker never knows which hands drove it.

/// A direction on the ground, x east and y north, of length 0 to 1.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MoveIntent {
    /// East, -1 to 1.
    pub x: f64,
    /// North, -1 to 1.
    pub y: f64,
}

impl MoveIntent {
    /// Standing still.
    pub const ZERO: MoveIntent = MoveIntent { x: 0.0, y: 0.0 };

    /// The intent `(x, y)`, cut back to length 1 when longer, keeping its direction. Not finite
    /// components give standing still.
    pub fn new(x: f64, y: f64) -> MoveIntent {
        if !(x.is_finite() && y.is_finite()) {
            return MoveIntent::ZERO;
        }
        let len = (x * x + y * y).sqrt();
        if len > 1.0 {
            MoveIntent {
                x: x / len,
                y: y / len,
            }
        } else {
            MoveIntent { x, y }
        }
    }

    /// From a stick's raw deflection: under `dead_zone` (0 to 1) is standing still, and the rest
    /// is rescaled so the dead zone's edge is 0 and full deflection 1, the direction kept. So a
    /// thumb resting near the centre never creeps, and the slowest walk is still reachable.
    pub fn from_axes(x: f64, y: f64, dead_zone: f64) -> MoveIntent {
        let raw = MoveIntent::new(x, y);
        let len = raw.length();
        let dead = dead_zone.clamp(0.0, 0.99);
        if len <= dead {
            return MoveIntent::ZERO;
        }
        let scaled = (len - dead) / (1.0 - dead);
        MoveIntent::new(raw.x / len * scaled, raw.y / len * scaled)
    }

    /// How hard the player pushes, 0 to 1.
    pub fn length(self) -> f64 {
        (self.x * self.x + self.y * self.y).sqrt()
    }

    /// Whether this is standing still.
    pub fn is_zero(self) -> bool {
        self.x == 0.0 && self.y == 0.0
    }
}

/// The first intent that moves, in the order given (the game lists its sources by priority:
/// the touch stick, then the pad, then the keys); standing still when none moves.
pub fn first_moving(sources: &[MoveIntent]) -> MoveIntent {
    sources
        .iter()
        .copied()
        .find(|i| !i.is_zero())
        .unwrap_or(MoveIntent::ZERO)
}
