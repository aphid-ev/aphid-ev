use std::fmt;

/// A Markdown table with `N` columns.
pub struct Table<const N: usize> {
    pub header: [&'static str; N],
    pub rows: Vec<[String; N]>,
}

impl<const N: usize> Table<N> {
    fn write_row(f: &mut fmt::Formatter<'_>, cells: impl Iterator<Item = String>) -> fmt::Result {
        for cell in cells {
            write!(f, "| {cell} ")?;
        }
        writeln!(f, "|")
    }
}

impl<const N: usize> fmt::Display for Table<N> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        Self::write_row(f, self.header.iter().map(|cell| cell.to_string()))?;
        Self::write_row(f, self.header.iter().map(|_| "---".to_owned()))?;
        for row in &self.rows {
            // A bar would end the cell.
            Self::write_row(f, row.iter().map(|cell| cell.replace('|', "\\|")))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_table_is_markdown() {
        let table = Table {
            header: ["Code", "Meaning"],
            rows: vec![["1".into(), "a | b".into()], ["2".into(), "c".into()]],
        };
        assert_eq!(
            table.to_string(),
            "| Code | Meaning |\n| --- | --- |\n| 1 | a \\| b |\n| 2 | c |\n"
        );
    }
}
