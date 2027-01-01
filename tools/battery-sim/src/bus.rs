//! Aphid-CAN between the simulated units. Every message goes through the encoder
//! and the decoder of `aphid-can`.

use std::collections::BTreeMap;

use aphid_can::{AliveCounter, Message, Numbered};

use crate::random::Random;

#[derive(Debug, Clone, Copy)]
struct Frame {
    id: u16,
    data: [u8; 8],
}

/// The alive counters of one sender, one for each kind of message.
#[derive(Debug, Clone, Default)]
pub struct Sender(BTreeMap<u16, AliveCounter>);

impl Sender {
    /// Sends `message` on `bus`.
    pub fn send(&mut self, bus: &mut Bus, message: Message) {
        let id = message.id();
        let counter = self.0.entry(id).or_default();
        *counter = counter.next();
        bus.sent.push(Frame {
            id,
            data: message.encode(*counter),
        });
    }
}

/// The frames that were sent in this step. They arrive in the next one.
#[derive(Debug, Clone)]
pub struct Bus {
    sent: Vec<Frame>,
    random: Random,
}

impl Bus {
    pub const fn new(random: Random) -> Self {
        Self {
            sent: Vec::new(),
            random,
        }
    }

    /// The messages that arrive now. Each is lost with the probability
    /// `lost`, and then no unit receives it.
    ///
    /// # Panics
    ///
    /// When a frame does not decode, which is a fault in `aphid-can`.
    pub fn deliver(&mut self, lost: f64) -> Vec<Numbered<Message>> {
        let random = &mut self.random;
        self.sent
            .drain(..)
            .filter(|_| !random.chance(lost))
            .map(|frame| {
                let (message, counter) = Message::decode(frame.id, &frame.data)
                    .expect("a frame from the encoder decodes");
                Numbered { message, counter }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aphid_can::{Bms, BmsMeasurements, BmsStatus, StringCurrent};

    #[test]
    fn a_message_arrives_once_with_a_counter_for_its_kind() {
        let mut bus = Bus::new(Random::new(1, 0));
        let mut sender = Sender::default();
        let measurements = Message::BmsMeasurements(
            Bms::Front,
            BmsMeasurements {
                current: StringCurrent::from_deciamperes(-7),
                ..BmsMeasurements::default()
            },
        );
        let status = Message::BmsStatus(Bms::Front, BmsStatus::default());
        for message in [measurements, status, measurements] {
            sender.send(&mut bus, message);
        }

        let expected =
            [(measurements, 1), (status, 1), (measurements, 2)].map(|(message, count)| Numbered {
                message,
                counter: AliveCounter::new(count),
            });
        assert_eq!(bus.deliver(0.0), expected);
        assert_eq!(bus.deliver(0.0), []);
    }

    #[test]
    fn the_given_part_of_the_messages_is_lost() {
        let mut bus = Bus::new(Random::new(1, 0));
        let mut sender = Sender::default();
        let status = Message::BmsStatus(Bms::Rear, BmsStatus::default());
        for (lost, expected) in [(0.0, 1_000..1_001), (0.2, 750..850), (1.0, 0..1)] {
            for _ in 0..1_000 {
                sender.send(&mut bus, status);
            }
            let arrived = bus.deliver(lost).len();
            assert!(expected.contains(&arrived), "{lost}: {arrived}");
        }
    }
}
