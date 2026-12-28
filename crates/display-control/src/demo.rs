//! Messages from a car that does not exist, for a display without a CAN
//! bus.
//!
//! The demo runs through a script and starts over: ready, a drive in which
//! the bus goes silent for two seconds, reverse, and a charge. The turn
//! signal flashes while the car slows down.

use can2::{
    AliveCounter, Direction, ENERGY_STATUS_PERIOD_MS, EnergyStatus, Message, Power, Speed,
    StateOfCharge, VEHICLE_STATUS_PERIOD_MS, VehicleState, VehicleStatus,
};
use ecu_core::{Duration, Instant, Timeout};

/// An encoded CAN2 frame, as it would arrive from the bus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Frame {
    pub id: u16,
    pub data: [u8; 8],
}

/// The VCM of the demo.
#[derive(Debug, Clone)]
pub struct Demo {
    started: Instant,
    vehicle: Sender,
    energy: Sender,
    /// Driven since the start, in 0.1 km/h times milliseconds.
    distance: u32,
}

impl Demo {
    /// Units of `distance` in a metre.
    const METRE: u32 = 36_000;
    /// Where `distance` starts over, which is where the message does.
    const DISTANCE_WRAP: u32 = Self::METRE * (1 << 16);
    /// The period of the turn signals, for 86 flashes in a minute.
    const FLASH_MS: u32 = 700;

    /// A demo that begins its script at `now`.
    pub const fn new(now: Instant) -> Self {
        Self {
            started: now,
            vehicle: Sender::new(now, VEHICLE_STATUS_PERIOD_MS),
            energy: Sender::new(now, ENERGY_STATUS_PERIOD_MS),
            distance: 0,
        }
    }

    /// The frames that are due at `now`. Call it at every step.
    pub fn frames(&mut self, now: Instant) -> impl Iterator<Item = Frame> + use<> {
        let car = Car::at(now - self.started);
        let status = self.vehicle.due(now).map(|counter| {
            let driven = u32::from(car.speed.as_deci_kmh()) * VEHICLE_STATUS_PERIOD_MS;
            self.distance = (self.distance + driven) % Self::DISTANCE_WRAP;
            let message = Message::VehicleStatus(VehicleStatus {
                speed: car.speed,
                distance: u16::try_from(self.distance / Self::METRE).unwrap_or(0),
                state_of_charge: Some(car.charge),
                state: car.leg.state,
                direction: car.leg.direction,
            });
            Frame::new(message, counter)
        });
        let energy = self.energy.due(now).map(|counter| {
            let power = Power::from_decawatts(car.leg.decawatts);
            Frame::new(Message::EnergyStatus(EnergyStatus { power }), counter)
        });

        [status, energy]
            .into_iter()
            .flatten()
            .filter(move |_| !car.leg.silent)
    }

    /// The level of the lead to the turn signal lamp at `now`. The demo
    /// switches it on and off, as the flasher relay does in the car.
    pub fn turn_signal(&self, now: Instant) -> bool {
        let lit = now.as_millis() % Self::FLASH_MS < Self::FLASH_MS / 2;
        Car::at(now - self.started).leg.turning && lit
    }
}

impl Frame {
    fn new(message: Message, counter: AliveCounter) -> Self {
        Self {
            id: message.id(),
            data: message.encode(counter),
        }
    }
}

/// The period and the alive counter of one kind of message.
#[derive(Debug, Clone)]
struct Sender {
    period: Timeout,
    counter: AliveCounter,
}

impl Sender {
    const fn new(now: Instant, period_ms: u32) -> Self {
        Self {
            period: Timeout::started(now, Duration::from_millis(period_ms)),
            counter: AliveCounter::new(0),
        }
    }

    /// The counter to send with, if a message is due.
    fn due(&mut self, now: Instant) -> Option<AliveCounter> {
        self.period.is_expired(now).then(|| {
            self.period.restart(now);
            self.counter = self.counter.next();
            self.counter
        })
    }
}

/// A part of the script. Speed and charge change evenly from the first
/// value to the second.
#[derive(Debug, Clone, Copy)]
struct Leg {
    millis: u32,
    state: VehicleState,
    direction: Direction,
    deci_kmh: (u16, u16),
    half_percent: (u16, u16),
    decawatts: i16,
    /// The bus is cut, but the car goes on.
    silent: bool,
    /// The turn signal is on.
    turning: bool,
}

impl Leg {
    const PARKED: Self = Self {
        millis: 2_000,
        state: VehicleState::Standby,
        direction: Direction::Neutral,
        deci_kmh: (0, 0),
        half_percent: (160, 160),
        decawatts: 20,
        silent: false,
        turning: false,
    };

    const SCRIPT: [Self; 9] = [
        Self::PARKED,
        Self {
            state: VehicleState::Ready,
            ..Self::PARKED
        },
        Self::drive(12_000, (0, 1_000), (160, 156), 3_000),
        Self {
            silent: true,
            ..Self::drive(2_000, (1_000, 1_000), (156, 155), 1_500)
        },
        Self::drive(4_000, (1_000, 1_000), (155, 154), 1_500),
        Self {
            turning: true,
            ..Self::drive(8_000, (1_000, 0), (154, 155), -1_500)
        },
        Self::reverse((0, 80)),
        Self::reverse((80, 0)),
        Self {
            millis: 6_000,
            state: VehicleState::Charging,
            half_percent: (155, 160),
            decawatts: -660,
            ..Self::PARKED
        },
    ];

    const fn drive(
        millis: u32,
        deci_kmh: (u16, u16),
        half_percent: (u16, u16),
        decawatts: i16,
    ) -> Self {
        Self {
            millis,
            state: VehicleState::Ready,
            direction: Direction::Drive,
            deci_kmh,
            half_percent,
            decawatts,
            silent: false,
            turning: false,
        }
    }

    const fn reverse(deci_kmh: (u16, u16)) -> Self {
        Self {
            direction: Direction::Reverse,
            ..Self::drive(2_000, deci_kmh, (155, 155), 200)
        }
    }

    /// The value `elapsed` milliseconds into this leg.
    fn between(&self, (from, to): (u16, u16), elapsed: u32) -> u16 {
        let way = u32::from(from.abs_diff(to)) * elapsed / self.millis.max(1);
        let way = u16::try_from(way).unwrap_or(u16::MAX);
        if to > from {
            from.saturating_add(way)
        } else {
            from.saturating_sub(way)
        }
    }
}

/// The car at one moment of the script.
#[derive(Debug, Clone, Copy)]
struct Car {
    leg: Leg,
    speed: Speed,
    charge: StateOfCharge,
}

impl Car {
    fn at(elapsed: Duration) -> Self {
        let script: u32 = Leg::SCRIPT.iter().map(|leg| leg.millis).sum();
        let mut elapsed = elapsed.as_millis() % script.max(1);
        let mut current = Leg::PARKED;
        for leg in Leg::SCRIPT {
            current = leg;
            if elapsed < leg.millis {
                break;
            }
            elapsed -= leg.millis;
        }

        Self {
            leg: current,
            speed: Speed::from_deci_kmh(current.between(current.deci_kmh, elapsed)),
            charge: u8::try_from(current.between(current.half_percent, elapsed))
                .ok()
                .and_then(StateOfCharge::from_half_percent)
                .unwrap_or(StateOfCharge::EMPTY),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Display, Distance, Inputs, NeedleSpeed, Outputs, View};
    use ecu_core::Application;

    /// The time and what the display makes of every 10 ms step over two
    /// rounds.
    fn outputs() -> Vec<(u32, Outputs)> {
        let start = Instant::from_millis(u32::MAX - 5_000);
        let mut demo = Demo::new(start);
        let mut display = Display::new(start, Some(Distance::ZERO));
        (0..80_000)
            .step_by(10)
            .map(|millis| {
                let now = start + Duration::from_millis(millis);
                let mut inputs = Inputs {
                    turn_signal: demo.turn_signal(now),
                    ..Inputs::default()
                };
                for frame in demo.frames(now) {
                    let (message, counter) = Message::decode(frame.id, &frame.data).unwrap();
                    inputs.receive(message, counter);
                }
                (millis, display.step(now, &inputs, &()))
            })
            .collect()
    }

    fn run() -> Vec<(u32, View)> {
        let outputs = outputs().into_iter();
        outputs
            .map(|(millis, outputs)| (millis, outputs.view))
            .collect()
    }

    #[test]
    fn it_takes_the_display_through_every_view() {
        let views = run();
        let shows = |check: fn(&View) -> bool| views.iter().any(|(_, view)| check(view));

        assert!(shows(|view| matches!(view, View::Driving(d) if !d.ready)));
        for direction in [Direction::Neutral, Direction::Drive, Direction::Reverse] {
            assert!(views.iter().any(
                |(_, view)| matches!(view, View::Driving(d) if d.ready && d.direction == direction)
            ));
        }
        assert!(shows(|view| matches!(view, View::Charging(c)
            if c.power == Some(Power::from_decawatts(-660)))));
    }

    #[test]
    fn the_display_blanks_and_goes_dark_while_the_bus_is_silent() {
        let silent: Vec<_> = run()
            .into_iter()
            .filter(|&(millis, view)| {
                (1_000..40_000).contains(&millis) && matches!(view, View::Blank { .. } | View::Off)
            })
            .collect();
        let times = |off| {
            let views = silent
                .iter()
                .filter(move |(_, view)| (*view == View::Off) == off);
            views.map(|(millis, _)| *millis)
        };

        // Silent from 16 to 18 s. Blank from 500 ms after the last message,
        // and dark from 1 s after it until the next one.
        assert!((16_400..=16_500).contains(&times(false).next().unwrap()));
        assert!((16_900..=17_000).contains(&times(true).next().unwrap()));
        assert!((17_990..=18_050).contains(&times(true).next_back().unwrap()));
    }

    #[test]
    fn the_turn_signal_flashes_while_the_car_slows_down() {
        let first_round = run().into_iter().filter(|(millis, _)| *millis < 40_000);
        let lit: Vec<_> = first_round
            .filter(|(_, view)| matches!(view, View::Driving(driving) if driving.turn_signal))
            .map(|(millis, _)| millis)
            .collect();
        let flashes = lit.windows(2).filter(|pair| pair[1] - pair[0] > 10).count() + 1;

        assert!(lit.iter().all(|millis| (22_000..30_000).contains(millis)));
        assert!((11..=13).contains(&flashes), "{flashes} flashes in 8 s");
    }

    #[test]
    fn the_needle_makes_no_jumps() {
        // 100 km/h in 8 s is 125 m/h in 10 ms. Messages are 0.1 km/h apart
        // in resolution, so allow a little more.
        let speeds = run().into_iter().map(|(_, view)| match view {
            View::Driving(driving) => Some(driving.speed),
            _ => None,
        });
        let speeds: Vec<Option<NeedleSpeed>> = speeds.collect();
        for pair in speeds.windows(2) {
            if let [Some(a), Some(b)] = pair {
                let jump = a.as_metres_per_hour().abs_diff(b.as_metres_per_hour());
                assert!(jump <= 150, "{jump} m/h in one step");
            }
        }
    }

    #[test]
    fn the_odometer_misses_only_what_is_driven_in_silence() {
        let (_, outputs) = outputs()
            .into_iter()
            .find(|(millis, _)| *millis == 34_000)
            .unwrap();
        let metres = outputs.odometer.unwrap().as_metres();

        // The 449 m of the script, less the two seconds at 100 km/h.
        assert!((389..=399).contains(&metres), "{metres} m");
    }

    #[test]
    fn the_distance_is_that_of_the_script() {
        let start = Instant::ZERO;
        let mut demo = Demo::new(start);
        let mut distance = 0;
        for millis in (0..32_000).step_by(10) {
            for frame in demo.frames(start + Duration::from_millis(millis)) {
                if let Ok((Message::VehicleStatus(status), _)) =
                    Message::decode(frame.id, &frame.data)
                {
                    distance = status.distance;
                }
            }
        }

        // 12 s up to 100 km/h, 6 s at it, 8 s down, 4 s of reverse to
        // 8 km/h and back: 167 + 167 + 111 + 4 m.
        assert!((444..=454).contains(&distance), "{distance} m");
    }
}
