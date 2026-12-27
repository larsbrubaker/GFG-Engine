//! What the devices of friends tell each other, in the relay's small messages (`gfg_pad::frame`).
//! The host says which game begins and with whom, and then every tick what each player's hands
//! said; from that alone every device runs the same game.

use gfg_pad::frame::MOST_TO_PAD;

use crate::{Hand, Say, MOST};

/// The lowest first byte of any of these.
pub const FIRST: u8 = 64;

const HELLO: u8 = 64;
const BEGIN: u8 = 65;
const TICKS: u8 = 66;
const CHECK: u8 = 67;
const FULL: u8 = 68;
const HANDS: u8 = 69;
const HI: u8 = 70;
const ASK: u8 = 71;
const NEWS: u8 = 72;
const STILL: u8 = 73;
const NEW_HOST: u8 = 74;
const GOES: u8 = 75;
const GIVE: u8 = 76;
const COUNT: u8 = 77;
const HEIR: u8 = 78;

/// How many ticks of this many players' hands one message takes.
pub fn turns_that_fit(players: usize) -> usize {
    (MOST_TO_PAD - 8) / (2 + 2 * players)
}
/// How many ticks of a friend's own hand go in one of theirs.
pub const HANDS_EACH: usize = 4;

/// How a game, or its lobby, begins.
#[derive(Clone, Debug, PartialEq)]
pub struct Begin<S> {
    /// Which host's it is.
    pub id: u16,
    pub run: u8,
    pub colors: Vec<usize>,
    pub start: S,
}

/// One tick as a friend hears it.
#[derive(Clone, Debug, PartialEq)]
pub struct Turn<H> {
    pub said: Vec<H>,
    /// A bit for each player who is gone.
    pub away: u8,
}

/// How far each friend is with the game now on, as they said.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Has {
    /// Nothing of it.
    Nothing,
    /// Nothing, and they know: they are here for the next. The host may have lost sight of them.
    Here,
    /// This many ticks of the host's game `id`, in its `run`.
    Ticks { id: u16, run: u8, ticks: u32 },
    /// They cannot follow this one: their device made something else of it.
    Lost,
}

/// The host to one friend.
#[derive(Clone, Debug, PartialEq)]
pub enum ToFriend<H, S, N> {
    /// The friend's colour, and the host's own if it has one.
    Hello {
        color: usize,
        host: Option<usize>,
        build: u32,
    },
    /// The host's game is of another day than this one.
    Foreign,
    /// There are eight already.
    Full,
    Begin(Begin<S>),
    /// Ticks of a run, after the first `from` of them. `used` is the number of the friend's own
    /// hand that comes next.
    Ticks {
        run: u8,
        from: u32,
        used: u8,
        turns: Vec<Turn<H>>,
    },
    /// What the game came to after this many ticks.
    Check(u32, u32),
    /// What the game has to tell everyone besides, if anything.
    News(Option<N>),
    /// Nothing has happened, but the host is there.
    Still,
    /// The host leaves, and this friend is to go on in its place.
    Heir,
    /// This is the host now, of this number and colour: who are you, and how much have you?
    NewHost(u16, Option<usize>),
    /// The game this friend has goes on as this host's.
    Goes(u16, Option<usize>),
    /// The new host has only this many ticks: send the rest.
    Give(u32),
    /// It goes on when this has counted down to 0.
    Count(u8),
}

/// A friend to the host.
#[derive(Clone, Debug, PartialEq)]
pub enum ToHost<H, A> {
    /// Here I am, with this `build`, the colour I had, if any, and this much of the game.
    Hi(u32, Option<usize>, Has),
    Hands(HandsSaid<H>),
    /// Would you do this for everyone.
    Ask(A),
    /// Ticks the new host asked for, after the first `from`.
    Ticks {
        run: u8,
        from: u32,
        turns: Vec<Turn<H>>,
    },
}

/// What its hands said in the ticks from the `from`th of a run on.
#[derive(Clone, Debug, PartialEq)]
pub struct HandsSaid<H> {
    pub run: u8,
    pub from: u8,
    pub said: Vec<H>,
}

fn hand<H: Hand>([x, y]: [u8; 2], button: bool) -> H {
    // -128 is not something a hand says.
    let axis = |v: u8| (v as i8).max(-127);
    H::of([axis(x), axis(y)], button)
}

/// A colour, or that there is none.
fn of(color: Option<usize>) -> u8 {
    color.map_or(255, |c| c as u8)
}

fn one(byte: u8) -> Option<usize> {
    (usize::from(byte) < MOST).then_some(byte.into())
}

fn long([a, b, c, d]: [u8; 4]) -> u32 {
    u32::from_le_bytes([a, b, c, d])
}

fn ticks<H: Hand>(run: u8, from: u32, used: u8, turns: &[Turn<H>]) -> Vec<u8> {
    let players = turns.first().map_or(0, |t| t.said.len());
    let mut out = vec![TICKS, used, players as u8, run];
    out.extend(from.to_le_bytes());
    for t in turns {
        let buttons = t.said.iter().enumerate();
        let buttons = buttons.map(|(i, h)| u8::from(h.parts().1) << i);
        out.extend([t.away, buttons.fold(0, |a, b| a | b)]);
        out.extend(t.said.iter().flat_map(|h| h.parts().0.map(|v| v as u8)));
    }
    out
}

/// The run, the ticks before these, the number of the hand that comes next, and the ticks.
fn read_ticks<H: Hand>(bytes: &[u8]) -> Option<(u8, u32, u8, Vec<Turn<H>>)> {
    let [TICKS, used, players @ 0..=8, run, f0, f1, f2, f3, ticks @ ..] = bytes else {
        return None;
    };
    let each = 2 + 2 * usize::from(*players);
    if ticks.len() % each != 0 {
        return None;
    }
    let turn = |t: &[u8]| Turn {
        away: t[0],
        said: (t[2..].as_chunks().0.iter().enumerate())
            .map(|(i, p)| hand(*p, t[1] >> i & 1 == 1))
            .collect(),
    };
    let turns = ticks.chunks_exact(each).map(turn).collect();
    Some((*run, long([*f0, *f1, *f2, *f3]), *used, turns))
}

fn with<T: Say>(kind: &[u8], what: &T) -> Vec<u8> {
    let mut out = kind.to_vec();
    what.write(&mut out);
    out
}

impl<H: Hand, A: Say> ToHost<H, A> {
    pub fn bytes(&self) -> Vec<u8> {
        match self {
            ToHost::Hi(build, color, has) => {
                let mut out = [&[HI][..], &build.to_le_bytes(), &[of(*color)]].concat();
                match has {
                    Has::Nothing => {}
                    Has::Lost => out.push(0),
                    Has::Here => out.push(1),
                    Has::Ticks { id, run, ticks } => {
                        out.extend(id.to_le_bytes());
                        out.push(*run);
                        out.extend(ticks.to_le_bytes());
                    }
                }
                out
            }
            ToHost::Hands(hands) => hands.bytes(),
            ToHost::Ask(ask) => with(&[ASK], ask),
            ToHost::Ticks { run, from, turns } => ticks(*run, *from, 0, turns),
        }
    }

    pub fn read(bytes: &[u8]) -> Option<ToHost<H, A>> {
        match bytes {
            [HI, a, b, c, d, color, has @ ..] => {
                let has = match *has {
                    [] => Has::Nothing,
                    [0] => Has::Lost,
                    [1] => Has::Here,
                    [i0, i1, run, a, b, c, d] => Has::Ticks {
                        id: u16::from_le_bytes([i0, i1]),
                        run,
                        ticks: long([a, b, c, d]),
                    },
                    _ => return None,
                };
                Some(ToHost::Hi(long([*a, *b, *c, *d]), one(*color), has))
            }
            [ASK, ask @ ..] => A::read(ask).map(ToHost::Ask),
            [TICKS, ..] => {
                read_ticks(bytes).map(|(run, from, _, turns)| ToHost::Ticks { run, from, turns })
            }
            _ => HandsSaid::read(bytes).map(ToHost::Hands),
        }
    }
}

impl<H: Hand, S: Say, N: Say> ToFriend<H, S, N> {
    pub fn bytes(&self) -> Vec<u8> {
        match self {
            ToFriend::Hello { color, host, build } => {
                [&[HELLO, *color as u8, of(*host)][..], &build.to_le_bytes()].concat()
            }
            ToFriend::Foreign => vec![HELLO],
            ToFriend::Full => vec![FULL],
            ToFriend::Begin(Begin {
                id,
                run,
                colors,
                start,
            }) => {
                let mut out = vec![BEGIN, *run];
                out.extend(id.to_le_bytes());
                out.push(colors.len() as u8);
                out.extend(colors.iter().map(|c| *c as u8));
                start.write(&mut out);
                out
            }
            ToFriend::Ticks {
                run,
                from,
                used,
                turns,
            } => ticks(*run, *from, *used, turns),
            ToFriend::Check(at, sum) => {
                [&[CHECK][..], &at.to_le_bytes(), &sum.to_le_bytes()].concat()
            }
            ToFriend::News(None) => vec![NEWS, 0],
            ToFriend::News(Some(news)) => with(&[NEWS, 1], news),
            ToFriend::Still => vec![STILL],
            ToFriend::Heir => vec![HEIR],
            ToFriend::NewHost(id, host) => {
                [&[NEW_HOST][..], &id.to_le_bytes(), &[of(*host)]].concat()
            }
            ToFriend::Goes(id, host) => [&[GOES][..], &id.to_le_bytes(), &[of(*host)]].concat(),
            ToFriend::Give(from) => [&[GIVE][..], &from.to_le_bytes()].concat(),
            ToFriend::Count(n) => vec![COUNT, *n],
        }
    }

    pub fn read(bytes: &[u8]) -> Option<ToFriend<H, S, N>> {
        match bytes {
            [HELLO, color @ 0..8, host, a, b, c, d] => Some(ToFriend::Hello {
                color: usize::from(*color),
                host: one(*host),
                build: long([*a, *b, *c, *d]),
            }),
            // Another day's may say it at another length.
            [HELLO, ..] => Some(ToFriend::Foreign),
            [FULL] => Some(ToFriend::Full),
            [BEGIN, run, i0, i1, many @ 0..=8, rest @ ..] => {
                let (colors, start) = rest.split_at_checked(usize::from(*many))?;
                let colors: Option<Vec<usize>> = colors.iter().map(|c| one(*c)).collect();
                let colors = colors?;
                // Two of one colour would be two hands on one player.
                let twice = |i: usize| colors[..i].contains(&colors[i]);
                if (0..colors.len()).any(twice) {
                    return None;
                }
                Some(ToFriend::Begin(Begin {
                    id: u16::from_le_bytes([*i0, *i1]),
                    run: *run,
                    start: S::read(start)?,
                    colors,
                }))
            }
            [TICKS, ..] => {
                let (run, from, used, turns) = read_ticks(bytes)?;
                Some(ToFriend::Ticks {
                    run,
                    from,
                    used,
                    turns,
                })
            }
            [NEWS, 0] => Some(ToFriend::News(None)),
            [NEWS, 1, news @ ..] => N::read(news).map(|n| ToFriend::News(Some(n))),
            [STILL] => Some(ToFriend::Still),
            [HEIR] => Some(ToFriend::Heir),
            [NEW_HOST, a, b, host] => {
                Some(ToFriend::NewHost(u16::from_le_bytes([*a, *b]), one(*host)))
            }
            [GOES, a, b, host] => Some(ToFriend::Goes(u16::from_le_bytes([*a, *b]), one(*host))),
            [GIVE, a, b, c, d] => Some(ToFriend::Give(long([*a, *b, *c, *d]))),
            [COUNT, n @ 0..=9] => Some(ToFriend::Count(*n)),
            [CHECK, a, b, c, d, e, f, g, h] => Some(ToFriend::Check(
                long([*a, *b, *c, *d]),
                long([*e, *f, *g, *h]),
            )),
            _ => None,
        }
    }
}

impl<H: Hand> HandsSaid<H> {
    pub fn bytes(&self) -> Vec<u8> {
        let mut out = vec![HANDS, self.run, self.from];
        for h in &self.said {
            let ([x, y], button) = h.parts();
            out.extend([x as u8, y as u8, u8::from(button)]);
        }
        out
    }

    pub fn read(bytes: &[u8]) -> Option<HandsSaid<H>> {
        let [HANDS, run, from, said @ ..] = bytes else {
            return None;
        };
        let (said, rest) = said.as_chunks::<3>();
        (rest.is_empty()).then(|| HandsSaid {
            run: *run,
            from: *from,
            said: said
                .iter()
                .map(|[x, y, b]| hand([*x, *y], *b == 1))
                .collect(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, Copy, Debug, Default, PartialEq)]
    struct Push([i8; 2], bool);

    impl Hand for Push {
        fn parts(self) -> ([i8; 2], bool) {
            (self.0, self.1)
        }
        fn of(push: [i8; 2], button: bool) -> Push {
            Push(push, button)
        }
    }

    /// As much of a game's own as may go in a message.
    #[derive(Clone, Debug, PartialEq)]
    struct Own(Vec<u8>);

    impl Say for Own {
        fn write(&self, out: &mut Vec<u8>) {
            out.extend(&self.0);
        }
        fn read(bytes: &[u8]) -> Option<Own> {
            (bytes.len() <= 48).then(|| Own(bytes.to_vec()))
        }
    }

    type Down = ToFriend<Push, Own, Own>;
    type Up = ToHost<Push, Own>;

    fn turns(players: usize) -> Vec<Turn<Push>> {
        let hand = |i: usize| Push([i as i8 * 18, -127], i.is_multiple_of(2));
        let turn = Turn {
            said: (0..players).map(hand).collect(),
            away: 0b101,
        };
        vec![turn; turns_that_fit(players)]
    }

    #[test]
    fn what_is_said_is_what_is_heard_and_fits() {
        let own = Own((0..48).collect());
        let mut all = vec![
            Down::Hello {
                color: 7,
                host: Some(3),
                build: u32::MAX,
            },
            Down::Hello {
                color: 0,
                host: None,
                build: 1,
            },
            Down::Foreign,
            Down::Full,
            Down::Begin(Begin {
                id: 60_000,
                run: 255,
                colors: (0..8).collect(),
                start: own.clone(),
            }),
            Down::Check(70_000, u32::MAX),
            Down::News(None),
            Down::News(Some(own.clone())),
            Down::Still,
            Down::Heir,
            Down::NewHost(513, None),
            Down::Goes(513, Some(2)),
            Down::Give(70_000),
            Down::Count(3),
        ];
        all.extend((1..=8).map(|n| Down::Ticks {
            run: 9,
            from: 70_000,
            used: 200,
            turns: turns(n),
        }));
        for m in all {
            let bytes = m.bytes();
            assert!(bytes.len() <= MOST_TO_PAD, "{m:?}: {}", bytes.len());
            assert!(bytes[0] >= FIRST);
            assert_eq!(Down::read(&bytes), Some(m));
        }
        let has = Has::Ticks {
            id: 9,
            run: 200,
            ticks: 70_000,
        };
        let mut all: Vec<Up> = [Has::Nothing, Has::Here, Has::Lost, has]
            .map(|has| Up::Hi(77, Some(4), has))
            .to_vec();
        all.push(Up::Hi(0, None, Has::Nothing));
        all.push(Up::Ask(own));
        all.push(Up::Hands(HandsSaid {
            run: 3,
            from: 250,
            said: vec![Push([-127, 127], true); HANDS_EACH],
        }));
        all.extend((1..=8).map(|n| Up::Ticks {
            run: 1,
            from: 2,
            turns: turns(n),
        }));
        for m in all {
            let bytes = m.bytes();
            assert!(bytes.len() <= gfg_pad::frame::MOST_TO_HOST, "{m:?}");
            assert_eq!(Up::read(&bytes), Some(m));
        }
    }

    #[test]
    fn nonsense_is_not_heard() {
        // Half a tick, a colour there is not, two of one colour, and half a hand.
        assert_eq!(Down::read(&[TICKS, 0, 2, 0, 0, 0, 0, 0, 0, 0, 1]), None);
        assert_eq!(Down::read(&[BEGIN, 0, 0, 0, 1, 8]), None);
        assert_eq!(Down::read(&[BEGIN, 0, 0, 0, 2, 3, 3]), None);
        assert_eq!(Down::read(&[BEGIN, 0, 0, 0, 3, 1]), None);
        assert_eq!(Up::read(&[HANDS, 0, 0, 1]), None);
        for first in (0..FIRST).chain(HEIR + 1..=255) {
            assert_eq!(Down::read(&[first, 0, 0]), None);
            assert_eq!(Up::read(&[first, 0, 0]), None);
        }
        // A push no hand makes is one it does, and every device reads it the same.
        let hands = Up::read(&[HANDS, 0, 0, 128, 0, 0]);
        let Some(Up::Hands(hands)) = hands else {
            panic!("{hands:?}")
        };
        assert_eq!(hands.said, [Push([-127, 0], false)]);
    }
}
