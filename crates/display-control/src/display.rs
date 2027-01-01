//! The application's state and its step function.

use crate::inputs::Inputs;
use crate::needle::Needle;
use crate::outputs::{Charging, Driving, Outputs, View};
use aphid_can::{Feed, TripStatus, VehicleState, VehicleStatus};
use ecu_core::{Application, Distance, Duration, Instant, SleepRule, SleepStatus};

/// How long the last [`VehicleStatus`] is shown.
pub const VEHICLE_STATUS_TIMEOUT: Duration = Duration::from_millis(500);
/// How long the last [`TripStatus`] is shown.
pub const TRIP_STATUS_TIMEOUT: Duration = Duration::from_millis(1_000);

/// The driver display.
#[derive(Debug, Clone)]
pub struct Display {
    vehicle: Feed<VehicleStatus>,
    trip: Feed<TripStatus>,
    /// `None` while no speed is shown, so the needle comes back at the
    /// received speed and not at an old one.
    needle: Option<Needle>,
    /// The last reading from the VCM, which is kept when the VCM is lost.
    odometer: Option<Distance>,
    sleep: SleepRule,
}

impl Display {
    /// A display that wakes at `now`.
    pub const fn new(now: Instant) -> Self {
        Self {
            // Before the first message the display is blank, as after a
            // loss, so the first message needs no deadline.
            vehicle: Feed::new(now, None, VEHICLE_STATUS_TIMEOUT),
            trip: Feed::new(now, None, TRIP_STATUS_TIMEOUT),
            needle: None,
            odometer: None,
            sleep: SleepRule::new(now),
        }
    }

    fn view(&mut self, now: Instant, status: Option<VehicleStatus>, turn_signal: bool) -> View {
        let odometer = self.odometer;
        match status {
            None => {
                self.needle = None;
                View::Blank {
                    odometer,
                    turn_signal,
                }
            }
            Some(status) if status.state == VehicleState::Charging => {
                self.needle = None;
                View::Charging(Charging {
                    state_of_charge: status.state_of_charge,
                    power: self.trip.latest(now).map(|trip| trip.power),
                    turn_signal,
                })
            }
            Some(status) => {
                let speed = status.speed.into();
                let needle = self.needle.get_or_insert(Needle::at(now, speed));
                View::Driving(Driving {
                    speed: needle.follow(now, speed),
                    state_of_charge: status.state_of_charge,
                    direction: status.direction,
                    ready: status.state == VehicleState::Ready,
                    odometer,
                    turn_signal,
                })
            }
        }
    }
}

impl Application for Display {
    type Inputs = Inputs;
    type Outputs = Outputs;
    type Config = ();

    /// Runs one step at `now`, every 10 ms.
    fn step(&mut self, now: Instant, inputs: &Inputs, _config: &()) -> Outputs {
        if let Some(status) = inputs.vehicle_status {
            self.vehicle.receive(now, status);
        }
        if let Some(status) = inputs.trip_status
            && self.trip.receive(now, status)
        {
            self.odometer = status.message.odometer;
        }

        if inputs.keep_awake {
            self.sleep.keep_awake(now);
        }

        let status = self.vehicle.latest(now).copied();
        let view = self.view(now, status, inputs.turn_signal);
        // The display is never busy, because it stores nothing.
        let sleep = self.sleep.status(now, false);

        Outputs {
            view: match sleep {
                SleepStatus::Awake => view,
                SleepStatus::Quiet | SleepStatus::MaySleep => View::Off,
            },
            sleep: sleep == SleepStatus::MaySleep,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::needle::NeedleSpeed;
    use aphid_can::{AliveCounter, Direction, Message, StateOfCharge};
    use ecu_core::{Power, Speed};

    const fn ms(millis: u32) -> Instant {
        Instant::from_millis(millis)
    }

    fn driving(deci_kmh: u16) -> VehicleStatus {
        VehicleStatus {
            speed: Speed::from_deci_kmh(deci_kmh),
            state_of_charge: StateOfCharge::from_half_percent(150),
            state: VehicleState::Ready,
            direction: Direction::Drive,
        }
    }

    const CHARGING: VehicleStatus = VehicleStatus {
        speed: Speed::ZERO,
        state_of_charge: Some(StateOfCharge::FULL),
        state: VehicleState::Charging,
        direction: Direction::Neutral,
    };

    const READING: Option<Distance> = Some(Distance::from_metres(5_000));
    const BLANK: View = View::Blank {
        odometer: None,
        turn_signal: false,
    };

    /// A display and the alive counter of the next message to it.
    struct Bench {
        display: Display,
        counter: AliveCounter,
    }

    impl Bench {
        fn new() -> Self {
            Self {
                display: Display::new(ms(0)),
                counter: AliveCounter::default(),
            }
        }

        fn quiet(&mut self, millis: u32) -> View {
            self.step(millis, &Inputs::default()).view
        }

        fn step(&mut self, millis: u32, inputs: &Inputs) -> Outputs {
            self.display.step(ms(millis), inputs, &())
        }

        fn send(&mut self, millis: u32, message: Message) -> View {
            self.counter = self.counter.next();
            self.repeat(millis, message)
        }

        /// Sends with the counter of the message before.
        fn repeat(&mut self, millis: u32, message: Message) -> View {
            let mut inputs = Inputs::default();
            inputs.receive(message, self.counter);
            self.step(millis, &inputs).view
        }

        fn status(&mut self, millis: u32, status: VehicleStatus) -> View {
            self.send(millis, Message::VehicleStatus(status))
        }
    }

    #[test]
    fn it_is_blank_until_the_first_vehicle_status() {
        let mut bench = Bench::new();
        let trip = TripStatus {
            power: Power::from_decawatts(100),
            odometer: None,
        };

        assert_eq!(bench.quiet(0), BLANK);
        assert_eq!(bench.send(10, Message::TripStatus(trip)), BLANK);
        assert!(matches!(bench.status(20, driving(0)), View::Driving(_)));
    }

    #[test]
    fn it_shows_every_value_of_the_vehicle_status() {
        assert_eq!(
            Bench::new().status(0, driving(505)),
            View::Driving(Driving {
                speed: NeedleSpeed::from_metres_per_hour(50_500),
                state_of_charge: StateOfCharge::from_half_percent(150),
                direction: Direction::Drive,
                ready: true,
                odometer: None,
                turn_signal: false,
            })
        );
    }

    #[test]
    fn ready_is_lit_only_in_the_ready_state() {
        for (state, expected) in [
            (VehicleState::Standby, false),
            (VehicleState::Ready, true),
            (VehicleState::Fault, false),
        ] {
            let status = VehicleStatus {
                state,
                ..driving(0)
            };
            let View::Driving(view) = Bench::new().status(0, status) else {
                panic!("{state:?} is not shown as driving");
            };

            assert_eq!(view.ready, expected, "{state:?}");
        }
    }

    #[test]
    fn it_blanks_500_ms_after_the_last_vehicle_status() {
        let mut bench = Bench::new();
        bench.status(1_000, driving(500));

        assert!(matches!(bench.quiet(1_499), View::Driving(_)));
        assert_eq!(bench.quiet(1_500), BLANK);
    }

    #[test]
    fn a_repeated_alive_counter_counts_as_missing() {
        let mut bench = Bench::new();
        bench.status(0, driving(500));
        for millis in (50..500).step_by(50) {
            bench.repeat(millis, Message::VehicleStatus(driving(500)));
        }

        assert_eq!(
            bench.repeat(500, Message::VehicleStatus(driving(500))),
            BLANK
        );
        assert!(matches!(bench.status(550, driving(500)), View::Driving(_)));
    }

    #[test]
    fn the_needle_comes_back_at_the_received_speed() {
        let mut bench = Bench::new();
        bench.status(0, driving(1_000));
        assert_eq!(bench.quiet(600), BLANK);

        let View::Driving(view) = bench.status(700, driving(200)) else {
            panic!("the speed is not shown");
        };
        assert_eq!(view.speed, NeedleSpeed::from_metres_per_hour(20_000));
    }

    /// The reading on the screen after a message with `odometer`.
    fn shown(view: View) -> Option<Distance> {
        match view {
            View::Driving(Driving { odometer, .. }) | View::Blank { odometer, .. } => odometer,
            View::Off | View::Charging(_) => None,
        }
    }

    fn trip(odometer: Option<Distance>) -> Message {
        Message::TripStatus(TripStatus {
            odometer,
            ..TripStatus::default()
        })
    }

    #[test]
    fn it_shows_the_last_odometer_also_when_the_vcm_is_lost() {
        let mut bench = Bench::new();
        assert_eq!(shown(bench.status(0, driving(500))), None);

        assert_eq!(shown(bench.send(10, trip(READING))), READING);
        assert_eq!(shown(bench.status(450, driving(500))), READING);
        let blank = bench.quiet(950);
        assert!(matches!(blank, View::Blank { .. }));
        assert_eq!(shown(blank), READING);

        // The VCM has started again, with the reading from its FRAM.
        bench.status(1_000, driving(0));
        let next = Some(Distance::from_metres(5_001));
        assert_eq!(shown(bench.send(1_010, trip(next))), next);
    }

    #[test]
    fn it_hides_an_odometer_that_the_vcm_does_not_know() {
        let mut bench = Bench::new();
        bench.send(0, trip(READING));

        assert_eq!(shown(bench.send(200, trip(None))), None);
    }

    /// Old content sent again changes nothing.
    #[test]
    fn a_repeated_trip_status_does_not_change_the_odometer() {
        let mut bench = Bench::new();
        bench.send(0, trip(READING));

        let other = trip(Some(Distance::ZERO));
        assert_eq!(shown(bench.repeat(200, other)), READING);
    }

    #[test]
    fn it_goes_dark_after_1_s_and_sleeps_after_5_s() {
        let quiet = Inputs::default();
        let mut bench = Bench::new();
        bench.status(1_000, driving(500));

        assert_eq!(bench.quiet(1_999), BLANK);
        let dark = |sleep| Outputs {
            view: View::Off,
            sleep,
        };
        assert_eq!(bench.step(2_000, &quiet), dark(false));
        assert_eq!(bench.step(5_999, &quiet), dark(false));
        assert_eq!(bench.step(6_000, &quiet), dark(true));

        // A message before it is asleep brings everything back.
        assert!(matches!(
            bench.status(6_010, driving(500)),
            View::Driving(_)
        ));
        assert!(!bench.step(6_020, &quiet).sleep);
    }

    #[test]
    fn a_display_that_nothing_keeps_awake_sleeps_5_s_after_its_start() {
        let mut bench = Bench::new();

        assert_eq!(bench.quiet(999), BLANK);
        assert_eq!(bench.quiet(1_000), View::Off);
        assert!(!bench.step(4_999, &Inputs::default()).sleep);
        assert!(bench.step(5_000, &Inputs::default()).sleep);
    }

    /// As with the service tool and the car off.
    #[test]
    fn it_is_blank_while_only_requests_keep_it_awake() {
        let request = Inputs {
            keep_awake: true,
            ..Inputs::default()
        };
        let mut bench = Bench::new();

        for millis in (0..20_000).step_by(900) {
            let outputs = bench.step(millis, &request);
            assert_eq!((outputs.view, outputs.sleep), (BLANK, false));
        }
    }

    /// Without a message, while driving and while charging.
    #[test]
    fn the_turn_signal_follows_its_lead_in_every_view_that_is_lit() {
        for status in [None, Some(driving(500)), Some(CHARGING)] {
            let mut bench = Bench::new();
            if let Some(status) = status {
                bench.status(0, status);
            }
            for (millis, lit) in [(10, true), (20, false), (30, true)] {
                let inputs = Inputs {
                    turn_signal: lit,
                    ..Inputs::default()
                };
                let shown = match bench.step(millis, &inputs).view {
                    View::Off => None,
                    View::Blank { turn_signal, .. } => Some(turn_signal),
                    View::Driving(view) => Some(view.turn_signal),
                    View::Charging(view) => Some(view.turn_signal),
                };
                assert_eq!(shown, Some(lit), "{status:?}");
            }
        }
    }

    /// A lead that is stuck at 12 V must not drain the battery.
    #[test]
    fn the_turn_signal_does_not_keep_the_display_awake() {
        let lit = Inputs {
            turn_signal: true,
            ..Inputs::default()
        };
        let mut bench = Bench::new();

        assert_eq!(bench.step(1_000, &lit).view, View::Off);
        assert!(bench.step(5_000, &lit).sleep);
    }

    #[test]
    fn charging_power_blanks_1_s_after_the_last_trip_status() {
        let power = Power::from_decawatts(-660);
        let shown = |power| {
            View::Charging(Charging {
                state_of_charge: Some(StateOfCharge::FULL),
                power,
                turn_signal: false,
            })
        };
        let mut bench = Bench::new();

        assert_eq!(bench.status(0, CHARGING), shown(None));
        assert_eq!(
            bench.send(
                100,
                Message::TripStatus(TripStatus {
                    power,
                    odometer: None
                })
            ),
            shown(Some(power))
        );
        bench.status(900, CHARGING);
        assert_eq!(bench.quiet(1_099), shown(Some(power)));
        assert_eq!(bench.quiet(1_100), shown(None));
    }
}
