//! The host's end of a game with friends, whose own ends are `friend`. Its `Game` is the game:
//! it is this end that says which begins and what every player's hands said in every tick. It
//! keeps the game's log, so a friend who missed some of it says how much they have and is sent the
//! rest, and one who comes late is sent all of it and looks on.
//!
//! A big screen is a host too, with no hands of its own: the phones in the room are its players,
//! and friends elsewhere play along on their own screens.
//!
//! When the host goes, a friend's device goes on in its place (`Friend::take_over`): every device
//! has the game and its log. It first hears from the others, who may know a few ticks more, counts
//! down from three, and goes on from the last tick anyone knew.

use std::collections::VecDeque;

use crate::friend::ForFriend;
use crate::role::Note;
use crate::words::{turns_that_fit, Begin, HandsSaid, Has, ToFriend, Turn};
use crate::{build, Game, Phase, HZ, MOST};

/// Ticks a friend is not heard for before nobody waits for them.
const GONE: u32 = HZ * 6;
/// Ticks of a game kept, for whoever missed some: five minutes.
pub(crate) const KEPT: usize = (HZ * 300) as usize;
/// Messages the host may send for each tick, and at once. The relay lets 300 a second by, and 100
/// at once; a connection that hiccups delivers more than was sent.
const RATE: f32 = 4.4;
const BURST: f32 = 30.0;
/// Ticks behind the host that a friend is still all but level.
const LEVEL: u32 = 12;
/// Ticks between words to friends when there is nothing to tell: or they would take the host for
/// gone.
const STILL: u32 = HZ * 3 / 4;
/// Ticks a new host waits to hear from the others, and each number it then counts.
const HEAR: u32 = HZ * 3 / 2;
pub(crate) const NUMBER: u32 = HZ * 3 / 4;
/// The most ticks that somebody may know more than the new host does.
const MORE: u32 = 120;

/// What a new host does before the game goes on.
#[derive(Clone, Debug, Default)]
struct Moving {
    /// Who is waited for, and how many ticks they said they have, if that is more than are here.
    expect: [bool; MOST],
    owed: [Option<u32>; MOST],
    waited: u32,
    /// Ticks until it goes on, once everyone has been heard.
    count: Option<u32>,
}

/// The host's end: who is here by colour, the game's log, and what to send.
pub struct Hosting<G: Game> {
    /// Which host this is: a room can outlive the page that opened it.
    id: u16,
    /// The colour of the player on this device; none if it is a big screen.
    own: Option<usize>,
    /// A bit for the colour of each phone that plays on this screen.
    phones: u8,
    /// Which friends are in the room, by colour, and which of them follow the game now on.
    here: [bool; MOST],
    along: [bool; MOST],
    /// How the game began, and the ticks since, without the first `before`; what it came to after
    /// some of them.
    began: Option<Begin<G::Start>>,
    log: VecDeque<(Turn<G::Hand>, Vec<u8>)>,
    before: u32,
    checks: VecDeque<(u32, u32)>,
    /// The host before this one, and how many of its ticks this game took over.
    old: Option<(u16, u32)>,
    moving: Option<Moving>,
    /// How many ticks each friend has been sent.
    sent: [u32; MOST],
    /// The news as friends were last told it.
    news: Option<G::News>,
    /// Ticks since friends were told anything.
    idle: u32,
    /// Messages that may still go, and who of those far behind is served first.
    room: f32,
    first: usize,
    out: Vec<(usize, ForFriend<G>)>,
}

impl<G: Game> Default for Hosting<G> {
    fn default() -> Self {
        Hosting {
            id: Default::default(),
            own: Default::default(),
            phones: Default::default(),
            here: Default::default(),
            along: Default::default(),
            began: Default::default(),
            log: Default::default(),
            before: Default::default(),
            checks: Default::default(),
            old: Default::default(),
            moving: Default::default(),
            sent: Default::default(),
            news: Default::default(),
            idle: Default::default(),
            room: Default::default(),
            first: Default::default(),
            out: Default::default(),
        }
    }
}

impl<G: Game> Hosting<G> {
    /// A host whose own player has the colour `own`; none for a big screen.
    pub fn new(id: u16, own: Option<usize>) -> Hosting<G> {
        Hosting {
            id,
            own,
            ..Hosting::default()
        }
    }

    /// One that goes on with the game that `old` had, as far as `log` goes: `expect` are those who
    /// played in it.
    pub(crate) fn after(
        old: u16,
        mut new: Hosting<G>,
        began: Option<Begin<G::Start>>,
        before: u32,
        log: VecDeque<Turn<G::Hand>>,
        expect: [bool; MOST],
    ) -> Hosting<G> {
        new.began = began.map(|b| Begin { id: new.id, ..b });
        new.before = before;
        new.log = log.into_iter().map(|t| (t, Vec::new())).collect();
        new.old = Some((old, new.end()));
        new.moving = Some(Moving {
            expect,
            ..Moving::default()
        });
        new
    }

    /// Whether this one took the game over from another: friends are told, and say who they are.
    pub fn is_new(&self) -> Option<ForFriend<G>> {
        self.old.map(|_| ToFriend::NewHost(self.id, self.own))
    }

    /// The number it counts before the game goes on, 0 while it still listens.
    pub fn count(&self) -> Option<u32> {
        let m = self.moving.as_ref()?;
        Some(m.count.map_or(0, |c| c.div_ceil(NUMBER)))
    }

    /// The phones that play on this screen.
    pub fn with_phones(&mut self, colors: &[usize]) {
        self.phones = colors.iter().fold(0, |bits, c| bits | 1 << c);
    }

    fn is_friend(&self, color: usize) -> bool {
        self.own != Some(color) && self.phones >> color & 1 == 0
    }

    /// Whether `ticks` of the game of host `id` are of this one's.
    fn shares(&self, id: u16, ticks: u32) -> bool {
        id == self.id || self.old.is_some_and(|(old, end)| old == id && ticks <= end)
    }

    /// A friend is here, or back, or has missed something.
    pub fn came(&mut self, game: &mut G, color: usize, has: Has) {
        if color >= MOST || self.own == Some(color) {
            return;
        }
        self.greet(game, color, has);
        // Whoever comes while it counts knows of it, and whoever missed that it is over does too.
        if self.old.is_some() {
            let n = self.count().unwrap_or(0) as u8;
            self.out.push((color, ToFriend::Count(n)));
        }
    }

    fn greet(&mut self, game: &mut G, color: usize, has: Has) {
        self.here[color] = true;
        let run = game.run();
        match has {
            Has::Ticks { id, run: r, ticks }
                if r == run
                    && self.shares(id, ticks)
                    && (self.before..=self.end()).contains(&ticks) =>
            {
                self.along[color] = true;
                self.sent[color] = ticks;
                game.role_mut().is_here(color);
                if id != self.id {
                    game.role_mut().forget(color);
                }
                if id != self.id {
                    self.out.push((color, ToFriend::Goes(self.id, self.own)));
                }
            }
            // They know more of it than this device: that is asked of them first.
            Has::Ticks { id, run: r, ticks }
                if r == run
                    && self.old.is_some_and(|(old, _)| old == id)
                    && ticks <= self.end() + MORE
                    && self.moving.as_ref().is_some_and(|m| m.count.is_none()) =>
            {
                let end = self.end();
                if let Some(m) = &mut self.moving {
                    m.owed[color] = Some(ticks);
                    m.expect[color] = true;
                }
                self.out.push((color, ToFriend::Give(end)));
            }
            Has::Lost => self.along[color] = false,
            Has::Here => {}
            _ => {
                self.out.push((color, self.hello(color)));
                // A lobby begins anew for them (`gather`). Any other game they can catch up with,
                // if all of it is still here: to go on with it, or to look on.
                let all = self.before == 0 && game.phase() != Phase::Lobby;
                self.along[color] = false;
                if let (Some(began), true) = (&self.began, all) {
                    self.out.push((color, ToFriend::Begin(began.clone())));
                    self.along[color] = true;
                    self.sent[color] = 0;
                    game.role_mut().forget(color);
                }
                let news = game.news();
                if news.is_some() {
                    self.out.push((color, ToFriend::News(news)));
                }
            }
        }
    }

    fn hello(&self, color: usize) -> ForFriend<G> {
        ToFriend::Hello {
            color,
            host: self.own,
            build: build::<G>(),
        }
    }

    pub fn went(&mut self, color: usize) {
        if color < MOST {
            self.here[color] = false;
            self.along[color] = false;
        }
    }

    /// Takes in what a friend's hands said.
    pub fn heard(&mut self, game: &mut G, color: usize, hands: &HandsSaid<G::Hand>) {
        if hands.run != game.run() || self.along.get(color) != Some(&true) {
            return;
        }
        game.role_mut().hear(color, hands.from, &hands.said);
    }

    /// Takes in ticks of the last host's that this device never heard of.
    pub fn given(&mut self, game: &mut G, run: u8, from: u32, turns: Vec<Turn<G::Hand>>) {
        let end = self.end();
        let still = self.moving.as_ref().is_some_and(|m| m.count.is_none());
        if !still || run != game.run() || from > end {
            return;
        }
        // They are heard by whoever saw them happen.
        let mut unheard = G::Sound::default();
        for turn in turns.into_iter().skip((end - from) as usize) {
            game.play(&turn, &mut unheard);
            self.log.push_back((turn, Vec::new()));
        }
        let end = self.end();
        self.old = self.old.map(|(old, _)| (old, end));
        let Some(m) = &mut self.moving else { return };
        for (color, owed) in m.owed.iter_mut().enumerate() {
            if let Some(ticks) = owed.take_if(|t| *t <= end) {
                self.along[color] = true;
                self.sent[color] = ticks;
                self.out.push((color, ToFriend::Goes(self.id, self.own)));
            }
        }
    }

    /// Everyone who could play now.
    pub fn colors(&self) -> Vec<usize> {
        let is_here = |c: &usize| self.here[*c] || !self.is_friend(*c);
        (0..MOST).filter(is_here).collect()
    }

    /// Whether any friend plays along from elsewhere.
    pub fn has_friends(&self) -> bool {
        self.here.contains(&true)
    }

    /// Before a frame's ticks: how many of `ticks` the game may run. None while a new host hears
    /// from the others and counts.
    pub fn may_run(&mut self, game: &G, ticks: u32) -> u32 {
        let along = self.along;
        let count = self.count();
        let Some(m) = &mut self.moving else {
            return ticks;
        };
        match &mut m.count {
            None => {
                m.waited += ticks;
                let heard = (0..MOST).all(|c| !m.expect[c] || along[c]);
                if heard || m.waited > HEAR {
                    // Nobody rolls in a lobby or behind a result: that needs no warning.
                    match game.phase() {
                        Phase::Play => m.count = Some(3 * NUMBER),
                        _ => self.moving = None,
                    }
                }
            }
            Some(left) => {
                *left = left.saturating_sub(ticks);
                if *left == 0 {
                    self.moving = None;
                }
            }
        }
        let now = self.count();
        if now != count {
            let n = now.unwrap_or(0) as u8;
            let here = (0..MOST).filter(|c| self.here[*c]);
            self.out.extend(here.map(|c| (c, ToFriend::Count(n))));
        }
        0
    }

    /// Before a frame's ticks: a lobby begins anew when someone comes or goes, and a game does not
    /// wait for whoever has gone or is not heard.
    pub fn gather(&mut self, game: &mut G) {
        let colors = self.colors();
        if self.own.is_none() && !self.has_friends() {
            // Phones alone: whoever is there rolls on, and nobody else has to be told.
            return game.gather(&colors);
        }
        // In whatever order the game has them: players may have changed places.
        let mut playing: Vec<usize> = game.players().iter().map(|p| p.color).collect();
        playing.sort_unstable();
        let news =
            playing != colors || colors.iter().any(|c| self.is_friend(*c) && !self.along[*c]);
        if game.phase() == Phase::Lobby && news {
            game.lobby(&colors);
            // Whoever is new is told when this is sent; nobody is new twice.
            self.write(game);
        }
        for color in game.players().into_iter().map(|p| p.color) {
            if self.is_friend(color) {
                let quiet = game.role().is_quiet_for(color);
                game.set_away(color, !self.along[color] || quiet > GONE);
            }
        }
    }

    /// Ticks the game has had.
    fn end(&self) -> u32 {
        self.before + self.log.len() as u32
    }

    /// After a frame's `ticks`: what to send, and to which colour.
    pub fn tell(&mut self, game: &mut G, ticks: u32) -> Vec<(usize, ForFriend<G>)> {
        self.write(game);
        self.tell_news(game);
        self.room = (self.room + RATE * ticks as f32).min(BURST);
        let friends = self.along.iter().filter(|a| **a).count();
        // Many friends are told a little less often. Nothing is held back once a game is over.
        let least = match friends {
            _ if game.is_over() || self.moving.is_some() => 1,
            0..=4 => 2,
            _ => 3,
        };
        let players = self.log.front().map_or(0, |(t, _)| t.said.len());
        let most = turns_that_fit(players) as u32;
        let end = self.end();
        let people = game.players();
        // A message each in turn: first those who are level, so that nobody is held up by whoever
        // catches up, and then the rest, each frame another of them first.
        self.first = (self.first + 1) % MOST;
        let mut order: Vec<usize> = (0..MOST).filter(|c| self.along[*c]).collect();
        order.sort_by_key(|c| {
            let far = end.saturating_sub(self.sent[*c]) > LEVEL;
            (far, if far { (c + self.first) % MOST } else { *c })
        });
        loop {
            let mut any = false;
            for &color in &order {
                let from = self.sent[color].max(self.before);
                if end - from < least || self.room < 1.0 {
                    continue;
                }
                any = true;
                self.room -= 1.0;
                let to = end.min(from + most);
                let who = people.iter().position(|p| p.color == color);
                let part = (from - self.before) as usize..(to - self.before) as usize;
                let turns: Vec<Turn<G::Hand>> =
                    self.log.range(part.clone()).map(|l| l.0.clone()).collect();
                let used = self.log.range(part).next_back().map(|l| &l.1);
                let used = who.and_then(|w| used?.get(w)).copied().unwrap_or(0);
                let run = game.run();
                self.out.push((
                    color,
                    ToFriend::Ticks {
                        run,
                        from,
                        used,
                        turns,
                    },
                ));
                let due = self
                    .checks
                    .iter()
                    .filter(|(at, _)| (from + 1..=to).contains(at));
                self.out
                    .extend(due.map(|(at, hash)| (color, ToFriend::Check(*at, *hash))));
                self.sent[color] = to;
            }
            if !any {
                break;
            }
        }
        self.idle += ticks;
        if !self.out.is_empty() {
            self.idle = 0;
        } else if self.idle >= STILL {
            self.idle = 0;
            let here = (0..MOST).filter(|c| self.here[*c]);
            self.out.extend(here.map(|c| (c, ToFriend::Still)));
        }
        std::mem::take(&mut self.out)
    }

    /// Tells friends the news, when there is any.
    fn tell_news(&mut self, game: &G) {
        let now = game.news();
        if !G::is_old_news(&self.news, &now) {
            for c in (0..MOST).filter(|c| self.here[*c]) {
                self.out.push((c, ToFriend::News(now.clone())));
            }
            self.news = now;
        }
    }

    /// Writes down what the game did.
    fn write(&mut self, game: &mut G) {
        for note in std::mem::take(&mut game.role_mut().notes) {
            match note {
                Note::Begin(begin) => {
                    self.log.clear();
                    self.checks.clear();
                    (self.before, self.sent) = (0, [0; MOST]);
                    // Someone here who is not among its players looks on.
                    self.along = self.here;
                    let begin = Begin {
                        id: self.id,
                        ..begin
                    };
                    let along = (0..MOST).filter(|c| self.along[*c]);
                    self.out
                        .extend(along.map(|c| (c, ToFriend::Begin(begin.clone()))));
                    self.began = Some(begin);
                }
                Note::Tick(turn, used) => {
                    self.log.push_back((turn, used));
                    if self.log.len() > KEPT {
                        self.log.pop_front();
                        self.before += 1;
                    }
                }
                Note::Sum(sum) => {
                    self.checks.push_back((self.end(), sum));
                    if self.checks.len() > KEPT / HZ as usize {
                        self.checks.pop_front();
                    }
                }
            }
        }
    }

    /// Who had best go on with the game if this device leaves it: whoever has most of it.
    pub fn heir(&self) -> Option<usize> {
        let along = (0..MOST).filter(|c| self.along[*c]);
        along.max_by_key(|c| (self.sent[*c], MOST - c))
    }
}
