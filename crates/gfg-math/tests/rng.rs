//! The seeded generator: the same seed rolls the same numbers, each in its range, and the
//! sequence is SplitMix64's.

use gfg_math::Rng;

#[test]
fn the_generator_rolls_the_same_numbers_from_the_same_seed_and_stays_in_range() {
    let mut a = Rng::new(42);
    let mut b = Rng::new(a.state());
    for _ in 0..1000 {
        let (x, y) = (a.unit(), b.unit());
        assert_eq!(x.to_bits(), y.to_bits());
        assert!((0.0..1.0).contains(&x));
        assert!((-3.0..5.0).contains(&a.between(-3.0, 5.0)));
        b.between(-3.0, 5.0);
        assert!(a.below(7) < 7);
        b.below(7);
    }
    // SplitMix64's first output from seed 0 (the published reference value).
    assert_eq!(Rng::new(0).next_u64(), 0xe220_a839_7b1d_cdaf);
}
