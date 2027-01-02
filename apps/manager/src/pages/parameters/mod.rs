//! The parameters of one ECU, made from the table that its firmware is built
//! with.

mod job;
mod question;
mod view;

use std::collections::VecDeque;
use std::fs;
use std::path::PathBuf;

use boot_protocol::NodeId;
use gpui::{
    AnyView, App, AppContext as _, Context, Entity, PathPromptOptions, Subscription, Task, Window,
};
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::button::ButtonVariant;
use gpui_kit::component::input::{InputEvent, InputState};
use jiff::ZonedDateTime;
use manager_core::backup::{Backup, Change, Plan};
use manager_core::scale::Scale;
use manager_core::session::Source;
use manager_core::table::EcuTable;
use parameters::{Access, Info, Parameter, Persistence, Refusal, Value};

use self::job::{FromFile, Job, Next, Outcome, Target};
use self::question::Question;
use crate::capitalized;
use crate::connection::Connection;
use crate::notice::Notice;

/// The page.
pub(super) struct Parameters {
    connection: Entity<Connection>,
    node: NodeId,
    /// `None` for an ECU without parameters, and when nothing can be sent.
    target: Option<Target>,
    rows: Vec<Row>,
    search: Entity<InputState>,
    /// Shows only the values that are not the default.
    only_not_default: bool,
    /// What the ECU said last. `None` until it has been read.
    info: Option<Info>,
    /// What to do next, in this order.
    queue: VecDeque<Job>,
    running: Option<Task<()>>,
    /// [`Live::updates_ended`](crate::connection::Live::updates_ended) at the last
    /// reading.
    updates_ended: usize,
    /// How the last job ended, if the user has to know.
    notice: Option<Notice>,
    _subscriptions: Vec<Subscription>,
}

/// One parameter.
struct Row {
    parameter: &'static Parameter,
    scale: Scale,
    field: Entity<InputState>,
    /// The text of the field while the user has not changed it.
    shown: String,
    /// The value in use, or why there is none. `None` until it has been read.
    value: Option<Result<Value, Refusal>>,
    /// The value that the ECU has stored. `None` when only the ECU knows it.
    saved: Option<Value>,
    /// Why the last entry was not used.
    error: Option<String>,
}

impl Row {
    fn new(parameter: &'static Parameter, field: Entity<InputState>) -> Self {
        Self {
            parameter,
            scale: Scale::of(parameter),
            field,
            shown: String::new(),
            value: None,
            saved: None,
            error: None,
        }
    }

    /// The firmware has it.
    fn exists(&self) -> bool {
        self.value != Some(Err(Refusal::UnknownParameter))
    }

    fn has_field(&self) -> bool {
        self.exists() && self.parameter.access != Access::Measured
    }

    /// The field has a text that the ECU has not got.
    fn is_edited(&self, cx: &App) -> bool {
        self.has_field() && self.field.read(cx).value().trim() != self.shown
    }

    /// The change back to the stored value, when the ECU uses another one.
    fn unsaved(&self) -> Option<Change> {
        let to = self.saved?;
        let from = self.value?.ok()?;
        (from != to).then_some(Change {
            parameter: self.parameter,
            from: Some(from),
            to,
        })
    }

    /// The default, when the ECU uses another value or the field has another one,
    /// sent or not. A value that the ECU changes itself, such as the odometer, has
    /// no default to compare with.
    fn other_default(&self, cx: &App) -> Option<Value> {
        let value = self.value?.ok()?;
        let default = self.parameter.range.default();
        let has_other_entry =
            || self.is_edited(cx) && self.scale.parse(&self.field.read(cx).value()) != Ok(default);
        (self.parameter.persistence == Persistence::Saved
            && (value != default || has_other_entry()))
        .then_some(default)
    }

    /// Whether the default is a good value for this car. A measured value, such as
    /// the calibration of the pedal, is different in each car.
    fn can_restore(&self) -> bool {
        self.parameter.access != Access::Measured
    }

    fn matches(&self, search: &str) -> bool {
        self.parameter.name.to_lowercase().contains(search)
            || self.parameter.id.get().to_string() == search
    }

    /// Shows the value in use again.
    fn reset_field(&mut self, window: &mut Window, cx: &mut App) {
        self.error = None;
        let text = self.shown.clone();
        self.field
            .update(cx, |field, cx| field.set_value(text, window, cx));
    }
}

impl Parameters {
    pub fn open(
        node: NodeId,
        connection: Entity<Connection>,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyView {
        cx.new(|cx| Self::new(node, connection, window, cx)).into()
    }

    fn new(
        node: NodeId,
        connection: Entity<Connection>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let live = connection.read(cx).live().filter(|live| live.can_send());
        let updates_ended = live.map_or(0, |live| live.updates_ended());
        let target = live.and_then(|live| {
            let ecu = node.ecu()?;
            Some(Target {
                node,
                ecu,
                table: EcuTable::of(ecu)?,
                is_simulated: *live.source() == Source::Simulated,
            })
        });
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Find a parameter"));
        let mut subscriptions = vec![
            cx.observe_in(&connection, window, |this, connection, window, cx| {
                let ended = connection
                    .read(cx)
                    .live()
                    .map_or(0, |live| live.updates_ended());
                if ended > this.updates_ended {
                    this.updates_ended = ended;
                    this.start(Job::Read, window, cx);
                }
                this.start_next(window, cx);
            }),
            cx.subscribe(&search, |_, _, _: &InputEvent, cx| cx.notify()),
        ];

        let parameters = target.iter().flat_map(|target| target.table.parameters());
        let rows = parameters
            .enumerate()
            .map(|(index, parameter)| {
                let field = cx.new(|cx| InputState::new(window, cx));
                subscriptions.push(cx.subscribe_in(
                    &field,
                    window,
                    move |this, _, event, window, cx| match event {
                        InputEvent::Change => {
                            this.rows[index].error = None;
                            cx.notify();
                        }
                        InputEvent::PressEnter { .. } => this.confirm(index, window, cx),
                        InputEvent::Focus | InputEvent::Blur => {}
                    },
                ));
                Row::new(parameter, field)
            })
            .collect();

        let mut this = Self {
            connection,
            node,
            target,
            rows,
            search,
            only_not_default: false,
            info: None,
            queue: VecDeque::new(),
            running: None,
            updates_ended,
            notice: None,
            _subscriptions: subscriptions,
        };
        if this.target.is_some() {
            this.start(Job::Read, window, cx);
        }
        this
    }

    /// Such as "VCM" or "front BMS".
    fn ecu(&self) -> &'static str {
        self.node.name().unwrap_or("ECU")
    }

    /// Does `job` after those that wait already.
    fn start(&mut self, job: Job, window: &mut Window, cx: &mut Context<Self>) {
        self.queue.push_back(job);
        self.start_next(window, cx);
    }

    fn start_next(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (None, Some(target)) = (&self.running, self.target) else {
            return;
        };
        // A scan of the car has the bus for a moment. The connection tells when
        // it is done.
        let connection = self.connection.read(cx);
        let Some(live) = connection.live().filter(|live| !live.scan().is_running()) else {
            return;
        };
        let Some(job) = self.queue.pop_front() else {
            return;
        };

        let failure = job.failure();
        self.notice = None;
        match live.session().claim(job.purpose()) {
            Ok(bus) => {
                let job = live.session().spawn(job.run(bus, target));
                self.running = Some(cx.spawn_in(window, async move |this, cx| {
                    let result = match job.await {
                        Ok(result) => result.map_err(|error| error.to_string()),
                        Err(error) => Err(error.to_string()),
                    };
                    // An error means that the page is gone.
                    let _ = this.update_in(cx, |this, window, cx| {
                        this.running = None;
                        match result {
                            Ok(outcome) => this.show(outcome, window, cx),
                            Err(error) => this.fail(failure, error),
                        }
                        this.start_next(window, cx);
                        cx.notify();
                    });
                }));
            }
            Err(error) => {
                // What waits behind it would only fail too.
                self.queue.clear();
                self.notice = Some(Notice::failure(
                    "Nothing was sent",
                    capitalized(format!("{error}. Try again when it is done.")),
                ));
            }
        }
        cx.notify();
    }

    /// After a job that did not get through, so that its effect is not known.
    fn fail(&mut self, title: &'static str, error: String) {
        let mut advice = capitalized(format!("{error}."));
        if self.info.is_some() {
            advice += " The values below may not be those that it uses now. Read them again.";
        }
        self.queue.clear();
        self.notice = Some(Notice::failure(title, advice));
    }

    fn show(&mut self, outcome: Outcome, window: &mut Window, cx: &mut Context<Self>) {
        let Outcome {
            info,
            values,
            written,
            refused,
            next,
        } = outcome;

        for (parameter, value) in values {
            let Some(row) = self.rows.iter_mut().find(|row| row.parameter == parameter) else {
                continue;
            };
            row.value = Some(value);
            if !info.unsaved_changes {
                row.saved = value
                    .ok()
                    .filter(|_| parameter.persistence == Persistence::Saved);
            }
            // An entry that the user has not confirmed yet stays.
            let keeps_entry = row.is_edited(cx) && !written.contains(&parameter.id);
            row.shown = value.map_or_else(|_| String::new(), |value| row.scale.show(value));
            if !keeps_entry {
                row.reset_field(window, cx);
            }
        }
        for (id, reason) in &refused {
            if let Some(row) = self.rows.iter_mut().find(|row| row.parameter.id == *id) {
                row.error = Some(capitalized(format!("refused, {reason}")));
            }
        }
        if refused.len() + written.len() > 1 && !refused.is_empty() {
            self.notice = Some(Notice::warning(
                format!(
                    "{} of {} values were refused",
                    refused.len(),
                    refused.len() + written.len()
                ),
                "The rows say why. The other values are in use.",
            ));
        }

        self.info = Some(info);
        let node = self.node;
        self.connection
            .update(cx, |connection, cx| connection.heard_info(node, info, cx));
        match next {
            Some(Next::WriteFile(path, backup)) => {
                self.write_file(path, backup.to_string(), window, cx);
            }
            Some(Next::Ask(file, plan)) => Question::ask(file, plan, self.node, window, cx),
            None => {}
        }
    }

    /// Sends what is in the field of a row.
    fn confirm(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let row = &mut self.rows[index];
        match row.scale.parse(&row.field.read(cx).value()) {
            Ok(value) if row.value == Some(Ok(value)) => row.reset_field(window, cx),
            Ok(value) => {
                row.error = None;
                let job = Job::Write(row.parameter, value);
                self.start(job, window, cx);
            }
            Err(error) => row.error = Some(capitalized(format!("{error}. Nothing was sent."))),
        }
        cx.notify();
    }

    /// Uses the default of one parameter in place of its value and its entry,
    /// without saving it.
    fn restore(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let row = &mut self.rows[index];
        let Some(default) = row.other_default(cx).filter(|_| row.can_restore()) else {
            return;
        };
        if row.value == Some(Ok(default)) {
            row.reset_field(window, cx);
        } else {
            // A refusal is then about the default, and not about the old entry.
            row.error = None;
            let text = row.scale.show(default);
            row.field
                .update(cx, |field, cx| field.set_value(text, window, cx));
            let job = Job::Write(row.parameter, default);
            self.start(job, window, cx);
        }
        cx.notify();
    }

    /// The stored values of everything that the page can change back.
    fn undo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let changes = self.rows.iter().filter_map(Row::unsaved);
        let plan = Plan {
            changes: changes
                .filter(|change| change.parameter.access != Access::Measured)
                .collect(),
            ..Plan::default()
        };
        self.start(Job::WriteAll(plan), window, cx);
    }

    fn ask_for_defaults(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ecu = self.ecu();
        let mut description = format!(
            "The {ecu} uses the defaults at once, also in place of its calibration. They are not \
             saved until you save them."
        );
        let measured: Vec<_> = self
            .rows
            .iter()
            .filter(|row| row.exists() && row.parameter.access == Access::Measured)
            .map(|row| row.parameter.name)
            .collect();
        if !measured.is_empty() {
            description += &format!(" Measure again afterwards: {}.", measured.join(", "));
        }

        let page = cx.weak_entity();
        window.open_alert_dialog(cx, move |question, _, _| {
            let page = page.clone();
            question
                .confirm()
                .title(format!("Restore the defaults of the {ecu}?"))
                .description(description.clone())
                .ok_text("Restore defaults")
                .ok_variant(ButtonVariant::Danger)
                .on_ok(move |_, window, cx| {
                    let _ = page.update(cx, |page, cx| {
                        page.start(Job::RestoreDefaults, window, cx);
                    });
                    true
                })
        });
    }

    /// Asks for a file name, and writes every parameter to it.
    fn back_up(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = format!(
            "{}-{}.toml",
            self.ecu().to_lowercase().replace(' ', "-"),
            ZonedDateTime::now().date()
        );
        let directory = std::env::home_dir().unwrap_or_default();
        let chosen = cx.prompt_for_new_path(&directory, Some(&name));

        cx.spawn_in(window, async move |this, cx| {
            let chosen = chosen.await;
            let _ = this.update_in(cx, |this, window, cx| match chosen {
                Ok(Ok(Some(path))) => this.start(Job::BackUp(path), window, cx),
                Ok(Err(error)) => this.no_dialog(&error, cx),
                // The user has changed their mind, or the dialog went away.
                Ok(Ok(None)) | Err(_) => {}
            });
        })
        .detach();
    }

    /// The dialog of the system has asked before it gives the name of a file
    /// that exists.
    fn write_file(
        &mut self,
        path: PathBuf,
        text: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let name = path.display().to_string();
        let writing = cx.background_spawn(async move { fs::write(path, text) });

        cx.spawn_in(window, async move |this, cx| {
            let result = writing.await;
            let _ = this.update(cx, |this, cx| {
                this.notice = Some(match result {
                    Ok(()) => Notice::done("The parameters are in the file", name),
                    Err(error) => {
                        Notice::failure("The file could not be written", format!("{name}: {error}"))
                    }
                });
                cx.notify();
            });
        })
        .detach();
    }

    /// Asks for a file, and then whether to write its values.
    fn write_from_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Open parameters".into()),
        });

        cx.spawn_in(window, async move |this, cx| {
            let path = match chosen.await {
                Ok(Ok(Some(paths))) => paths.into_iter().next(),
                Ok(Err(error)) => {
                    let _ = this.update(cx, |this, cx| this.no_dialog(&error, cx));
                    return;
                }
                Ok(Ok(None)) | Err(_) => None,
            };
            let Some(path) = path else {
                return;
            };
            let name = path
                .file_name()
                .unwrap_or(path.as_os_str())
                .display()
                .to_string();
            let text = cx
                .background_spawn(async move { fs::read_to_string(path) })
                .await
                .map_err(|error| error.to_string());
            let _ = this.update_in(cx, |this, window, cx| {
                match text.and_then(|text| this.check_file(name.clone(), &text)) {
                    Ok(file) => this.start(Job::Compare(file), window, cx),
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

    /// Reads a file, if it is for this type of ECU.
    fn check_file(&self, name: String, text: &str) -> Result<FromFile, String> {
        let target = self.target.as_ref().ok_or("the ECU has no parameters")?;
        let backup: Backup = text.parse().map_err(|error| format!("{error}"))?;
        backup
            .check_ecu(target.ecu)
            .and_then(|()| backup.check_car(target.is_simulated))
            .map_err(|error| error.to_string())?;
        Ok(FromFile { name, backup })
    }

    fn no_dialog(&mut self, error: &impl std::fmt::Display, cx: &mut Context<Self>) {
        self.notice = Some(Notice::failure(
            "The file dialog could not be opened",
            capitalized(format!("{error:#}")),
        ));
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pages::{Area, PAGES, Page};
    use crate::test_window::TestWindow;
    use gpui::TestAppContext;
    use gpui_kit::assets::IconName;
    use gpui_kit::test::TestWindowExt as _;
    use manager_core::client::Client;
    use manager_core::simulation::{Node, SimulatedBus};
    use parameters::{Answer, ParameterId};
    use std::time::{Duration, Instant};

    const REST: usize = 1;
    const FULL: usize = 2;
    const TORQUE: usize = 8;
    const START: usize = 9;
    const ODOMETER: usize = 26;

    const ONE_CHANGE: &str = "1 change is not saved";

    /// The page of an ECU without a table. The window has none.
    const WITHOUT_PARAMETERS: &[Page] = &[Page {
        name: "Parameters",
        icon: IconName::Cpu,
        area: Area::Car,
        ecu: Some(NodeId::REAR_BMS),
        open: |connection, window, cx| Parameters::open(NodeId::REAR_BMS, connection, window, cx),
    }];

    /// The window with the page of the VCM.
    fn open(cx: &mut TestAppContext) -> TestWindow<'_> {
        let mut test = TestWindow::connected(cx, PAGES);
        test.open_parameters();
        test
    }

    fn vcm(bus: &mut SimulatedBus) -> &mut Node {
        bus.node_mut(NodeId::VCM).unwrap()
    }

    impl TestWindow<'_> {
        fn open_parameters(&mut self) {
            let page = PAGES
                .iter()
                .position(|page| page.name == "Parameters")
                .unwrap();
            self.click(("page", page));
            self.wait_for("Maximum torque forward");
            self.wait_until_idle();
        }

        /// Waits until nothing uses the bus.
        fn wait_until_idle(&mut self) {
            let end = Instant::now() + Duration::from_secs(20);
            loop {
                self.step();
                let is_idle = self.connection.read_with(self.cx, |connection, _| {
                    let session = connection.live().unwrap().session();
                    session.purpose().is_none()
                });
                if is_idle {
                    break;
                }
                assert!(Instant::now() < end, "the bus stays busy");
            }
            self.run_for(Duration::from_millis(30));
        }

        /// Replaces the text of a field.
        fn enter(&mut self, id: usize, text: &str) {
            // A long list scrolls, so the field is found by its name.
            self.search(&id.to_string());
            self.type_into(("value", id), text);
        }

        fn press(&mut self, key: &str) {
            self.window(|window, cx| window.press(key, cx));
            self.cx.run_until_parked();
        }

        fn write(&mut self, id: usize, text: &str) {
            self.enter(id, text);
            self.press("enter");
            self.wait_until_idle();
        }

        fn field(&mut self, id: usize) -> String {
            self.search(&id.to_string());
            self.window(|window, _| {
                let field = window.find(("value", id));
                field.value().expect("the field has a text").to_string()
            })
        }

        /// What the ECU uses, asked without the page.
        fn in_use(&mut self, id: usize) -> i64 {
            let id = ParameterId::new(u16::try_from(id).unwrap());
            let (answer, answered) = std::sync::mpsc::channel();
            self.connection.read_with(self.cx, |connection, _| {
                let session = connection.live().unwrap().session();
                let mut bus = session.claim("Test").unwrap();
                session.spawn(async move {
                    let table = EcuTable::of(NodeId::VCM.ecu().unwrap()).unwrap();
                    let value = Client::new(&mut bus, NodeId::VCM)
                        .read(table.get(id).unwrap())
                        .await;
                    drop(bus);
                    answer
                        .send(match value.unwrap() {
                            Value::Bool(value) => value.into(),
                            Value::U32(value) => value.into(),
                            Value::I32(value) => value.into(),
                        })
                        .unwrap();
                });
            });
            answered.recv_timeout(Duration::from_secs(10)).unwrap()
        }

        /// Backs the VCM up to a new file, and changes its text.
        fn back_up(&mut self, name: &str, change: impl FnOnce(String) -> String) -> PathBuf {
            let directory = std::env::temp_dir().join("aphid-manager-tests");
            fs::create_dir_all(&directory).unwrap();
            let path = directory.join(format!("{}-{name}", std::process::id()));
            self.click("back-up");
            let chosen = path.clone();
            self.cx.simulate_new_path_selection(|_| Some(chosen));
            self.wait_for("The parameters are in the file");
            fs::write(&path, change(fs::read_to_string(&path).unwrap())).unwrap();
            path
        }

        fn wait_for_question(&mut self) {
            let end = Instant::now() + Duration::from_secs(10);
            while !self.has("ok") {
                assert!(Instant::now() < end, "there is no question");
                self.step();
            }
        }

        fn choose(&mut self, path: PathBuf) {
            self.click("write-from-file");
            self.cx.simulate_path_prompt_response(|_| Some(vec![path]));
        }
    }

    fn with_value(text: &str, id: usize, value: u32) -> String {
        let start = text.find(&format!("id = {id}\n")).unwrap();
        let line = start + text[start..].find("value = ").unwrap();
        let end = line + text[line..].find('\n').unwrap();
        format!("{}value = {value}{}", &text[..line], &text[end..])
    }

    #[gpui::test]
    fn shows_every_parameter_and_finds_one(cx: &mut TestAppContext) {
        let mut test = open(cx);

        for text in [
            "VCM parameters",
            "0 to 200",
            "Default 150",
            "Nm",
            "km/h",
            "Can only be measured, in the safe state",
            "The ECU changes it itself and stores it at once",
        ] {
            assert!(test.shows(text), "{text}");
        }
        for id in [REST, FULL] {
            assert!(!test.has(("value", id)), "it can only be measured");
        }
        assert!(!test.has("save"), "nothing has changed");

        test.search("ODO");
        assert!(test.shows("Odometer"));
        assert!(!test.shows("Maximum torque forward"));
        test.search("nothing like this");
        assert!(test.shows("No parameter has this name"));
    }

    #[gpui::test]
    fn writes_a_rounded_value_and_saves_it(cx: &mut TestAppContext) {
        let mut test = open(cx);

        test.enter(TORQUE, "165,0004");
        assert!(test.shows("Not sent. Enter sends it, Esc takes it back"));
        assert_eq!(test.in_use(TORQUE), 150_000);

        test.click(("send", TORQUE));
        test.wait_for("Not saved, was 150 Nm");
        assert!(test.shows(ONE_CHANGE));
        assert_eq!(test.field(TORQUE), "165");
        assert_eq!(test.in_use(TORQUE), 165_000);

        test.click("save");
        test.wait_until_idle();
        assert!(!test.shows(ONE_CHANGE));
        test.simulation.with_bus(|bus| {
            vcm(bus).switch_off();
            vcm(bus).power_on();
        });
        test.run_for(Duration::from_millis(1200));
        assert_eq!(test.in_use(TORQUE), 165_000);
    }

    #[gpui::test]
    fn undoes_what_is_not_saved(cx: &mut TestAppContext) {
        let mut test = open(cx);
        test.write(TORQUE, "100");
        test.write(START, "80");
        assert!(test.shows("2 changes are not saved"));

        test.click("undo");
        test.wait_until_idle();

        assert!(!test.has("save"));
        assert_eq!(test.field(TORQUE), "150");
        assert_eq!(test.in_use(TORQUE), 150_000);
    }

    #[gpui::test]
    fn does_not_send_a_value_outside_the_limits(cx: &mut TestAppContext) {
        let mut test = open(cx);

        for (text, error) in [
            ("201", "Outside the limits, 0 to 200 Nm. Nothing was sent."),
            ("fast", "This is not a number. Nothing was sent."),
        ] {
            let sent = test.simulation.with_bus(|bus| bus.sent());
            test.enter(TORQUE, text);
            test.press("enter");

            assert!(test.shows(error), "{error}");
            assert_eq!(test.simulation.with_bus(|bus| bus.sent()), sent);
        }

        test.press("escape");
        assert_eq!(test.field(TORQUE), "150");
    }

    #[gpui::test]
    fn shows_a_refusal_beside_the_parameter(cx: &mut TestAppContext) {
        let mut test = open(cx);

        // Above the end of the same range.
        test.write(START, "105");

        assert!(
            test.shows("Refused, the value does not fit together with another parameter"),
            "{:?}",
            test.texts()
        );
        assert_eq!(test.field(START), "105", "the user can correct it");
        assert_eq!(test.in_use(START), 900);
        assert!(!test.has("save"));
    }

    #[gpui::test]
    fn a_lost_answer_is_asked_for_again(cx: &mut TestAppContext) {
        let mut test = open(cx);

        test.simulation.with_bus(|bus| vcm(bus).lose_answers(1));
        test.write(TORQUE, "100");
        assert!(test.shows(ONE_CHANGE));

        // Now every one is lost, also that of the write.
        test.simulation.with_bus(|bus| vcm(bus).lose_answers(1000));
        test.write(TORQUE, "90");
        assert!(test.shows("It is not certain that the value was changed"));

        test.simulation.with_bus(|bus| vcm(bus).lose_answers(0));
        test.click("read");
        test.wait_until_idle();
        assert!(!test.shows("It is not certain that the value was changed"));
        assert!(test.shows(ONE_CHANGE));
    }

    #[gpui::test]
    fn measures_the_pedal(cx: &mut TestAppContext) {
        let mut test = open(cx);

        test.click(("measure", REST));
        test.wait_until_idle();

        assert!(test.shows("Not saved, was 13.6 %"));
        assert!(test.shows("14"));
        assert!(!test.has("undo"), "it cannot be written back");
        assert!(test.has("save"));

        test.click(("measure", FULL));
        test.wait_until_idle();
        assert!(test.shows("Not saved, was 82.8 %"));
        assert!(test.shows("83"));
    }

    #[gpui::test]
    fn restores_one_default_without_saving_it(cx: &mut TestAppContext) {
        let mut test = open(cx);
        assert!(!test.has(("restore", TORQUE)), "it has its default");
        test.write(TORQUE, "100");
        test.click("save");
        test.wait_until_idle();

        // The mark is not about saving.
        assert!(test.has(("restore", TORQUE)));
        test.enter(TORQUE, "120");
        test.click(("restore", TORQUE));
        test.wait_until_idle();

        assert_eq!(test.in_use(TORQUE), 150_000);
        assert_eq!(test.field(TORQUE), "150");
        assert!(!test.has(("restore", TORQUE)));
        assert!(test.shows("Not saved, was 100 Nm"));
        test.click("undo");
        test.wait_until_idle();
        assert_eq!(test.in_use(TORQUE), 100_000);
        assert!(test.has(("restore", TORQUE)));
    }

    #[gpui::test]
    fn the_default_replaces_an_entry_that_is_not_in_use(cx: &mut TestAppContext) {
        let mut test = open(cx);

        // Not sent, outside the limits, and refused by the ECU.
        test.enter(TORQUE, "120");
        assert!(test.has(("restore", TORQUE)));
        test.click(("restore", TORQUE));
        assert_eq!(test.field(TORQUE), "150");
        test.enter(TORQUE, "fast");
        test.press("enter");
        test.click(("restore", TORQUE));
        assert_eq!(test.field(TORQUE), "150");
        test.write(START, "105");
        assert!(test.shows("Refused, the value does not fit together with another parameter"));
        let sent = test.simulation.with_bus(|bus| bus.sent());
        test.click(("restore", START));

        assert_eq!(test.field(START), "90");
        assert!(!test.has(("restore", START)));
        assert!(!test.shows("Refused, the value does not fit together with another parameter"));
        assert!(!test.has("save"));
        // The ECU has used the default all the time.
        assert_eq!(test.simulation.with_bus(|bus| bus.sent()), sent);
    }

    #[gpui::test]
    fn a_calibration_is_marked_but_has_no_button_for_its_default(cx: &mut TestAppContext) {
        let mut test = open(cx);
        assert!(!test.has(("not-default", REST)));

        for id in [REST, FULL] {
            test.click(("measure", id));
            test.wait_until_idle();
        }

        for id in [REST, FULL] {
            test.search(&id.to_string());
            assert!(test.has(("not-default", id)), "{id}");
            assert!(!test.has(("restore", id)), "{id}");
        }
    }

    #[gpui::test]
    fn the_list_can_show_only_what_is_not_the_default(cx: &mut TestAppContext) {
        let mut test = open(cx);
        // The ECU counts it up itself.
        test.write(ODOMETER, "5000");
        test.search(" ");
        test.click("only-not-default");
        assert!(test.shows("Every value is the default"));

        test.click("only-not-default");
        test.write(TORQUE, "100");
        test.search(" ");
        test.click("only-not-default");

        let label = test.window(|window, _| {
            let tick = window.find("only-not-default");
            tick.label().map(ToString::to_string)
        });
        assert_eq!(label.as_deref(), Some("Not the default (1)"));
        assert!(test.has(("value", TORQUE)));
        assert!(!test.has(("value", START)));
        test.search("odometer");
        assert!(test.shows("No parameter with this name has another value than its default"));
    }

    #[gpui::test]
    fn asks_before_it_restores_the_defaults(cx: &mut TestAppContext) {
        let mut test = open(cx);
        test.write(TORQUE, "100");
        test.click("save");
        test.wait_until_idle();

        test.click("defaults");
        // The text of a question cannot be read here.
        test.click("cancel");
        assert_eq!(test.in_use(TORQUE), 100_000);

        test.click("defaults");
        test.click("ok");
        test.wait_until_idle();
        assert!(test.shows("Not saved, was 100 Nm"));
        assert_eq!(test.in_use(TORQUE), 150_000);
    }

    #[gpui::test]
    fn marks_a_parameter_that_the_firmware_does_not_have(cx: &mut TestAppContext) {
        let mut test = TestWindow::connected(cx, PAGES);
        let torque = ParameterId::new(u16::try_from(TORQUE).unwrap());
        test.simulation.with_bus(|bus| {
            vcm(bus).change_answers(move |answer| match answer {
                Answer::Read { id, .. } if id == torque => {
                    Answer::refuse(parameters::Request::Read(id), Refusal::UnknownParameter)
                }
                Answer::Info(info) => Answer::Info(Info {
                    fingerprint: info.fingerprint + 1,
                    ..info
                }),
                answer => answer,
            });
        });

        test.open_parameters();

        assert!(test.shows("This firmware does not have it"));
        assert!(!test.has(("value", TORQUE)));
        assert!(test.shows("The VCM has another table of parameters"));
    }

    #[gpui::test]
    fn writes_a_file_back_after_showing_the_changes(cx: &mut TestAppContext) {
        let mut test = open(cx);
        let path = test.back_up("back.toml", |text| {
            let text = with_value(&text, REST, 1500);
            with_value(&with_value(&text, TORQUE, 120_000), ODOMETER, 5000)
        });

        test.choose(path.clone());
        test.wait_for("150 Nm to 120 Nm");
        assert!(
            test.texts()
                .iter()
                .any(|text| text.contains("measure it again"))
        );
        assert_eq!(test.in_use(TORQUE), 150_000);
        test.click("ok");
        test.wait_until_idle();
        assert_eq!(test.in_use(TORQUE), 120_000);
        assert_eq!(test.in_use(ODOMETER), 0);
        assert!(test.shows(ONE_CHANGE));

        // The odometer is written when the user names it.
        test.choose(path.clone());
        test.wait_for_question();
        test.click(("live", ODOMETER));
        test.click("ok");
        test.wait_until_idle();
        assert_eq!(test.in_use(ODOMETER), 5000);

        test.choose(path.clone());
        test.wait_for_question();
        assert!(!test.has("cancel"), "nothing is left to write");
        test.click("ok");
        fs::remove_file(path).unwrap();
    }

    #[gpui::test]
    fn refuses_a_file_from_another_ecu(cx: &mut TestAppContext) {
        let mut test = open(cx);
        let path = test.back_up("bms.toml", |text| text.replace("node = 0", "node = 1"));

        test.choose(path.clone());

        test.wait_for("It is from the BMS, and these are the parameters of the VCM main.");
        fs::remove_file(path).unwrap();
    }

    #[gpui::test]
    fn an_ecu_without_a_table_has_no_parameters(cx: &mut TestAppContext) {
        let mut test = TestWindow::connected(cx, WITHOUT_PARAMETERS);

        assert!(test.shows("The rear BMS has no parameters"));
        assert!(!test.has("read"));
    }
}
