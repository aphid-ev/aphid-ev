//! Writes pictures of the window to a directory, without a display: the
//! start page, each page with the simulated car, parameters that are changed, a
//! car whose ECUs do not fit together, a recording of the bus, an update, and the
//! questions. Run it with
//! `just manager screenshots <directory>`.

use std::path::PathBuf;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use boot_protocol::{EcuType, MAX_BLOCK_LEN, NodeId, SemVer, image};
use gpui::{AnyWindowHandle, AppContext as _, Entity, HeadlessAppContext, Pixels, Size, px, size};
use gpui_kit::component::Root;
use gpui_kit::test::TestWindowExt as _;
use manager::connection::{Connection, UpdateSettings};
use manager::pages::{Area, PAGES};
use manager::theme::Assets;
use manager::window::MainWindow;
use manager_core::VERSION;
use manager_core::firmware::Firmware;
use manager_core::session::Purpose;
use manager_core::simulation::{Node, SimulatedBus, Simulation};
use manager_core::update::{Image, Timeouts};

struct Camera {
    cx: HeadlessAppContext,
    window: AnyWindowHandle,
    connection: Entity<Connection>,
    directory: PathBuf,
}

impl Camera {
    fn new(simulation: Simulation, settings: UpdateSettings, directory: PathBuf) -> Self {
        Self::with_size(size(px(1200.), px(760.)), simulation, settings, directory)
    }

    fn with_size(
        size: Size<Pixels>,
        simulation: Simulation,
        settings: UpdateSettings,
        directory: PathBuf,
    ) -> Self {
        let mut cx = HeadlessAppContext::with_platform(
            gpui_kit::platform::current_platform(true).text_system(),
            Arc::new(Assets),
            gpui_kit::platform::current_headless_renderer,
        );
        // The session runs on a thread of its own.
        cx.allow_parking();
        cx.update(|cx| {
            manager::init(cx);
            cx.set_reduce_motion(true);
        });

        let connection =
            cx.update(|cx| cx.new(|cx| Connection::new(simulation, cx).with_settings(settings)));
        let shown = connection.clone();
        let window = cx
            .open_window(size, |window, cx| {
                let view = cx.new(|cx| MainWindow::new(shown, PAGES, window, cx));
                cx.new(|cx| Root::new(view, window, cx))
            })
            .expect("a window without a display opens")
            .into();
        cx.simulate_window_scale_factor_change(window, 2.0);

        Self {
            cx,
            window,
            connection,
            directory,
        }
    }

    /// Lets the window and the session run for `time`.
    fn wait(&mut self, time: Duration) {
        const STEP: Duration = Duration::from_millis(10);
        for _ in 0..time.as_millis() / STEP.as_millis() {
            thread::sleep(STEP);
            self.cx.advance_clock(STEP);
            self.cx.run_until_parked();
        }
    }

    fn click(&mut self, id: impl Into<gpui::ElementId>) {
        self.cx
            .update_window(self.window, |_, window, cx| {
                window.render_frame(cx);
                window.click(id, cx);
            })
            .expect("the window is open");
        self.wait(Duration::from_millis(200));
    }

    /// Replaces the text of a field, and sends it if `confirm` is set.
    fn enter(&mut self, id: impl Into<gpui::ElementId>, text: &str, confirm: bool) {
        self.click(id);
        self.cx
            .update_window(self.window, |_, window, cx| {
                let all = if cfg!(target_os = "macos") {
                    "cmd-a"
                } else {
                    "ctrl-a"
                };
                window.press(all, cx);
                window.input(text, cx);
                if confirm {
                    window.press("enter", cx);
                }
            })
            .expect("the window is open");
        self.wait(Duration::from_millis(600));
    }

    fn take(&mut self, name: &str) {
        self.cx
            .update_window(self.window, |_, window, cx| window.render_frame(cx))
            .expect("the window is open");
        let path = self.directory.join(format!("{name}.png"));
        self.cx
            .capture_screenshot(self.window)
            .expect("the window can be drawn without a display")
            .save(&path)
            .expect("the directory can be written to");
        println!("{}", path.display());
    }
}

fn main() {
    let directory = PathBuf::from(std::env::args_os().nth(1).unwrap_or_else(|| ".".into()));
    std::fs::create_dir_all(&directory).expect("the directory can be made");

    let simulation = Simulation::default();
    let mut camera = Camera::new(
        simulation.clone(),
        UpdateSettings::default(),
        directory.clone(),
    );
    // The logo is loaded in the background.
    camera.wait(Duration::from_millis(200));
    camera.take("start");

    camera.click("connect-simulation");
    // Long enough for a load of the bus that does not rise any more.
    camera.wait(Duration::from_millis(2500));
    for page in PAGES {
        camera.click(page.area.name());
        let index = PAGES.iter().position(|other| std::ptr::eq(other, page));
        camera.click(("page", index.expect("it is one of them")));
        camera.take(&page.title().to_lowercase().replace(" / ", "-"));
    }

    let parameters = PAGES.iter().position(|page| page.name == "Parameters");
    camera.click(PAGES[0].area.name());
    camera.click(("page", parameters.expect("it is one of them")));
    for (id, text) in [(3_usize, "900"), (8, "165"), (9, "105"), (4, "2.1")] {
        camera.enter(("value", id), text, id != 4);
    }
    camera.click(("measure", 1_usize));
    camera.wait(Duration::from_millis(600));
    camera.take("vcm-parameters-changed");
    camera.click("only-not-default");
    camera.take("vcm-parameters-not-default");
    camera.click("defaults");
    camera.take("question-defaults");
    camera.click("cancel");

    simulation.with_bus(|bus| {
        let next = SemVer {
            major: VERSION.major + 1,
            ..VERSION
        };
        bus.insert(Node::new(NodeId::FRONT_BMS, next));
        bus.insert(Node::blank(NodeId::DISPLAY));
        bus.node_mut(NodeId::REAR_BMS)
            .expect("the car has it")
            .switch_off();
    });
    camera.click(PAGES[0].area.name());
    camera.click("scan");
    camera.take("ecus-scanning");
    camera.wait(Duration::from_secs(2));
    camera.take("ecus-problems");
    take_bus(&mut camera);

    let claim = camera.cx.update(|cx| {
        let live = camera.connection.read(cx).live().expect("it is connected");
        live.session().claim(Purpose::Update(NodeId::REAR_BMS))
    });
    camera.click("disconnect");
    camera.take("question");
    drop(claim);

    simulation.unplug();
    camera.wait(Duration::from_millis(200));
    camera.take("unplugged");

    take_small(directory.clone());
    take_update(directory);
}

/// The smallest window, on the page that needs the most width.
fn take_small(directory: PathBuf) {
    let mut camera = Camera::with_size(
        MainWindow::MIN_SIZE,
        Simulation::default(),
        UpdateSettings::default(),
        directory,
    );
    camera.click("connect-simulation");
    camera.wait(Duration::from_millis(2500));
    camera.click(Area::Bus.name());
    camera.take("traffic-small");
    camera.click(("message", 0x111_usize));
    camera.take("traffic-small-selected");
}

/// The messages on the bus while the rear BMS is off, with a recording.
fn take_bus(camera: &mut Camera) {
    const FRONT_STATUS: usize = 0x111;
    const REAR_STATUS: usize = 0x112;
    // The window stands still while a picture is saved, and then counts the frames
    // that have waited as if they came at once. This is longer than the time that
    // it takes the rate over.
    const RATE_IS_RIGHT: Duration = Duration::from_millis(2500);

    camera.click(Area::Bus.name());
    let log = std::env::temp_dir().join(format!("aphid-screenshots-{}.log", std::process::id()));
    let connection = camera.connection.clone();
    camera.cx.update(|cx| {
        connection.update(cx, |connection, cx| {
            connection.start_recording(log.clone(), cx);
        });
    });
    camera.click(("message", FRONT_STATUS));
    camera.wait(RATE_IS_RIGHT);
    camera.take("traffic-recording");
    camera.click(("message", REAR_STATUS));
    camera.wait(RATE_IS_RIGHT);
    camera.take("traffic-stopped");
    camera.click("close-message");
    camera.click("stop-recording");
    camera.wait(RATE_IS_RIGHT);
    camera.take("traffic-recorded");
    // Only what this has written.
    let _ = std::fs::remove_file(log);
}

/// An update of a car with older firmware, which stops at the front BMS and then
/// goes on.
fn take_update(directory: PathBuf) {
    let newer = SemVer {
        patch: VERSION.patch + 1,
        ..VERSION
    };
    let images = [
        EcuType::VcmMain,
        EcuType::VcmSupervisor,
        EcuType::Bms,
        EcuType::Display,
    ]
    .map(|ecu| {
        let mut bytes = Node::image(Some(ecu), newer);
        bytes.resize(3 * MAX_BLOCK_LEN, 0);
        image::seal(&mut bytes).expect("there is room for the header");
        Image::new(bytes).expect("it is sealed")
    });
    let parameters = std::env::temp_dir().join(format!("aphid-screenshots-{}", std::process::id()));
    let settings = UpdateSettings {
        firmware: Firmware::new(newer, images),
        directory: parameters.clone(),
        timeouts: Timeouts {
            no_answer: Duration::from_millis(500),
            catch: Duration::from_secs(4),
            ..Timeouts::default()
        },
    };
    let mut bus = SimulatedBus::car(VERSION);
    bus.insert(Node::new(
        NodeId::DISPLAY,
        SemVer {
            patch: newer.patch + 1,
            ..newer
        },
    ));
    let front = bus.node_mut(NodeId::FRONT_BMS).expect("the car has it");
    front.refuse_reset();
    let simulation = Simulation::new(bus);

    let mut camera = Camera::new(simulation.clone(), settings, directory);
    camera.click("connect-simulation");
    camera.wait(Duration::from_millis(2500));
    let page = PAGES.iter().position(|page| page.name == "Firmware");
    camera.click(("page", page.expect("it is one of them")));
    camera.take("update");
    camera.click(("choose", usize::from(NodeId::DISPLAY.get())));
    camera.take("update-older");
    camera.click(("choose", usize::from(NodeId::DISPLAY.get())));

    camera.click("start");
    camera.wait(Duration::from_secs(3));
    camera.take("update-running");
    camera.wait(Duration::from_secs(5));
    camera.take("update-stopped");
    simulation.with_bus(|bus| {
        let front = bus.node_mut(NodeId::FRONT_BMS).expect("the car has it");
        front.sleep();
    });
    camera.click("continue");
    camera.wait(Duration::from_secs(4));
    camera.take("update-done");
    // Only what this has written.
    let _ = std::fs::remove_dir_all(parameters);
}
