//! The window without a display, for the tests.

use std::thread;
use std::time::{Duration, Instant};

use boot_protocol::NodeId;
use gpui::{
    AnyWindowHandle, App, AppContext as _, ElementId, Entity, TestAppContext, VisualTestContext,
    Window, px, size,
};
use gpui_kit::base::test_support::texts;
use gpui_kit::component::Root;
use gpui_kit::test::TestWindowExt as _;
use manager_core::session::{Claim, Purpose};
use manager_core::simulation::Simulation;

use crate::connection::{Connection, UpdateSettings};
use crate::pages::Page;
use crate::window::MainWindow;

/// The main window without a display, with a simulated car of its own.
pub(crate) struct TestWindow<'a> {
    pub(crate) cx: &'a mut TestAppContext,
    pub(crate) window: AnyWindowHandle,
    pub(crate) connection: Entity<Connection>,
    pub(crate) simulation: Simulation,
}

impl<'a> TestWindow<'a> {
    pub(crate) fn new(cx: &'a mut TestAppContext, pages: &'static [Page]) -> Self {
        Self::with_car(cx, pages, Simulation::default(), UpdateSettings::default())
    }

    /// Like [`new`](Self::new), with a car and firmware of the test.
    pub(crate) fn with_car(
        cx: &'a mut TestAppContext,
        pages: &'static [Page],
        simulation: Simulation,
        settings: UpdateSettings,
    ) -> Self {
        // The session runs on a thread of its own, on the real clock.
        cx.executor().allow_parking();
        cx.update(|cx| {
            crate::init(cx);
            cx.set_reduce_motion(true);
        });

        let connection =
            cx.new(|cx| Connection::new(simulation.clone(), cx).with_settings(settings));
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
    pub(crate) fn connected(cx: &'a mut TestAppContext, pages: &'static [Page]) -> Self {
        let mut test = Self::new(cx, pages);
        test.connect();
        test
    }

    pub(crate) fn connect(&mut self) {
        self.click("connect-simulation");
        self.wait_for("Bus active");
        self.wait_for_scan();
    }

    /// Waits until the scan for the ECUs is done, which has the bus until then.
    pub(crate) fn wait_for_scan(&mut self) {
        let end = Instant::now() + Duration::from_secs(20);
        let is_scanning = |connection: &Connection, _: &App| {
            let live = connection.live().expect("it is connected");
            live.scan().is_running()
        };
        while self.connection.read_with(self.cx, is_scanning) {
            assert!(Instant::now() < end, "the scan does not end");
            self.step();
        }
    }

    pub(crate) fn window<T>(&mut self, look: impl FnOnce(&mut Window, &mut App) -> T) -> T {
        self.cx
            .update_window(self.window, |_, window, cx| {
                window.render_frame(cx);
                look(window, cx)
            })
            .unwrap()
    }

    pub(crate) fn click(&mut self, id: impl Into<ElementId>) {
        self.window(|window, cx| window.click(id, cx));
        self.cx.run_until_parked();
    }

    pub(crate) fn has(&mut self, id: impl Into<ElementId>) -> bool {
        self.window(|window, _| window.try_find(id).is_some())
    }

    pub(crate) fn texts(&mut self) -> Vec<String> {
        self.window(|window, _| {
            texts(window)
                .iter()
                .map(|text| text.text().to_string())
                .collect()
        })
    }

    pub(crate) fn shows(&mut self, text: &str) -> bool {
        self.texts().iter().any(|shown| shown == text)
    }

    /// Whether `part` is in any text.
    pub(crate) fn shows_part(&mut self, part: &str) -> bool {
        self.texts().iter().any(|shown| shown.contains(part))
    }

    /// Replaces the text of a field.
    pub(crate) fn type_into(&mut self, id: impl Into<ElementId>, text: &str) {
        self.click(id);
        self.window(|window, cx| {
            let all = if cfg!(target_os = "macos") {
                "cmd-a"
            } else {
                "ctrl-a"
            };
            window.press(all, cx);
            window.input(text, cx);
        });
        self.cx.run_until_parked();
    }

    /// Searches in the list of a page.
    pub(crate) fn search(&mut self, text: &str) {
        self.type_into("search", text);
    }

    pub(crate) fn run_for(&mut self, time: Duration) {
        let end = Instant::now() + time;
        while Instant::now() < end {
            self.step();
        }
    }

    pub(crate) fn step(&mut self) {
        const STEP: Duration = Duration::from_millis(5);
        thread::sleep(STEP);
        self.cx.executor().advance_clock(STEP);
        self.cx.run_until_parked();
    }

    pub(crate) fn wait_for(&mut self, text: &str) {
        self.wait_until(text, |test| test.shows(text));
    }

    pub(crate) fn wait_for_part(&mut self, part: &str) {
        self.wait_until(part, |test| test.shows_part(part));
    }

    /// Waits until `is_so`. `what` is for the message when it does not happen.
    pub(crate) fn wait_until(&mut self, what: &str, mut is_so: impl FnMut(&mut Self) -> bool) {
        let end = Instant::now() + Duration::from_secs(20);
        while !is_so(self) {
            assert!(Instant::now() < end, "no {what:?} in {:?}", self.texts());
            self.step();
        }
    }

    /// Waits until the session has let go of the interface.
    pub(crate) fn wait_until_it_can_connect(&mut self) {
        let end = Instant::now() + Duration::from_secs(10);
        let can_connect = |connection: &Connection, _: &App| connection.can_connect();
        while !self.connection.read_with(self.cx, can_connect) {
            assert!(Instant::now() < end, "it does not disconnect");
            self.step();
        }
    }

    /// Takes the bus like an update of the rear BMS.
    pub(crate) fn update_rear_bms(&mut self) -> Claim {
        self.connection.read_with(self.cx, |connection, _| {
            let session = connection.live().unwrap().session();
            session.claim(Purpose::Update(NodeId::REAR_BMS)).unwrap()
        })
    }

    pub(crate) fn close(&mut self) -> bool {
        let closes = VisualTestContext::from_window(self.window, self.cx).simulate_close();
        self.cx.run_until_parked();
        closes
    }
}
