//! The phone the page is on: whether it is one, shaking it, and its motion sensor.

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
/// shell asks as the finger comes down, which iOS may refuse; asking again as it lifts costs
/// nothing. Once allowed, the shell listens from the next tap on, without a prompt, so a game says
/// to tap once while `Steering::tilt_silent`. Call it from
/// `on_tap`, and only for a player who wants tilt.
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
        let granted = wasm_bindgen_futures::JsFuture::from(answer)
            .await
            .is_ok_and(|v| v.as_string().as_deref() == Some("granted"));
        if granted && !agg_gui::tilt::is_enabled() {
            agg_gui::tilt::request_enable();
        }
    });
}
