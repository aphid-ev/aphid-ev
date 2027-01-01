//! The live data of the VCM: what its main MCU reads, decides and sets. It is for
//! the manager, and no other unit uses it.
//!
//! The VCM always sends these messages. Each is a [`Message`](crate::Message),
//! with [`Message::VcmState`](crate::Message::VcmState) as the first.

use crate::{Content, Direction, Error};
use ecu_core::{Fraction, Milliamperes, MillinewtonMetres, Millivolts, Speed};
use strum::FromRepr;

/// The flags from bit 0 on.
fn pack_flags<const N: usize>(flags: [bool; N]) -> u16 {
    const { assert!(N <= 16) }
    flags
        .into_iter()
        .rev()
        .fold(0, |bits, flag| bits << 1 | u16::from(flag))
}

fn unpack_flags<const N: usize>(bits: u16) -> [bool; N] {
    const { assert!(N <= 16) }
    core::array::from_fn(|bit| bits >> bit & 1 != 0)
}

/// Four numbers of 12 bits, the first in the high bits.
fn pack_12_bits(numbers: [u16; 4]) -> [u8; 6] {
    let bits = numbers
        .into_iter()
        .fold(0, |bits, number| bits << 12 | u64::from(number & 0x0fff));
    let [_, _, bytes @ ..] = bits.to_be_bytes();
    bytes
}

fn unpack_12_bits([a, b, c, d, e, f]: [u8; 6]) -> [u16; 4] {
    let bits = u64::from_be_bytes([0, 0, a, b, c, d, e, f]);
    // The mask makes each number fit.
    [36, 24, 12, 0].map(|shift| (bits >> shift & 0x0fff) as u16)
}

/// The main application's operating state, from the `vcm` wiki page.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, FromRepr)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(
    feature = "postcard",
    derive(postcard::experimental::max_size::MaxSize)
)]
#[repr(u8)]
pub enum MainState {
    #[default]
    Off = 0,
    On = 1,
    Ready = 2,
    Drive = 3,
    Charge = 4,
    Fault = 5,
}

/// The step that the contactor sequence of the VCM is at, in the order of the
/// `contactors` wiki page.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, FromRepr)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[repr(u8)]
pub enum ContactorStep {
    /// Both BMS controllers start and are checked.
    #[default]
    Waking = 0,
    Open = 1,
    /// The supervisor has been asked for safe power.
    Enabling = 2,
    CheckingPositives = 3,
    OpeningNegatives = 4,
    CheckingNegatives = 5,
    OpeningPositives = 6,
    ClosingRear = 7,
    Precharging = 8,
    ClosingFront = 9,
    OpeningPrecharge = 10,
    /// The car may take current.
    Closed = 11,
    /// Still closed, with the torque and the charge current at zero.
    Unloading = 12,
    Opening = 13,
    /// Open until the next key cycle.
    Fault = 14,
}

/// The level of each switch input at the MCU pin, true for high.
///
/// The 12 V inputs read high while their switch is closed. ACCEL HOME, LOCK FB
/// and CHG STOP are switches to ground with pull-ups, so they read low while
/// closed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Switches {
    /// The key in RUN.
    pub ign: bool,
    /// The key in START.
    pub crank: bool,
    pub brake1: bool,
    pub brake2: bool,
    /// The gear lever's pair toward D; D2 is the normally closed switch.
    pub d1: bool,
    pub d2: bool,
    /// The gear lever's pair toward R; R2 is the normally closed switch.
    pub r1: bool,
    pub r2: bool,
    /// Low while the accelerator pedal is at its rest stop.
    pub pedal_home: bool,
    pub park_brake: bool,
    /// High while the HV interlock loop is closed.
    pub interlock: bool,
    pub lock_fb: bool,
    pub chg_stop: bool,
}

impl Switches {
    /// Bit 0 is the first one.
    fn to_bits(self) -> u16 {
        let Self {
            ign,
            crank,
            brake1,
            brake2,
            d1,
            d2,
            r1,
            r2,
            pedal_home,
            park_brake,
            interlock,
            lock_fb,
            chg_stop,
        } = self;
        pack_flags([
            ign, crank, brake1, brake2, d1, d2, r1, r2, pedal_home, park_brake, interlock, lock_fb,
            chg_stop,
        ])
    }

    fn from_bits(bits: u16) -> Self {
        let [
            ign,
            crank,
            brake1,
            brake2,
            d1,
            d2,
            r1,
            r2,
            pedal_home,
            park_brake,
            interlock,
            lock_fb,
            chg_stop,
        ] = unpack_flags(bits);
        Self {
            ign,
            crank,
            brake1,
            brake2,
            d1,
            d2,
            r1,
            r2,
            pedal_home,
            park_brake,
            interlock,
            lock_fb,
            chg_stop,
        }
    }

    /// The brake is applied when either switch is closed, also while they
    /// disagree.
    pub const fn is_brake_applied(&self) -> bool {
        self.brake1 || self.brake2
    }

    /// The home switch of the accelerator pedal is closed.
    pub const fn is_pedal_home(&self) -> bool {
        !self.pedal_home
    }
}

/// The level of each output pin, true for on. The inlet lock's two pins
/// are set through [`InletLock`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Pins {
    /// Holds the buck converter on after the key or the cable is gone.
    pub keep_alive: bool,
    pub stop: bool,
    pub reverse: bool,
    pub dcdc_en: bool,
    pub ev_ctrl: bool,
    pub fan_ctrl: bool,
    pub inlet_lock: InletLock,
    pub led_red: bool,
    pub led_grn: bool,
}

impl Pins {
    /// Bit 0 is the first one.
    fn to_bits(self) -> u16 {
        let Self {
            keep_alive,
            stop,
            reverse,
            dcdc_en,
            ev_ctrl,
            fan_ctrl,
            inlet_lock,
            led_red,
            led_grn,
        } = self;
        let (lock_a, lock_b) = inlet_lock.pins();
        pack_flags([
            keep_alive, stop, reverse, dcdc_en, ev_ctrl, fan_ctrl, lock_a, lock_b, led_red, led_grn,
        ])
    }

    fn from_bits(bits: u16) -> Result<Self, Error> {
        let [
            keep_alive,
            stop,
            reverse,
            dcdc_en,
            ev_ctrl,
            fan_ctrl,
            lock_a,
            lock_b,
            led_red,
            led_grn,
        ] = unpack_flags(bits);
        Ok(Self {
            keep_alive,
            stop,
            reverse,
            dcdc_en,
            ev_ctrl,
            fan_ctrl,
            inlet_lock: InletLock::from_pins(lock_a, lock_b).ok_or(Error::BadValue)?,
            led_red,
            led_grn,
        })
    }
}

/// The drive of the inlet lock motor. The motor sits across LOCK A and
/// LOCK B of an H-bridge, which reverses the polarity to lock and unlock.
/// Both pins on at once is not a drive, so the pins have no field each.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum InletLock {
    /// Both pins off.
    #[default]
    Off,
    /// LOCK A on, LOCK B off.
    Lock,
    /// LOCK B on, LOCK A off.
    Unlock,
}

impl InletLock {
    /// The levels of LOCK A and LOCK B.
    pub const fn pins(self) -> (bool, bool) {
        match self {
            Self::Off => (false, false),
            Self::Lock => (true, false),
            Self::Unlock => (false, true),
        }
    }

    /// `None` for both pins on.
    const fn from_pins(lock_a: bool, lock_b: bool) -> Option<Self> {
        match (lock_a, lock_b) {
            (false, false) => Some(Self::Off),
            (true, false) => Some(Self::Lock),
            (false, true) => Some(Self::Unlock),
            (true, true) => None,
        }
    }
}

/// The inputs and the outputs that are on or off, and the states.
///
/// | Byte | Content |
/// | --- | --- |
/// | 0 to 1 | [`Switches`], the first one in bit 0 |
/// | 2 to 3 | [`Pins`], the first one in bit 0, with LOCK A and LOCK B for the inlet lock |
/// | 4 | [`MainState`] in bits 7 to 4, [`Direction`] in bits 3 to 2 |
/// | 5 | [`ContactorStep`] |
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct State {
    pub switches: Switches,
    pub pins: Pins,
    pub state: MainState,
    /// The direction that the VCM has selected.
    pub direction: Direction,
    pub contactors: ContactorStep,
}

impl Content for State {
    fn to_bytes(self) -> [u8; 6] {
        let [a, b] = self.switches.to_bits().to_be_bytes();
        let [c, d] = self.pins.to_bits().to_be_bytes();
        let states = (self.state as u8) << 4 | (self.direction as u8) << 2;

        [a, b, c, d, states, self.contactors as u8]
    }

    fn from_bytes([a, b, c, d, states, contactors]: [u8; 6]) -> Result<Self, Error> {
        Ok(Self {
            switches: Switches::from_bits(u16::from_be_bytes([a, b])),
            pins: Pins::from_bits(u16::from_be_bytes([c, d]))?,
            state: MainState::from_repr(states >> 4).ok_or(Error::BadValue)?,
            direction: Direction::try_from(states >> 2 & 0x03)?,
            contactors: ContactorStep::from_repr(contactors).ok_or(Error::BadValue)?,
        })
    }
}

/// How the car moves, and the torque that the VCM asks for.
///
/// | Byte | Content |
/// | --- | --- |
/// | 0 to 1 | Speed of the motor, signed, 1 rpm per bit, `0x8000` while it is not known |
/// | 2 to 3 | Speed of the car, 0.1 km/h per bit, `0xffff` while it is not known |
/// | 4 to 5 | Torque request, signed, 0.05 Nm per bit |
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Motion {
    /// Positive forward. `None` while the inverter gives no valid one.
    pub motor_rpm: Option<i16>,
    /// Without a direction.
    pub speed: Option<Speed>,
    /// Positive forward.
    pub torque: MillinewtonMetres,
}

impl Motion {
    const UNKNOWN_RPM: i16 = i16::MIN;
    const UNKNOWN_SPEED: u16 = u16::MAX;
    /// In mNm.
    const TORQUE_STEP: i32 = 50;

    pub(crate) fn encode_speed(speed: Option<Speed>) -> [u8; 2] {
        speed
            .map_or(Self::UNKNOWN_SPEED, Speed::as_deci_kmh)
            .to_be_bytes()
    }

    pub(crate) fn decode_speed(bytes: [u8; 2]) -> Option<Speed> {
        let speed = u16::from_be_bytes(bytes);
        (speed != Self::UNKNOWN_SPEED).then_some(Speed::from_deci_kmh(speed))
    }
}

impl Content for Motion {
    /// The torque stops at the ends of its field, 1638 Nm.
    fn to_bytes(self) -> [u8; 6] {
        let [a, b] = self.motor_rpm.unwrap_or(Self::UNKNOWN_RPM).to_be_bytes();
        let [c, d] = Self::encode_speed(self.speed);
        let torque = self.torque.get() / Self::TORQUE_STEP;
        let end = if torque < 0 { i16::MIN } else { i16::MAX };
        let [e, f] = i16::try_from(torque).unwrap_or(end).to_be_bytes();

        [a, b, c, d, e, f]
    }

    fn from_bytes([a, b, c, d, e, f]: [u8; 6]) -> Result<Self, Error> {
        let motor_rpm = i16::from_be_bytes([a, b]);
        let torque = i32::from(i16::from_be_bytes([e, f]));

        Ok(Self {
            motor_rpm: (motor_rpm != Self::UNKNOWN_RPM).then_some(motor_rpm),
            speed: Self::decode_speed([c, d]),
            torque: MillinewtonMetres::new(torque * Self::TORQUE_STEP),
        })
    }
}

/// The voltages at the sensor of the accelerator, as one of the two MCUs
/// measures them. In a frame each has 12 bits of 2 mV, at most 8.19 V.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct AcceleratorVoltages {
    /// Rises with the pedal.
    pub signal1: Millivolts,
    /// Falls as `signal1` rises.
    pub signal2: Millivolts,
    pub supply: Millivolts,
}

impl AcceleratorVoltages {
    /// In mV.
    const STEP: u32 = 2;

    fn to_fields(self) -> [u16; 3] {
        [self.signal1, self.signal2, self.supply].map(|voltage| {
            u16::try_from(voltage.get() / Self::STEP)
                .unwrap_or(u16::MAX)
                .min(0x0fff)
        })
    }

    fn from_fields(fields: [u16; 3]) -> Self {
        let [signal1, signal2, supply] =
            fields.map(|field| Millivolts::new(u32::from(field) * Self::STEP));
        Self {
            signal1,
            signal2,
            supply,
        }
    }
}

/// The accelerator as the main MCU sees it.
///
/// | Bits, from the first | Content |
/// | --- | --- |
/// | 36 | [`AcceleratorVoltages`] in the order of its fields |
/// | 12 | Position, 0.1 % per bit, `0xfff` while it is not known |
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Accelerator {
    pub voltages: AcceleratorVoltages,
    /// From zero at rest to one at full. `None` while the signals are not
    /// plausible.
    pub position: Option<Fraction>,
}

impl Accelerator {
    const UNKNOWN_POSITION: u16 = 0x0fff;
    /// In hundredths of a percent.
    const POSITION_STEP: u16 = 10;
}

impl Content for Accelerator {
    fn to_bytes(self) -> [u8; 6] {
        let [signal1, signal2, supply] = self.voltages.to_fields();
        let position = self.position.map_or(Self::UNKNOWN_POSITION, |position| {
            position.min(Fraction::ONE).as_hundredths_of_percent() / Self::POSITION_STEP
        });
        pack_12_bits([signal1, signal2, supply, position])
    }

    fn from_bytes(data: [u8; 6]) -> Result<Self, Error> {
        let [signal1, signal2, supply, position] = unpack_12_bits(data);
        let position = match position {
            Self::UNKNOWN_POSITION => None,
            tenths @ 0..=1_000 => Some(Fraction::from_hundredths_of_percent(
                tenths * Self::POSITION_STEP,
            )),
            _ => return Err(Error::BadValue),
        };
        Ok(Self {
            voltages: AcceleratorVoltages::from_fields([signal1, signal2, supply]),
            position,
        })
    }
}

/// What the supervisor does. Its fault is in the
/// [`FaultStatus`](crate::FaultStatus).
#[derive(Debug, Clone, Copy, PartialEq, Eq, FromRepr)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[repr(u8)]
pub enum SupervisorMode {
    Init = 0,
    Active = 1,
    /// It has asked the main application to stop the car.
    Stopping = 2,
    /// It has cut safe power.
    Fault = 3,
}

/// What the supervisor last told the main MCU.
///
/// | Bits, from the first | Content |
/// | --- | --- |
/// | 36 | [`AcceleratorVoltages`] in the order of its fields |
/// | 4 | [`SupervisorMode`], 15 while the main MCU gets no valid message from it |
/// | 6 | Reserved |
/// | 1 | The interlock loop is closed |
/// | 1 | The supervisor switches safe power on |
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Supervisor {
    pub voltages: AcceleratorVoltages,
    pub mode: SupervisorMode,
    pub interlock: bool,
    pub safe_power: bool,
}

/// `None` is a supervisor that is silent.
impl Content for Option<Supervisor> {
    fn to_bytes(self) -> [u8; 6] {
        let Some(supervisor) = self else {
            return pack_12_bits([0, 0, 0, 0x0f00]);
        };
        let [signal1, signal2, supply] = supervisor.voltages.to_fields();
        let states = (supervisor.mode as u16) << 8
            | pack_flags([supervisor.safe_power, supervisor.interlock]);
        pack_12_bits([signal1, signal2, supply, states])
    }

    fn from_bytes(data: [u8; 6]) -> Result<Self, Error> {
        let [signal1, signal2, supply, states] = unpack_12_bits(data);
        let [mode, flags] = states.to_be_bytes();
        if mode == 0x0f {
            return Ok(None);
        }
        let [safe_power, interlock] = unpack_flags(flags.into());
        Ok(Some(Supervisor {
            voltages: AcceleratorVoltages::from_fields([signal1, signal2, supply]),
            mode: SupervisorMode::from_repr(mode).ok_or(Error::BadValue)?,
            interlock,
            safe_power,
        }))
    }
}

/// The other voltages that the main MCU measures, each in two bytes of 1 mV, at
/// most 65.5 V. In the order of the fields.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Voltages {
    /// The protected 12 V supply of the VCM.
    pub b_plus: Millivolts,
    /// The supply of the contactor coils, after the switch of the supervisor.
    pub safe_power: Millivolts,
    /// The proximity pilot at the ADC pin. It is lower with a charge cable.
    pub proximity: Millivolts,
}

impl Content for Voltages {
    fn to_bytes(self) -> [u8; 6] {
        let [[a, b], [c, d], [e, f]] =
            [self.b_plus, self.safe_power, self.proximity].map(|voltage| {
                u16::try_from(voltage.get())
                    .unwrap_or(u16::MAX)
                    .to_be_bytes()
            });
        [a, b, c, d, e, f]
    }

    fn from_bytes([a, b, c, d, e, f]: [u8; 6]) -> Result<Self, Error> {
        let [b_plus, safe_power, proximity] = [[a, b], [c, d], [e, f]]
            .map(|bytes| Millivolts::new(u32::from(u16::from_be_bytes(bytes))));
        Ok(Self {
            b_plus,
            safe_power,
            proximity,
        })
    }
}

/// What the current sense of a high-side switch last said about an output.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Load {
    /// The output is off, has just switched on, or has not been read yet.
    #[default]
    Unknown,
    /// The load current. Only a rough figure for a small load: at 50 mA it
    /// can be wrong by 60 %.
    Current(Milliamperes),
    /// The chip limits the current or has shut the output down.
    Overload,
}

impl Load {
    const OVERLOAD: u8 = 0xfe;
    const UNKNOWN: u8 = 0xff;
    /// In mA.
    const STEP: i32 = 20;

    /// The current stops at 5.06 A. The VCM reads an overload from 4.5 A on.
    fn to_byte(self) -> u8 {
        match self {
            Self::Unknown => Self::UNKNOWN,
            Self::Overload => Self::OVERLOAD,
            Self::Current(current) => {
                let steps = (current.get() / Self::STEP).clamp(0, i32::from(Self::OVERLOAD) - 1);
                u8::try_from(steps).unwrap_or(Self::UNKNOWN)
            }
        }
    }
}

impl From<u8> for Load {
    fn from(byte: u8) -> Self {
        match byte {
            Self::UNKNOWN => Self::Unknown,
            Self::OVERLOAD => Self::Overload,
            steps => Self::Current(Milliamperes::new(i32::from(steps) * Self::STEP)),
        }
    }
}

/// What the high-side outputs of the main MCU carry.
///
/// | Byte | Content |
/// | --- | --- |
/// | 0 to 3 | [`Load`] in the order of the fields, 20 mA per bit, `0xfe` for an overload, `0xff` while it is not known |
/// | 4 to 5 | Reserved |
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Loads {
    pub stop: Load,
    pub reverse: Load,
    /// The EV relay.
    pub ev_ctrl: Load,
    /// The fan relay.
    pub fan_ctrl: Load,
}

impl Content for Loads {
    fn to_bytes(self) -> [u8; 6] {
        let [a, b, c, d] =
            [self.stop, self.reverse, self.ev_ctrl, self.fan_ctrl].map(Load::to_byte);
        [a, b, c, d, 0, 0]
    }

    fn from_bytes([stop, reverse, ev_ctrl, fan_ctrl, _, _]: [u8; 6]) -> Result<Self, Error> {
        Ok(Self {
            stop: stop.into(),
            reverse: reverse.into(),
            ev_ctrl: ev_ctrl.into(),
            fan_ctrl: fan_ctrl.into(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::sealed;
    use crate::{AliveCounter, Message};

    const fn mv(millivolts: u32) -> Millivolts {
        Millivolts::new(millivolts)
    }

    const VOLTAGES: AcceleratorVoltages = AcceleratorVoltages {
        signal1: mv(1_500),
        signal2: mv(3_500),
        supply: mv(5_000),
    };

    fn state() -> State {
        State {
            switches: Switches {
                ign: true,
                brake1: true,
                d2: true,
                r2: true,
                interlock: true,
                ..Switches::default()
            },
            pins: Pins {
                keep_alive: true,
                stop: true,
                ev_ctrl: true,
                fan_ctrl: true,
                inlet_lock: InletLock::Unlock,
                led_grn: true,
                ..Pins::default()
            },
            state: MainState::Drive,
            direction: Direction::Reverse,
            contactors: ContactorStep::Closed,
        }
    }

    fn round_trip(message: Message) -> Message {
        let data = message.encode(AliveCounter::default());
        Message::decode(message.id(), &data).unwrap().0
    }

    /// The bytes and the CRC come from a separate implementation in Python.
    #[test]
    fn the_messages_have_these_bytes_both_ways() {
        let supervisor = Supervisor {
            voltages: VOLTAGES,
            mode: SupervisorMode::Stopping,
            interlock: true,
            safe_power: true,
        };
        let messages = [
            (
                Message::VcmState(state()),
                0x630,
                [0x04, 0xa5, 0x02, 0xb3, 0x38, 0x0b, 0x01, 0xb8],
            ),
            (
                Message::VcmMotion(Motion {
                    motor_rpm: Some(-3_756),
                    speed: Some(Speed::from_kmh(50)),
                    torque: MillinewtonMetres::new(-40_250),
                }),
                0x631,
                [0xf1, 0x54, 0x01, 0xf4, 0xfc, 0xdb, 0x02, 0x3c],
            ),
            (
                Message::VcmAccelerator(Accelerator {
                    voltages: VOLTAGES,
                    position: Some(Fraction::from_hundredths_of_percent(4_270)),
                }),
                0x632,
                [0x2e, 0xe6, 0xd6, 0x9c, 0x41, 0xab, 0x03, 0xb2],
            ),
            (
                Message::VcmSupervisor(Some(supervisor)),
                0x633,
                [0x2e, 0xe6, 0xd6, 0x9c, 0x42, 0x03, 0x04, 0xc1],
            ),
            (
                Message::VcmSupervisor(None),
                0x633,
                [0x00, 0x00, 0x00, 0x00, 0x0f, 0x00, 0x05, 0xbb],
            ),
            (
                Message::VcmVoltages(Voltages {
                    b_plus: mv(13_800),
                    safe_power: mv(13_650),
                    proximity: mv(1_600),
                }),
                0x634,
                [0x35, 0xe8, 0x35, 0x52, 0x06, 0x40, 0x06, 0xd0],
            ),
            (
                Message::VcmLoads(Loads {
                    stop: Load::Current(Milliamperes::new(3_500)),
                    reverse: Load::Unknown,
                    ev_ctrl: Load::Current(Milliamperes::new(160)),
                    fan_ctrl: Load::Overload,
                }),
                0x635,
                [0xaf, 0xff, 0x08, 0xfe, 0x00, 0x00, 0x07, 0x5d],
            ),
        ];
        for (count, (message, id, data)) in (1..).zip(messages) {
            let counter = AliveCounter::new(count);
            assert_eq!(message.id(), id);
            assert_eq!(message.encode(counter), data, "{message:?}");
            assert_eq!(Message::decode(id, &data), Ok((message, counter)));
        }
    }

    /// Each flag has a bit of its own, in the order of the fields.
    #[test]
    fn every_flag_has_its_bit() {
        for bit in 0..13 {
            assert_eq!(Switches::from_bits(1 << bit).to_bits(), 1 << bit);
        }
        for bit in 0..10 {
            assert_eq!(Pins::from_bits(1 << bit).unwrap().to_bits(), 1 << bit);
        }
        assert!(Switches::from_bits(1 << 10).interlock);
        assert!(Switches::from_bits(1 << 12).chg_stop);
        assert_eq!(Pins::from_bits(1 << 6).unwrap().inlet_lock, InletLock::Lock);
    }

    #[test]
    fn the_inlet_lock_drives_at_most_one_pin() {
        for (lock, pins) in [
            (InletLock::Off, (false, false)),
            (InletLock::Lock, (true, false)),
            (InletLock::Unlock, (false, true)),
        ] {
            assert_eq!(lock.pins(), pins);
            assert_eq!(InletLock::from_pins(pins.0, pins.1), Some(lock));
        }
        assert_eq!(InletLock::from_pins(true, true), None);
        assert_eq!(InletLock::default(), InletLock::Off);
    }

    #[test]
    fn what_is_not_known_stays_unknown() {
        for message in [
            Message::VcmMotion(Motion::default()),
            Message::VcmAccelerator(Accelerator::default()),
            Message::VcmSupervisor(None),
            Message::VcmLoads(Loads::default()),
        ] {
            assert_eq!(round_trip(message), message);
        }
        assert_eq!(Motion::default().speed, None);
        assert_eq!(Accelerator::default().position, None);
        assert_eq!(Loads::default().stop, Load::Unknown);
    }

    #[test]
    fn a_value_beyond_its_field_stops_at_the_end() {
        let high = AcceleratorVoltages {
            signal1: mv(u32::MAX),
            signal2: mv(8_191),
            supply: mv(8_190),
        };
        let accelerator = Message::VcmAccelerator(Accelerator {
            voltages: high,
            position: Some(Fraction::from_percent(300)),
        });
        let end = Message::VcmAccelerator(Accelerator {
            voltages: AcceleratorVoltages {
                signal1: mv(8_190),
                signal2: mv(8_190),
                supply: mv(8_190),
            },
            position: Some(Fraction::ONE),
        });
        assert_eq!(round_trip(accelerator), end);

        for (torque, end) in [(i32::MAX, 1_638_350), (i32::MIN, -1_638_400)] {
            let motion = |torque| {
                Message::VcmMotion(Motion {
                    torque: MillinewtonMetres::new(torque),
                    ..Motion::default()
                })
            };
            assert_eq!(round_trip(motion(torque)), motion(end));
        }

        for (current, end) in [(i32::MAX, 5_060), (4_518, 4_500), (-1, 0)] {
            let load = Load::Current(Milliamperes::new(current));
            assert_eq!(
                Load::from(load.to_byte()),
                Load::Current(Milliamperes::new(end))
            );
        }
    }

    #[test]
    fn values_that_are_not_possible_are_rejected() {
        for (id, content) in [
            // Both pins of the lock, the states 6 and 15, direction 3 and
            // step 15 of the contactors.
            (0x630, [0, 0, 0, 0xc0, 0, 0, 0]),
            (0x630, [0, 0, 0, 0, 0x60, 0, 0]),
            (0x630, [0, 0, 0, 0, 0xf0, 0, 0]),
            (0x630, [0, 0, 0, 0, 0x0c, 0, 0]),
            (0x630, [0, 0, 0, 0, 0, 15, 0]),
            // A position of 100.1 %, and mode 4 of the supervisor.
            (0x632, [0, 0, 0, 0, 0x03, 0xe9, 0]),
            (0x633, [0, 0, 0, 0, 0x04, 0, 0]),
        ] {
            assert_eq!(
                Message::decode(id, &sealed(id, content)),
                Err(Error::BadValue),
                "{content:?}"
            );
        }
    }

    /// The codes are written out here, so that a change of one fails.
    #[test]
    fn the_states_have_these_codes() {
        for (code, state) in [
            (0, MainState::Off),
            (1, MainState::On),
            (2, MainState::Ready),
            (3, MainState::Drive),
            (4, MainState::Charge),
            (5, MainState::Fault),
        ] {
            assert_eq!(state as u8, code);
        }
        for (code, mode) in [
            (0, SupervisorMode::Init),
            (1, SupervisorMode::Active),
            (2, SupervisorMode::Stopping),
            (3, SupervisorMode::Fault),
        ] {
            assert_eq!(mode as u8, code);
        }
        for (code, step) in [
            (0, ContactorStep::Waking),
            (1, ContactorStep::Open),
            (2, ContactorStep::Enabling),
            (3, ContactorStep::CheckingPositives),
            (4, ContactorStep::OpeningNegatives),
            (5, ContactorStep::CheckingNegatives),
            (6, ContactorStep::OpeningPositives),
            (7, ContactorStep::ClosingRear),
            (8, ContactorStep::Precharging),
            (9, ContactorStep::ClosingFront),
            (10, ContactorStep::OpeningPrecharge),
            (11, ContactorStep::Closed),
            (12, ContactorStep::Unloading),
            (13, ContactorStep::Opening),
            (14, ContactorStep::Fault),
        ] {
            assert_eq!(step as u8, code);
        }
    }
}
