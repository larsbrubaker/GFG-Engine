//! A friend's end of a game with friends; the host's is `hosting`. It runs the same ticks from what
//! the host tells, a moment late (`Friend::truth`), and shows a copy of it run on ahead with what
//! this player's own hands have said since: so they are answered at once, and put right gently when
//! the others turn out to have done something else. Nobody waits for a slow connection: a player who
//! is not heard goes on as they were for a moment, and then lets go.
//!
//! Someone who came late, and is not in the game now on, looks on: they see it as the host has told
//! it, a moment behind so that it runs evenly.
//!
//! Every device keeps the game's log, so that any of them can go on with it when the host has gone
//! (`Friend::take_over`).

use std::collections::VecDeque;

use crate::hosting::{Hosting, KEPT, NUMBER};
use crate::words::{turns_that_fit, Begin, HandsSaid, Has, ToFriend, ToHost, Turn, HANDS_EACH};
use crate::{build, Game, MOST};

/// What the host tells a friend of `G`, and what a friend tells the host.
pub type ForFriend<G> =
    crate::words::ToFriend<<G as Game>::Hand, <G as Game>::Start, <G as Game>::News>;
pub type ForHost<G> = crate::words::ToHost<<G as Game>::Hand, <G as Game>::Ask>;

/// How far a friend's device runs ahead of the host with nothing heard: then it stops and waits.
const AHEAD: usize = 45;
/// Ticks someone looking on stays behind, and how far behind they catch up from; and the most of
/// them run in a frame.
const BEHIND: usize = 6;
const LATE: usize = 15;
const HASTE: usize = 40;

/// How a friend's device stands with the game.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Standing {
    /// Nothing heard from the host yet.
    #[default]
    Joining,
    /// In the room, and in from the next game on.
    Waiting,
    Playing,
    /// Looking on at a game they came too late for.
    Watching,
    /// The room is full.
    Full,
    /// This page and the host's are different builds of the game.
    Foreign,
}

/// A friend's end.
pub struct Friend<G: Game> {
    pub standing: Standing,
    /// Their colour, and the host's: none if the host is a big screen.
    color: Option<usize>,
    host: Option<usize>,
    /// The game as the host has told it.
    truth: Option<Box<G>>,
    /// How it began, and every tick of it since but the first `before`.
    began: Option<Begin<G::Start>>,
    log: VecDeque<Turn<G::Hand>>,
    before: u32,
    /// Whose game that is, how many of its ticks are here, and what it came to at the last of them
    /// that is checked.
    id: u16,
    have: u32,
    check: (u32, u32),
    /// The host is further on than what has come: some of it was lost on the way.
    gap: bool,
    /// Another device is the host now, and wants to know who this is and how much it has.
    moved: bool,
    /// The new host asks for what it lacks, from this tick on.
    give: Option<u32>,
    /// The host leaves, and this friend is to go on.
    named: bool,
    /// What the new host counts before the game goes on, and for how many ticks it has stood.
    count: Option<(u8, u32)>,
    /// Ticks since the host was heard, and whether the game is over.
    silent: usize,
    over: bool,
    /// The run this device could not follow.
    skip: Option<u8>,
    /// What everyone said last, as far as is known.
    said: Vec<G::Hand>,
    /// What someone looking on has still to be shown.
    later: VecDeque<Turn<G::Hand>>,
    /// What this player's hands have said that the host has not yet used, by number, and how many
    /// have been sent.
    ahead: VecDeque<(u8, G::Hand)>,
    next: u8,
    unsent: Vec<G::Hand>,
    /// Whether anything was heard since the picture was last put right.
    stale: bool,
    sound: G::Sound,
}

impl<G: Game> Default for Friend<G> {
    fn default() -> Self {
        Friend {
            standing: Default::default(),
            color: Default::default(),
            host: Default::default(),
            truth: Default::default(),
            began: Default::default(),
            log: Default::default(),
            before: Default::default(),
            id: Default::default(),
            have: Default::default(),
            check: Default::default(),
            gap: Default::default(),
            moved: Default::default(),
            give: Default::default(),
            named: Default::default(),
            count: Default::default(),
            silent: Default::default(),
            over: Default::default(),
            skip: Default::default(),
            said: Default::default(),
            later: Default::default(),
            ahead: Default::default(),
            next: Default::default(),
            unsent: Default::default(),
            stale: Default::default(),
            sound: Default::default(),
        }
    }
}

impl<G: Game> Friend<G> {
    /// Someone who had this colour here before.
    pub fn back(color: usize) -> Friend<G> {
        Friend {
            color: Some(color),
            ..Friend::default()
        }
    }

    pub fn color(&self) -> Option<usize> {
        self.color
    }

    /// Takes in a message. `shown` is the session on this screen.
    pub fn told(&mut self, shown: &mut G, what: ForFriend<G>) {
        match what {
            ToFriend::Hello { build: theirs, .. } if theirs != build::<G>() => {
                self.standing = Standing::Foreign;
            }
            ToFriend::Hello { color, host, .. } => {
                (self.color, self.host) = (Some(color), host);
                shown.role_mut().online = Some(color);
                self.wait();
            }
            ToFriend::Foreign => self.standing = Standing::Foreign,
            ToFriend::Full => self.standing = Standing::Full,
            ToFriend::Begin(begin) => self.begin(shown, begin),
            ToFriend::Ticks {
                run,
                from,
                used,
                turns,
            } => self.hear(shown, run, from, used, turns),
            ToFriend::Check(at, hash) => {
                // With something missing it may be the sum of a game this device has yet to hear of.
                if !self.gap && self.check.0 == at && self.check.1 != hash {
                    // It has gone another way and never comes back; the next game starts level.
                    let run = self.truth.as_ref().map(|t| t.run());
                    self.wait();
                    (self.skip, self.gap) = (run, true);
                }
            }
            ToFriend::News(news) => shown.set_news(news),
            ToFriend::Still => {}
            ToFriend::Heir => self.named = true,
            ToFriend::NewHost(id, host) => {
                if self.standing != Standing::Joining && id != self.id {
                    (self.moved, self.host) = (true, host);
                }
            }
            ToFriend::Goes(id, host) => {
                (self.id, self.host) = (id, host);
                // What the last host had not used is of no use to this one.
                self.ahead.clear();
                self.unsent.clear();
                self.next = 0;
                (self.moved, self.gap, self.stale) = (false, false, true);
                self.named = false;
                self.silent = 0;
            }
            ToFriend::Give(from) => self.give = Some(from),
            ToFriend::Count(n) => self.count = (n > 0).then_some((n, 0)),
        }
    }

    fn begin(&mut self, shown: &mut G, begin: Begin<G::Start>) {
        self.wait();
        let Some(color) = self.color else { return };
        let plays = begin.colors.contains(&color);
        let mut truth = Box::<G>::default();
        for s in [&mut *truth, shown] {
            let role = s.role_mut();
            role.online = Some(color);
            role.watching = !plays;
            role.follow_host();
            s.begin(&begin);
        }
        self.said = vec![G::Hand::default(); begin.colors.len()];
        self.truth = Some(truth);
        self.id = begin.id;
        self.began = Some(begin);
        self.standing = match plays {
            true => Standing::Playing,
            false => Standing::Watching,
        };
    }

    fn hear(&mut self, shown: &G, run: u8, from: u32, used: u8, turns: Vec<Turn<G::Hand>>) {
        let Some(truth) = self.truth.as_mut().filter(|t| t.run() == run) else {
            // A game whose beginning never came.
            self.gap |= self.skip != Some(run);
            return;
        };
        self.gap = from > self.have;
        if self.gap {
            return;
        }
        for turn in turns.into_iter().skip((self.have - from) as usize) {
            if shown.role().watching {
                // They hear it when they see it.
                truth.play(&turn, &mut G::Sound::default());
                self.later.push_back(turn.clone());
            } else {
                truth.play(&turn, &mut self.sound);
            }
            self.said.clone_from(&turn.said);
            self.log.push_back(turn);
            if self.log.len() > KEPT {
                self.log.pop_front();
                self.before += 1;
            }
            self.have += 1;
            self.silent = 0;
            // The host is not waiting for these: they never reached it.
            if self.ahead.len() >= AHEAD {
                self.ahead.pop_front();
            }
            if let Some(sum) = truth.sum() {
                self.check = (self.have, sum);
            }
        }
        // Catching up is not heard all at once.
        G::hush(&mut self.sound);
        let is_used = |n: u8| (1..=127).contains(&used.wrapping_sub(n));
        while self.ahead.front().is_some_and(|(n, _)| is_used(*n)) {
            self.ahead.pop_front();
        }
        self.stale = true;
    }

    /// What to tell the host this device has, when there is something it needs.
    pub fn wants(&self) -> Option<Has> {
        let run = self.truth.as_ref().map(|t| t.run());
        let ticks = |run| Has::Ticks {
            id: self.id,
            run,
            ticks: self.have,
        };
        let follows = matches!(self.standing, Standing::Playing | Standing::Watching);
        match (self.standing, run) {
            (Standing::Joining | Standing::Full, _) => Some(Has::Nothing),
            (Standing::Foreign, _) => None,
            _ if self.gap && self.skip.is_some() => Some(Has::Lost),
            (_, Some(run)) if self.moved => Some(ticks(run)),
            (Standing::Waiting, _) if self.gap || self.moved => Some(Has::Nothing),
            (Standing::Waiting, _) => Some(Has::Here),
            // After the end nothing more comes, so there is no telling whether the host still
            // knows of this one.
            (_, Some(run)) if follows && (self.gap || self.over || self.is_stuck()) => {
                Some(ticks(run))
            }
            _ => None,
        }
    }

    /// The host has been told. That one is lost needs no answer.
    pub fn asked(&mut self) {
        if self.skip.is_some() {
            self.gap = false;
        }
        if self.standing == Standing::Waiting {
            self.moved = false;
        }
    }

    /// Whether a new host waits to hear who this is.
    pub fn has_moved(&self) -> bool {
        self.moved
    }

    /// Out of step until the host begins something.
    fn wait(&mut self) {
        *self = Friend {
            standing: Standing::Waiting,
            color: self.color,
            host: self.host,
            id: self.id,
            ..Friend::default()
        };
    }

    /// Whether it needs something of the host to go on, rather than only to be known of.
    pub fn is_missing(&self) -> bool {
        self.gap || self.moved || self.is_stuck()
    }

    /// Whether the host has gone quiet with the game on.
    pub fn is_stuck(&self) -> bool {
        let follows = matches!(self.standing, Standing::Playing | Standing::Watching);
        follows && self.silent >= AHEAD
    }

    /// The number a new host counts before the game goes on.
    pub fn count(&self) -> Option<u8> {
        self.count.map(|(n, _)| n)
    }

    /// Whether the host said on its way out that this one is to go on.
    pub fn is_named(&self) -> bool {
        self.named
    }

    /// If the host is gone, which of those left this one is, from 0, to go on in its place: they
    /// ask for the room one after another. None if this device cannot, or a big screen is the
    /// host: its players are all there.
    pub fn turn_to_host(&self) -> Option<usize> {
        if self.standing == Standing::Joining {
            // Nobody has answered at all: the game is this one's, last of all. If it is a big
            // screen's after all, the relay says no.
            return Some(2 * MOST);
        }
        let color = self.color.filter(|_| self.host.is_some())?;
        let Some(truth) = &self.truth else {
            return (self.standing == Standing::Waiting).then_some(MOST + color);
        };
        let people = truth.players().into_iter().filter(|p| !p.away);
        let left = people.filter(|p| Some(p.color) != self.host);
        let mut left = left.map(|p| p.color);
        Some(left.position(|c| c == color).unwrap_or(MOST + color))
    }

    /// Goes on with the game in the host's place, as host number `id`: `shown` is the game now, as
    /// far as this device was told. With none to go on with, it opens the lobby.
    pub fn take_over(mut self, shown: &mut G, id: u16) -> Hosting<G> {
        let own = self.color.unwrap_or(0);
        let mut expect = [false; MOST];
        if let Some(truth) = self.truth.take() {
            for p in truth.players().iter().filter(|p| !p.away) {
                expect[p.color] = p.color != own && Some(p.color) != self.host;
            }
            shown.role_mut().become_host(own);
            shown.adopt(*truth);
        } else {
            shown.role_mut().become_host(own);
            shown.lobby(&[own]);
        }
        let new = Hosting::new(id, Some(own));
        Hosting::after(self.id, new, self.began, self.before, self.log, expect)
    }

    /// Runs `ticks` more of the picture with the player's hand as `shown` has it. The sounds are
    /// the game's own, when they are sure to have happened.
    pub fn run_on(&mut self, shown: &mut G, ticks: u32) -> G::Sound {
        // The word that it is over can be lost. A number stands no longer than it takes.
        let count = self.count.map(|(n, stood)| (n, stood + ticks));
        self.count = count.filter(|(_, stood)| *stood < 2 * NUMBER);
        let Some(truth) = &self.truth else {
            return G::Sound::default();
        };
        if shown.role().watching {
            return self.look_on(shown, ticks);
        }
        if std::mem::take(&mut self.stale) {
            let since: Vec<G::Hand> = self.ahead.iter().map(|(_, h)| *h).collect();
            shown.follow(truth, &self.said, &since);
        }
        self.over = shown.is_over();
        if self.over {
            // There is nothing more to come, or to do.
            self.silent = 0;
            self.ahead.clear();
            self.unsent.clear();
            return std::mem::take(&mut self.sound);
        }
        self.silent += ticks as usize;
        for _ in 0..ticks {
            // While a new host listens and counts, everything stands still.
            if self.ahead.len() >= AHEAD || self.moved || self.count.is_some() {
                break;
            }
            let own = shown.own();
            self.ahead.push_back((self.next, own));
            self.next = self.next.wrapping_add(1);
            self.unsent.push(own);
            shown.guess(&self.said, own);
        }
        std::mem::take(&mut self.sound)
    }

    /// Shows someone with no marble in it `ticks` more of the game, or more when they are far
    /// behind.
    fn look_on(&mut self, shown: &mut G, ticks: u32) -> G::Sound {
        let mut sound = G::Sound::default();
        self.silent += ticks as usize;
        let waiting = self.later.len();
        let run = match waiting {
            // It runs on evenly once it has begun, down to the last there is.
            n if n > LATE => (n - BEHIND).min(HASTE),
            _ => (ticks as usize).min(waiting),
        };
        for turn in self.later.drain(..run) {
            shown.show(&turn, &mut sound);
        }
        self.over = shown.is_over() && self.later.is_empty();
        if self.over {
            self.silent = 0;
        }
        G::hush(&mut sound);
        shown.look_on();
        sound
    }

    /// What to send the host.
    pub fn say(&mut self, shown: &G) -> Vec<ForHost<G>> {
        let mut out = Vec::new();
        if let (Some(from), Some(run)) = (self.give.take(), self.truth.as_ref().map(|t| t.run())) {
            let players = self.log.front().map_or(0, |t| t.said.len());
            let first = from.max(self.before) - self.before;
            let turns: Vec<Turn<G::Hand>> = self.log.iter().skip(first as usize).cloned().collect();
            let mut from = from.max(self.before);
            for turns in turns.chunks(turns_that_fit(players)) {
                let turns = turns.to_vec();
                let many = turns.len() as u32;
                out.push(ToHost::Ticks { run, from, turns });
                from += many;
            }
        }
        if self.unsent.len() < 2 {
            return out;
        }
        let said = std::mem::take(&mut self.unsent);
        let from = self.next.wrapping_sub(said.len() as u8);
        let each = said.chunks(HANDS_EACH).enumerate();
        out.extend(each.map(|(i, said)| {
            ToHost::Hands(HandsSaid {
                run: shown.run(),
                from: from.wrapping_add((i * HANDS_EACH) as u8),
                said: said.to_vec(),
            })
        }));
        out
    }
}
