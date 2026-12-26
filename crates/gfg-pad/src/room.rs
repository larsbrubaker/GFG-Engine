//! Room codes, keys and the relay's addresses.

/// A room code's characters: capitals and digits, less I, O, 0 and 1, which read alike.
const CODE: &[u8; 32] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
const KEY: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/// A new room's code: short enough to type from across a room.
pub(crate) fn code() -> Option<String> {
    pick::<6>(CODE)
}

/// What brings one end back to its own place in a room, and nobody else.
pub(crate) fn key() -> Option<String> {
    pick::<24>(KEY)
}

/// Random characters of `from`, whose length must be a power of two so all are as likely.
fn pick<const N: usize>(from: &[u8]) -> Option<String> {
    let mut random = [0u8; N];
    getrandom::fill(&mut random).ok()?;
    let one = |b: &u8| char::from(from[usize::from(*b) & (from.len() - 1)]);
    Some(random.iter().map(one).collect())
}

pub fn is_code(text: &str) -> bool {
    (6..=12).contains(&text.len()) && text.bytes().all(|b| CODE.contains(&b))
}

pub(crate) fn is_key(text: &str) -> bool {
    (16..=64).contains(&text.len()) && text.bytes().all(|b| KEY.contains(&b))
}

/// The relay's address for one end of `room` on the site at `site`: `wss` for an `https` site,
/// `ws` for an `http` one (a test on this machine), None for anything else.
pub(crate) fn socket(site: &str, room: &str, role: &str, key: &str) -> Option<String> {
    let site = site.trim_end_matches('/');
    let (scheme, host) = match site.strip_prefix("https://") {
        Some(host) => ("wss", host),
        None => ("ws", site.strip_prefix("http://")?),
    };
    Some(format!(
        "{scheme}://{host}/api/pads/{room}?role={role}&key={key}"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_and_keys_are_what_the_relay_takes_and_never_the_same() {
        let (a, b) = (code().unwrap(), code().unwrap());
        assert!(is_code(&a) && is_code(&b) && a != b, "{a} {b}");
        let (a, b) = (key().unwrap(), key().unwrap());
        assert!(is_key(&a) && is_key(&b) && a != b);
        for bad in ["", "ABC23", "abc234", "ABC10O", "ABC/34"] {
            assert!(!is_code(bad), "{bad}");
        }
    }

    #[test]
    fn a_rooms_address_follows_its_site() {
        let at = |site| socket(site, "ABC234", "pad", "k");
        assert_eq!(
            at("https://a.example/").as_deref(),
            Some("wss://a.example/api/pads/ABC234?role=pad&key=k")
        );
        assert_eq!(
            at("http://localhost:8787").as_deref(),
            Some("ws://localhost:8787/api/pads/ABC234?role=pad&key=k")
        );
        assert_eq!(at("file:///x"), None);
    }
}
