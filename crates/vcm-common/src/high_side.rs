//! The current sense of a VNQ7050AJ, the switch with four high-side outputs.
//!
//! The chip has one sense pin and shows one output on it at a time, chosen
//! with two select pins. [`HighSideSense`] takes the outputs in turn and
//! says what each reading means. The main MCU has one for chip 1 and the
//! supervisor one for chip 2. The figures are on the `vcm-electrical` wiki page
//! under "Current sense".

pub use aphid_can::vcm::Load;
use aphid_can::vcm::{Loads, Pins};
use ecu_core::{Debounce, Duration, Instant, Milliamperes, Millivolts};
use serde::{Deserialize, Serialize};

/// How long after a change of the select pins the reading is used. The
/// filter at the ADC pin settles in about 1 ms. The clock counts whole
/// milliseconds, so a difference of 1 can be less than that.
pub const SETTLE_TIME: Duration = Duration::from_millis(2);
/// How long the sense pin is ignored after an output has switched on,
/// because the inrush current of a lamp or a coil reads as an overload.
/// Not measured yet.
pub const INRUSH_TIME: Duration = Duration::from_millis(200);
/// A reading above this at the ADC pin is the chip's fault signal and not a
/// current.
pub const OVERLOAD_ABOVE: Millivolts = Millivolts::new(2_300);

/// The load current over the current out of the sense pin.
const SENSE_RATIO: u64 = 1_100;
/// The resistance from the point the ADC measures to ground, in ohms.
const SENSE_RESISTOR: u64 = 560;

/// One of the four outputs of the chip, numbered as in its datasheet.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Channel {
    #[default]
    Out0,
    Out1,
    Out2,
    Out3,
}

impl Channel {
    /// The levels of SEL0 and SEL1 that put this output on the sense pin.
    pub const fn select_pins(self) -> (bool, bool) {
        match self {
            Self::Out0 => (false, false),
            Self::Out1 => (true, false),
            Self::Out2 => (false, true),
            Self::Out3 => (true, true),
        }
    }

    const fn next(self) -> Self {
        match self {
            Self::Out0 => Self::Out1,
            Self::Out1 => Self::Out2,
            Self::Out2 => Self::Out3,
            Self::Out3 => Self::Out0,
        }
    }
}

/// A value for each output of the chip.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Channels<T> {
    pub out0: T,
    pub out1: T,
    pub out2: T,
    pub out3: T,
}

impl<T> Channels<T> {
    pub const fn get(&self, channel: Channel) -> &T {
        match channel {
            Channel::Out0 => &self.out0,
            Channel::Out1 => &self.out1,
            Channel::Out2 => &self.out2,
            Channel::Out3 => &self.out3,
        }
    }

    const fn get_mut(&mut self, channel: Channel) -> &mut T {
        match channel {
            Channel::Out0 => &mut self.out0,
            Channel::Out1 => &mut self.out1,
            Channel::Out2 => &mut self.out2,
            Channel::Out3 => &mut self.out3,
        }
    }
}

/// Which outputs of chip 1, at the main MCU, are switched on.
impl From<&Pins> for Channels<bool> {
    fn from(pins: &Pins) -> Self {
        Self {
            out0: pins.stop,
            out1: pins.reverse,
            out2: pins.ev_ctrl,
            out3: pins.fan_ctrl,
        }
    }
}

/// The loads of chip 1, at the main MCU.
impl From<&Channels<Load>> for Loads {
    fn from(loads: &Channels<Load>) -> Self {
        Self {
            stop: loads.out0,
            reverse: loads.out1,
            ev_ctrl: loads.out2,
            fan_ctrl: loads.out3,
        }
    }
}

/// Reads the outputs of one chip in turn, one in each step.
#[derive(Debug, Clone)]
pub struct HighSideSense {
    selected: Channel,
    selected_at: Instant,
    /// True for an output that has been on for [`INRUSH_TIME`].
    steady: Channels<Debounce>,
    loads: Channels<Load>,
}

impl HighSideSense {
    /// Starts with [`Channel::Out0`], which the binary has to select from
    /// `now` on.
    pub const fn new(now: Instant) -> Self {
        let off = Debounce::new(false, INRUSH_TIME, Duration::ZERO);
        Self {
            selected: Channel::Out0,
            selected_at: now,
            steady: Channels {
                out0: off,
                out1: off,
                out2: off,
                out3: off,
            },
            loads: Channels {
                out0: Load::Unknown,
                out1: Load::Unknown,
                out2: Load::Unknown,
                out3: Load::Unknown,
            },
        }
    }

    /// Runs one step and returns the output to select until the next one.
    ///
    /// `on` says which outputs are switched on. `sense` is the voltage at the
    /// ADC pin, sampled for this step, so with the select pins as the last
    /// step returned them.
    pub fn step(&mut self, now: Instant, on: Channels<bool>, sense: Millivolts) -> Channel {
        for channel in [Channel::Out0, Channel::Out1, Channel::Out2, Channel::Out3] {
            let steady = self.steady.get_mut(channel).update(now, *on.get(channel));
            // What was read before the output switched off says nothing about
            // the next time it is on.
            if !steady {
                *self.loads.get_mut(channel) = Load::Unknown;
            }
        }

        if now - self.selected_at >= SETTLE_TIME {
            if self.steady.get(self.selected).output() {
                *self.loads.get_mut(self.selected) = Self::load_at(sense);
            }
            self.selected = self.selected.next();
            self.selected_at = now;
        }
        self.selected
    }

    /// The meaning of a voltage at the ADC pin, for an output that is on.
    fn load_at(sense: Millivolts) -> Load {
        if sense > OVERLOAD_ABOVE {
            return Load::Overload;
        }
        let current = u64::from(sense.get()) * SENSE_RATIO / SENSE_RESISTOR;
        // Always fits: the voltage is at most `OVERLOAD_ABOVE`.
        i32::try_from(current).map_or(Load::Overload, |current| {
            Load::Current(Milliamperes::new(current))
        })
    }

    /// What the last reading of each output said.
    pub const fn loads(&self) -> &Channels<Load> {
        &self.loads
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Channel; 4] = [Channel::Out0, Channel::Out1, Channel::Out2, Channel::Out3];
    const ALL_ON: Channels<bool> = Channels {
        out0: true,
        out1: true,
        out2: true,
        out3: true,
    };

    const fn ms(millis: u32) -> Instant {
        Instant::from_millis(millis)
    }

    const fn mv(millivolts: u32) -> Millivolts {
        Millivolts::new(millivolts)
    }

    /// A chip whose sense pin shows the voltage of the selected output.
    struct Chip {
        sense: HighSideSense,
        selected: Channel,
        on: Channels<bool>,
        volts: Channels<Millivolts>,
    }

    impl Chip {
        fn new(on: Channels<bool>, volts: Channels<Millivolts>) -> Self {
            Self {
                sense: HighSideSense::new(ms(0)),
                selected: Channel::Out0,
                on,
                volts,
            }
        }

        /// Steps every 10 ms from `from` up to and including `to`.
        fn run(&mut self, from: u32, to: u32) {
            for now in (from..=to).step_by(10) {
                let volts = *self.volts.get(self.selected);
                self.selected = self.sense.step(ms(now), self.on, volts);
            }
        }

        fn load(&self, channel: Channel) -> Load {
            *self.sense.loads().get(channel)
        }
    }

    #[test]
    fn the_select_pins_count_in_binary() {
        let pins = ALL.map(Channel::select_pins);

        assert_eq!(
            pins,
            [(false, false), (true, false), (false, true), (true, true)]
        );
    }

    /// The wiki gives about 0.5 V per ampere, and 2.0 V for 4 A.
    #[test]
    fn half_a_volt_is_about_one_ampere() {
        for (sense, amperes) in [(500, 1), (1_000, 2), (2_000, 4)] {
            let Load::Current(current) = HighSideSense::load_at(mv(sense)) else {
                panic!("no current at {sense} mV");
            };
            let expected = amperes * 1_000;
            assert!(
                (current.get() - expected).abs() <= expected / 50,
                "{current:?} at {sense} mV"
            );
        }
        assert_eq!(
            HighSideSense::load_at(mv(0)),
            Load::Current(Milliamperes::new(0))
        );
    }

    #[test]
    fn a_reading_above_2_3_v_is_an_overload() {
        assert!(matches!(
            HighSideSense::load_at(mv(2_300)),
            Load::Current(_)
        ));
        assert_eq!(HighSideSense::load_at(mv(2_301)), Load::Overload);
        assert_eq!(HighSideSense::load_at(mv(u32::MAX)), Load::Overload);
    }

    #[test]
    fn each_output_gets_its_own_reading() {
        let volts = Channels {
            out0: mv(560),
            out1: mv(3_000),
            out2: mv(0),
            out3: mv(1_120),
        };
        let mut chip = Chip::new(ALL_ON, volts);
        chip.run(0, 300);

        let current = |ma| Load::Current(Milliamperes::new(ma));
        assert_eq!(chip.load(Channel::Out0), current(1_100));
        assert_eq!(chip.load(Channel::Out1), Load::Overload);
        assert_eq!(chip.load(Channel::Out2), current(0));
        assert_eq!(chip.load(Channel::Out3), current(2_200));
    }

    #[test]
    fn a_new_overload_is_seen_within_four_steps() {
        for channel in ALL {
            let mut chip = Chip::new(ALL_ON, Channels::default());
            chip.run(0, 300);
            assert_eq!(chip.load(channel), Load::Current(Milliamperes::ZERO));

            *chip.volts.get_mut(channel) = mv(3_000);
            chip.run(310, 340);
            assert_eq!(chip.load(channel), Load::Overload);
        }
    }

    #[test]
    fn a_reading_before_the_filter_has_settled_is_not_used() {
        let mut sense = HighSideSense::new(ms(0));
        // Past the inrush time, with every output at 0 V.
        for now in (0..=400).step_by(10) {
            sense.step(ms(now), ALL_ON, mv(0));
        }
        let loads = *sense.loads();
        let selected = sense.selected;

        assert_eq!(sense.step(ms(401), ALL_ON, mv(3_000)), selected);
        assert_eq!(*sense.loads(), loads);

        // The output stays selected, and is read once the time has passed.
        assert_eq!(sense.step(ms(402), ALL_ON, mv(3_000)), selected.next());
        assert_eq!(*sense.loads().get(selected), Load::Overload);
    }

    #[test]
    fn the_inrush_of_an_output_is_ignored() {
        let volts = Channels {
            out0: mv(3_000),
            ..Channels::default()
        };
        let mut chip = Chip::new(Channels::default(), volts);
        chip.run(0, 990);

        chip.on.out0 = true;
        chip.run(1_000, 1_190);
        assert_eq!(chip.load(Channel::Out0), Load::Unknown);

        // From 200 ms on it counts, at the output's next turn.
        chip.run(1_200, 1_230);
        assert_eq!(chip.load(Channel::Out0), Load::Overload);
    }

    /// One output that switches on does not hide a fault on another.
    #[test]
    fn the_inrush_time_is_for_each_output() {
        let volts = Channels {
            out0: mv(560),
            out1: mv(3_000),
            ..Channels::default()
        };
        let mut chip = Chip::new(ALL_ON, volts);
        chip.on.out0 = false;
        chip.run(0, 290);
        chip.on.out0 = true;
        chip.run(300, 340);

        assert_eq!(chip.load(Channel::Out0), Load::Unknown);
        assert_eq!(chip.load(Channel::Out1), Load::Overload);
    }

    #[test]
    fn an_output_that_switches_off_is_unknown_at_once() {
        let volts = Channels {
            out2: mv(3_000),
            ..Channels::default()
        };
        let mut chip = Chip::new(ALL_ON, volts);
        chip.run(0, 300);
        assert_eq!(chip.load(Channel::Out2), Load::Overload);

        chip.on.out2 = false;
        chip.run(310, 310);
        assert_eq!(chip.load(Channel::Out2), Load::Unknown);
        chip.run(320, 600);
        assert_eq!(chip.load(Channel::Out2), Load::Unknown);
    }
}
