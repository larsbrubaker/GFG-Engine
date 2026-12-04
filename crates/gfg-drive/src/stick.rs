//! `FloatingStick`: a touch stick that appears where a thumb lands. A touch that starts inside
//! the stick's zone becomes its centre; dragging away from the centre is the deflection, up to
//! the rim, and dragging past the rim pulls the centre along behind the thumb, so turning back
//! answers at once. Lifting the thumb stops the stick. Only a touch that *starts* in the zone
//! takes the stick: a finger sliding in from elsewhere (a button) never does.
//!
//! Positions are the view's pixels, y up. The zone and the rim are fractions of the view (the
//! rim of its shorter side), so one setting fits a phone held upright and a desktop window. The
//! view passes every frame's touches to `update`, a held mouse button among them as one more
//! touch, so a desktop can try the stick too.

use serde::{Deserialize, Serialize};

use crate::intent::MoveIntent;

/// A rectangle as fractions of the view, 0 to 1 from its left and bottom edges.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Zone {
    pub left: f64,
    pub bottom: f64,
    pub right: f64,
    pub top: f64,
}

impl Zone {
    /// Whether the view's pixel `(x, y)` lies in this zone of a view `width` by `height`.
    pub fn contains(&self, x: f64, y: f64, width: f64, height: f64) -> bool {
        if width <= 0.0 || height <= 0.0 {
            return false;
        }
        let (fx, fy) = (x / width, y / height);
        fx >= self.left && fx <= self.right && fy >= self.bottom && fy <= self.top
    }
}

/// How the stick is laid out and how it answers.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StickSettings {
    /// Where a touch must start to take the stick.
    pub zone: Zone,
    /// The rim's distance from the centre, as a fraction of the view's shorter side.
    pub radius: f64,
    /// Deflection under this fraction of the rim is standing still.
    pub dead_zone: f64,
}

impl StickSettings {
    /// A refusal in words when a setting cannot work.
    pub fn check(&self) -> Result<(), String> {
        let z = self.zone;
        let fractions = [z.left, z.bottom, z.right, z.top];
        if fractions.iter().any(|f| !(0.0..=1.0).contains(f)) {
            return Err("the stick's zone must lie within the view (fractions 0 to 1)".into());
        }
        if z.left >= z.right || z.bottom >= z.top {
            return Err(
                "the stick's zone must have a left below its right and a bottom below its top"
                    .into(),
            );
        }
        if !(self.radius > 0.0 && self.radius <= 0.5) {
            return Err("the stick's radius must be above 0 and at most half the view".into());
        }
        if !(0.0..0.9).contains(&self.dead_zone) {
            return Err("the stick's dead zone must be from 0 up to 0.9".into());
        }
        Ok(())
    }
}

/// Where the stick is drawn while held: its centre and the knob under the thumb, in the view's
/// pixels, and the rim's radius in pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StickPose {
    pub centre: (f64, f64),
    pub knob: (f64, f64),
    pub radius: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Held {
    id: u64,
    centre: (f64, f64),
    thumb: (f64, f64),
}

/// A floating touch stick (see the module header).
#[derive(Clone, Debug, PartialEq)]
pub struct FloatingStick {
    settings: StickSettings,
    held: Option<Held>,
    /// The touches seen last update, so a touch is new only on its first frame.
    seen: Vec<u64>,
    /// The rim in pixels at the last update.
    radius_px: f64,
}

impl FloatingStick {
    /// A stick nobody is touching.
    pub fn new(settings: StickSettings) -> FloatingStick {
        FloatingStick {
            settings,
            held: None,
            seen: Vec::new(),
            radius_px: 1.0,
        }
    }

    /// The settings it was made with.
    pub fn settings(&self) -> &StickSettings {
        &self.settings
    }

    /// This frame's touches, `(id, x, y)` in the view's pixels (y up), for a view `width` by
    /// `height`. Call it every frame, with no touches when none are down.
    pub fn update(&mut self, touches: &[(u64, f64, f64)], width: f64, height: f64) {
        self.radius_px = (self.settings.radius * width.min(height)).max(1.0);
        if let Some(held) = self.held {
            match touches.iter().find(|t| t.0 == held.id) {
                Some(&(_, x, y)) => self.drag(x, y),
                None => self.held = None,
            }
        }
        if self.held.is_none() {
            let started = touches.iter().find(|(id, x, y)| {
                !self.seen.contains(id) && self.settings.zone.contains(*x, *y, width, height)
            });
            if let Some(&(id, x, y)) = started {
                self.held = Some(Held {
                    id,
                    centre: (x, y),
                    thumb: (x, y),
                });
            }
        }
        self.seen.clear();
        self.seen.extend(touches.iter().map(|t| t.0));
    }

    /// Lets go, whatever is held (the view lost the pointer).
    pub fn release(&mut self) {
        self.held = None;
        self.seen.clear();
    }

    fn drag(&mut self, x: f64, y: f64) {
        let r = self.radius_px;
        if let Some(held) = self.held.as_mut() {
            held.thumb = (x, y);
            let (dx, dy) = (x - held.centre.0, y - held.centre.1);
            let len = (dx * dx + dy * dy).sqrt();
            if len > r {
                // Past the rim the centre trails the thumb at the rim's distance.
                held.centre = (x - dx / len * r, y - dy / len * r);
            }
        }
    }

    /// What the stick asks for now: up the screen is north.
    pub fn intent(&self) -> MoveIntent {
        match self.held {
            None => MoveIntent::ZERO,
            Some(h) => MoveIntent::from_axes(
                (h.thumb.0 - h.centre.0) / self.radius_px,
                (h.thumb.1 - h.centre.1) / self.radius_px,
                self.settings.dead_zone,
            ),
        }
    }

    /// Where to draw it, while a thumb holds it.
    pub fn pose(&self) -> Option<StickPose> {
        self.held.map(|h| StickPose {
            centre: h.centre,
            knob: h.thumb,
            radius: self.radius_px,
        })
    }
}
