//! What is on the bus: one row for each identifier, and the values of the message
//! that the user selects. The page only listens.

use std::time::{Duration, Instant};

use can_usb_protocol::FrameId;
use gpui::{
    AnyView, App, AppContext as _, Context, Div, Entity, FontWeight, InteractiveElement as _,
    IntoElement, ParentElement as _, Render, Role, SharedString, Stateful,
    StatefulInteractiveElement as _, Styled as _, Subscription, Window, div,
    prelude::FluentBuilder as _, px,
};
use gpui_kit::TestSupportExt as _;
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{ActiveTheme as _, Icon, Sizable as _, h_flex, v_flex};
use jiff::ZonedDateTime;
use manager_core::messages::Row;
use manager_core::monitor::BusMonitor;
use manager_core::topic::{Content, Field};

use crate::connection::{BusRecording, Connection, Live, Problem};
use crate::notice::Notice;
use crate::pages::Page;
use crate::{capitalized, theme};

/// The page.
pub(super) struct Bus {
    connection: Entity<Connection>,
    search: Entity<InputState>,
    selected: Option<FrameId>,
    /// Why no file could be chosen for a recording.
    problem: Option<Problem>,
    _searching: Subscription,
}

/// The columns of the list.
struct Columns {
    /// Wider when there is an extended identifier.
    id: f32,
    sender: f32,
    /// The panel also has the age and the bytes of the selected message, so they
    /// make room for it and for the names in a small window.
    has_age: bool,
    has_bytes: bool,
}

impl Columns {
    const RATE: f32 = 84.;
    const AGE: f32 = 56.;
    const BYTES: f32 = 204.;

    fn new(has_extended: bool, has_panel: bool, window: &Window) -> Self {
        let is_small = window.viewport_size().width < px(1100.);
        Self {
            id: if has_extended { 72. } else { 32. },
            sender: if is_small { 84. } else { 116. },
            has_age: !(is_small && has_panel),
            has_bytes: !(is_small || has_panel),
        }
    }

    fn line(&self, id: Div, [message, sender, rate, age, bytes]: [Div; 5]) -> Div {
        let fixed = |cell: Div, width: f32| cell.w(px(width)).flex_shrink_0();

        h_flex()
            .gap_3()
            .px_4()
            .child(fixed(id, self.id))
            .child(message.flex_1().min_w_0())
            .child(fixed(sender, self.sender))
            .child(fixed(rate, Self::RATE))
            .children(self.has_age.then(|| fixed(age, Self::AGE).text_right()))
            .children(self.has_bytes.then(|| fixed(bytes, Self::BYTES)))
    }
}

/// The time since a message, such as `12 ms`, `2.4 s` or `3 min`.
fn age_text(age: Duration) -> String {
    match age.as_secs() {
        0 => format!("{} ms", age.as_millis()),
        1..60 => format!("{:.1} s", age.as_secs_f32()),
        seconds => format!("{} min", seconds / 60),
    }
}

/// Different for a standard and an extended identifier with the same number.
fn key(id: FrameId) -> usize {
    let number = id.as_raw() as usize;
    match id {
        FrameId::Standard(_) => number,
        FrameId::Extended(_) => number | 1 << 31,
    }
}

impl Bus {
    pub fn open(connection: Entity<Connection>, window: &mut Window, cx: &mut App) -> AnyView {
        cx.new(|cx| {
            let search =
                cx.new(|cx| InputState::new(window, cx).placeholder("Name, sender or identifier"));
            Self {
                _searching: cx.subscribe(&search, |_, _, _: &InputEvent, cx| cx.notify()),
                connection,
                search,
                selected: None,
                problem: None,
            }
        })
        .into()
    }

    /// Asks for a file name, and records to it.
    fn record(&mut self, cx: &mut Context<Self>) {
        self.problem = None;
        let name = format!(
            "aphid-{}.log",
            ZonedDateTime::now().strftime("%Y-%m-%d-%H%M%S")
        );
        let directory = std::env::home_dir().unwrap_or_default();
        let chosen = cx.prompt_for_new_path(&directory, Some(&name));

        cx.spawn(async move |this, cx| {
            let chosen = chosen.await;
            // An error means that the page is gone.
            let _ = this.update(cx, |this, cx| match chosen {
                Ok(Ok(Some(path))) => this
                    .connection
                    .update(cx, |connection, cx| connection.start_recording(path, cx)),
                Ok(Err(error)) => {
                    this.problem = Some(Problem::new(
                        "The file dialog could not be opened",
                        capitalized(format!("{error:#}")),
                    ));
                    cx.notify();
                }
                // The user has changed their mind, or the dialog went away.
                Ok(Ok(None)) | Err(_) => {}
            });
        })
        .detach();
    }

    fn select(&mut self, id: FrameId, cx: &mut Context<Self>) {
        self.selected = (self.selected != Some(id)).then_some(id);
        cx.notify();
    }

    fn heading(&self, live: &Live, cx: &Context<Self>) -> Div {
        let monitor = live.monitor();
        let theme = cx.theme();
        let sum = |value: String, name: &'static str, is_bad: bool| {
            h_flex()
                .gap_1()
                .child(Label::new(value).when(is_bad, |this| this.text_color(theme.warning)))
                .child(Label::new(name).text_color(theme.muted_foreground))
        };
        let is_recording = live.recording().is_some_and(BusRecording::is_running);
        let record = if is_recording {
            Button::new("stop-recording")
                .icon(Icon::new(IconName::CircleStop))
                .label("Stop recording")
                .on_click(cx.listener(|this, _, _, cx| {
                    this.connection.update(cx, Connection::stop_recording);
                }))
        } else {
            Button::new("record")
                .icon(Icon::new(IconName::CircleDot))
                .label("Record to file…")
                .on_click(cx.listener(|this, _, _, cx| this.record(cx)))
        };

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
                            .child(Label::new("Aphid-CAN")),
                    )
                    .child(
                        h_flex()
                            .gap_4()
                            .child(sum(
                                format!("{:.0}", monitor.rate(live.now())),
                                "frames/s",
                                false,
                            ))
                            .child(sum(
                                monitor.errors().to_string(),
                                "bus errors",
                                monitor.errors() > 0,
                            ))
                            .child(sum(
                                monitor.lost().to_string(),
                                "frames lost",
                                monitor.lost() > 0,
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
                                .aria_label("Find a message")
                                .prefix(Icon::new(IconName::Search).small())
                                .cleanable(true),
                        ),
                    )
                    // A log is a recording already.
                    .children(live.can_send().then_some(record)),
            )
    }

    /// How the last recording ended.
    fn notice(&self, live: &Live) -> Option<Notice> {
        if let Some(problem) = &self.problem {
            return Some(problem.notice());
        }
        let recording = live.recording()?;
        match recording.problem() {
            Some(problem) => Some(problem.notice()),
            None if recording.is_running() => None,
            None => Some(Notice::done(
                format!("{} frames are recorded", recording.frames()),
                recording.path().display().to_string(),
            )),
        }
    }

    fn list(&self, monitor: &BusMonitor, now: Instant, window: &Window, cx: &Context<Self>) -> Div {
        let theme = cx.theme();
        let nothing = |text| div().child(Label::new(text).text_color(theme.muted_foreground));
        let messages = monitor.messages();
        if messages.rows().len() == 0 {
            return nothing("No message has been received yet");
        }
        let search = self.search.read(cx).value();
        let found: Vec<_> = messages.rows().filter(|row| row.matches(&search)).collect();
        if found.is_empty() {
            return nothing("No message on the bus fits the search");
        }

        let has_extended = found
            .iter()
            .any(|row| matches!(row.id(), FrameId::Extended(_)));
        let columns = Columns::new(has_extended, self.selected(monitor).is_some(), window);
        let heading = |name| {
            div()
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .child(Label::new(name).text_color(theme.muted_foreground))
        };

        v_flex()
            .rounded(theme.radius_lg)
            .border_1()
            .border_color(theme.border)
            .bg(theme.group_box)
            .child(
                columns
                    .line(
                        heading("ID"),
                        ["Message", "Sender", "Rate", "Age", "Bytes"].map(heading),
                    )
                    .py_2(),
            )
            .children(
                found
                    .into_iter()
                    .map(|row| self.line(&columns, row, now, cx)),
            )
    }

    fn line(
        &self,
        columns: &Columns,
        row: &Row,
        now: Instant,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let muted = theme.muted_foreground;
        let mono = || div().font_family(theme.mono_font_family.clone());
        let id = row.id();
        let is_selected = self.selected == Some(id);
        let has_stopped = row.has_stopped(now);
        let warnings: Vec<_> = row.warnings().collect();

        let rate = if has_stopped {
            h_flex()
                .gap_1()
                .child(
                    Icon::new(IconName::TriangleAlert)
                        .small()
                        .text_color(theme.red),
                )
                .child(Label::new("Stopped").text_color(theme.red))
        } else if row.topic().is_on_request() {
            div().child(Label::new("On request").text_color(muted))
        } else {
            let rate = row.rate(now).map(|rate| format!("{rate:.0} /s"));
            mono().children(rate.map(Label::new))
        };
        let age = Label::new(age_text(row.age(now)));
        let name = h_flex()
            .gap_2()
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .child(Label::new(row.topic().name())),
            )
            .children((!warnings.is_empty()).then(|| {
                let text: SharedString = capitalized(format!("{}.", warnings.join(", "))).into();
                div()
                    .id(("warning", key(id)))
                    .flex_shrink_0()
                    .aria_label(text.clone())
                    .tooltip(move |window, cx| Tooltip::new(text.clone()).build(window, cx))
                    .child(
                        Icon::new(IconName::TriangleAlert)
                            .small()
                            .text_color(theme.warning),
                    )
                    .test_support()
            }));

        columns
            .line(
                mono().child(Label::new(row.id_text())),
                [
                    name,
                    div().child(
                        Label::new(capitalized(row.topic().sender().to_string())).text_color(muted),
                    ),
                    rate,
                    mono().child(age.text_color(if has_stopped { theme.red } else { muted })),
                    mono()
                        .when(has_stopped, gpui::Styled::line_through)
                        .child(Label::new(row.data_text())),
                ],
            )
            .id(("message", key(id)))
            .py_1p5()
            .border_t_1()
            .border_color(theme.border)
            .cursor_pointer()
            .map(|this| {
                // The colours with a meaning stay under the pointer.
                if is_selected {
                    this.bg(theme.sidebar_accent)
                } else if has_stopped {
                    this.bg(theme.danger.opacity(0.18))
                } else {
                    this.hover(|this| this.bg(theme.accent))
                }
            })
            .role(Role::Row)
            .aria_selected(is_selected)
            .focusable()
            .tab_index(0)
            .focus_visible(|this| this.bg(theme.accent))
            .on_click(cx.listener(move |this, _, _, cx| this.select(id, cx)))
            .test_support()
    }

    fn selected<'a>(&self, monitor: &'a BusMonitor) -> Option<&'a Row> {
        monitor.messages().get(self.selected?)
    }

    /// The values of the selected message, beside the list.
    fn panel(row: &Row, now: Instant, cx: &Context<Self>) -> Div {
        let theme = cx.theme();
        let muted = theme.muted_foreground;
        let has_stopped = row.has_stopped(now);
        let fields = row.content().map(Content::fields).unwrap_or_default();
        let no_fields = match (row.content(), row.problem()) {
            (None, Some(problem)) => Some(format!(
                "The last frame has no values that can be shown: {problem}."
            )),
            (Some(Content::Bytes), _) => {
                Some("The manager does not know what the bytes mean.".into())
            }
            _ => None,
        };

        v_flex()
            .w(px(256.))
            .flex_shrink_0()
            .h_full()
            .bg(theme.sidebar)
            .border_l_1()
            .border_color(theme.sidebar_border)
            .child(
                h_flex()
                    .flex_shrink_0()
                    .justify_between()
                    .gap_2()
                    .px_4()
                    .py_3()
                    .border_b_1()
                    .border_color(theme.sidebar_border)
                    .child(
                        v_flex()
                            .min_w_0()
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(Label::new(row.topic().name())),
                            )
                            .child(
                                Label::new(format!("From: {}", row.topic().sender()))
                                    .text_sm()
                                    .text_color(muted),
                            ),
                    )
                    .child(
                        Button::new("close-message")
                            .icon(Icon::new(IconName::X))
                            .ghost()
                            .accessibility_label("Close")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.selected = None;
                                cx.notify();
                            })),
                    ),
            )
            .child(
                v_flex()
                    .id("message-values")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px_4()
                    .py_2()
                    .children(has_stopped.then(|| {
                        Self::mark(
                            IconName::TriangleAlert,
                            theme.red,
                            format!(
                                "Stopped {} ago. These are the last values.",
                                age_text(row.age(now))
                            ),
                        )
                    }))
                    .children(
                        fields
                            .into_iter()
                            .enumerate()
                            .map(|(index, field)| Self::value(index, field, has_stopped, cx)),
                    )
                    .children(no_fields.map(|text| Label::new(text).text_color(muted).py_2()))
                    .child(Self::frame(row, cx))
                    .test_support(),
            )
    }

    /// A value of the selected message. Its meaning is in a tooltip.
    fn value(index: usize, field: Field, is_old: bool, cx: &App) -> Stateful<Div> {
        let theme = cx.theme();
        let Field {
            name,
            description,
            value,
            unit,
        } = field;
        let is_known = value.is_some();
        let value = value.unwrap_or_else(|| "Unknown".into());
        let text = match unit {
            "" => value,
            unit => format!("{value} {unit}"),
        };

        h_flex()
            .id(("field", index))
            .items_start()
            .justify_between()
            .gap_3()
            .py_1p5()
            .border_b_1()
            .border_color(theme.sidebar_border)
            .when(!description.is_empty(), |this| {
                this.aria_label(name)
                    .aria_description(description)
                    .tooltip(move |window, cx| Tooltip::new(description).build(window, cx))
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(Label::new(name).text_color(theme.muted_foreground)),
            )
            .child(
                div()
                    .max_w(px(120.))
                    .text_right()
                    .when(is_old, gpui::Styled::line_through)
                    .child(
                        Label::new(text)
                            .when(!is_known, |this| this.text_color(theme.muted_foreground)),
                    ),
            )
    }

    /// The bytes of the selected message, and whether its frames are in order.
    fn frame(row: &Row, cx: &App) -> Div {
        let theme = cx.theme();
        let muted = theme.muted_foreground;
        let is_right =
            matches!(row.content(), Some(Content::Message(..))) && row.warnings().next().is_none();
        let period = row
            .topic()
            .period()
            .map(|period| format!("It comes every {} ms. ", period.as_millis()));

        v_flex()
            .gap_2()
            .py_3()
            .child(
                div()
                    .font_family(theme.mono_font_family.clone())
                    .child(Label::new(row.data_text())),
            )
            .children(is_right.then(|| {
                Self::mark(
                    IconName::CircleCheck,
                    theme.success_foreground,
                    "Every checksum and counter was right",
                )
            }))
            .children(
                row.warnings()
                    .map(|warning| Self::mark(IconName::TriangleAlert, theme.warning, warning)),
            )
            .child(
                Label::new(format!(
                    "Identifier 0x{}. {}Frames received: {}.",
                    row.id_text(),
                    period.unwrap_or_default(),
                    row.frames()
                ))
                .text_sm()
                .text_color(muted),
            )
    }

    /// A line with an icon, so that the colour is not the only sign.
    fn mark(icon: IconName, color: gpui::Hsla, text: impl Into<SharedString>) -> Div {
        h_flex()
            .items_start()
            .gap_2()
            .py_1()
            .child(
                Icon::new(icon)
                    .small()
                    .flex_shrink_0()
                    .mt_0p5()
                    .text_color(color),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(Label::new(text).text_sm().text_color(color)),
            )
    }
}

impl Render for Bus {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let cx = &*cx;
        let page = h_flex().size_full().items_stretch();
        let Some(live) = self.connection.read(cx).live() else {
            return page;
        };
        let now = live.now();
        let monitor = live.monitor();

        page.child(
            div().flex_1().min_w_0().h_full().child(
                Page::body().child(
                    v_flex()
                        .gap_4()
                        .child(self.heading(live, cx))
                        .children(self.notice(live))
                        .child(self.list(monitor, now, window, cx)),
                ),
            ),
        )
        .children(self.selected(monitor).map(|row| Self::panel(row, now, cx)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection::Target;
    use crate::pages::{Area, PAGES};
    use crate::test_window::TestWindow;
    use aphid_can::{AliveCounter, Kind, Message};
    use boot_protocol::NodeId;
    use can_usb_protocol::{BusEvent, Frame};
    use gpui::TestAppContext;
    use manager_core::replay::Pace;
    use manager_core::session::Session;
    use std::fs;
    use std::path::PathBuf;

    const BMS_STATUS: usize = 0x111;
    const REAR_EXTREMES: usize = 0x202;

    impl TestWindow<'_> {
        fn open_bus(&mut self) {
            let page = PAGES.iter().position(|page| page.area == Area::Bus);
            self.click(Area::Bus.name());
            self.click(("page", page.unwrap()));
        }

        fn has_message(&mut self, id: usize) -> bool {
            self.has(("message", id))
        }

        fn report(&mut self, frames: impl IntoIterator<Item = Frame>) {
            self.simulation
                .report(frames.into_iter().map(|frame| BusEvent::Frame {
                    timestamp_us: 0,
                    frame,
                }));
        }

        fn live<T>(&mut self, look: impl FnOnce(&Live) -> T) -> T {
            self.connection
                .read_with(self.cx, |connection, _| look(connection.live().unwrap()))
        }

        fn replay(&mut self, log: PathBuf) {
            self.connection.update(self.cx, |connection, cx| {
                let session = Session::replay(log, Pace::Fastest);
                connection.connect(Target::Log, session, cx);
            });
            self.wait_until("the log ends", |test| {
                test.connection.read_with(test.cx, |connection, _| {
                    connection
                        .live()
                        .is_some_and(|live| live.log_ended().is_some())
                })
            });
        }
    }

    /// A file that does not exist. Each test has its own.
    fn new_file(name: &str) -> PathBuf {
        let directory = std::env::temp_dir().join("aphid-manager-tests");
        fs::create_dir_all(&directory).unwrap();
        let path = directory.join(format!("window-{name}-{}.log", std::process::id()));
        let _ = fs::remove_file(&path);
        path
    }

    fn connected(cx: &mut TestAppContext) -> TestWindow<'_> {
        let mut test = TestWindow::connected(cx, PAGES);
        test.open_bus();
        test
    }

    #[gpui::test]
    fn every_message_has_a_row_with_its_name_sender_and_rate(cx: &mut TestAppContext) {
        let mut test = connected(cx);

        test.wait_until("the rows", |test| test.has_message(REAR_EXTREMES));

        assert!(test.has_message(BMS_STATUS));
        for text in ["111", "BMS status", "Front BMS", "Contactor command", "VCM"] {
            assert!(test.shows(text), "{text}");
        }
        assert!(test.shows_part(" /s"));
    }

    #[gpui::test]
    fn the_list_can_be_searched(cx: &mut TestAppContext) {
        let mut test = connected(cx);
        test.wait_until("the rows", |test| test.has_message(REAR_EXTREMES));

        for (search, front_status, rear_extremes) in [
            ("bms status", true, false),
            ("rear", false, true),
            ("0x111", true, false),
            ("front extremes", false, false),
        ] {
            test.search(search);
            let found = [BMS_STATUS, REAR_EXTREMES].map(|id| test.has_message(id));
            assert_eq!(found, [front_status, rear_extremes], "{search}");
        }

        test.search("inverter");
        assert!(test.shows("No message on the bus fits the search"));
    }

    #[gpui::test]
    fn a_selected_message_shows_its_values_and_its_bytes(cx: &mut TestAppContext) {
        let mut test = connected(cx);
        test.wait_until("the rows", |test| test.has_message(BMS_STATUS));
        assert!(!test.has("message-values"));

        test.click(("message", BMS_STATUS));

        for text in [
            "From: front BMS",
            "Discharge limit",
            "State of charge",
            "80.0 %",
            "Every checksum and counter was right",
        ] {
            assert!(test.shows(text), "{text}");
        }
        assert!(test.shows_part("Identifier 0x111. It comes every 10 ms."));
        let data = test.live(|live| {
            let row = live.monitor().messages().get(FrameId::Standard(0x111));
            row.unwrap().data_text()
        });
        // The counter and the checksum change.
        assert!(test.shows_part(&data[..17]), "{data}");

        test.click("close-message");
        assert!(!test.has("message-values"));
    }

    #[gpui::test]
    fn a_wrong_checksum_is_marked_and_shows_no_values(cx: &mut TestAppContext) {
        let mut test = connected(cx);
        let id = Kind::VcmLoads.id();
        test.report([Frame::new(id, &[0; 8]).unwrap()]);
        test.wait_until("the row", |test| test.has_message(id.into()));

        assert!(test.has(("warning", usize::from(id))));
        test.click(("message", usize::from(id)));

        assert!(test.shows("1 frame with a wrong checksum"));
        assert!(test.shows("The last frame has no values that can be shown: wrong checksum."));
    }

    #[gpui::test]
    fn an_unknown_identifier_only_has_its_bytes(cx: &mut TestAppContext) {
        let mut test = connected(cx);
        test.report([
            Frame::new(0x55_u16, &[1, 2, 3]).unwrap(),
            Frame::new(0x55_u32, &[4, 5, 6]).unwrap(),
        ]);
        let extended = 0x55 | 1 << 31;
        test.wait_until("the rows", |test| {
            test.has_message(0x55) && test.has_message(extended)
        });
        assert!(test.shows("00000055") && test.shows("01 02 03"));

        test.click(("message", extended));

        assert!(test.shows("The manager does not know what the bytes mean."));
        assert!(test.shows("04 05 06"));
    }

    #[gpui::test]
    fn a_message_that_has_stopped_is_marked(cx: &mut TestAppContext) {
        let mut test = connected(cx);
        test.wait_until("the rows", |test| test.has_message(REAR_EXTREMES));
        test.click(("message", REAR_EXTREMES));
        assert!(!test.shows("Stopped"));

        test.simulation
            .with_bus(|bus| bus.node_mut(NodeId::REAR_BMS).unwrap().switch_off());
        test.wait_for("Stopped");

        assert!(test.shows_part("These are the last values."));
        test.search("front");
        assert!(!test.shows("Stopped"), "the front BMS still sends");
    }

    #[gpui::test]
    fn records_to_a_file_on_every_page(cx: &mut TestAppContext) {
        let path = new_file("recorded");
        let name = path.file_name().unwrap().display().to_string();
        let mut test = connected(cx);

        test.click("record");
        let chosen = path.clone();
        test.cx.simulate_new_path_selection(|_| Some(chosen));
        test.wait_for("Recording");
        test.click(Area::Car.name());
        assert!(test.shows(&name));
        test.wait_until("frames", |test| {
            test.live(|live| live.recording().unwrap().frames() > 100)
        });
        test.click(Area::Bus.name());
        test.click("stop-recording");

        assert!(!test.shows("Recording"));
        assert!(test.shows(&path.display().to_string()));
        let frames = test.live(|live| live.recording().unwrap().frames());
        assert!(test.shows(&format!("{frames} frames are recorded")));
        let recorded = fs::read_to_string(&path).unwrap().lines().count();
        assert_eq!(recorded as u64, frames);

        // It can be read back, and nothing in it seems to have stopped.
        test.click("disconnect");
        test.wait_until_it_can_connect();
        test.replay(path.clone());
        fs::remove_file(path).unwrap();
        test.open_bus();
        test.run_for(BusMonitor::MEMORY + Duration::from_millis(200));
        assert!(test.has_message(BMS_STATUS));
        assert!(!test.shows("Stopped"));
        assert_eq!(test.live(|live| live.monitor().frames()), frames);
        assert!(!test.has("record"), "a log is a recording already");
    }

    #[gpui::test]
    fn a_recording_never_replaces_a_file(cx: &mut TestAppContext) {
        let path = new_file("existing");
        fs::write(&path, "a drive").unwrap();
        let mut test = connected(cx);

        test.click("record");
        let chosen = path.clone();
        test.cx.simulate_new_path_selection(|_| Some(chosen));

        test.wait_for("The recording did not start");
        assert!(test.shows_part("exists already"));
        assert!(test.has("record"));
        assert_eq!(fs::read_to_string(&path).unwrap(), "a drive");
        fs::remove_file(path).unwrap();
    }

    #[gpui::test]
    fn an_unplugged_interface_leaves_a_complete_recording(cx: &mut TestAppContext) {
        let path = new_file("unplugged");
        let mut test = connected(cx);
        let chosen = path.clone();
        test.connection.update(test.cx, |connection, cx| {
            connection.start_recording(chosen, cx)
        });
        test.wait_until("frames", |test| {
            test.live(|live| live.recording().unwrap().frames() > 20)
        });

        test.simulation.unplug();

        test.wait_for("The interface was unplugged");
        assert!(test.shows_part(&format!("is in {}", path.display())));
        let recorded = fs::read_to_string(&path).unwrap();
        fs::remove_file(path).unwrap();
        assert!(recorded.ends_with('\n') && recorded.lines().count() > 20);
    }

    #[gpui::test]
    fn quitting_leaves_a_complete_recording(cx: &mut TestAppContext) {
        let path = new_file("quit");
        let mut test = connected(cx);
        let chosen = path.clone();
        test.connection.update(test.cx, |connection, cx| {
            connection.start_recording(chosen, cx)
        });
        test.wait_until("frames", |test| {
            test.live(|live| live.recording().unwrap().frames() > 20)
        });
        let frames = test.live(|live| live.recording().unwrap().frames());

        test.cx.quit();

        let recorded = fs::read_to_string(&path).unwrap();
        fs::remove_file(path).unwrap();
        assert!(recorded.ends_with('\n'));
        assert!(recorded.lines().count() as u64 >= frames);
    }

    /// 4000 frames in a second, with a recording and a selected message. A slow
    /// computer gives them more time.
    #[gpui::test]
    fn keeps_up_with_a_full_bus(cx: &mut TestAppContext) {
        const FRAMES: u64 = 4000;
        let path = new_file("full");
        let mut test = connected(cx);
        test.wait_until("the rows", |test| test.has_message(BMS_STATUS));
        test.click(("message", BMS_STATUS));
        let chosen = path.clone();
        test.connection.update(test.cx, |connection, cx| {
            connection.start_recording(chosen, cx)
        });
        let kinds: Vec<_> = (0..=0x7ff_u16)
            .filter_map(|id| Kind::try_from(id).ok())
            .collect();

        for step in 0..FRAMES / 40 {
            let messages = (0..40).map(|number| {
                let kind = kinds[(step * 40 + number) as usize % kinds.len()];
                let data = [0, 0, 0, 0, 0, 0, step as u8 & 0x0f, number as u8];
                Frame::new(kind.id(), &data).unwrap()
            });
            test.report(messages);
            test.run_for(Duration::from_millis(10));
        }
        test.wait_until("every frame", |test| {
            test.live(|live| live.recording().unwrap().frames() >= FRAMES)
        });

        assert_eq!(test.live(|live| live.monitor().lost()), 0);
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn an_age_has_the_unit_that_is_easy_to_read() {
        for (millis, text) in [
            (0, "0 ms"),
            (999, "999 ms"),
            (2_440, "2.4 s"),
            (59_900, "59.9 s"),
            (185_000, "3 min"),
        ] {
            assert_eq!(age_text(Duration::from_millis(millis)), text);
        }
    }

    /// The simulated car does not use this message, so the values are known.
    #[gpui::test]
    fn a_value_that_the_sender_does_not_know_is_unknown(cx: &mut TestAppContext) {
        let message = Message::VcmMotion(aphid_can::vcm::Motion::default());
        let mut test = connected(cx);
        let data = message.encode(AliveCounter::default());
        test.report([Frame::new(message.id(), &data).unwrap()]);
        let id = usize::from(message.id());
        test.wait_until("the row", |test| test.has_message(id));

        test.click(("message", id));

        assert!(test.shows("Motor speed") && test.shows("Unknown"));
        assert!(test.shows("0.00 Nm"));
    }
}
