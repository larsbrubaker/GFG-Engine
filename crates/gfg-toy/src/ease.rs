//! Timings with some spring in them. `t` runs from 0 to 1 and may be given past either end.

/// Overshoots and settles: something popping into place.
pub fn pop(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0) - 1.0;
    let back = 2.2;
    1.0 + (back + 1.0) * t * t * t + back * t * t
}

/// Lands and rings like a struck spring.
pub fn spring(t: f32) -> f32 {
    if t <= 0.0 {
        return 0.0;
    }
    if t >= 1.0 {
        return 1.0;
    }
    1.0 - (-6.5 * t).exp() * (t * 15.0).cos()
}

/// Falls and bounces twice.
pub fn bounce(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let hop = |t: f32, from: f32, add: f32| 7.5625 * (t - from) * (t - from) + add;
    if t < 1.0 / 2.75 {
        hop(t, 0.0, 0.0)
    } else if t < 2.0 / 2.75 {
        hop(t, 1.5 / 2.75, 0.75)
    } else if t < 2.5 / 2.75 {
        hop(t, 2.25 / 2.75, 0.9375)
    } else {
        hop(t, 2.625 / 2.75, 0.984375)
    }
}

/// Slow, fast, slow.
pub fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// 1 at the start, gone by the end, quickly at first: a flash.
pub fn flash(t: f32) -> f32 {
    (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_timing_starts_at_nothing_and_ends_in_place() {
        for f in [pop, spring, bounce, smooth] {
            assert!(f(0.0).abs() < 1e-5 && (f(1.0) - 1.0).abs() < 1e-5);
            assert!(f(-1.0).abs() < 1e-5 && (f(2.0) - 1.0).abs() < 1e-5);
        }
        assert!(pop(0.7) > 1.0, "it overshoots");
    }
}
