//! Runs the program against the simulated car. No test may leave out
//! `--simulate`, because the program would then open a real interface.

use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

use boot_protocol::image::{self, HEADER_OFFSET, MIN_IMAGE_LEN};
use boot_protocol::{EcuType, ImageHeader, SemVer};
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
