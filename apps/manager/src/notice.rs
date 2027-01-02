//! The box for a problem.

use gpui::{
    App, FontWeight, IntoElement, ParentElement as _, RenderOnce, SharedString, Styled as _,
    Window, div, px,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::label::Label;
use gpui_kit::component::{ActiveTheme as _, Icon, h_flex, v_flex};

/// A box that tells the user about a problem and what to do.
#[derive(IntoElement)]
pub(crate) struct Notice {
    title: SharedString,
    advice: SharedString,
}

impl Notice {
    /// Something did not work.
    pub fn failure(title: impl Into<SharedString>, advice: impl Into<SharedString>) -> Self {
        Self {
            title: title.into(),
            advice: advice.into(),
        }
    }
}

impl RenderOnce for Notice {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let (border, icon) = (theme.danger, theme.red);

        h_flex()
            .items_start()
            .gap_4()
            .p_4()
            .rounded(theme.radius_lg)
            .border_1()
            .border_color(border)
            .bg(border.opacity(0.12))
            .child(
                Icon::new(IconName::CircleAlert)
                    .size(px(24.))
                    .text_color(icon),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(Label::new(self.title)),
                    )
                    .child(
                        Label::new(self.advice)
                            .text_sm()
                            .text_color(theme.sidebar_foreground),
                    ),
            )
    }
}
