//! Friends through a relay: the real `Online` at every end, with gfg-pad's real sockets.

mod tag;

use std::thread;
use std::time::{Duration, Instant};

use gfg_net::kit::{relay, slow_relay};
use gfg_net::online::{invited, Online};
use gfg_net::{Game, Phase};
use tag::{Ask, Push, Tag};

/// A device: its game, and its end of the room.
struct Screen {
    game: Tag,
    online: Online<Tag>,
    /// Its page is hidden: nothing runs.
    asleep: bool,
}

impl Screen {
    fn hosts(site: &str) -> (Screen, String) {
        let mut game = Tag::default();
        let online = Online::open(&mut game, site, "/play/tag/").unwrap();
        let page = online.invitation.page.clone();
        let mut host = Screen {
            game,
            online,
            asleep: false,
        };
        until(&mut [&mut host], "the room", |s| s[0].online.is_open());
        (host, invited(page.split_once('?').unwrap().1).unwrap())
    }

    fn joins(site: &str, room: &str) -> Screen {
        let mut game = Tag::default();
        let online = Online::join(&mut game, site, "/play/tag/", room).unwrap();
        Screen {
            game,
            online,
            asleep: false,
        }
    }

    fn colors(&self) -> Vec<usize> {
        self.game.people.iter().map(|p| p.color).collect()
    }

    fn ask(&mut self, what: Ask) {
        self.online.ask(&mut self.game, what, 0.0);
    }
}

/// Frames for everyone until `done`, as fast as a real screen has them.
fn until(all: &mut [&mut Screen], what: &str, mut done: impl FnMut(&[&mut Screen]) -> bool) {
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    let start = START.get_or_init(Instant::now);
    let from = Instant::now();
    while !done(all) {
        assert!(from.elapsed().as_secs() < 25, "never happened: {what}");
        for s in all.iter_mut().filter(|s| !s.asleep) {
            let now = start.elapsed().as_secs_f64();
            s.online.advance(&mut s.game, 1, now);
        }
        thread::sleep(Duration::from_millis(4));
    }
}

/// A game with a host and two friends, a second in.
fn game(site: &str) -> (Screen, Screen, Screen, String) {
    let (mut host, room) = Screen::hosts(site);
    let mut one = Screen::joins(site, &room);
    until(&mut [&mut host, &mut one], "the first friend", |s| {
        s[1].colors() == [0, 1]
    });
    let mut two = Screen::joins(site, &room);
    let mut all = [&mut host, &mut one, &mut two];
    until(&mut all, "the second friend", |s| {
        s[1..].iter().all(|s| s.colors() == [0, 1, 2])
    });
    all[2].ask(Ask::Go);
    until(&mut all, "the game", |s| {
        s[1..].iter().all(|s| s.game.tick > 60)
    });
    (host, one, two, room)
}

#[test]
fn a_friend_with_the_link_plays_and_chooses_too() {
    let site = relay();
    let (mut host, room) = Screen::hosts(&site);
    let mut friend = Screen::joins(&site, &room);
    assert!(friend.online.notice().is_some());
    let mut both = [&mut host, &mut friend];
    until(&mut both, "the lobby", |s| s[1].colors() == [0, 1]);
    assert!(both[1].online.notice().is_none());
    both[1].ask(Ask::Ice(5));
    until(&mut both, "their choice", |s| s[1].game.start.ice == 5);
    both[1].ask(Ask::Go);
    until(&mut both, "the game", |s| {
        s[1].game.phase() == Phase::Play && s[1].game.games.is_some()
    });
    let run = both[0].game.run();
    both[1].game.hand = Push([0, 90], false);
    // One under way is not a friend's to stop.
    both[1].ask(Ask::Go);
    until(&mut both, "their push at the host's", |s| {
        s[0].game.puck(1).v[1] > 50
    });
    assert_eq!(both[0].game.run(), run);
    drop(friend);
    until(&mut [&mut host], "the friend gone", |s| {
        s[0].game.is_away(1)
    });
    host.ask(Ask::Ice(2));
    until(&mut [&mut host], "a lobby of one", |s| s[0].colors() == [0]);
}

#[test]
fn a_host_who_leaves_hands_it_on_and_may_come_back() {
    let site = relay();
    let (mut host, mut one, mut two, room) = game(&site);
    host.online.leave(&mut host.game);
    let before = one.game.tick;
    until(&mut [&mut one, &mut two], "the game going on", |s| {
        s.iter().all(|s| s.game.tick > before + 90)
    });
    assert!(one.online.is_host() != two.online.is_host());
    assert!(one.game.is_away(0) && one.online.notice().is_none());
    // It wakes, and is a friend with its own puck in the same game. Someone new has another.
    let mut late = Screen::joins(&site, &room);
    let mut all = [&mut host, &mut one, &mut two, &mut late];
    until(&mut all, "all of them", |s| {
        !s[1].game.is_away(0) && s[3].game.role().watching && s[3].game.tick > 60
    });
    assert!(!host.online.is_host());
    assert_eq!(host.game.role().online, Some(0));
    let theirs = late.game.role().online.unwrap();
    assert!(theirs > 2, "the newcomer has the colour of player {theirs}");
}

#[test]
fn a_host_that_only_falls_silent_loses_the_room() {
    let site = relay();
    let (mut host, mut one, mut two, _) = game(&site);
    host.asleep = true;
    let before = one.game.tick;
    let mut all = [&mut host, &mut one, &mut two];
    until(&mut all, "the game going on", |s| {
        s[1..].iter().all(|s| s.game.tick > before + 120)
    });
    all[0].asleep = false;
    until(&mut all, "the first host a friend", |s| {
        !s[0].online.is_host() && !s[1].game.is_away(0)
    });
    assert!(one.online.is_host() != two.online.is_host());
}

/// A friend's page that slept has not heard the host for a while, and that is no reason to take
/// the room from it.
#[test]
fn a_friend_who_wakes_leaves_the_host_be() {
    let site = relay();
    let (mut host, mut one, mut two, _) = game(&site);
    one.asleep = true;
    let before = host.game.tick;
    let mut all = [&mut host, &mut one, &mut two];
    until(&mut all, "a while", |s| s[0].game.tick > before + 700);
    all[1].asleep = false;
    until(&mut all, "all level", |s| {
        s[1].game.tick + 60 > s[0].game.tick && !s[0].game.is_away(1)
    });
    assert!(host.online.is_host() && !one.online.is_host());
}

#[test]
fn a_link_opened_with_nobody_there_opens_the_room() {
    let site = relay();
    let (mut host, room) = Screen::hosts(&site);
    host.asleep = true;
    let mut friend = Screen::joins(&site, &room);
    until(&mut [&mut friend], "a room of their own", |s| {
        s[0].online.is_host() && s[0].online.notice().is_none()
    });
    host.asleep = false;
    let mut both = [&mut host, &mut friend];
    until(&mut both, "both in it", |s| {
        s[0].colors().len() == 2 && s[1].colors() == s[0].colors()
    });
    assert!(!host.online.is_host());
    assert_ne!(host.game.role().online, friend.game.role().online);
}

/// The page was hidden before it had read that the room is its own, and back it reads at once that
/// it was and that it no longer is.
#[test]
fn a_host_gone_before_the_relay_answers_comes_back_to_the_same_room() {
    let site = slow_relay(0, Duration::from_millis(500));
    let (mut host, room) = Screen::hosts(&site);
    host.asleep = true;
    let mut friend = Screen::joins(&site, &room);
    until(&mut [&mut friend], "a room of their own", |s| {
        s[0].online.is_host() && s[0].online.notice().is_none()
    });
    host.asleep = false;
    until(&mut [&mut host, &mut friend], "both in it", |s| {
        s[0].colors().len() == 2 && s[1].colors() == s[0].colors()
    });
    assert!(!host.online.is_host());
}

/// The relay's yes can come after the device has stopped waiting for it, and it takes its seat.
#[test]
fn an_answer_that_comes_too_late_strands_nobody() {
    let site = slow_relay(1, Duration::from_secs(5));
    let (mut host, room) = Screen::hosts(&site);
    let mut friend = Screen::joins(&site, &room);
    let mut both = [&mut host, &mut friend];
    until(&mut both, "the lobby", |s| s[1].colors() == [0, 1]);
    both[0].ask(Ask::Go);
    until(&mut both, "the game", |s| s[1].game.tick > 60);
    drop(host);
    let before = friend.game.tick;
    until(&mut [&mut friend], "the game going on", |s| {
        s[0].online.is_host() && s[0].game.tick > before + 90
    });
    assert_eq!(friend.game.role().online, Some(1));
}

/// A new host knows nobody by their seat yet: whoever comes first could be given the colour, and
/// so the puck, of somebody who only sleeps.
#[test]
fn somebody_new_does_not_get_the_place_of_one_who_sleeps() {
    let site = relay();
    let (host, mut one, mut two, room) = game(&site);
    drop(host);
    two.asleep = true;
    until(&mut [&mut one], "a new host", |s| s[0].online.is_host());
    let mut late = Screen::joins(&site, &room);
    let mut all = [&mut one, &mut two, &mut late];
    until(&mut all, "the newcomer looking on", |s| {
        s[2].game.role().watching && s[2].game.tick > 60
    });
    assert_eq!(all[2].game.role().online, Some(3));
    all[1].asleep = false;
    until(&mut all, "the sleeper back", |s| !s[0].game.is_away(2));
    assert_eq!(two.game.role().online, Some(2));
    assert!(!two.game.role().watching);
}
