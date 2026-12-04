//! `FixedTicks`: the simulation moves in fixed ticks, whatever the frame rate. Each frame hands
//! over the time it took; whole ticks are run, and the rest carries to the next frame. A frame
//! after a long stall (a tab in the background) runs at most `max_per_frame` ticks and drops
//! the rest, so the game never lurches through seconds it missed.

/// Counts fixed ticks out of frame times.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FixedTicks {
    tick: f64,
    carry: f64,
    max_per_frame: u32,
}

impl FixedTicks {
    /// Ticks of `tick` seconds (above 0), at most `max_per_frame` in one frame (at least 1).
    pub fn new(tick: f64, max_per_frame: u32) -> FixedTicks {
        FixedTicks {
            tick: if tick > 0.0 && tick.is_finite() {
                tick
            } else {
                1.0 / 60.0
            },
            carry: 0.0,
            max_per_frame: max_per_frame.max(1),
        }
    }

    /// One tick's length in seconds.
    pub fn tick(&self) -> f64 {
        self.tick
    }

    /// How many ticks to run for a frame that took `elapsed` seconds.
    pub fn advance(&mut self, elapsed: f64) -> u32 {
        if elapsed.is_finite() && elapsed > 0.0 {
            self.carry += elapsed;
        }
        let mut n = 0;
        while self.carry >= self.tick && n < self.max_per_frame {
            self.carry -= self.tick;
            n += 1;
        }
        if n == self.max_per_frame && self.carry >= self.tick {
            self.carry = 0.0;
        }
        n
    }

    /// How far into the next tick the frame is, 0 to 1, for drawing between two ticks.
    pub fn alpha(&self) -> f64 {
        (self.carry / self.tick).clamp(0.0, 1.0)
    }
}
