//! The true and the reported state of the battery, as a line of a CSV file.

use std::fmt;

use aphid_can::{Bms, BmsState, BmsStatus};
use bms_control::state_of_charge::{CellEstimate, ChargeEstimate};
use ecu_core::{Fraction, Milliamperes};

use crate::simulation::Simulation;

/// One pack at one time.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PackReport {
    /// The true state of charge of the lowest and the highest cell, from 0
    /// to 1.
    pub charge: (f64, f64),
    /// What the filter of the BMS has for its lowest cell.
    pub estimate: Option<CellEstimate>,
    /// The true voltage of the lowest and the highest cell in V.
    pub cells: (f64, f64),
    /// The true temperature of the coldest and the warmest cell in °C.
    pub temperature: (f64, f64),
    /// The string current that the BMS sends in A.
    pub measured_current: Option<f64>,
    /// How many cells the BMS discharges to balance them.
    pub balancing: usize,
    /// What the BMS sends.
    pub status: BmsStatus,
}

impl PackReport {
    fn new(simulation: &Simulation, bms: Bms) -> Self {
        let pack = simulation.pack(bms);
        let outputs = simulation.controller(bms).outputs();
        Self {
            charge: pack.charge_range(),
            estimate: simulation
                .controller(bms)
                .application(simulation.now())
                .and_then(|(application, _)| application.estimate())
                .map(ChargeEstimate::lowest),
            cells: pack.voltage_range(simulation.current()),
            temperature: pack.temperature_range(),
            measured_current: outputs
                .measurements
                .current
                .map(|current| f64::from(current.as_deciamperes()) / 10.0),
            balancing: outputs.balancing.iter().flatten().filter(|on| **on).count(),
            status: outputs.status,
        }
    }

    /// The names of the columns, without the name of the pack.
    const COLUMNS: [&str; 14] = [
        "charge_low",
        "charge_high",
        "charge_estimated",
        "charge_variance",
        "charge_reported",
        "current_measured_a",
        "discharge_limit_a",
        "charge_limit_a",
        "cell_low_v",
        "cell_high_v",
        "temperature_low_c",
        "temperature_high_c",
        "balancing_cells",
        "state",
    ];
}

impl fmt::Display for PackReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let amperes = |limit| f64::from(Milliamperes::from(limit).get()) / 1_000.0;
        write!(f, "{:.5},{:.5},", self.charge.0, self.charge.1)?;
        // Empty while the BMS does not know it.
        match self.estimate {
            Some(cell) => write!(f, "{:.5},{:.3e},", cell.charge(), cell.variance())?,
            None => write!(f, ",,")?,
        }
        if let Some(charge) = self.status.state_of_charge {
            let hundredths = Fraction::from(charge).as_hundredths_of_percent();
            write!(f, "{:.3}", f64::from(hundredths) / 10_000.0)?;
        }
        write!(f, ",")?;
        if let Some(current) = self.measured_current {
            write!(f, "{current:.1}")?;
        }
        write!(
            f,
            ",{:.1},{:.1},{:.4},{:.4},{:.1},{:.1},{},{}",
            amperes(self.status.discharge_limit),
            amperes(self.status.charge_limit),
            self.cells.0,
            self.cells.1,
            self.temperature.0,
            self.temperature.1,
            self.balancing,
            match self.status.state {
                BmsState::Following => "following",
                BmsState::Blocked(_) => "blocked",
                BmsState::Tripped(_) => "tripped",
            }
        )
    }
}

/// The whole battery at one time.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Report {
    /// Since the start of the run.
    pub seconds: f64,
    /// The true string current in A, positive out of the battery.
    pub current: f64,
    pub front: PackReport,
    pub rear: PackReport,
}

impl Report {
    pub fn new(simulation: &Simulation) -> Self {
        Self {
            seconds: simulation.seconds(),
            current: simulation.current(),
            front: PackReport::new(simulation, Bms::Front),
            rear: PackReport::new(simulation, Bms::Rear),
        }
    }

    /// The first line of the CSV file.
    pub fn header() -> String {
        let packs = ["front", "rear"]
            .into_iter()
            .flat_map(|pack| PackReport::COLUMNS.map(|column| format!("{pack}_{column}")));
        ["time_s", "current_a"]
            .into_iter()
            .map(String::from)
            .chain(packs)
            .collect::<Vec<_>>()
            .join(",")
    }
}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{:.0},{:.2},{},{}",
            self.seconds, self.current, self.front, self.rear
        )
    }
}
