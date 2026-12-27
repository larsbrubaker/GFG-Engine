//! The site's menu, seen from the game. The site puts a tab on every game's page that opens its own
//! menu, and says so on `window` with a `gfg:menu` event whose detail is `{ open }`. Off the site
//! there is no menu and the event never comes.

use wasm_bindgen::prelude::*;

/// Runs `then` with whether the menu is open, each time that changes: time to hold the clock, or
/// let it go.
pub fn on_menu(
    window: &web_sys::Window,
    mut then: impl FnMut(bool) + 'static,
) -> Result<(), JsValue> {
    let get = |on: &JsValue, name: &str| js_sys::Reflect::get(on, &name.into()).ok();
    let heard = Closure::<dyn FnMut(JsValue)>::new(move |event: JsValue| {
        let open = get(&event, "detail").and_then(|d| get(&d, "open"));
        if let Some(open) = open.and_then(|o| o.as_bool()) {
            then(open);
        }
    });
    window.add_event_listener_with_callback("gfg:menu", heard.as_ref().unchecked_ref())?;
    // It listens for as long as the page is there.
    heard.forget();
    Ok(())
}
