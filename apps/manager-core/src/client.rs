//! The service tool's side of the parameter protocol. The ECU's side is
//! [`parameters::Server`].

use std::time::Duration;

use boot_protocol::{NodeId, SemVer, WAKEUP_WINDOW_MS};
use parameters::{Answer, Info, LogWord, PROTOCOL_VERSION, Parameter, Refusal, Request, Value};
use tokio::time::Instant;

use crate::bus::{Bus, BusError, Frame};
use crate::table::EcuTable;

/// Why a request has no result.
#[derive(Debug, thiserror::Error)]
pub enum RequestError {
    #[error(transparent)]
    Bus(#[from] BusError),
    #[error(
        "node {} did not answer. It may be off, not connected or waiting in its bootloader",
        .0.get()
    )]
    NoAnswer(NodeId),
    /// Nothing has changed in the ECU.
    #[error("node {} refused: {reason}", .node.get())]
    Refused { node: NodeId, reason: Refusal },
    /// Nothing was sent that could change the ECU.
    #[error(
        "node {} has version {version} of the parameter protocol and this program has version \
         {PROTOCOL_VERSION}, so it changes nothing there",
        .node.get()
    )]
    LaterProtocol { node: NodeId, version: u8 },
    /// The value does not have the type of the parameter.
    #[error("node {} answered with {bits:#x}, which is no value of this parameter", .node.get())]
    BadValue { node: NodeId, bits: u32 },
}

/// Sends requests to one ECU, one at a time.
///
/// A request without an answer is repeated, which the protocol allows for every
/// one of them. An ECU that may be asleep is woken first, see
/// [`WAKE_TIMEOUT`](Self::WAKE_TIMEOUT). An ECU with a later version of the protocol can be read but not
/// changed.
pub struct Client<'a, B> {
    bus: &'a mut B,
    node: NodeId,
    /// What the ECU said about its protocol, once it has been asked.
    protocol_version: Option<u8>,
    /// The last request was repeated, so the ECU may still answer it.
    is_answer_late: bool,
    /// When the ECU last answered something, so that it is known to be awake.
    answered: Option<Instant>,
    /// Until when a sleeping ECU may take to answer, if something has woken it
    /// already.
    awake_by: Option<Instant>,
}

impl<'a, B: Bus> Client<'a, B> {
    /// How long to wait before a request is repeated. The VCM answers one request
    /// in each step of 10 ms.
    pub const ANSWER_TIMEOUT: Duration = Duration::from_millis(100);
    /// How often a request is sent before this gives up.
    pub const ATTEMPTS: usize = 3;
    /// How long an ECU that may be asleep gets to answer. It covers the longest
    /// wait in the bootloader and as much again for the start of the ECU.
    ///
    /// The BMS and the display wake when a frame has a certain pattern of bits,
    /// and not every request has it. The one for the firmware version has it for
    /// every node, so it is sent until the ECU answers. See "CAN transceiver" on
    /// the `bms` wiki page.
    pub const WAKE_TIMEOUT: Duration = Duration::from_millis(2 * WAKEUP_WINDOW_MS as u64);
    /// How long after an answer the ECU is surely awake. It may go to sleep 5 s
    /// after a request.
    const AWAKE: Duration = Duration::from_secs(4);

    pub fn new(bus: &'a mut B, node: NodeId) -> Self {
        Self {
            bus,
            node,
            protocol_version: None,
            is_answer_late: false,
            answered: None,
            awake_by: None,
        }
    }

    /// A client for an ECU that was woken at `woken`, by a request for the
    /// firmware version to any ECU on the bus.
    pub(crate) fn woken_at(bus: &'a mut B, node: NodeId, woken: Instant) -> Self {
        Self {
            awake_by: Some(woken + Self::WAKE_TIMEOUT),
            ..Self::new(bus, node)
        }
    }

    pub fn node(&self) -> NodeId {
        self.node
    }

    /// The bus and the ECU, to go on with something other than requests.
    pub(crate) fn into_parts(self) -> (&'a mut B, NodeId) {
        (self.bus, self.node)
    }

    pub async fn info(&mut self) -> Result<Info, RequestError> {
        let info = self
            .ask(Request::Info, |answer| match answer {
                Answer::Info(info) => Some(info),
                _ => None,
            })
            .await?;
        self.protocol_version = Some(info.protocol_version);
        Ok(info)
    }

    /// The VCM main MCU answers this for its supervisor. It also wakes an ECU.
    pub async fn firmware_version(&mut self) -> Result<SemVer, RequestError> {
        self.ask(Request::FirmwareVersion, |answer| match answer {
            Answer::FirmwareVersion(version) => Some(version),
            _ => None,
        })
        .await
    }

    /// The value in use. It can be outside the limits in `parameter`, when the
    /// firmware has other ones.
    pub async fn read(&mut self, parameter: &Parameter) -> Result<Value, RequestError> {
        let bits = self
            .ask(Request::Read(parameter.id), |answer| match answer {
                Answer::Read { id, bits } if id == parameter.id => Some(bits),
                _ => None,
            })
            .await?;
        self.value(parameter, bits)
    }

    /// The value of every parameter in `table`, or why the ECU has none to give,
    /// such as for a parameter that its firmware does not have.
    pub async fn read_all(
        &mut self,
        table: &EcuTable,
    ) -> Result<Vec<(&'static Parameter, Result<Value, Refusal>)>, RequestError> {
        let mut values = Vec::with_capacity(table.parameters().len());
        for parameter in table.parameters() {
            let value = match self.read(parameter).await {
                Ok(value) => Ok(value),
                Err(RequestError::Refused { reason, .. }) => Err(reason),
                Err(error) => return Err(error),
            };
            values.push((parameter, value));
        }
        Ok(values)
    }

    /// Changes the value in use, and returns it as the ECU has it now. It is lost
    /// at the next reset unless it is [saved](Self::save). Only the ECU checks the
    /// limits.
    pub async fn write(
        &mut self,
        parameter: &Parameter,
        value: Value,
    ) -> Result<Value, RequestError> {
        self.check_protocol().await?;
        let bits = self
            .ask(Request::write(parameter.id, value), |answer| match answer {
                Answer::Written { id, bits } if id == parameter.id => Some(bits),
                _ => None,
            })
            .await?;
        self.value(parameter, bits)
    }

    /// Sets a parameter to what the ECU measures now, and returns that value.
    pub async fn measure(&mut self, parameter: &Parameter) -> Result<Value, RequestError> {
        self.check_protocol().await?;
        let bits = self
            .ask(Request::Measure(parameter.id), |answer| match answer {
                Answer::Measured { id, bits } if id == parameter.id => Some(bits),
                _ => None,
            })
            .await?;
        self.value(parameter, bits)
    }

    /// Stores the values in use, so that they are kept without power.
    pub async fn save(&mut self) -> Result<(), RequestError> {
        self.check_protocol().await?;
        self.ask(Request::Save, |answer| {
            (answer == Answer::Saved).then_some(())
        })
        .await
    }

    /// Puts the defaults in use. They are not saved.
    pub async fn restore_defaults(&mut self) -> Result<(), RequestError> {
        self.check_protocol().await?;
        self.ask(Request::RestoreDefaults, |answer| {
            (answer == Answer::DefaultsRestored).then_some(())
        })
        .await
    }

    /// How many entries the fault log can hold, and the number of the newest one.
    /// 0 is an empty log.
    pub async fn log_info(&mut self) -> Result<(u16, u32), RequestError> {
        self.ask(Request::LogInfo, |answer| match answer {
            Answer::LogInfo { capacity, newest } => Some((capacity, newest)),
            _ => None,
        })
        .await
    }

    pub async fn log_word(&mut self, asked: LogWord) -> Result<u32, RequestError> {
        self.ask(Request::ReadLog(asked), |answer| match answer {
            Answer::LogWord { word, bits } if word == asked => Some(bits),
            _ => None,
        })
        .await
    }

    pub async fn clear_log(&mut self) -> Result<(), RequestError> {
        self.check_protocol().await?;
        self.ask(Request::ClearLog, |answer| {
            (answer == Answer::LogCleared).then_some(())
        })
        .await
    }

    fn value(&self, parameter: &Parameter, bits: u32) -> Result<Value, RequestError> {
        parameter
            .range
            .value_from_bits(bits)
            .ok_or(RequestError::BadValue {
                node: self.node,
                bits,
            })
    }

    /// Refuses to change an ECU with a later version of the protocol.
    async fn check_protocol(&mut self) -> Result<(), RequestError> {
        let version = match self.protocol_version {
            Some(version) => version,
            None => self.info().await?.protocol_version,
        };
        if version > PROTOCOL_VERSION {
            return Err(RequestError::LaterProtocol {
                node: self.node,
                version,
            });
        }
        Ok(())
    }

    fn may_be_asleep(&self) -> bool {
        self.answered
            .is_none_or(|answered| answered.elapsed() > Self::AWAKE)
    }

    /// Waits until the ECU answers anything, also that it does not know the
    /// request.
    async fn wake(&mut self) -> Result<(), RequestError> {
        match self.firmware_version().await {
            Ok(_) | Err(RequestError::Refused { .. }) => Ok(()),
            Err(error) => Err(error),
        }
    }

    /// Wakes the ECU if it may be asleep, and then sends `request` until it is
    /// answered. `result` takes what was asked for
    /// out of the answer, and gives `None` for the answer to something else.
    async fn ask<T>(
        &mut self,
        request: Request,
        result: impl Fn(Answer) -> Option<T>,
    ) -> Result<T, RequestError> {
        let mut give_up = Instant::now();
        if self.may_be_asleep() {
            if request == Request::FirmwareVersion {
                let awake_by = self.awake_by.take();
                give_up = awake_by.unwrap_or(give_up + Self::WAKE_TIMEOUT);
            } else {
                Box::pin(self.wake()).await?;
            }
        }
        if self.is_answer_late {
            self.drop_late_answers().await?;
        }

        let frame = request.to_frame(self.node);
        let frame = Frame::new(frame.id, &frame.data).expect("requests have standard identifiers");
        let mut attempts = 0;
        while attempts < Self::ATTEMPTS || Instant::now() < give_up {
            self.is_answer_late = attempts > 0;
            attempts += 1;
            let deadline = Instant::now() + Self::ANSWER_TIMEOUT;
            self.bus.send_until(deadline, &[frame]).await?;

            while let Some(answer) = self.next_answer(deadline).await? {
                if let Answer::Refused { reason, .. } = answer
                    && answer == Answer::refuse(request, reason)
                {
                    return Err(RequestError::Refused {
                        node: self.node,
                        reason,
                    });
                }
                if let Some(result) = result(answer) {
                    return Ok(result);
                }
            }
        }

        self.is_answer_late = true;
        Err(RequestError::NoAnswer(self.node))
    }

    /// The next answer of this ECU, whatever it answers.
    async fn next_answer(&mut self, deadline: Instant) -> Result<Option<Answer>, BusError> {
        while let Some(frame) = self.bus.receive_until(deadline).await? {
            let Ok(data) = frame.data().try_into() else {
                continue;
            };
            let frame = parameters::Frame {
                id: frame.id(),
                data,
            };
            if let Ok((node, answer)) = Answer::from_frame(&frame)
                && node == self.node
            {
                self.answered = Some(Instant::now());
                return Ok(Some(answer));
            }
        }
        Ok(None)
    }

    /// Waits until the ECU has been quiet for a while. It answers each repetition
    /// of a request, and a write of another value to the same parameter would
    /// take such an answer for its own.
    async fn drop_late_answers(&mut self) -> Result<(), BusError> {
        while self
            .next_answer(Instant::now() + Self::ANSWER_TIMEOUT)
            .await?
            .is_some()
        {}
        self.is_answer_late = false;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::simulation::{Node, SimulatedBus};
    use boot_protocol::EcuType;
    use parameters::{Access, ParameterId, Persistence, Range, Table};
    use tokio::time::sleep;

    const VERSION: SemVer = SemVer {
        major: 0,
        minor: 1,
        patch: 0,
    };

    fn table() -> EcuTable {
        EcuTable::of(EcuType::VcmMain).unwrap()
    }

    /// A parameter of the VCM by its name.
    fn parameter(name: &str) -> &'static Parameter {
        let mut parameters = table().parameters().iter();
        parameters
            .find(|parameter| parameter.name == name)
            .unwrap_or_else(|| panic!("no {name}"))
    }

    fn torque() -> &'static Parameter {
        parameter("maximum torque forward")
    }

    /// A car whose VCM is changed by `change`.
    fn car(change: impl FnOnce(&mut Node)) -> SimulatedBus {
        let mut bus = SimulatedBus::car(VERSION);
        change(bus.node_mut(NodeId::VCM).unwrap());
        bus
    }

    fn refusal<T: std::fmt::Debug>(result: Result<T, RequestError>) -> Refusal {
        match result {
            Err(RequestError::Refused { reason, .. }) => reason,
            other => panic!("{other:?}"),
        }
    }

    /// The rest of the car keeps sending its messages in the meantime.
    #[tokio::test(start_paused = true)]
    async fn writes_and_saves() {
        let mut bus = car(|_| {});
        let mut vcm = Client::new(&mut bus, NodeId::VCM);
        let lower = torque().range.min();

        assert_eq!(vcm.firmware_version().await.unwrap(), VERSION);
        assert_eq!(vcm.read(torque()).await.unwrap(), torque().range.default());
        assert_eq!(vcm.write(torque(), lower).await.unwrap(), lower);
        assert!(vcm.info().await.unwrap().unsaved_changes);
        vcm.save().await.unwrap();
        assert!(!vcm.info().await.unwrap().unsaved_changes);

        vcm.restore_defaults().await.unwrap();
        assert_eq!(vcm.read(torque()).await.unwrap(), torque().range.default());
    }

    #[tokio::test(start_paused = true)]
    async fn measures_and_reads_the_log() {
        let mut bus = car(|node| {
            node.change_answers(|answer| match answer {
                Answer::Refused { id, .. } => Answer::Measured { id, bits: 900 },
                answer => answer,
            });
        });
        let mut vcm = Client::new(&mut bus, NodeId::VCM);

        // The simulated pedal cannot be measured.
        let rest = parameter("pedal rest position");
        assert_eq!(vcm.measure(rest).await.unwrap(), Value::U32(900));

        let (capacity, _) = vcm.log_info().await.unwrap();
        assert!(capacity > 0);
        vcm.clear_log().await.unwrap();
        assert_eq!(vcm.log_info().await.unwrap(), (capacity, 0));
    }

    #[tokio::test(start_paused = true)]
    async fn repeats_a_request_whose_answer_is_lost() {
        let lost = Client::<SimulatedBus>::ATTEMPTS - 1;
        let mut bus = car(|node| node.lose_answers(lost));
        let mut vcm = Client::new(&mut bus, NodeId::VCM);

        assert_eq!(vcm.firmware_version().await.unwrap(), VERSION);
        assert_eq!(bus.sent(), lost + 1);
    }

    #[tokio::test(start_paused = true)]
    async fn gives_up_on_a_silent_ecu() {
        let mut bus = car(Node::switch_off);
        let begin = Instant::now();

        let result = Client::new(&mut bus, NodeId::VCM).info().await;

        let error = result.unwrap_err();
        assert!(matches!(error, RequestError::NoAnswer(NodeId::VCM)));
        assert_eq!(
            error.to_string(),
            "node 0 did not answer. It may be off, not connected or waiting in its bootloader"
        );
        assert!(begin.elapsed() < Duration::from_secs(2));
    }

    /// The simulated node only wakes at a request for the version, and its
    /// bootloader runs first. Nothing else on the bus wakes it.
    #[tokio::test(start_paused = true)]
    async fn wakes_an_ecu_before_the_first_request() {
        let mut bus = SimulatedBus::car(VERSION);
        bus.node_mut(NodeId::FRONT_BMS).unwrap().sleep();

        let info = Client::new(&mut bus, NodeId::FRONT_BMS).info().await;

        assert!(!info.unwrap().unsaved_changes);
    }

    #[tokio::test(start_paused = true)]
    async fn wakes_an_ecu_again_after_a_pause() {
        let mut bus = SimulatedBus::car(VERSION);
        let mut bms = Client::new(&mut bus, NodeId::FRONT_BMS);
        bms.info().await.unwrap();

        // It is still awake, and is not asked for its version again.
        sleep(Duration::from_secs(3)).await;
        bms.info().await.unwrap();
        let answered = bms.answered;
        assert_eq!(bus.sent(), 3);

        sleep(Duration::from_secs(6)).await;
        bus.node_mut(NodeId::FRONT_BMS).unwrap().sleep();
        let mut bms = Client {
            answered,
            ..Client::new(&mut bus, NodeId::FRONT_BMS)
        };
        bms.info().await.unwrap();
    }

    /// Such a firmware is awake, and must not be taken for one that is not.
    #[tokio::test(start_paused = true)]
    async fn an_ecu_that_does_not_tell_its_version_can_be_read() {
        let mut bus = car(|node| {
            node.change_answers(|answer| match answer {
                Answer::FirmwareVersion(_) => {
                    Answer::refuse(Request::FirmwareVersion, Refusal::UnknownCommand)
                }
                answer => answer,
            });
        });

        let value = Client::new(&mut bus, NodeId::VCM).read(torque()).await;

        assert_eq!(value.unwrap(), torque().range.default());
    }

    /// Nobody acknowledges, so the interface takes no more frames at some point.
    #[tokio::test(start_paused = true)]
    async fn gives_up_on_an_empty_bus() {
        let mut bus = SimulatedBus::new([]);
        for _ in 0..50 {
            let result = Client::new(&mut bus, NodeId::VCM).info().await;
            assert!(matches!(result, Err(RequestError::NoAnswer(_))));
        }
    }

    /// The first write is refused twice, because it was repeated. The second
    /// refusal must not reach the next write.
    #[tokio::test(start_paused = true)]
    async fn an_answer_to_a_repeated_request_is_not_taken_for_the_next() {
        let mut bus = car(|node| {
            node.delay_answers(Client::<SimulatedBus>::ANSWER_TIMEOUT * 3 / 2);
        });
        let mut vcm = Client::new(&mut bus, NodeId::VCM);
        let lower = torque().range.min();

        let refused = vcm.write(torque(), Value::I32(i32::MAX)).await;
        assert_eq!(refusal(refused), Refusal::OutOfBounds);
        assert_eq!(vcm.write(torque(), lower).await.unwrap(), lower);
    }

    #[tokio::test(start_paused = true)]
    async fn the_vcm_refuses_what_it_should() {
        let mut bus = car(|_| {});
        let mut vcm = Client::new(&mut bus, NodeId::VCM);
        let rest = parameter("pedal rest position");
        let start = parameter("speed limit forward, start");
        let end = parameter("speed limit forward, end");

        let too_much = vcm.write(torque(), Value::I32(i32::MAX)).await;
        assert_eq!(refusal(too_much), Refusal::OutOfBounds);
        let measured = vcm.write(rest, rest.range.default()).await;
        assert_eq!(refusal(measured), Refusal::OnlyMeasured);
        let not_measured = vcm.measure(torque()).await;
        assert_eq!(refusal(not_measured), Refusal::NotMeasurable);
        vcm.write(start, start.range.max()).await.unwrap_err();
        let conflict = vcm.write(end, end.range.min()).await;
        assert_eq!(refusal(conflict), Refusal::Conflict);

        let bms = Client::new(&mut bus, NodeId::FRONT_BMS).log_info().await;
        assert_eq!(refusal(bms), Refusal::UnknownCommand);
    }

    #[tokio::test(start_paused = true)]
    async fn every_refusal_has_its_own_words() {
        let mut texts = Vec::new();
        for reason in (1..).map_while(|status| Refusal::try_from(status).ok()) {
            let mut bus = car(|node| {
                node.change_answers(move |answer| match answer {
                    Answer::Saved => Answer::refuse(Request::Save, reason),
                    answer => answer,
                });
            });

            let error = Client::new(&mut bus, NodeId::VCM).save().await.unwrap_err();

            let text = error.to_string();
            assert_eq!(text, format!("node 0 refused: {reason}"));
            assert!(!texts.contains(&text), "{text}");
            texts.push(text);
        }
        assert_eq!(texts.len(), 9);
    }

    #[tokio::test(start_paused = true)]
    async fn a_parameter_that_the_firmware_does_not_have_does_not_stop_the_others() {
        static NEWER: Table<2> = Table::new([
            Parameter {
                id: ParameterId::new(8),
                name: "known",
                unit: "mNm",
                range: Range::I32 {
                    default: 0,
                    min: 0,
                    max: 1,
                },
                access: Access::Always,
                persistence: Persistence::Saved,
            },
            Parameter {
                id: ParameterId::new(999),
                name: "new",
                unit: "",
                range: Range::Bool { default: false },
                access: Access::Always,
                persistence: Persistence::Saved,
            },
        ]);
        let newer = EcuTable::from(&NEWER);
        let mut bus = car(|_| {});
        let mut vcm = Client::new(&mut bus, NodeId::VCM);

        assert!(!newer.is_that_of(&vcm.info().await.unwrap()));
        assert!(table().is_that_of(&vcm.info().await.unwrap()));

        let values = vcm.read_all(&newer).await.unwrap();
        // Its value is outside the limits of this table.
        assert_eq!(values[0].1, Ok(torque().range.default()));
        assert_eq!(values[1].1, Err(Refusal::UnknownParameter));
    }

    #[tokio::test(start_paused = true)]
    async fn an_ecu_with_a_later_protocol_is_read_but_not_changed() {
        let mut bus = car(|node| {
            node.change_answers(|answer| match answer {
                Answer::Info(info) => Answer::Info(Info {
                    protocol_version: PROTOCOL_VERSION + 1,
                    ..info
                }),
                answer => answer,
            });
        });
        let mut vcm = Client::new(&mut bus, NodeId::VCM);
        let default = torque().range.default();

        for result in [
            vcm.write(torque(), torque().range.min()).await.map(|_| ()),
            vcm.measure(torque()).await.map(|_| ()),
            vcm.save().await,
            vcm.restore_defaults().await,
            vcm.clear_log().await,
        ] {
            assert!(
                matches!(result, Err(RequestError::LaterProtocol { version: 2, .. })),
                "{result:?}"
            );
        }
        assert_eq!(vcm.read(torque()).await.unwrap(), default);
    }
}
