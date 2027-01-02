//! The box for a result, a problem or a warning.

use gpui::{
    App, FontWeight, IntoElement, ParentElement as _, RenderOnce, SharedString, Styled as _,
    Window, div, px,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::label::Label;
use gpui_kit::component::{ActiveTheme as _, Icon, h_flex, v_flex};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Done,
    Failure,
    Warning,
}

/// A box that tells the user about a result or a problem, and what to do.
#[derive(Clone, IntoElement)]
pub(crate) struct Notice {
    kind: Kind,
    title: SharedString,
    advice: SharedString,
}

impl Notice {
    /// Something did not work.
    pub fn failure(title: impl Into<SharedString>, advice: impl Into<SharedString>) -> Self {
        Self {
            kind: Kind::Failure,
            title: title.into(),
            advice: advice.into(),
        }
    }

    /// Something that the user asked for has been done.
    pub fn done(title: impl Into<SharedString>, details: impl Into<SharedString>) -> Self {
        Self {
            kind: Kind::Done,
            ..Self::failure(title, details)
        }
    }

    /// Something needs attention.
    pub fn warning(title: impl Into<SharedString>, advice: impl Into<SharedString>) -> Self {
        Self {
            kind: Kind::Warning,
            ..Self::failure(title, advice)
        }
    }
}

impl RenderOnce for Notice {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let (border, icon_color, icon) = match self.kind {
            Kind::Done => (
                theme.success,
                theme.success_foreground,
                IconName::CircleCheck,
            ),
            Kind::Failure => (theme.danger, theme.red, IconName::CircleAlert),
            Kind::Warning => (theme.warning, theme.warning, IconName::TriangleAlert),
        };

        h_flex()
            .items_start()
            .gap_4()
            .p_4()
            .rounded(theme.radius_lg)
            .border_1()
            .border_color(border)
            .bg(border.opacity(0.12))
            .child(Icon::new(icon).size(px(24.)).text_color(icon_color))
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
