//! What the bus carries. So far it only has the sums.

use gpui::{
    Context, Entity, FontWeight, IntoElement, ParentElement as _, Render, Styled as _, Window, div,
    px,
};
use gpui_kit::component::{ActiveTheme as _, h_flex, v_flex};

use crate::connection::{Connection, Live};
use crate::pages::Page;

pub struct Bus(pub Entity<Connection>);

impl Bus {
    fn rows(live: &Live) -> [(&'static str, String); 4] {
        let monitor = live.monitor();

        [
            ("Load", format!("{:.0} %", live.load_percent())),
            ("Frames received", monitor.frames().to_string()),
            ("Bus errors", monitor.errors().to_string()),
            ("Frames lost on the way", monitor.lost().to_string()),
        ]
    }
}

impl Render for Bus {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let rows = self.0.read(cx).live().map(Self::rows);

        Page::body().child(
            v_flex()
                .max_w(px(420.))
                .children(rows.into_iter().flatten().map(|(name, value)| {
                    h_flex()
                        .justify_between()
                        .py_2()
                        .border_b_1()
                        .border_color(theme.border)
                        .child(div().text_color(theme.muted_foreground).child(name))
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(value))
                })),
        )
    }
}
