//! A game with friends, each on their own screen, over the internet.
//!
//! Every device runs the whole game. Only what the players' hands said travels, a few bytes a
//! tick, so it costs the same however much there is in the game. One device is the host: it says
//! which hands belong to which tick. The others run ahead of what they have heard, so their own
//! player is answered at once, and are put right gently when somebody turns out to have done
//! something else.
//!
//! What a game gets by implementing [`Game`]:
//! - a room to meet in and an invitation to send (`online`);
//! - its own player answered at once, whatever the connection (`friend`);
//! - friends who come late, lose their connection or lock their phone, and catch up (`hosting`);
//! - a host that can leave: one of the friends' devices goes on with the game;
//! - a check, once a second, that every device still has the same game.
//!
//! What it must bring:
//! - **A simulation that is the same everywhere to the last bit**: fixed ticks of [`HZ`], hands in
//!   whole numbers, no clock, no `std` trigonometry, nothing random, no order that a hash map
//!   chooses. Test it natively against wasm; one difference and friends drift apart.
//! - **A state that can be saved and gone back to.** That happens many times a second.
//! - What is only seen or heard kept out of both.
//!
//! A game proves all that with `kit` (a feature, for its tests): friends' devices with a slow
//! connection between them, and a relay on this machine.
//!
//! `words` is what the devices say to each other. Its first bytes begin at [`words::FIRST`], so a
//! game whose phones are controllers in the same room keeps its own messages below that.

use std::fmt::Debug;

pub mod friend;
pub mod hosting;
#[cfg(all(feature = "kit", not(target_arch = "wasm32")))]
pub mod kit;
pub mod online;
mod role;
pub mod words;

pub use role::Role;
use words::{Begin, Turn};

/// Ticks a second, for every game.
pub const HZ: u32 = 60;

/// How many can play: the host and one for each other colour.
pub const MOST: usize = 8;

/// What a device says it is: the game, and this crate. Friends must have the same of both.
pub fn build<G: Game>() -> u32 {
    const OURS: u32 = gfg_stamp::read(env!("GFG_NET_BUILD"));
    G::build() ^ OURS.rotate_left(7)
}

/// What one player's hands say in a tick: a push, and a button.
pub trait Hand: Copy + Default + PartialEq + Debug {
    /// The push, 127 a full one, and whether the button is down.
    fn parts(self) -> ([i8; 2], bool);
    fn of(push: [i8; 2], button: bool) -> Self;
}

/// Something of the game's own that goes in a message: at most about 50 bytes.
pub trait Say: Clone + PartialEq + Debug {
    fn write(&self, out: &mut Vec<u8>);
    /// None for what makes no sense: it came from outside.
    fn read(bytes: &[u8]) -> Option<Self>;
}

/// Nothing to say.
impl Say for () {
    fn write(&self, _out: &mut Vec<u8>) {}
    fn read(bytes: &[u8]) -> Option<()> {
        bytes.is_empty().then_some(())
    }
}

/// Where a game has got to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// Everyone gathers: it begins anew for whoever comes or goes.
    Lobby,
    Play,
    /// The result is up.
    Done,
}

/// Someone in the game now on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Player {
    pub color: usize,
    /// Their device is gone.
    pub away: bool,
}

/// A game as one device has it. `Default` is one that nobody has begun.
///
/// A device has it twice when it is a friend's: once as the host told it, which is only ever
/// `play`ed, and once as the screen shows it, run on ahead with `guess` and put right by `follow`.
pub trait Game: Default {
    type Hand: Hand;
    /// What every device must know to begin the same game: its mode, its size, its seed.
    type Start: Say;
    /// What a player may ask for, for everyone: start, another mode.
    type Ask: Say;
    /// What everyone in the room is told besides the game itself, whenever it changes.
    type News: Say;
    /// What is to be heard of the ticks that were run.
    type Sound: Default;

    /// How many can play together, the host among them: at most [`MOST`].
    const PLACES: usize = MOST;

    /// Which game this is, to the last line: friends must all have the same. gfg-stamp makes it.
    fn build() -> u32;

    fn role(&self) -> &Role<Self::Hand, Self::Start>;
    fn role_mut(&mut self) -> &mut Role<Self::Hand, Self::Start>;

    /// Counts the times a game or its lobby has begun, round and round.
    fn run(&self) -> u8;
    fn phase(&self) -> Phase;
    /// Whether it stands still, with nothing more to come.
    fn is_over(&self) -> bool;
    /// The people in it, bots left out, always in the same order while it lasts.
    /// How a `Turn` has their hands is the game's own business: it may have the bots' too.
    fn players(&self) -> Vec<Player>;
    fn set_away(&mut self, color: usize, away: bool);

    /// Begins as the host said, with `run` as `begin` has it. `role` is already set.
    fn begin(&mut self, begin: &Begin<Self::Start>);
    /// Runs a tick as the host did.
    fn play(&mut self, turn: &Turn<Self::Hand>, sound: &mut Self::Sound);
    /// A sum over the whole game, on the ticks when it is to be compared: about one a second.
    fn sum(&self) -> Option<u32>;

    /// What this device's own player does now.
    fn own(&self) -> Self::Hand;
    /// Runs a tick ahead of what is known: everyone goes on as `said`, but the player here, who
    /// does `own`. Nothing is heard of it, and nothing is won or lost by it.
    fn guess(&mut self, said: &[Self::Hand], own: Self::Hand);
    /// Goes to where `truth` is, and on from there with what this player has done `since`. What
    /// was drawn somewhere else slides over.
    fn follow(&mut self, truth: &Self, said: &[Self::Hand], since: &[Self::Hand]);
    /// As `play`, for someone looking on: this is what they see.
    fn show(&mut self, turn: &Turn<Self::Hand>, sound: &mut Self::Sound) {
        self.play(turn, sound);
    }
    /// Someone looking on has been shown some ticks: whom to look at now.
    fn look_on(&mut self) {}
    /// Many ticks were caught up with at once: not all of that is to be heard.
    fn hush(_sound: &mut Self::Sound) {}
    /// Goes on with `game` in place of its own, as the host this device is by now. What belongs
    /// to the device and its player stays, `role` too.
    fn adopt(&mut self, game: Self);

    /// The host's: gathers these colours in a new lobby.
    fn lobby(&mut self, colors: &[usize]);
    /// The host's, when everyone plays on this one screen: who is here now. Whoever was there may
    /// go on where they are.
    fn gather(&mut self, colors: &[usize]) {
        self.lobby(colors);
    }
    /// A frame begins, on the host's device.
    fn frame(&mut self) {}
    /// Runs a tick, writing it down in `role` (`Role::ticked`).
    fn tick(&mut self, sound: &mut Self::Sound);
    /// What goes on between games, `seconds` more of it, with these colours here.
    fn between(&mut self, _seconds: f32, _here: &[usize]) {}
    /// Does what the player of `color` asks, for everyone here. `now` is any clock's seconds.
    fn ask(&mut self, color: usize, ask: &Self::Ask, here: &[usize], now: f64);

    fn news(&self) -> Option<Self::News> {
        None
    }
    fn set_news(&mut self, _news: Option<Self::News>) {}
    /// Whether friends need not be told that `was` is now `is`.
    fn is_old_news(was: &Option<Self::News>, is: &Option<Self::News>) -> bool {
        was == is
    }
    /// A friend's device: `seconds` more of what the news was about.
    fn wait(&mut self, _seconds: f32) {}

    /// Whether this came from a phone that is only a controller, left over in the room.
    fn is_controller(_bytes: &[u8]) -> bool {
        false
    }
}
