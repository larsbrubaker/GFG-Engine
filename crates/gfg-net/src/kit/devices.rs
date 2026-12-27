//! Friends' devices: the real games at every end, with a slow and uneven connection in between that
//! is only a queue.

use std::collections::VecDeque;

use crate::friend::{ForFriend, ForHost, Friend, Standing};
use crate::hosting::Hosting;
use crate::{Game, Hand, HZ};

/// Messages under way, each with the tick it lands on, never out of order.
#[derive(Default)]
pub struct Wire {
    under_way: VecDeque<(u32, Vec<u8>)>,
    seed: u32,
    /// Everything sent meanwhile is lost.
    pub dead: bool,
}

impl Wire {
    fn new(seed: usize) -> Wire {
        Wire {
            seed: seed as u32,
            ..Wire::default()
        }
    }

    fn send(&mut self, now: u32, bytes: Vec<u8>) {
        if self.dead {
            return;
        }
        let next = self.seed.wrapping_mul(1_664_525);
        self.seed = next.wrapping_add(1_013_904_223);
        // 50 to 130 ms, and now and then a third of a second.
        let slow = (self.seed >> 16).is_multiple_of(50);
        let late = 3 + (self.seed >> 24) % 6 + if slow { 20 } else { 0 };
        let last = self.under_way.back().map_or(0, |(at, _)| *at);
        self.under_way.push_back((last.max(now + late), bytes));
    }

    fn landed(&mut self, now: u32) -> Vec<Vec<u8>> {
        let here = self.under_way.iter().take_while(|(at, _)| *at <= now);
        let n = here.count();
        self.under_way.drain(..n).map(|(_, b)| b).collect()
    }
}

/// One friend's.
pub struct Device<G: Game> {
    pub color: usize,
    pub friend: Friend<G>,
    pub shown: G,
    pub down: Wire,
    pub up: Wire,
    /// When they last greeted the host.
    asked: Option<u32>,
    /// Whether they have answered the new host.
    told_host: bool,
    /// Their phone is locked.
    pub asleep: bool,
}

/// The host, 0 at first, and friends.
///
/// `H` is a hand as a test says it, if that is not as a message has it.
pub struct Devices<G: Game, H = <G as Game>::Hand> {
    pub now: u32,
    pub host: G,
    pub hosting: Hosting<G>,
    pub friends: Vec<Device<G>>,
    /// Messages the host sent.
    pub told: usize,
    /// Puts a hand on a game's own player.
    put: fn(&mut G, H),
    /// Runs the host's game by a tick: a game that has more to do each frame than `Game::tick`
    /// says so here.
    pub step: fn(&mut G),
}

impl<G: Game, H: Default> Devices<G, H> {
    /// These friends in the lobby of `host`. `put` gives a game's own player their hand, which
    /// `Game::own` then has.
    pub fn new(host: G, colors: &[usize], put: fn(&mut G, H)) -> Devices<G, H> {
        let mut game = Devices {
            now: 0,
            host,
            hosting: Hosting::new(1, Some(0)),
            friends: Vec::new(),
            told: 0,
            put,
            step: |game| {
                game.frame();
                game.tick(&mut G::Sound::default());
            },
        };
        game.host.role_mut().become_host(0);
        game.host.lobby(&[0]);
        for c in colors {
            game.join(*c);
        }
        game.run(140, |_, _| H::default());
        game
    }

    pub fn join(&mut self, color: usize) {
        self.friends.push(Device {
            color,
            friend: Friend::back(color),
            shown: G::default(),
            down: Wire::new(color),
            up: Wire::new(color + 90),
            asked: None,
            told_host: false,
            asleep: false,
        });
    }

    /// Whoever is here asks for this, as the host.
    pub fn ask(&mut self, what: &G::Ask) {
        let here = self.hosting.colors();
        let own = self.host.role().online.unwrap_or(0);
        self.host.ask(own, what, &here, 0.0);
    }

    /// Every device a tick at a time; `hand` gives a colour's hand.
    pub fn run(&mut self, ticks: u32, hand: impl Fn(usize, u32) -> H) {
        for _ in 0..ticks {
            self.now += 1;
            self.host_runs(&hand);
            self.friends_run(&hand);
        }
    }

    fn host_runs(&mut self, hand: &impl Fn(usize, u32) -> H) {
        let (now, host, hosting) = (self.now, &mut self.host, &mut self.hosting);
        for d in &mut self.friends {
            for bytes in d.up.landed(now) {
                match ForHost::<G>::read(&bytes).expect("a friend's") {
                    ForHost::<G>::Hands(h) => hosting.heard(host, d.color, &h),
                    ForHost::<G>::Ticks { run, from, turns } => {
                        hosting.given(host, run, from, turns);
                    }
                    ForHost::<G>::Hi(_, _, has) => hosting.came(host, d.color, has),
                    ForHost::<G>::Ask(_) => {}
                }
            }
        }
        let runs = hosting.may_run(host, 1) == 1;
        if hosting.count().is_none() {
            hosting.gather(host);
            let here = hosting.colors();
            host.between(1.0 / HZ as f32, &here);
        }
        if runs {
            let color = host.role().online.unwrap_or(0);
            if !host.role().watching {
                (self.put)(host, hand(color, now));
            }
            (self.step)(host);
        }
        for (color, what) in hosting.tell(host, 1) {
            self.told += 1;
            if let Some(d) = self.friends.iter_mut().find(|d| d.color == color) {
                d.down.send(now, what.bytes());
            }
        }
    }

    fn friends_run(&mut self, hand: &impl Fn(usize, u32) -> H) {
        let now = self.now;
        for d in self.friends.iter_mut().filter(|d| !d.asleep) {
            for bytes in d.down.landed(now) {
                let what = ForFriend::<G>::read(&bytes).expect("news");
                d.friend.told(&mut d.shown, what);
            }
            if d.friend.standing == Standing::Playing {
                (self.put)(&mut d.shown, hand(d.color, now));
            }
            d.friend.run_on(&mut d.shown, 1);
            let missing = d.friend.is_missing();
            let wait = if missing { HZ } else { HZ * 5 / 2 };
            let late = d.asked.is_none_or(|then| now - then > wait);
            let due = late || d.friend.has_moved() && !d.told_host;
            if let Some(has) = d.friend.wants().filter(|_| due) {
                d.told_host = d.friend.has_moved();
                d.asked = Some(now);
                d.friend.asked();
                d.up.send(now, ForHost::<G>::Hi(0, Some(d.color), has).bytes());
            }
            for what in d.friend.say(&d.shown) {
                d.up.send(now, what.bytes());
            }
        }
    }

    /// The host is gone, with everything still on its way to and from it that has not come by
    /// `late` more ticks, and the friend of this colour goes on in its place.
    pub fn go_on_with(&mut self, color: usize, late: u32) {
        let until = self.now + late;
        let i = self.friends.iter().position(|d| d.color == color);
        let mut next = self.friends.remove(i.expect("a friend of that colour"));
        for d in self.friends.iter_mut().chain([&mut next]) {
            for bytes in d.down.landed(until) {
                let what = ForFriend::<G>::read(&bytes).expect("news");
                d.friend.told(&mut d.shown, what);
            }
            // The relay had sent on all it was ever given, or nothing more comes.
            d.down.under_way.clear();
            d.up.under_way.clear();
        }
        self.hosting = next.friend.take_over(&mut next.shown, 2);
        self.host = next.shown;
        for d in &mut self.friends {
            let hello = self.hosting.is_new().expect("a new host");
            d.down.send(self.now, hello.bytes());
            d.told_host = false;
        }
    }

    /// Whether every friend plays the host's game: one whose sums differed would not.
    pub fn all_along(&self) -> bool {
        let playing = |d: &Device<G>| d.friend.standing == Standing::Playing;
        self.friends.iter().all(playing)
    }
}

pub fn still<H: Hand>() -> H {
    H::default()
}

/// Somebody who changes their mind three times a second.
pub fn wild<H: Hand>(color: usize, now: u32) -> H {
    let n = (now / 20 + color as u32 * 977).wrapping_mul(2_654_435_761);
    // No further than a stick goes: 89 each way is all but a full push.
    let axis = |shift: u32| (((n >> shift) & 0xFF) as i32 * 178 / 255 - 89) as i8;
    H::of([axis(24), axis(16)], n >> 13 & 3 == 0)
}
