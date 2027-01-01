//! An app and an ECU that talk over frames, with tables of different age.

mod common;

use common::*;
use parameters::{
    Action, Answer, EcuState, Frame, NodeId, ParameterId, Refusal, Request, Server, Table, Value,
};

/// An ECU with [`TABLE`] and a memory, as the firmware connects them.
struct Ecu {
    node: NodeId,
    server: Server<4>,
    memory: Memory,
}

impl Ecu {
    fn start(memory: Memory) -> Self {
        let mut memory = memory;
        let (values, _) = STORE.load(&mut memory, &TABLE);
        Self {
            node: NodeId::VCM,
            server: Server::new(values, VERSION),
            memory,
        }
    }

    fn receive(&mut self, frame: &Frame) -> Option<Frame> {
        let (node, request) = Request::from_frame(frame).ok()?;
        if node != self.node {
            return None;
        }
        let answer = match self.server.handle(request, EcuState::Safe) {
            Action::Answer(answer) => answer,
            Action::Save => self.server.save(&STORE, &mut self.memory),
            Action::Measure(measurement) => self
                .server
                .finish_measurement(measurement, Some(Value::U32(600))),
            Action::WriteLive(write) => self.server.finish_live_write(write, Ok::<(), ()>(())),
        };
        Some(answer.to_frame(self.node))
    }
}

fn ask(ecu: &mut Ecu, request: Request) -> Answer {
    let frame = ecu.receive(&request.to_frame(NodeId::VCM)).unwrap();
    let (node, answer) = Answer::from_frame(&frame).unwrap();
    assert_eq!(node, NodeId::VCM);
    answer
}

/// What an app with `table` shows: each value, or why there is none.
fn read_all<const N: usize>(
    ecu: &mut Ecu,
    table: &'static Table<N>,
) -> Vec<(ParameterId, Result<Value, Refusal>)> {
    table
        .parameters()
        .iter()
        .map(|parameter| {
            let value = match ask(ecu, Request::Read(parameter.id)) {
                Answer::Read { id, bits } => {
                    assert_eq!(id, parameter.id);
                    Ok(parameter.range.value_from_bits(bits).unwrap())
                }
                Answer::Refused { reason, .. } => Err(reason),
                answer => panic!("{answer:?}"),
            };
            (parameter.id, value)
        })
        .collect()
}

fn same_table<const N: usize>(ecu: &mut Ecu, table: &'static Table<N>) -> bool {
    match ask(ecu, Request::Info) {
        Answer::Info(info) => info.fingerprint == table.fingerprint(),
        answer => panic!("{answer:?}"),
    }
}

#[test]
fn a_value_written_by_the_app_is_there_after_a_restart() {
    let mut ecu = Ecu::start(Memory::blank());
    assert!(same_table(&mut ecu, &TABLE));

    let request = Request::write(TEMPERATURE, Value::I32(-100));
    // Sent again, as when the first answer is lost.
    for _ in 0..2 {
        assert_eq!(
            ask(&mut ecu, request),
            Answer::Written {
                id: TEMPERATURE,
                bits: Value::I32(-100).to_bits()
            }
        );
        assert_eq!(ask(&mut ecu, Request::Save), Answer::Saved);
    }

    let mut ecu = Ecu::start(ecu.memory);
    assert_eq!(
        read_all(&mut ecu, &TABLE),
        [
            (PEDAL, Ok(Value::U32(500))),
            (TEMPERATURE, Ok(Value::I32(-100))),
            (FAN, Ok(Value::Bool(true))),
            (ODOMETER, Ok(Value::U32(0))),
        ]
    );
}

#[test]
fn a_value_that_is_not_saved_is_lost_in_a_restart() {
    let mut ecu = Ecu::start(Memory::blank());
    ask(&mut ecu, Request::write(PEDAL, Value::U32(700)));

    let mut ecu = Ecu::start(ecu.memory);

    assert_eq!(
        ask(&mut ecu, Request::Read(PEDAL)),
        Answer::Read {
            id: PEDAL,
            bits: 500
        }
    );
}

#[test]
fn an_older_app_reads_what_it_knows() {
    static OLDER: Table<2> = Table::new([PEDAL_ROW, TEMPERATURE_ROW]);
    let mut ecu = Ecu::start(Memory::blank());

    assert!(!same_table(&mut ecu, &OLDER));
    assert_eq!(
        read_all(&mut ecu, &OLDER),
        [
            (PEDAL, Ok(Value::U32(500))),
            (TEMPERATURE, Ok(Value::I32(-50))),
        ]
    );
}

#[test]
fn a_newer_app_is_told_what_the_ecu_does_not_have_or_allow() {
    use parameters::{Parameter, Range};

    const NEW: ParameterId = ParameterId::new(6);
    static NEWER: Table<3> = Table::new([
        Parameter {
            range: Range::U32 {
                default: 500,
                min: 0,
                max: 6_000,
            },
            ..PEDAL_ROW
        },
        FAN_ROW,
        Parameter { id: NEW, ..FAN_ROW },
    ]);
    let mut ecu = Ecu::start(Memory::blank());

    assert!(!same_table(&mut ecu, &NEWER));
    assert_eq!(
        read_all(&mut ecu, &NEWER),
        [
            (PEDAL, Ok(Value::U32(500))),
            (FAN, Ok(Value::Bool(true))),
            (NEW, Err(Refusal::UnknownParameter)),
        ]
    );
    let request = Request::write(PEDAL, Value::U32(5_500));
    assert_eq!(
        ask(&mut ecu, request),
        Answer::refuse(request, Refusal::OutOfBounds)
    );
}

#[test]
fn a_request_to_another_node_is_not_answered() {
    let mut ecu = Ecu::start(Memory::blank());

    assert_eq!(ecu.receive(&Request::Info.to_frame(NodeId::DISPLAY)), None);
}
