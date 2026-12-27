//! The least game there can be with everything `Game` asks for: pucks on ice that push each other
//! about, in whole numbers, with a bot when somebody would be alone. Whoever leans on the button
//! goes faster. It is over after a minute.
#![allow(dead_code)] // each test file uses its own share of it

use gfg_net::words::{Begin, Turn};
use gfg_net::{Game, Hand, Phase, Player, Role, Say, HZ};

pub const LONG: u32 = HZ * 60;
/// How near two pucks may come.
const NEAR: i32 = 4000;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Push(pub [i8; 2], pub bool);

impl Hand for Push {
    fn parts(self) -> ([i8; 2], bool) {
        (self.0, self.1)
    }
    fn of(push: [i8; 2], button: bool) -> Self {
        Push(push, button)
    }
}

/// Whether it is a game rather than its lobby, and which ice it is on.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Start {
    pub plays: bool,
    pub ice: u8,
}

impl Say for Start {
    fn write(&self, out: &mut Vec<u8>) {
        out.extend([self.plays.into(), self.ice]);
    }
    fn read(bytes: &[u8]) -> Option<Self> {
        let [plays @ (0 | 1), ice] = *bytes else {
            return None;
        };
        Some(Start {
            plays: plays == 1,
            ice,
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    Go,
    Ice(u8),
}

impl Say for Ask {
    fn write(&self, out: &mut Vec<u8>) {
        match self {
            Ask::Go => out.push(0),
            Ask::Ice(n) => out.extend([1, *n]),
        }
    }
    fn read(bytes: &[u8]) -> Option<Self> {
        match *bytes {
            [0] => Some(Ask::Go),
            [1, n] => Some(Ask::Ice(n)),
            _ => None,
        }
    }
}

/// How many games there have been tonight.
#[derive(Clone, Debug, PartialEq)]
pub struct Games(pub u8);

impl Say for Games {
    fn write(&self, out: &mut Vec<u8>) {
        out.push(self.0);
    }
    fn read(bytes: &[u8]) -> Option<Self> {
        let [n] = *bytes else { return None };
        Some(Games(n))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Puck {
    pub at: [i32; 2],
    pub v: [i32; 2],
}

#[derive(Default)]
pub struct Tag {
    role: Role<Push, Start>,
    pub start: Start,
    pub run: u8,
    pub tick: u32,
    /// People first, then the bot.
    pub pucks: Vec<Puck>,
    pub people: Vec<Player>,
    pub knocks: u32,
    pub games: Option<Games>,
    pub hand: Push,
    /// What nobody else has: it is no part of the game.
    pub waited: f32,
}

impl Tag {
    pub fn puck(&self, color: usize) -> Puck {
        let who = self.people.iter().position(|p| p.color == color);
        self.pucks[who.expect("a player")]
    }

    pub fn is_away(&self, color: usize) -> bool {
        self.people.iter().any(|p| p.color == color && p.away)
    }

    fn set(&mut self, start: Start, colors: &[usize]) {
        let own = |color: &usize| Player {
            color: *color,
            away: false,
        };
        self.people = colors.iter().map(own).collect();
        let many = colors.len().max(2) as i32;
        let place = |i: i32| Puck {
            at: [(i % 3) * 5000, (i / 3) * 5000],
            v: [0, 0],
        };
        self.pucks = (0..many).map(place).collect();
        (self.start, self.tick, self.knocks) = (start, 0, 0);
    }

    pub fn starts(&mut self, start: Start, colors: &[usize]) {
        self.run = self.run.wrapping_add(1);
        self.set(start.clone(), colors);
        self.role.begins(self.run, start, colors);
    }

    fn step(&mut self, said: &[Push]) {
        if !self.start.plays || self.is_over() {
            return;
        }
        self.tick += 1;
        let slip = 24 + i32::from(self.start.ice);
        for (i, puck) in self.pucks.iter_mut().enumerate() {
            // The bot goes round and round.
            let bot = Push(
                [[60, 0], [0, 60], [-60, 0], [0, -60]][self.tick as usize / 40 % 4],
                false,
            );
            let Push(push, fast) = said.get(i).copied().unwrap_or(bot);
            for (axis, push) in push.into_iter().enumerate() {
                puck.v[axis] += i32::from(push) * if fast { 2 } else { 1 } / 16;
                puck.v[axis] -= puck.v[axis] / slip + puck.v[axis].signum();
                puck.at[axis] = (puck.at[axis] + puck.v[axis]).clamp(-40_000, 40_000);
            }
        }
        for a in 0..self.pucks.len() {
            for b in 0..a {
                let (p, q) = (self.pucks[a], self.pucks[b]);
                if (0..2).all(|i| (p.at[i] - q.at[i]).abs() < NEAR) {
                    // They change speeds, and part.
                    (self.pucks[a].v, self.pucks[b].v) = (q.v, p.v);
                    for i in 0..2 {
                        let away = if p.at[i] >= q.at[i] { 90 } else { -90 };
                        self.pucks[a].at[i] += away;
                        self.pucks[b].at[i] -= away;
                    }
                    self.knocks += 1;
                }
            }
        }
    }

    fn copy(&mut self, from: &Tag) {
        (self.start, self.run, self.tick) = (from.start.clone(), from.run, from.tick);
        self.pucks.clone_from(&from.pucks);
        self.people.clone_from(&from.people);
        self.knocks = from.knocks;
    }
}

impl Game for Tag {
    type Hand = Push;
    type Start = Start;
    type Ask = Ask;
    type News = Games;
    /// Which ticks were heard.
    type Sound = Vec<u32>;

    fn build() -> u32 {
        7
    }
    fn role(&self) -> &Role<Push, Start> {
        &self.role
    }
    fn role_mut(&mut self) -> &mut Role<Push, Start> {
        &mut self.role
    }
    fn run(&self) -> u8 {
        self.run
    }
    fn phase(&self) -> Phase {
        match self.start.plays {
            false => Phase::Lobby,
            true if self.is_over() => Phase::Done,
            true => Phase::Play,
        }
    }
    fn is_over(&self) -> bool {
        self.tick >= LONG
    }
    fn players(&self) -> Vec<Player> {
        self.people.clone()
    }
    fn set_away(&mut self, color: usize, away: bool) {
        for p in self.people.iter_mut().filter(|p| p.color == color) {
            p.away = away;
        }
    }
    fn begin(&mut self, begin: &Begin<Start>) {
        self.run = begin.run;
        self.set(begin.start.clone(), &begin.colors);
    }
    fn play(&mut self, turn: &Turn<Push>, sound: &mut Vec<u32>) {
        for (i, p) in self.people.iter_mut().enumerate() {
            p.away = turn.away >> i & 1 == 1;
        }
        self.step(&turn.said);
        sound.push(self.tick);
    }
    fn sum(&self) -> Option<u32> {
        let due = self.start.plays && self.tick.is_multiple_of(HZ);
        let all = self.pucks.iter().flat_map(|p| p.at.into_iter().chain(p.v));
        due.then(|| all.fold(self.knocks, |h, n| (h ^ n as u32).wrapping_mul(0x0100_0193)))
    }
    fn own(&self) -> Push {
        self.hand
    }
    fn guess(&mut self, said: &[Push], own: Push) {
        let mut said = said.to_vec();
        let me = self.role.online;
        if let Some(i) = self.people.iter().position(|p| Some(p.color) == me) {
            said[i] = own;
        }
        self.step(&said);
    }
    fn follow(&mut self, truth: &Self, said: &[Push], since: &[Push]) {
        self.copy(truth);
        since.iter().for_each(|own| self.guess(said, *own));
    }
    fn adopt(&mut self, game: Self) {
        self.copy(&game);
    }
    fn lobby(&mut self, colors: &[usize]) {
        let ice = self.start.ice;
        self.starts(Start { plays: false, ice }, colors);
    }
    fn tick(&mut self, sound: &mut Vec<u32>) {
        if self.is_over() {
            return;
        }
        let me = self.role.online;
        let mut said = Vec::new();
        for p in self.people.clone() {
            let own = if Some(p.color) == me {
                self.hand
            } else {
                Push::default()
            };
            said.push(self.role.hand(p).unwrap_or(own));
        }
        self.role.ticks(&said, &self.people);
        self.step(&said);
        self.role.ticked(self.sum());
        sound.push(self.tick);
    }
    fn ask(&mut self, _color: usize, ask: &Ask, here: &[usize], _now: f64) {
        let ice = self.start.ice;
        match ask {
            Ask::Go => {
                self.starts(Start { plays: true, ice }, here);
                let games = self.games.as_ref().map_or(0, |g| g.0);
                self.games = Some(Games(games + 1));
            }
            Ask::Ice(ice) => self.starts(
                Start {
                    plays: false,
                    ice: *ice,
                },
                here,
            ),
        }
    }
    fn news(&self) -> Option<Games> {
        self.games.clone()
    }
    fn set_news(&mut self, news: Option<Games>) {
        self.games = news;
    }
    fn wait(&mut self, seconds: f32) {
        self.waited += seconds;
    }
    fn is_controller(bytes: &[u8]) -> bool {
        bytes == [1]
    }
}

pub fn devices(friends: &[usize]) -> gfg_net::kit::devices::Devices<Tag> {
    gfg_net::kit::devices::Devices::new(Tag::default(), friends, |game, hand| game.hand = hand)
}
