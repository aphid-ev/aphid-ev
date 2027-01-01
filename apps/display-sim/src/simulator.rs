//! The display without a window: the same application and drawing as in the
//! firmware, fed with Aphid-CAN frames.

use crate::manual::Manual;
use aphid_can::Message;
use display_control::demo::Demo;
use display_control::{Display, Inputs, View};
use display_ui::assets::{Assets, ROUND_480, ROUND_720};
use display_ui::{Picture, Rgb565};
use ecu_core::{Application, Instant};
use std::time::Duration;

/// The period of the application's step.
const STEP_MS: u32 = 10;

/// Which panel is simulated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Panel {
    /// The development kit's own screen, 480 by 480 pixels.
    Kit,
    /// The Waveshare panel, 720 by 720 pixels.
    Waveshare,
}

impl Panel {
    fn assets(self) -> &'static Assets {
        match self {
            Self::Kit => &ROUND_480,
            Self::Waveshare => &ROUND_720,
        }
    }

    pub fn side(self) -> usize {
        self.assets().dial.width()
    }
}

/// Where the Aphid-CAN frames come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Demo,
    Manual,
}

pub struct Simulator {
    pub source: Source,
    pub manual: Manual,
    demo: Demo,
    display: Display,
    panel: Panel,
    /// The picture that is shown, and the one that is drawn next.
    pictures: [Picture<Vec<Rgb565>>; 2],
    view: View,
    now: Instant,
    /// Time that has passed but is too short for a step.
    rest: Duration,
}

impl Simulator {
    /// The most time that one call to [`Simulator::advance`] makes up for.
    /// A window that was hidden goes on from where it was.
    const LONGEST: Duration = Duration::from_millis(250);

    pub fn new(panel: Panel) -> Self {
        Self {
            source: Source::Demo,
            manual: Manual::default(),
            demo: Demo::new(Instant::ZERO),
            display: Display::new(Instant::ZERO),
            panel,
            pictures: Self::pictures(panel),
            view: View::default(),
            now: Instant::ZERO,
            rest: Duration::ZERO,
        }
    }

    fn pictures(panel: Panel) -> [Picture<Vec<Rgb565>>; 2] {
        let assets = panel.assets();
        [(); 2].map(|()| {
            let pixels = vec![Rgb565::BLACK; assets.dial.pixels().len()];
            Picture::new(pixels, assets).expect("the buffer has the size of the dial")
        })
    }

    pub fn panel(&self) -> Panel {
        self.panel
    }

    pub fn set_panel(&mut self, panel: Panel) {
        if panel != self.panel {
            self.panel = panel;
            self.pictures = Self::pictures(panel);
        }
    }

    /// What the application last decided to show.
    pub fn view(&self) -> View {
        self.view
    }

    /// The pixels on the screen. With [`View::Off`] the backlight is off, so
    /// they cannot be seen.
    pub fn pixels(&self) -> &[Rgb565] {
        self.pictures[0].pixels()
    }

    /// Runs the steps of the `elapsed` time, then draws the hidden buffer
    /// and shows it, as the firmware does for each refresh.
    pub fn advance(&mut self, elapsed: Duration) {
        let step = Duration::from_millis(STEP_MS.into());
        self.rest += elapsed.min(Self::LONGEST);
        while self.rest >= step {
            self.rest -= step;
            self.step();
        }

        self.pictures[1].draw(&self.view);
        self.pictures.swap(0, 1);
    }

    fn step(&mut self) {
        self.now = self.now + ecu_core::Duration::from_millis(STEP_MS);
        // The demo goes on while it is not shown, so it keeps its place in
        // time and does not catch up when it is selected again.
        let demo = self.demo.frames(self.now).collect();
        let (frames, turn_signal) = match self.source {
            Source::Demo => (demo, self.demo.turn_signal(self.now)),
            Source::Manual => (self.manual.frames(self.now), self.manual.turn_signal),
        };

        let mut inputs = Inputs {
            turn_signal,
            ..Inputs::default()
        };
        for frame in frames {
            if let Ok((message, counter)) = Message::decode(frame.id, &frame.data) {
                inputs.receive(message, counter);
            }
        }
        self.view = self.display.step(self.now, &inputs, &()).view;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aphid_can::{Direction, StateOfCharge, TripStatus, VehicleState, VehicleStatus};
    use display_control::NeedleSpeed;
    use ecu_core::{Distance, Power, Speed};

    const REFRESH: Duration = Duration::from_micros(16_667);

    fn run(simulator: &mut Simulator, seconds: f32) {
        for _ in 0..(seconds * 60.0) as usize {
            simulator.advance(REFRESH);
        }
    }

    fn manual(status: VehicleStatus) -> Simulator {
        let mut simulator = Simulator::new(Panel::Kit);
        simulator.source = Source::Manual;
        simulator.manual.status = status;
        run(&mut simulator, 1.0);
        simulator
    }

    fn driving(deci_kmh: u16) -> VehicleStatus {
        VehicleStatus {
            speed: Speed::from_deci_kmh(deci_kmh),
            state_of_charge: StateOfCharge::from_half_percent(100),
            state: VehicleState::Ready,
            direction: Direction::Reverse,
        }
    }

    #[test]
    fn the_controls_reach_the_view() {
        let simulator = manual(driving(805));

        let View::Driving(view) = simulator.view() else {
            panic!("{:?}", simulator.view());
        };
        assert_eq!(view.speed, NeedleSpeed::from_metres_per_hour(80_500));
        assert_eq!(view.state_of_charge, StateOfCharge::from_half_percent(100));
        assert_eq!(view.direction, Direction::Reverse);
        assert!(view.ready);
        assert_eq!(view.odometer, Some(Distance::from_kilometres(61_234)));
    }

    #[test]
    fn the_charging_power_reaches_the_view() {
        let mut simulator = manual(VehicleStatus {
            state: VehicleState::Charging,
            ..driving(0)
        });
        let power = Power::from_decawatts(-660);
        simulator.manual.trip = TripStatus {
            power,
            odometer: None,
        };
        run(&mut simulator, 1.0);

        let View::Charging(view) = simulator.view() else {
            panic!("{:?}", simulator.view());
        };
        assert_eq!(view.power, Some(power));
    }

    /// It is lit for as long as the lead is live, and does not flash by
    /// itself.
    #[test]
    fn the_turn_signal_follows_its_lead_without_the_bus() {
        let mut simulator = manual(driving(0));
        simulator.manual.connected = false;
        run(&mut simulator, 0.55);

        for lit in [true, false] {
            simulator.manual.turn_signal = lit;
            for _ in 0..12 {
                simulator.advance(REFRESH);
                let View::Blank { turn_signal, .. } = simulator.view() else {
                    panic!("{:?}", simulator.view());
                };
                assert_eq!(turn_signal, lit);
            }
        }
    }

    #[test]
    fn a_cut_bus_removes_the_needle_from_both_buffers() {
        let mut simulator = manual(driving(500));

        simulator.manual.connected = false;
        run(&mut simulator, 0.6);
        let view = simulator.view();
        assert!(matches!(view, View::Blank { .. }));
        let [mut blank, _] = Simulator::pictures(Panel::Kit);
        blank.draw(&view);
        for _ in 0..2 {
            simulator.advance(REFRESH);
            assert!(simulator.pixels() == blank.pixels());
        }
        run(&mut simulator, 0.5);
        assert_eq!(simulator.view(), View::Off);

        simulator.manual.connected = true;
        run(&mut simulator, 0.1);
        assert!(matches!(simulator.view(), View::Driving(_)));
    }

    #[test]
    fn the_demo_runs_at_either_size() {
        for panel in [Panel::Kit, Panel::Waveshare] {
            let mut simulator = Simulator::new(Panel::Kit);
            simulator.set_panel(panel);
            run(&mut simulator, 8.0);

            assert_eq!(simulator.pixels().len(), panel.side() * panel.side());
            assert!(simulator.pixels() != panel.assets().dial.pixels());
        }
    }

    #[test]
    fn a_long_pause_is_not_made_up_for() {
        let mut simulator = Simulator::new(Panel::Kit);
        simulator.advance(Duration::from_secs(3_600));

        assert_eq!(simulator.now, Instant::from_millis(250));
    }
}
