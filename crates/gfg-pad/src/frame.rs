//! The relay's frames: short binary messages whose first byte says what they are.

use crate::SEATS;

/// The longest message each way, in bytes; the relay drops longer ones.
pub const MOST_TO_HOST: usize = 64;
pub const MOST_TO_PAD: usize = 64;

/// What the relay tells the game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FromPad<'a> {
    Said(usize, &'a [u8]),
    Here(usize),
    Away(usize),
    /// The first frame: the room is this game's.
    Yours,
}

/// What the relay tells a phone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FromHost<'a> {
    Said(&'a [u8]),
    /// The first frame: the phone's seat, and whether the game is in the room.
    Seated {
        seat: usize,
        host: bool,
    },
    Host(bool),
}

/// The game's frame that lets any phone's end take the room over once the game is gone.
pub const HEIRS: [u8; 1] = [2];

pub fn to_host(frame: &[u8]) -> Option<FromPad<'_>> {
    if frame == [3] {
        return Some(FromPad::Yours);
    }
    let (&kind, rest) = frame.split_first()?;
    let (&seat, body) = rest.split_first()?;
    let seat = usize::from(seat);
    match (kind, body) {
        _ if seat >= SEATS => None,
        (0, body) => Some(FromPad::Said(seat, body)),
        (1, []) => Some(FromPad::Here(seat)),
        (2, []) => Some(FromPad::Away(seat)),
        _ => None,
    }
}

pub fn to_pad(frame: &[u8]) -> Option<FromHost<'_>> {
    match frame {
        [0, body @ ..] => Some(FromHost::Said(body)),
        [1, seat, host] if usize::from(*seat) < SEATS => Some(FromHost::Seated {
            seat: usize::from(*seat),
            host: *host == 1,
        }),
        [2, host] => Some(FromHost::Host(*host == 1)),
        _ => None,
    }
}

/// The game's frame for one seat.
pub fn say(seat: u8, body: &[u8]) -> Vec<u8> {
    debug_assert!(body.len() <= MOST_TO_PAD);
    [&[0, seat], body].concat()
}

/// A phone's frame for the game.
pub fn said(body: &[u8]) -> Vec<u8> {
    debug_assert!(body.len() <= MOST_TO_HOST);
    [&[0], body].concat()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_read_as_the_plan_writes_them() {
        assert_eq!(to_host(&[0, 3, 9, 8]), Some(FromPad::Said(3, &[9, 8])));
        assert_eq!(to_host(&[1, 7]), Some(FromPad::Here(7)));
        assert_eq!(to_host(&[2, 0]), Some(FromPad::Away(0)));
        assert_eq!(to_host(&[3]), Some(FromPad::Yours));
        assert_eq!(to_pad(&[0, 5]), Some(FromHost::Said(&[5])));
        assert_eq!(
            to_pad(&[1, 2, 1]),
            Some(FromHost::Seated {
                seat: 2,
                host: true
            })
        );
        assert_eq!(to_pad(&[2, 0]), Some(FromHost::Host(false)));
        assert_eq!(say(255, &[1, 2]), [0, 255, 1, 2]);
        assert_eq!(said(&[1, 2]), [0, 1, 2]);
    }

    #[test]
    fn anything_else_is_nothing() {
        for f in [
            &[][..],
            &[0],
            &[1],
            &[1, 8],
            &[0, 9, 1],
            &[3, 0],
            &[1, 0, 0],
        ] {
            assert_eq!(to_host(f), None, "{f:?}");
        }
        for f in [&[][..], &[1], &[1, 0], &[1, 8, 0], &[2], &[9, 1]] {
            assert_eq!(to_pad(f), None, "{f:?}");
        }
    }
}
