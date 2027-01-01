use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use battery_sim::{ChannelError, Errors, Profile, Report, Scenario, Simulation};
use clap::{Parser, ValueEnum};

#[derive(Clone, Copy, ValueEnum)]
enum ProfileArg {
    /// Accelerations, a steady speed and regeneration.
    Drive,
    /// 12 A into the battery, until the highest cell reaches 4.10 V.
    Charge,
    /// The contactors closed without any current.
    Rest,
}

impl From<ProfileArg> for Profile {
    fn from(profile: ProfileArg) -> Self {
        match profile {
            ProfileArg::Drive => Self::Drive,
            ProfileArg::Charge => Self::Charge,
            ProfileArg::Rest => Self::Rest,
        }
    }
}

/// Simulate the battery with both BMS controllers.
///
/// Runs the application of the two controllers on a battery whose true state
/// is known, and writes one line per second to a CSV file. A run repeats
/// exactly with the same arguments.
#[derive(Parser)]
#[command(version)]
struct Args {
    /// What the car does.
    #[arg(value_enum, default_value = "drive")]
    profile: ProfileArg,
    /// How long it does that.
    #[arg(short, long, default_value_t = 60, value_parser = clap::value_parser!(u32).range(1..=10_000))]
    minutes: u32,
    /// The state of charge at the start, in percent.
    #[arg(short, long, default_value_t = 80.0)]
    start: f64,
    /// The temperature of the cells at the start and of the air, in °C.
    #[arg(short, long, default_value_t = 20.0, allow_negative_numbers = true)]
    temperature: f64,
    /// Another seed gives other cells and other noise.
    #[arg(long, default_value_t = 1)]
    seed: u64,
    /// The error of the shunt's gain, in percent.
    #[arg(long, default_value_t = 0.0, allow_negative_numbers = true)]
    current_gain: f64,
    /// The offset of the shunt, in A.
    #[arg(long, default_value_t = 0.0, allow_negative_numbers = true)]
    current_offset: f64,
    /// The noise of the current, in A for each millisecond.
    #[arg(long, default_value_t = 0.0)]
    current_noise: f64,
    /// The offset of every cell voltage, in mV.
    #[arg(long, default_value_t = 0.0, allow_negative_numbers = true)]
    cell_offset: f64,
    /// The noise of the cell voltages, in mV.
    #[arg(long, default_value_t = 0.0)]
    cell_noise: f64,
    /// The part of the messages on Aphid-CAN that is lost, in percent.
    #[arg(long, default_value_t = 0.0)]
    lost_messages: f64,
    /// Where to write the CSV file.
    #[arg(short, long, default_value = "battery-sim.csv")]
    output: PathBuf,
}

impl From<&Args> for Scenario {
    fn from(args: &Args) -> Self {
        Self {
            seed: args.seed,
            profile: args.profile.into(),
            charge: args.start / 100.0,
            temperature: args.temperature,
            errors: Errors {
                currents: [ChannelError {
                    offset: args.current_offset,
                    gain: args.current_gain / 100.0,
                    noise: args.current_noise,
                }; 2],
                cells: ChannelError {
                    offset: args.cell_offset / 1_000.0,
                    noise: args.cell_noise / 1_000.0,
                    ..ChannelError::default()
                },
                lost_messages: args.lost_messages / 100.0,
                ..Errors::default()
            },
            ..Self::default()
        }
    }
}

fn main() -> ExitCode {
    let args = Args::parse();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("battery-sim: {}: {error}", args.output.display());
            ExitCode::FAILURE
        }
    }
}

fn run(args: &Args) -> io::Result<()> {
    let mut file = BufWriter::new(File::create(&args.output)?);
    let mut simulation = Simulation::new(args.into());

    writeln!(file, "{}", Report::header())?;
    simulation.run_with(args.minutes * 60, |report| writeln!(file, "{report}"))?;
    file.flush()?;

    let Report { front, rear, .. } = Report::new(&simulation);
    println!(
        "{}: {} minutes, {:.1} Ah out of the battery",
        args.output.display(),
        args.minutes,
        simulation.delivered() / 3_600.0,
    );
    for (name, pack) in [("Front", front), ("Rear", rear)] {
        println!(
            "{name}: charge {:.1} to {:.1} %, cells {:.3} to {:.3} V",
            pack.charge.0 * 100.0,
            pack.charge.1 * 100.0,
            pack.cells.0,
            pack.cells.1,
        );
    }
    Ok(())
}
