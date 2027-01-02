//! The ECUs of the car: what each one runs, and what the manager can do with it.

use boot_protocol::{EcuType, NodeId};
use gpui::{
    App, Context, Div, Entity, FontWeight, Hsla, IntoElement, ParentElement as _, Render,
    SharedString, Styled as _, Window, div, prelude::FluentBuilder as _, px,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::Button;
use gpui_kit::component::label::Label;
use gpui_kit::component::{ActiveTheme as _, Disableable as _, Icon, Sizable as _, h_flex, v_flex};
use manager_core::compatibility::Compatibility;
use manager_core::firmware::Firmware;
use manager_core::scan::EcuStatus;

use crate::capitalized;
use crate::connection::{Connection, Live, Problem, Scan};
use crate::notice::Notice;
use crate::pages::Page;
use crate::theme;

pub struct Ecus(pub Entity<Connection>);

/// The columns, with the part of the width that each one has.
const COLUMNS: [(&str, f32); 5] = [
    ("ECU", 1.2),
    ("State", 1.5),
    ("Firmware", 0.8),
    ("Parameters", 0.9),
    ("Compared with this manager", 2.2),
];

/// How much a text in the table asks for the attention of the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tone {
    Good,
    Plain,
    Muted,
    Attention,
}

impl Tone {
    fn color(self, cx: &App) -> Hsla {
        let theme = cx.theme();
        match self {
            Self::Good => theme.success_foreground,
            Self::Plain => theme.foreground,
            Self::Muted => theme.muted_foreground,
            Self::Attention => theme.warning,
        }
    }
}

/// One ECU in the words of the table.
struct Row {
    node: NodeId,
    state: (&'static str, IconName, Tone),
    firmware: (String, Tone),
    parameters: (&'static str, Tone),
    compared: (String, Tone),
}

impl Row {
    fn new(node: NodeId, status: &EcuStatus, inside: &Firmware) -> Self {
        let state = match status {
            EcuStatus::Running { .. } => ("Running", IconName::CircleCheck, Tone::Good),
            EcuStatus::Bootloader => (
                "In its bootloader",
                IconName::TriangleAlert,
                Tone::Attention,
            ),
            EcuStatus::NoAnswer => ("No answer", IconName::CircleAlert, Tone::Attention),
        };
        let firmware = match status {
            EcuStatus::Running { version, .. } => (version.to_string(), Tone::Plain),
            EcuStatus::Bootloader => ("None".into(), Tone::Muted),
            EcuStatus::NoAnswer => ("Unknown".into(), Tone::Muted),
        };

        Self {
            node,
            state,
            firmware,
            parameters: Self::parameters(node, status),
            compared: Self::compared(node, status, inside),
        }
    }

    fn parameters(node: NodeId, status: &EcuStatus) -> (&'static str, Tone) {
        match status {
            EcuStatus::Running {
                info: Some(info), ..
            } => match info {
                info if info.unsaved_changes => ("Not saved", Tone::Attention),
                // The fingerprint of a table without parameters.
                info if info.fingerprint == 0 => ("None", Tone::Muted),
                _ => ("All saved", Tone::Plain),
            },
            EcuStatus::Running { info: None, .. } if node == NodeId::VCM_SUPERVISOR => {
                ("None", Tone::Muted)
            }
            EcuStatus::Bootloader => ("None", Tone::Muted),
            EcuStatus::Running { info: None, .. } | EcuStatus::NoAnswer => ("Unknown", Tone::Muted),
        }
    }

    fn compared(node: NodeId, status: &EcuStatus, firmware: &Firmware) -> (String, Tone) {
        let compared = node.ecu().and_then(|ecu| {
            let compared = Compatibility::of(ecu, status, firmware)?;
            let tone = match compared {
                // It is only certain with an image to compare with.
                Compatibility::Older if firmware.image(ecu).is_some() => Tone::Attention,
                Compatibility::Same
                | Compatibility::Development
                | Compatibility::Older
                | Compatibility::Newer => Tone::Muted,
                Compatibility::OlderMajor
                | Compatibility::NewerMajor
                | Compatibility::Bootloader => Tone::Attention,
            };
            Some((compared.advice(ecu, firmware), tone))
        });

        match compared {
            Some(compared) => compared,
            None if node == NodeId::VCM_SUPERVISOR => (
                "The VCM tells its version, and has not done so.".into(),
                Tone::Muted,
            ),
            None => (
                "It may be off, asleep or not connected.".into(),
                Tone::Muted,
            ),
        }
    }

    fn cells(self, cx: &App) -> [Div; COLUMNS.len()] {
        let text = |text: SharedString, tone: Tone| Label::new(text).text_color(tone.color(cx));
        let name = self.node.name().unwrap_or("Unknown ECU");
        let (state, icon, state_tone) = self.state;

        [
            v_flex()
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(Label::new(capitalized(name))),
                )
                .child(text(format!("Node {}", self.node.get()).into(), Tone::Muted).text_sm()),
            h_flex()
                .gap_2()
                .child(Icon::new(icon).small().text_color(state_tone.color(cx)))
                .child(text(state.into(), state_tone)),
            div()
                .when(self.firmware.1 == Tone::Plain, |this| {
                    this.font_family(cx.theme().mono_font_family.clone())
                })
                .child(text(self.firmware.0.into(), self.firmware.1)),
            div().child(text(self.parameters.0.into(), self.parameters.1)),
            div().child(text(self.compared.0.into(), self.compared.1).text_sm()),
        ]
    }
}

impl Ecus {
    fn line(cells: [Div; COLUMNS.len()]) -> Div {
        h_flex()
            .gap_4()
            .px_4()
            .children(cells.into_iter().zip(COLUMNS).map(|(cell, (_, width))| {
                let mut cell = cell.min_w_0().flex_basis(px(0.));
                cell.style().flex_grow = Some(width);
                cell
            }))
    }

    fn table(
        found: &[(NodeId, EcuStatus)],
        inside: &Firmware,
        cx: &App,
    ) -> impl IntoElement + use<> {
        let theme = cx.theme();
        let heading = COLUMNS.map(|(name, _)| {
            div()
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .child(Label::new(name).text_color(theme.muted_foreground))
        });

        v_flex()
            .rounded(theme.radius_lg)
            .border_1()
            .border_color(theme.border)
            .bg(theme.group_box)
            .child(Self::line(heading).py_2())
            .children(found.iter().map(|(node, status)| {
                Self::line(Row::new(*node, status, inside).cells(cx))
                    .py_3()
                    .border_t_1()
                    .border_color(theme.border)
            }))
    }

    /// The version of the manager and what it has inside.
    fn about(firmware: &Firmware) -> String {
        let version = firmware.manager();
        let ecus: Vec<_> = firmware
            .images()
            .iter()
            .filter_map(|image| image.ecu().map(EcuType::name))
            .collect();

        if ecus.is_empty() {
            format!("This manager has version {version} and no firmware inside.")
        } else {
            format!(
                "This manager has version {version} and firmware inside for: {}.",
                ecus.join(", ")
            )
        }
    }

    /// The result of the scan in one line, and what to do or know about it.
    fn summary(scan: &Scan, inside: &Firmware) -> (String, String) {
        let found = scan.found();
        let count = |is_counted: fn(&EcuStatus) -> bool| {
            found
                .iter()
                .filter(|(_, status)| is_counted(status))
                .count()
        };
        let running = count(|status| matches!(status, EcuStatus::Running { .. }));
        let silent = count(|status| *status == EcuStatus::NoAnswer);

        if found.is_empty() {
            let title = if scan.is_running() {
                "Looking for the ECUs…"
            } else {
                "The ECUs are unknown"
            };
            return (title.into(), Self::about(inside));
        }
        if silent == found.len() {
            return (
                "No ECU answers".into(),
                "Check the cable to the car and that the key is on.".into(),
            );
        }
        let title = if running == found.len() {
            "Every ECU is running".into()
        } else {
            format!("{running} of {} ECUs are running", found.len())
        };
        (title, Self::about(inside))
    }

    fn scanned(&self, live: &Live, inside: &Firmware, is_updating: bool, cx: &App) -> Div {
        let scan = live.scan();
        let (title, details) = Self::summary(scan, inside);
        let connection = self.0.clone();
        let does_not_fit = !EcuStatus::fit_together(scan.found());

        v_flex()
            .gap_5()
            .child(
                h_flex()
                    .gap_4()
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap_1()
                            .child(
                                div()
                                    .font_family(theme::DISPLAY_FONT)
                                    .font_weight(FontWeight::EXTRA_BOLD)
                                    .text_size(px(26.))
                                    .child(Label::new(title)),
                            )
                            .child(Label::new(details).text_color(cx.theme().muted_foreground)),
                    )
                    .child(
                        Button::new("scan")
                            .icon(Icon::new(IconName::RefreshCw))
                            .label("Scan again")
                            .loading(scan.is_running())
                            .disabled(scan.is_running() || is_updating)
                            .on_click(move |_, _, cx| connection.update(cx, Connection::scan)),
                    ),
            )
            .children(scan.problem().map(Problem::notice))
            .children(does_not_fit.then(|| {
                Notice::warning(
                    "These ECUs do not work together",
                    "There is a breaking change between their versions. Update the older ones.",
                )
            }))
            .children((!scan.found().is_empty()).then(|| Self::table(scan.found(), inside, cx)))
    }
}

impl Render for Ecus {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let connection = self.0.read(cx);
        let is_updating =
            connection.live().is_some_and(Live::is_updating) || connection.updating().is_some();

        Page::body().children(connection.live().map(|live| {
            if live.can_send() {
                self.scanned(live, &connection.settings().firmware, is_updating, cx)
            } else {
                div().child(Notice::warning(
                    "A recorded log cannot be scanned",
                    "The manager has to ask the ECUs, and nobody answers in a log. Connect to the \
                     car to see its ECUs.",
                ))
            }
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pages::PAGES;
    use crate::test_window::TestWindow;
    use boot_protocol::SemVer;
    use gpui::TestAppContext;
    use manager_core::VERSION;
    use manager_core::client::Client;
    use manager_core::simulation::{Node, SimulatedBus};
    use manager_core::table::EcuTable;
    use manager_core::update::Image;
    use parameters::{ParameterId, Value};
    use std::time::Duration;

    const ANOTHER_MAJOR: SemVer = SemVer {
        major: VERSION.major + 1,
        ..VERSION
    };
    const DO_NOT_FIT: &str = "These ECUs do not work together";

    fn advice(compatibility: Compatibility, node: NodeId) -> String {
        compatibility.advice(node.ecu().unwrap(), Firmware::embedded())
    }

    impl TestWindow<'_> {
        /// Changes the car, and scans it again.
        fn scan_after(&mut self, change: impl FnOnce(&mut SimulatedBus)) {
            self.simulation.with_bus(change);
            self.click("scan");
            self.wait_for_scan();
        }

        /// What the table says about an ECU, after its name.
        fn row(&mut self, name: &str) -> Vec<String> {
            let texts = self.texts();
            // The sidebar can have the same name, before the table.
            let start = texts.iter().rposition(|text| text == name);
            let start = start.unwrap_or_else(|| panic!("no {name} in {texts:?}"));
            texts[start + 1..][..COLUMNS.len()].to_vec()
        }
    }

    #[gpui::test]
    fn scans_after_connecting_and_shows_every_ecu(cx: &mut TestAppContext) {
        let mut test = TestWindow::connected(cx, PAGES);
        let version = VERSION.to_string();

        assert!(test.shows("Every ECU is running"));
        assert!(!test.shows(DO_NOT_FIT));
        for (name, node, parameters) in [
            ("VCM", 0, "All saved"),
            ("Front BMS", 1, "None"),
            ("Rear BMS", 2, "None"),
            ("Display", 3, "None"),
            ("VCM supervisor", 4, "None"),
        ] {
            let same = advice(Compatibility::Same, NodeId::new(node).unwrap());
            let node = format!("Node {node}");
            assert_eq!(
                test.row(name),
                [&node, "Running", &version, parameters, &same],
                "{name}"
            );
        }
    }

    #[gpui::test]
    fn shows_an_ecu_that_does_not_answer(cx: &mut TestAppContext) {
        let mut test = TestWindow::connected(cx, PAGES);

        test.scan_after(|bus| bus.node_mut(NodeId::REAR_BMS).unwrap().switch_off());

        assert!(test.shows("4 of 5 ECUs are running"));
        assert_eq!(
            test.row("Rear BMS")[1..],
            [
                "No answer",
                "Unknown",
                "Unknown",
                "It may be off, asleep or not connected."
            ]
        );
    }

    #[gpui::test]
    fn wakes_an_ecu_that_sleeps(cx: &mut TestAppContext) {
        let mut test = TestWindow::connected(cx, PAGES);

        test.scan_after(|bus| bus.node_mut(NodeId::FRONT_BMS).unwrap().sleep());

        assert_eq!(test.row("Front BMS")[1], "Running");
    }

    #[gpui::test]
    fn shows_an_ecu_in_its_bootloader(cx: &mut TestAppContext) {
        let mut test = TestWindow::connected(cx, PAGES);

        test.scan_after(|bus| bus.insert(Node::blank(NodeId::DISPLAY)));

        assert_eq!(
            test.row("Display")[1..],
            [
                "In its bootloader",
                "None",
                "None",
                &advice(Compatibility::Bootloader, NodeId::DISPLAY)
            ]
        );
    }

    #[gpui::test]
    fn warns_about_another_major_version(cx: &mut TestAppContext) {
        let mut test = TestWindow::connected(cx, PAGES);

        test.scan_after(|bus| bus.insert(Node::new(NodeId::FRONT_BMS, ANOTHER_MAJOR)));

        assert!(test.shows(DO_NOT_FIT));
        let row = test.row("Front BMS");
        assert_eq!(row[2], ANOTHER_MAJOR.to_string());
        assert_eq!(row[4], advice(Compatibility::NewerMajor, NodeId::FRONT_BMS));
    }

    /// The main MCU answers for the supervisor.
    #[gpui::test]
    fn the_version_of_the_supervisor_can_be_unknown(cx: &mut TestAppContext) {
        let mut test = TestWindow::connected(cx, PAGES);

        test.scan_after(|bus| bus.node_mut(NodeId::VCM).unwrap().switch_off());

        assert_eq!(
            test.row("VCM supervisor")[1..],
            [
                "No answer",
                "Unknown",
                "Unknown",
                "The VCM tells its version, and has not done so."
            ]
        );
    }

    #[gpui::test]
    fn says_when_no_ecu_answers(cx: &mut TestAppContext) {
        let mut test = TestWindow::connected(cx, PAGES);

        test.scan_after(|bus| {
            for node in (0..5).filter_map(NodeId::new) {
                bus.remove(node);
            }
        });

        assert!(test.shows("No ECU answers"));
    }

    #[gpui::test]
    fn shows_parameter_changes_that_are_not_saved(cx: &mut TestAppContext) {
        let mut test = TestWindow::connected(cx, PAGES);
        let writing = test.connection.read_with(test.cx, |connection, _| {
            let session = connection.live().unwrap().session();
            let mut bus = session.claim("Writing").unwrap();
            session.spawn(async move {
                let table = EcuTable::of(NodeId::VCM.ecu().unwrap()).unwrap();
                let parameter = table.get(ParameterId::new(8)).unwrap();
                Client::new(&mut bus, NodeId::VCM)
                    .write(parameter, Value::U32(1000))
                    .await
                    .unwrap();
            })
        });
        while !writing.is_finished() {
            test.run_for(Duration::from_millis(5));
        }

        test.scan_after(|_| {});

        assert_eq!(test.row("VCM")[3], "Not saved");
    }

    #[gpui::test]
    fn does_not_scan_during_an_update(cx: &mut TestAppContext) {
        let mut test = TestWindow::connected(cx, PAGES);
        let bus = test.update_rear_bms();

        test.connection.update(test.cx, Connection::scan);

        assert!(test.shows("The ECUs could not be looked for"));
        assert!(test.shows("The bus is busy: Updating the rear BMS."));
        // What was found before stays.
        assert_eq!(test.row("Rear BMS")[1], "Running");

        drop(bus);
        test.scan_after(|_| {});
        assert!(!test.shows("The ECUs could not be looked for"));
    }

    #[test]
    fn an_update_that_is_certain_asks_for_attention() {
        let installed = EcuStatus::Running {
            version: SemVer {
                patch: 1,
                ..ANOTHER_MAJOR
            },
            info: None,
        };
        let later = SemVer {
            patch: 2,
            ..ANOTHER_MAJOR
        };
        let image = Image::new(Node::image(Some(EcuType::Bms), later)).unwrap();

        for (firmware, tone) in [
            (Firmware::new(later, []), Tone::Muted),
            (Firmware::new(later, [image]), Tone::Attention),
        ] {
            let (_, found) = Row::compared(NodeId::REAR_BMS, &installed, &firmware);
            assert_eq!(found, tone);
        }
    }
}
