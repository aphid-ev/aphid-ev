//! `manager-cli flash`

use std::fmt;
use std::path::PathBuf;
use std::time::Duration;

use boot_protocol::{EcuType, ImageError, NodeId, UnknownEcu};
use clap::Args;
use manager_core::firmware::Firmware;
use manager_core::session::Purpose;
use manager_core::update::{BadImage, Image, Step, Timeouts, update};
use serde::Serialize;

use crate::connection::Connection;
use crate::node::parse_node;
use crate::output::{Confirmation, Failure, Output};

/// Flash a sealed application image into a node through its bootloader.
///
/// Asks the application of the node to reset into its bootloader. An ECU
/// refuses while a reset would be unsafe, so take the car out of ready mode
/// first, with the contactors open. An application that ignores the request is
/// caught when the ECU is switched off and on. A node left in its bootloader by
/// an earlier, interrupted update is found without a reset. An image for
/// another type of ECU than the node is refused.
#[derive(Args)]
pub struct Flash {
    /// The node's ID: 0 for the VCM main MCU, 1 for the front BMS, 2 for the
    /// rear BMS, 3 for the display and 4 for the VCM supervisor.
    #[arg(short, long, value_parser = parse_node)]
    node: NodeId,
    /// How long to wait for the node, in seconds.
    #[arg(long, default_value_t = 60)]
    wait: u64,
    #[command(flatten)]
    confirmation: Confirmation,
    /// The sealed raw image, such as can-echo.bin. Without it the node gets the
    /// firmware inside this program.
    image: Option<PathBuf>,
}

/// The result of the command.
#[derive(Serialize)]
pub struct Flashed {
    node: u8,
    /// Who has that ID, if anyone.
    name: Option<&'static str>,
    version: String,
    /// What the node had before. `null` when it did not say.
    previous_version: Option<String>,
    bytes: usize,
}

impl fmt::Display for Flashed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "node {}", self.node)?;
        if let Some(name) = self.name {
            write!(f, " ({name})")?;
        }
        write!(f, " has started version {}", self.version)?;
        if let Some(previous) = &self.previous_version {
            write!(f, ", and had {previous} before")?;
        }
        Ok(())
    }
}

impl Flash {
    pub async fn run(&self, connection: &Connection, output: &Output) -> Result<Flashed, Failure> {
        let image = self.read_image()?;
        image.check_node(self.node)?;
        self.confirmation
            .ask(output, self.describe(&image, connection))?;

        let session = connection.open().await?;
        let mut bus = session.claim(Purpose::Update(self.node))?;
        let timeouts = Timeouts {
            catch: Duration::from_secs(self.wait),
            ..Timeouts::default()
        };
        let progress = Progress::new(self.node, "the same command again");
        let mut previous = None;
        let result = update(&mut bus, self.node, &image, &timeouts, |step| {
            if let Step::Caught {
                wakeup: Some(Ok(version)),
            } = step
            {
                previous = Some(version);
            }
            output.progress(progress.text(step));
        })
        .await;
        session.disconnect().await;
        result?;

        Ok(Flashed {
            node: self.node.get(),
            name: self.node.role(),
            version: image.version().to_string(),
            previous_version: previous.map(|version| version.to_string()),
            bytes: image.len(),
        })
    }

    fn read_image(&self) -> Result<Image, Failure> {
        let Some(path) = &self.image else {
            return self
                .node
                .ecu()
                .and_then(|ecu| Firmware::embedded().image(ecu))
                .cloned()
                .ok_or_else(|| {
                    Failure::failed(format!(
                        "this program has no firmware for node {} inside. Give an image file",
                        self.node.get()
                    ))
                });
        };
        let bad_file = |error: String| Failure::failed(format!("{}: {error}", path.display()));
        let bytes = std::fs::read(path).map_err(|error| bad_file(error.to_string()))?;
        Image::new(bytes).map_err(|error| bad_file(bad_image(error)))
    }

    /// What the command will change.
    fn describe(&self, image: &Image, connection: &Connection) -> String {
        let car = connection.car();
        let role = self.node.role().unwrap_or("not an ECU of the car");
        let mut text = format!(
            "This replaces the firmware in node {} ({role}){car} with version {} from {}, {} bytes \
             for ECU type {}.",
            self.node.get(),
            image.version(),
            self.image
                .as_ref()
                .map_or("this program".into(), |path| path.display().to_string()),
            image.len(),
            image.ecu().map_or("not given", EcuType::name),
        );
        if image.ecu().is_none() {
            text += "\nThe image does not say which ECU it is for. Check that it fits the node.";
        }
        text
    }
}

/// Tells the user about the update of one node.
pub struct Progress {
    node: NodeId,
    /// What to run to catch the node at a power-on, as in "run ...".
    rescue: String,
}

impl Progress {
    pub fn new(node: NodeId, rescue: impl Into<String>) -> Self {
        Self {
            node,
            rescue: rescue.into(),
        }
    }

    pub fn text(&self, step: Step) -> String {
        match step {
            Step::Catching => "Asking the node to reset.".into(),
            Step::NoAnswer => format!("No answer yet. {}", self.rescue()),
            Step::Caught { wakeup: None } => "Found the node in its bootloader.".into(),
            Step::Caught {
                wakeup: Some(Ok(old)),
            } => format!("Caught the node, running version {old}."),
            Step::Caught {
                wakeup: Some(Err(error)),
            } => format!(
                "Caught the node, without a valid image: {}.",
                image_error(error)
            ),
            Step::Erasing => "Erasing.".into(),
            Step::Programming { done, total } => format!("Programmed {done} of {total} bytes."),
            Step::Starting => "Starting the application.".into(),
            Step::Done => "Done.".into(),
        }
    }

    /// How to switch an ECU off and on that ignores the reset request. Only the
    /// VCM main MCU switches off while this program sends. The VCM holds its
    /// supply while the supervisor is updated, and traffic on Aphid-CAN keeps
    /// the others awake.
    fn rescue(&self) -> String {
        let rescue = &self.rescue;
        match self.node.ecu() {
            Some(EcuType::VcmMain) => {
                "If the ECU ignores the request, turn the key off, wait 20 s \
                 and turn it to RUN. This keeps trying."
                    .into()
            }
            Some(EcuType::VcmSupervisor) => format!(
                "If the ECU ignores the request, stop this, turn the key off and wait 20 s. Run \
                 {rescue} and then turn the key to RUN."
            ),
            Some(EcuType::Bms | EcuType::Display) | None => format!(
                "If the ECU ignores the request, stop this, turn the key off and wait 20 s. Run \
                 {rescue} with the key still off. It wakes the ECU."
            ),
        }
    }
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
