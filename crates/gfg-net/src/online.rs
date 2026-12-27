//! Playing with friends on their own screens, over the internet: the room they meet in, through
//! gfg-pad's relay, whichever end this device is. What is said and what comes of it is `friend`
//! and `hosting`.
//!
//! An invitation is the game's page with `?friend=<room>` on it. A friend's device speaks first
//! and says which build of the game it is, so a phone that is only a controller for this screen's
//! last game is never taken for a player.
//!
//! The room is open to its friends: when the host leaves, or is not heard from, they ask the relay
//! for the room one after another, and it gives it to one of them. The rest say who they are, and
//! the game goes on. A host that was only away finds the room taken, and is a friend from then on.

use gfg_pad::qr::QrCode;
use gfg_pad::{Heard, Host, Pad, State, SEATS};
use web_time::{SystemTime, UNIX_EPOCH};

use crate::friend::{ForFriend, ForHost, Friend, Standing};
use crate::hosting::Hosting;
use crate::words::Has;
use crate::{build, Game, Phase, HZ, MOST};

/// Seconds between a friend's greetings while the host has not answered, and between asking again
/// for what was missed.
const GREET: f64 = 2.5;
const AGAIN: f64 = 1.0;
/// Seconds without a word from the host before somebody goes on in its place: once the room says
/// it is gone, which may only be a connection that blinked, and while it is still there but silent,
/// as a locked phone is. The relay gives the room away after two.
const LEFT: f64 = 2.0;
const SILENT: f64 = 2.3;
/// Seconds between one friend asking for the room and the next, so that they do not all ask.
const APART: f64 = 0.3;
/// Seconds a friend waits for the relay's answer, and before asking again after a no.
const ANSWER: f64 = 4.0;
const REFUSED: f64 = 1.5;

/// A few large words in place of the game, and why.
pub type Notice = (&'static str, &'static str);

/// What everyone in a room can hand on to one more friend.
pub struct Invitation {
    /// What a phone's camera reads to join, and the same address to send.
    pub code: QrCode,
    pub page: String,
}

impl Invitation {
    pub fn to(site: &str, path: &str, room: &str) -> Option<Invitation> {
        let page = format!("{}{path}?friend={room}", site.trim_end_matches('/'));
        Some(Invitation {
            code: QrCode::encode(&page).ok()?,
            page,
        })
    }
}

/// The host's end of the room.
struct Hosts<G: Game> {
    host: Host,
    hosting: Hosting<G>,
    colors: Colors,
    /// Whether the room was this device's at some time: if it is not now, another has it.
    had: bool,
}

/// A friend's end of it.
struct Joins<G: Game> {
    pad: Pad,
    friend: Friend<G>,
    /// When it last greeted the host, and last heard a word from it.
    greeted: f64,
    heard: f64,
    /// Asking for the room, the host being gone, since when; and not to be asked again before.
    claim: Option<(Host, f64)>,
    patient: f64,
    /// Whether it ever asked: a yes that comes too late costs it its seat.
    asked: bool,
}

impl<G: Game> Joins<G> {
    fn new(pad: Pad, friend: Friend<G>) -> Joins<G> {
        Joins {
            pad,
            friend,
            greeted: f64::NEG_INFINITY,
            heard: f64::NAN,
            claim: None,
            patient: f64::NEG_INFINITY,
            asked: false,
        }
    }

    /// Takes in what the room has to say.
    fn listen(&mut self, game: &mut G, now: f64) {
        let said = self.pad.poll(now);
        if !self.pad.is_heard() {
            // What it has of the game it keeps: the host may be back with the same one.
            self.greeted = f64::NEG_INFINITY;
        }
        if !said.is_empty() || self.pad.state() != State::Open || self.heard.is_nan() {
            self.heard = now;
        }
        let moved = self.friend.has_moved();
        for what in said.iter().filter_map(|b| ForFriend::<G>::read(b)) {
            self.friend.told(game, what);
        }
        if self.friend.has_moved() && !moved {
            // The new host waits to hear who this is.
            self.greeted = f64::NEG_INFINITY;
        }
    }

    /// Whether it is this device's turn to go on in the host's place.
    fn is_next(&self, now: f64) -> bool {
        // With its own connection gone it cannot tell.
        if self.pad.state() != State::Open || now < self.patient {
            return false;
        }
        let Some(turn) = self.friend.turn_to_host() else {
            return false;
        };
        let quiet = now - self.heard;
        match self.pad.is_heard() {
            true => quiet > SILENT + APART * turn as f64,
            false => self.friend.is_named() || quiet > LEFT + APART * turn as f64,
        }
    }

    /// The room, once it is this device's, with the news it opened with.
    fn claims(&mut self, now: f64) -> Option<(Host, Vec<Heard>)> {
        if let Some((mut host, since)) = self.claim.take() {
            let news = host.poll(now);
            if host.is_ours() {
                return Some((host, news));
            }
            if host.state() == State::Taken || now - since > ANSWER {
                self.patient = now + REFUSED;
            } else {
                self.claim = Some((host, since));
            }
        } else if self.is_next(now) {
            self.claim = self.pad.claim().map(|host| (host, now));
            self.asked = true;
        }
        None
    }

    /// The relay said yes after this device had stopped waiting, which took its seat: it needs a
    /// new one. What it has of the game it keeps.
    fn is_unseated(&self) -> bool {
        self.asked && self.claim.is_none() && self.pad.state() == State::LetGo
    }

    /// Runs a frame of `ticks` ticks.
    fn advance(&mut self, game: &mut G, ticks: u32, now: f64) -> G::Sound {
        if let Some(has) = self.friend.wants() {
            let missed = self.friend.is_missing() && has != Has::Nothing;
            let wait = if missed { AGAIN } else { GREET };
            let hi = ForHost::<G>::Hi(build::<G>(), self.friend.color(), has);
            if now - self.greeted > wait && self.pad.say(&hi.bytes()) {
                self.greeted = now;
                self.friend.asked();
            }
        }
        game.wait(ticks as f32 / HZ as f32);
        let sound = self.friend.run_on(game, ticks);
        for what in self.friend.say(game) {
            self.pad.say(&what.bytes());
        }
        sound
    }

    fn notice(&self) -> Option<Notice> {
        let friend = &self.friend;
        let heard = self.pad.is_heard();
        if let Some(n) = friend.count() {
            return Some(counted(n.into()));
        }
        let goes_on = friend.turn_to_host().is_some();
        match friend.standing {
            Standing::Playing | Standing::Watching if friend.is_stuck() && goes_on => {
                Some(("HOLD ON", "Finding out who goes on with the game"))
            }
            Standing::Playing | Standing::Watching if friend.is_stuck() && !heard => {
                Some(("WAITING", "Your friend's game must be open on their screen"))
            }
            Standing::Playing | Standing::Watching if friend.is_stuck() => {
                Some(("WAITING", "Your friend's game has gone quiet"))
            }
            Standing::Playing | Standing::Watching => None,
            Standing::Joining if heard => Some(("JOINING", "Finding your friend's game")),
            Standing::Joining => {
                Some(("JOINING", "Your friend's game must be open on their screen"))
            }
            Standing::Waiting => Some(("YOU ARE IN", "You play from the next game on")),
            Standing::Full => Some(("ROOM FULL", "Every place in it is taken")),
            Standing::Foreign => {
                Some(("NEW VERSION", "Both of you: load this page again to get it"))
            }
        }
    }
}

/// What to say while a new host listens (0) or counts.
fn counted(n: u32) -> Notice {
    let word = ["HOLD ON", "1", "2", "3"][n.min(3) as usize];
    (word, "The host has left. The game goes on")
}

enum End<G: Game> {
    Host(Box<Hosts<G>>),
    Friend(Box<Joins<G>>),
}

/// Which colour each seat of the room plays. The room gives out all its seats before it gives one
/// again, so someone who comes by two links, or a phone that left long ago, has one for nothing.
struct Colors {
    /// The host's own.
    own: usize,
    /// How many there are.
    places: usize,
    of: [Option<usize>; SEATS],
}

impl Colors {
    fn new(own: usize, places: usize) -> Colors {
        Colors {
            own,
            places: places.min(MOST),
            of: [None; SEATS],
        }
    }

    /// The colour of whoever is in this seat: their own, or the one they `had`, or a free one, or
    /// else one whose player is gone; and whether it is what they were before.
    ///
    /// One that somebody `plays` in the game now on is the last to be given to anyone else: they
    /// may be on their way back. While a new host is still hearing who is there (`moving`), it is
    /// not given at all.
    fn give(
        &mut self,
        seat: usize,
        had: Option<usize>,
        is_here: impl Fn(usize) -> bool,
        plays: impl Fn(usize) -> bool,
        moving: bool,
    ) -> Option<(usize, bool)> {
        if let Some(color) = self.of[seat] {
            return Some((color, true));
        }
        let own = self.own;
        let free = |c: &usize| *c != own && self.seat(*c).is_none();
        let gone = |c: &usize| *c != own && self.seat(*c).is_some_and(|s| !is_here(s));
        // The first host's colour is the last to be given: they may be back for it.
        let each = || (1..self.places).chain([0]);
        let color = had
            .filter(|c| *c < self.places && (free(c) || gone(c)))
            .or_else(|| each().find(|c| free(c) && !plays(*c)))
            .or_else(|| each().find(|c| gone(c) && !plays(*c)))
            .or_else(|| each().find(|c| !moving && free(c)))
            .or_else(|| each().find(|c| !moving && gone(c)))?;
        if let Some(gone) = self.seat(color) {
            self.of[gone] = None;
        }
        self.of[seat] = Some(color);
        Some((color, had == Some(color)))
    }

    fn seat(&self, color: usize) -> Option<usize> {
        self.of.iter().position(|c| *c == Some(color))
    }
}

impl<G: Game> Hosts<G> {
    fn new(host: Host, hosting: Hosting<G>, own: usize) -> Hosts<G> {
        Hosts {
            host,
            hosting,
            colors: Colors::new(own, G::PLACES),
            had: false,
        }
    }

    /// Runs a frame of `ticks` ticks, with what the room had to say.
    fn advance(&mut self, game: &mut G, news: Vec<Heard>, ticks: u32, now: f64) -> G::Sound {
        let (host, hosting, colors) = (&mut self.host, &mut self.hosting, &mut self.colors);
        self.had |= host.is_ours();
        let mut asked = Vec::new();
        // One answer each, however many greetings waited while this page was hidden.
        let mut greeted = [None; SEATS];
        for news in news {
            match news {
                // They say who they are first. If this is a new host they must be asked.
                Heard::Here(seat) | Heard::Away(seat) => {
                    greeted[seat] = None;
                    if let Some(color) = colors.of[seat] {
                        hosting.went(color);
                    }
                    if let Some(hello) = hosting.is_new() {
                        host.say(seat, &hello.bytes());
                    }
                }
                Heard::Said(seat, bytes) => match ForHost::<G>::read(&bytes) {
                    Some(ForHost::<G>::Hi(theirs, had, has)) if theirs == build::<G>() => {
                        greeted[seat] = Some((had, has));
                    }
                    Some(ForHost::<G>::Hi(..)) => {
                        host.say(seat, &ForFriend::<G>::Foreign.bytes());
                    }
                    Some(ForHost::<G>::Hands(hands)) => {
                        if let Some(color) = colors.of[seat] {
                            hosting.heard(game, color, &hands);
                        }
                    }
                    Some(ForHost::<G>::Ticks { run, from, turns }) => {
                        hosting.given(game, run, from, turns);
                    }
                    // Anyone may start the next game; one under way is the host's to stop.
                    Some(ForHost::<G>::Ask(what)) => {
                        let color = colors.of[seat].filter(|_| game.phase() != Phase::Play);
                        asked.extend(color.zip(Some(what)));
                    }
                    // A controller from this screen's last game takes a friend's place.
                    None if G::is_controller(&bytes) => host.let_go(seat),
                    None => {}
                },
            }
        }
        let playing = match game.phase() {
            Phase::Lobby => Vec::new(),
            _ => game.players(),
        };
        let moving = hosting.count().is_some();
        for (seat, greeting) in greeted.into_iter().enumerate() {
            let Some((had, has)) = greeting else { continue };
            let plays = |c: usize| playing.iter().any(|p| p.color == c);
            match colors.give(seat, had, |s| host.is_here(s), plays, moving) {
                Some((color, true)) => hosting.came(game, color, has),
                // What they have is of a game they were another colour in.
                Some((color, false)) => hosting.came(game, color, Has::Nothing),
                None => host.say(seat, &ForFriend::<G>::Full.bytes()),
            }
        }
        game.frame();
        let run = hosting.may_run(game, ticks);
        if hosting.count().is_none() {
            for (color, what) in asked {
                game.ask(color, &what, &hosting.colors(), now);
            }
            hosting.gather(game);
            game.between(ticks as f32 / HZ as f32, &hosting.colors());
        }
        let mut sound = G::Sound::default();
        for _ in 0..run {
            game.tick(&mut sound);
        }
        if game.role().watching {
            game.look_on();
        }
        for (color, what) in hosting.tell(game, ticks) {
            if let Some(seat) = colors.seat(color) {
                host.say(seat, &what.bytes());
            }
        }
        sound
    }
}

/// One device's end of a game with friends.
pub struct Online<G: Game> {
    end: End<G>,
    pub invitation: Invitation,
    site: String,
    path: String,
    room: String,
}

/// The room in a page's address, if a friend sent it.
pub fn invited(search: &str) -> Option<String> {
    let rest = search.trim_start_matches('?');
    let room = rest.split('&').find_map(|p| p.strip_prefix("friend="))?;
    let room = room.to_ascii_uppercase();
    gfg_pad::room::is_code(&room).then_some(room)
}

impl<G: Game> Online<G> {
    /// Opens a room on the site at `site`, where this game's page is at `path`, and has `game`
    /// wait in its lobby.
    pub fn open(game: &mut G, site: &str, path: &str) -> Option<Online<G>> {
        let online = Online::hosting(Host::open_to_friends(site)?, site, path)?;
        let role = game.role_mut();
        role.become_host(0);
        role.notes.clear();
        game.lobby(&[0]);
        Some(online)
    }

    fn hosting(host: Host, site: &str, path: &str) -> Option<Online<G>> {
        let room = host.room().to_string();
        Some(Online {
            invitation: Invitation::to(site, path, &room)?,
            end: End::Host(Box::new(Hosts::new(host, Hosting::new(id(), Some(0)), 0))),
            site: site.to_string(),
            path: path.to_string(),
            room,
        })
    }

    /// Joins a friend's room.
    pub fn join(game: &mut G, site: &str, path: &str, room: &str) -> Option<Online<G>> {
        let pad = Pad::join(site, room)?;
        let role = game.role_mut();
        role.follow_host();
        role.online = Some(1);
        Some(Online {
            invitation: Invitation::to(site, path, room)?,
            end: End::Friend(Box::new(Joins::new(pad, Friend::default()))),
            site: site.to_string(),
            path: path.to_string(),
            room: room.to_string(),
        })
    }

    pub fn is_host(&self) -> bool {
        matches!(self.end, End::Host(..))
    }

    /// Whether others can find the room now.
    pub fn is_open(&self) -> bool {
        match &self.end {
            End::Host(hosts) => hosts.host.state() == State::Open,
            End::Friend(joins) => joins.pad.is_heard(),
        }
    }

    /// What to say in place of the game while there is none to show.
    pub fn notice(&self) -> Option<Notice> {
        match &self.end {
            End::Host(hosts) => hosts.hosting.count().map(counted),
            End::Friend(joins) => joins.notice(),
        }
    }

    /// Runs a frame of `ticks` ticks. `now` is any clock's seconds.
    pub fn advance(&mut self, game: &mut G, ticks: u32, now: f64) -> G::Sound {
        let news = self.change_hands(game, now);
        match &mut self.end {
            End::Host(hosts) => hosts.advance(game, news, ticks, now),
            End::Friend(joins) => joins.advance(game, ticks, now),
        }
    }

    /// The room may be another device's by now, or this one's; and what is new in it if it is.
    fn change_hands(&mut self, game: &mut G, now: f64) -> Vec<Heard> {
        match &mut self.end {
            End::Host(hosts) => {
                let news = hosts.host.poll(now);
                if hosts.host.state() != State::Taken {
                    return news;
                }
                if hosts.had {
                    // This page was away, and the game went on without it.
                    self.step_back(game);
                } else if let Some(host) = hosts.host.another() {
                    // The room this tab once had is somebody else's.
                    if let Some(new) = Online::hosting(host, &self.site, &self.path) {
                        *self = new;
                    }
                }
                Vec::new()
            }
            End::Friend(joins) => {
                // First: after a sleep there is much to hear, and the host is not gone.
                joins.listen(game, now);
                if joins.is_unseated() {
                    if let Some(pad) = Pad::join(&self.site, &self.room) {
                        joins.pad = pad;
                        joins.asked = false;
                    }
                }
                let Some((host, news)) = joins.claims(now) else {
                    return Vec::new();
                };
                let own = joins.friend.color().unwrap_or(0);
                let hosting = std::mem::take(&mut joins.friend).take_over(game, id());
                self.end = End::Host(Box::new(Hosts::new(host, hosting, own)));
                news
            }
        }
    }

    /// This device is a friend in the room it was the host of.
    fn step_back(&mut self, game: &mut G) {
        let Some(pad) = Pad::join(&self.site, &self.room) else {
            return;
        };
        let own = game.role().online.unwrap_or(0);
        game.role_mut().follow_host();
        self.end = End::Friend(Box::new(Joins::new(pad, Friend::back(own))));
    }

    /// This device is about to go, or to sleep. If it is the host and somebody follows the game,
    /// they go on with it, and this one is a friend if it ever comes back.
    pub fn leave(&mut self, game: &mut G) {
        let End::Host(hosts) = &mut self.end else {
            return;
        };
        let heir = hosts.hosting.heir();
        let Some(seat) = heir.and_then(|c| hosts.colors.seat(c)) else {
            return;
        };
        for (color, what) in hosts.hosting.tell(game, 0) {
            if let Some(seat) = hosts.colors.seat(color) {
                hosts.host.say(seat, &what.bytes());
            }
        }
        hosts.host.say(seat, &ForFriend::<G>::Heir.bytes());
        self.step_back(game);
    }

    /// Something that is for everyone: the host does it, a friend asks.
    pub fn ask(&mut self, game: &mut G, what: G::Ask, now: f64) {
        match &mut self.end {
            End::Host(hosts) => {
                let own = hosts.colors.own;
                if hosts.hosting.count().is_none() {
                    game.ask(own, &what, &hosts.hosting.colors(), now);
                }
            }
            End::Friend(joins) => {
                joins.pad.say(&ForHost::<G>::Ask(what).bytes());
            }
        }
    }
}

/// A number no other host is likely to have.
pub fn id() -> u16 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    now.map_or(0, |d| (d.as_micros() >> 4) as u16)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nobody(_: usize) -> bool {
        false
    }

    #[test]
    fn a_seat_left_behind_is_not_a_player() {
        let give = |colors: &mut Colors, seat, had| colors.give(seat, had, |_| true, nobody, false);
        let mut colors = Colors::new(0, 8);
        // One friend, by eight links one after another.
        for seat in 0..SEATS {
            let given = colors.give(seat, None, |s| s == seat, nobody, false);
            assert!(given.is_some(), "{seat}");
        }
        // Seven who stay fill it, and each keeps their own.
        let mut colors = Colors::new(0, 8);
        let given: Vec<_> = (0..7).map(|s| give(&mut colors, s, None)).collect();
        assert_eq!(given, (1..8).map(|c| Some((c, false))).collect::<Vec<_>>());
        assert_eq!(give(&mut colors, 7, None), None);
        assert_eq!(give(&mut colors, 3, None), Some((4, true)));
        assert_eq!((colors.seat(4), colors.seat(0)), (Some(3), None));
        // The third player is the host by now: everyone keeps the colour they had, the first host
        // too, and what somebody here has is nobody else's.
        let mut colors = Colors::new(3, 8);
        assert_eq!(give(&mut colors, 5, Some(6)), Some((6, true)));
        assert_eq!(give(&mut colors, 1, Some(6)), Some((1, false)));
        assert_eq!(give(&mut colors, 2, Some(3)), Some((2, false)));
        assert_eq!(give(&mut colors, 0, Some(0)), Some((0, true)));
        // A game for four has four.
        let mut colors = Colors::new(0, 4);
        let given: Vec<_> = (0..4).map(|s| give(&mut colors, s, Some(7))).collect();
        let three = [Some((1, false)), Some((2, false)), Some((3, false)), None];
        assert_eq!(given, three);
    }

    #[test]
    fn nobody_new_gets_the_colour_of_someone_who_is_playing() {
        // Player 2 is the new host, and 0, 1 and 3 have yet to say who they are.
        let plays = |c: usize| c < 4;
        let mut colors = Colors::new(2, 8);
        let new = colors.give(6, None, |_| true, plays, true);
        assert_eq!(new, Some((4, false)));
        assert_eq!(
            colors.give(1, Some(1), |_| true, plays, true),
            Some((1, true))
        );
        // With no other left they wait until it is known who is back.
        let mut colors = Colors::new(2, 4);
        assert_eq!(colors.give(6, None, |_| true, plays, true), None);
        assert_eq!(
            colors.give(6, None, |_| true, plays, false),
            Some((1, false))
        );
    }

    #[test]
    fn a_friends_invitation_is_not_a_controllers() {
        assert_eq!(invited("?friend=abc234").as_deref(), Some("ABC234"));
        assert_eq!(invited("?webgl&friend=ABC234").as_deref(), Some("ABC234"));
        for none in ["", "?pad=ABC234", "?friend=", "?friend=ABC10O"] {
            assert_eq!(invited(none), None, "{none}");
        }
        let there = Invitation::to("https://a.example/", "/play/a-game/", "ABC234").unwrap();
        assert_eq!(there.page, "https://a.example/play/a-game/?friend=ABC234");
        assert_eq!(gfg_pad::invited("?friend=ABC234"), None);
    }
}
