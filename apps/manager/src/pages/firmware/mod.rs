//! The update of the firmware, of one ECU or the whole car.

mod view;

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use boot_protocol::NodeId;
use gpui::{AppContext as _, Context, Entity, PathPromptOptions};
use manager_core::car_update::CarUpdate;
use manager_core::firmware::Firmware;
use manager_core::update::Image;

use crate::capitalized;
use crate::connection::{Connection, Live};
use crate::notice::Notice;

/// The page. The update itself belongs to the [`Connection`].
pub(super) struct FirmwareUpdate {
    connection: Entity<Connection>,
    /// The ECUs that the user has ticked or not. The others follow from their
    /// versions. The key is the node, as in `files`.
    choices: HashMap<u8, bool>,
    files: HashMap<u8, ImageFile>,
    /// The user wants to install the older images.
    accepts_older: bool,
    notice: Option<Notice>,
}

/// An image that the user has chosen in place of the one in this program.
struct ImageFile {
    name: String,
    image: Image,
}

impl ImageFile {
    /// Reads the file and checks that the image is for `node`.
    fn read(path: &Path, node: NodeId) -> Result<Self, String> {
        let bytes = fs::read(path).map_err(|error| error.to_string())?;
        let image = Image::new(bytes).map_err(|error| error.to_string())?;
        image.check_node(node).map_err(|error| error.to_string())?;
        Ok(Self {
            name: Self::name(path),
            image,
        })
    }

    fn name(path: &Path) -> String {
        let name = path.file_name().unwrap_or(path.as_os_str());
        name.display().to_string()
    }
}

impl FirmwareUpdate {
    pub fn new(connection: Entity<Connection>) -> Self {
        Self {
            connection,
            choices: HashMap::new(),
            files: HashMap::new(),
            accepts_older: false,
            notice: None,
        }
    }

    /// What the button would do now.
    fn plan(&self, live: &Live, inside: &Firmware) -> CarUpdate {
        let mut plan = CarUpdate::plan(live.scan().found(), inside, None);
        let ecus: Vec<_> = plan
            .ecus()
            .iter()
            .map(|ecu| (ecu.node, ecu.image().is_some()))
            .collect();

        for (node, is_offered) in ecus {
            let is_chosen = self.choices.get(&node.get()).copied().unwrap_or(is_offered);
            let image = match self.files.get(&node.get()) {
                _ if !is_chosen => {
                    plan.leave_out(node);
                    continue;
                }
                Some(file) => &file.image,
                None if is_offered => continue,
                None => match node.ecu().and_then(|ecu| inside.image(ecu)) {
                    Some(image) => image,
                    None => continue,
                },
            };
            plan.install(node, image.clone())
                .expect("each image is checked when it is chosen");
        }
        plan
    }

    fn choose(&mut self, node: NodeId, is_chosen: bool, cx: &mut Context<Self>) {
        self.choices.insert(node.get(), is_chosen);
        self.accepts_older = false;
        cx.notify();
    }

    /// Goes back to the image in this program.
    fn forget_file(&mut self, node: NodeId, cx: &mut Context<Self>) {
        self.files.remove(&node.get());
        self.choices.remove(&node.get());
        self.accepts_older = false;
        cx.notify();
    }

    fn choose_file(&mut self, node: NodeId, cx: &mut Context<Self>) {
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Open firmware".into()),
        });

        cx.spawn(async move |this, cx| {
            let chosen = match chosen.await {
                Ok(Ok(Some(paths))) => paths.into_iter().next(),
                Ok(Err(error)) => {
                    let _ = this.update(cx, |this, cx| {
                        this.notice = Some(Notice::failure(
                            "The file dialog could not be opened",
                            capitalized(format!("{error:#}")),
                        ));
                        cx.notify();
                    });
                    return;
                }
                // The user has changed their mind, or the dialog went away.
                Ok(Ok(None)) | Err(_) => None,
            };
            let Some(path) = chosen else {
                return;
            };
            let name = ImageFile::name(&path);
            let file = cx
                .background_spawn(async move { ImageFile::read(&path, node) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.notice = None;
                match file {
                    Ok(file) => {
                        this.files.insert(node.get(), file);
                        this.choose(node, true, cx);
                    }
                    Err(error) => {
                        this.notice = Some(Notice::failure(
                            format!("{name} cannot be used"),
                            capitalized(format!("{error}.")),
                        ));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn start(&mut self, cx: &mut Context<Self>) {
        self.notice = None;
        let connection = self.connection.read(cx);
        let Some(live) = connection.live() else {
            return;
        };
        let plan = self.plan(live, &connection.settings().firmware);
        if plan.ecus().iter().any(|ecu| ecu.is_downgrade()) && !self.accepts_older {
            return;
        }
        self.connection
            .update(cx, |connection, cx| connection.start_update(plan, cx));
        cx.notify();
    }

    fn close(&mut self, cx: &mut Context<Self>) {
        self.choices.clear();
        self.files.clear();
        self.accepts_older = false;
        self.connection.update(cx, Connection::close_update);
        cx.notify();
    }

    /// The directory for the parameters, as the user would write it.
    fn directory(path: &Path) -> String {
        std::env::home_dir()
            .and_then(|home| Some(PathBuf::from("~").join(path.strip_prefix(home).ok()?)))
            .unwrap_or_else(|| path.to_path_buf())
            .display()
            .to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection::UpdateSettings;
    use crate::pages::PAGES;
    use crate::test_window::TestWindow;
    use boot_protocol::image;
    use boot_protocol::{EcuType, MAX_BLOCK_LEN, SemVer};
    use gpui::TestAppContext;
    use manager_core::simulation::{Node, SimulatedBus, Simulation};
    use manager_core::update::Timeouts;
    use std::time::{Duration, Instant};

    const OLD: SemVer = SemVer {
        major: 0,
        minor: 1,
        patch: 0,
    };
    const NEW: SemVer = SemVer { patch: 1, ..OLD };
    const NEWEST: SemVer = SemVer { patch: 2, ..OLD };

    /// In the order of the update.
    const ORDER: [NodeId; 5] = [
        NodeId::VCM_SUPERVISOR,
        NodeId::VCM,
        NodeId::FRONT_BMS,
        NodeId::REAR_BMS,
        NodeId::DISPLAY,
    ];

    const DONE: &str = "The update is done";
    const STOPPED: &str = "The update stopped at the front BMS";

    /// Of several blocks, so that an update can stop between two.
    fn bytes(ecu: EcuType, version: SemVer) -> Vec<u8> {
        let mut bytes = Node::image(Some(ecu), version);
        bytes.resize(3 * MAX_BLOCK_LEN, 0);
        image::seal(&mut bytes).unwrap();
        bytes
    }

    fn inside() -> Firmware {
        let images = [
            EcuType::VcmMain,
            EcuType::VcmSupervisor,
            EcuType::Bms,
            EcuType::Display,
        ]
        .map(|ecu| Image::new(bytes(ecu, NEW)).unwrap());
        Firmware::new(NEW, images)
    }

    /// A directory that ends with the test.
    struct Directory(PathBuf);

    impl Directory {
        fn new(name: &str) -> Self {
            let name = format!("aphid-manager-{name}-{}", std::process::id());
            Self(std::env::temp_dir().join(name))
        }

        fn files(&self) -> usize {
            fs::read_dir(&self.0).map_or(0, Iterator::count)
        }

        fn image(&self, name: &str, ecu: EcuType, version: SemVer) -> PathBuf {
            fs::create_dir_all(&self.0).unwrap();
            let path = self.0.join(name);
            fs::write(&path, bytes(ecu, version)).unwrap();
            path
        }
    }

    impl Drop for Directory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// The window with the page, and a car of version [`OLD`].
    fn open<'a>(
        cx: &'a mut TestAppContext,
        firmware: Firmware,
        directory: &Directory,
        change: impl FnOnce(&mut SimulatedBus),
    ) -> TestWindow<'a> {
        let mut bus = SimulatedBus::car(OLD);
        change(&mut bus);
        let settings = UpdateSettings {
            firmware,
            directory: directory.0.join("parameters"),
            timeouts: Timeouts {
                catch: Duration::from_millis(1500),
                no_answer: Duration::from_millis(300),
                ..Timeouts::default()
            },
        };
        let mut test = TestWindow::with_car(cx, PAGES, Simulation::new(bus), settings);
        test.connect();
        test.show("Firmware");
        test
    }

    impl TestWindow<'_> {
        fn show(&mut self, name: &str) {
            let page = PAGES.iter().position(|page| page.name == name).unwrap();
            self.click(("page", page));
        }

        fn versions(&self) -> [Option<SemVer>; 5] {
            self.simulation
                .with_bus(|bus| ORDER.map(|node| bus.node(node).unwrap().running()))
        }

        fn contains(&mut self, text: &str) -> bool {
            self.texts().iter().any(|shown| shown.contains(text))
        }

        fn wait_until(&mut self, text: &str) {
            let end = Instant::now() + Duration::from_secs(20);
            while !self.contains(text) {
                assert!(Instant::now() < end, "no {text:?} in {:?}", self.texts());
                self.step();
            }
        }

        fn choose_file(&mut self, node: NodeId, path: PathBuf) {
            self.click(("file", usize::from(node.get())));
            self.cx.simulate_path_prompt_response(|_| Some(vec![path]));
            self.run_for(Duration::from_millis(50));
        }
    }

    #[gpui::test]
    fn updates_the_whole_car(cx: &mut TestAppContext) {
        let directory = Directory::new("car");
        let mut test = open(cx, inside(), &directory, |_| {});
        assert!(test.shows("Update 5 ECUs"));
        assert!(test.shows("Press the emergency stop"));
        assert!(test.shows("Saved to a file first"));
        let sent = test.simulation.with_bus(|bus| bus.sent());
        test.run_for(Duration::from_millis(100));
        assert_eq!(test.simulation.with_bus(|bus| bus.sent()), sent);

        test.click("start");
        test.wait_until(DONE);

        assert_eq!(test.versions(), [Some(NEW); 5]);
        assert!(test.shows("0.1.0 to 0.1.1"));
        assert!(test.contains("It runs and tells the new version."));
        assert!(test.shows("Turn the key off and release the emergency stop"));
        assert_eq!(
            fs::read_dir(directory.0.join("parameters"))
                .unwrap()
                .count(),
            1
        );

        test.click("close");
        test.wait_for_scan();
        assert!(test.shows("Every ECU is up to date"));
        let before = test.simulation.with_bus(|bus| bus.sent());
        test.click("start");
        test.run_for(Duration::from_millis(50));
        assert_eq!(test.simulation.with_bus(|bus| bus.sent()), before);
    }

    #[gpui::test]
    fn updates_only_what_is_ticked(cx: &mut TestAppContext) {
        let directory = Directory::new("ticked");
        let mut test = open(cx, inside(), &directory, |_| {});

        for node in [0_usize, 1, 2, 3] {
            test.click(("choose", node));
        }
        assert!(test.shows("Update the VCM supervisor"));
        test.click("start");
        test.wait_until(DONE);

        let [supervisor, others @ ..] = test.versions();
        assert_eq!(supervisor, Some(NEW));
        assert_eq!(others, [Some(OLD); 4]);
        assert_eq!(directory.files(), 0, "it has no parameters");
    }

    #[gpui::test]
    fn without_firmware_inside_it_takes_a_file(cx: &mut TestAppContext) {
        let directory = Directory::new("file");
        let bms = directory.image("bms.bin", EcuType::Bms, NEW);
        let mut test = open(cx, Firmware::new(NEW, []), &directory, |_| {});
        assert!(test.contains("This manager has no firmware inside."));
        assert!(test.shows("No ECU is chosen"));

        test.choose_file(NodeId::DISPLAY, bms.clone());
        assert!(test.shows("bms.bin cannot be used"));
        assert!(test.contains("The image is for ECU type BMS"));
        assert!(test.shows("No ECU is chosen"));

        test.choose_file(NodeId::REAR_BMS, bms);
        assert!(test.shows("Update the rear BMS"));
        assert!(test.shows("From bms.bin"));
        assert!(!test.shows("bms.bin cannot be used"));
        test.click("start");
        test.wait_until(DONE);

        let old = Some(OLD);
        assert_eq!(test.versions(), [old, old, old, Some(NEW), old]);
    }

    #[gpui::test]
    fn goes_on_after_an_interruption(cx: &mut TestAppContext) {
        let directory = Directory::new("interrupted");
        let mut test = open(cx, inside(), &directory, |bus| {
            let front = bus.node_mut(NodeId::FRONT_BMS).unwrap();
            front.lose_power_after_blocks(1);
        });

        test.click("start");
        test.wait_until(STOPPED);
        assert!(test.shows(
            "Updated: the VCM supervisor and the VCM. Not updated: the front BMS, the rear BMS \
             and the display."
        ));
        assert!(test.shows("3 ECUs are left."));
        assert!(test.shows("Press Continue with the key still off"));
        // Also on the other pages.
        test.show("ECUs");
        assert!(test.shows("Stopped at the front BMS"));
        test.show("Firmware");

        test.simulation
            .with_bus(|bus| bus.node_mut(NodeId::FRONT_BMS).unwrap().power_on());
        test.wait_for_scan();
        test.click("continue");
        test.wait_until(DONE);

        assert_eq!(test.versions(), [Some(NEW); 5]);
        assert!(!test.shows("Stopped at the front BMS"));
    }

    #[gpui::test]
    fn says_how_to_rescue_an_ecu_that_refuses_to_reset(cx: &mut TestAppContext) {
        let directory = Directory::new("refuses");
        let mut test = open(cx, inside(), &directory, |bus| {
            bus.node_mut(NodeId::FRONT_BMS).unwrap().refuse_reset();
        });

        test.click("start");
        test.wait_until("No answer yet. If the ECU ignores the request");
        test.wait_until(STOPPED);
        assert!(test.contains("ready mode, with the contactors open"));
        assert_eq!(test.versions()[2..], [Some(OLD); 3]);

        // The key is off, and the ECU sleeps. Nothing but the update may wake it.
        test.wait_for_scan();
        test.simulation
            .with_bus(|bus| bus.node_mut(NodeId::FRONT_BMS).unwrap().sleep());
        test.click("continue");
        test.wait_until(DONE);
        assert_eq!(test.versions(), [Some(NEW); 5]);
    }

    #[gpui::test]
    fn an_older_image_needs_its_own_confirmation(cx: &mut TestAppContext) {
        let directory = Directory::new("older");
        let mut test = open(cx, inside(), &directory, |bus| {
            bus.insert(Node::new(NodeId::REAR_BMS, NEWEST));
        });
        assert!(test.shows("Update 4 ECUs"), "a newer ECU is not offered");
        for node in [0_usize, 1, 3, 4] {
            test.click(("choose", node));
        }
        assert!(test.shows("No ECU is chosen"));

        test.click(("choose", 2_usize));
        assert!(test.shows("Confirm the older version to continue."));
        test.click("start");
        test.run_for(Duration::from_millis(50));
        assert!(test.shows("Update the rear BMS"), "it has not started");

        test.click("older");
        test.click("start");
        test.wait_until(DONE);
        assert_eq!(test.versions()[3], Some(NEW));
    }

    #[gpui::test]
    fn nothing_else_is_sent_while_an_update_runs(cx: &mut TestAppContext) {
        let directory = Directory::new("alone");
        let mut test = open(cx, inside(), &directory, |bus| {
            // It tries for a while, which gives the test some time.
            bus.node_mut(NodeId::FRONT_BMS).unwrap().refuse_reset();
        });
        test.show("Parameters");
        test.wait_for("Maximum torque forward");
        test.run_for(Duration::from_millis(100));
        test.show("Firmware");
        test.click("start");
        test.wait_until("No answer yet.");

        test.show("Parameters");
        assert!(test.shows("Front BMS, 3 of 5"), "{:?}", test.texts());
        test.click("read");
        assert!(test.contains("The bus is busy: Updating the ECUs"));
        let frames =
            |connection: &Connection, _: &gpui::App| connection.live().unwrap().monitor().frames();
        let before = test.connection.read_with(test.cx, frames);
        test.run_for(Duration::from_millis(200));
        assert!(test.connection.read_with(test.cx, frames) > before);
        test.click("disconnect");
        assert!(test.has("dialog"), "it asks first");
        test.click("cancel");

        // The page reads again by itself when the update has ended.
        test.wait_until("Stopped at the front BMS");
        test.wait_for_scan();
        test.run_for(Duration::from_millis(300));
        assert!(!test.contains("The bus is busy"));
    }

    #[gpui::test]
    fn an_ecu_in_its_bootloader_keeps_its_parameters(cx: &mut TestAppContext) {
        let directory = Directory::new("bootloader");
        let mut test = open(cx, inside(), &directory, |bus| {
            bus.insert(Node::blank(NodeId::VCM));
            bus.node_mut(NodeId::VCM).unwrap().power_on();
        });

        assert!(test.shows("The parameters of the VCM cannot be read now"));
        test.click("start");
        test.wait_until(DONE);

        assert_eq!(test.versions(), [Some(NEW); 5]);
        assert_eq!(directory.files(), 0);
    }
}
