//! What a device is in a game with friends, and the host's desk: what it has heard of everyone's
//! hands, and what it has yet to write down. A game keeps one and asks it for the hands that are not
//! on this device.

use std::collections::VecDeque;

use crate::words::{Begin, Turn};
use crate::{Hand, Player, HZ, MOST};

/// What a friend has sent may pile up by this much when it comes in bursts. More is skipped, or
/// they would play that far behind.
const PILE: usize = 6;
/// More than any friend has to say at once.
const HOARD: usize = 64;
/// Ticks a friend is not heard for before their hand is let go: their phone is locked, or the page
/// behind another.
const SILENT: u32 = HZ * 3 / 4;

/// Something the host's game did, in the order it did them.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Note<H, S> {
    Begin(Begin<S>),
    /// A tick, and for each player how much of what they sent is in the game by now.
    Tick(Turn<H>, Vec<u8>),
    /// What the game came to.
    Sum(u32),
}

/// What one friend has sent for the ticks to come.
#[derive(Clone, Debug)]
struct Inbox<H> {
    queue: VecDeque<(u8, H)>,
    /// The number of the one that comes next.
    used: u8,
    last: H,
    /// Ticks since they were heard.
    quiet: u32,
}

impl<H: Hand> Default for Inbox<H> {
    fn default() -> Self {
        Inbox {
            queue: VecDeque::new(),
            used: 0,
            last: H::default(),
            quiet: 0,
        }
    }
}

/// What this device is in a game with friends.
#[derive(Clone, Debug)]
pub struct Role<H, S> {
    /// Online, the colour of the player on this device; everyone else's hands come from theirs.
    pub online: Option<usize>,
    /// Whether friends' devices are told what happens here: this one is a game's host.
    pub told: bool,
    /// A bit for each colour whose hands come from a friend's device.
    pub remote: u8,
    /// Whether the player here came too late for this game, and looks on.
    pub watching: bool,
    inboxes: [Inbox<H>; MOST],
    pub(crate) notes: Vec<Note<H, S>>,
}

impl<H: Hand, S> Default for Role<H, S> {
    fn default() -> Self {
        Role {
            online: None,
            told: false,
            remote: 0,
            watching: false,
            inboxes: Default::default(),
            notes: Vec::new(),
        }
    }
}

impl<H: Hand, S> Role<H, S> {
    /// The host from now on, the player here having the colour `own`.
    pub fn become_host(&mut self, own: usize) {
        self.online = Some(own);
        self.told = true;
        self.remote = !(1 << own);
    }

    /// Told what happens from now on.
    pub fn follow_host(&mut self) {
        (self.told, self.remote) = (false, 0);
        self.notes.clear();
    }

    /// No longer in any game with friends.
    pub fn leave(&mut self) {
        *self = Role::default();
    }

    pub fn is_remote(&self, color: usize) -> bool {
        self.remote >> color & 1 == 1
    }

    /// A game, or its lobby, begins: every device is told, if this is the host's.
    pub fn begins(&mut self, run: u8, start: S, colors: &[usize]) {
        if !self.told {
            return;
        }
        self.watching = false;
        self.inboxes = Default::default();
        self.notes.push(Note::Begin(Begin {
            id: 0,
            run,
            colors: colors.to_vec(),
            start,
        }));
    }

    /// What a friend's hands say this tick; None if they are not somewhere else.
    pub fn hand(&mut self, player: Player) -> Option<H> {
        if !self.is_remote(player.color) {
            return None;
        }
        let inbox = self.inboxes.get_mut(player.color)?;
        inbox.quiet = inbox.quiet.saturating_add(1);
        if player.away {
            inbox.queue.clear();
            inbox.last = H::default();
            return Some(inbox.last);
        }
        while inbox.queue.len() > PILE {
            inbox.queue.pop_front();
        }
        if let Some((n, next)) = inbox.queue.pop_front() {
            inbox.last = next;
            inbox.used = n.wrapping_add(1);
        } else if inbox.quiet > SILENT {
            inbox.last = H::default();
        }
        Some(inbox.last)
    }

    /// Writes down a tick: what each of `players` said in it. Before it is run.
    pub fn ticks(&mut self, said: &[H], players: &[Player]) {
        if self.told {
            let away = players.iter().enumerate();
            let away = away.fold(0, |bits, (i, p)| bits | u8::from(p.away) << i);
            let used = players.iter().map(|p| self.inboxes[p.color].used).collect();
            let said = said.to_vec();
            self.notes.push(Note::Tick(Turn { said, away }, used));
        }
    }

    /// Writes down what the game came to, on a tick that has a sum. After it is run.
    pub fn ticked(&mut self, sum: Option<u32>) {
        if let Some(sum) = sum.filter(|_| self.told) {
            self.notes.push(Note::Sum(sum));
        }
    }

    pub(crate) fn hear(&mut self, color: usize, from: u8, said: &[H]) {
        let inbox = &mut self.inboxes[color];
        inbox.quiet = 0;
        let numbers = (0..=255u8).map(|i| from.wrapping_add(i));
        inbox.queue.extend(numbers.zip(said.iter().copied()));
        let over = inbox.queue.len().saturating_sub(HOARD);
        inbox.queue.drain(..over);
    }

    pub(crate) fn is_quiet_for(&self, color: usize) -> u32 {
        self.inboxes[color].quiet
    }

    pub(crate) fn is_here(&mut self, color: usize) {
        self.inboxes[color].quiet = 0;
    }

    /// Nothing they said before counts any more.
    pub(crate) fn forget(&mut self, color: usize) {
        let inbox = &mut self.inboxes[color];
        inbox.queue.clear();
        (inbox.used, inbox.quiet) = (0, 0);
    }
}
