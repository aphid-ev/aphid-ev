//! The tables of the `faults` page.

use aphid_can::Fault;
use strum::VariantArray;

use crate::table::Table;

/// The faults that one MCU of the VCM finds.
pub fn faults(from_supervisor: bool) -> Table<4> {
    Table {
        header: ["Code", "Fault", "What the VCM has seen", "Probable causes"],
        rows: Fault::VARIANTS
            .iter()
            .filter(|fault| fault.is_from_supervisor() == from_supervisor)
            .map(|&fault| {
                let text = fault.text();
                [
                    (fault as u8).to_string(),
                    text.name.into(),
                    text.description.into(),
                    text.causes.join(" "),
                ]
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_fault_is_in_one_of_the_tables() {
        let (main, supervisor) = (faults(false), faults(true));
        assert_eq!(
            main.rows.len() + supervisor.rows.len(),
            Fault::VARIANTS.len()
        );
        assert_eq!(main.rows[0][..2], ["1", "Interlock open"]);
        assert_eq!(supervisor.rows[0][..2], ["64", "Supervisor interlock open"]);
    }
}
