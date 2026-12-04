//! Plain 2D vector helpers on `[f64; 2]` (x east, y north), written out so every machine does
//! the same arithmetic in the same order (no fused multiply-add).

pub type V2 = [f64; 2];

pub fn sub(a: V2, b: V2) -> V2 {
    [a[0] - b[0], a[1] - b[1]]
}

pub fn add(a: V2, b: V2) -> V2 {
    [a[0] + b[0], a[1] + b[1]]
}

pub fn scale(a: V2, k: f64) -> V2 {
    [a[0] * k, a[1] * k]
}

pub fn dot(a: V2, b: V2) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

pub fn length(a: V2) -> f64 {
    dot(a, a).sqrt()
}

pub fn distance(a: V2, b: V2) -> f64 {
    length(sub(a, b))
}

/// `a` made one long; `fallback` when it has no length.
pub fn unit_or(a: V2, fallback: V2) -> V2 {
    let l = length(a);
    if l > 1e-12 {
        scale(a, 1.0 / l)
    } else {
        fallback
    }
}
