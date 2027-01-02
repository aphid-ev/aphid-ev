//! The live data of the VCM: what its main MCU reads, decides and sets. It is for
//! the manager, and no other unit uses it.
//!
//! The VCM always sends these messages. Each is a [`Message`](crate::Message),
//! with [`Message::VcmState`](crate::Message::VcmState) as the first.

use crate::field::{Bits, Entry, Format, Named, Reading};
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

impl TryFrom<u8> for MainState {
    type Error = Error;

    fn try_from(value: u8) -> Result<Self, Error> {
        Self::from_repr(value).ok_or(Error::BadValue)
    }
}

impl Named for MainState {
    /// For use on its own, as in a table.
    fn name(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::On => "On",
            Self::Ready => "Ready",
            Self::Drive => "Drive",
            Self::Charge => "Charge",
            Self::Fault => "Fault",
        }
    }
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

impl TryFrom<u8> for ContactorStep {
    type Error = Error;

    fn try_from(value: u8) -> Result<Self, Error> {
        Self::from_repr(value).ok_or(Error::BadValue)
    }
}

impl Named for ContactorStep {
    /// For use on its own, as in a table.
    fn name(self) -> &'static str {
        match self {
            Self::Waking => "Waking",
            Self::Open => "Open",
            Self::Enabling => "Enabling",
            Self::CheckingPositives => "Checking positives",
            Self::OpeningNegatives => "Opening negatives",
            Self::CheckingNegatives => "Checking negatives",
            Self::OpeningPositives => "Opening positives",
            Self::ClosingRear => "Closing rear",
            Self::Precharging => "Precharging",
            Self::ClosingFront => "Closing front",
            Self::OpeningPrecharge => "Opening precharge",
            Self::Closed => "Closed",
            Self::Unloading => "Unloading",
            Self::Opening => "Opening",
            Self::Fault => "Fault",
        }
    }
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

impl Named for InletLock {
    /// What the motor does now, and not where the lock is.
    fn name(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Lock => "Locking",
            Self::Unlock => "Unlocking",
        }
    }
}

/// The inputs and the outputs that are on or off, and the states.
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
    const FIELDS: &'static [Entry<Self>] = &[
        Entry {
            name: "State",
            description: "The operating state of the VCM.",
            bits: Bits::within(4, 7, 4),
            format: Format::codes::<MainState>(),
            reading: |state| state.state.into(),
        },
        Entry {
            name: "Direction",
            description: "The direction that the VCM has selected.",
            bits: Bits::within(4, 3, 2),
            format: Format::codes::<Direction>(),
            reading: |state| state.direction.into(),
        },
        Entry {
            name: "Contactor sequence",
            description: "The step that the contactors are at.",
            bits: Bits::bytes(5, 1),
            format: Format::codes::<ContactorStep>(),
            reading: |state| state.contactors.into(),
        },
        Entry {
            name: "Key in RUN",
            description: "The contact of the ignition switch.",
            bits: Bits::bit(1, 0),
            format: Format::CLOSED,
            reading: |state| Reading::closed(state.switches.ign),
        },
        Entry {
            name: "Key in START",
            description: "The contact of the ignition switch.",
            bits: Bits::bit(1, 1),
            format: Format::CLOSED,
            reading: |state| Reading::closed(state.switches.crank),
        },
        Entry {
            name: "Brake switch 1",
            description: "Closed while the brake pedal is pressed.",
            bits: Bits::bit(1, 2),
            format: Format::CLOSED,
            reading: |state| Reading::closed(state.switches.brake1),
        },
        Entry {
            name: "Brake switch 2",
            description: "Closed while the brake pedal is pressed. Its feed is behind the EV relay.",
            bits: Bits::bit(1, 3),
            format: Format::CLOSED,
            reading: |state| Reading::closed(state.switches.brake2),
        },
        Entry {
            name: "Gear switch D1",
            description: "Closed with the gear lever toward D.",
            bits: Bits::bit(1, 4),
            format: Format::CLOSED,
            reading: |state| Reading::closed(state.switches.d1),
        },
        Entry {
            name: "Gear switch D2",
            description: "Open with the gear lever toward D.",
            bits: Bits::bit(1, 5),
            format: Format::CLOSED,
            reading: |state| Reading::closed(state.switches.d2),
        },
        Entry {
            name: "Gear switch R1",
            description: "Closed with the gear lever toward R.",
            bits: Bits::bit(1, 6),
            format: Format::CLOSED,
            reading: |state| Reading::closed(state.switches.r1),
        },
        Entry {
            name: "Gear switch R2",
            description: "Open with the gear lever toward R.",
            bits: Bits::bit(1, 7),
            format: Format::CLOSED,
            reading: |state| Reading::closed(state.switches.r2),
        },
        Entry {
            name: "Pedal home switch",
            description: "Closed while the accelerator pedal is at its rest stop.",
            bits: Bits::bit(0, 0),
            format: Format::CLOSED_WHEN_LOW,
            reading: |state| Reading::closed(state.switches.is_pedal_home()),
        },
        Entry {
            name: "Parking brake switch",
            description: "Closed while the parking brake is on.",
            bits: Bits::bit(0, 1),
            format: Format::CLOSED,
            reading: |state| Reading::closed(state.switches.park_brake),
        },
        Entry {
            name: "Interlock loop",
            description: "The high voltage interlock. It has to be closed to drive.",
            bits: Bits::bit(0, 2),
            format: Format::CLOSED,
            reading: |state| Reading::closed(state.switches.interlock),
        },
        Entry {
            name: "Inlet lock switch",
            description: "Closed while the charge plug is locked.",
            bits: Bits::bit(0, 3),
            format: Format::CLOSED_WHEN_LOW,
            reading: |state| Reading::closed(!state.switches.lock_fb),
        },
        Entry {
            name: "Charge stop button",
            description: "Closed while the button at the charge inlet is pressed.",
            bits: Bits::bit(0, 4),
            format: Format::CLOSED_WHEN_LOW,
            reading: |state| Reading::closed(!state.switches.chg_stop),
        },
        Entry {
            name: "Keep alive",
            description: "Holds the supply of the VCM on after the key or the charge cable is gone.",
            bits: Bits::bit(3, 0),
            format: Format::ON,
            reading: |state| Reading::on(state.pins.keep_alive),
        },
        Entry {
            name: "Stop lamps",
            description: "The output to the stop lamps.",
            bits: Bits::bit(3, 1),
            format: Format::ON,
            reading: |state| Reading::on(state.pins.stop),
        },
        Entry {
            name: "Reverse lamp",
            description: "The output to the reverse lamp.",
            bits: Bits::bit(3, 2),
            format: Format::ON,
            reading: |state| Reading::on(state.pins.reverse),
        },
        Entry {
            name: "DC/DC enable",
            description: "Lets the DC/DC converter charge the 12 V battery.",
            bits: Bits::bit(3, 3),
            format: Format::ON,
            reading: |state| Reading::on(state.pins.dcdc_en),
        },
        Entry {
            name: "EV relay",
            description: "Feeds the inverter, the charger and the coolant pump.",
            bits: Bits::bit(3, 4),
            format: Format::ON,
            reading: |state| Reading::on(state.pins.ev_ctrl),
        },
        Entry {
            name: "Fan relay",
            description: "Feeds the fan of the radiator.",
            bits: Bits::bit(3, 5),
            format: Format::ON,
            reading: |state| Reading::on(state.pins.fan_ctrl),
        },
        Entry {
            name: "Inlet lock motor",
            description: "What the motor that locks the charge plug does.",
            bits: Bits::within(3, 7, 6),
            format: Format::Codes(|code| {
                InletLock::from_pins(code & 1 != 0, code & 2 != 0).map(InletLock::name)
            }),
            reading: |state| state.pins.inlet_lock.into(),
        },
        Entry {
            name: "Red inlet LED",
            description: "The red LED at the charge inlet.",
            bits: Bits::bit(2, 0),
            format: Format::ON,
            reading: |state| Reading::on(state.pins.led_red),
        },
        Entry {
            name: "Green inlet LED",
            description: "The green LED at the charge inlet.",
            bits: Bits::bit(2, 1),
            format: Format::ON,
            reading: |state| Reading::on(state.pins.led_grn),
        },
    ];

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
            state: MainState::try_from(states >> 4)?,
            direction: Direction::try_from(states >> 2 & 0x03)?,
            contactors: ContactorStep::try_from(contactors)?,
        })
    }
}

/// How the car moves, and the torque that the VCM asks for.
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
    const FIELDS: &'static [Entry<Self>] = &[
        Entry {
            name: "Motor speed",
            description: "Positive forward. Unknown while the inverter gives no valid one.",
            bits: Bits::bytes(0, 2),
            format: Format::signed("1 rpm", &[(0x8000, "Unknown")]),
            reading: |motion| {
                let rpm = motion.motor_rpm.map(|rpm| Reading::number(rpm, 0, "rpm"));
                rpm.into()
            },
        },
        Entry {
            name: "Speed of the car",
            description: "Without a direction.",
            bits: Bits::bytes(2, 2),
            format: Format::number("0.1 km/h", &[(0xffff, "Unknown")]),
            reading: |motion| motion.speed.into(),
        },
        Entry {
            name: "Torque request",
            description: "What the VCM asks of the inverter. Positive forward.",
            bits: Bits::bytes(4, 2),
            format: Format::signed("0.05 Nm", &[]),
            reading: // The step of the frame has two decimals in Nm.
            |motion| Reading::number(motion.torque.get() / 10, 2, "Nm"),
        },
    ];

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
    const FIELDS: &'static [Entry<Self>] = &[
        Entry {
            name: "Accelerator signal 1",
            description: "As the main MCU measures it. It rises with the pedal.",
            bits: Bits::of_bytes(0, 2, 15, 4),
            format: Format::number("0.002 V", &[]),
            reading: |accelerator| accelerator.voltages.signal1.into(),
        },
        Entry {
            name: "Accelerator signal 2",
            description: "As the main MCU measures it. It falls as signal 1 rises.",
            bits: Bits::of_bytes(1, 2, 11, 0),
            format: Format::number("0.002 V", &[]),
            reading: |accelerator| accelerator.voltages.signal2.into(),
        },
        Entry {
            name: "Accelerator supply",
            description: "The supply of the sensor, as the main MCU measures it.",
            bits: Bits::of_bytes(3, 2, 15, 4),
            format: Format::number("0.002 V", &[]),
            reading: |accelerator| accelerator.voltages.supply.into(),
        },
        Entry {
            name: "Pedal position",
            description: "From 0 % at rest to 100 %. Unknown while the signals are not plausible.",
            bits: Bits::of_bytes(4, 2, 11, 0),
            format: Format::number("0.1 %", &[(0xfff, "Unknown")]),
            reading: |accelerator| accelerator.position.into(),
        },
    ];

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

impl TryFrom<u8> for SupervisorMode {
    type Error = Error;

    fn try_from(value: u8) -> Result<Self, Error> {
        Self::from_repr(value).ok_or(Error::BadValue)
    }
}

impl Named for SupervisorMode {
    /// For use on its own, as in a table.
    fn name(self) -> &'static str {
        match self {
            Self::Init => "Starting",
            Self::Active => "Active",
            Self::Stopping => "Stopping",
            Self::Fault => "Fault",
        }
    }
}

/// What the supervisor last told the main MCU.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Supervisor {
    pub voltages: AcceleratorVoltages,
    pub mode: SupervisorMode,
    pub interlock: bool,
    pub safe_power: bool,
}

impl Supervisor {
    /// The mode in the frame of a supervisor that is silent.
    const SILENT: u8 = 0x0f;
}

/// `None` is a supervisor that is silent.
impl Content for Option<Supervisor> {
    const FIELDS: &'static [Entry<Self>] = &[
        Entry {
            name: "State",
            description: "What the supervisor does. Silent when the main MCU gets no valid message from it, and the other fields are then unknown.",
            bits: Bits::within(4, 3, 0),
            format: Format::Codes(|code| match code {
                Supervisor::SILENT => Some("Silent"),
                code => SupervisorMode::from_repr(code).map(SupervisorMode::name),
            }),
            reading: |supervisor| {
                let mode = supervisor.map(|supervisor| supervisor.mode.name());
                Reading::Text(mode.unwrap_or("Silent"))
            },
        },
        Entry {
            name: "Interlock loop",
            description: "The high voltage interlock, as the supervisor reads it.",
            bits: Bits::bit(5, 1),
            format: Format::CLOSED,
            reading: |supervisor| supervisor.map(|it| Reading::closed(it.interlock)).into(),
        },
        Entry {
            name: "Contactor supply",
            description: "Whether the supervisor switches the supply of the contactor coils on.",
            bits: Bits::bit(5, 0),
            format: Format::ON,
            reading: |supervisor| supervisor.map(|it| Reading::on(it.safe_power)).into(),
        },
        Entry {
            name: "Accelerator signal 1",
            description: "As the supervisor measures it. It rises with the pedal.",
            bits: Bits::of_bytes(0, 2, 15, 4),
            format: Format::number("0.002 V", &[]),
            reading: |supervisor| supervisor.map(|it| it.voltages.signal1).into(),
        },
        Entry {
            name: "Accelerator signal 2",
            description: "As the supervisor measures it. It falls as signal 1 rises.",
            bits: Bits::of_bytes(1, 2, 11, 0),
            format: Format::number("0.002 V", &[]),
            reading: |supervisor| supervisor.map(|it| it.voltages.signal2).into(),
        },
        Entry {
            name: "Accelerator supply",
            description: "The supply of the sensor, as the supervisor measures it.",
            bits: Bits::of_bytes(3, 2, 15, 4),
            format: Format::number("0.002 V", &[]),
            reading: |supervisor| supervisor.map(|it| it.voltages.supply).into(),
        },
    ];

    fn to_bytes(self) -> [u8; 6] {
        let Some(supervisor) = self else {
            return pack_12_bits([0, 0, 0, u16::from(Supervisor::SILENT) << 8]);
        };
        let [signal1, signal2, supply] = supervisor.voltages.to_fields();
        let states = (supervisor.mode as u16) << 8
            | pack_flags([supervisor.safe_power, supervisor.interlock]);
        pack_12_bits([signal1, signal2, supply, states])
    }

    fn from_bytes(data: [u8; 6]) -> Result<Self, Error> {
        let [signal1, signal2, supply, states] = unpack_12_bits(data);
        let [mode, flags] = states.to_be_bytes();
        if mode == Supervisor::SILENT {
            return Ok(None);
        }
        let [safe_power, interlock] = unpack_flags(flags.into());
        Ok(Some(Supervisor {
            voltages: AcceleratorVoltages::from_fields([signal1, signal2, supply]),
            mode: SupervisorMode::try_from(mode)?,
            interlock,
            safe_power,
        }))
    }
}

/// The other voltages that the main MCU measures, each in two bytes of 1 mV, at
/// most 65.5 V.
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
    const FIELDS: &'static [Entry<Self>] = &[
        Entry {
            name: "12 V supply",
            description: "The supply of the VCM, after its protection.",
            bits: Bits::bytes(0, 2),
            format: Format::number("0.001 V", &[]),
            reading: |voltages| voltages.b_plus.into(),
        },
        Entry {
            name: "Contactor supply",
            description: "The supply of the contactor coils, after the switch of the supervisor.",
            bits: Bits::bytes(2, 2),
            format: Format::number("0.001 V", &[]),
            reading: |voltages| voltages.safe_power.into(),
        },
        Entry {
            name: "Proximity pilot",
            description: "At the pin of the MCU. It is lower with a charge cable.",
            bits: Bits::bytes(4, 2),
            format: Format::number("0.001 V", &[]),
            reading: |voltages| voltages.proximity.into(),
        },
    ];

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

impl From<Load> for Reading {
    fn from(load: Load) -> Self {
        match load {
            Load::Unknown => Self::Unknown,
            // The step has two decimals in A.
            Load::Current(current) => Self::number(current.get() / 10, 2, "A"),
            Load::Overload => Self::Text("Overload"),
        }
    }
}

/// What the high-side outputs of the main MCU carry.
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
    const FIELDS: &'static [Entry<Self>] = &[
        Entry {
            name: "Stop lamps",
            description: "The load current. Unknown while the output is off.",
            bits: Bits::bytes(0, 1),
            format: Format::number("0.02 A", &[(0xfe, "Overload"), (0xff, "Unknown")]),
            reading: |loads| loads.stop.into(),
        },
        Entry {
            name: "Reverse lamp",
            description: "The load current. Unknown while the output is off.",
            bits: Bits::bytes(1, 1),
            format: Format::number("0.02 A", &[(0xfe, "Overload"), (0xff, "Unknown")]),
            reading: |loads| loads.reverse.into(),
        },
        Entry {
            name: "EV relay",
            description: "The load current. Unknown while the output is off.",
            bits: Bits::bytes(2, 1),
            format: Format::number("0.02 A", &[(0xfe, "Overload"), (0xff, "Unknown")]),
            reading: |loads| loads.ev_ctrl.into(),
        },
        Entry {
            name: "Fan relay",
            description: "The load current. Unknown while the output is off.",
            bits: Bits::bytes(3, 1),
            format: Format::number("0.02 A", &[(0xfe, "Overload"), (0xff, "Unknown")]),
            reading: |loads| loads.fan_ctrl.into(),
        },
    ];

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
