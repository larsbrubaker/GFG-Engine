//! `Rng`: a simulation's seeded generator, its only source of chance, so a world replayed from
//! the same seed and commands rolls the same numbers on every machine. SplitMix64: one `u64` of
//! state. (XRPG's `xrpg_core::rng` is this generator; it moves here so every game shares it.)

/// SplitMix64: one `u64` of state, the same sequence on every machine.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Rng {
    state: u64,
}

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    /// Where the sequence stands: `Rng::new` of it rolls on exactly as this one would, which is
    /// what a saved game keeps.
    pub fn state(&self) -> u64 {
        self.state
    }

    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// A whole number in `0..bound`; 0 when `bound` is 0. The slight bias of the modulo does not
    /// matter for a stroll or a damage roll, and keeping it simple keeps it identical everywhere.
    pub fn below(&mut self, bound: u32) -> u32 {
        if bound == 0 {
            return 0;
        }
        (self.next_u64() % bound as u64) as u32
    }

    /// A whole number in `low..=high` (either order).
    pub fn range(&mut self, low: i32, high: i32) -> i32 {
        let (low, high) = if low <= high {
            (low, high)
        } else {
            (high, low)
        };
        let span = (high as i64 - low as i64 + 1) as u32;
        (low as i64 + self.below(span) as i64) as i32
    }

    /// A number in `0.0..1.0`: the top 53 bits as a fraction, exact on every machine.
    pub fn unit(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 * (1.0 / (1u64 << 53) as f64)
    }

    /// A number in `low..high`.
    pub fn between(&mut self, low: f64, high: f64) -> f64 {
        low + (high - low) * self.unit()
    }
}
