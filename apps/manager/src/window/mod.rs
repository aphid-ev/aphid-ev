//! The main window: the icons of the areas, the sidebar and the page beside
//! it. Without a connection it shows what the user can connect to.

mod connect;
mod sidebar;

use std::collections::HashMap;

use gpui::{
    AnyView, App, AppContext as _, Context, Entity, FontWeight, InteractiveElement as _,
    IntoElement, ParentElement as _, Render, StatefulInteractiveElement as _, Styled as _,
    TitlebarOptions, Window, WindowOptions, div, img, prelude::FluentBuilder as _, px, size,
};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{
    Button, ButtonCustomVariant, ButtonVariant, ButtonVariants as _,
};
use gpui_kit::component::label::Label;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, Selectable as _, Sizable as _, Size, WindowExt as _,
    h_flex, v_flex,
};
use manager_core::session::Source;
use strum::VariantArray as _;

use crate::connection::{Connection, Live};
use crate::pages::{Area, Page};
use crate::theme;

/// What the user wants while a firmware update may run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Leaving {
    Disconnect,
    CloseWindow,
}

/// What the main window shows.
pub struct MainWindow {
    connection: Entity<Connection>,
    pages: &'static [Page],
    /// The index of the page in `pages`.
    current: usize,
    /// The pages that the user has opened since the window connected.
    opened: HashMap<usize, AnyView>,
}

impl MainWindow {
    /// A window with `pages`, of which there is at least one.
    pub fn new(
        connection: Entity<Connection>,
        pages: &'static [Page],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe_in(&connection, window, Self::connection_changed)
            .detach();

        let this = cx.weak_entity();
        window.on_window_should_close(cx, move |window, cx| {
            this.update(cx, |this, cx| {
                this.may_leave(Leaving::CloseWindow, window, cx)
            })
            .unwrap_or(true)
        });

        Self {
            connection,
            pages,
            current: 0,
            opened: HashMap::new(),
        }
    }

    fn connection_changed(
        &mut self,
        connection: Entity<Connection>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if connection.read(cx).live().is_some() {
            self.show(self.current, window, cx);
        } else if !self.opened.is_empty() {
            self.opened.clear();
            // A question about an update has no meaning any more.
            window.close_all_dialogs(cx);
        }
        cx.notify();
    }

    /// Shows a page, which needs a connection.
    fn show(&mut self, page: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.current = page;
        if !self.opened.contains_key(&page) {
            let view = (self.pages[page].open)(self.connection.clone(), window, cx);
            self.opened.insert(page, view);
        }
        cx.notify();
    }

    fn page(&self) -> &'static Page {
        &self.pages[self.current]
    }

    fn disconnect(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.may_leave(Leaving::Disconnect, window, cx) {
            self.connection.update(cx, Connection::disconnect);
        }
    }

    /// Whether nothing is in the way. Asks the user when an update runs, and
    /// then does it after a yes.
    fn may_leave(&mut self, leaving: Leaving, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(node) = self.connection.read(cx).updating() else {
            return true;
        };
        // The window can be closed again while the question is there.
        if window.has_active_dialog(cx) {
            return false;
        }

        let ecu = node.name().unwrap_or("ECU");
        let connection = self.connection.clone();
        window.open_alert_dialog(cx, move |question, _, _| {
            let connection = connection.clone();
            question
                .confirm()
                .title(format!("Stop the update of the {ecu}?"))
                .description(format!(
                    "The {ecu} has no valid firmware until the update is done. If you stop now, \
                     it waits in its bootloader and does not work until it is updated again."
                ))
                .cancel_text("Keep updating")
                .ok_text(match leaving {
                    Leaving::Disconnect => "Stop and disconnect",
                    Leaving::CloseWindow => "Stop and close",
                })
                .ok_variant(ButtonVariant::Danger)
                .on_ok(move |_, window, cx| {
                    match leaving {
                        Leaving::Disconnect => connection.update(cx, Connection::disconnect),
                        // The connection ends with the program.
                        Leaving::CloseWindow => window.remove_window(),
                    }
                    true
                })
        });
        false
    }

    /// Says on every page that the values are not from the car now.
    fn mark(live: &Live, cx: &App) -> Option<impl IntoElement + use<>> {
        let text = match live.source() {
            Source::Interface(_) => return None,
            Source::Simulated => {
                "Simulated car. These values do not come from the Beetle.".to_string()
            }
            Source::Log(path) => {
                let name = path.file_name().unwrap_or(path.as_os_str()).display();
                match live.log_ended() {
                    None => format!("Recorded log {name}. These values are not from now."),
                    Some(0) => format!("The recorded log {name} has ended."),
                    Some(skipped) => format!(
                        "The recorded log {name} has ended. Lines that could not be read: {skipped}."
                    ),
                }
            }
        };

        Some(
            h_flex()
                .flex_shrink_0()
                .justify_center()
                .gap_2()
                .px_4()
                .py_1()
                .bg(cx.theme().warning)
                .text_color(cx.theme().warning_foreground)
                .font_weight(FontWeight::SEMIBOLD)
                .child(Icon::new(IconName::TriangleAlert).small())
                .child(Label::new(text).text_color(cx.theme().warning_foreground)),
        )
    }

    /// Green when it is selected, like everything in the navigation.
    fn navigation(button: Button, is_selected: bool, cx: &App) -> Button {
        let theme = cx.theme();
        let colors = ButtonCustomVariant::new(cx)
            .hover(theme.accent)
            .active(theme.sidebar_accent);

        button
            .custom(if is_selected {
                colors.foreground(theme.sidebar_accent_foreground)
            } else {
                colors
                    .foreground(theme.sidebar_foreground)
                    .hover_foreground(theme.foreground)
            })
            .selected(is_selected)
    }

    /// The icons at the left edge, for the areas that have a page.
    fn rail(&self, is_connected: bool, cx: &Context<Self>) -> impl IntoElement + use<> {
        let areas = Area::VARIANTS.iter().filter_map(|area| {
            let first = self.pages.iter().position(|page| page.area == *area)?;
            Some((*area, first))
        });
        let current = self.page().area;

        v_flex()
            .flex_shrink_0()
            .w(px(56.))
            .items_center()
            .gap_2()
            .py_3()
            .bg(cx.theme().title_bar)
            .border_r_1()
            .border_color(cx.theme().title_bar_border)
            .child(img(theme::LOGO).size(px(36.)).mb_2())
            .children(areas.map(|(area, first)| {
                let button = Button::new(area.name())
                    .icon(Icon::new(area.icon()).with_size(px(20.)))
                    .with_size(Size::Size(px(40.)))
                    .tooltip(area.name())
                    .accessibility_label(area.name())
                    .disabled(!is_connected)
                    .on_click(cx.listener(move |this, _, window, cx| this.show(first, window, cx)));
                Self::navigation(button, is_connected && area == current, cx)
            }))
    }

    /// The page with its title above it.
    fn content(&self, cx: &App) -> impl IntoElement + use<> {
        v_flex()
            .flex_1()
            .min_w_0()
            .child(
                h_flex()
                    .flex_shrink_0()
                    .h(px(52.))
                    .px_5()
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .text_lg()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(Label::new(self.page().title())),
            )
            .child(
                div()
                    .id("page")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p_5()
                    .children(self.opened.get(&self.current).cloned()),
            )
    }
}

impl Render for MainWindow {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let cx = &*cx;
        let connection = self.connection.read(cx);
        let live = connection.live();
        let mark = live.and_then(|live| Self::mark(live, cx));
        let sidebar = live.map(|live| self.sidebar(live, cx));
        let choices = live
            .is_none()
            .then(|| Self::choices(&self.connection, connection, cx));
        let is_connected = live.is_some();

        v_flex()
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .children(mark)
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .items_stretch()
                    .child(self.rail(is_connected, cx))
                    .children(sidebar)
                    .children(choices)
                    .when(is_connected, |this| this.child(self.content(cx))),
            )
    }
}

/// Opens a window that shows the view made by `build`. Ends the program if the
/// window cannot be opened.
pub fn open<V: Render>(
    title: &'static str,
    cx: &mut App,
    build: impl FnOnce(&mut Window, &mut Context<V>) -> V + 'static,
) {
    let options = WindowOptions {
        titlebar: Some(TitlebarOptions {
            title: Some(title.into()),
            ..TitlebarOptions::default()
        }),
        window_min_size: Some(size(px(960.), px(600.))),
        app_id: Some("aphid-manager".into()),
        ..WindowOptions::default()
    };
    let opening = gpui_kit::open_window(options, cx, |window, cx| cx.new(|cx| build(window, cx)));

    cx.spawn(async move |cx| {
        if let Err(error) = opening.await {
            eprintln!("manager: could not open the window: {error:#}");
            cx.update(|cx| cx.quit());
        }
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection::Target;
    use crate::pages::PAGES;
    use boot_protocol::NodeId;
    use can_usb_protocol::{BusEvent, BusState};
    use gpui::{AnyWindowHandle, ElementId, TestAppContext, VisualTestContext};
    use gpui_kit::base::test_support::texts;
    use gpui_kit::component::Root;
    use gpui_kit::test::TestWindowExt as _;
    use manager_core::session::{Claim, ConnectError, Purpose};
    use manager_core::simulation::Simulation;
    use std::cell::Cell;
    use std::rc::Rc;
    use std::thread;
    use std::time::{Duration, Instant};

    struct Blank;

    impl Render for Blank {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
        }
    }

    /// The main window without a display, with a simulated car of its own.
    struct TestWindow<'a> {
        cx: &'a mut TestAppContext,
        window: AnyWindowHandle,
        connection: Entity<Connection>,
        simulation: Simulation,
    }

    impl<'a> TestWindow<'a> {
        fn new(cx: &'a mut TestAppContext, pages: &'static [Page]) -> Self {
            // The session runs on a thread of its own, on the real clock.
            cx.executor().allow_parking();
            cx.update(|cx| {
                crate::init(cx);
                cx.set_reduce_motion(true);
            });

            let simulation = Simulation::default();
            let connection = cx.new(|cx| Connection::new(simulation.clone(), cx));
            let shown = connection.clone();
            let window = cx
                .open_window(size(px(1200.), px(800.)), |window, cx| {
                    let view = cx.new(|cx| MainWindow::new(shown, pages, window, cx));
                    Root::new(view, window, cx)
                })
                .into();

            Self {
                cx,
                window,
                connection,
                simulation,
            }
        }

        /// A window that shows the simulated car.
        fn connected(cx: &'a mut TestAppContext, pages: &'static [Page]) -> Self {
            let mut test = Self::new(cx, pages);
            test.click("connect-simulation");
            test.wait_for("Bus active");
            test
        }

        fn window<T>(&mut self, look: impl FnOnce(&mut Window, &mut App) -> T) -> T {
            self.cx
                .update_window(self.window, |_, window, cx| {
                    window.render_frame(cx);
                    look(window, cx)
                })
                .unwrap()
        }

        fn click(&mut self, id: impl Into<ElementId>) {
            self.window(|window, cx| window.click(id, cx));
            self.cx.run_until_parked();
        }

        fn has(&mut self, id: impl Into<ElementId>) -> bool {
            self.window(|window, _| window.try_find(id).is_some())
        }

        fn texts(&mut self) -> Vec<String> {
            self.window(|window, _| {
                texts(window)
                    .iter()
                    .map(|text| text.text().to_string())
                    .collect()
            })
        }

        fn shows(&mut self, text: &str) -> bool {
            self.texts().iter().any(|shown| shown == text)
        }

        fn run_for(&mut self, time: Duration) {
            let end = Instant::now() + time;
            while Instant::now() < end {
                self.step();
            }
        }

        fn step(&mut self) {
            const STEP: Duration = Duration::from_millis(5);
            thread::sleep(STEP);
            self.cx.executor().advance_clock(STEP);
            self.cx.run_until_parked();
        }

        fn wait_for(&mut self, text: &str) {
            let end = Instant::now() + Duration::from_secs(10);
            while !self.shows(text) {
                assert!(Instant::now() < end, "no {text:?} in {:?}", self.texts());
                self.step();
            }
        }

        /// Waits until the session has let go of the interface.
        fn wait_until_it_can_connect(&mut self) {
            let end = Instant::now() + Duration::from_secs(10);
            let can_connect = |connection: &Connection, _: &App| connection.can_connect();
            while !self.connection.read_with(self.cx, can_connect) {
                assert!(Instant::now() < end, "it does not disconnect");
                self.step();
            }
        }

        /// Takes the bus like an update of the rear BMS.
        fn update_rear_bms(&mut self) -> Claim {
            self.connection.read_with(self.cx, |connection, _| {
                let session = connection.live().unwrap().session();
                session.claim(Purpose::Update(NodeId::REAR_BMS)).unwrap()
            })
        }

        fn close(&mut self) -> bool {
            let closes = VisualTestContext::from_window(self.window, self.cx).simulate_close();
            self.cx.run_until_parked();
            closes
        }
    }

    const NOTHING: &str = "Nothing is connected. Choose where the data comes from.";
    const SIMULATED: &str = "Simulated car. These values do not come from the Beetle.";

    #[gpui::test]
    fn the_program_opens_its_window(cx: &mut TestAppContext) {
        cx.update(|cx| {
            crate::init(cx);
            let connection = cx.new(|cx| Connection::new(Simulation::default(), cx));
            open("Aphid EV manager", cx, |window, cx| {
                MainWindow::new(connection, PAGES, window, cx)
            });
        });
        cx.run_until_parked();

        assert_eq!(cx.windows().len(), 1);
    }

    #[gpui::test]
    fn nothing_is_connected_until_the_user_chooses(cx: &mut TestAppContext) {
        let mut test = TestWindow::new(cx, PAGES);

        test.run_for(Duration::from_millis(50));

        assert!(test.shows(NOTHING));
        for choice in ["connect-interface", "connect-simulation", "connect-log"] {
            assert!(test.has(choice), "{choice}");
        }
        assert!(!test.has("disconnect"));
    }

    #[gpui::test]
    fn connects_to_the_simulated_car_and_disconnects_again(cx: &mut TestAppContext) {
        let mut test = TestWindow::new(cx, PAGES);

        for _ in 0..2 {
            test.click("connect-simulation");
            test.wait_for("Bus active");
            assert!(!test.has("connect-simulation"));

            test.click("disconnect");
            test.wait_until_it_can_connect();
            assert!(test.shows(NOTHING));
            assert!(!test.shows(SIMULATED));
        }
        // Nothing went wrong, so nothing is explained.
        let problem = |connection: &Connection, _: &App| connection.problem().cloned();
        assert_eq!(test.connection.read_with(test.cx, problem), None);
    }

    #[gpui::test]
    fn every_page_says_that_the_car_is_simulated(cx: &mut TestAppContext) {
        let mut test = TestWindow::connected(cx, PAGES);

        for (index, page) in PAGES.iter().enumerate() {
            test.click(page.area.name());
            test.click(("page", index));

            assert!(test.shows(&page.title()), "{}", page.title());
            assert!(test.shows(SIMULATED), "{}", page.title());
        }
    }

    #[gpui::test]
    fn says_that_the_interface_was_unplugged(cx: &mut TestAppContext) {
        let mut test = TestWindow::connected(cx, PAGES);

        test.simulation.unplug();

        test.wait_for("The interface was unplugged");
        assert!(test.shows(NOTHING));

        // It can be plugged in again, and then the message is gone.
        test.click("connect-simulation");
        test.wait_for("Bus active");
        assert!(!test.shows("The interface was unplugged"));
    }

    #[gpui::test]
    fn a_missing_interface_differs_from_one_in_use(cx: &mut TestAppContext) {
        let mut test = TestWindow::new(cx, PAGES);

        for (error, message) in [
            (ConnectError::NotFound, "No CAN/USB interface is plugged in"),
            (
                ConnectError::InUse,
                "Another program is using the CAN/USB interface",
            ),
        ] {
            test.connection.update(test.cx, |connection, cx| {
                connection.connect(Target::Interface, async { Err(error) }, cx);
            });
            test.wait_for(message);
        }
    }

    #[gpui::test]
    fn a_change_on_the_bus_shows(cx: &mut TestAppContext) {
        let mut test = TestWindow::connected(cx, PAGES);

        for (state, text) in [
            (BusState::ErrorPassive, "Many bus errors"),
            (BusState::BusOff, "Bus-off"),
            (BusState::ErrorActive, "Bus active"),
        ] {
            test.simulation.report([BusEvent::BusState {
                timestamp_us: 0,
                state,
                tec: 0,
                rec: 0,
            }]);
            test.wait_for(text);
        }
    }

    /// The simulated car sends several hundred frames in this time.
    #[gpui::test]
    fn received_frames_do_not_draw_the_window_each(cx: &mut TestAppContext) {
        let test = TestWindow::connected(cx, PAGES);
        let changes = Rc::new(Cell::new(0));
        let counter = changes.clone();
        let _counting = test
            .cx
            .update(|cx| cx.observe(&test.connection, move |_, _| counter.set(counter.get() + 1)));
        let mut test = test;
        let frames =
            |connection: &Connection, _: &App| connection.live().unwrap().monitor().frames();
        let before = test.connection.read_with(test.cx, frames);

        test.run_for(Duration::from_secs(1));

        let received = test.connection.read_with(test.cx, frames) - before;
        assert!(received > 100, "{received}");
        // It refreshes twice a second. A slow computer does it less often.
        assert!(changes.get() <= 4, "{}", changes.get());
    }

    #[gpui::test]
    fn a_log_keeps_its_last_values_until_it_is_closed(cx: &mut TestAppContext) {
        const LOG: &str = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../manager-core/tests/data/parked.log"
        );
        let mut test = TestWindow::new(cx, PAGES);

        test.click("connect-log");
        test.cx
            .simulate_path_prompt_response(|_| Some(vec![LOG.into()]));

        test.wait_for("The recorded log parked.log has ended. Lines that could not be read: 1.");
        assert!(test.shows("Log ended"));
        test.click("disconnect");
        test.wait_for(NOTHING);
    }

    #[gpui::test]
    fn a_log_that_is_missing_says_so(cx: &mut TestAppContext) {
        let mut test = TestWindow::new(cx, PAGES);

        test.connection.update(test.cx, |connection, cx| {
            connection.open_log("/nothing/here.log".into(), cx);
        });

        test.wait_for("Choose another file.");
    }

    #[gpui::test]
    fn disconnecting_during_an_update_asks_first(cx: &mut TestAppContext) {
        let mut test = TestWindow::connected(cx, PAGES);
        let _bus = test.update_rear_bms();

        test.click("disconnect");
        assert!(test.has("dialog"));
        test.click("cancel");
        test.run_for(Duration::from_millis(50));
        assert!(!test.has("dialog"));
        assert!(test.shows(SIMULATED));

        test.click("disconnect");
        test.click("ok");
        test.wait_for(NOTHING);
    }

    #[gpui::test]
    fn closing_the_window_during_an_update_asks_first(cx: &mut TestAppContext) {
        let mut test = TestWindow::connected(cx, PAGES);
        let bus = test.update_rear_bms();

        assert!(!test.close());
        assert!(test.has("dialog"));
        // Once is enough.
        assert!(!test.close());
        test.click("cancel");
        drop(bus);
        assert!(test.close());
    }

    #[gpui::test]
    fn the_window_closes_when_the_user_stops_the_update(cx: &mut TestAppContext) {
        let mut test = TestWindow::connected(cx, PAGES);
        let _bus = test.update_rear_bms();

        test.close();
        test.click("ok");

        assert_eq!(test.cx.windows().len(), 0);
    }

    #[gpui::test]
    fn a_question_about_an_update_goes_away_with_the_connection(cx: &mut TestAppContext) {
        let mut test = TestWindow::connected(cx, PAGES);
        let _bus = test.update_rear_bms();
        test.click("disconnect");
        assert!(test.has("dialog"));

        test.simulation.unplug();

        test.wait_for("The interface was unplugged");
        test.run_for(Duration::from_millis(50));
        assert!(!test.has("dialog"));
    }

    const WITH_AN_ECU: &[Page] = &[
        Page {
            name: "ECUs",
            icon: IconName::Cpu,
            area: Area::Car,
            ecu: None,
            open: |_, _, cx| Page::view(cx, Blank),
        },
        Page {
            name: "Cells",
            icon: IconName::Cpu,
            area: Area::Car,
            ecu: Some(NodeId::FRONT_BMS),
            open: |_, _, cx| Page::view(cx, Blank),
        },
    ];

    #[gpui::test]
    fn a_new_page_is_in_its_area_under_its_ecu(cx: &mut TestAppContext) {
        let mut test = TestWindow::connected(cx, WITH_AN_ECU);

        assert!(test.shows("FRONT BMS"));
        test.click(("page", 1_usize));

        assert!(test.shows("Front BMS / Cells"));
        assert!(test.has(Area::Car.name()));
        assert!(!test.has(Area::Bus.name()), "it has no page");
    }
}
