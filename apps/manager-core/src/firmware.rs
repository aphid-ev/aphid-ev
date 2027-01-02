//! The firmware of the ECUs inside the manager. Only a build with
//! `just manager package` has any.

use std::sync::LazyLock;

use boot_protocol::{EcuType, SemVer};

use crate::VERSION;
use crate::update::Image;

/// The images in this program. The build script has checked them.
const IMAGES: &[&[u8]] = include!(concat!(env!("OUT_DIR"), "/firmware.rs"));

/// What the manager brings with it: its own version, and an image for some
/// types of ECU or for none.
#[derive(Debug, Clone)]
pub struct Firmware {
    manager: SemVer,
    images: Vec<Image>,
}

impl Firmware {
    /// What this program has inside.
    pub fn embedded() -> &'static Self {
        static EMBEDDED: LazyLock<Firmware> = LazyLock::new(|| {
            let images = IMAGES
                .iter()
                .map(|bytes| Image::new(bytes.to_vec()).expect("the build script has checked it"));
            Firmware::new(VERSION, images)
        });
        &EMBEDDED
    }

    pub fn new(manager: SemVer, images: impl IntoIterator<Item = Image>) -> Self {
        Self {
            manager,
            images: images.into_iter().collect(),
        }
    }

    /// The version of the manager.
    pub fn manager(&self) -> SemVer {
        self.manager
    }

    pub fn images(&self) -> &[Image] {
        &self.images
    }

    /// The image for this type of ECU. Both BMS controllers have the same.
    pub fn image(&self, ecu: EcuType) -> Option<&Image> {
        self.images.iter().find(|image| image.ecu() == Some(ecu))
    }

    /// The version that an ECU of this type is compared with. Without an image
    /// it is that of the manager, which has the same major version.
    pub fn reference(&self, ecu: EcuType) -> SemVer {
        self.image(ecu).map_or(self.manager, Image::version)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::simulation::Node;

    #[test]
    fn every_embedded_image_is_for_one_type_of_ecu() {
        let firmware = Firmware::embedded();

        assert_eq!(firmware.images().len(), IMAGES.len());
        for image in firmware.images() {
            let ecu = image.ecu().expect("the build script has checked it");
            assert!(std::ptr::eq(firmware.image(ecu).unwrap(), image));
        }
    }

    #[test]
    fn an_ecu_without_an_image_is_compared_with_the_manager() {
        let version = |patch| SemVer {
            patch,
            ..SemVer::NONE
        };
        let image = Image::new(Node::image(Some(EcuType::Bms), version(7))).unwrap();

        let firmware = Firmware::new(version(3), [image]);

        assert_eq!(firmware.reference(EcuType::Bms), version(7));
        assert_eq!(firmware.reference(EcuType::Display), version(3));
        assert!(firmware.image(EcuType::Display).is_none());
    }
}
