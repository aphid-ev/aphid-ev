//! `manager-cli firmware`

use std::fmt;

use boot_protocol::EcuType;
use clap::Args;
use manager_core::firmware::Firmware as Inside;
use manager_core::update::Image;
use serde::Serialize;

/// List the firmware inside this program.
///
/// It needs no connection. Only a program built with `just manager package` has
/// firmware inside.
#[derive(Args)]
pub struct Firmware {}

impl Firmware {
    pub fn run(&self) -> Listed {
        Listed::new(Inside::embedded())
    }
}

/// The result of the command.
#[derive(Serialize)]
pub struct Listed {
    manager_version: String,
    images: Vec<Listing>,
}

#[derive(Serialize)]
struct Listing {
    /// The type of ECU that it is for. Both BMS controllers have the same.
    ecu: Option<&'static str>,
    version: String,
    bytes: usize,
    /// In hexadecimal.
    crc: String,
}

impl Listed {
    fn new(firmware: &Inside) -> Self {
        Self {
            manager_version: firmware.manager().to_string(),
            images: firmware.images().iter().map(Listing::from).collect(),
        }
    }
}

impl From<&Image> for Listing {
    fn from(image: &Image) -> Self {
        Self {
            ecu: image.ecu().map(EcuType::name),
            version: image.version().to_string(),
            bytes: image.len(),
            crc: format!("{:08x}", image.crc()),
        }
    }
}

impl fmt::Display for Listed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "The manager has version {}", self.manager_version)?;
        if self.images.is_empty() {
            return write!(
                f,
                " and no firmware inside. Build one that has it with `just manager package`."
            );
        }

        write!(f, " and this firmware inside:")?;
        self.images.iter().try_for_each(|image| {
            write!(
                f,
                "\n  {}: version {}, {} bytes, CRC {}",
                image.ecu.unwrap_or("any ECU"),
                image.version,
                image.bytes,
                image.crc
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use boot_protocol::SemVer;
    use manager_core::simulation::Node;

    const VERSION: SemVer = SemVer {
        major: 1,
        minor: 2,
        patch: 3,
    };

    #[test]
    fn lists_each_image_with_its_version_size_and_crc() {
        let image = Image::new(Node::image(Some(EcuType::Bms), VERSION)).unwrap();
        let line = format!(
            "\n  BMS: version 1.2.3, {} bytes, CRC {:08x}",
            image.len(),
            image.crc()
        );

        let listed = Listed::new(&Inside::new(VERSION, [image]));

        assert!(listed.to_string().ends_with(&line), "{listed}");
    }

    #[test]
    fn says_when_there_is_none() {
        let listed = Listed::new(&Inside::new(VERSION, []));

        assert!(listed.to_string().contains("no firmware inside"));
    }
}
