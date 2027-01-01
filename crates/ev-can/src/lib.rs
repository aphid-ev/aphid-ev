//! Messages on the Nissan Leaf EV-CAN bus, the powertrain bus between the
//! VCM, the inverter and the charger.
//!
//! The wiki's `ev-can` page documents what is known about each message.
//! Fields the page marks as unknown are encoded as the first VCM prototype
//! did and are flagged "unverified" below; check them on the bench before
//! relying on them.

// Tests link the standard test harness, so std is only excluded otherwise.
#![cfg_attr(not(test), no_std)]

mod crc;

pub use crc::{crc8, crc8_table, nissan_crc};

use ecu_core::{MillinewtonMetres, Millivolts};

/// VCM keep-alive. Unverified.
pub const VCM_KEEPALIVE1_ID: u16 = 0x11a;
/// Torque request, VCM to inverter, 100 Hz.
pub const TORQUE_REQUEST_ID: u16 = 0x1d4;
/// Inverter status, inverter to VCM.
pub const INVERTER_STATUS_ID: u16 = 0x1da;
/// Second VCM keep-alive. Unverified.
pub const VCM_KEEPALIVE2_ID: u16 = 0x50b;
/// Inverter and motor temperatures. Unverified.
pub const INVERTER_TEMPERATURE_ID: u16 = 0x55a;
/// A diagnostic request to the inverter, from a service tool. Unverified.
pub const INVERTER_DIAGNOSTIC_REQUEST_ID: u16 = 0x784;
/// The answer of the inverter to a diagnostic request. Unverified.
pub const INVERTER_DIAGNOSTIC_ANSWER_ID: u16 = 0x78c;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    /// The frame is shorter than the message needs.
    BadDlc,
    /// The CRC in the last byte does not match.
    BadCrc,
    /// Not a message this crate decodes.
    UnknownFrame,
}

/// The torque request to the inverter, `0x1D4`, sent every 10 ms.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct TorqueRequest {
    /// Positive is forward. It is sent in steps of 0.25 Nm, up to 512 Nm;
    /// more is limited to that. The scale is a published figure, unverified.
    pub torque: MillinewtonMetres,
    /// Loops 0 to 3, one step for each frame.
    pub counter: u8,
}

/// The inverter's status, `0x1DA`. No field has been verified on our inverter.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct InverterStatus {
    /// The published sources disagree on the bytes and the scale, see the
    /// `ev-can` wiki page.
    pub dc_link: Millivolts,
    /// The torque that the motor gives, positive forward, in the definition of
    /// the AZE0. The other published source has a current in A here.
    pub torque: MillinewtonMetres,
    /// The speed of the motor, positive forward. `None` while the inverter
    /// gives no valid one.
    pub rpm: Option<i16>,
    /// Six bits. 0 while the inverter has no error.
    pub error: u8,
}

/// A decoded EV-CAN message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Message {
    /// `counter` is 0 to 255. Unverified.
    VcmKeepalive1 {
        counter: u8,
    },
    /// Unverified.
    VcmKeepalive2,
    TorqueRequest(TorqueRequest),
    InverterStatus(InverterStatus),
    /// Raw temperature bytes, from the definition of the AZE0. Neither the bytes
    /// nor the scale are verified, see the `ev-can` wiki page.
    InverterTemperature {
        motor_temperature: u8,
        /// Of the power transistors.
        inverter_temperature: u8,
    },
}

/// The torque as `0x1D4` carries it: signed, 12 bits, 0.25 Nm for each step,
/// in byte 2 and the upper half of byte 3.
struct RawTorque(i16);

impl RawTorque {
    const STEP: i32 = 250;
    const MIN: i32 = -0x800;
    const MAX: i32 = 0x7ff;

    /// The lower half of byte 3 is left at zero.
    const fn to_bytes(&self) -> [u8; 2] {
        (self.0 << 4).to_be_bytes()
    }

    const fn from_bytes(bytes: [u8; 2]) -> Self {
        // The shift keeps the sign.
        Self(i16::from_be_bytes(bytes) >> 4)
    }
}

/// Rounds toward zero, and limits the torque to what fits in the message.
impl From<MillinewtonMetres> for RawTorque {
    fn from(torque: MillinewtonMetres) -> Self {
        Self((torque.get() / Self::STEP).clamp(Self::MIN, Self::MAX) as i16)
    }
}

impl From<RawTorque> for MillinewtonMetres {
    fn from(raw: RawTorque) -> Self {
        Self::new(i32::from(raw.0) * RawTorque::STEP)
    }
}

/// The torque of the motor as `0x1DA` carries it: signed, 11 bits, 0.5 Nm for
/// each step, in the low three bits of byte 2 and byte 3.
struct RawMotorTorque(i16);

impl RawMotorTorque {
    const STEP: i32 = 500;

    const fn from_bytes(bytes: [u8; 2]) -> Self {
        // The first shift drops the upper bits of byte 2. The second keeps the sign.
        Self((i16::from_be_bytes(bytes) << 5) >> 5)
    }
}

impl From<RawMotorTorque> for MillinewtonMetres {
    fn from(raw: RawMotorTorque) -> Self {
        Self::new(i32::from(raw.0) * RawMotorTorque::STEP)
    }
}

/// The motor speed as `0x1DA` carries it: signed, 15 bits, 1 rpm for each
/// step, in byte 4 and the upper seven bits of byte 5.
struct RawSpeed(i16);

impl RawSpeed {
    /// The inverter sends values beyond this while it starts.
    const LIMIT: u16 = 16_382;

    const fn from_bytes(bytes: [u8; 2]) -> Self {
        // The shift keeps the sign.
        Self(i16::from_be_bytes(bytes) >> 1)
    }

    fn rpm(&self) -> Option<i16> {
        (self.0.unsigned_abs() <= Self::LIMIT).then_some(self.0)
    }
}

/// The payload of an encoded message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Payload {
    data: [u8; 8],
    len: usize,
}

impl Payload {
    pub fn as_slice(&self) -> &[u8] {
        &self.data[..self.len]
    }
}

impl Message {
    pub fn id(&self) -> u16 {
        match self {
            Self::VcmKeepalive1 { .. } => VCM_KEEPALIVE1_ID,
            Self::VcmKeepalive2 => VCM_KEEPALIVE2_ID,
            Self::TorqueRequest(_) => TORQUE_REQUEST_ID,
            Self::InverterStatus(_) => INVERTER_STATUS_ID,
            Self::InverterTemperature { .. } => INVERTER_TEMPERATURE_ID,
        }
    }

    /// Encodes the messages the VCM sends. `None` for messages it only
    /// receives.
    pub fn encode(&self) -> Option<Payload> {
        let (data, len) = match *self {
            Self::TorqueRequest(TorqueRequest { torque, counter }) => {
                let [msb, lsb] = RawTorque::from(torque).to_bytes();
                (
                    with_crc([0x6e, 0x6e, msb, lsb, (counter & 0x03) << 6, 0x44, 0x01, 0]),
                    8,
                )
            }
            Self::VcmKeepalive1 { counter } => (
                with_crc([0x4e, 0x40, 0x00, 0xaa, 0xc0, 0x00, counter, 0]),
                8,
            ),
            Self::VcmKeepalive2 => ([0x00, 0x00, 0x06, 0xc0, 0x00, 0x00, 0x00, 0], 7),
            Self::InverterStatus(_) | Self::InverterTemperature { .. } => return None,
        };

        Some(Payload { data, len })
    }

    /// Decodes the messages the VCM receives, and the torque request, which
    /// the supervisor MCU reads back to check what the main MCU sends.
    pub fn decode(id: u16, data: &[u8]) -> Result<Self, Error> {
        match id {
            TORQUE_REQUEST_ID => {
                let data: &[u8; 8] = data.try_into().map_err(|_| Error::BadDlc)?;

                if nissan_crc(&data[..7]) != data[7] {
                    return Err(Error::BadCrc);
                }

                Ok(Self::TorqueRequest(TorqueRequest {
                    torque: RawTorque::from_bytes([data[2], data[3]]).into(),
                    counter: data[4] >> 6,
                }))
            }
            INVERTER_STATUS_ID => {
                let data: &[u8; 8] = data.try_into().map_err(|_| Error::BadDlc)?;

                Ok(Self::InverterStatus(InverterStatus {
                    dc_link: Millivolts::new(
                        u32::from(u16::from_be_bytes([data[0], data[1]])) * 500,
                    ),
                    torque: RawMotorTorque::from_bytes([data[2], data[3]]).into(),
                    rpm: RawSpeed::from_bytes([data[4], data[5]]).rpm(),
                    // The low two bits are a counter.
                    error: data[6] >> 2,
                }))
            }
            INVERTER_TEMPERATURE_ID => match data {
                [_, _, inverter, _, motor, ..] => Ok(Self::InverterTemperature {
                    motor_temperature: *motor,
                    inverter_temperature: *inverter,
                }),
                _ => Err(Error::BadDlc),
            },
            _ => Err(Error::UnknownFrame),
        }
    }

    /// Builds a driver's frame type, such as embassy-stm32's. `None` for
    /// messages the VCM does not send.
    pub fn to_can<F: embedded_can::Frame>(&self) -> Option<F> {
        let id = embedded_can::StandardId::new(self.id())?;

        F::new(id, self.encode()?.as_slice())
    }

    /// Decodes a driver's frame. Extended and remote frames are not EV-CAN
    /// messages.
    pub fn from_can<F: embedded_can::Frame>(frame: &F) -> Result<Self, Error> {
        match frame.id() {
            embedded_can::Id::Standard(id) if !frame.is_remote_frame() => {
                Self::decode(id.as_raw(), frame.data())
            }
            _ => Err(Error::UnknownFrame),
        }
    }
}

fn with_crc(mut data: [u8; 8]) -> [u8; 8] {
    data[7] = nissan_crc(&data[..7]);
    data
}

#[cfg(test)]
mod tests {
    use super::*;
    use embedded_can::{ExtendedId, Id, StandardId};

    #[test]
    fn torque_request_puts_the_torque_in_the_upper_12_bits() {
        // 100 Nm is 400 steps, 0x190. -10 Nm is -40 steps, 0xfd8.
        for (torque, bytes) in [(100, [0x19, 0x00]), (-10, [0xfd, 0x80]), (0, [0, 0])] {
            let payload = Message::TorqueRequest(TorqueRequest {
                torque: MillinewtonMetres::from_newton_metres(torque),
                counter: 2,
            })
            .encode()
            .unwrap();
            let data = payload.as_slice();

            assert_eq!(data.len(), 8);
            assert_eq!(data[2..4], bytes, "{torque} Nm");
            assert_eq!(data[4], 0x80);
            assert_eq!(data[7], nissan_crc(&data[..7]));
        }
    }

    /// The torque that a request for `torque` arrives as.
    fn torque_received(torque: i32) -> i32 {
        let message = Message::TorqueRequest(TorqueRequest {
            torque: MillinewtonMetres::new(torque),
            counter: 0,
        });
        match Message::decode(TORQUE_REQUEST_ID, message.encode().unwrap().as_slice()) {
            Ok(Message::TorqueRequest(TorqueRequest { torque, .. })) => torque.get(),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn torque_is_rounded_toward_zero() {
        assert_eq!(torque_received(249), 0);
        assert_eq!(torque_received(-249), 0);
        assert_eq!(torque_received(10_499), 10_250);
        assert_eq!(torque_received(-10_499), -10_250);
    }

    /// A torque that does not fit must not wrap to the other direction.
    #[test]
    fn torque_is_limited_to_what_the_message_holds() {
        assert_eq!(torque_received(511_750), 511_750);
        assert_eq!(torque_received(512_000), 511_750);
        assert_eq!(torque_received(i32::MAX), 511_750);
        assert_eq!(torque_received(-512_000), -512_000);
        assert_eq!(torque_received(i32::MIN), -512_000);
    }

    /// What the lower half of byte 3 means is not known.
    #[test]
    fn the_lower_half_of_byte_3_is_not_torque() {
        let mut data = [0x6e, 0x6e, 0x19, 0x0f, 0, 0x44, 0x01, 0];
        data[7] = nissan_crc(&data[..7]);

        assert_eq!(
            Message::decode(TORQUE_REQUEST_ID, &data),
            Ok(Message::TorqueRequest(TorqueRequest {
                torque: MillinewtonMetres::from_newton_metres(100),
                counter: 0
            }))
        );
    }

    #[test]
    fn the_speed_is_in_the_upper_15_bits_of_bytes_4_and_5() {
        for (bytes, rpm) in [
            ([0x00, 0x00], Some(0)),
            // 1000 is 0x3e8, and -1000 is 0x7c18 in 15 bits.
            ([0x07, 0xd0], Some(1_000)),
            ([0xf8, 0x30], Some(-1_000)),
            // The last bit is not part of the speed.
            ([0x07, 0xd1], Some(1_000)),
            ([0x7f, 0xfc], Some(16_382)),
            // Seen while the car is turned on.
            ([0x7f, 0xff], None),
            ([0x7f, 0xfe], None),
            ([0x80, 0x00], None),
        ] {
            let data = [0, 0, 0, 0, bytes[0], bytes[1], 0, 0];
            assert_eq!(
                Message::decode(INVERTER_STATUS_ID, &data),
                Ok(Message::InverterStatus(InverterStatus {
                    dc_link: Millivolts::new(0),
                    torque: MillinewtonMetres::ZERO,
                    rpm,
                    error: 0,
                })),
                "{bytes:02x?}"
            );
        }
    }

    #[test]
    fn torque_request_round_trips() {
        for torque in [-512_000, -10_250, 0, 250, 511_750] {
            for counter in 0..4 {
                let torque = MillinewtonMetres::new(torque);
                let message = Message::TorqueRequest(TorqueRequest { torque, counter });
                let payload = message.encode().unwrap();

                assert_eq!(
                    Message::decode(TORQUE_REQUEST_ID, payload.as_slice()),
                    Ok(message)
                );
            }
        }
    }

    #[test]
    fn torque_request_counter_wraps_at_four() {
        let wrapped = Message::TorqueRequest(TorqueRequest {
            torque: MillinewtonMetres::ZERO,
            counter: 5,
        });
        let payload = wrapped.encode().unwrap();

        assert_eq!(
            Message::decode(TORQUE_REQUEST_ID, payload.as_slice()),
            Ok(Message::TorqueRequest(TorqueRequest {
                torque: MillinewtonMetres::ZERO,
                counter: 1
            }))
        );
    }

    #[test]
    fn torque_request_rejects_a_bad_crc() {
        let payload = Message::TorqueRequest(TorqueRequest {
            torque: MillinewtonMetres::from_newton_metres(100),
            counter: 0,
        })
        .encode()
        .unwrap();
        let mut data = *payload.as_slice().first_chunk::<8>().unwrap();
        data[7] ^= 1;

        assert_eq!(
            Message::decode(TORQUE_REQUEST_ID, &data),
            Err(Error::BadCrc)
        );
    }

    /// The old decoders indexed eight bytes without checking the length,
    /// so a short frame panicked.
    #[test]
    fn short_frames_are_rejected() {
        assert_eq!(
            Message::decode(TORQUE_REQUEST_ID, &[0; 7]),
            Err(Error::BadDlc)
        );
        assert_eq!(
            Message::decode(INVERTER_STATUS_ID, &[0; 3]),
            Err(Error::BadDlc)
        );
        assert_eq!(
            Message::decode(INVERTER_TEMPERATURE_ID, &[0; 4]),
            Err(Error::BadDlc)
        );
    }

    #[test]
    fn inverter_voltage_is_big_endian_in_half_volts() {
        let data = [0x02, 0xd0, 0, 0, 0, 0, 0, 0];

        assert_eq!(
            Message::decode(INVERTER_STATUS_ID, &data),
            Ok(Message::InverterStatus(InverterStatus {
                dc_link: Millivolts::new(360_000),
                torque: MillinewtonMetres::ZERO,
                rpm: Some(0),
                error: 0,
            }))
        );
    }

    #[test]
    fn the_torque_of_the_motor_is_in_the_low_11_bits_of_bytes_2_and_3() {
        for (bytes, millinewton_metres) in [
            // 100 Nm is 200 steps, 0x0c8. -10 Nm is -20 steps, 0x7ec in 11 bits.
            ([0x00, 0xc8], 100_000),
            ([0x07, 0xec], -10_000),
            ([0x03, 0xff], 511_500),
            ([0x04, 0x00], -512_000),
            // The upper bits of byte 2 are not torque.
            ([0xf8, 0xc8], 100_000),
        ] {
            let data = [0, 0, bytes[0], bytes[1], 0, 0, 0, 0];
            assert_eq!(
                Message::decode(INVERTER_STATUS_ID, &data),
                Ok(Message::InverterStatus(InverterStatus {
                    torque: MillinewtonMetres::new(millinewton_metres),
                    rpm: Some(0),
                    ..InverterStatus::default()
                })),
                "{bytes:02x?}"
            );
        }
    }

    #[test]
    fn the_counter_of_the_inverter_is_not_an_error() {
        for (byte, error) in [(0x00, 0), (0x03, 0), (0x04, 1), (0xb0, 0x2c), (0xff, 0x3f)] {
            let data = [0, 0, 0, 0, 0, 0, byte, 0];
            assert_eq!(
                Message::decode(INVERTER_STATUS_ID, &data),
                Ok(Message::InverterStatus(InverterStatus {
                    rpm: Some(0),
                    error,
                    ..InverterStatus::default()
                })),
                "{byte:#04x}"
            );
        }
    }

    #[test]
    fn the_temperatures_are_in_bytes_2_and_4() {
        assert_eq!(
            Message::decode(INVERTER_TEMPERATURE_ID, &[1, 2, 3, 4, 5, 6, 7, 8]),
            Ok(Message::InverterTemperature {
                motor_temperature: 5,
                inverter_temperature: 3,
            })
        );
    }

    #[test]
    fn the_keep_alives_have_their_bytes() {
        let one = Message::VcmKeepalive1 { counter: 3 }.encode().unwrap();
        let two = Message::VcmKeepalive2.encode().unwrap();

        assert_eq!(
            one.as_slice(),
            [0x4e, 0x40, 0x00, 0xaa, 0xc0, 0x00, 0x03, 0x61]
        );
        assert_eq!(two.as_slice(), [0x00, 0x00, 0x06, 0xc0, 0x00, 0x00, 0x00]);
    }

    #[test]
    fn received_messages_do_not_encode() {
        assert!(
            Message::InverterTemperature {
                motor_temperature: 0,
                inverter_temperature: 0
            }
            .encode()
            .is_none()
        );
    }

    /// A driver's frame type.
    #[derive(Debug, Clone, PartialEq, Eq)]
    struct DriverFrame {
        id: Id,
        data: Vec<u8>,
        remote: bool,
    }

    impl embedded_can::Frame for DriverFrame {
        fn new(id: impl Into<Id>, data: &[u8]) -> Option<Self> {
            (data.len() <= 8).then(|| Self {
                id: id.into(),
                data: data.to_vec(),
                remote: false,
            })
        }

        fn new_remote(id: impl Into<Id>, dlc: usize) -> Option<Self> {
            (dlc <= 8).then(|| Self {
                id: id.into(),
                data: vec![0; dlc],
                remote: true,
            })
        }

        fn is_extended(&self) -> bool {
            matches!(self.id, Id::Extended(_))
        }

        fn is_remote_frame(&self) -> bool {
            self.remote
        }

        fn id(&self) -> Id {
            self.id
        }

        fn dlc(&self) -> usize {
            self.data.len()
        }

        fn data(&self) -> &[u8] {
            &self.data
        }
    }

    const REQUEST: Message = Message::TorqueRequest(TorqueRequest {
        torque: MillinewtonMetres::from_newton_metres(100),
        counter: 2,
    });

    #[test]
    fn a_sent_message_becomes_a_frame_of_the_driver() {
        for (message, id) in [
            (REQUEST, 0x1d4),
            (Message::VcmKeepalive1 { counter: 3 }, 0x11a),
            (Message::VcmKeepalive2, 0x50b),
        ] {
            let frame: DriverFrame = message.to_can().unwrap();
            assert_eq!(frame.id, Id::Standard(StandardId::new(id).unwrap()));
            assert_eq!(frame.data, message.encode().unwrap().as_slice());
            assert!(!frame.remote);
        }
        let frame: DriverFrame = REQUEST.to_can().unwrap();
        assert_eq!(Message::from_can(&frame), Ok(REQUEST));

        let received = Message::InverterStatus(InverterStatus::default());
        assert_eq!(received.to_can::<DriverFrame>(), None);
    }

    #[test]
    fn extended_and_remote_frames_are_not_messages() {
        let frame: DriverFrame = REQUEST.to_can().unwrap();
        let extended = DriverFrame {
            id: Id::Extended(ExtendedId::new(0x1d4).unwrap()),
            ..frame.clone()
        };
        let remote = DriverFrame {
            remote: true,
            ..frame
        };
        for frame in [extended, remote] {
            assert_eq!(Message::from_can(&frame), Err(Error::UnknownFrame));
        }
    }

    #[test]
    fn unknown_ids_are_reported() {
        assert_eq!(Message::decode(0x123, &[]), Err(Error::UnknownFrame));
    }
}
