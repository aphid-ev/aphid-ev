//! Runs the program against the simulated car. No test may leave out
//! `--simulate`, because the program would then open a real interface. Only
//! `bus --replay` reads a log in place of both.

use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

use boot_protocol::image::{self, HEADER_OFFSET, MIN_IMAGE_LEN};
use boot_protocol::{EcuType, ImageHeader, SemVer};
use manager_core::firmware::Firmware;
use serde_json::{Value, json};

/// A sealed image of version 2.1.0. Each test has a file of its own.
fn image(name: &str, ecu: Option<EcuType>) -> PathBuf {
    let version = SemVer {
        major: 2,
        minor: 1,
        patch: 0,
    };
    let mut bytes = vec![0; 4000];
    bytes[HEADER_OFFSET..MIN_IMAGE_LEN]
        .copy_from_slice(&ImageHeader::unsealed(version, ecu).to_bytes());
    image::seal(&mut bytes).unwrap();

    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}.bin"));
    std::fs::write(&path, bytes).unwrap();
    path
}

/// Runs the program without a terminal.
fn run(arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_manager-cli"))
        .arg("--simulate")
        .args(arguments)
        .stdin(Stdio::null())
        .output()
        .unwrap()
}

fn stdout(output: &Output) -> &str {
    std::str::from_utf8(&output.stdout).unwrap()
}

fn stderr(output: &Output) -> &str {
    std::str::from_utf8(&output.stderr).unwrap()
}

/// The one document on stdout.
fn document(output: &Output) -> Value {
    serde_json::from_str(stdout(output)).unwrap_or_else(|error| panic!("{error}: {output:?}"))
}

/// Checks the exit code and the document of a failure, and returns its message.
fn failure(output: &Output, code: i32, kind: &str) -> String {
    assert_eq!(output.status.code(), Some(code), "{output:?}");
    let document = document(output);
    assert_eq!(document["simulated"], true);
    assert_eq!(document["error"]["kind"], kind);
    assert!(document.get("result").is_none());
    document["error"]["message"].as_str().unwrap().into()
}

#[test]
fn a_confirmed_update_gives_one_document() {
    let image = image("confirmed", Some(EcuType::Display));
    let output = run(&[
        "flash",
        "--json",
        "--yes",
        "-n",
        "3",
        image.to_str().unwrap(),
    ]);

    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(
        document(&output),
        json!({
            "simulated": true,
            "result": {
                "node": 3,
                "name": "Display",
                "version": "2.1.0",
                "previous_version": manager_core::VERSION.to_string(),
                "bytes": 4000,
            },
        })
    );
    assert!(stderr(&output).contains("Programmed 4000 of 4000 bytes."));
}

#[test]
fn the_text_says_that_the_car_is_simulated() {
    let image = image("text", Some(EcuType::Display));
    let output = run(&["flash", "--yes", "-n", "3", image.to_str().unwrap()]);

    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(
        stdout(&output),
        format!(
            "Simulated car: node 3 (Display) has started version 2.1.0, and had {} before\n",
            manager_core::VERSION
        )
    );
    assert!(stderr(&output).contains("of the simulated car"));
}

#[test]
fn without_a_terminal_nothing_changes_unless_it_is_confirmed() {
    let image = image("unconfirmed", Some(EcuType::Display));
    let arguments = ["flash", "-n", "3", image.to_str().unwrap()];

    let output = run(&[&arguments[..], &["--json"]].concat());
    assert!(failure(&output, 4, "not_confirmed").contains("--yes"));
    // It says what it would have changed, and has not begun.
    assert!(stderr(&output).contains("version 2.1.0"));
    assert!(!stderr(&output).contains("Asking the node"));

    let output = run(&arguments);
    assert_eq!(output.status.code(), Some(4));
    assert_eq!(stdout(&output), "");
}

#[test]
fn a_node_that_never_answers_is_not_connected() {
    let image = image("absent", None);
    let output = run(&[
        "flash",
        "--json",
        "--yes",
        "--wait",
        "1",
        "-n",
        "9",
        image.to_str().unwrap(),
    ]);

    assert!(failure(&output, 3, "not_connected").contains("node 9 did not answer"));
}

/// Both are found before the question, so they do not need a confirmation.
#[test]
fn an_image_that_does_not_fit_fails() {
    let image = image("other", Some(EcuType::Bms));
    let output = run(&["flash", "--json", "-n", "3", image.to_str().unwrap()]);
    assert!(failure(&output, 1, "failed").contains("the image is for ECU type"));

    let output = run(&["flash", "--json", "-n", "3", "missing.bin"]);
    assert!(failure(&output, 1, "failed").contains("missing.bin"));
}

#[test]
fn wrong_arguments_give_a_document_too() {
    let output = run(&["flash", "--json", "-n", "15", "image.bin"]);
    assert!(failure(&output, 2, "wrong_arguments").contains("0 to 14"));

    let output = run(&["flash", "--json"]);
    assert!(failure(&output, 2, "wrong_arguments").contains("--node"));

    let output = run(&["flash"]);
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(stdout(&output), "");
}

#[test]
fn a_scan_shows_every_ecu() {
    let output = run(&["scan", "--json"]);

    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let document = document(&output);
    let ecus = document["result"]["ecus"].as_array().unwrap();
    assert_eq!(ecus.len(), 5);
    assert!(ecus.iter().all(|ecu| ecu["state"] == "running"));
    let version = manager_core::VERSION.to_string();
    assert_eq!(document["result"]["manager_version"], version);
    assert_eq!(document["result"]["fit_together"], true);
    assert!(ecus.iter().all(|ecu| ecu["compatibility"] == "same"));
    assert_eq!(ecus[3]["version"], version);
    assert_eq!(ecus[0]["protocol_version"], 1);
    // The main MCU answers for it, and only with the version.
    assert_eq!(ecus[4]["version"], version);
    assert_eq!(ecus[4]["protocol_version"], Value::Null);
}

#[test]
fn lists_and_reads_parameters() {
    let list = document(&run(&["parameters", "list", "--json", "-n", "0"]));
    assert_eq!(list["result"]["same_table"], true);
    let parameters = list["result"]["parameters"].as_array().unwrap();
    assert!(
        parameters
            .iter()
            .all(|parameter| parameter["value"] == parameter["default"])
    );

    let read = document(&run(&["parameters", "read", "--json", "-n", "0", "8"]));
    assert_eq!(read["result"]["id"], 8);
    assert!(parameters.contains(&read["result"]));
}

#[test]
fn a_write_needs_a_confirmation_and_shows_the_new_value() {
    let write = ["parameters", "write", "--json", "-n", "0", "8", "1000"];

    let output = run(&write);
    assert!(failure(&output, 4, "not_confirmed").contains("--yes"));
    assert!(stderr(&output).contains("to 1000 mNm"));

    let output = run(&[&write[..], &["--yes"]].concat());
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert_eq!(document(&output)["result"]["value"], 1000);

    let output = run(&["parameters", "save", "--json", "-n", "0"]);
    failure(&output, 4, "not_confirmed");
    let output = run(&["parameters", "save", "--json", "--yes", "-n", "0"]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
}

#[test]
fn a_measurement_needs_a_confirmation_and_shows_the_value() {
    for (id, name, value) in [
        ("1", "pedal rest position", 1400),
        ("2", "pedal full position", 8300),
    ] {
        let measure = ["parameters", "measure", "--json", "-n", "0", id];

        let output = run(&measure);
        failure(&output, 4, "not_confirmed");
        assert!(stderr(&output).contains(name));
        assert!(stderr(&output).contains("hold it there"));

        let output = run(&[&measure[..], &["--yes"]].concat());
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        assert_eq!(document(&output)["result"]["value"], value);
    }

    for (arguments, message) in [
        (["-n", "0", "8"], "`parameters write` changes it"),
        (["-n", "0", "999"], "has no parameter 999"),
        (["-n", "1", "1"], "has no parameters"),
    ] {
        let output = run(&[&["parameters", "measure", "--json"][..], &arguments].concat());
        assert!(failure(&output, 2, "wrong_arguments").contains(message));
        assert_eq!(stderr(&output), "");
    }
}

#[test]
fn the_defaults_need_a_confirmation_and_are_not_saved() {
    let defaults = ["parameters", "defaults", "-n", "0"];

    let output = run(&[&defaults[..], &["--json"]].concat());
    failure(&output, 4, "not_confirmed");
    assert!(stderr(&output).contains("The defaults are not saved"));
    assert!(stderr(&output).contains("Measure again afterwards: 2 \"pedal full position\""));

    let output = run(&[&defaults[..], &["--json", "--yes"]].concat());
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let again = &document(&output)["result"]["measure_again"];
    let ids = again.as_array().unwrap().iter().map(|row| &row["id"]);
    assert_eq!(ids.collect::<Vec<_>>(), [1, 2]);

    let output = run(&[&defaults[..], &["--yes"]].concat());
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(text.contains("`parameters save` keeps them"), "{text}");

    let bms = run(&["parameters", "defaults", "--json", "-n", "1"]);
    failure(&bms, 2, "wrong_arguments");
}

#[test]
fn a_refusal_is_told_in_words() {
    let write = ["parameters", "write", "--json", "--yes", "-n", "0"];

    let output = run(&[&write[..], &["8", "-1"]].concat());
    assert!(failure(&output, 1, "failed").contains("outside the limits"));
    let output = run(&[&write[..], &["1", "1000"]].concat());
    assert!(failure(&output, 1, "failed").contains("only be measured"));
}

#[test]
fn a_wrong_parameter_or_value_is_found_before_the_question() {
    for (arguments, message) in [
        (["-n", "3", "1", "1"], "has no parameters"),
        (["-n", "0", "999", "1"], "has no parameter 999"),
        (["-n", "0", "8", "much"], "whole number"),
        (["-n", "0", "3", "-1"], "whole number"),
    ] {
        let output = run(&[&["parameters", "write", "--json"][..], &arguments].concat());
        assert!(failure(&output, 2, "wrong_arguments").contains(message));
        assert_eq!(stderr(&output), "");
    }
}

/// Where the tests write a file. It does not exist yet.
fn new_file(name: &str) -> PathBuf {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_file(&path);
    path
}

/// A file with the parameters of the simulated VCM, changed by `change`.
fn backup(name: &str, change: impl FnOnce(String) -> String) -> PathBuf {
    let path = new_file(name);
    let output = run(&["parameters", "backup", "-n", "0", path.to_str().unwrap()]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let text = std::fs::read_to_string(&path).unwrap();
    std::fs::write(&path, change(text)).unwrap();
    path
}

/// The entry of a parameter with another value.
fn with_value(text: &str, id: u16, value: i64) -> String {
    let start = text.find(&format!("id = {id}\n")).unwrap();
    let line = start + text[start..].find("value = ").unwrap();
    let end = line + text[line..].find('\n').unwrap();
    format!("{}value = {value}{}", &text[..line], &text[end..])
}

fn restore(file: &std::path::Path, more: &[&str]) -> Output {
    let restore = ["parameters", "restore", "--json", "-n", "0"];
    run(&[&restore[..], more, &[file.to_str().unwrap()]].concat())
}

#[test]
fn a_backup_has_every_parameter_and_replaces_no_file() {
    let path = new_file("backup.toml");
    let arguments = [
        "parameters",
        "backup",
        "--json",
        "-n",
        "0",
        path.to_str().unwrap(),
    ];

    let result = document(&run(&arguments));
    assert_eq!(result["result"]["parameters"], 26);
    assert_eq!(result["result"]["missing"], serde_json::json!([]));
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("name = \"odometer\""));

    assert!(failure(&run(&arguments), 1, "failed").contains("exists already"));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), text);

    let bms = ["parameters", "backup", "--json", "-n", "1", "x.toml"];
    failure(&run(&bms), 2, "wrong_arguments");
}

#[test]
fn a_restore_shows_the_changes_and_asks() {
    let path = backup("restore.toml", |text| {
        with_value(&with_value(&with_value(&text, 1, 1234), 8, 1000), 26, 5000)
    });

    let output = restore(&path, &[]);
    failure(&output, 4, "not_confirmed");
    let shown = stderr(&output);
    assert!(shown.contains("8 \"maximum torque forward\""), "{shown}");
    assert!(shown.contains("to 1000 mNm"), "{shown}");
    assert!(shown.contains("measure it again"), "{shown}");

    let result = document(&restore(&path, &["--yes"]));
    let result = &result["result"];
    assert_eq!(result["saved"], false);
    assert_eq!(result["written"].as_array().unwrap().len(), 1);
    assert_eq!(result["written"][0]["value"], 1000);
    assert_eq!(result["not_written"].as_array().unwrap().len(), 2);

    let result = document(&restore(&path, &["--yes", "--save", "--live", "26"]));
    let result = &result["result"];
    assert_eq!(result["saved"], true);
    assert_eq!(result["written"][1]["value"], 5000);
    assert_eq!(result["not_written"].as_array().unwrap().len(), 1);

    let output = restore(&path, &["--yes", "--live", "8"]);
    assert!(failure(&output, 2, "wrong_arguments").contains("no live parameter 8"));
}

#[test]
fn a_restore_without_a_difference_needs_no_confirmation() {
    let path = backup("same.toml", |text| text);

    let result = document(&restore(&path, &["--save"]));

    assert_eq!(result["result"]["written"], serde_json::json!([]));
    assert_eq!(result["result"]["saved"], false);
}

#[test]
fn a_refused_value_is_told_and_nothing_is_saved() {
    let path = backup("refused.toml", |text| {
        with_value(&with_value(&text, 8, 2_000_000_000), 15, 1)
    });

    let message = failure(&restore(&path, &["--yes", "--save"]), 1, "failed");

    assert!(message.contains("of 2 values were refused"), "{message}");
    assert!(message.contains("outside the limits"), "{message}");
    assert!(message.contains("nothing was saved"), "{message}");
}

#[test]
fn a_file_that_does_not_belong_to_the_ecu_is_refused() {
    let bms = backup("bms.toml", |text| text.replace("node = 0", "node = 1"));
    let message = failure(&restore(&bms, &["--yes"]), 1, "failed");
    assert!(message.contains("it is from the BMS"), "{message}");
}

/// Only a program from `just manager package` has firmware inside.
#[test]
fn without_firmware_inside_there_is_nothing_to_install() {
    if !Firmware::embedded().images().is_empty() {
        return;
    }
    let output = run(&["update", "--json", "--yes"]);
    assert!(failure(&output, 1, "failed").contains("no firmware inside"));

    let output = run(&["flash", "--json", "--yes", "-n", "1"]);
    assert!(failure(&output, 1, "failed").contains("Give an image file"));
}

/// Reads a log with `bus --replay`.
fn replay(log: &std::path::Path, more: &[&str]) -> Value {
    let output = Command::new(env!("CARGO_BIN_EXE_manager-cli"))
        .args(["--json", "bus", "--replay", log.to_str().unwrap()])
        .args(more)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    document(&output)
}

fn message<'a>(document: &'a Value, id: &str) -> &'a Value {
    let messages = document["result"]["messages"].as_array().unwrap();
    messages
        .iter()
        .find(|message| message["id"] == id)
        .unwrap_or_else(|| panic!("{id}: {document}"))
}

#[test]
fn the_bus_is_listed_and_recorded_and_the_recording_is_read_back() {
    let file = new_file("bus.log");
    let path = file.to_str().unwrap();
    let output = run(&["--json", "bus", "--seconds", "0.5", "--record", path]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let heard = document(&output);
    assert_eq!(heard["simulated"], true);
    assert_eq!(heard["result"]["status"], "active");

    let status = message(&heard, "111");
    assert_eq!(status["name"], "BMS status");
    assert_eq!(status["sender"], "front BMS");
    assert_eq!(status["stopped"], false);
    assert_eq!(status["problem"], Value::Null);
    let fields = status["fields"].as_array().unwrap();
    let charge = json!({
        "name": "State of charge",
        "description": "How full the pack is.",
        "value": "80.0",
        "unit": "%"
    });
    assert!(fields.contains(&charge), "{fields:?}");

    let read = replay(&file, &[]);
    assert_eq!(read["simulated"], false);
    assert_eq!(read["result"]["log"], path);
    assert_eq!(read["result"]["frames"], heard["result"]["frames"]);
    for key in ["frames", "data", "fields"] {
        assert_eq!(message(&read, "111")[key], status[key], "{key}");
    }

    // The file is there now.
    let again = run(&["--json", "bus", "--seconds", "0.1", "--record", path]);
    let message = failure(&again, 1, "failed");
    assert!(message.contains(path), "{message}");
}

/// The times are those of the log, and it is read at once.
#[test]
fn a_log_shows_what_has_stopped_and_what_is_wrong() {
    let file = new_file("faulty.log");
    // The contactor command has a wrong checksum the second time.
    let log = "(0000000100.000000) can0 100#00000000000003B9\n\
               (0000000100.010000) can0 100#00000000000003BA\n\
               (0000000100.020000) can0 00000123#0102\n\
               (0000000103.000000) can0 123#FF\n";
    std::fs::write(&file, log).unwrap();

    let read = replay(&file, &[]);
    let command = message(&read, "100");
    assert_eq!(command["stopped"], true);
    assert_eq!(command["age_ms"], 2_990);
    assert_eq!(command["wrong_checksums"], 1);
    assert_eq!(command["problem"], "checksum");
    assert_eq!(command["fields"], json!([]));
    assert_eq!(message(&read, "123")["name"], "Unknown");
    assert_eq!(message(&read, "123")["data"], "FF");
    assert_eq!(message(&read, "00000123")["data"], "01 02");

    let begin = replay(&file, &["--seconds", "0.005"]);
    assert_eq!(begin["result"]["frames"], 1);
    assert_eq!(message(&begin, "100")["problem"], Value::Null);
}

#[test]
fn a_log_does_not_go_with_a_car_or_a_recording() {
    for arguments in [
        &["--json", "bus", "--replay", "a.log"][..],
        &["--json", "bus", "--replay", "a.log", "--record", "b.log"],
        &["--json", "bus", "--seconds", "0"],
        &["--json", "bus", "--seconds", "-1"],
    ] {
        failure(&run(arguments), 2, "wrong_arguments");
    }
}
