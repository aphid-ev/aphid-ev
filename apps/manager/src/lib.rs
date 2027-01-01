//! The window of the manager. What it does on the bus is in `manager-core`.

pub mod plot;
pub mod window;

use gpui::App;
use gpui_kit::component::{Theme, ThemeMode};

/// Prepares the toolkit. Call it once, before the first window opens.
pub fn init(cx: &mut App) {
    gpui_kit::init(cx);
    Theme::change(ThemeMode::Dark, None, cx);

    cx.on_window_closed(|cx, _| {
        if cx.windows().is_empty() {
            cx.quit();
        }
    })
    .detach();
}
