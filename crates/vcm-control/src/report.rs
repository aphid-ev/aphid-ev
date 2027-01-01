//! What the other nodes on CAN2 learn about the latched faults.

use crate::fault::{Fault, Faults, Reaction};
use can2::{
    BlockReason, Bms, BmsReason, BmsState, BmsStatus, FAULT_STATUS_PERIOD_MS, FaultReport,
    FaultStatus, OpenReason, TripReason,
};
use ecu_core::{Duration, Instant, Timeout};

const PERIOD: Duration = Duration::from_millis(FAULT_STATUS_PERIOD_MS);

/// The first reason that one BMS gave for each fault that has one.
#[derive(Debug, Clone)]
struct BmsReasons {
    bms: Bms,
    block: Option<BlockReason>,
    open_request: Option<OpenReason>,
    trip: Option<TripReason>,
    /// The faults that the log has from this BMS, or without a reason.
    logged: Faults,
}

impl BmsReasons {
    const fn new(bms: Bms) -> Self {
        Self {
            bms,
            block: None,
            open_request: None,
            trip: None,
            logged: Faults::new(),
        }
    }

    /// Takes the reasons in `status` for the faults that are latched.
    fn update(&mut self, faults: Faults, status: &BmsStatus) {
        match status.state {
            // It has a fault of its own, `SafePowerLost`.
            BmsState::Following | BmsState::Blocked(BlockReason::SafePowerLost) => {}
            BmsState::Blocked(reason) if faults.contains(Fault::BmsBlocked) => {
                self.block.get_or_insert(reason);
            }
            BmsState::Tripped(reason) if faults.contains(Fault::BmsTrip) => {
                self.trip.get_or_insert(reason);
            }
            BmsState::Blocked(_) | BmsState::Tripped(_) => {}
        }
        if faults.contains(Fault::BmsOpenRequest) {
            self.open_request = self.open_request.or(status.open_request);
        }
    }

    /// Whether a report with `bms` is about this BMS. One without is about both.
    fn concerns(&self, bms: Option<(Bms, BmsReason)>) -> bool {
        bms.is_none_or(|(bms, _)| bms == self.bms)
    }

    fn reason(&self, fault: Fault) -> Option<(Bms, BmsReason)> {
        let reason = match fault {
            Fault::BmsBlocked => self.block.map(BmsReason::Block),
            Fault::BmsOpenRequest => self.open_request.map(BmsReason::OpenRequest),
            Fault::BmsTrip => self.trip.map(BmsReason::Trip),
            _ => None,
        };
        Some((self.bms, reason?))
    }
}

/// Goes through the latched faults, one message at a time.
#[derive(Debug, Clone)]
pub(crate) struct FaultReporter {
    front: BmsReasons,
    rear: BmsReasons,
    /// The position and the count in the last message.
    position: u8,
    count: u8,
    /// Runs from the last message.
    period: Option<Timeout>,
}

impl FaultReporter {
    pub(crate) const fn new() -> Self {
        Self {
            front: BmsReasons::new(Bms::Front),
            rear: BmsReasons::new(Bms::Rear),
            position: 0,
            count: 0,
            period: None,
        }
    }

    /// Runs every step, with the last status of each BMS that is present. Gives
    /// the message to send in this step, every [`FAULT_STATUS_PERIOD_MS`].
    pub(crate) fn step(
        &mut self,
        now: Instant,
        faults: Faults,
        front: Option<&BmsStatus>,
        rear: Option<&BmsStatus>,
    ) -> Option<FaultStatus> {
        for (reasons, status) in [(&mut self.front, front), (&mut self.rear, rear)] {
            if let Some(status) = status {
                reasons.update(faults, status);
            }
        }
        if self.period.is_some_and(|period| !period.is_expired(now)) {
            return None;
        }
        self.period = Some(Timeout::started(now, PERIOD));

        let count = u8::try_from(self.reports(faults).count()).unwrap_or(u8::MAX);
        if self.count != count || self.position >= count {
            self.count = count;
            self.position = 0;
        }
        let report = self.reports(faults).nth(self.position.into());
        Some(report.map_or(FaultStatus::NoFault, |(fault, bms)| {
            self.position += 1;
            FaultStatus::Latched(FaultReport {
                code: can2::FaultCode::Known(fault),
                severity: Reaction::from(fault).into(),
                bms,
                position: self.position,
                count,
            })
        }))
    }

    /// The next latched fault that is not in the log yet, and marks it as
    /// logged. The log gets each of the reports once.
    pub(crate) fn next_new(&mut self, faults: Faults) -> Option<(Fault, Option<(Bms, BmsReason)>)> {
        let (fault, bms) = self.reports(faults).find(|&(fault, bms)| {
            let mut reasons = [&self.front, &self.rear].into_iter();
            !reasons.any(|reasons| reasons.concerns(bms) && reasons.logged.contains(fault))
        })?;
        for reasons in [&mut self.front, &mut self.rear] {
            if reasons.concerns(bms) {
                reasons.logged.raise(fault);
            }
        }
        Some((fault, bms))
    }

    /// Each latched fault, once for each BMS that gave a reason for it.
    fn reports(&self, faults: Faults) -> impl Iterator<Item = (Fault, Option<(Bms, BmsReason)>)> {
        ecu_core::Fault::ALL
            .iter()
            .copied()
            .filter(move |&fault| faults.contains(fault))
            .flat_map(|fault: Fault| {
                let reasons = [self.front.reason(fault), self.rear.reason(fault)];
                let without = reasons.iter().all(Option::is_none).then_some((fault, None));
                let with = reasons
                    .into_iter()
                    .flatten()
                    .map(move |reason| (fault, Some(reason)));
                without.into_iter().chain(with)
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use can2::{FaultCode, Severity};

    fn status(state: BmsState) -> BmsStatus {
        BmsStatus {
            state,
            ..BmsStatus::default()
        }
    }

    /// The reports of the next `count` messages, as fault, BMS, position and
    /// count.
    type Row = (Fault, Option<(Bms, BmsReason)>, u8, u8);

    struct Bench {
        reporter: FaultReporter,
        now: u32,
    }

    impl Bench {
        fn new() -> Self {
            Self {
                reporter: FaultReporter::new(),
                now: 0,
            }
        }

        /// Steps until a message goes out.
        fn next(&mut self, faults: Faults, packs: [Option<&BmsStatus>; 2]) -> FaultStatus {
            loop {
                let now = Instant::from_millis(self.now);
                self.now += 10;
                let [front, rear] = packs;
                if let Some(status) = self.reporter.step(now, faults, front, rear) {
                    return status;
                }
            }
        }

        fn rows(&mut self, faults: Faults, count: usize) -> Vec<Row> {
            (0..count)
                .map(|_| match self.next(faults, [None; 2]) {
                    FaultStatus::Latched(FaultReport {
                        code: FaultCode::Known(fault),
                        bms,
                        position,
                        count,
                        ..
                    }) => (fault, bms, position, count),
                    other => panic!("{other:?}"),
                })
                .collect()
        }
    }

    #[test]
    fn a_message_goes_out_every_200_ms_also_without_a_fault() {
        let mut reporter = FaultReporter::new();
        for now in (0..2_000).step_by(10) {
            let sent = reporter.step(Instant::from_millis(now), Faults::new(), None, None);
            assert_eq!(sent, (now % 200 == 0).then_some(FaultStatus::NoFault));
        }
    }

    #[test]
    fn the_messages_go_through_the_faults_in_turn() {
        let faults = Faults::only(Fault::GearLever)
            .with(Fault::InverterLost)
            .with(Fault::MonitorMainLost);
        assert_eq!(
            Bench::new().rows(faults, 5),
            [
                (Fault::InverterLost, None, 1, 3),
                (Fault::GearLever, None, 2, 3),
                (Fault::MonitorMainLost, None, 3, 3),
                (Fault::InverterLost, None, 1, 3),
                (Fault::GearLever, None, 2, 3),
            ]
        );
    }

    #[test]
    fn a_new_fault_starts_the_turn_again() {
        let mut bench = Bench::new();
        let faults = Faults::only(Fault::InverterLost).with(Fault::GearLever);
        assert_eq!(bench.rows(faults, 1), [(Fault::InverterLost, None, 1, 2)]);
        assert_eq!(
            bench.rows(faults.with(Fault::MonitorLost), 3),
            [
                (Fault::MonitorLost, None, 1, 3),
                (Fault::InverterLost, None, 2, 3),
                (Fault::GearLever, None, 3, 3),
            ]
        );
    }

    #[test]
    fn every_fault_at_once_gets_a_turn() {
        let mut faults = Faults::new();
        for &fault in ecu_core::Fault::ALL {
            faults.raise(fault);
        }
        let all: &[Fault] = ecu_core::Fault::ALL;
        let sent = Bench::new().rows(faults, all.len());
        assert!(sent.iter().map(|(fault, ..)| fault).eq(all));
    }

    #[test]
    fn two_bms_that_trip_have_a_report_each() {
        let mut bench = Bench::new();
        let faults = Faults::only(Fault::BmsTrip);
        let front = status(BmsState::Tripped(TripReason::CurrentHigh));
        let rear = status(BmsState::Tripped(TripReason::OpenRequestIgnored));
        bench.next(faults, [Some(&front), Some(&rear)]);

        let trip = |reason| BmsReason::Trip(reason);
        assert_eq!(
            bench.rows(faults, 2),
            [
                (
                    Fault::BmsTrip,
                    Some((Bms::Rear, trip(TripReason::OpenRequestIgnored))),
                    2,
                    2
                ),
                (
                    Fault::BmsTrip,
                    Some((Bms::Front, trip(TripReason::CurrentHigh))),
                    1,
                    2
                ),
            ]
        );
    }

    /// The reason stays when the BMS has none any more, or another.
    #[test]
    fn the_first_reason_stays() {
        let mut bench = Bench::new();
        let faults = Faults::only(Fault::BmsOpenRequest);
        for open_request in [
            Some(OpenReason::TemperatureHigh),
            Some(OpenReason::CellVoltageLow),
            None,
        ] {
            let rear = BmsStatus {
                open_request,
                ..status(BmsState::Following)
            };
            bench.next(faults, [None, Some(&rear)]);
        }
        let reason = BmsReason::OpenRequest(OpenReason::TemperatureHigh);
        assert_eq!(
            bench.rows(faults, 1),
            [(Fault::BmsOpenRequest, Some((Bms::Rear, reason)), 1, 1)]
        );
    }

    /// A BMS that has started is blocked, which is no fault at that time.
    #[test]
    fn a_reason_without_its_fault_is_not_taken() {
        let mut bench = Bench::new();
        let started = status(BmsState::Blocked(BlockReason::Started));
        let sent = bench.next(Faults::new(), [Some(&started); 2]);
        assert_eq!(sent, FaultStatus::NoFault);

        assert_eq!(
            bench.rows(Faults::only(Fault::BmsBlocked), 1),
            [(Fault::BmsBlocked, None, 1, 1)]
        );
    }

    #[test]
    fn the_severity_follows_the_reaction() {
        for (fault, severity) in [
            (Fault::GearLever, Severity::CheckLater),
            (Fault::PedalHomeOpen, Severity::NoRestart),
            (Fault::WeldedContactor, Severity::Stop),
            (Fault::InverterLost, Severity::Stop),
            (Fault::InterlockOpen, Severity::Stop),
        ] {
            match Bench::new().next(Faults::only(fault), [None; 2]) {
                FaultStatus::Latched(report) => assert_eq!(report.severity, severity),
                FaultStatus::NoFault => panic!("{fault:?} is not sent"),
            }
        }
    }

    /// The BMS that trips later has an entry of its own.
    #[test]
    fn the_log_gets_each_report_once() {
        let mut reporter = FaultReporter::new();
        let mut step = |faults, packs: [Option<&BmsStatus>; 2]| {
            let [front, rear] = packs;
            reporter.step(Instant::ZERO, faults, front, rear);
            reporter.next_new(faults)
        };
        let trip = |reason| Some(BmsReason::Trip(reason));
        let front = status(BmsState::Tripped(TripReason::CurrentHigh));
        let rear = status(BmsState::Tripped(TripReason::OpenRequestIgnored));

        assert_eq!(step(Faults::new(), [None; 2]), None);
        let faults = Faults::only(Fault::BmsTrip).with(Fault::GearLever);
        let none: [Option<&BmsStatus>; 2] = [None; 2];
        assert_eq!(
            step(faults, [Some(&front), None]),
            Some((Fault::GearLever, None))
        );
        assert_eq!(
            step(faults, none),
            Some((
                Fault::BmsTrip,
                Some(Bms::Front).zip(trip(TripReason::CurrentHigh))
            ))
        );
        assert_eq!(step(faults, none), None);
        assert_eq!(
            step(faults, [Some(&front), Some(&rear)]),
            Some((
                Fault::BmsTrip,
                Some(Bms::Rear).zip(trip(TripReason::OpenRequestIgnored))
            ))
        );
        assert_eq!(step(faults, [Some(&front), Some(&rear)]), None);
    }

    /// A fault that got its reason late is not stored twice.
    #[test]
    fn a_reason_that_comes_later_gives_no_second_entry() {
        let mut reporter = FaultReporter::new();
        let faults = Faults::only(Fault::BmsTrip);
        assert_eq!(reporter.next_new(faults), Some((Fault::BmsTrip, None)));

        let front = status(BmsState::Tripped(TripReason::CurrentHigh));
        reporter.step(Instant::ZERO, faults, Some(&front), None);
        assert_eq!(reporter.next_new(faults), None);
    }
}
