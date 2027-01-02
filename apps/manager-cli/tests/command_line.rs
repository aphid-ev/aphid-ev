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
                "previous_version": "0.1.0",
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
        "Simulated car: node 3 (Display) has started version 2.1.0, and had 0.1.0 before\n"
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
