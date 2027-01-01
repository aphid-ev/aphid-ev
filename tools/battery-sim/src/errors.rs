//! What goes wrong in a run: errors of the measurements, and faults that
//! last for a time.

use aphid_can::Bms;
use bms_control::inputs::BOARDS;

use crate::random::Random;

/// The error of one kind of measurement. Zero by default.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ChannelError {
    /// Added to the value, in its unit.
    pub offset: f64,
    /// Added to the gain: 0.05 reads 5 % too high.
    pub gain: f64,
    /// The standard deviation of the noise, new for every value.
    pub noise: f64,
}

impl ChannelError {
    /// What the measurement of `value` gives.
    pub fn measure(&self, value: f64, random: &mut Random) -> f64 {
        let noise = if self.noise == 0.0 {
            0.0
        } else {
            self.noise * random.normal()
        };
        value * (1.0 + self.gain) + self.offset + noise
    }
}

/// Something that is broken for a time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    /// Every message on Aphid-CAN is lost.
    BusSilent,
    /// The cell board with this index, from 0, does not answer.
    BoardSilent { bms: Bms, board: usize },
    /// A lead of the shunt is broken, so the amplifier clips.
    ShuntLead(Bms),
    /// The BMS has no supply. It starts again when the fault ends.
    Down(Bms),
}

/// A [`Fault`] from one time to another, in seconds since the start of the
/// run.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TimedFault {
    pub fault: Fault,
    pub from: f64,
    pub to: f64,
}

/// Every error in a run. None by default.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Errors {
    /// Of the shunt in the front and the rear pack with its amplifier, in A
    /// for each millisecond.
    pub currents: [ChannelError; 2],
    /// In V.
    pub cells: ChannelError,
    /// In °C.
    pub temperatures: ChannelError,
    /// The part of the messages on Aphid-CAN that is lost, from 0 to 1.
    pub lost_messages: f64,
    /// The part of the readings of a cell board that is lost, from 0 to 1.
    pub lost_readings: f64,
    pub faults: Vec<TimedFault>,
}

impl Errors {
    fn is_active(&self, seconds: f64, wanted: Fault) -> bool {
        self.faults
            .iter()
            .any(|timed| timed.fault == wanted && (timed.from..timed.to).contains(&seconds))
    }

    pub fn is_bus_silent(&self, seconds: f64) -> bool {
        self.is_active(seconds, Fault::BusSilent)
    }

    pub fn is_down(&self, seconds: f64, bms: Bms) -> bool {
        self.is_active(seconds, Fault::Down(bms))
    }

    pub fn is_shunt_lead_broken(&self, seconds: f64, bms: Bms) -> bool {
        self.is_active(seconds, Fault::ShuntLead(bms))
    }

    /// Of the shunt that `bms` measures with.
    pub fn current(&self, bms: Bms) -> &ChannelError {
        let [front, rear] = &self.currents;
        match bms {
            Bms::Front => front,
            Bms::Rear => rear,
        }
    }

    /// Which cell boards of `bms` answer.
    pub fn boards(&self, seconds: f64, bms: Bms) -> [bool; BOARDS] {
        std::array::from_fn(|board| !self.is_active(seconds, Fault::BoardSilent { bms, board }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_measurement_has_the_gain_the_offset_and_the_noise() {
        let mut random = Random::new(1, 0);
        assert_eq!(ChannelError::default().measure(3.7, &mut random), 3.7);

        let error = ChannelError {
            offset: 0.5,
            gain: 0.05,
            noise: 0.0,
        };
        assert!((error.measure(100.0, &mut random) - 105.5).abs() < 1e-9);

        let noisy = ChannelError {
            noise: 1.0,
            ..ChannelError::default()
        };
        assert_ne!(
            noisy.measure(0.0, &mut random),
            noisy.measure(0.0, &mut random)
        );
    }

    #[test]
    fn a_fault_lasts_from_its_start_to_its_end() {
        let errors = Errors {
            faults: vec![TimedFault {
                fault: Fault::BoardSilent {
                    bms: Bms::Rear,
                    board: 2,
                },
                from: 1.0,
                to: 2.0,
            }],
            ..Errors::default()
        };

        assert_eq!(errors.boards(0.99, Bms::Rear), [true; BOARDS]);
        assert_eq!(
            errors.boards(1.0, Bms::Rear),
            [true, true, false, true, true, true]
        );
        assert_eq!(errors.boards(1.0, Bms::Front), [true; BOARDS]);
        assert_eq!(errors.boards(2.0, Bms::Rear), [true; BOARDS]);
        assert!(!errors.is_bus_silent(1.5));
    }
}
