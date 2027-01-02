//! What the program prints, and how it ends.
//!
//! Scripts read the JSON, so its structs are in this program. A change in
//! `manager-core` then does not change them by accident.

use std::fmt::Display;
use std::io::{self, BufRead, IsTerminal, Write};
use std::process::ExitCode;

use clap::Args;
use manager_core::bus::BusError;
use manager_core::client::RequestError;
use manager_core::session::{ClaimError, ConnectError};
use manager_core::update::UpdateError;
use serde::Serialize;

/// Where the result of a command goes, and in which form.
pub struct Output {
    json: bool,
    simulated: bool,
}

/// The one JSON document of a run.
#[derive(Serialize)]
struct Document<'a, T> {
    simulated: bool,
    #[serde(flatten)]
    outcome: Outcome<'a, T>,
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum Outcome<'a, T> {
    Result(T),
    Error(&'a Failure),
}

impl Output {
    pub fn new(json: bool, simulated: bool) -> Self {
        Self { json, simulated }
    }

    /// Tells the user what goes on, on stderr.
    pub fn progress(&self, text: impl Display) {
        eprintln!("{text}");
    }

    /// Prints how the command ended, for a person with `Display` and for a
    /// program with `Serialize`.
    pub fn finish<T: Display + Serialize>(&self, result: Result<T, Failure>) -> ExitCode {
        match result {
            Ok(result) if self.json => self.print_json(Outcome::Result(result)),
            Ok(result) if self.simulated => println!("Simulated car: {result}"),
            Ok(result) => println!("{result}"),
            Err(failure) => return self.fail(&failure),
        }
        ExitCode::SUCCESS
    }

    /// Says what will happen, and gets a yes for it. `flag` is the argument that
    /// answers for the user, and `is_given` whether it was there.
    pub fn confirm(&self, is_given: bool, flag: &str, change: impl Display) -> Result<(), Failure> {
        self.progress(change);
        if is_given {
            return Ok(());
        }
        // Somebody has to see the question and be able to answer it.
        if !io::stdin().is_terminal() || !io::stderr().is_terminal() {
            return Err(Failure::new(
                Kind::NotConfirmed,
                format!(
                    "nothing was changed, because there is no terminal to ask on. Pass {flag} to \
                     confirm"
                ),
            ));
        }

        eprint!("Continue? [y/N] ");
        let mut answer = String::new();
        io::stderr()
            .flush()
            .and_then(|()| io::stdin().lock().read_line(&mut answer))
            .map_err(Failure::failed)?;
        match answer.trim().to_lowercase().as_str() {
            "y" | "yes" => Ok(()),
            _ => Err(Failure::new(
                Kind::NotConfirmed,
                "nothing was changed, because the answer was not yes",
            )),
        }
    }

    pub fn fail(&self, failure: &Failure) -> ExitCode {
        if self.json {
            self.print_json(Outcome::<()>::Error(failure));
        } else {
            let simulated = if self.simulated {
                "simulated car: "
            } else {
                ""
            };
            eprintln!("manager-cli: {simulated}{}", failure.message);
        }
        ExitCode::from(failure.kind as u8)
    }

    fn print_json(&self, outcome: Outcome<impl Serialize>) {
        let document = Document {
            simulated: self.simulated,
            outcome,
        };
        let json = serde_json::to_string_pretty(&document).expect("the keys are strings");
        println!("{json}");
    }
}

/// Why a command did not do what it was asked to.
#[derive(Debug, Serialize)]
pub struct Failure {
    kind: Kind,
    message: String,
}

/// The kinds of failure that a script can tell apart. The discriminants are the
/// exit codes.
#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
enum Kind {
    Failed = 1,
    WrongArguments = 2,
    /// No interface, one that is in use, or no answer from the ECU.
    NotConnected = 3,
    /// Nobody said yes, and nothing was changed.
    NotConfirmed = 4,
}

impl Failure {
    fn new(kind: Kind, message: impl Display) -> Self {
        Self {
            kind,
            message: message.to_string(),
        }
    }

    pub fn failed(message: impl Display) -> Self {
        Self::new(Kind::Failed, message)
    }

    pub fn wrong_arguments(message: impl Display) -> Self {
        Self::new(Kind::WrongArguments, message)
    }

    /// Puts the message into a longer one. The kind stays.
    pub fn map_message(self, map: impl FnOnce(String) -> String) -> Self {
        Self {
            kind: self.kind,
            message: map(self.message),
        }
    }

    pub fn not_connected(message: impl Display) -> Self {
        Self::new(Kind::NotConnected, message)
    }
}

impl From<clap::Error> for Failure {
    fn from(error: clap::Error) -> Self {
        let text = error.render().to_string();
        let message = text.split("\n\nUsage:").next().unwrap_or(&text);
        Self::new(
            Kind::WrongArguments,
            message.trim_start_matches("error: ").trim(),
        )
    }
}

impl From<ConnectError> for Failure {
    fn from(error: ConnectError) -> Self {
        Self::new(Kind::NotConnected, error)
    }
}

impl From<ClaimError> for Failure {
    fn from(error: ClaimError) -> Self {
        Self::failed(error)
    }
}

impl From<BusError> for Failure {
    fn from(error: BusError) -> Self {
        Self::failed(error)
    }
}

impl From<RequestError> for Failure {
    fn from(error: RequestError) -> Self {
        let kind = match error {
            RequestError::NoAnswer(_) => Kind::NotConnected,
            _ => Kind::Failed,
        };
        Self::new(kind, error)
    }
}

impl From<UpdateError> for Failure {
    fn from(error: UpdateError) -> Self {
        let kind = match error {
            UpdateError::NotCaught(_) => Kind::NotConnected,
            _ => Kind::Failed,
        };
        Self::new(kind, error)
    }
}

/// The argument of every command that changes an ECU.
#[derive(Args)]
pub struct Confirmation {
    /// Change the ECU without asking. Needed when there is no terminal.
    #[arg(short, long)]
    yes: bool,
}

impl Confirmation {
    pub fn is_given(&self) -> bool {
        self.yes
    }

    /// Says what will change, and gets a yes for it. Call this before anything
    /// is changed.
    pub fn ask(&self, output: &Output, change: impl Display) -> Result<(), Failure> {
        output.confirm(self.yes, "--yes", change)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use boot_protocol::NodeId;

    /// The tests that run the program cannot do this without an interface.
    #[test]
    fn a_missing_or_used_interface_and_a_silent_node_are_no_connection() {
        let failures: [Failure; 3] = [
            ConnectError::NotFound.into(),
            ConnectError::InUse.into(),
            UpdateError::NotCaught(NodeId::DISPLAY.get()).into(),
        ];

        for failure in &failures {
            assert_eq!(failure.kind as u8, 3, "{}", failure.message);
        }
        assert_ne!(failures[0].message, failures[1].message);
    }
}
