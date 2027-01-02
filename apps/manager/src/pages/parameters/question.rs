//! The question before the values of a file are written.

use boot_protocol::NodeId;
use gpui::{
    AppContext as _, Context, Entity, FontWeight, IntoElement, ParentElement as _, Render,
    Styled as _, WeakEntity, Window, div, px,
};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::label::Label;
use gpui_kit::component::{ActiveTheme as _, WindowExt as _, h_flex, v_flex};
use jiff::tz::TimeZone;
use manager_core::backup::{Change, Kept, Plan};
use manager_core::scale::Scale;
use parameters::ParameterId;

use super::Parameters;
use super::job::{FromFile, Job};
use crate::capitalized;
use crate::notice::Notice;

pub(super) struct Question {
    plan: Plan,
    /// The name of the other board, when the file is from that one.
    another_board: Option<&'static str>,
    node: NodeId,
    /// The live parameters that the user wants to write too.
    live: Vec<ParameterId>,
}

impl Question {
    pub fn ask(
        file: FromFile,
        plan: Plan,
        node: NodeId,
        window: &mut Window,
        cx: &mut Context<Parameters>,
    ) {
        let FromFile { name, backup } = file;
        let can_write =
            !plan.changes.is_empty() || plan.kept.iter().any(|(_, why)| *why == Kept::Live);
        let header = backup.header();
        let mut description = format!(
            "The file is from {} with firmware {}.",
            header
                .date
                .to_zoned_datetime(TimeZone::system())
                .strftime("%Y-%m-%d %H:%M"),
            header.firmware_version
        );
        description += if can_write {
            " The values are used at once. They are not saved until you save them."
        } else {
            " Its values are in use already, or cannot be written."
        };
        let another_board = backup
            .is_from_another_board(node)
            .then(|| backup.node().name().unwrap_or("other ECU"));

        let page = cx.weak_entity();
        let question = cx.new(|_| Self {
            plan,
            another_board,
            node,
            live: Vec::new(),
        });
        window.open_alert_dialog(cx, move |dialog, _, _| {
            let dialog = dialog
                .width(px(620.))
                .description(description.clone())
                .child(question.clone());
            if !can_write {
                return dialog
                    .title(format!("Nothing to write from {name}"))
                    .ok_text("Close");
            }

            let (page, question) = (page.clone(), question.clone());
            dialog
                .confirm()
                .title(format!("Write the values of {name}?"))
                .ok_text("Write values")
                .on_ok(move |_, window, cx| {
                    Self::accept(&question, &page, window, cx);
                    true
                })
        });
    }

    fn accept(
        question: &Entity<Self>,
        page: &WeakEntity<Parameters>,
        window: &mut Window,
        cx: &mut gpui::App,
    ) {
        let plan = question.update(cx, |question, _| {
            let mut plan = std::mem::take(&mut question.plan);
            for id in &question.live {
                plan.include_live(*id);
            }
            plan
        });
        if !plan.changes.is_empty() {
            // An error means that the page is gone.
            let _ = page.update(cx, |page, cx| page.start(Job::WriteAll(plan), window, cx));
        }
    }

    fn from_to(change: &Change) -> String {
        let scale = Scale::of(change.parameter);
        let from = change
            .from
            .map_or_else(|| "unknown".into(), |value| scale.with_unit(value));
        format!("{from} to {}", scale.with_unit(change.to))
    }
}

impl Render for Question {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let muted = theme.muted_foreground;
        let plan = &self.plan;

        let another_board = self.another_board.map(|other| {
            let this = self.node.name().unwrap_or("this ECU");
            Notice::warning(
                format!("The file is from the {other}"),
                format!("Its calibration belongs to that board, and not to the {this}."),
            )
        });
        let changes = plan.changes.iter().map(|change| {
            h_flex()
                .justify_between()
                .gap_4()
                .py_1()
                .border_b_1()
                .border_color(theme.border)
                .child(Label::new(capitalized(change.parameter.name)))
                .child(
                    div()
                        .flex_shrink_0()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(Label::new(Self::from_to(change))),
                )
        });
        let live = plan
            .kept
            .iter()
            .filter(|(_, why)| *why == Kept::Live)
            .map(|(change, _)| {
                let id = change.parameter.id;
                Checkbox::new(("live", usize::from(id.get())))
                    .label(format!(
                        "Also write the {}, {}",
                        change.parameter.name,
                        Self::from_to(change)
                    ))
                    .checked(self.live.contains(&id))
                    .on_change(cx.listener(move |this, checked: &bool, _, cx| {
                        this.live.retain(|other| *other != id);
                        if *checked {
                            this.live.push(id);
                        }
                        cx.notify();
                    }))
            });
        let kept = plan
            .kept
            .iter()
            .filter(|(_, why)| *why != Kept::Live)
            .map(|(change, why)| {
                format!(
                    "Not written, {}: {why}. The file has {}.",
                    change.parameter.name,
                    Scale::of(change.parameter).with_unit(change.to)
                )
            });
        let unknown = plan
            .unknown
            .iter()
            .map(|(id, name)| format!("Not written, {id} {name}: this manager does not know it."));
        let not_in_file = (!plan.not_in_file.is_empty()).then(|| {
            format!(
                "{} parameters are not in the file and keep their values.",
                plan.not_in_file.len()
            )
        });
        let notes = kept
            .chain(unknown)
            .chain(not_in_file)
            .map(|note| Label::new(note).text_sm().text_color(muted));

        v_flex()
            .gap_3()
            .children(another_board)
            .child(v_flex().children(changes))
            .children(live)
            .children(notes)
    }
}
