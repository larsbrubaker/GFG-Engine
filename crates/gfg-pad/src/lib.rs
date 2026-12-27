//! Phones as controllers for a game on a big screen.
//!
//! The game opens a room (`Host`) and shows `Host::page` as a QR code (`qr`). A phone that scans it
//! opens the game's own page with `?pad=<room>` on it, and the game there opens the other end
//! (`Pad`). Each phone has a seat, 0 to 7, and keeps it when it locks, reloads or loses its signal
//! for a while. Both ends are asked for news once a frame (`poll`) and never wait.
//!
//! A game that each player has a copy of need not end with the device that opened its room:
//! `Host::open_to_friends` lets any end in a seat take the room over when the game is gone
//! (`Pad::claim`). The relay picks one, so there are never two.
//!
//! In between is the relay on the games' site, which passes messages on unread; `frame` is what
//! it speaks, and the platform plan (Docs/PLATFORM.md in the GreatFriendsGames repository,
//! section 5b) is where that is decided.
//!
//! - `room`: room codes, keys and addresses. `keep`: the browser tab's memory of them.
//! - `frame`: the relay's frames, written and read.
//! - `link`: one socket, opened again whenever it is lost; a browser's own, or tungstenite on a
//!   thread. `wire` is that difference.

pub mod frame;
mod keep;
mod link;
pub mod qr;
pub mod room;
#[cfg_attr(target_arch = "wasm32", path = "wire_web.rs")]
#[cfg_attr(not(target_arch = "wasm32"), path = "wire_native.rs")]
mod wire;

pub use link::State;

use frame::{FromHost, FromPad};
use link::Link;

/// How many phones a room seats.
pub const SEATS: usize = 8;

/// News for the game from its room.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Heard {
    /// A phone took this seat, or came back to it.
    Here(usize),
    /// The seat's phone is gone, for now or for good.
    Away(usize),
    /// The seat's phone sent this.
    Said(usize, Vec<u8>),
}

/// Under what names a tab keeps a room and its key.
type Names = (&'static str, &'static str);
const BIG_SCREEN: Names = ("gfg-room", "gfg-room-key");
const FRIENDS: Names = ("gfg-friends-room", "gfg-friends-room-key");

/// The game's end of a room.
pub struct Host {
    link: Link,
    site: String,
    room: String,
    here: [bool; SEATS],
    /// Whether the relay has said that the room is this game's.
    ours: bool,
    /// Whether whoever has a seat may take it over (`open_to_friends`), and whether the relay knows.
    heirs: bool,
    told: bool,
}

impl Host {
    /// Opens a room on the site at `site` (`https://greatfriendsgames.com`): the one this browser
    /// tab had, or a new one. None if there are no random numbers or `site` is not a web address.
    pub fn open(site: &str) -> Option<Host> {
        Host::kept(site, BIG_SCREEN)
    }

    /// Opens a room whose seats may take it over when this end is gone or falls silent. It is never
    /// one that `open` had, or ever will: a room once open to heirs stays so.
    pub fn open_to_friends(site: &str) -> Option<Host> {
        Host::kept(site, FRIENDS)
    }

    fn kept(site: &str, names: Names) -> Option<Host> {
        let room = keep::kept(names.0, room::is_code, room::code)?;
        let key = keep::kept(names.1, room::is_key, room::key)?;
        Host::of(site, &room, &key, names)
    }

    /// Opens a new room of the same kind, for when the one this tab had is somebody else's by now
    /// (`State::Taken`).
    pub fn another(&self) -> Option<Host> {
        let names = if self.heirs { FRIENDS } else { BIG_SCREEN };
        Host::renewed(&self.site, names)
    }

    fn renewed(site: &str, names: Names) -> Option<Host> {
        let room = keep::renew(names.0, room::code)?;
        let key = keep::renew(names.1, room::key)?;
        Host::of(site, &room, &key, names)
    }

    // The four below are Marbles', until it has moved to gfg-net, which needs none of them.

    /// Opens a new room, for when the one this tab had is somebody else's by now (`State::Taken`).
    pub fn open_another(site: &str) -> Option<Host> {
        Host::renewed(site, BIG_SCREEN)
    }

    /// As `open_to_friends`.
    pub fn open_to_all(site: &str) -> Option<Host> {
        Host::open_to_friends(site)
    }

    /// As `open_another`, for a room open to friends.
    pub fn open_another_to_all(site: &str) -> Option<Host> {
        Host::renewed(site, FRIENDS)
    }

    /// Lets whoever has a seat take the room over when this end is gone or falls silent.
    pub fn let_others_in(&mut self) {
        self.heirs = true;
    }

    fn of(site: &str, room: &str, key: &str, names: Names) -> Option<Host> {
        Some(Host {
            link: Link::new(room::socket(site, room, "host", key)?),
            site: site.trim_end_matches('/').to_string(),
            room: room.to_string(),
            here: [false; SEATS],
            ours: false,
            heirs: names == FRIENDS,
            told: false,
        })
    }

    /// Whether the room is this game's: open, and the relay has said so.
    pub fn is_ours(&self) -> bool {
        self.ours && self.state() == State::Open
    }

    pub fn room(&self) -> &str {
        &self.room
    }

    /// The address a phone opens to join, the game's page being at `path` (`/play/some-game/`).
    pub fn page(&self, path: &str) -> String {
        format!("{}{path}?pad={}", self.site, self.room)
    }

    pub fn state(&self) -> State {
        self.link.state()
    }

    /// Whether the seat's phone is in the room now.
    pub fn is_here(&self, seat: usize) -> bool {
        self.here.get(seat) == Some(&true)
    }

    /// What happened since the last call. `now` is any clock's seconds.
    pub fn poll(&mut self, now: f64) -> Vec<Heard> {
        let (frames, lost) = self.link.poll(now);
        let mut news = Vec::new();
        for f in &frames {
            match frame::to_host(f) {
                Some(FromPad::Here(seat)) => {
                    self.here[seat] = true;
                    news.push(Heard::Here(seat));
                }
                Some(FromPad::Away(seat)) => {
                    self.here[seat] = false;
                    news.push(Heard::Away(seat));
                }
                Some(FromPad::Yours) => self.ours = true,
                Some(FromPad::Said(seat, body)) => news.push(Heard::Said(seat, body.to_vec())),
                None => {}
            }
        }
        if lost {
            (self.ours, self.told) = (false, false);
            // Nobody can be heard until the socket is back and says who is there.
            for (seat, here) in self.here.iter_mut().enumerate() {
                if std::mem::take(here) {
                    news.push(Heard::Away(seat));
                }
            }
        }
        if self.heirs && !self.told {
            self.told = self.link.send(&frame::HEIRS);
        }
        news
    }

    /// Sends the seat's phone `body` (at most `frame::MOST_TO_PAD` bytes). Of the moment: lost if
    /// the phone is not there.
    pub fn say(&mut self, seat: usize, body: &[u8]) {
        if self.is_here(seat) {
            self.link.send(&frame::say(seat as u8, body));
        }
    }

    /// Gives up a seat; its phone, if there, is told to leave.
    pub fn let_go(&mut self, seat: usize) {
        self.link.send(&[1, seat as u8]);
        if let Some(here) = self.here.get_mut(seat) {
            *here = false;
        }
    }
}

/// A phone's end of a room.
pub struct Pad {
    link: Link,
    site: String,
    room: String,
    key: String,
    seat: Option<usize>,
    host: bool,
}

impl Pad {
    /// Joins the room on the site at `site`, in the seat this browser tab had there if it had one.
    /// None if `room` is not a room code.
    pub fn join(site: &str, room: &str) -> Option<Pad> {
        if !room::is_code(room) {
            return None;
        }
        let key = keep::kept("gfg-pad-key", room::is_key, room::key)?;
        let link = Link::new(room::socket(site, room, "pad", &key)?);
        Some(Pad {
            link,
            site: site.to_string(),
            room: room.to_string(),
            key,
            seat: None,
            host: false,
        })
    }

    pub fn state(&self) -> State {
        self.link.state()
    }

    pub fn seat(&self) -> Option<usize> {
        self.seat
    }

    /// Whether the game can be heard: this phone is in the room, and so is it.
    pub fn is_heard(&self) -> bool {
        self.host && self.link.state() == State::Open
    }

    /// Asks for the room, its game being gone. The answer is the relay's: `Host::is_ours`, or
    /// `State::Taken` if the game is there after all or somebody else was first. This end keeps
    /// its seat until then, and is of no use after.
    pub fn claim(&self) -> Option<Host> {
        Host::of(&self.site, &self.room, &self.key, FRIENDS)
    }

    /// Seconds the last question took to the relay and back.
    pub fn round_trip(&self) -> Option<f64> {
        self.link.round_trip()
    }

    /// What the game sent since the last call. `now` is any clock's seconds.
    pub fn poll(&mut self, now: f64) -> Vec<Vec<u8>> {
        let (frames, lost) = self.link.poll(now);
        if lost {
            self.host = false;
        }
        let mut said = Vec::new();
        for f in &frames {
            match frame::to_pad(f) {
                Some(FromHost::Seated { seat, host }) => {
                    self.seat = Some(seat);
                    self.host = host;
                }
                Some(FromHost::Host(here)) => self.host = here,
                Some(FromHost::Said(body)) => said.push(body.to_vec()),
                None => {}
            }
        }
        said
    }

    /// Sends the game `body` (at most `frame::MOST_TO_HOST` bytes). False if it could not go.
    pub fn say(&mut self, body: &[u8]) -> bool {
        self.is_heard() && self.link.send(&frame::said(body))
    }
}

/// The room code in a page's address, if this page was opened as a controller.
pub fn invited(search: &str) -> Option<String> {
    search
        .trim_start_matches('?')
        .split('&')
        .find_map(|p| p.strip_prefix("pad="))
        .map(str::to_ascii_uppercase)
        .filter(|c| room::is_code(c))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_invitation_is_read_from_the_address() {
        assert_eq!(invited("?pad=ABC234").as_deref(), Some("ABC234"));
        assert_eq!(invited("?webgl&pad=abc234").as_deref(), Some("ABC234"));
        for none in ["", "?pad=", "?pad=ABC10O", "?notpad=ABC234"] {
            assert_eq!(invited(none), None, "{none}");
        }
    }
}
