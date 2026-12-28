//! The phone the page is on: whether it is one, shaking it, its motion sensor, and sending a link
//! from it.

use wasm_bindgen::prelude::*;
use web_sys::Window;

/// Whether this is a phone: fingers only, on a screen too small to share.
pub fn is_phone(window: &Window) -> bool {
    let touch = window.match_media("(hover: none) and (pointer: coarse)");
    let touch = touch.ok().flatten().is_some_and(|m| m.matches());
    let small = window.screen().is_ok_and(|s| {
        let side = |v: Result<i32, JsValue>| v.unwrap_or(i32::MAX);
        side(s.width()).min(side(s.height())) < 600
    });
    touch && small
}

/// Shakes the phone for this many thousandths of a second. iPhones have no way to; there it does
/// nothing.
pub fn buzz(long: u32) {
    if let Some(window) = web_sys::window().filter(|_| long > 0) {
        window.navigator().vibrate_with_duration(long);
    }
}

/// Runs `then` in each finished tap, click or key press for as long as the page is open.
pub fn on_tap(window: &Window, then: impl FnMut() + 'static) -> Result<(), JsValue> {
    let then = Closure::<dyn FnMut()>::new(then);
    for event in ["touchend", "click", "keydown"] {
        window.add_event_listener_with_callback(event, then.as_ref().unchecked_ref())?;
    }
    then.forget();
    Ok(())
}

/// iOS gives the motion sensor only to a page that asks for it inside a finished tap. agg-gui's web
/// shell asks in the tap after a game wants tilt; asked here, the tap that picked tilt does. Once
/// allowed, the shell listens without another tap; refused, `agg_gui::tilt::is_refused` says so.
/// Call it from `on_tap`, and only for a player who wants tilt.
pub fn ask_for_tilt() {
    if agg_gui::tilt::is_enabled() {
        return;
    }
    let get = |on: &JsValue, name: &str| js_sys::Reflect::get(on, &name.into()).ok();
    let Some(class) = get(&js_sys::global(), "DeviceOrientationEvent") else {
        return;
    };
    let ask = get(&class, "requestPermission").and_then(|f| f.dyn_into::<js_sys::Function>().ok());
    let answer = ask
        .and_then(|ask| ask.call0(&class).ok())
        .and_then(|p| p.dyn_into::<js_sys::Promise>().ok());
    let Some(answer) = answer else {
        return;
    };
    wasm_bindgen_futures::spawn_local(async move {
        // An error is a browser that saw no tap and asked nobody.
        let Ok(said) = wasm_bindgen_futures::JsFuture::from(answer).await else {
            return;
        };
        if agg_gui::tilt::is_enabled() {
            return;
        }
        match said.as_string().as_deref() {
            Some("granted") => agg_gui::tilt::request_enable(),
            _ => agg_gui::tilt::set_refused(),
        }
    });
}

/// Hands `page` to whatever this device sends things with, or puts it on the clipboard: true if it
/// did that. `title` is the game's name and `text` goes with the link. Browsers allow both only
/// inside a finished tap: call it from `on_tap`.
pub fn send(window: &Window, title: &str, text: &str, page: &str) -> bool {
    let navigator = window.navigator();
    let get = |on: &JsValue, name: &str| js_sys::Reflect::get(on, &name.into()).ok();
    let share = get(&navigator, "share").and_then(|f| f.dyn_into::<js_sys::Function>().ok());
    if let (true, Some(share)) = (is_phone(window), share) {
        let what = js_sys::Object::new();
        for (name, text) in [("title", title), ("text", text), ("url", page)] {
            let _ = js_sys::Reflect::set(&what, &name.into(), &text.into());
        }
        settled(share.call1(&navigator, &what).ok());
        return false;
    }
    let board = get(&navigator, "clipboard").filter(|b| b.is_object());
    let write = board.as_ref().and_then(|b| get(b, "writeText"));
    let write = write.and_then(|f| f.dyn_into::<js_sys::Function>().ok());
    match (board, write) {
        (Some(board), Some(write)) => {
            settled(write.call1(&board, &page.into()).ok());
            true
        }
        _ => false,
    }
}

/// Lets a promise end as it will: someone who shares nothing after all is not an error.
fn settled(promise: Option<JsValue>) {
    if let Some(p) = promise.and_then(|p| p.dyn_into::<js_sys::Promise>().ok()) {
        wasm_bindgen_futures::spawn_local(async move {
            let _ = wasm_bindgen_futures::JsFuture::from(p).await;
        });
    }
}
