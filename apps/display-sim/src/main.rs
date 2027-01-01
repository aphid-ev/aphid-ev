//! Shows the driver display in a window, with simulated Aphid-CAN messages.
//!
//! The window only holds the controls and copies the pixels. What the
//! display does is in `display-control` and `display-ui`, as in the
//! firmware, and [`simulator`] runs them.

mod manual;
mod simulator;

use aphid_can::{Direction, StateOfCharge, TripStatus, VehicleState};
use display_control::{Distance, View};
use ecu_core::{Power, Speed};
use eframe::egui::{self, Color32, ColorImage, TextureHandle, TextureOptions, Ui};
use manual::Manual;
use simulator::{Panel, Simulator, Source};
use std::time::Instant;

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1_020.0, 760.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Driver display",
        options,
        Box::new(|creation| Ok(Box::new(Window::new(&creation.egui_ctx)))),
    )
}

struct Window {
    simulator: Simulator,
    texture: TextureHandle,
    drawn_at: Instant,
}

impl Window {
    fn new(context: &egui::Context) -> Self {
        let simulator = Simulator::new(Panel::Kit);
        let image = Self::image(&simulator);
        Self {
            texture: context.load_texture("display", image, TextureOptions::NEAREST),
            simulator,
            drawn_at: Instant::now(),
        }
    }

    /// The pixels on the screen, in the colours that the panel makes of
    /// RGB565. Black while the backlight is off.
    fn image(simulator: &Simulator) -> ColorImage {
        let side = simulator.panel().side();
        if simulator.view() == View::Off {
            return ColorImage::filled([side, side], Color32::BLACK);
        }
        let pixels = simulator.pixels().iter().map(|pixel| {
            let bits = u32::from(pixel.to_bits());
            let channel = |value: u32, max: u32| (value * 255 / max) as u8;
            Color32::from_rgb(
                channel(bits >> 11, 31),
                channel(bits >> 5 & 63, 63),
                channel(bits & 31, 31),
            )
        });
        ColorImage::new([side, side], pixels.collect())
    }

    fn controls(&mut self, ui: &mut Ui) {
        ui.heading("Panel");
        let mut panel = self.simulator.panel();
        ui.radio_value(&mut panel, Panel::Kit, "Development kit, 480 × 480");
        ui.radio_value(&mut panel, Panel::Waveshare, "Waveshare, 720 × 720");
        self.simulator.set_panel(panel);

        ui.separator();
        ui.heading("Aphid-CAN messages");
        ui.radio_value(&mut self.simulator.source, Source::Demo, "Demo");
        ui.radio_value(&mut self.simulator.source, Source::Manual, "Manual");
        ui.add_enabled_ui(self.simulator.source == Source::Manual, |ui| {
            self.simulator.manual.controls(ui);
        });

        ui.separator();
        ui.heading("View");
        ui.label("READY and the charging power are not drawn yet.");
        Self::describe(self.simulator.view(), ui);
    }

    /// The view as text, for the values that are not on the dial yet.
    fn describe(view: View, ui: &mut Ui) {
        let charge = |charge: Option<StateOfCharge>| match charge {
            Some(charge) => format!("{:.1} %", f32::from(charge.as_half_percent()) / 2.0),
            None => "unknown".to_owned(),
        };
        let odometer = |reading: Option<Distance>| match reading {
            Some(reading) => format!("{} m", reading.as_metres()),
            None => "unknown".to_owned(),
        };
        let lamp = |lit| if lit { "lit" } else { "off" }.to_owned();
        let rows = match view {
            View::Off => vec![("Off", String::new())],
            View::Blank {
                odometer: reading,
                turn_signal,
            } => vec![
                ("Odometer", odometer(reading)),
                ("Turn signal", lamp(turn_signal)),
            ],
            View::Driving(view) => vec![
                (
                    "Speed",
                    format!(
                        "{:.1} km/h",
                        view.speed.as_metres_per_hour() as f32 / 1_000.0
                    ),
                ),
                ("State of charge", charge(view.state_of_charge)),
                ("Direction", format!("{:?}", view.direction)),
                ("READY", lamp(view.ready)),
                ("Odometer", odometer(view.odometer)),
                ("Turn signal", lamp(view.turn_signal)),
            ],
            View::Charging(view) => vec![
                ("State of charge", charge(view.state_of_charge)),
                (
                    "Charging power",
                    match view.power {
                        Some(power) => {
                            format!("{:.2} kW", -f32::from(power.as_decawatts()) / 100.0)
                        }
                        None => "blank".to_owned(),
                    },
                ),
                ("Turn signal", lamp(view.turn_signal)),
            ],
        };
        egui::Grid::new("view").show(ui, |ui| {
            for (name, value) in rows {
                ui.label(name);
                ui.monospace(value);
                ui.end_row();
            }
        });
    }
}

impl eframe::App for Window {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let now = Instant::now();
        self.simulator.advance(now - self.drawn_at);
        self.drawn_at = now;
        self.texture
            .set(Self::image(&self.simulator), TextureOptions::NEAREST);

        egui::Frame::central_panel(ui.style()).show(ui, |ui| {
            // The larger panel does not fit in a small or tiled window.
            egui::ScrollArea::both().auto_shrink(false).show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(260.0);
                        self.controls(ui);
                    });
                    // One pixel of the panel is one pixel of the monitor.
                    let side = self.simulator.panel().side() as f32 / ui.ctx().pixels_per_point();
                    ui.image((self.texture.id(), egui::vec2(side, side)));
                });
            });
        });
        ui.ctx().request_repaint();
    }
}

impl Manual {
    fn controls(&mut self, ui: &mut Ui) {
        ui.checkbox(&mut self.connected, "Bus connected");
        ui.checkbox(
            &mut self.turn_signal,
            "Turn signal lead live, not from Aphid-CAN",
        );

        let mut kmh = f32::from(self.status.speed.as_deci_kmh()) / 10.0;
        ui.add(egui::Slider::new(&mut kmh, 0.0..=160.0).text("km/h"));
        self.status.speed = Speed::from_deci_kmh((kmh * 10.0).round() as u16);

        let mut known = self.status.state_of_charge.is_some();
        let mut half_percent = self
            .status
            .state_of_charge
            .unwrap_or(StateOfCharge::FULL)
            .as_half_percent();
        ui.checkbox(&mut known, "State of charge known");
        ui.add_enabled(
            known,
            egui::Slider::new(&mut half_percent, 0..=200)
                .custom_formatter(|value, _| format!("{:.1}", value / 2.0))
                .custom_parser(|text| text.parse::<f64>().ok().map(|percent| percent * 2.0))
                .text("%"),
        );
        self.status.state_of_charge = known
            .then(|| StateOfCharge::from_half_percent(half_percent))
            .flatten();

        let mut kilowatts = f32::from(self.trip.power.as_decawatts()) / 100.0;
        ui.add(egui::Slider::new(&mut kilowatts, -50.0..=100.0).text("kW out"));

        let odometer = self.trip.odometer;
        let mut known = odometer.is_some();
        let mut kilometres = odometer.unwrap_or_default().as_kilometres();
        ui.checkbox(&mut known, "Odometer known");
        ui.add_enabled(
            known,
            egui::DragValue::new(&mut kilometres)
                .range(0..=999_999)
                .suffix(" km"),
        );
        self.trip = TripStatus {
            power: Power::from_decawatts((kilowatts * 100.0).round() as i16),
            odometer: known.then_some(Distance::from_kilometres(kilometres)),
        };

        ui.horizontal(|ui| {
            for state in [
                VehicleState::Standby,
                VehicleState::Ready,
                VehicleState::Charging,
                VehicleState::Fault,
            ] {
                ui.selectable_value(&mut self.status.state, state, format!("{state:?}"));
            }
        });
        ui.horizontal(|ui| {
            for direction in [Direction::Reverse, Direction::Neutral, Direction::Drive] {
                let name = format!("{direction:?}");
                ui.selectable_value(&mut self.status.direction, direction, name);
            }
        });
    }
}
