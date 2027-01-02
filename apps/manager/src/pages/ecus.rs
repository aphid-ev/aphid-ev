//! The ECUs of the car. The list is not built yet.

use gpui::{Context, IntoElement, ParentElement as _, Render, Styled as _, Window, div};
use gpui_kit::component::ActiveTheme as _;

pub struct Ecus;

impl Render for Ecus {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .text_color(cx.theme().muted_foreground)
            .child("The list of the ECUs is not built yet.")
    }
}
