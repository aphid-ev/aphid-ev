//! Frames on the serial link.
//!
//! A frame is the protocol version, the postcard encoding of one message
//! and a CRC-16 of both, little-endian, all encoded with COBS and ended by
//! a zero byte. COBS keeps zero bytes out of the frame, so a receiver that
//! starts in the middle of a frame, or loses bytes, finds the start of the
//! next frame at the next zero.

use super::{Header, MainToSupervisor, PROTOCOL_VERSION, SupervisorToMain};
use core::marker::PhantomData;
use crc::{CRC_16_IBM_3740, Crc};
use postcard::experimental::max_size::MaxSize;
use serde::Serialize;
use serde::de::DeserializeOwned;

/// CRC-16/IBM-3740, also called CRC-16/CCITT-FALSE.
const CRC: Crc<u16> = Crc::<u16>::new(&CRC_16_IBM_3740);
const VERSION_SIZE: usize = 1;
const CRC_SIZE: usize = 2;
const DELIMITER: u8 = 0;

/// A message on the link, and how it is framed. Each message starts with
/// a [`Header`].
pub trait Message: Serialize + DeserializeOwned + MaxSize {
    /// The largest frame of this message before COBS: version, message and
    /// CRC.
    const RAW_SIZE: usize = VERSION_SIZE + Self::POSTCARD_MAX_SIZE + CRC_SIZE;
    /// The largest frame of this message on the wire, with its zero byte.
    const FRAME_SIZE: usize = cobs::max_encoding_length(Self::RAW_SIZE) + 1;

    fn header(&self) -> Header;

    /// Encodes the message as a frame into `out`, and returns the frame
    /// with its zero byte. `out` has to hold [`Self::FRAME_SIZE`].
    fn encode<'a>(&self, out: &'a mut [u8]) -> Result<&'a [u8], EncodeError> {
        const { assert!(Self::RAW_SIZE <= RAW_SIZE) };

        let mut raw = [0; RAW_SIZE];
        let (version, rest) = raw.split_first_mut().ok_or(EncodeError)?;
        *version = PROTOCOL_VERSION;
        let len = VERSION_SIZE
            + postcard::to_slice(self, rest)
                .map_err(|_| EncodeError)?
                .len();
        let (body, rest) = raw.split_at_mut_checked(len).ok_or(EncodeError)?;
        rest.get_mut(..CRC_SIZE)
            .ok_or(EncodeError)?
            .copy_from_slice(&CRC.checksum(body).to_le_bytes());
        let raw = raw.get(..len + CRC_SIZE).ok_or(EncodeError)?;

        let len = cobs::try_encode(raw, out).map_err(|_| EncodeError)?;
        *out.get_mut(len).ok_or(EncodeError)? = DELIMITER;
        out.get(..=len).ok_or(EncodeError)
    }
}

impl Message for MainToSupervisor {
    fn header(&self) -> Header {
        self.header
    }
}

impl Message for SupervisorToMain {
    fn header(&self) -> Header {
        self.header
    }
}

/// The scratch buffer of [`Message::encode`], large enough for either
/// message.
const RAW_SIZE: usize = if MainToSupervisor::RAW_SIZE > SupervisorToMain::RAW_SIZE {
    MainToSupervisor::RAW_SIZE
} else {
    SupervisorToMain::RAW_SIZE
};

/// The output buffer was smaller than the frame. A buffer of the message's
/// frame size never is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct EncodeError;

/// Why a frame was dropped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum FrameError {
    /// More bytes than the largest frame arrived before a zero.
    TooLong,
    /// The bytes are not valid COBS.
    Cobs,
    /// The frame is too short to hold a version and a CRC.
    TooShort,
    /// The CRC does not match.
    Crc,
    /// The frame is intact but has another protocol version.
    Version(u8),
    /// The frame is intact but does not hold one message.
    Message,
}

/// Finds the frames of `M` in a stream of bytes. `N` is
/// [`Message::FRAME_SIZE`] of `M`; use [`MainToSupervisorDecoder`] and [`SupervisorToMainDecoder`].
#[derive(Debug, Clone)]
pub struct Decoder<M, const N: usize> {
    buffer: [u8; N],
    len: usize,
    overflow: bool,
    message: PhantomData<M>,
}

/// Decodes the frames the supervisor receives.
pub type MainToSupervisorDecoder = Decoder<MainToSupervisor, { MainToSupervisor::FRAME_SIZE }>;
/// Decodes the frames the main MCU receives.
pub type SupervisorToMainDecoder = Decoder<SupervisorToMain, { SupervisorToMain::FRAME_SIZE }>;

impl<M: Message, const N: usize> Decoder<M, N> {
    pub const fn new() -> Self {
        const { assert!(N >= M::FRAME_SIZE) };
        Self {
            buffer: [0; N],
            len: 0,
            overflow: false,
            message: PhantomData,
        }
    }

    /// Takes the next byte received. Returns the message, or why the frame
    /// was dropped, at the zero byte that ends a frame, and `None` for any
    /// other byte.
    pub fn push(&mut self, byte: u8) -> Option<Result<M, FrameError>> {
        if byte != DELIMITER {
            match self.buffer.get_mut(self.len) {
                Some(slot) => {
                    *slot = byte;
                    self.len += 1;
                }
                None => self.overflow = true,
            }
            return None;
        }

        let len = core::mem::take(&mut self.len);
        if core::mem::take(&mut self.overflow) {
            return Some(Err(FrameError::TooLong));
        }
        if len == 0 {
            return None;
        }
        Some(self.decode(len))
    }

    fn decode(&mut self, len: usize) -> Result<M, FrameError> {
        let frame = self.buffer.get_mut(..len).ok_or(FrameError::TooLong)?;
        let len = cobs::decode_in_place(frame).map_err(|_| FrameError::Cobs)?;
        let raw = frame.get(..len).ok_or(FrameError::Cobs)?;

        let (body, crc) = raw
            .split_last_chunk::<CRC_SIZE>()
            .ok_or(FrameError::TooShort)?;
        if CRC.checksum(body) != u16::from_le_bytes(*crc) {
            return Err(FrameError::Crc);
        }
        let (&version, message) = body.split_first().ok_or(FrameError::TooShort)?;
        if version != PROTOCOL_VERSION {
            return Err(FrameError::Version(version));
        }
        match postcard::take_from_bytes(message) {
            Ok((message, [])) => Ok(message),
            _ => Err(FrameError::Message),
        }
    }
}

impl<M: Message, const N: usize> Default for Decoder<M, N> {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::link::{Accelerator, Header, MainState, Sequence, SupervisorFault, SupervisorState};
    use crate::link::{BAUD_RATE, SEND_PERIOD};
    use aphid_can::Direction;
    use boot_protocol::SemVer;
    use ecu_core::Millivolts;
    use proptest::prelude::*;

    fn main_to_supervisor() -> MainToSupervisor {
        MainToSupervisor {
            header: Header {
                sequence: Sequence::new(300),
                echo: Some(Sequence::new(299)),
            },
            state: MainState::Drive,
            direction: Direction::Reverse,
            safe_power_request: true,
            accelerator: Accelerator {
                signal1: Millivolts::new(1200),
                signal2: Millivolts::new(1800),
                supply: Millivolts::new(3000),
            },
        }
    }

    fn supervisor_to_main() -> SupervisorToMain {
        SupervisorToMain {
            header: Header {
                sequence: Sequence::new(7),
                echo: None,
            },
            state: SupervisorState::Fault(SupervisorFault::MainLost),
            safe_power: false,
            interlock: true,
            accelerator: Accelerator {
                signal1: Millivolts::new(0),
                signal2: Millivolts::new(0),
                supply: Millivolts::new(5000),
            },
            firmware: SemVer {
                major: 1,
                minor: 2,
                patch: 3,
            },
        }
    }

    /// Version 1, the postcard bytes (varints, LSB first), then the
    /// CRC-16/IBM-3740 of both little-endian, COBS-encoded and ended by 0.
    const MAIN_TO_SUPERVISOR_BYTES: [u8; 19] = [
        0x12, // COBS: the next zero is 18 bytes on (the delimiter)
        0x01, // version
        0xac, 0x02, // sequence 300
        0x01, 0xab, 0x02, // echo Some(299)
        0x03, // state Drive
        0x02, // direction Reverse
        0x01, // safe power requested
        0xb0, 0x09, // signal 1: 1200 mV
        0x88, 0x0e, // signal 2: 1800 mV
        0xb8, 0x17, // supply: 3000 mV
        0x06, 0x6d, // CRC 0x6d06
        0x00, // delimiter
    ];

    const SUPERVISOR_TO_MAIN_BYTES: [u8; 18] = [
        0x03, // COBS: zero after 2 bytes
        0x01, // version
        0x07, // sequence 7
        0x03, // COBS (was 0x00: echo None); zero after 2 bytes
        0x03, 0x01, // state Fault(MainLost)
        0x02, // COBS (was 0x00: safe power off); zero after 1 byte
        0x01, // interlock closed
        0x01, // COBS (was 0x00: signal 1 0 mV); zero right after
        0x08, // COBS (was 0x00: signal 2 0 mV); next zero 7 bytes on
        0x88, 0x27, // supply: 5000 mV
        0x01, 0x02, 0x03, // firmware 1.2.3
        0xc0, 0x6f, // CRC 0x6fc0
        0x00, // delimiter
    ];

    fn decode_all<M: Message, const N: usize>(
        decoder: &mut Decoder<M, N>,
        bytes: &[u8],
    ) -> Vec<Result<M, FrameError>> {
        bytes
            .iter()
            .filter_map(|&byte| decoder.push(byte))
            .collect()
    }

    #[test]
    fn main_to_supervisor_bytes() {
        let mut out = [0; MainToSupervisor::FRAME_SIZE];
        let frame = main_to_supervisor().encode(&mut out).unwrap();
        assert_eq!(frame, MAIN_TO_SUPERVISOR_BYTES);

        let mut decoder = MainToSupervisorDecoder::new();
        assert_eq!(
            decode_all(&mut decoder, &MAIN_TO_SUPERVISOR_BYTES),
            [Ok(main_to_supervisor())]
        );
    }

    #[test]
    fn supervisor_to_main_bytes() {
        let mut out = [0; SupervisorToMain::FRAME_SIZE];
        let frame = supervisor_to_main().encode(&mut out).unwrap();
        assert_eq!(frame, SUPERVISOR_TO_MAIN_BYTES);

        let mut decoder = SupervisorToMainDecoder::new();
        assert_eq!(
            decode_all(&mut decoder, &SUPERVISOR_TO_MAIN_BYTES),
            [Ok(supervisor_to_main())]
        );
    }

    #[test]
    fn the_frame_size_holds_the_largest_message() {
        let largest = MainToSupervisor {
            header: Header {
                sequence: Sequence::new(u16::MAX),
                echo: Some(Sequence::new(u16::MAX)),
            },
            state: MainState::Fault,
            direction: Direction::Reverse,
            safe_power_request: true,
            accelerator: Accelerator {
                signal1: Millivolts::new(u32::MAX),
                signal2: Millivolts::new(u32::MAX),
                supply: Millivolts::new(u32::MAX),
            },
        };
        let mut out = [0; MainToSupervisor::FRAME_SIZE];
        assert!(largest.encode(&mut out).is_ok());
    }

    #[test]
    fn a_small_buffer_is_an_error() {
        let mut out = [0; 8];
        assert_eq!(main_to_supervisor().encode(&mut out), Err(EncodeError));
    }

    #[test]
    fn a_bad_crc_drops_the_frame() {
        let mut bytes = MAIN_TO_SUPERVISOR_BYTES;
        bytes[10] ^= 0x01;
        let mut decoder = MainToSupervisorDecoder::new();
        assert_eq!(decode_all(&mut decoder, &bytes), [Err(FrameError::Crc)]);
    }

    #[test]
    fn another_version_drops_the_frame() {
        let mut raw = [2, 0x07, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00];
        let crc = CRC.checksum(&raw[..8]).to_le_bytes();
        raw[8..].copy_from_slice(&crc);
        let mut frame = [0; 16];
        let len = cobs::encode(&raw, &mut frame);

        let mut decoder = SupervisorToMainDecoder::new();
        assert_eq!(
            decode_all(&mut decoder, &frame[..=len]),
            [Err(FrameError::Version(2))]
        );
    }

    #[test]
    fn a_short_frame_is_dropped() {
        let mut decoder = MainToSupervisorDecoder::new();
        assert_eq!(
            decode_all(&mut decoder, &[0x02, 0x01, 0x00]),
            [Err(FrameError::TooShort)]
        );
    }

    #[test]
    fn a_frame_with_bytes_after_the_message_is_dropped() {
        let raw_message = &SUPERVISOR_TO_MAIN_BYTES;
        let mut raw = [0; 16];
        let len = cobs::decode(&raw_message[..raw_message.len() - 1], &mut raw).unwrap();
        // Insert one byte before the CRC and recompute it.
        let body_len = len - CRC_SIZE;
        let mut body = raw[..body_len].to_vec();
        body.push(0x55);
        let crc = CRC.checksum(&body).to_le_bytes();
        body.extend_from_slice(&crc);
        let mut frame = [0; 20];
        let len = cobs::encode(&body, &mut frame);

        let mut decoder = SupervisorToMainDecoder::new();
        assert_eq!(
            decode_all(&mut decoder, &frame[..=len]),
            [Err(FrameError::Message)]
        );
    }

    #[test]
    fn the_decoder_resynchronises_after_garbage() {
        let mut stream = vec![0x13, 0x37, 0xff, 0x00, 0x42];
        stream.extend_from_slice(&MAIN_TO_SUPERVISOR_BYTES);
        stream.extend_from_slice(&MAIN_TO_SUPERVISOR_BYTES);

        let mut decoder = MainToSupervisorDecoder::new();
        let results = decode_all(&mut decoder, &stream);
        assert_eq!(results.len(), 3);
        assert!(results[0].is_err());
        assert!(results[1].is_err());
        assert_eq!(results[2], Ok(main_to_supervisor()));
    }

    #[test]
    fn a_frame_that_is_too_long_is_dropped() {
        let mut stream = vec![0x01; MainToSupervisor::FRAME_SIZE + 10];
        stream.push(0x00);
        stream.extend_from_slice(&MAIN_TO_SUPERVISOR_BYTES);

        let mut decoder = MainToSupervisorDecoder::new();
        assert_eq!(
            decode_all(&mut decoder, &stream),
            [Err(FrameError::TooLong), Ok(main_to_supervisor())]
        );
    }

    #[test]
    fn empty_frames_are_skipped() {
        let mut decoder = MainToSupervisorDecoder::new();
        assert!(decode_all(&mut decoder, &[0x00, 0x00, 0x00]).is_empty());
    }

    proptest! {
        #[test]
        fn any_bytes_decode_without_panic(bytes in proptest::collection::vec(any::<u8>(), 0..256)) {
            let mut decoder = SupervisorToMainDecoder::new();
            decode_all(&mut decoder, &bytes);
        }

        #[test]
        fn every_message_survives_a_round_trip(
            sequence in any::<u16>(),
            echo in proptest::option::of(any::<u16>()),
            signals in any::<[u32; 3]>(),
            flags in any::<[bool; 2]>(),
            [major, minor, patch] in any::<[u8; 3]>(),
        ) {
            let message = SupervisorToMain {
                firmware: SemVer { major, minor, patch },
                header: Header {
                    sequence: Sequence::new(sequence),
                    echo: echo.map(Sequence::new),
                },
                state: SupervisorState::Active,
                safe_power: flags[0],
                interlock: flags[1],
                accelerator: Accelerator {
                    signal1: Millivolts::new(signals[0]),
                    signal2: Millivolts::new(signals[1]),
                    supply: Millivolts::new(signals[2]),
                },
            };
            let mut out = [0; SupervisorToMain::FRAME_SIZE];
            let frame = message.encode(&mut out).unwrap();
            let mut decoder = SupervisorToMainDecoder::new();
            prop_assert_eq!(decode_all(&mut decoder, frame), [Ok(message)]);
        }
    }

    /// Ten bits for each byte. A frame that took most of a period would
    /// leave no time to send the next one.
    #[test]
    fn a_frame_takes_less_than_half_a_period() {
        for size in [MainToSupervisor::FRAME_SIZE, SupervisorToMain::FRAME_SIZE] {
            let micros = size as u32 * 10 * 1_000_000 / BAUD_RATE;
            assert!(micros < SEND_PERIOD.as_millis() * 1_000 / 2, "{micros} µs");
        }
    }
}
