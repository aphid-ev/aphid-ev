//! The step function does not panic, whatever it is given.

use aphid_can::Message;
use display_control::demo::Demo;
use display_control::{Display, Inputs};
use ecu_core::{Application, Distance, Instant, Power, Speed};
use proptest::prelude::*;

/// A vehicle or trip status with any content that decodes.
fn message() -> impl Strategy<Value = (Message, aphid_can::AliveCounter)> {
    let id = prop_oneof![
        Just(aphid_can::VEHICLE_STATUS_ID),
        Just(aphid_can::TRIP_STATUS_ID)
    ];
    let state = (0u8..4, 0u8..3).prop_map(|(state, direction)| state << 4 | direction << 2);
    let charge = prop_oneof![0u8..=200, Just(0xff)];
    (id, any::<[u8; 4]>(), charge, state, 0u8..16).prop_map(
        |(id, [a, b, c, d], charge, state, counter)| {
            let counter = aphid_can::AliveCounter::new(counter);
            let message = if id == aphid_can::VEHICLE_STATUS_ID {
                Message::VehicleStatus(aphid_can::VehicleStatus {
                    speed: Speed::from_deci_kmh(u16::from_be_bytes([a, b])),
                    state_of_charge: aphid_can::StateOfCharge::from_half_percent(charge),
                    state: aphid_can::VehicleState::try_from(state >> 4).unwrap(),
                    direction: aphid_can::Direction::try_from(state >> 2 & 3).unwrap(),
                })
            } else {
                Message::TripStatus(aphid_can::TripStatus {
                    power: Power::from_decawatts(i16::from_be_bytes([a, b])),
                    odometer: (c > 0)
                        .then_some(Distance::from_metres(u32::from_be_bytes([a, b, c, d]))),
                })
            };
            (message, counter)
        },
    )
}

proptest! {
    /// Arbitrary messages at arbitrary times, the clock's wrap included.
    #[test]
    fn step_does_not_panic(
        wake: u32,
        steps in proptest::collection::vec(
            (any::<u32>(), any::<bool>(), proptest::collection::vec(message(), 0..3)),
            1..200,
        ),
    ) {
        let mut display = Display::new(Instant::from_millis(wake));
        for (now, turn_signal, messages) in steps {
            let mut inputs = Inputs { turn_signal, ..Inputs::default() };
            for (message, counter) in messages {
                inputs.receive(message, counter);
            }
            display.step(Instant::from_millis(now), &inputs, &());
        }
    }

    /// The demo runs in the firmware, so it must not panic either.
    #[test]
    fn the_demo_does_not_panic(
        start: u32,
        steps in proptest::collection::vec(any::<u32>(), 1..200),
    ) {
        let mut demo = Demo::new(Instant::from_millis(start));
        for now in steps {
            demo.turn_signal(Instant::from_millis(now));
            for frame in demo.frames(Instant::from_millis(now)) {
                prop_assert!(Message::decode(frame.id, &frame.data).is_ok());
            }
        }
    }
}
