//! The parameters of the main application as the service tool sees them: the
//! [`TABLE`] with their IDs, their place in the FRAM, and the answers to the
//! requests on Aphid-CAN. The [`parameters`] crate has the protocol.
//!
//! The bounds and the defaults are beside the logic that uses each parameter,
//! and [`Config`] is what the step function takes.

use ecu_core::{
    Acceleration, Bounds, Distance, Duration, Fraction, Milliamperes, Millimetres,
    MillinewtonMetres, Ratio, Speed,
};
use embedded_storage::Storage;
use parameters::{
    Access, Action, Answer, LiveWrite, Loaded, Measurement, NodeId, Parameter, ParameterId,
    Persistence, Range, Refusal, Request, SemVer, Server, Store, Table, Value, Values,
};

use crate::config::Config;
use crate::direction::STANDSTILL_SPEED;
use crate::driver::{BRAKE_DISAGREEMENT_TIME, PEDAL_FULL, PEDAL_REST, PedalCalibration};
use crate::fault::{Fault, Faults};
use crate::fault_log::FaultLog;
use crate::inputs::Inputs;
use crate::outputs::Outputs;
use crate::speed::{Drivetrain, FINAL_DRIVE_RATIO, GEAR_RATIO, TYRE_CIRCUMFERENCE};
use crate::stop_lamps::{DECELERATION, MEASURING_TIME, StopLampParameters};
use crate::storage::{FAULT_LOG, OdometerStore, PARAMETERS, StoredNumber, WakeStore};
use crate::torque::TorqueParameters;
use crate::torque::battery::{DCDC_CURRENT, EFFICIENCY, Losses};
use crate::torque::driving::{DrivingLimits, FORWARD, REVERSE};
use crate::torque::filter::{FALLING, GROWING, TimeConstants};
use crate::torque::pedal_map::{DRIVE_START, PedalMap, SHAPE};
use crate::torque::regeneration::{BRAKING, FULL_FROM, RELEASED, Regeneration, ZERO_BELOW};

/// The saved parameters.
pub const STORE: Store<512> = Store::new(PARAMETERS.start);

/// A parameter with its ID on the bus and in the FRAM.
struct Setting<T: 'static> {
    id: ParameterId,
    bounds: &'static Bounds<T>,
}

// An ID keeps its meaning for good. A new parameter gets the next one, and that
// of a removed parameter is not used again.
const REST: Setting<Fraction> = Setting::new(1, &PEDAL_REST);
const FULL: Setting<Fraction> = Setting::new(2, &PEDAL_FULL);
const BRAKE_TIME: Setting<Duration> = Setting::new(3, &BRAKE_DISAGREEMENT_TIME);
const GEAR: Setting<Ratio> = Setting::new(4, &GEAR_RATIO);
const FINAL_DRIVE: Setting<Ratio> = Setting::new(5, &FINAL_DRIVE_RATIO);
const TYRE: Setting<Millimetres> = Setting::new(6, &TYRE_CIRCUMFERENCE);
const STANDSTILL: Setting<Speed> = Setting::new(7, &STANDSTILL_SPEED);
const FORWARD_TORQUE: Setting<MillinewtonMetres> = Setting::new(8, &FORWARD.maximum);
const FORWARD_START: Setting<Speed> = Setting::new(9, &FORWARD.limit_start);
const FORWARD_END: Setting<Speed> = Setting::new(10, &FORWARD.limit_end);
const REVERSE_TORQUE: Setting<MillinewtonMetres> = Setting::new(11, &REVERSE.maximum);
const REVERSE_START: Setting<Speed> = Setting::new(12, &REVERSE.limit_start);
const REVERSE_END: Setting<Speed> = Setting::new(13, &REVERSE.limit_end);
const TRAVEL_START: Setting<Fraction> = Setting::new(14, &DRIVE_START);
const PEDAL_SHAPE: Setting<Fraction> = Setting::new(15, &SHAPE);
const REGEN_RELEASED: Setting<MillinewtonMetres> = Setting::new(16, &RELEASED);
const REGEN_BRAKING: Setting<MillinewtonMetres> = Setting::new(17, &BRAKING);
const REGEN_FULL: Setting<Speed> = Setting::new(18, &FULL_FROM);
const REGEN_ZERO: Setting<Speed> = Setting::new(19, &ZERO_BELOW);
const TIME_GROWING: Setting<Duration> = Setting::new(20, &GROWING);
const TIME_FALLING: Setting<Duration> = Setting::new(21, &FALLING);
const LOWEST_EFFICIENCY: Setting<Fraction> = Setting::new(22, &EFFICIENCY);
const DCDC: Setting<Milliamperes> = Setting::new(23, &DCDC_CURRENT);
const LAMP_DECELERATION: Setting<Acceleration> = Setting::new(24, &DECELERATION);
const LAMP_TIME: Setting<Duration> = Setting::new(25, &MEASURING_TIME);

/// The reading of the odometer in kilometres, which the VCM itself changes. It
/// is stored on its own, see [`OdometerStore`].
const ODOMETER: Parameter = Parameter {
    id: ParameterId::new(26),
    name: "odometer",
    unit: "km",
    range: Range::U32 {
        default: 0,
        min: 0,
        max: 999_999,
    },
    access: Access::Always,
    persistence: Persistence::Live,
};

const COUNT: usize = 26;

/// Every parameter of the main application.
///
/// They can be written while the car drives, so that a passenger can tune it.
/// Every accepted set of values keeps the torque within the fixed limits of the
/// supervisor. Only the calibration of the pedal needs open contactors, because its
/// full position is measured with the pedal at the floor.
pub static TABLE: Table<COUNT> = Table::new([
    REST.row(Access::Measured),
    FULL.row(Access::Measured),
    BRAKE_TIME.row(Access::Always),
    GEAR.row(Access::Always),
    FINAL_DRIVE.row(Access::Always),
    TYRE.row(Access::Always),
    STANDSTILL.row(Access::Always),
    FORWARD_TORQUE.row(Access::Always),
    FORWARD_START.row(Access::Always),
    FORWARD_END.row(Access::Always),
    REVERSE_TORQUE.row(Access::Always),
    REVERSE_START.row(Access::Always),
    REVERSE_END.row(Access::Always),
    TRAVEL_START.row(Access::Always),
    PEDAL_SHAPE.row(Access::Always),
    REGEN_RELEASED.row(Access::Always),
    REGEN_BRAKING.row(Access::Always),
    REGEN_FULL.row(Access::Always),
    REGEN_ZERO.row(Access::Always),
    TIME_GROWING.row(Access::Always),
    TIME_FALLING.row(Access::Always),
    LOWEST_EFFICIENCY.row(Access::Always),
    DCDC.row(Access::Always),
    LAMP_DECELERATION.row(Access::Always),
    LAMP_TIME.row(Access::Always),
    ODOMETER,
])
.with_rule(|values| Config::from(values).check().is_ok());

impl From<&Values<COUNT>> for Config {
    fn from(values: &Values<COUNT>) -> Self {
        Self {
            pedal: PedalCalibration {
                rest: REST.value(values),
                full: FULL.value(values),
            },
            brake_disagreement_time: BRAKE_TIME.value(values),
            drivetrain: Drivetrain {
                gear: GEAR.value(values),
                final_drive: FINAL_DRIVE.value(values),
                tyre_circumference: TYRE.value(values),
            },
            standstill_speed: STANDSTILL.value(values),
            torque: TorqueParameters {
                forward: DrivingLimits {
                    maximum: FORWARD_TORQUE.value(values),
                    limit_start: FORWARD_START.value(values),
                    limit_end: FORWARD_END.value(values),
                },
                reverse: DrivingLimits {
                    maximum: REVERSE_TORQUE.value(values),
                    limit_start: REVERSE_START.value(values),
                    limit_end: REVERSE_END.value(values),
                },
                pedal_map: PedalMap {
                    drive_start: TRAVEL_START.value(values),
                    shape: PEDAL_SHAPE.value(values),
                },
                regeneration: Regeneration {
                    released: REGEN_RELEASED.value(values),
                    braking: REGEN_BRAKING.value(values),
                    full_from: REGEN_FULL.value(values),
                    zero_below: REGEN_ZERO.value(values),
                },
                time_constants: TimeConstants {
                    growing: TIME_GROWING.value(values),
                    falling: TIME_FALLING.value(values),
                },
                losses: Losses {
                    efficiency: LOWEST_EFFICIENCY.value(values),
                    dcdc_current: DCDC.value(values),
                },
            },
            stop_lamps: StopLampParameters {
                deceleration: LAMP_DECELERATION.value(values),
                measuring_time: LAMP_TIME.value(values),
            },
        }
    }
}

impl<T> Setting<T> {
    const fn new(id: u16, bounds: &'static Bounds<T>) -> Self {
        Self {
            id: ParameterId::new(id),
            bounds,
        }
    }

    const fn parameter(&self, unit: &'static str, range: Range, access: Access) -> Parameter {
        Parameter {
            id: self.id,
            name: self.bounds.name,
            unit,
            range,
            access,
            persistence: Persistence::Saved,
        }
    }

    const fn unsigned(
        &self,
        unit: &'static str,
        [default, min, max]: [u32; 3],
        access: Access,
    ) -> Parameter {
        self.parameter(unit, Range::U32 { default, min, max }, access)
    }

    const fn signed(
        &self,
        unit: &'static str,
        [default, min, max]: [i32; 3],
        access: Access,
    ) -> Parameter {
        self.parameter(unit, Range::I32 { default, min, max }, access)
    }
}

/// A type that a parameter can have. The `row` of its [`Setting`] gives the unit
/// of the number that this takes.
trait FromValue: Copy {
    /// `None` when the value has another type or does not fit.
    fn from_value(value: Value) -> Option<Self>;
}

impl<T: FromValue> Setting<T> {
    /// The value in use.
    fn value(&self, values: &Values<COUNT>) -> T {
        // Every setting is in the table with its own type, so there is one.
        values
            .get(self.id)
            .and_then(T::from_value)
            .unwrap_or(self.bounds.default)
    }
}

impl Setting<Fraction> {
    const fn row(&self, access: Access) -> Parameter {
        let Bounds {
            default, min, max, ..
        } = self.bounds;
        let range = [
            default.as_hundredths_of_percent() as u32,
            min.as_hundredths_of_percent() as u32,
            max.as_hundredths_of_percent() as u32,
        ];
        self.unsigned("0.01 %", range, access)
    }
}

impl FromValue for Fraction {
    fn from_value(value: Value) -> Option<Self> {
        match value {
            Value::U32(value) => u16::try_from(value)
                .ok()
                .map(Self::from_hundredths_of_percent),
            _ => None,
        }
    }
}

impl Setting<Ratio> {
    const fn row(&self, access: Access) -> Parameter {
        let Bounds {
            default, min, max, ..
        } = self.bounds;
        let range = [
            default.as_thousandths() as u32,
            min.as_thousandths() as u32,
            max.as_thousandths() as u32,
        ];
        self.unsigned("0.001", range, access)
    }
}

impl FromValue for Ratio {
    fn from_value(value: Value) -> Option<Self> {
        match value {
            Value::U32(value) => u16::try_from(value).ok().map(Self::from_thousandths),
            _ => None,
        }
    }
}

impl Setting<Millimetres> {
    const fn row(&self, access: Access) -> Parameter {
        let Bounds {
            default, min, max, ..
        } = self.bounds;
        let range = [default.get() as u32, min.get() as u32, max.get() as u32];
        self.unsigned("mm", range, access)
    }
}

impl FromValue for Millimetres {
    fn from_value(value: Value) -> Option<Self> {
        match value {
            Value::U32(value) => u16::try_from(value).ok().map(Self::new),
            _ => None,
        }
    }
}

impl Setting<Speed> {
    const fn row(&self, access: Access) -> Parameter {
        let Bounds {
            default, min, max, ..
        } = self.bounds;
        let range = [
            default.as_deci_kmh() as u32,
            min.as_deci_kmh() as u32,
            max.as_deci_kmh() as u32,
        ];
        self.unsigned("0.1 km/h", range, access)
    }
}

impl FromValue for Speed {
    fn from_value(value: Value) -> Option<Self> {
        match value {
            Value::U32(value) => u16::try_from(value).ok().map(Self::from_deci_kmh),
            _ => None,
        }
    }
}

impl Setting<Duration> {
    const fn row(&self, access: Access) -> Parameter {
        let Bounds {
            default, min, max, ..
        } = self.bounds;
        let range = [default.as_millis(), min.as_millis(), max.as_millis()];
        self.unsigned("ms", range, access)
    }
}

impl FromValue for Duration {
    fn from_value(value: Value) -> Option<Self> {
        match value {
            Value::U32(value) => Some(Self::from_millis(value)),
            _ => None,
        }
    }
}

impl Setting<MillinewtonMetres> {
    const fn row(&self, access: Access) -> Parameter {
        let Bounds {
            default, min, max, ..
        } = self.bounds;
        let range = [default.get(), min.get(), max.get()];
        self.signed("mNm", range, access)
    }
}

impl FromValue for MillinewtonMetres {
    fn from_value(value: Value) -> Option<Self> {
        match value {
            Value::I32(value) => Some(Self::new(value)),
            _ => None,
        }
    }
}

impl Setting<Milliamperes> {
    const fn row(&self, access: Access) -> Parameter {
        let Bounds {
            default, min, max, ..
        } = self.bounds;
        let range = [default.get(), min.get(), max.get()];
        self.signed("mA", range, access)
    }
}

impl FromValue for Milliamperes {
    fn from_value(value: Value) -> Option<Self> {
        match value {
            Value::I32(value) => Some(Self::new(value)),
            _ => None,
        }
    }
}

impl Setting<Acceleration> {
    const fn row(&self, access: Access) -> Parameter {
        let Bounds {
            default, min, max, ..
        } = self.bounds;
        let range = [
            default.as_millimetres_per_second_squared(),
            min.as_millimetres_per_second_squared(),
            max.as_millimetres_per_second_squared(),
        ];
        self.signed("mm/s²", range, access)
    }
}

impl FromValue for Acceleration {
    fn from_value(value: Value) -> Option<Self> {
        match value {
            Value::I32(value) => Some(Self::from_millimetres_per_second_squared(value)),
            _ => None,
        }
    }
}

/// What the FRAM holds: the parameters in use, with what the service tool may do
/// with them, the odometer and the log of the faults.
#[derive(Debug)]
pub struct Settings {
    server: Server<COUNT>,
    /// The values of the server.
    config: Config,
    faults: Faults,
    odometer_store: OdometerStore,
    /// What was stored at start.
    odometer: Option<Distance>,
    /// The number of this wake, for the log.
    wake: u32,
    log: FaultLog,
}

impl Settings {
    /// Loads the parameters and the odometer at start, and counts this wake.
    /// `firmware` is the version of the running firmware.
    ///
    /// A new FRAM is no fault, and the defaults are then in use. They are also
    /// in use for every value that cannot be loaded, with
    /// [`Fault::ParametersNotLoaded`].
    pub fn load<M: Storage>(memory: &mut M, firmware: SemVer) -> Self {
        let (values, loaded) = STORE.load(memory, &TABLE);
        let is_complete = matches!(
            loaded,
            Loaded::Blank
                | Loaded::Saved {
                    out_of_bounds: None
                }
        );
        let mut faults = Faults::new();
        faults.raise_if(Fault::ParametersNotLoaded, !is_complete);

        let mut odometer_store = OdometerStore::new();
        let log = FaultLog::load(memory, FAULT_LOG.start);
        let mut wake_store = WakeStore::new();
        // The log goes on when the count is damaged.
        let stored = wake_store.load(memory).map_or(0, |StoredNumber(wake)| wake);
        let wake = stored.max(log.last_wake()).saturating_add(1);
        // Without the FRAM there is no log that needs the number.
        let _ = wake_store.save(memory, Some(StoredNumber(wake)));

        Self {
            config: Config::from(&values),
            server: Server::new(values, firmware),
            faults,
            odometer: odometer_store
                .load(memory)
                .map(|StoredNumber(metres)| Distance::from_metres(metres)),
            odometer_store,
            wake,
            log,
        }
    }

    /// The parameters for the next step. They have passed [`Config::check`].
    pub const fn config(&self) -> &Config {
        &self.config
    }

    /// What [`Settings::load`] found, for
    /// [`Vcm::with_faults`](crate::Vcm::with_faults). A save does not clear it.
    pub const fn faults(&self) -> Faults {
        self.faults
    }

    /// The odometer that [`Settings::load`] found, for
    /// [`Vcm::with_odometer`](crate::Vcm::with_odometer). `None` when it could
    /// not be read. A new FRAM has zero.
    pub const fn odometer(&self) -> Option<Distance> {
        self.odometer
    }

    /// Stores the odometer and a new fault of the last step. Call it after every
    /// step.
    ///
    /// While the FRAM does not answer, each call tries the odometer again, and a
    /// fault is lost. An unknown odometer is not stored.
    pub fn store<M: Storage>(&mut self, outputs: &Outputs, memory: &mut M) {
        let Outputs {
            speed,
            odometer,
            new_fault,
            ..
        } = outputs;
        let reading = odometer.map(|reading| StoredNumber(reading.as_metres()));
        let _ = self.odometer_store.save(memory, reading);
        if let Some(new) = new_fault {
            self.log.append(memory, new, self.wake, *speed, *odometer);
        }
    }

    /// Handles a request to `node`, as [`Settings::answer`] does for the VCM
    /// itself. The VCM also answers for its supervisor, see
    /// [`Outputs::answer_for_supervisor`]. `None` when it has no answer.
    pub fn answer_from<M: Storage>(
        &mut self,
        node: NodeId,
        request: Request,
        inputs: &mut Inputs,
        last: &Outputs,
        memory: &mut M,
    ) -> Option<Answer> {
        match node {
            NodeId::VCM => Some(self.answer(request, inputs, last, memory)),
            NodeId::VCM_SUPERVISOR => last.answer_for_supervisor(request),
            _ => None,
        }
    }

    /// Handles a request between two steps. `inputs` are those of the next step,
    /// which gets a new odometer reading through them. `last` is what the last
    /// step returned.
    pub fn answer<M: Storage>(
        &mut self,
        request: Request,
        inputs: &mut Inputs,
        last: &Outputs,
        memory: &mut M,
    ) -> Answer {
        let log = match request {
            Request::LogInfo => Some(self.log.info()),
            Request::ReadLog(word) => Some(self.log.word(memory, word)),
            Request::ClearLog if last.is_standing() => Some(self.log.clear(memory)),
            Request::ClearLog => Some(Err(Refusal::NotInSafeState)),
            _ => None,
        };
        if let Some(answer) = log {
            return answer.unwrap_or_else(|reason| Answer::refuse(request, reason));
        }

        if let Some(reading) = last.odometer {
            let kilometres = Value::U32(reading.as_kilometres());
            // The table has this live parameter.
            let _ = self.server.update_live(ODOMETER.id, kilometres);
        } else if request == Request::Read(ODOMETER.id) {
            return Answer::refuse(request, Refusal::NotKnown);
        }

        let answer = match self.server.handle(request, last.ecu_state()) {
            Action::Answer(answer) => answer,
            Action::Save => self.server.save(&STORE, memory),
            Action::Measure(measurement) => {
                let measured = self.measure(&measurement, inputs);
                self.server.finish_measurement(measurement, measured)
            }
            Action::WriteLive(write) => self.write_odometer(write, inputs, last, memory),
        };
        self.config = Config::from(self.server.values());
        answer
    }

    /// The only live parameter is the odometer. It is not written while the car
    /// moves, or may move.
    fn write_odometer<M: Storage>(
        &mut self,
        write: LiveWrite,
        inputs: &mut Inputs,
        last: &Outputs,
        memory: &mut M,
    ) -> Answer {
        if !last.is_standing() {
            let request = Request::write(write.id(), write.value());
            return Answer::refuse(request, Refusal::NotInSafeState);
        }
        let Value::U32(kilometres) = write.value() else {
            return self.server.finish_live_write(write, Err(()));
        };
        let reading = Distance::from_kilometres(kilometres);
        let number = StoredNumber(reading.as_metres());
        let stored = self.odometer_store.save(memory, Some(number));
        if stored.is_ok() {
            inputs.new_odometer = Some(reading);
        }
        self.server.finish_live_write(write, stored)
    }

    fn measure(&self, measurement: &Measurement, inputs: &Inputs) -> Option<Value> {
        let pedal = &self.config.pedal;
        let pins = inputs.analog.accelerator();
        let measured = match measurement.id() {
            id if id == REST.id => pedal.with_rest_from(&pins, &inputs.switches)?.rest,
            id if id == FULL.id => pedal.with_full_from(&pins, &inputs.switches)?.full,
            _ => return None,
        };
        Some(Value::U32(measured.as_hundredths_of_percent().into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// IDs, units and types are compatible with every other version for good.
    /// A new parameter is added to this list, and no line of it ever changes.
    #[test]
    fn an_id_keeps_its_parameter_and_its_unit() {
        let rows = [
            (1, "pedal rest position", "0.01 %"),
            (2, "pedal full position", "0.01 %"),
            (3, "time before the brake switches disagree", "ms"),
            (4, "gear ratio", "0.001"),
            (5, "final drive ratio", "0.001"),
            (6, "tyre circumference", "mm"),
            (7, "speed below which the car counts as stopped", "0.1 km/h"),
            (8, "maximum torque forward", "mNm"),
            (9, "speed limit forward, start", "0.1 km/h"),
            (10, "speed limit forward, end", "0.1 km/h"),
            (11, "maximum torque in reverse", "mNm"),
            (12, "speed limit in reverse, start", "0.1 km/h"),
            (13, "speed limit in reverse, end", "0.1 km/h"),
            (14, "travel where the driving torque starts", "0.01 %"),
            (15, "shape of the pedal map", "0.01 %"),
            (16, "regeneration, pedal released", "mNm"),
            (17, "regeneration, brake applied", "mNm"),
            (
                18,
                "speed from which the regeneration has its full value",
                "0.1 km/h",
            ),
            (19, "speed below which the regeneration is zero", "0.1 km/h"),
            (20, "time constant, growing torque", "ms"),
            (21, "time constant, falling torque", "ms"),
            (22, "lowest efficiency", "0.01 %"),
            (23, "current of the DC-DC converter", "mA"),
            (
                24,
                "deceleration below which the stop lamps are off",
                "mm/s²",
            ),
            (25, "time over which the deceleration is measured", "ms"),
            (26, "odometer", "km"),
        ];

        let table: Vec<_> = TABLE
            .parameters()
            .iter()
            .map(|parameter| (parameter.id.get(), parameter.name, parameter.unit))
            .collect();
        assert_eq!(table, rows);
    }

    #[test]
    fn only_the_calibration_of_the_pedal_needs_open_contactors() {
        for parameter in TABLE.parameters() {
            let access = match parameter.id.get() {
                1 | 2 => Access::Measured,
                _ => Access::Always,
            };
            assert_eq!(parameter.access, access, "{}", parameter.name);
        }
    }

    #[test]
    fn the_defaults_are_those_of_the_config_and_fit_together() {
        let config = Config::from(&Values::defaults(&TABLE));

        assert_eq!(config, Config::default());
        assert_eq!(config.check(), Ok(()));
    }

    /// The fields in the order and the units of the table.
    fn fields(config: &Config) -> [i64; COUNT - 1] {
        let fraction = |fraction: Fraction| i64::from(fraction.as_hundredths_of_percent());
        let ratio = |ratio: Ratio| i64::from(ratio.as_thousandths());
        let speed = |speed: Speed| i64::from(speed.as_deci_kmh());
        let time = |time: Duration| i64::from(time.as_millis());
        let torque = |torque: MillinewtonMetres| i64::from(torque.get());
        let Config {
            pedal,
            brake_disagreement_time,
            drivetrain,
            standstill_speed,
            torque: parameters,
            stop_lamps,
        } = config;
        let TorqueParameters {
            forward,
            reverse,
            pedal_map,
            regeneration,
            time_constants,
            losses,
        } = parameters;
        [
            fraction(pedal.rest),
            fraction(pedal.full),
            time(*brake_disagreement_time),
            ratio(drivetrain.gear),
            ratio(drivetrain.final_drive),
            i64::from(drivetrain.tyre_circumference.get()),
            speed(*standstill_speed),
            torque(forward.maximum),
            speed(forward.limit_start),
            speed(forward.limit_end),
            torque(reverse.maximum),
            speed(reverse.limit_start),
            speed(reverse.limit_end),
            fraction(pedal_map.drive_start),
            fraction(pedal_map.shape),
            torque(regeneration.released),
            torque(regeneration.braking),
            speed(regeneration.full_from),
            speed(regeneration.zero_below),
            time(time_constants.growing),
            time(time_constants.falling),
            fraction(losses.efficiency),
            i64::from(losses.dcdc_current.get()),
            i64::from(stop_lamps.deceleration.as_millimetres_per_second_squared()),
            time(stop_lamps.measuring_time),
        ]
    }

    /// Finds two settings that are mixed up, and a bound with the wrong unit.
    #[test]
    fn each_parameter_changes_only_its_own_field() {
        let is_saved = |parameter: &&Parameter| parameter.persistence == Persistence::Saved;
        for (index, parameter) in TABLE.parameters().iter().filter(is_saved).enumerate() {
            for value in [parameter.range.min(), parameter.range.max()] {
                let mut values = Values::defaults(&TABLE);
                assert!(values.set_checked(parameter.id, value));

                let mut expected = fields(&Config::default());
                expected[index] = match value {
                    Value::U32(value) => i64::from(value),
                    Value::I32(value) => i64::from(value),
                    Value::Bool(_) => panic!("not in the table"),
                };
                assert_eq!(
                    fields(&Config::from(&values)),
                    expected,
                    "{}",
                    parameter.name
                );
            }
        }
    }
}
