//! A car whose state is set by hand.

use aphid_can::{
    AliveCounter, Direction, Message, StateOfCharge, TRIP_STATUS_PERIOD_MS, TripStatus,
    VEHICLE_STATUS_PERIOD_MS, VehicleState, VehicleStatus,
};
use display_control::demo::Frame;
use ecu_core::{Distance, Instant, Power, Speed};

/// What the simulated VCM sends.
#[derive(Debug, Clone)]
pub struct Manual {
    pub status: VehicleStatus,
    pub trip: TripStatus,
    /// Whether the VCM's frames reach the display.
    pub connected: bool,
    /// The level of the lead to the turn signal lamp, which does not come
    /// over the bus. In the car the flasher relay switches it on and off.
    pub turn_signal: bool,
    counter: AliveCounter,
}

impl Default for Manual {
    fn default() -> Self {
        Self {
            status: VehicleStatus {
                speed: Speed::from_deci_kmh(500),
                state_of_charge: StateOfCharge::from_half_percent(160),
                state: VehicleState::Ready,
                direction: Direction::Drive,
            },
            trip: TripStatus {
                power: Power::from_decawatts(1_000),
                odometer: Some(Distance::from_kilometres(61_234)),
            },
            connected: true,
            turn_signal: false,
            counter: AliveCounter::default(),
        }
    }
}

impl Manual {
    /// The frames that are due at `now`, which has to be a multiple of the
    /// 10 ms step.
    pub fn frames(&mut self, now: Instant) -> Vec<Frame> {
        let due = |period| self.connected && now.as_millis().is_multiple_of(period);
        let mut messages = Vec::new();
        if due(VEHICLE_STATUS_PERIOD_MS) {
            // The slower message is due only together with this one, so one
            // counter advances for both.
            self.counter = self.counter.next();
            messages.push(Message::VehicleStatus(self.status));
        }
        if due(TRIP_STATUS_PERIOD_MS) {
            messages.push(Message::TripStatus(self.trip));
        }

        messages
            .into_iter()
            .map(|message| Frame {
                id: message.id(),
                data: message.encode(self.counter),
            })
            .collect()
    }
}
