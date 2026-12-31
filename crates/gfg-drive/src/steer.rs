//! `Steering`: a phone's three ways to steer, giving one answer, so the game never knows which was
//! used: a push as the screen shows it (x right, y up, no longer than 1) and whether the button is
//! held. Players differ in which they like, so a game asks each of them.
//!
//! - **Tilt**: leaning the phone pushes. However it is held as play begins (`level`) counts as
//!   level, until a tap on what shows its lean (`dial`) says it is as it is held then. Touching
//!   anywhere else is the button.
//! - **Swipe**: the screen is a trackball. A swipe pushes, and fades for a moment after the finger
//!   lifts. The button is a circle.
//! - **Stick**: a `FloatingStick` appears under a thumb. The button is the same circle, or with none
//!   given the screen's right side.
//!
//! Touches and sizes are the view's pixels, y up, as `FloatingStick` has them.

use crate::intent::MoveIntent;
use crate::stick::{FloatingStick, StickPose, StickSettings, Zone};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Steer {
    Tilt,
    Swipe,
    Stick,
}

impl Steer {
    pub const ALL: [Steer; 3] = [Steer::Tilt, Steer::Swipe, Steer::Stick];
}

/// Degrees of lean for a full push, and those that count as level.
const TILT_FULL: f64 = 16.0;
const TILT_LEVEL: f64 = 1.2;
/// A reading this many degrees from the last is the sensor's angles flipping over near upright,
/// not a hand; it is ignored unless it lasts.
const TILT_FLIP: f64 = 60.0;
const TILT_FLIP_FRAMES: u32 = 30;

/// Swiping this many of the view's shorter side a second is a full push.
const SWIPE_FULL: f64 = 1.4;
/// Seconds a swipe takes to fade: under a finger, and once it has lifted.
const SWIPE_HELD: f64 = 0.08;
const SWIPE_FREE: f64 = 0.35;

/// With no circle for a button, the stick's half and the button's meet here.
const HALVES: f64 = 0.6;

/// A round button: its middle and radius, in the view's pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Circle {
    pub x: f64,
    pub y: f64,
    pub r: f64,
}

impl Circle {
    /// Whether a finger that came down here meant this: a little outside still does.
    fn takes(&self, x: f64, y: f64) -> bool {
        (x - self.x).hypot(y - self.y) < self.r * 1.35
    }
}

/// How the phone leans from what counts as level, for showing a player where that is: x right and y
/// up the screen, 1 being as far as a push goes, and no longer.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Lean {
    pub x: f64,
    pub y: f64,
    /// 1 where nothing is pushed, fading to 0 a little past it, so a hand held at the edge does not
    /// make a light flicker.
    pub level: f64,
}

impl Lean {
    /// Of a phone leaning `x` and `y` degrees from level.
    pub fn of(x: f64, y: f64) -> Lean {
        let long = x.hypot(y);
        let k = 1.0 / long.max(TILT_FULL);
        Lean {
            x: x * k,
            y: y * k,
            level: (2.0 - long / TILT_LEVEL).clamp(0.0, 1.0),
        }
    }
}

type Touch = (u64, f64, f64);

pub struct Steering {
    /// Where a player who tilts is shown how the phone leans, if they are: a finger that comes down
    /// there says the phone is level as it is held now, and is not the button.
    pub dial: Option<Circle>,
    steer: Steer,
    /// Fingers seen last time, and those of them holding the button.
    seen: Vec<u64>,
    pressing: Vec<u64>,
    /// The finger on the dial that `read` has answered, until it lifts.
    tapped: Option<Touch>,
    stick: FloatingStick,
    /// The swiping finger where it was, and the push it has given.
    swiping: Option<Touch>,
    swipe: (f64, f64),
    /// The lean that counts as level, the last good reading, and how long readings have
    /// disagreed with it.
    level: Option<(f64, f64)>,
    lean: Option<(f64, f64)>,
    flipped: u32,
}

impl Steering {
    pub fn new(steer: Steer) -> Steering {
        Steering {
            dial: None,
            steer,
            seen: Vec::new(),
            pressing: Vec::new(),
            tapped: None,
            stick: FloatingStick::new(StickSettings {
                zone: Zone {
                    left: 0.0,
                    bottom: 0.0,
                    right: 1.0,
                    top: 1.0,
                },
                radius: 0.15,
                dead_zone: 0.08,
            }),
            swiping: None,
            swipe: (0.0, 0.0),
            level: None,
            lean: None,
            flipped: 0,
        }
    }

    pub fn steer(&self) -> Steer {
        self.steer
    }

    /// Nothing is held, and the phone is level as it is held now: play begins.
    pub fn let_go(&mut self) {
        self.stick.release();
        self.pressing.clear();
        self.swiping = None;
        self.swipe = (0.0, 0.0);
        self.level = None;
    }

    /// The phone is level as it is held now, whatever else it is doing.
    pub fn level(&mut self) {
        self.level = None;
    }

    /// Where the stick is, while a thumb holds it.
    pub fn stick(&self) -> Option<StickPose> {
        self.stick.pose()
    }

    /// Whether tilt is wanted and no reading has ever come.
    pub fn tilt_silent(&self) -> bool {
        self.steer == Steer::Tilt && self.lean.is_none()
    }

    /// How the phone leans now, while tilt steers.
    pub fn lean(&self) -> Option<Lean> {
        let (now, level) = (self.lean?, self.level?);
        (self.steer == Steer::Tilt).then(|| Lean::of(now.0 - level.0, now.1 - level.1))
    }

    /// A finger came down here: true if it was on the dial, and the phone is level as it is now.
    /// `read` looks for itself, but a quick tap can be over before it does: call this from the
    /// tap's own event too. That event may come late, as the finger lifts or slides: one that
    /// `read` has answered changes nothing more.
    pub fn tap(&mut self, x: f64, y: f64) -> bool {
        let answered = self.tapped.take();
        if answered.is_some_and(|t| (x - t.1).hypot(y - t.2) < 2.0) {
            return true;
        }
        self.land(x, y)
    }

    fn land(&mut self, x: f64, y: f64) -> bool {
        // Not `lean()`: just after a tap nothing is level until the next reading.
        let tilts = self.steer == Steer::Tilt && self.lean.is_some();
        let on = tilts && self.dial.is_some_and(|dial| dial.takes(x, y));
        if on {
            self.level = None;
        }
        on
    }

    /// The push and the button now, `dt` seconds after the last call. `touches` are the fingers
    /// down in a view of `size`; `tilt` is the phone's lean in degrees, toward the screen's right
    /// and bottom edges.
    pub fn read(
        &mut self,
        touches: &[Touch],
        tilt: Option<(f64, f64)>,
        size: (f64, f64),
        button: Option<Circle>,
        dt: f64,
    ) -> (MoveIntent, bool) {
        for (id, x, y) in touches {
            if self.seen.contains(id) {
                continue;
            }
            if self.land(*x, *y) {
                self.tapped = Some((*id, *x, *y));
                continue;
            }
            let presses = match (self.steer, button) {
                (Steer::Tilt, _) => true,
                (_, Some(circle)) => circle.takes(*x, *y),
                (_, None) => *x > size.0 * HALVES,
            };
            if presses {
                self.pressing.push(*id);
            }
        }
        self.pressing
            .retain(|id| touches.iter().any(|t| t.0 == *id));
        self.tapped = (self.tapped).filter(|tapped| touches.iter().any(|t| t.0 == tapped.0));
        self.seen = touches.iter().map(|t| t.0).collect();
        let pressing = &self.pressing;
        let free: Vec<Touch> = (touches.iter().copied())
            .filter(|t| !pressing.contains(&t.0))
            .collect();
        let push = match self.steer {
            Steer::Tilt => tilt.map_or(MoveIntent::default(), |lean| self.tilt(lean)),
            Steer::Swipe => self.swipe(&free, size, dt.max(1e-3)),
            Steer::Stick => {
                self.stick.update(&free, size.0, size.1);
                self.stick.intent()
            }
        };
        (push, !self.pressing.is_empty())
    }

    fn tilt(&mut self, (x, y): (f64, f64)) -> MoveIntent {
        // y up the screen.
        let mut now = (x, -y);
        if let Some(last) = self.lean {
            if (now.0 - last.0).abs().max((now.1 - last.1).abs()) > TILT_FLIP {
                self.flipped += 1;
                if self.flipped < TILT_FLIP_FRAMES {
                    now = last;
                } else {
                    // It is held another way now.
                    self.level = None;
                }
            }
        }
        if self.lean != Some(now) {
            self.flipped = 0;
        }
        self.lean = Some(now);
        let level = *self.level.get_or_insert(now);
        let lean = (now.0 - level.0, now.1 - level.1);
        let long = lean.0.hypot(lean.1);
        let past = ((long - TILT_LEVEL) / (TILT_FULL - TILT_LEVEL)).clamp(0.0, 1.0);
        let k = past / long.max(1e-9);
        MoveIntent {
            x: lean.0 * k,
            y: lean.1 * k,
        }
    }

    fn swipe(&mut self, free: &[Touch], size: (f64, f64), dt: f64) -> MoveIntent {
        let held = self
            .swiping
            .and_then(|s| free.iter().find(|f| f.0 == s.0).map(|f| (s, *f)));
        if let Some((was, now)) = held {
            let full = size.0.min(size.1).max(1.0) * SWIPE_FULL * dt;
            let k = 1.0 - (-dt / SWIPE_HELD).exp();
            self.swipe.0 += ((now.1 - was.1) / full - self.swipe.0) * k;
            self.swipe.1 += ((now.2 - was.2) / full - self.swipe.1) * k;
            self.swiping = Some(now);
        } else {
            self.swiping = free.first().copied();
            let k = (-dt / SWIPE_FREE).exp();
            self.swipe = (self.swipe.0 * k, self.swipe.1 * k);
        }
        let (x, y) = self.swipe;
        let k = 1.0 / x.hypot(y).max(1.0);
        MoveIntent { x: x * k, y: y * k }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: (f64, f64) = (800.0, 400.0);
    const DT: f64 = 1.0 / 60.0;
    const BUTTON: Circle = Circle {
        x: 700.0,
        y: 100.0,
        r: 60.0,
    };

    fn lean(s: &mut Steering, x: f64, y: f64) -> (f64, f64) {
        let push = s.read(&[], Some((x, y)), SIZE, None, DT).0;
        (push.x, push.y)
    }

    fn near(a: (f64, f64), b: (f64, f64)) -> bool {
        (a.0 - b.0).hypot(a.1 - b.1) < 1e-6
    }

    #[test]
    fn tilt_is_measured_from_how_the_phone_was_held() {
        let mut s = Steering::new(Steer::Tilt);
        assert!(s.tilt_silent());
        // Held leaning 40 degrees back.
        assert_eq!(lean(&mut s, 0.0, 40.0), (0.0, 0.0));
        assert!(!s.tilt_silent());
        assert!(near(lean(&mut s, 20.0, 40.0), (1.0, 0.0)));
        // Toward the bottom edge is down the screen.
        assert!(near(lean(&mut s, 0.0, 60.0), (0.0, -1.0)));
        // A flip of the sensor's angles moves nothing.
        assert!(near(lean(&mut s, 0.0, -140.0), (0.0, -1.0)));
        // A finger anywhere is the button.
        assert!(s.read(&[(1, 9.0, 9.0)], None, SIZE, Some(BUTTON), DT).1);
        // Level again, however it is held now.
        s.level();
        assert_eq!(lean(&mut s, 0.0, 55.0), (0.0, 0.0));
    }

    #[test]
    fn a_lean_shows_where_level_is() {
        let mut s = Steering::new(Steer::Tilt);
        assert_eq!(s.lean(), None);
        lean(&mut s, 5.0, 40.0);
        let shown = |s: &Steering| s.lean().map(|l| ((l.x, l.y), l.level)).unwrap();
        assert_eq!(shown(&s), ((0.0, 0.0), 1.0));
        // Too little to push, and yet it shows.
        assert_eq!(lean(&mut s, 5.0, 41.0), (0.0, 0.0));
        assert!(near(shown(&s).0, (0.0, -1.0 / 16.0)) && shown(&s).1 == 1.0);
        lean(&mut s, 13.0, 40.0);
        assert!(near(shown(&s).0, (0.5, 0.0)) && shown(&s).1 == 0.0);
        lean(&mut s, 6.8, 40.0);
        assert!((shown(&s).1 - 0.5).abs() < 1e-6);
        lean(&mut s, 45.0, 40.0);
        assert!(near(shown(&s).0, (1.0, 0.0)));
        // However it is held as play begins is level again.
        s.let_go();
        assert_eq!(s.lean(), None);
        lean(&mut s, 45.0, 40.0);
        assert_eq!(shown(&s), ((0.0, 0.0), 1.0));
        assert_eq!(Steering::new(Steer::Stick).lean(), None);
    }

    #[test]
    fn a_reading_that_stays_flipped_becomes_level() {
        let mut s = Steering::new(Steer::Tilt);
        lean(&mut s, 0.0, 40.0);
        let mut push = (1.0, 1.0);
        for _ in 0..TILT_FLIP_FRAMES + 1 {
            push = lean(&mut s, 0.0, -140.0);
        }
        assert_eq!(push, (0.0, 0.0));
        assert!(lean(&mut s, 20.0, -140.0).0 > 0.9);
    }

    #[test]
    fn one_thumb_steers_while_the_other_presses() {
        for (button, press) in [(None, (700.0, 300.0)), (Some(BUTTON), (690.0, 90.0))] {
            let mut s = Steering::new(Steer::Stick);
            s.read(&[(1, 100.0, 100.0)], None, SIZE, button, DT);
            let both = [(1, 100.0, 180.0), (2, press.0, press.1)];
            let (push, pressed) = s.read(&both, None, SIZE, button, DT);
            assert!(push.y > 0.9 && push.x.abs() < 1e-3 && pressed, "{push:?}");
            let (push, pressed) = s.read(&[], None, SIZE, button, DT);
            assert!(push == MoveIntent::default() && !pressed);
        }
    }

    #[test]
    fn a_swipe_pushes_and_fades() {
        let mut s = Steering::new(Steer::Swipe);
        let button = Some(BUTTON);
        for i in 0..12 {
            let finger = (1, 200.0 + 15.0 * f64::from(i), 200.0);
            s.read(&[finger], None, SIZE, button, DT);
        }
        let (push, pressed) = s.read(&[], None, SIZE, button, DT);
        assert!(push.x > 0.7 && !pressed, "{push:?}");
        for _ in 0..90 {
            s.read(&[], None, SIZE, button, DT);
        }
        assert!(s.read(&[], None, SIZE, button, DT).0.x < 0.05);
        // On the button, it is not a swipe.
        assert!(s.read(&[(2, 700.0, 100.0)], None, SIZE, button, DT).1);
        let slid = s.read(&[(2, 500.0, 100.0)], None, SIZE, button, DT);
        assert!(slid.1 && slid.0.x.abs() < 0.05);
    }

    #[test]
    fn a_tap_on_the_dial_makes_level_what_it_is_now() {
        let dial = (100.0, 100.0);
        let mut s = Steering::new(Steer::Tilt);
        s.dial = Some(Circle {
            x: dial.0,
            y: dial.1,
            r: 30.0,
        });
        lean(&mut s, 0.0, 40.0);
        assert!(lean(&mut s, 12.0, 40.0).0 > 0.5);
        // While another finger holds the button, which it goes on doing.
        let now = Some((12.0, 40.0));
        let held = (1, 500.0, 300.0);
        assert!(s.read(&[held], now, SIZE, None, DT).1);
        let both = [held, (2, dial.0, dial.1)];
        let (push, button) = s.read(&both, now, SIZE, None, DT);
        assert!(push == MoveIntent::default() && button);
        // Alone it presses nothing, and leaning on under it steers: it was one tap.
        let tap = [(2, dial.0, dial.1)];
        let (push, button) = s.read(&tap, Some((24.0, 40.0)), SIZE, None, DT);
        assert!(push.x > 0.5 && !button);

        // That finger lifted, one too quick for `read` to see.
        assert!(lean(&mut s, 24.0, 40.0).0 > 0.5);
        assert!(s.tap(dial.0, dial.1) && !s.tap(500.0, 300.0));
        assert_eq!(lean(&mut s, 24.0, 40.0), (0.0, 0.0));

        // Its event, coming as the finger lifts, does not level it a second time.
        let finger = [(7, dial.0, dial.1)];
        let held = |s: &mut Steering, x: f64| s.read(&finger, Some((x, 40.0)), SIZE, None, DT);
        s.read(&[], Some((24.0, 40.0)), SIZE, None, DT);
        held(&mut s, 24.0);
        assert!(held(&mut s, 32.0).0.x > 0.3);
        assert!(s.tap(dial.0, dial.1));
        assert!(lean(&mut s, 32.0, 40.0).0 > 0.3);
        // Two that land together, or one whose event came first, never press.
        let two = [(8, dial.0, dial.1), (9, dial.0 + 1.0, dial.1)];
        assert!(!s.read(&two, Some((32.0, 40.0)), SIZE, None, DT).1);
        s.read(&[], Some((32.0, 40.0)), SIZE, None, DT);
        assert!(s.tap(dial.0, dial.1));
        assert!(!held(&mut s, 32.0).1);

        // Nobody who swipes or drags is shown one.
        let mut s = Steering::new(Steer::Stick);
        s.dial = Some(BUTTON);
        assert!(
            s.read(&[(1, BUTTON.x, BUTTON.y)], None, SIZE, Some(BUTTON), DT)
                .1
        );
    }
}
