//! `Pace`: how many pixels a device can draw in time, found out by watching its frames. It starts
//! with what its kind of screen deserves and gives some up whenever two seconds running are slow;
//! it never asks for them back, or the picture would keep changing. Unless giving them up did not
//! help: then something else sets the pace (a phone saving its battery shows 30 frames a second
//! whatever is drawn), and it has them back for good.

/// Frames further apart than this are slow: under 50 a second.
const SLOW: f32 = 0.0202;
/// Longer than this is not the drawing but a page put away or a level being built.
const GAP: f32 = 0.25;
/// The first seconds, while shaders are built and everything is new.
const SETTLE: f32 = 1.5;
/// How much is given up at a time, and the least that is left.
const STEP: f32 = 0.85;
const LEAST: f32 = 0.35;
/// Steps to try before asking whether they helped, and what helping is: frames this much closer.
const TRIES: u32 = 3;
const HELPED: f32 = 0.93;
/// The finest a phone's picture is drawn: pixels to a point of the page (its screen has up to 4,
/// smaller than anyone sees in something that moves).
const FINEST: f32 = 2.0;

#[derive(Clone, Debug)]
pub struct Pace {
    share: f32,
    settling: f32,
    seconds: f32,
    frames: u32,
    slow: u32,
    /// The share and the time a frame took when it last helped, and the steps since.
    before: Option<(f32, f32)>,
    steps: u32,
    /// Fewer pixels are no help here.
    done: bool,
}

impl Pace {
    /// For a phone whose screen has `scale` pixels to a point.
    pub fn phone(scale: f32) -> Pace {
        Pace::from(FINEST / scale.max(FINEST))
    }

    /// For a computer: every pixel, if it can.
    pub fn full() -> Pace {
        Pace::from(1.0)
    }

    fn from(share: f32) -> Pace {
        Pace {
            share,
            settling: SETTLE,
            seconds: 0.0,
            frames: 0,
            slow: 0,
            before: None,
            steps: 0,
            done: false,
        }
    }

    /// For `Quality::share`.
    pub fn share(&self) -> f32 {
        self.share
    }

    /// Another frame, `dt` seconds after the one before.
    pub fn frame(&mut self, dt: f32) {
        if self.done {
            return;
        }
        if dt > GAP {
            (self.seconds, self.frames, self.slow) = (0.0, 0, 0);
            return;
        }
        if self.settling > 0.0 {
            self.settling -= dt;
            return;
        }
        self.seconds += dt;
        self.frames += 1;
        if self.seconds < 1.0 {
            return;
        }
        let took = self.seconds / self.frames as f32;
        let slow = took > SLOW;
        self.slow = if slow { self.slow + 1 } else { 0 };
        if !slow {
            // That was enough. Being slow again later, as a phone that warms up is, is a new case.
            (self.before, self.steps) = (None, 0);
        }
        (self.seconds, self.frames) = (0.0, 0);
        if self.slow >= 2 {
            self.slow = 0;
            self.give_up(took);
        }
    }

    fn give_up(&mut self, took: f32) {
        let (share, was) = *self.before.get_or_insert((self.share, took));
        if took < was * HELPED {
            (self.before, self.steps) = (Some((self.share, took)), 0);
        } else if self.steps == TRIES {
            (self.share, self.done) = (share, true);
            return;
        }
        self.steps += 1;
        self.share = (self.share * STEP).max(LEAST);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(pace: &mut Pace, seconds: f32, dt: f32) {
        for _ in 0..(seconds / dt) as usize {
            pace.frame(dt);
        }
    }

    #[test]
    fn it_gives_up_pixels_until_it_keeps_up_and_no_more() {
        let mut pace = Pace::phone(3.5);
        let first = pace.share();
        assert!((first - 2.0 / 3.5).abs() < 1e-6);
        // Work that takes 30 ms at first, and less with fewer pixels.
        for _ in 0..2000 {
            let took = 0.030 * (pace.share() / first).powi(2);
            pace.frame(took.max(1.0 / 60.0));
        }
        let settled = pace.share();
        assert!(settled < first && settled > LEAST, "{settled}");
        run(&mut pace, 20.0, 1.0 / 60.0);
        assert_eq!(pace.share(), settled);
    }

    #[test]
    fn a_stumble_or_a_page_put_away_costs_nothing() {
        let mut pace = Pace::full();
        run(&mut pace, 5.0, 1.0 / 60.0);
        run(&mut pace, 1.0, 0.03);
        run(&mut pace, 3.0, 1.0 / 60.0);
        for _ in 0..50 {
            pace.frame(3.0);
        }
        assert_eq!(pace.share(), 1.0);
    }

    #[test]
    fn it_keeps_its_pixels_where_they_are_not_what_is_slow() {
        let mut pace = Pace::phone(3.0);
        let first = pace.share();
        run(&mut pace, 5.0, 1.0 / 30.0);
        assert!(pace.share() < first, "it tries");
        run(&mut pace, 60.0, 1.0 / 30.0);
        assert_eq!(pace.share(), first);
    }

    #[test]
    fn a_phone_that_slowly_gets_warm_keeps_up_all_the_way() {
        let mut pace = Pace::phone(3.0);
        let first = pace.share();
        let mut seconds = 0.0;
        while seconds < 600.0 {
            // At full pixels 14 ms of work, growing to 62.
            let full = 0.014 + seconds * 0.000_08;
            let took = full * (pace.share() / first).powi(2);
            let before = pace.share();
            pace.frame(took.max(1.0 / 60.0));
            assert!(pace.share() <= before, "{seconds}");
            seconds += took.max(1.0 / 60.0);
        }
        assert!(pace.share() < first * 0.6);
    }

    #[test]
    fn it_gets_there_on_a_screen_that_only_shows_whole_steps() {
        // 30 ms of work shows as every second refresh until it fits in one.
        let mut pace = Pace::full();
        let work = |share: f32| 0.030 * share.powi(2);
        for _ in 0..3000 {
            pace.frame((work(pace.share()) * 60.0).ceil() / 60.0);
        }
        assert!(work(pace.share()) < 1.0 / 60.0, "{}", pace.share());
    }

    #[test]
    fn there_is_always_a_picture() {
        let mut pace = Pace::full();
        for _ in 0..3000 {
            let took = 0.2 * pace.share().powi(2);
            pace.frame(took);
        }
        assert_eq!(pace.share(), LEAST);
        assert_eq!(Pace::phone(1.0).share(), 1.0);
    }
}
