//! Turns a linked application ELF into the image the bootloader accepts.
//!
//! The application links an unsealed header (`boot_protocol::image_header!`).
//! This tool lays the ELF's loadable segments out as they will sit in flash,
//! fills the header's length and CRC, and writes the sealed header back into
//! the ELF as well, so an image flashed with a debug probe passes the same
//! check as one flashed over CAN.

use boot_protocol::image::{self, HEADER_LEN, HEADER_OFFSET, SoftwareCrc32};
use boot_protocol::{EcuType, ImageError, ImageHeader, SemVer, UnknownEcu};
use object::elf::PT_LOAD;
use object::read::elf::{ElfFile32, ProgramHeader};

/// Larger than any application region, so a segment linked into RAM rather
/// than flash shows up as an error instead of a buffer of gigabytes.
const MAX_IMAGE_LEN: usize = 1024 * 1024;

/// Value of flash that nothing was written to.
const ERASED: u8 = 0xff;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("not a 32-bit little-endian ELF: {0}")]
    Elf(#[from] object::Error),
    #[error("the ELF has no loadable segments")]
    Empty,
    #[error("a segment's data lies outside the file")]
    Truncated,
    #[error("segments at {0:#010x} and {1:#010x} overlap")]
    Overlap(u32, u32),
    #[error("the image spans {0} bytes; is a segment linked outside flash?")]
    TooLarge(usize),
    #[error(
        "no image header at offset {HEADER_OFFSET:#x}: call boot_protocol::image_header! and include image_header.x in memory.x"
    )]
    MissingHeader,
    #[error("the image cannot be sealed: {0:?}")]
    Seal(ImageError),
    #[error("the image header has the unknown ECU type {:#04x}", .0.0)]
    UnknownEcu(UnknownEcu),
}

/// One loadable segment: the bytes that go to flash at `address`, found at
/// `file_offset` in the ELF.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Segment<'a> {
    pub address: u32,
    pub data: &'a [u8],
    pub file_offset: usize,
}

/// A sealed image, as the programmer sends it.
#[derive(Debug)]
pub struct Sealed {
    /// Flash address of the first byte, the start of the application region.
    pub start: u32,
    pub image: Vec<u8>,
    pub version: SemVer,
    /// The type of ECU the image is for, `None` when it does not say.
    pub ecu: Option<EcuType>,
    pub crc: u32,
}

/// The loadable segments of `elf` with data in them, by physical (load)
/// address: `.data` counts at its place in flash, not in RAM.
pub fn segments(elf: &[u8]) -> Result<Vec<Segment<'_>>, Error> {
    let file = ElfFile32::<object::Endianness>::parse(elf)?;
    let endian = file.endian();
    let mut segments = Vec::new();

    for header in file.elf_program_headers() {
        if header.p_type(endian) != PT_LOAD || header.p_filesz(endian) == 0 {
            continue;
        }

        segments.push(Segment {
            address: header.p_paddr(endian),
            data: header.data(endian, elf).map_err(|()| Error::Truncated)?,
            file_offset: header.p_offset(endian) as usize,
        });
    }

    Ok(segments)
}

/// Lays `segments` out as flash holds them: from the lowest address, gaps
/// left erased, padded with erased bytes to a whole word.
pub fn layout(segments: &[Segment]) -> Result<(u32, Vec<u8>), Error> {
    let mut sorted = segments.to_vec();
    sorted.sort_by_key(|segment| segment.address);

    let start = sorted.first().ok_or(Error::Empty)?.address;
    let mut image = Vec::new();

    for pair in sorted.windows(2) {
        if pair[0].address as u64 + pair[0].data.len() as u64 > pair[1].address as u64 {
            return Err(Error::Overlap(pair[0].address, pair[1].address));
        }
    }

    for segment in &sorted {
        let offset = (segment.address - start) as usize;
        let end = offset + segment.data.len();

        if end > MAX_IMAGE_LEN {
            return Err(Error::TooLarge(end));
        }

        image.resize(end.max(image.len()), ERASED);
        image[offset..end].copy_from_slice(segment.data);
    }

    image.resize(image.len().next_multiple_of(4), ERASED);

    Ok((start, image))
}

/// Seals the image in `elf` and patches the sealed header back into it.
pub fn seal(elf: &mut [u8]) -> Result<Sealed, Error> {
    let segments = segments(elf)?;
    let (start, mut image) = layout(&segments)?;

    let version = image::seal(&mut image).map_err(|error| match error {
        ImageError::Missing => Error::MissingHeader,
        error => Error::Seal(error),
    })?;

    let header = ImageHeader::read(&image).ok_or(Error::MissingHeader)?;
    let ecu = header.ecu().map_err(Error::UnknownEcu)?;
    let address = start + HEADER_OFFSET as u32;
    let file_offset = segments
        .iter()
        .find(|segment| {
            address >= segment.address
                && (address - segment.address) as usize + HEADER_LEN <= segment.data.len()
        })
        .map(|segment| segment.file_offset + (address - segment.address) as usize)
        .ok_or(Error::MissingHeader)?;

    elf[file_offset..file_offset + HEADER_LEN].copy_from_slice(&header.to_bytes());

    Ok(Sealed {
        start,
        image,
        version,
        ecu,
        crc: header.crc(),
    })
}

/// What a sealed image has to be before it goes into the manager.
#[derive(Debug, Clone, Copy)]
pub struct Expected<'a> {
    pub ecu: EcuType,
    /// As it is in the `Cargo.toml` of the firmware.
    pub version: &'a str,
}

/// Why an image is not the expected one.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum Unexpected {
    #[error("the bootloader would refuse it. {}", .0.meaning())]
    Invalid(ImageError),
    #[error("it is for the unknown ECU type {:#04x}", .0.0)]
    UnknownEcu(UnknownEcu),
    #[error("it is for ECU type {}, not {}", .found.map_or("not given", EcuType::name), .expected.name())]
    WrongEcu {
        found: Option<EcuType>,
        expected: EcuType,
    },
    #[error("it has version {found}, and its Cargo.toml has {expected}. Build it again")]
    WrongVersion { found: SemVer, expected: String },
}

impl Expected<'_> {
    pub fn check(&self, image: &[u8]) -> Result<(), Unexpected> {
        let version = image::validate(image, &mut SoftwareCrc32).map_err(Unexpected::Invalid)?;
        let found = ImageHeader::read(image)
            .ok_or(Unexpected::Invalid(ImageError::Missing))?
            .ecu()
            .map_err(Unexpected::UnknownEcu)?;

        if found != Some(self.ecu) {
            return Err(Unexpected::WrongEcu {
                found,
                expected: self.ecu,
            });
        }
        if version.to_string() != self.version {
            return Err(Unexpected::WrongVersion {
                found: version,
                expected: self.version.into(),
            });
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use boot_protocol::image::MIN_IMAGE_LEN;

    const VERSION: SemVer = SemVer {
        major: 1,
        minor: 2,
        patch: 3,
    };
    const EXPECTED: Expected = Expected {
        ecu: EcuType::Bms,
        version: "1.2.3",
    };

    fn unsealed(ecu: Option<EcuType>) -> Vec<u8> {
        let mut image = vec![0; MIN_IMAGE_LEN.next_multiple_of(8)];
        image[HEADER_OFFSET..MIN_IMAGE_LEN]
            .copy_from_slice(&ImageHeader::unsealed(VERSION, ecu).to_bytes());
        image
    }

    fn sealed(ecu: Option<EcuType>) -> Vec<u8> {
        let mut image = unsealed(ecu);
        image::seal(&mut image).unwrap();
        image
    }

    #[test]
    fn the_expected_image_passes() {
        assert_eq!(EXPECTED.check(&sealed(Some(EcuType::Bms))), Ok(()));
    }

    #[test]
    fn an_image_that_the_bootloader_refuses_fails() {
        let image = sealed(Some(EcuType::Bms));
        let mut damaged = image.clone();
        damaged[0] ^= 1;

        for (image, error) in [
            (&[][..], ImageError::Missing),
            (&unsealed(Some(EcuType::Bms)), ImageError::Length),
            (&image[..image.len() - 8], ImageError::Missing),
            (&damaged, ImageError::Checksum),
        ] {
            assert_eq!(EXPECTED.check(image), Err(Unexpected::Invalid(error)));
        }
    }

    #[test]
    fn an_image_for_another_ecu_fails() {
        for found in [None, Some(EcuType::VcmMain)] {
            assert_eq!(
                EXPECTED.check(&sealed(found)),
                Err(Unexpected::WrongEcu {
                    found,
                    expected: EcuType::Bms
                })
            );
        }
    }

    #[test]
    fn an_image_from_before_a_new_version_fails() {
        let expected = Expected {
            version: "1.2.4",
            ..EXPECTED
        };

        let error = expected.check(&sealed(Some(EcuType::Bms))).unwrap_err();

        assert_eq!(
            error.to_string(),
            "it has version 1.2.3, and its Cargo.toml has 1.2.4. Build it again"
        );
    }

    fn segment(address: u32, data: &[u8]) -> Segment<'_> {
        Segment {
            address,
            data,
            file_offset: 0,
        }
    }

    #[test]
    fn gaps_and_the_tail_are_erased() {
        let (start, image) =
            layout(&[segment(0x0800_2008, &[3]), segment(0x0800_2000, &[1, 2])]).unwrap();

        assert_eq!(start, 0x0800_2000);
        assert_eq!(
            image,
            [
                1, 2, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 3, 0xff, 0xff, 0xff
            ]
        );
    }

    #[test]
    fn an_aligned_image_is_not_padded() {
        let (_, image) = layout(&[segment(0x0800_2000, &[0; 8])]).unwrap();

        assert_eq!(image.len(), 8);
    }

    #[test]
    fn overlapping_segments_fail() {
        let result = layout(&[segment(0x0800_2000, &[0; 8]), segment(0x0800_2004, &[0; 4])]);

        assert!(matches!(
            result,
            Err(Error::Overlap(0x0800_2000, 0x0800_2004))
        ));
    }

    #[test]
    fn a_segment_in_ram_fails() {
        let result = layout(&[segment(0x0800_2000, &[0; 8]), segment(0x2000_0000, &[0; 4])]);

        assert!(matches!(result, Err(Error::TooLarge(_))));
    }

    #[test]
    fn no_segments_fail() {
        assert!(matches!(layout(&[]), Err(Error::Empty)));
    }

    #[test]
    fn not_an_elf_fails() {
        assert!(matches!(seal(&mut [0u8; 64]), Err(Error::Elf(_))));
    }
}
