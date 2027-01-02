//! The command line of the manager, for the user, scripts and agents.
//!
//! The result goes to stdout, and progress and questions to stderr. `Kind` in
//! `output.rs` has the exit codes.

mod bus;
mod connection;
mod firmware;
mod flash;
mod node;
mod output;
mod parameters;
mod scan;
mod update;

use std::process::ExitCode;

use clap::{Parser, Subcommand};

use bus::Bus;
use connection::Connection;
use firmware::Firmware;
use flash::Flash;
use output::{Failure, Output};
use parameters::Parameters;
use scan::Scan;
use update::Update;

/// Manage the ECUs over CAN through the CAN/USB interface.
///
/// The exit code is 0 for success, 1 for a failure, 2 for wrong arguments, 3
/// when it cannot connect to the car and 4 when a confirmation is missing.
#[derive(Parser)]
#[command(version)]
struct Args {
    /// Print the result as one JSON document, also when the command fails.
    #[arg(long, global = true)]
    json: bool,
    #[command(flatten)]
    connection: Connection,
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    Bus(Bus),
    Firmware(Firmware),
    Flash(Flash),
    Scan(Scan),
    #[command(subcommand)]
    Parameters(Parameters),
    Update(Update),
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let args = match Args::try_parse() {
        Ok(args) => args,
        // The help and the version are no errors.
        Err(error) if !error.use_stderr() => error.exit(),
        Err(error) => {
            let given = |flag: &str| std::env::args_os().any(|argument| argument == flag);
            if !given("--json") {
                error.exit();
            }
            let output = Output::new(true, given("--simulate"));
            return output.fail(&Failure::from(error));
        }
    };

    let output = Output::new(args.json, args.connection.is_simulated());
    match args.command {
        Commands::Bus(bus) => output.finish(bus.run(&args.connection).await),
        Commands::Firmware(firmware) => output.finish(Ok(firmware.run())),
        Commands::Flash(flash) => output.finish(flash.run(&args.connection, &output).await),
        Commands::Scan(scan) => output.finish(scan.run(&args.connection).await),
        Commands::Update(update) => output.finish(update.run(&args.connection, &output).await),
        Commands::Parameters(command) => command.run(&args.connection, &output).await,
    }
}
