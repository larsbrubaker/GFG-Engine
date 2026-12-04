//! `HeldDirections`: the direction keys held down, as an intent. The view maps its keys (WASD,
//! the arrows) to `Direction`s; opposite keys cancel, and two at right angles walk the diagonal
//! at full speed, never faster.

use crate::intent::MoveIntent;

/// A compass direction a key walks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    North,
    South,
    East,
    West,
}

impl Direction {
    /// The direction a letter key walks on WASD (either case); None for any other letter.
    pub fn of_wasd(c: char) -> Option<Direction> {
        match c.to_ascii_lowercase() {
            'w' => Some(Direction::North),
            's' => Some(Direction::South),
            'd' => Some(Direction::East),
            'a' => Some(Direction::West),
            _ => None,
        }
    }

    fn index(self) -> usize {
        match self {
            Direction::North => 0,
            Direction::South => 1,
            Direction::East => 2,
            Direction::West => 3,
        }
    }
}

/// Which direction keys are down. Two keys for one direction (W and Up) count once each, so
/// releasing one while the other is held keeps walking.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HeldDirections {
    held: [u8; 4],
}

impl HeldDirections {
    /// A key for `direction` went down.
    pub fn press(&mut self, direction: Direction) {
        let n = &mut self.held[direction.index()];
        *n = n.saturating_add(1);
    }

    /// A key for `direction` came up.
    pub fn release(&mut self, direction: Direction) {
        let n = &mut self.held[direction.index()];
        *n = n.saturating_sub(1);
    }

    /// Every key up (the window lost focus, so releases will not arrive).
    pub fn clear(&mut self) {
        self.held = [0; 4];
    }

    /// The intent the held keys make: full speed in the summed direction.
    pub fn intent(&self) -> MoveIntent {
        let on = |d: Direction| -> f64 {
            if self.held[d.index()] > 0 {
                1.0
            } else {
                0.0
            }
        };
        let x = on(Direction::East) - on(Direction::West);
        let y = on(Direction::North) - on(Direction::South);
        let len = (x * x + y * y).sqrt();
        if len == 0.0 {
            MoveIntent::ZERO
        } else {
            MoveIntent::new(x / len, y / len)
        }
    }
}
