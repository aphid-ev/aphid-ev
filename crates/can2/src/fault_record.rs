//! A fault in the log of the VCM.

use crate::{Bms, BmsReason, FaultCode, TripStatus};
use ecu_core::{Distance, Duration, Speed};

/// A fault that the VCM has stored, with what the car did when it latched.
///
/// The VCM stores an entry as the words of [`FaultRecord::to_words`], and sends
/// them one at a time. Each is a big-endian `u32`:
///
/// | Word | Content |
/// | --- | --- |
/// | 0 | Number of the entry, from 1 |
/// | 1 | Code of the fault in the first byte. Node ID of the BMS in bits 7 to 4 of the second and its reason in bits 3 to 0, 0 for none. Speed in the last two, 0.1 km/h per bit, `0xffff` while it is not known |
/// | 2 | Number of the wake |
/// | 3 | Time since the wake in ms |
/// | 4 | Odometer in metres, `0xffffffff` while it is not known |
///
/// The layout is the same in every version of the firmware, because a new
/// version reads what an old one has stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FaultRecord {
    /// One more than that of the entry before it, from 1.
    pub number: u32,
    pub code: FaultCode,
    /// As in [`FaultReport::bms`](crate::FaultReport::bms).
    pub bms: Option<(Bms, BmsReason)>,
    /// `None` when it was not known.
    pub speed: Option<Speed>,
    /// Goes up by one each time the VCM starts.
    pub wake: u32,
    pub since_wake: Duration,
    /// `None` when it was not known.
    pub odometer: Option<Distance>,
}

impl FaultRecord {
    /// The number of words.
    pub const WORDS: usize = 5;
    const UNKNOWN_SPEED: u16 = u16::MAX;

    pub fn to_words(&self) -> [u32; Self::WORDS] {
        let [speed_high, speed_low] = self
            .speed
            .map_or(Self::UNKNOWN_SPEED, Speed::as_deci_kmh)
            .to_be_bytes();
        let bms = BmsReason::encode(self.bms);

        [
            self.number,
            u32::from_be_bytes([self.code.get(), bms, speed_high, speed_low]),
            self.wake,
            self.since_wake.as_millis(),
            TripStatus::encode_odometer(self.odometer),
        ]
    }

    /// `None` when the words are no entry.
    pub fn from_words(words: [u32; Self::WORDS]) -> Option<Self> {
        let [number, fault, wake, since_wake, odometer] = words;
        let [code, bms, speed_high, speed_low] = fault.to_be_bytes();
        if number == 0 || code == 0 {
            return None;
        }
        let code = FaultCode::from(code);
        let speed = u16::from_be_bytes([speed_high, speed_low]);

        Some(Self {
            number,
            code,
            bms: BmsReason::decode(code, bms),
            speed: (speed != Self::UNKNOWN_SPEED).then_some(Speed::from_deci_kmh(speed)),
            wake,
            since_wake: Duration::from_millis(since_wake),
            odometer: TripStatus::decode_odometer(odometer),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Fault, TripReason};

    const RECORD: FaultRecord = FaultRecord {
        number: 300,
        code: FaultCode::Known(Fault::BmsTrip),
        bms: Some((Bms::Rear, BmsReason::Trip(TripReason::CurrentHigh))),
        speed: Some(Speed::from_deci_kmh(513)),
        wake: 77,
        since_wake: Duration::from_millis(65_536),
        odometer: Some(Distance::from_metres(84_000_123)),
    };
    const NOT_KNOWN: FaultRecord = FaultRecord {
        code: FaultCode::Unknown(200),
        bms: None,
        speed: None,
        odometer: None,
        ..RECORD
    };

    /// An entry that is stored has to be readable for good, so these words never
    /// change.
    #[test]
    fn a_record_has_these_words_both_ways() {
        let trip = 0x1920_0000 | (TripReason::CurrentHigh as u32) << 16;
        for (record, words) in [
            (RECORD, [300, trip | 513, 77, 65_536, 84_000_123]),
            (NOT_KNOWN, [300, 0xc800_ffff, 77, 65_536, 0xffff_ffff]),
        ] {
            assert_eq!(record.to_words(), words);
            assert_eq!(FaultRecord::from_words(words), Some(record));
        }
    }

    #[test]
    fn words_without_a_number_or_a_code_are_no_record() {
        let words = RECORD.to_words();
        for index in [0, 1] {
            let mut words = words;
            words[index] = 0;
            assert_eq!(FaultRecord::from_words(words), None);
        }
    }
}
