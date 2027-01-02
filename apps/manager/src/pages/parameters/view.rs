//! How the page looks.

use gpui::{
    AnyElement, Context, Div, FontWeight, Hsla, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, StatefulInteractiveElement as _, Styled as _, Window, div,
    prelude::FluentBuilder as _, px,
};
use gpui_kit::TestSupportExt as _;
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Escape, Input};
use gpui_kit::component::label::Label;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{ActiveTheme as _, Icon, Sizable as _, h_flex, v_flex};
use parameters::{Access, Persistence, Refusal};

use super::job::Job;
use super::{Parameters, Row};
use crate::notice::Notice;
use crate::pages::Page;
use crate::{capitalized, theme};

/// What a row tells about its parameter, under the name.
struct Status {
    kind: Kind,
    icon: IconName,
    text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Refused,
    Attention,
    Plain,
}

impl Kind {
    fn color(self, cx: &gpui::App) -> Hsla {
        match self {
            Self::Refused => cx.theme().red,
            Self::Attention => cx.theme().warning,
            Self::Plain => cx.theme().muted_foreground,
        }
    }
}

impl Status {
    /// The most urgent thing about `row`.
    fn of(row: &Row, cx: &gpui::App) -> Option<Self> {
        let status = |kind, icon, text: &str| {
            Some(Self {
                kind,
                icon,
                text: text.into(),
            })
        };

        if let Some(error) = &row.error {
            return status(Kind::Refused, IconName::TriangleAlert, error);
        }
        match row.value {
            Some(Err(Refusal::UnknownParameter)) => {
                return status(
                    Kind::Attention,
                    IconName::CircleAlert,
                    "This firmware does not have it",
                );
            }
            Some(Err(reason)) => {
                return status(
                    Kind::Attention,
                    IconName::CircleAlert,
                    &capitalized(reason.to_string()),
                );
            }
            Some(Ok(_)) | None => {}
        }
        if row.is_edited(cx) {
            return status(
                Kind::Attention,
                IconName::Pencil,
                "Not sent. Enter sends it, Esc takes it back",
            );
        }
        if let Some(change) = row.unsaved() {
            let saved = row.scale.with_unit(change.to);
            return status(
                Kind::Attention,
                IconName::CircleDot,
                &format!("Not saved, was {saved}"),
            );
        }
        match (row.parameter.access, row.parameter.persistence) {
            (Access::SafeState, _) => status(
                Kind::Plain,
                IconName::Lock,
                "Can only be changed in the safe state",
            ),
            (Access::Measured, _) => status(
                Kind::Plain,
                IconName::Lock,
                "Can only be measured, in the safe state",
            ),
            (Access::Always, Persistence::Live) => status(
                Kind::Plain,
                IconName::Activity,
                "The ECU changes it itself and stores it at once",
            ),
            (Access::Always, Persistence::Saved) => None,
        }
    }
}

impl Parameters {
    fn heading(&self, cx: &Context<Self>) -> Div {
        let not_default = self
            .rows
            .iter()
            .filter_map(|row| row.other_default(cx))
            .count();

        v_flex()
            .gap_4()
            .child(
                h_flex()
                    .flex_wrap()
                    .justify_between()
                    .gap_3()
                    .child(
                        div()
                            .font_family(theme::DISPLAY_FONT)
                            .font_weight(FontWeight::EXTRA_BOLD)
                            .text_size(px(26.))
                            .child(Label::new(capitalized(format!(
                                "{} parameters",
                                self.ecu()
                            )))),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .child(Button::new("defaults").label("Restore defaults…").on_click(
                                cx.listener(|this, _, window, cx| {
                                    this.ask_for_defaults(window, cx);
                                }),
                            ))
                            .child(
                                Button::new("write-from-file")
                                    .label("Write from file…")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.write_from_file(window, cx);
                                    })),
                            )
                            .child(Button::new("back-up").label("Back up to file…").on_click(
                                cx.listener(|this, _, window, cx| this.back_up(window, cx)),
                            )),
                    ),
            )
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        div().flex_1().max_w(px(320.)).child(
                            Input::new(&self.search)
                                .id("search")
                                .aria_label("Find a parameter")
                                .prefix(Icon::new(IconName::Search).small())
                                .cleanable(true),
                        ),
                    )
                    .child(
                        Button::new("read")
                            .icon(Icon::new(IconName::RefreshCw))
                            .label("Read again")
                            .loading(self.running.is_some() && self.info.is_none())
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.start(Job::Read, window, cx);
                            })),
                    )
                    .child(
                        Checkbox::new("only-not-default")
                            .label(format!("Not the default ({not_default})"))
                            .checked(self.only_not_default)
                            .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                this.only_not_default = *checked;
                                cx.notify();
                            })),
                    ),
            )
    }

    /// Warns when the firmware was built with another table.
    fn other_table(&self) -> Option<Notice> {
        let info = self.info.as_ref()?;
        let target = self.target.as_ref()?;
        (!target.table.is_that_of(info)).then(|| {
            Notice::warning(
                format!("The {} has another table of parameters", self.ecu()),
                "Its firmware and this manager have different versions. Some parameters can be \
                 missing here or there, and some limits can differ. The ECU checks each value.",
            )
        })
    }

    fn table(&self, cx: &Context<Self>) -> Div {
        let theme = cx.theme();
        let search = self.search.read(cx).value().trim().to_lowercase();
        let found: Vec<_> = self
            .rows
            .iter()
            .enumerate()
            .filter(|(_, row)| row.matches(&search))
            .filter(|(_, row)| !self.only_not_default || row.other_default(cx).is_some())
            .collect();
        if found.is_empty() {
            let text = match (self.only_not_default, search.is_empty()) {
                (true, true) => "Every value is the default",
                (true, false) => "No parameter with this name has another value than its default",
                (false, _) => "No parameter has this name",
            };
            return div().child(Label::new(text).text_color(theme.muted_foreground));
        }

        v_flex()
            .rounded(theme.radius_lg)
            .border_1()
            .border_color(theme.border)
            .bg(theme.group_box)
            .children(found.into_iter().enumerate().map(|(line, (index, row))| {
                Self::line(index, row, cx).when(line > 0, |this| {
                    this.border_t_1().border_color(theme.border)
                })
            }))
    }

    fn line(index: usize, row: &Row, cx: &Context<Self>) -> Div {
        let theme = cx.theme();
        let muted = theme.muted_foreground;
        let id = row.parameter.id.get();
        let key = usize::from(id);
        let status = Status::of(row, cx);
        let is_edited = row.is_edited(cx);
        let name = capitalized(row.parameter.name);
        let default = row.scale.show(row.parameter.range.default());

        let value = if row.has_field() {
            div().w(px(96.)).child(
                Input::new(&row.field)
                    .id(("value", key))
                    .aria_label(name.clone())
                    .font_family(theme.mono_font_family.clone())
                    .text_right(),
            )
        } else {
            div()
                .w(px(96.))
                .px_3()
                .text_right()
                .font_family(theme.mono_font_family.clone())
                .child(Label::new(row.shown.clone()))
        };
        let action = if is_edited {
            Some(
                Button::new(("send", key))
                    .label("Send")
                    .primary()
                    .small()
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.confirm(index, window, cx)),
                    ),
            )
        } else if row.exists() && row.parameter.access == Access::Measured {
            let parameter = row.parameter;
            Some(
                Button::new(("measure", key))
                    .label("Measure")
                    .small()
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.start(Job::Measure(parameter), window, cx);
                    })),
            )
        } else {
            None
        };

        h_flex()
            .gap_3()
            .px_4()
            .py_2()
            .min_h(px(56.))
            .when_some(status.as_ref(), |this, status| match status.kind {
                Kind::Refused => this.bg(theme.danger.opacity(0.18)),
                Kind::Attention => this.bg(theme.warning.opacity(0.12)),
                Kind::Plain => this,
            })
            .on_action(cx.listener(move |this, _: &Escape, window, cx| {
                this.rows[index].reset_field(window, cx);
                cx.notify();
            }))
            .child(
                div()
                    .w(px(24.))
                    .flex_shrink_0()
                    .child(Label::new(id.to_string()).text_sm().text_color(muted)),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(Label::new(name))
                    .children(status.map(|status| {
                        let color = status.kind.color(cx);
                        h_flex()
                            .gap_1()
                            .child(
                                Icon::new(status.icon)
                                    .xsmall()
                                    .flex_shrink_0()
                                    .text_color(color),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(Label::new(status.text).text_sm().text_color(color)),
                            )
                    })),
            )
            .child(value.flex_shrink_0())
            .child(
                div()
                    .w(px(40.))
                    .flex_shrink_0()
                    .child(Label::new(row.scale.unit()).text_color(muted)),
            )
            .child(
                v_flex()
                    .w(px(112.))
                    .flex_shrink_0()
                    .text_sm()
                    .child(Label::new(row.scale.limits()).text_color(muted))
                    .child(
                        h_flex()
                            .gap_1()
                            .child(Label::new(format!("Default {default}")).text_color(muted))
                            .children(Self::not_default(index, row, cx)),
                    ),
            )
            .child(div().w(px(72.)).flex_shrink_0().children(action))
    }

    /// Marks a value that is not the default, with a button that restores it where
    /// that makes sense.
    fn not_default(index: usize, row: &Row, cx: &Context<Self>) -> Option<AnyElement> {
        let default = row.scale.with_unit(row.other_default(cx)?);
        let key = usize::from(row.parameter.id.get());

        Some(if row.can_restore() {
            Button::new(("restore", key))
                .icon(Icon::new(IconName::RotateCcw))
                .ghost()
                .xsmall()
                .tooltip(format!("Use the default, {default}, without saving it"))
                .on_click(cx.listener(move |this, _, window, cx| this.restore(index, window, cx)))
                .into_any_element()
        } else {
            const TEXT: &str = "Not the default, because it is measured in each car";
            div()
                .id(("not-default", key))
                .aria_label(TEXT)
                .tooltip(|window, cx| Tooltip::new(TEXT).build(window, cx))
                .child(
                    Icon::new(IconName::EqualNot)
                        .xsmall()
                        .text_color(cx.theme().muted_foreground),
                )
                .test_support()
                .into_any_element()
        })
    }

    /// Tells about changes that the ECU forgets, until they are saved.
    fn unsaved_bar(&self, cx: &Context<Self>) -> Option<Div> {
        let theme = cx.theme();
        let ecu = self.ecu();
        let changes: Vec<_> = self.rows.iter().filter_map(Row::unsaved).collect();
        let title = match changes.len() {
            0 => {
                // The changes were there before the page was opened.
                let is_unknown = |row: &Row| {
                    row.saved.is_none()
                        && row.exists()
                        && row.parameter.persistence == Persistence::Saved
                };
                let has_changes = self.info.is_some_and(|info| info.unsaved_changes)
                    && self.rows.iter().any(is_unknown);
                has_changes.then(|| "Some values are not saved".to_string())?
            }
            1 => "1 change is not saved".into(),
            count => format!("{count} changes are not saved"),
        };
        let them = if changes.len() == 1 { "it" } else { "them" };
        let can_undo = changes
            .iter()
            .any(|change| change.parameter.access != Access::Measured);

        Some(
            h_flex()
                .flex_shrink_0()
                .gap_3()
                .px_5()
                .py_3()
                .border_t_1()
                .border_color(theme.border)
                .bg(theme.group_box)
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(Label::new(title).text_color(theme.warning)),
                        )
                        .child(
                            Label::new(format!(
                                "The {ecu} uses {them} now, and forgets {them} when it sleeps or \
                                 resets."
                            ))
                            .text_sm()
                            .text_color(theme.sidebar_foreground),
                        ),
                )
                .children(can_undo.then(|| {
                    Button::new("undo")
                        .label("Undo")
                        .on_click(cx.listener(|this, _, window, cx| this.undo(window, cx)))
                }))
                .child(
                    Button::new("save")
                        .label(format!("Save in the {ecu}"))
                        .primary()
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.start(Job::Save, window, cx);
                        })),
                ),
        )
    }

    /// Why there is nothing to show.
    fn nothing(&self, cx: &Context<Self>) -> Notice {
        let can_send = self
            .connection
            .read(cx)
            .live()
            .is_some_and(crate::connection::Live::can_send);
        if can_send {
            Notice::warning(
                format!("The {} has no parameters", self.ecu()),
                "Its firmware has nothing that can be changed from here.",
            )
        } else {
            Notice::warning(
                "A recorded log has no parameters",
                "The manager has to ask the ECU, and nobody answers in a log. Connect to the car \
                 to see its parameters.",
            )
        }
    }
}

impl Render for Parameters {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let cx = &*cx;
        let body = div().flex_1().min_h_0();
        if self.target.is_none() {
            return v_flex()
                .size_full()
                .child(body.child(Page::body().child(self.nothing(cx))));
        }

        let content = v_flex()
            .gap_4()
            .child(self.heading(cx))
            .children(self.notice.clone())
            .children(self.other_table());
        let content = match (&self.info, &self.notice) {
            (Some(_), _) => content.child(self.table(cx)),
            (None, None) => content.child(
                Label::new("Reading the parameters…").text_color(cx.theme().muted_foreground),
            ),
            (None, Some(_)) => content,
        };

        v_flex()
            .size_full()
            .child(body.child(Page::body().child(content)))
            .children(self.unsaved_bar(cx))
    }
}
