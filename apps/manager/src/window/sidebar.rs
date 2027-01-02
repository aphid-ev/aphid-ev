//! The sidebar: what the window is connected to, the pages of the area and
//! the state of the bus.

use gpui::{App, Context, FontWeight, Hsla, IntoElement, ParentElement as _, Styled as _, div, px};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::Button;
use gpui_kit::component::label::Label;
use gpui_kit::component::{ActiveTheme as _, Icon, Sizable as _, h_flex, v_flex};
use manager_core::monitor::BusStatus;
use manager_core::session::Source;

use super::MainWindow;
use crate::capitalized;
use crate::connection::{BusRecording, Live, Updating};

/// The bus in one line, with an icon so that the colour is not the only sign.
struct BusLine {
    icon: IconName,
    color: Hsla,
    text: String,
}

impl BusLine {
    fn of(live: &Live, cx: &App) -> Self {
        let theme = cx.theme();
        if live.log_ended().is_some() {
            return Self {
                icon: IconName::CircleCheck,
                color: theme.muted_foreground,
                text: "Log ended".into(),
            };
        }

        let (icon, color) = match live.status() {
            BusStatus::Active => (IconName::CircleCheck, theme.sidebar_accent_foreground),
            BusStatus::Silent => (IconName::CircleAlert, theme.warning),
            BusStatus::Errors | BusStatus::ErrorPassive => (IconName::TriangleAlert, theme.red),
            BusStatus::BusOff => (IconName::CircleX, theme.red),
        };
        Self {
            icon,
            color,
            text: live.status().to_string(),
        }
    }
}

impl MainWindow {
    pub(super) fn sidebar(&self, live: &Live, cx: &Context<Self>) -> impl IntoElement + use<> {
        let (source, details) = match live.source() {
            Source::Interface(info) => (
                "CAN/USB interface",
                format!("Firmware {}", info.firmware_version),
            ),
            Source::Simulated => ("Simulated car", "No hardware connected".into()),
            Source::Log(path) => (
                "Recorded log",
                path.file_name()
                    .unwrap_or(path.as_os_str())
                    .display()
                    .to_string(),
            ),
        };
        let bus = BusLine::of(live, cx);
        let load = format!("{:.0} %", live.load_percent());
        let pages = self.area_pages(cx);
        let theme = cx.theme();

        v_flex()
            .flex_shrink_0()
            .w(px(216.))
            .bg(theme.sidebar)
            .text_color(theme.sidebar_foreground)
            .border_r_1()
            .border_color(theme.sidebar_border)
            .child(
                v_flex()
                    .gap_1()
                    .p_3()
                    .border_b_1()
                    .border_color(theme.sidebar_border)
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme.foreground)
                            .child(Label::new(source)),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(theme.muted_foreground)
                            .truncate()
                            .child(details),
                    )
                    .child(
                        Button::new("disconnect")
                            .mt_2()
                            .w_full()
                            .icon(Icon::new(IconName::Unplug))
                            .label("Disconnect")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.disconnect(window, cx);
                            })),
                    ),
            )
            .child(pages)
            .children(
                live.recording()
                    .and_then(|recording| Self::recording_line(recording, cx)),
            )
            .children(
                live.update()
                    .and_then(|update| Self::update_line(update, cx)),
            )
            .child(
                h_flex()
                    .flex_shrink_0()
                    .gap_2()
                    .p_3()
                    .border_t_1()
                    .border_color(theme.sidebar_border)
                    .child(Icon::new(bus.icon).small().text_color(bus.color))
                    .child(Label::new(bus.text).flex_1())
                    .child(div().text_color(theme.muted_foreground).child(load)),
            )
    }

    /// The recording, on every page. `None` when it has ended in order.
    fn recording_line(recording: &BusRecording, cx: &App) -> Option<impl IntoElement + use<>> {
        let theme = cx.theme();
        let (icon, text) = match recording.problem() {
            Some(problem) => (IconName::TriangleAlert, problem.title.clone()),
            None if recording.is_running() => (IconName::CircleDot, "Recording".into()),
            None => return None,
        };
        let muted = |text: String| {
            Label::new(text)
                .text_sm()
                .text_color(theme.muted_foreground)
        };

        Some(
            v_flex()
                .flex_shrink_0()
                .gap_1()
                .p_3()
                .border_t_1()
                .border_color(theme.sidebar_border)
                .child(
                    h_flex()
                        .gap_2()
                        .child(
                            Icon::new(icon)
                                .small()
                                .flex_shrink_0()
                                .text_color(theme.red),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(Label::new(text).text_color(theme.red)),
                        ),
                )
                .child(div().truncate().child(muted(recording.file_name())))
                .child(muted(format!("{} frames", recording.frames()))),
        )
    }

    /// How far the update is, on every page. `None` when it is done.
    fn update_line(update: &Updating, cx: &App) -> Option<impl IntoElement + use<>> {
        let theme = cx.theme();
        let (number, ecu) = update.current()?;
        let name = ecu.node.name().unwrap_or("ECU");
        let (icon, color, text) = if update.is_running() {
            let count = update.ecus().len();
            (
                IconName::CircleArrowUp,
                theme.success_foreground,
                capitalized(format!("{name}, {number} of {count}")),
            )
        } else {
            (
                IconName::TriangleAlert,
                theme.red,
                format!("Stopped at the {name}"),
            )
        };

        Some(
            v_flex()
                .flex_shrink_0()
                .gap_2()
                .p_3()
                .border_t_1()
                .border_color(theme.sidebar_border)
                .child(
                    h_flex()
                        .gap_2()
                        .child(Icon::new(icon).small().flex_shrink_0().text_color(color))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(Label::new(text).text_color(color)),
                        )
                        .children(
                            update
                                .is_running()
                                .then(|| Label::new(format!("{} %", ecu.percent)).flex_shrink_0()),
                        ),
                )
                .child(ecu.bar(color, cx)),
        )
    }

    /// The pages of the area that is shown, under the name of their ECU.
    fn area_pages(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let area = self.page().area;
        let mut list = v_flex().flex_1().min_h_0().gap_1().p_2();
        let mut heading = None;

        for (index, page) in self.pages.iter().enumerate() {
            if page.area != area {
                continue;
            }
            if page.ecu != heading {
                heading = page.ecu;
                list = list.children(page.ecu_name().map(|ecu| {
                    div()
                        .px_2()
                        .pt_3()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(
                            Label::new(ecu.to_uppercase()).text_color(cx.theme().muted_foreground),
                        )
                }));
            }
            let button = Button::new(("page", index))
                .w_full()
                .accessibility_label(page.name)
                // The button would centre an icon and a label of its own.
                .child(
                    h_flex()
                        .w_full()
                        .gap_2()
                        .child(Icon::new(page.icon).small())
                        .child(page.name),
                )
                .on_click(cx.listener(move |this, _, window, cx| this.show(index, window, cx)));
            list = list.child(Self::navigation(button, index == self.current, cx));
        }
        list
    }
}
