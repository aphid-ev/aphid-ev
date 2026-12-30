use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use boot_protocol::{EcuType, ImageError, NodeId, SemVer, UnknownEcu};
use clap::{Parser, Subcommand};
use manager::update::{self, BadImage, Image, Step, Timeouts};
use manager::usb::UsbBus;

/// Manage the ECUs over CAN through the CAN/USB interface.
#[derive(Parser)]
#[command(version)]
struct Args {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Flash a sealed application image into a node through its bootloader.
    ///
    /// Asks the application of the node to reset into its bootloader. An ECU
    /// refuses while a reset would be unsafe, so take the car out of ready
    /// mode first, with the contactors open. An application that does not know
    /// the request has to be reset by hand, or by switching it off and on,
    /// while the update waits. A node left in its bootloader by an earlier,
    /// interrupted update is found without a reset. An image for another type of ECU than
    /// the node is refused.
    Flash {
        /// The node's ID: 0 for the VCM main MCU, 1 for the front BMS, 2 for
        /// the rear BMS, 3 for the display and 4 for the VCM monitor.
        #[arg(short, long, value_parser = clap::value_parser!(u8).range(0..15))]
        node: u8,
        /// How long to wait for the node, in seconds.
        #[arg(long, default_value_t = 30)]
        wait: u64,
        /// The sealed raw image, such as can-echo.bin.
        image: PathBuf,
    },
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let result = match Args::parse().command {
        Commands::Flash { node, wait, image } => flash(node, wait, &image).await,
    };

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("manager: {message}");
            ExitCode::FAILURE
        }
    }
}

async fn flash(node: u8, wait: u64, path: &PathBuf) -> Result<(), String> {
    let node = NodeId::new(node).ok_or("node IDs run from 0 to 14")?;
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let image = Image::new(bytes).map_err(|e| format!("{}: {}", path.display(), bad_image(e)))?;
    let timeouts = Timeouts {
        catch: Duration::from_secs(wait),
        ..Timeouts::default()
    };

    println!(
        "{}: version {}, ECU type {}, {} bytes",
        path.display(),
        version(image.version()),
        image.ecu().map_or("not given", EcuType::name),
        image.len()
    );
    if image.ecu().is_none() {
        println!("The image does not say which ECU it is for. Check that it fits the node.");
    }

    let mut bus = UsbBus::open().map_err(|e| e.to_string())?;

    update::update(&mut bus, node, &image, &timeouts, report)
        .await
        .map_err(|e| e.to_string())
}

fn report(step: Step) {
    match step {
        Step::Catching => println!("Asking the node to reset. Reset it by hand if it does not."),
        Step::Caught { wakeup: None } => println!("Found the node in its bootloader."),
        Step::Caught {
            wakeup: Some(Ok(old)),
        } => println!("Caught the node, running version {}.", version(old)),
        Step::Caught {
            wakeup: Some(Err(error)),
        } => println!(
            "Caught the node, without a valid image: {}.",
            image_error(error)
        ),
        Step::Erasing => println!("Erasing."),
        Step::Programming { done, total } => println!("Programmed {done} of {total} bytes."),
        Step::Starting => println!("Starting the application."),
        Step::Done => println!("Done."),
    }
}

fn version(version: SemVer) -> String {
    format!("{}.{}.{}", version.major, version.minor, version.patch)
}

fn bad_image(error: BadImage) -> String {
    match error {
        BadImage::Invalid(error) => image_error(error).into(),
        BadImage::UnknownEcu(UnknownEcu(code)) => {
            format!("the image is for the unknown ECU type {code:#04x}")
        }
    }
}

fn image_error(error: ImageError) -> &'static str {
    match error {
        ImageError::Missing => "no image header",
        ImageError::Length => "the image is not sealed or its length is wrong",
        ImageError::Checksum => "the image does not match its CRC",
    }
}
