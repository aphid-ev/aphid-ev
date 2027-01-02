//! How the page looks: before an update, while it runs, and after it.

use gpui::{
    App, Context, Div, FontWeight, Hsla, IntoElement, ParentElement as _, Render, SharedString,
    Styled as _, Window, div, prelude::FluentBuilder as _, px, relative,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::label::Label;
use gpui_kit::component::{ActiveTheme as _, Disableable as _, Icon, Sizable as _, h_flex, v_flex};
use manager_core::car_update::{CarUpdate, Planned, Reason};
use manager_core::firmware::Firmware;
use manager_core::scale::Scale;
use manager_core::scan::EcuStatus;
use manager_core::update::{Rescue, Step};

use super::FirmwareUpdate;
use crate::connection::{Connection, EcuState, EcuUpdate, Live, Problem, UpdateSettings, Updating};
use crate::notice::Notice;
use crate::pages::Page;
use crate::{capitalized, theme};

/// Something to do at the car, with more about it.
type Instruction = (&'static str, &'static str);

/// From "Updating an ECU in the car" on the `bootloader` wiki page.
const BEFORE: [Instruction; 4] = [
    ("Park, take it out of gear and unplug the charge cable", ""),
    (
        "Press the emergency stop",
        "The contactors cannot close while it is pressed.",
    ),
    (
        "Turn the key to RUN, not to START",
        "Leave it there until the last ECU is done. The VCM reports an open interlock and a lost \
         BMS. Both are expected.",
    ),
    (
        "Connect the computer to a charger",
        "Keep the 12 V battery charged too.",
    ),
];

const AFTER: [Instruction; 3] = [
    ("Turn the key off and release the emergency stop", ""),
    (
        "Wait at least 10 s",
        "The VCM goes to sleep, and that clears the faults.",
    ),
    ("Turn the key to RUN and check that no fault is shown", ""),
];

const STILL_NO_ANSWER: Instruction = (
    "Still no answer?",
    "Check its 12 V supply and the wires of Aphid-CAN.",
);

/// The widths of the columns before an update, beside the tick and the button.
const COLUMNS: [(&str, f32); 4] = [
    ("ECU", 1.1),
    ("Installed", 0.9),
    ("New", 1.5),
    ("Parameters", 1.3),
];

impl EcuUpdate {
    /// A bar that shows how much is written.
    pub(crate) fn bar(&self, color: Hsla, cx: &App) -> Div {
        #[expect(clippy::cast_precision_loss, reason = "it is at most 100")]
        let part = self.percent as f32 / 100.;
        div()
            .w_full()
            .h(px(8.))
            .rounded_full()
            .bg(cx.theme().border)
            .child(div().h_full().rounded_full().w(relative(part)).bg(color))
    }

    fn name(&self) -> &'static str {
        self.node.name().unwrap_or("ECU")
    }

    /// Such as "0.1.0 to 0.1.1".
    fn versions(&self) -> String {
        match self.status {
            EcuStatus::Running { version, .. } => format!("{version} to {}", self.new),
            EcuStatus::Bootloader | EcuStatus::NoAnswer => self.new.to_string(),
        }
    }

    /// What goes on or has happened, and what to know about it.
    fn details(&self) -> String {
        match &self.state {
            EcuState::Waiting => String::new(),
            EcuState::Running(step) => match step {
                Step::Catching => "Asking it to restart.".into(),
                Step::NoAnswer => format!(
                    "No answer yet. {}",
                    Rescue::of(self.node).advice("wait until this stops", "Press Continue")
                ),
                Step::Caught { .. } | Step::Erasing => "Erasing the old firmware.".into(),
                Step::Programming { .. } => "Writing the firmware.".into(),
                Step::Starting | Step::Done => "Starting it and asking for its version.".into(),
            },
            EcuState::Updated { new_parameters } => {
                let mut text = "It runs and tells the new version.".to_string();
                if !new_parameters.is_empty() {
                    let new: Vec<_> = new_parameters
                        .iter()
                        .map(|(parameter, value)| {
                            let value = Scale::of(parameter).with_unit(*value);
                            format!("{} {value}", parameter.name)
                        })
                        .collect();
                    text += &format!(" New parameters with their default: {}.", new.join(", "));
                }
                text
            }
            EcuState::Left(version) => format!("It had version {version} already."),
            EcuState::Failed(error) => error.clone(),
        }
    }

    /// The state in one or two words.
    fn mark(&self, is_running: bool, cx: &App) -> (Option<IconName>, Hsla, &'static str) {
        let theme = cx.theme();
        match &self.state {
            EcuState::Waiting if is_running => (None, theme.muted_foreground, "Waiting"),
            EcuState::Waiting => (None, theme.muted_foreground, "Not updated"),
            EcuState::Running(Step::NoAnswer) => {
                (Some(IconName::TriangleAlert), theme.warning, "No answer")
            }
            EcuState::Running(_) => (
                Some(IconName::CircleArrowUp),
                theme.success_foreground,
                "Updating",
            ),
            EcuState::Updated { .. } => (
                Some(IconName::CircleCheck),
                theme.success_foreground,
                "Updated",
            ),
            EcuState::Left(_) => (
                Some(IconName::CircleCheck),
                theme.success_foreground,
                "Up to date",
            ),
            EcuState::Failed(_) => (Some(IconName::TriangleAlert), theme.red, "Failed"),
        }
    }
}

/// "the VCM, the front BMS and the display".
fn list<'a>(ecus: impl Iterator<Item = &'a EcuUpdate>) -> String {
    let mut names: Vec<_> = ecus.map(|ecu| format!("the {}", ecu.name())).collect();
    match names.pop() {
        Some(last) if names.is_empty() => last,
        Some(last) => format!("{} and {last}", names.join(", ")),
        None => String::new(),
    }
}

impl FirmwareUpdate {
    fn title(title: impl Into<SharedString>, details: impl Into<SharedString>, cx: &App) -> Div {
        v_flex()
            .flex_1()
            .min_w_0()
            .gap_2()
            .child(
                div()
                    .font_family(theme::DISPLAY_FONT)
                    .font_weight(FontWeight::EXTRA_BOLD)
                    .text_size(px(26.))
                    .child(Label::new(title.into())),
            )
            .child(Label::new(details.into()).text_color(cx.theme().muted_foreground))
    }

    /// A box for the rows of a table or for instructions.
    fn group(cx: &App) -> Div {
        v_flex()
            .rounded(cx.theme().radius_lg)
            .border_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().group_box)
    }

    fn instructions(
        title: &'static str,
        instructions: impl IntoIterator<Item = Instruction>,
        cx: &App,
    ) -> Div {
        let theme = cx.theme();
        let lines = (1..).zip(instructions).map(|(number, (text, details))| {
            h_flex()
                .items_start()
                .gap_3()
                .child(
                    h_flex()
                        .flex_shrink_0()
                        .justify_center()
                        .size(px(24.))
                        .rounded_full()
                        .border_1()
                        .border_color(theme.border)
                        .text_sm()
                        .child(Label::new(format!("{number}"))),
                )
                .child(v_flex().flex_1().min_w_0().child(Label::new(text)).when(
                    !details.is_empty(),
                    |this| {
                        this.child(
                            Label::new(details)
                                .text_sm()
                                .text_color(theme.muted_foreground),
                        )
                    },
                ))
        });

        Self::group(cx)
            .gap_3()
            .p_4()
            .child(
                div()
                    .font_family(theme::DISPLAY_FONT)
                    .font_weight(FontWeight::EXTRA_BOLD)
                    .text_lg()
                    .child(Label::new(title)),
            )
            .children(lines)
    }

    /// The bar at the bottom, with the buttons.
    fn bar(text: impl Into<SharedString>, color: Hsla, cx: &App) -> Div {
        h_flex()
            .flex_shrink_0()
            .gap_3()
            .px_5()
            .py_3()
            .border_t_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().group_box)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(Label::new(text.into()).text_color(color)),
            )
    }

    fn columns(tick: Div, cells: [Div; COLUMNS.len()], button: Div) -> Div {
        let cells = cells.into_iter().zip(COLUMNS).map(|(cell, (_, width))| {
            let mut cell = cell.min_w_0().flex_basis(px(0.));
            cell.style().flex_grow = Some(width);
            cell
        });
        h_flex()
            .gap_3()
            .px_4()
            .child(tick.w(px(20.)).flex_shrink_0())
            .children(cells)
            .child(button.w(px(76.)).flex_shrink_0())
    }

    /// One ECU before an update.
    fn choice(&self, ecu: &Planned, inside: &Firmware, cx: &Context<Self>) -> Div {
        let theme = cx.theme();
        let muted = theme.muted_foreground;
        let mono = theme.mono_font_family.clone();
        let small = |text: String, color| Label::new(text).text_sm().text_color(color);
        let node = ecu.node;
        let key = usize::from(node.get());
        let file = self.files.get(&node.get());
        let image = file
            .map(|file| &file.image)
            .or_else(|| node.ecu().and_then(|ecu| inside.image(ecu)));
        let is_chosen = ecu.image().is_some();

        let tick = Checkbox::new(("choose", key))
            .checked(is_chosen)
            .disabled(image.is_none())
            .on_change(cx.listener(move |this, checked: &bool, _, cx| {
                this.choose(node, *checked, cx);
            }));
        let name = capitalized(node.name().unwrap_or("Unknown ECU"));
        let installed = match ecu.status {
            EcuStatus::Running { version, .. } => div()
                .font_family(mono.clone())
                .child(Label::new(version.to_string())),
            EcuStatus::Bootloader => div()
                .child(Label::new("None").text_color(theme.warning))
                .child(small("In its bootloader".into(), muted)),
            EcuStatus::NoAnswer => div()
                .child(Label::new("Unknown").text_color(muted))
                .child(small("No answer".into(), muted)),
        };
        let compared = image.and_then(|image| {
            let version = ecu.version()?;
            Some(match image.version().cmp(&version) {
                std::cmp::Ordering::Less => ("Older than the installed one", theme.warning),
                std::cmp::Ordering::Equal => ("The installed version", muted),
                std::cmp::Ordering::Greater => return None,
            })
        });
        let new = match image {
            Some(image) => div()
                .child(
                    div().font_family(mono).child(
                        Label::new(image.version().to_string())
                            .when(!is_chosen, |this| this.text_color(muted)),
                    ),
                )
                .children(compared.map(|(text, color)| small(text.into(), color)))
                .children(file.map(|file| small(format!("From {}", file.name), muted))),
            None => div().child(small("Choose a file".into(), muted)),
        };
        let parameters = if !is_chosen {
            ""
        } else if ecu.is_backed_up() {
            "Saved to a file first"
        } else if ecu.cannot_back_up() {
            "Cannot be read now"
        } else if ecu.status == EcuStatus::NoAnswer {
            ""
        } else {
            "It has none"
        };
        let button = if file.is_some() {
            Button::new(("no-file", key))
                .label("No file")
                .on_click(cx.listener(move |this, _, _, cx| this.forget_file(node, cx)))
        } else {
            Button::new(("file", key))
                .label("File…")
                .on_click(cx.listener(move |this, _, _, cx| this.choose_file(node, cx)))
        };

        Self::columns(
            div().child(tick),
            [
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(Label::new(name).when(!is_chosen, |this| this.text_color(muted))),
                installed,
                new,
                div().child(small(parameters.into(), muted)),
            ],
            div().child(button.small()),
        )
        .py_3()
    }

    /// What the user has to know about the chosen ECUs.
    fn notices(&self, plan: &CarUpdate, cx: &Context<Self>) -> Vec<Div> {
        let mut notices = Vec::new();
        for (ecu, _) in plan.installs() {
            let name = ecu.node.name().unwrap_or("ECU");
            let loses_changes = matches!(ecu.status, EcuStatus::Running { info: Some(info), .. }
                if info.unsaved_changes);
            if loses_changes {
                notices.push(div().child(Notice::warning(
                    format!("The {name} has changes that are not saved"),
                    "It loses them in the update. The file with its parameters has them.",
                )));
            }
            if ecu.cannot_back_up() {
                notices.push(div().child(Notice::warning(
                    format!("The parameters of the {name} cannot be read now"),
                    "It is in its bootloader, so they are not saved to a file. The update does not \
                     change them.",
                )));
            }
        }

        let older: Vec<_> = plan
            .ecus()
            .iter()
            .filter(|ecu| ecu.is_downgrade())
            .filter_map(|ecu| ecu.node.name())
            .collect();
        if !older.is_empty() {
            notices.push(
                v_flex()
                    .gap_3()
                    .child(Notice::warning(
                        format!("Older than the installed firmware: {}", older.join(", ")),
                        "Parameters that only the installed firmware has are lost the next time \
                         that the ECU saves.",
                    ))
                    .child(
                        Checkbox::new("older")
                            .label("I want to install the older version")
                            .checked(self.accepts_older)
                            .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                this.accepts_older = *checked;
                                cx.notify();
                            })),
                    ),
            );
        }
        notices
    }

    fn before(&self, live: &Live, settings: &UpdateSettings, cx: &Context<Self>) -> Div {
        let theme = cx.theme();
        let inside = &settings.firmware;
        let plan = self.plan(live, inside);
        let chosen: Vec<_> = plan.installs().map(|(ecu, _)| ecu).collect();
        let is_up_to_date = plan
            .ecus()
            .iter()
            .all(|ecu| matches!(ecu.leaves(), Some(Reason::UpToDate)));
        let has_older = chosen.iter().any(|ecu| ecu.is_downgrade());

        let title = match &chosen[..] {
            [] if is_up_to_date => "Every ECU is up to date".into(),
            [] => "No ECU is chosen".into(),
            [ecu] => format!("Update the {}", ecu.node.name().unwrap_or("ECU")),
            _ => format!("Update {} ECUs", chosen.len()),
        };
        let details = if inside.images().is_empty() {
            "This manager has no firmware inside. Choose an image file for an ECU."
        } else {
            "The manager updates one ECU at a time, from the top. If it stops halfway, it can go \
             on from there."
        };
        let heading = Self::columns(
            div(),
            COLUMNS.map(|(name, _)| {
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(Label::new(name).text_color(theme.muted_foreground))
            }),
            div(),
        );
        let table = Self::group(cx)
            .child(heading.py_2())
            .children(plan.ecus().iter().map(|ecu| {
                self.choice(ecu, inside, cx)
                    .border_t_1()
                    .border_color(theme.border)
            }));

        let (hint, color) = if chosen.is_empty() {
            ("Nothing is chosen.".into(), theme.muted_foreground)
        } else if has_older && !self.accepts_older {
            (
                "Confirm the older version to continue.".into(),
                theme.warning,
            )
        } else if chosen.iter().any(|ecu| ecu.is_backed_up()) {
            (
                format!(
                    "Nothing is changed yet. The parameters are first saved in {}.",
                    Self::directory(&settings.directory)
                ),
                theme.sidebar_foreground,
            )
        } else {
            ("Nothing is changed yet.".into(), theme.sidebar_foreground)
        };
        let label = match &chosen[..] {
            [ecu] => format!("Update the {}", ecu.node.name().unwrap_or("ECU")),
            _ => format!("Update {} ECUs", chosen.len()),
        };
        let can_start = !chosen.is_empty()
            && (!has_older || self.accepts_older)
            && !live.scan().is_running()
            && live.session().purpose().is_none();

        let content = v_flex()
            .gap_5()
            .child(Self::title(title, details, cx))
            .children(live.update_problem().map(Problem::notice))
            .children(self.notice.clone())
            .child(table)
            .children(self.notices(&plan, cx))
            .children(
                (!chosen.is_empty())
                    .then(|| Self::instructions("At the car, before you start", BEFORE, cx)),
            );
        let bar = Self::bar(hint, color, cx).child(
            Button::new("start")
                .icon(Icon::new(IconName::CircleArrowUp))
                .label(label)
                .primary()
                .disabled(!can_start)
                .on_click(cx.listener(|this, _, _, cx| this.start(cx))),
        );
        Self::filled(content, Some(bar))
    }

    fn filled(content: Div, bar: Option<Div>) -> Div {
        v_flex()
            .size_full()
            .child(div().flex_1().min_h_0().child(Page::body().child(content)))
            .children(bar)
    }

    /// One ECU during and after an update.
    fn progress(ecu: &EcuUpdate, is_running: bool, cx: &App) -> Div {
        let theme = cx.theme();
        let (icon, color, mark) = ecu.mark(is_running, cx);
        let has_bar = matches!(ecu.state, EcuState::Running(_) | EcuState::Failed(_));
        let details = ecu.details();

        h_flex()
            .gap_4()
            .px_4()
            .py_3()
            .when(matches!(ecu.state, EcuState::Running(_)), |this| {
                this.bg(theme.success.opacity(0.12))
            })
            .when(matches!(ecu.state, EcuState::Failed(_)), |this| {
                this.bg(theme.danger.opacity(0.18))
            })
            .child(
                div()
                    .w(px(130.))
                    .flex_shrink_0()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(Label::new(capitalized(ecu.name()))),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .child(
                        div()
                            .font_family(theme.mono_font_family.clone())
                            .child(Label::new(ecu.versions())),
                    )
                    .when(!details.is_empty(), |this| {
                        this.child(
                            Label::new(details)
                                .text_sm()
                                .text_color(theme.sidebar_foreground),
                        )
                    })
                    .when(has_bar, |this| this.child(ecu.bar(color, cx))),
            )
            .child(
                h_flex()
                    .w(px(110.))
                    .flex_shrink_0()
                    .justify_end()
                    .gap_2()
                    .children(icon.map(|icon| Icon::new(icon).small().text_color(color)))
                    .child(Label::new(mark).text_color(color)),
            )
    }

    /// What to do when the ECU that failed does not answer.
    fn rescue(ecu: &EcuUpdate, cx: &App) -> Div {
        let steps: &[Instruction] = match Rescue::of(ecu.node) {
            Rescue::TurnKeyOffAndOn => &[
                ("Press Continue", "The manager now tries for a minute."),
                ("Turn the key off and wait 20 s", "The VCM goes to sleep."),
                ("Turn the key to RUN", "The update starts."),
            ],
            Rescue::RetryAndTurnKeyOn => &[
                ("Turn the key off and wait 20 s", "The VCM goes to sleep."),
                ("Press Continue", "The manager now tries for a minute."),
                ("Turn the key to RUN", "The update starts."),
            ],
            Rescue::RetryWithKeyOff => &[
                ("Turn the key off and wait 20 s", "The ECU goes to sleep."),
                (
                    "Press Continue with the key still off",
                    "The first messages wake the ECU, and the update starts.",
                ),
            ],
        };
        Self::instructions(
            "If it does not answer when you continue",
            steps.iter().copied().chain([STILL_NO_ANSWER]),
            cx,
        )
    }

    /// A running update, or one that has ended.
    fn during(update: &Updating, live: &Live, cx: &Context<Self>) -> Div {
        let theme = cx.theme();
        let is_running = update.is_running();
        let ecus = update.ecus();
        let current = update.current();

        let title = match current {
            Some((_, ecu)) if is_running => format!("Updating the {}", ecu.name()),
            Some((_, ecu)) => format!("The update stopped at the {}", ecu.name()),
            None => "The update is done".into(),
        };
        let details = match current {
            Some((number, _)) if is_running => format!(
                "Number {number} of {}. Leave the key in RUN and the cable connected.",
                ecus.len()
            ),
            Some(_) => {
                let left = ecus.iter().filter(|ecu| !ecu.is_done());
                let text = format!("Not updated: {}.", list(left));
                if ecus.iter().any(EcuUpdate::is_done) {
                    let done = ecus.iter().filter(|ecu| ecu.is_done());
                    format!("Updated: {}. {text}", list(done))
                } else {
                    text
                }
            }
            None => format!("Updated: {}.", list(ecus.iter())),
        };
        let percent = current.filter(|_| is_running).map(|(_, ecu)| {
            div()
                .flex_shrink_0()
                .text_size(px(40.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(Label::new(format!("{} %", ecu.percent)))
        });
        let table = Self::group(cx)
            .overflow_hidden()
            .children(ecus.iter().enumerate().map(|(line, ecu)| {
                Self::progress(ecu, is_running, cx).when(line > 0, |this| {
                    this.border_t_1().border_color(theme.border)
                })
            }));
        let files: Vec<_> = update
            .files()
            .iter()
            .map(|file| Self::directory(file))
            .collect();
        let files = (!files.is_empty()).then(|| {
            Notice::done(
                "The parameters from before the update are in a file",
                files.join(", "),
            )
        });
        let instructions = match current {
            Some((_, ecu)) if !is_running => Self::rescue(ecu, cx),
            _ => Self::instructions("At the car, when the last one is done", AFTER, cx),
        };

        let bar = (!is_running).then(|| {
            let close = Button::new("close")
                .label("Close")
                .on_click(cx.listener(|this, _, _, cx| this.close(cx)));
            let Some((_, ecu)) = current else {
                return Self::bar("Every chosen ECU is updated.", theme.success_foreground, cx)
                    .child(close);
            };
            let hint = match ecus.iter().filter(|ecu| !ecu.is_done()).count() {
                1 => "1 ECU is left.".into(),
                left => format!("{left} ECUs are left."),
            };
            let is_busy = live.scan().is_running() || live.session().purpose().is_some();
            Self::bar(hint, theme.red, cx).child(close).child(
                Button::new("continue")
                    .icon(Icon::new(IconName::CircleArrowUp))
                    .label(format!("Continue with the {}", ecu.name()))
                    .primary()
                    .disabled(is_busy)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.connection.update(cx, Connection::continue_update);
                    })),
            )
        });
        let content = v_flex()
            .gap_5()
            .child(
                h_flex()
                    .gap_4()
                    .child(Self::title(title, details, cx))
                    .children(percent),
            )
            .child(table)
            .children(files)
            .child(instructions);
        Self::filled(content, bar)
    }
}

impl Render for FirmwareUpdate {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let cx = &*cx;
        let connection = self.connection.read(cx);
        let Some(live) = connection.live() else {
            return div();
        };

        if !live.can_send() {
            return Self::filled(
                div().child(Notice::warning(
                    "A recorded log cannot be updated",
                    "Nobody answers in a log. Connect to the car to update its ECUs.",
                )),
                None,
            );
        }
        if let Some(update) = live.update() {
            return Self::during(update, live, cx);
        }
        if live.scan().found().is_empty() {
            return Self::filled(
                v_flex()
                    .gap_5()
                    .children(live.scan().problem().map(Problem::notice))
                    .child(
                        Label::new("Looking for the ECUs…").text_color(cx.theme().muted_foreground),
                    ),
                None,
            );
        }
        self.before(live, connection.settings(), cx)
    }
}
