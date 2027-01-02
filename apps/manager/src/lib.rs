//! The window of the manager. What it does on the bus is in `manager-core`.

pub mod connection;
mod notice;
pub mod pages;
pub mod plot;
#[cfg(test)]
mod test_window;
pub mod theme;
pub mod window;

use gpui::App;

/// Prepares the toolkit. Call it once, before the first window opens.
pub fn init(cx: &mut App) {
    gpui_kit::init(cx);
    theme::apply(cx);

    cx.on_window_closed(|cx, _| {
        if cx.windows().is_empty() {
            cx.quit();
        }
    })
    .detach();
}

/// `text` as the start of a sentence.
pub(crate) fn capitalized(text: impl Into<String>) -> String {
    let mut text = text.into();
    if let Some(first) = text.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    text
}
