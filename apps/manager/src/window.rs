//! The main window.

use gpui::{
    App, AppContext as _, Context, IntoElement, ParentElement as _, Render, Styled as _,
    TitlebarOptions, Window, WindowOptions, div, px, size,
};
use gpui_kit::component::ActiveTheme as _;

/// What the main window shows. It has no pages yet.
pub struct MainWindow;

impl Render for MainWindow {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();

        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(theme.background)
            .text_color(theme.muted_foreground)
            .child("Nothing here yet")
    }
}

/// Opens a window that shows the view made by `build`. Ends the program if the
/// window cannot be opened.
pub fn open<V: Render>(
    title: &'static str,
    cx: &mut App,
    build: impl FnOnce(&mut Window, &mut Context<V>) -> V + 'static,
) {
    let options = WindowOptions {
        titlebar: Some(TitlebarOptions {
            title: Some(title.into()),
            ..TitlebarOptions::default()
        }),
        window_min_size: Some(size(px(960.), px(600.))),
        app_id: Some("aphid-manager".into()),
        ..WindowOptions::default()
    };
    let opening = gpui_kit::open_window(options, cx, |window, cx| cx.new(|cx| build(window, cx)));

    cx.spawn(async move |cx| {
        if let Err(error) = opening.await {
            eprintln!("manager: could not open the window: {error:#}");
            cx.update(|cx| cx.quit());
        }
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::TestAppContext;

    #[gpui::test]
    fn the_main_window_opens(cx: &mut TestAppContext) {
        cx.update(|cx| {
            crate::init(cx);
            open("Aphid EV manager", cx, |_, _| MainWindow);
        });
        cx.run_until_parked();

        assert_eq!(cx.windows().len(), 1);
    }
}
