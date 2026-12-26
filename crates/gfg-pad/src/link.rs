//! One socket to the relay, looked after from `poll`: opened again when it is lost, after a wait
//! that grows from a quarter second to five, unless the relay said not to come back.

use crate::wire::{News, Wire};

/// How a link stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// Not there yet, or lost and trying again.
    Opening,
    Open,
    /// This end was opened somewhere else.
    Elsewhere,
    /// Every seat is taken.
    Full,
    /// The room is another game's.
    Taken,
    /// The game gave this seat up.
    LetGo,
}

impl State {
    /// What a close code says, when it says to stay away.
    fn closed(code: u16) -> Option<State> {
        match code {
            4001 => Some(State::Elsewhere),
            4002 => Some(State::Full),
            4003 => Some(State::Taken),
            4004 => Some(State::LetGo),
            _ => None,
        }
    }
}

/// Seconds between questions that keep the socket open and time it, and how long an answer may
/// take before the socket is given up: a phone that changes networks is told nothing.
const ASK: f64 = 2.0;
const DEAF: f64 = 6.0;

pub struct Link {
    address: String,
    wire: Option<Wire>,
    state: State,
    failures: u32,
    retry_at: f64,
    asked: Option<f64>,
    ask_at: f64,
    round_trip: Option<f64>,
}

impl Link {
    pub fn new(address: String) -> Link {
        Link {
            address,
            wire: None,
            state: State::Opening,
            failures: 0,
            retry_at: 0.0,
            asked: None,
            ask_at: 0.0,
            round_trip: None,
        }
    }

    pub fn state(&self) -> State {
        self.state
    }

    pub fn round_trip(&self) -> Option<f64> {
        self.round_trip
    }

    /// The frames that came since the last call, and whether the socket was lost after them.
    pub fn poll(&mut self, now: f64) -> (Vec<Vec<u8>>, bool) {
        let mut frames = Vec::new();
        let Some(wire) = &mut self.wire else {
            if self.state == State::Opening && now >= self.retry_at {
                self.wire = Some(Wire::open(&self.address));
                // A socket that never opens is given up like one that never answers.
                self.asked = Some(now);
            }
            return (frames, false);
        };
        let mut over = None;
        for news in wire.news() {
            match news {
                News::Open => {
                    self.state = State::Open;
                    self.failures = 0;
                    self.asked = None;
                    self.ask_at = now;
                }
                News::Frame(f) => frames.push(f),
                News::Answer => {
                    self.round_trip = self.asked.take().map(|then| now - then);
                    self.ask_at = now + ASK;
                }
                News::Closed(code) => over = Some(code),
            }
        }
        if over.is_none() && self.asked.is_some_and(|then| now - then > DEAF) {
            over = Some(1006);
        }
        if let Some(code) = over {
            self.wire = None;
            self.round_trip = None;
            self.asked = None;
            self.state = State::closed(code).unwrap_or(State::Opening);
            self.retry_at = now + wait(self.failures);
            self.failures += 1;
            return (frames, true);
        }
        if self.state == State::Open && self.asked.is_none() && now >= self.ask_at {
            if let Some(wire) = &mut self.wire {
                wire.ask();
            }
            self.asked = Some(now);
        }
        (frames, false)
    }

    /// Sends one frame. False if there is nowhere to send it.
    pub fn send(&mut self, frame: &[u8]) -> bool {
        match &mut self.wire {
            Some(wire) if self.state == State::Open => {
                wire.send(frame);
                true
            }
            _ => false,
        }
    }
}

/// Seconds to wait after losing a socket that had been lost `failures` times in a row before.
fn wait(failures: u32) -> f64 {
    (0.25 * f64::from(1u32 << failures.min(5))).min(5.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waits_longer_each_time_up_to_five_seconds() {
        let waits: Vec<f64> = (0..7).map(wait).collect();
        assert_eq!(waits, [0.25, 0.5, 1.0, 2.0, 4.0, 5.0, 5.0]);
        assert_eq!(wait(u32::MAX), 5.0);
    }

    #[test]
    fn a_relay_that_is_not_there_is_tried_again() {
        // Port 9 on this machine: nothing listens, so it is refused at once.
        let mut link = Link::new("ws://127.0.0.1:9/api/pads/ABC234?role=host&key=k".into());
        let start = std::time::Instant::now();
        let mut lost = 0;
        while lost < 2 && start.elapsed().as_secs() < 5 {
            lost += u32::from(link.poll(start.elapsed().as_secs_f64()).1);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(lost, 2);
        assert_eq!(link.state(), State::Opening);
        assert!(!link.send(&[0]));
    }
}
