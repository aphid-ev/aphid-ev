//! What the window shows without a connection: the things to connect to, and
//! why the last connection ended.

use gpui::{
    App, Context, Entity, FontWeight, IntoElement, ParentElement as _, PathPromptOptions,
    Styled as _, div, img, px,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::label::Label;
use gpui_kit::component::{ActiveTheme as _, Disableable as _, Icon, h_flex, v_flex};

use super::MainWindow;
use crate::connection::{Connection, Problem, Target};
use crate::theme;

/// Something to connect to, with its button.
struct Choice {
    target: Target,
    icon: IconName,
    name: &'static str,
    description: &'static str,
    button: Button,
}

impl MainWindow {
    pub(super) fn choices(
        entity: &Entity<Connection>,
        connection: &Connection,
        cx: &App,
    ) -> impl IntoElement + use<> {
        let on_click = |start: fn(&mut Connection, &mut Context<Connection>)| {
            let entity = entity.clone();
            move |_: &_, _: &mut _, cx: &mut App| entity.update(cx, start)
        };
        let choices = [
            Choice {
                target: Target::Interface,
                icon: IconName::Cable,
                name: "CAN/USB interface",
                description: match connection.interface_is_plugged_in() {
                    Some(true) => "Plugged in",
                    Some(false) => "Not plugged in",
                    None => "The ECUs of the car",
                },
                button: Button::new("connect-interface")
                    .label("Connect")
                    .primary()
                    .on_click(on_click(Connection::connect_interface)),
            },
            Choice {
                target: Target::Simulation,
                icon: IconName::Car,
                name: "Simulated car",
                description: "Five ECUs that answer like the real ones",
                button: Button::new("connect-simulation")
                    .label("Start")
                    .on_click(on_click(Connection::connect_simulation)),
            },
            Choice {
                target: Target::Log,
                icon: IconName::File,
                name: "Recorded log",
                description: "A file from this manager, can-usb or candump",
                button: Button::new("connect-log")
                    .label("Open file…")
                    .on_click(on_click(Connection::choose_log)),
            },
        ];
        let theme = cx.theme();

        v_flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .justify_center()
            .gap_6()
            .p_6()
            .child(
                v_flex()
                    .items_center()
                    .gap_2()
                    .child(img(theme::LOGO).size(px(96.)))
                    .child(
                        div()
                            .font_family(theme::DISPLAY_FONT)
                            .font_weight(FontWeight::EXTRA_BOLD)
                            .text_size(px(32.))
                            .child("Aphid·EV"),
                    )
                    .child(
                        Label::new("Nothing is connected. Choose where the data comes from.")
                            .text_color(theme.muted_foreground),
                    ),
            )
            .child(
                v_flex()
                    .w_full()
                    .max_w(px(620.))
                    .gap_3()
                    .children(choices.map(|choice| choice.card(connection, cx)))
                    .children(connection.problem().map(|problem| problem.card(cx))),
            )
    }
}

impl Choice {
    fn card(self, connection: &Connection, cx: &App) -> impl IntoElement + use<> {
        let theme = cx.theme();

        h_flex()
            .gap_4()
            .p_4()
            .rounded(theme.radius_lg)
            .border_1()
            .border_color(theme.border)
            .bg(theme.group_box)
            .child(
                Icon::new(self.icon)
                    .size(px(24.))
                    .text_color(theme.muted_foreground),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(self.name))
                    .child(
                        Label::new(self.description)
                            .text_sm()
                            .text_color(theme.muted_foreground),
                    ),
            )
            .child(
                self.button
                    .min_w(px(104.))
                    .disabled(!connection.can_connect())
                    .loading(connection.connecting() == Some(self.target)),
            )
    }
}

impl Problem {
    fn card(&self, cx: &App) -> impl IntoElement + use<> {
        let theme = cx.theme();

        h_flex()
            .items_start()
            .gap_4()
            .p_4()
            .rounded(theme.radius_lg)
            .border_1()
            .border_color(theme.danger)
            .bg(theme.danger.opacity(0.12))
            .child(
                Icon::new(IconName::CircleAlert)
                    .size(px(24.))
                    .text_color(theme.red),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(Label::new(self.title.clone())),
                    )
                    .child(
                        Label::new(self.advice.clone())
                            .text_sm()
                            .text_color(theme.sidebar_foreground),
                    ),
            )
    }
}

impl Connection {
    /// Asks the user for a log and replays it.
    fn choose_log(&mut self, cx: &mut Context<Self>) {
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Open log".into()),
        });

        cx.spawn(async move |this, cx| {
            let chosen = match chosen.await {
                Ok(Ok(paths)) => Ok(paths.and_then(|mut paths| paths.pop())),
                Ok(Err(error)) => Err(format!("{error:#}")),
                // The dialog went away without an answer.
                Err(_) => Ok(None),
            };
            let _ = this.update(cx, |this, cx| match chosen {
                Ok(Some(path)) => this.open_log(path, cx),
                Ok(None) => {}
                Err(error) => this.fail(
                    Problem::new(
                        "The file dialog could not be opened",
                        crate::capitalized(error),
                    ),
                    cx,
                ),
            });
        })
        .detach();
    }
}
