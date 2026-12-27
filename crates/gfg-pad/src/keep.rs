//! What an end of a room remembers for as long as its browser tab is open, so a reload finds the
//! same room and the same seat. Two tabs are two players. On a desktop it is made anew each run.

/// Keeps something new as `name`, in place of what was there.
#[cfg(target_arch = "wasm32")]
pub fn renew(name: &str, make: fn() -> Option<String>) -> Option<String> {
    let new = make()?;
    let storage = web_sys::window().and_then(|w| w.session_storage().ok().flatten());
    if let Some(s) = storage {
        // A browser that will not keep it only takes a new seat after a reload.
        let _ = s.set_item(name, &new);
    }
    Some(new)
}

#[cfg(not(target_arch = "wasm32"))]
pub fn renew(_name: &str, make: fn() -> Option<String>) -> Option<String> {
    make()
}

/// What is kept as `name` if it is still `good`, or else what `make` makes, kept from now on.
#[cfg(target_arch = "wasm32")]
pub fn kept(name: &str, good: fn(&str) -> bool, make: fn() -> Option<String>) -> Option<String> {
    let storage = web_sys::window().and_then(|w| w.session_storage().ok().flatten());
    let old = storage
        .as_ref()
        .and_then(|s| s.get_item(name).ok().flatten());
    if let Some(old) = old.filter(|o| good(o)) {
        return Some(old);
    }
    renew(name, make)
}

#[cfg(not(target_arch = "wasm32"))]
pub fn kept(_name: &str, _good: fn(&str) -> bool, make: fn() -> Option<String>) -> Option<String> {
    make()
}
