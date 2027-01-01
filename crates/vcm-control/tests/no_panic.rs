//! The step function does not panic, whatever it is given.

use aphid_can::{
    AliveCounter, BlockReason, Bms, BmsMeasurements, BmsState, BmsStatus, Contactors, Message,
    OpenReason, PackVoltage, StateOfCharge, StringCurrent, TripReason,
};
use ecu_core::{Application, Distance, Instant, Milliamperes, MillinewtonMetres, Millivolts};
use ev_can::InverterStatus;
use parameters::SemVer;
use proptest::prelude::*;
use vcm_common::link::{
    Accelerator, Header, Sequence, SupervisorFault, SupervisorState, SupervisorToMain,
};
use vcm_control::inputs::{Analog, Received, Switches};
use vcm_control::service::{Job, ServiceFrames};
use vcm_control::{Config, Inputs, Vcm};

fn millivolts() -> impl Strategy<Value = Millivolts> {
    any::<u32>().prop_map(Millivolts::new)
}

fn switches() -> impl Strategy<Value = Switches> {
    any::<[bool; 13]>().prop_map(
        |[
            ign,
            crank,
            brake1,
            brake2,
            d1,
            d2,
            r1,
            r2,
            pedal_home,
            park_brake,
            interlock,
            lock_fb,
            chg_stop,
        ]| {
            Switches {
                ign,
                crank,
                brake1,
                brake2,
                d1,
                d2,
                r1,
                r2,
                pedal_home,
                park_brake,
                interlock,
                lock_fb,
                chg_stop,
            }
        },
    )
}

fn analog() -> impl Strategy<Value = Analog> {
    [
        millivolts(),
        millivolts(),
        millivolts(),
        millivolts(),
        millivolts(),
        millivolts(),
        millivolts(),
    ]
    .prop_map(
        |[
            accel1,
            accel2,
            accel_supply,
            b_plus,
            safe_power,
            pp,
            high_side_sense,
        ]| Analog {
            accel1,
            accel2,
            accel_supply,
            b_plus,
            safe_power,
            pp,
            high_side_sense,
        },
    )
}

fn inverter_status() -> impl Strategy<Value = InverterStatus> {
    (
        millivolts(),
        any::<i32>().prop_map(MillinewtonMetres::new),
        any::<Option<i16>>(),
        any::<u8>(),
    )
        .prop_map(|(dc_link, torque, rpm, error)| InverterStatus {
            dc_link,
            torque,
            rpm,
            error,
        })
}

fn supervisor() -> impl Strategy<Value = SupervisorToMain> {
    let fault = prop_oneof![
        Just(SupervisorFault::InterlockOpen),
        Just(SupervisorFault::MainLost),
        Just(SupervisorFault::TorqueRequestLost),
        Just(SupervisorFault::AcceleratorSignal),
        Just(SupervisorFault::AcceleratorSupply),
        Just(SupervisorFault::TorqueRequest),
        Just(SupervisorFault::DirectionChange),
        Just(SupervisorFault::StopIgnored),
    ];
    let state = prop_oneof![
        Just(SupervisorState::Init),
        Just(SupervisorState::Active),
        fault.clone().prop_map(SupervisorState::Stopping),
        fault.prop_map(SupervisorState::Fault),
    ];
    let header =
        (any::<u16>(), proptest::option::of(any::<u16>())).prop_map(|(sequence, echo)| Header {
            sequence: Sequence::new(sequence),
            echo: echo.map(Sequence::new),
        });
    let accelerator =
        [millivolts(), millivolts(), millivolts()].prop_map(|[signal1, signal2, supply]| {
            Accelerator {
                signal1,
                signal2,
                supply,
            }
        });
    (
        header,
        state,
        any::<[bool; 2]>(),
        accelerator,
        any::<[u8; 3]>(),
    )
        .prop_map(
            |(header, state, [safe_power, interlock], accelerator, [major, minor, patch])| {
                SupervisorToMain {
                    header,
                    state,
                    safe_power,
                    interlock,
                    accelerator,
                    firmware: SemVer {
                        major,
                        minor,
                        patch,
                    },
                }
            },
        )
}

/// A status or measurements from either BMS, with any content that decodes.
fn bms_message() -> impl Strategy<Value = Message> {
    let bms = prop_oneof![Just(Bms::Front), Just(Bms::Rear)];
    let status = (
        any::<[bool; 6]>(),
        prop_oneof![
            Just(BmsState::Following),
            Just(BmsState::Blocked(BlockReason::CommandLost)),
            Just(BmsState::Blocked(BlockReason::Started)),
            Just(BmsState::Blocked(BlockReason::NotPrecharged)),
            Just(BmsState::Tripped(TripReason::CurrentHigh)),
        ],
        proptest::option::of(Just(OpenReason::CurrentHigh)),
        any::<[i32; 2]>(),
        any::<u8>(),
    )
        .prop_map(
            |(
                [
                    negative,
                    positive,
                    precharge,
                    safe_power,
                    stack_voltage_fault,
                    contact_mismatch,
                ],
                state,
                open_request,
                [discharge, charge],
                state_of_charge,
            )| BmsStatus {
                state,
                contactors: Contactors {
                    negative,
                    positive,
                    precharge,
                },
                safe_power,
                stack_voltage_fault,
                contact_mismatch,
                open_request,
                discharge_limit: Milliamperes::new(discharge).into(),
                charge_limit: Milliamperes::new(charge).into(),
                state_of_charge: StateOfCharge::from_half_percent(state_of_charge),
            },
        );
    let measurements =
        (any::<[u16; 2]>(), any::<i16>()).prop_map(|([stack, output], current)| BmsMeasurements {
            stack: PackVoltage::from_centivolts(stack),
            output: PackVoltage::from_centivolts(output),
            current: StringCurrent::from_deciamperes(current),
        });

    prop_oneof![
        (bms.clone(), status).prop_map(|(bms, status)| Message::BmsStatus(bms, status)),
        (bms, measurements)
            .prop_map(|(bms, measurements)| Message::BmsMeasurements(bms, measurements)),
    ]
}

fn service_frames() -> impl Strategy<Value = ServiceFrames> {
    let job = prop_oneof![Just(Job::Inverter), Just(Job::Supervisor)];
    proptest::option::weighted(0.05, job).prop_map(|requested| ServiceFrames { requested })
}

fn received() -> impl Strategy<Value = Received> {
    (
        proptest::option::of(inverter_status()),
        proptest::collection::vec((bms_message(), any::<u8>()), 0..8),
        proptest::option::of(supervisor()),
        proptest::bool::weighted(0.05),
        service_frames(),
    )
        .prop_map(
            |(inverter_status, bms_messages, supervisor, reset_requested, service)| {
                let mut received = Received {
                    inverter_status,
                    supervisor,
                    reset_requested,
                    service,
                    ..Received::default()
                };
                for (message, counter) in bms_messages {
                    received.receive_aphid_can(message, AliveCounter::new(counter));
                }
                received
            },
        )
}

fn inputs() -> impl Strategy<Value = Inputs> {
    let new_odometer = proptest::option::of(any::<u32>().prop_map(Distance::from_metres));
    (switches(), analog(), received(), new_odometer).prop_map(
        |(switches, analog, received, new_odometer)| Inputs {
            new_odometer,
            switches,
            analog,
            received,
        },
    )
}

proptest! {
    /// Arbitrary inputs at arbitrary times, the clock's wrap included.
    #[test]
    fn step_does_not_panic(
        wake in any::<u32>(),
        steps in proptest::collection::vec((any::<u32>(), inputs()), 1..200),
    ) {
        let mut vcm = Vcm::new(Instant::from_millis(wake));
        let config = Config::default();
        for (now, inputs) in steps {
            vcm.step(Instant::from_millis(now), &inputs, &config);
        }
    }

    /// Arbitrary inputs at the 10 ms period, across the wrap of the clock.
    #[test]
    fn step_does_not_panic_at_its_period(
        wake in (u32::MAX - 1_000)..=u32::MAX,
        inputs in proptest::collection::vec(inputs(), 1..300),
    ) {
        let mut vcm = Vcm::new(Instant::from_millis(wake));
        let config = Config::default();
        for (step, inputs) in (0u32..).zip(inputs) {
            let now = Instant::from_millis(wake.wrapping_add(step * 10));
            vcm.step(now, &inputs, &config);
        }
    }
}
