//! The application of a simulated ECU, in a car that is parked with the key
//! on: what it sends by itself, and its answers to parameter requests.

use std::time::Duration;

use aphid_can::vcm::{ContactorStep, MainState, State, Switches};
use aphid_can::{
    AliveCounter, BMS_MEASUREMENTS_PERIOD_MS, BMS_STATUS_PERIOD_MS, Bms, BmsMeasurements,
    BmsStatus, CELL_EXTREMES_PERIOD_MS, CONTACTOR_COMMAND_PERIOD_MS, CellExtremes, CellVoltage,
    Celsius, ContactorCommand, FAULT_STATUS_PERIOD_MS, FaultStatus, Message, PackVoltage,
    StateOfCharge, StringCurrent, TRIP_STATUS_PERIOD_MS, TripStatus, VCM_STATE_PERIOD_MS,
    VEHICLE_STATUS_PERIOD_MS, VehicleStatus,
};
use boot_protocol::{EcuType, NodeId, SemVer};
use ecu_core::{Distance, Millivolts, Speed};
use parameters::{Action, Answer, EcuState, Request, Server, Store, Table, Values};
use tokio::time::Instant;
use vcm_common::link::Accelerator;
use vcm_control::driver::PEDAL_FULL;
use vcm_control::settings::TABLE;
use vcm_control::{Inputs, Outputs, Settings};

use crate::bus::Frame;
use crate::simulation::memory::Memory;

/// For an ECU whose firmware has no parameters. It still tells its version.
static NO_PARAMETERS: Table<0> = Table::new([]);

/// The voltages at the sensor of the pedal. It rests at 14 %, which is not the
/// default, so a measurement changes something.
const RELEASED_PEDAL: Accelerator = Accelerator {
    signal1: Millivolts::new(700),
    signal2: Millivolts::new(4300),
    supply: Millivolts::new(5000),
};

/// The same with the pedal at the floor, at 84 %. The measured position is a
/// little lower, and it is not the default either.
const PRESSED_PEDAL: Accelerator = Accelerator {
    signal1: Millivolts::new(4200),
    signal2: Millivolts::new(800),
    supply: Millivolts::new(5000),
};

pub struct Application {
    id: NodeId,
    version: SemVer,
    answers: Answers,
    messages: Vec<Periodic>,
}

/// Who answers the parameter protocol.
enum Answers {
    /// The code of the VCM itself.
    Vcm {
        settings: Box<Settings>,
        odometer: Option<Distance>,
    },
    WithoutParameters(Server<0>),
    Nobody,
}

impl Application {
    /// Starts the application of `id`, which loads what is saved in `memory`.
    pub fn start(id: NodeId, version: SemVer, memory: &mut Memory, now: Instant) -> Self {
        let answers = match id.ecu() {
            Some(EcuType::VcmMain) => {
                let settings = Box::new(Settings::load(memory, version));
                Answers::Vcm {
                    odometer: settings.odometer(),
                    settings,
                }
            }
            Some(EcuType::Bms | EcuType::Display) => {
                let values = Values::defaults(&NO_PARAMETERS);
                Answers::WithoutParameters(Server::new(values, version))
            }
            // The supervisor is not on Aphid-CAN.
            Some(EcuType::VcmSupervisor) | None => Answers::Nobody,
        };
        let messages = match &answers {
            Answers::Vcm { odometer, .. } => Periodic::from_vcm(*odometer, now),
            _ => Bms::try_from(id).map_or_else(|_| Vec::new(), |bms| Periodic::from_bms(bms, now)),
        };

        Self {
            id,
            version,
            answers,
            messages,
        }
    }

    pub fn version(&self) -> SemVer {
        self.version
    }

    /// When the next message is due.
    pub fn next_message(&self) -> Option<Instant> {
        self.messages.iter().map(|periodic| periodic.next).min()
    }

    /// The messages that are due at `at`.
    pub fn messages(&mut self, at: Instant) -> impl Iterator<Item = Frame> {
        self.messages
            .iter_mut()
            .filter_map(move |periodic| periodic.due(at))
    }

    /// The answer to `frame`, if it is a request that this ECU answers.
    /// `supervisor` is the version that the VCM's supervisor runs. `change` is
    /// applied to the answer.
    pub fn answer(
        &mut self,
        frame: &Frame,
        supervisor: Option<SemVer>,
        memory: &mut Memory,
        change: Option<&(dyn Fn(Answer) -> Answer + Send)>,
    ) -> Option<Frame> {
        let request = parameters::Frame {
            id: frame.id(),
            data: frame.data().try_into().ok()?,
        };
        let (node, request) = Request::from_frame(&request).ok()?;
        let answer = match &mut self.answers {
            Answers::Vcm { settings, odometer } => {
                let mut inputs = Inputs::default();
                // Somebody in the simulated car presses the pedal when its full
                // position is measured.
                let is_pressed = matches!(request, Request::Measure(id)
                    if TABLE.get(id).is_some_and(|parameter| parameter.name == PEDAL_FULL.name));
                let pedal = if is_pressed {
                    PRESSED_PEDAL.at_pins()
                } else {
                    RELEASED_PEDAL.at_pins()
                };
                inputs.switches.pedal_home = is_pressed;
                inputs.analog.accel1 = pedal.signal1;
                inputs.analog.accel2 = pedal.signal2;
                inputs.analog.accel_supply = pedal.supply;
                let parked = Outputs {
                    contactors_open: true,
                    speed: Some(Speed::ZERO),
                    odometer: *odometer,
                    supervisor_firmware: supervisor,
                    ..Outputs::default()
                };
                let answer = settings.answer_from(node, request, &mut inputs, &parked, memory)?;
                if let Some(reading) = inputs.new_odometer {
                    *odometer = Some(reading);
                    self.messages
                        .iter_mut()
                        .for_each(|periodic| periodic.set_odometer(reading));
                }
                answer
            }
            Answers::WithoutParameters(server) if node == self.id => {
                Self::answer_without_parameters(server, request, memory)?
            }
            Answers::WithoutParameters(_) | Answers::Nobody => return None,
        };

        let answer = change
            .map_or(answer, |change| change(answer))
            .to_frame(node);
        Frame::new(answer.id, &answer.data)
    }

    fn answer_without_parameters(
        server: &mut Server<0>,
        request: Request,
        memory: &mut Memory,
    ) -> Option<Answer> {
        const STORE: Store<512> = Store::new(0);

        match server.handle(request, EcuState::Safe) {
            Action::Answer(answer) => Some(answer),
            Action::Save => Some(server.save(&STORE, memory)),
            // Only for a parameter in the table.
            Action::WriteLive(_) | Action::Measure(_) => None,
        }
    }
}

/// A message that an ECU repeats.
struct Periodic {
    message: Message,
    period: Duration,
    next: Instant,
    counter: AliveCounter,
}

impl Periodic {
    /// 80 %.
    const CHARGE: Option<StateOfCharge> = StateOfCharge::from_half_percent(160);

    fn new(message: Message, period_ms: u32, now: Instant) -> Self {
        let period = Duration::from_millis(period_ms.into());
        Self {
            message,
            period,
            next: now + period,
            counter: AliveCounter::default(),
        }
    }

    fn from_vcm(odometer: Option<Distance>, now: Instant) -> Vec<Self> {
        let vehicle = VehicleStatus {
            state_of_charge: Self::CHARGE,
            ..VehicleStatus::default()
        };
        let trip = TripStatus {
            odometer,
            ..TripStatus::default()
        };
        let state = State {
            // The gear lever is in neutral, with its normally closed switches
            // closed. The last two are high while their switch is open.
            switches: Switches {
                ign: true,
                d2: true,
                r2: true,
                interlock: true,
                lock_fb: true,
                chg_stop: true,
                ..Switches::default()
            },
            state: MainState::On,
            contactors: ContactorStep::Open,
            ..State::default()
        };

        [
            (
                Message::ContactorCommand(ContactorCommand::default()),
                CONTACTOR_COMMAND_PERIOD_MS,
            ),
            (Message::VehicleStatus(vehicle), VEHICLE_STATUS_PERIOD_MS),
            (Message::TripStatus(trip), TRIP_STATUS_PERIOD_MS),
            (
                Message::FaultStatus(FaultStatus::default()),
                FAULT_STATUS_PERIOD_MS,
            ),
            (Message::VcmState(state), VCM_STATE_PERIOD_MS),
        ]
        .map(|(message, period)| Self::new(message, period, now))
        .into()
    }

    fn from_bms(bms: Bms, now: Instant) -> Vec<Self> {
        let status = BmsStatus {
            state_of_charge: Self::CHARGE,
            ..BmsStatus::default()
        };
        // 48 cells in series.
        let measurements = BmsMeasurements {
            stack: PackVoltage::from_centivolts(48 * 390),
            output: PackVoltage::from_centivolts(0),
            current: Some(StringCurrent::ZERO),
        };
        let extremes = CellExtremes {
            min_voltage: CellVoltage::from_millivolts(3_895),
            max_voltage: CellVoltage::from_millivolts(3_905),
            min_temperature: Celsius::from_degrees(18),
            max_temperature: Celsius::from_degrees(20),
        };

        [
            (Message::BmsStatus(bms, status), BMS_STATUS_PERIOD_MS),
            (
                Message::BmsMeasurements(bms, measurements),
                BMS_MEASUREMENTS_PERIOD_MS,
            ),
            (
                Message::CellExtremes(bms, extremes),
                CELL_EXTREMES_PERIOD_MS,
            ),
        ]
        .map(|(message, period)| Self::new(message, period, now))
        .into()
    }

    /// The frame, if the message is due at `at`.
    fn due(&mut self, at: Instant) -> Option<Frame> {
        if self.next > at {
            return None;
        }
        self.next += self.period;
        self.counter = self.counter.next();
        Frame::new(self.message.id(), &self.message.encode(self.counter))
    }

    fn set_odometer(&mut self, reading: Distance) {
        if let Message::TripStatus(trip) = &mut self.message {
            trip.odometer = Some(reading);
        }
    }
}
