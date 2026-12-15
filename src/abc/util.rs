//! Pure stages of the `util` scorecard report (macro rows 49-55, LX04 "Warehouse Capacity Used").
//!
//! The macro reads the LX04 overview off the screen for each variant and writes one summary row per
//! variant (`occupied`, `empty`, `usage`, `load`); the per-variant sheets it also kept are not
//! written. The summary row is the row of the configured storage type (owner: only one type
//! matters; a variant without it is an error, never a silent blank).
//!
//! Checked against the real run of 2026-12-15 (`tests/fixtures/util/`): the macro summary of seven
//! variants.
#![allow(dead_code)]

use super::table::Table;
use anyhow::{anyhow, Result};

/// Columns of the table read from the screen.
pub const SCREEN_HEADERS: [&str; 6] = [
    "typ",
    "storage_type_name",
    "occupied",
    "empty",
    "usage",
    "load",
];

/// Columns of the `summary` table.
pub const SUMMARY_HEADERS: [&str; 5] = ["variant", "occupied", "empty", "usage", "load"];

/// Screen number text -> plain number text (`3,955` -> `3955`, `94.08`, `0.00` -> `0`). Text that
/// is not a number is kept (trimmed).
pub fn clean_number(s: &str) -> String {
    let t = s.trim().replace([',', ' '], "");
    match t.parse::<f64>() {
        Ok(f) if f.is_finite() => super::inv::fmt_num(f),
        _ => s.trim().to_string(),
    }
}

/// The rows read from the screen as a table (numbers cleaned).
pub fn screen_table(rows: &[[String; 6]]) -> Table {
    let body = rows
        .iter()
        .map(|r| {
            vec![
                r[0].trim().to_string(),
                r[1].trim().to_string(),
                clean_number(&r[2]),
                clean_number(&r[3]),
                clean_number(&r[4]),
                clean_number(&r[5]),
            ]
        })
        .collect();
    Table::new(
        "lx04",
        SCREEN_HEADERS.iter().map(|s| s.to_string()).collect(),
        body,
    )
}

/// The summary row of `variant`: the screen row whose storage type is `storage_type`
/// (case-insensitive).
pub fn summary_row(variant: &str, screen: &Table, storage_type: &str) -> Result<Vec<String>> {
    let (t, o, e, u, l) = (
        screen.col("typ")?,
        screen.col("occupied")?,
        screen.col("empty")?,
        screen.col("usage")?,
        screen.col("load")?,
    );
    match screen
        .rows
        .iter()
        .find(|r| r[t].trim().eq_ignore_ascii_case(storage_type.trim()))
    {
        Some(r) if [o, e, u, l].iter().any(|c| r[*c].trim().is_empty()) => Err(anyhow!(
            "variant {variant}: the row of storage type '{storage_type}' is incomplete (occupied '{}', empty '{}', usage '{}', load '{}'): not all labels were read",
            r[o], r[e], r[u], r[l]
        )),
        Some(r) => Ok(vec![
            variant.to_string(),
            r[o].clone(),
            r[e].clone(),
            r[u].clone(),
            r[l].clone(),
        ]),
        None => Err(anyhow!(
            "variant {variant}: no row for storage type '{storage_type}' (found: {})",
            screen
                .rows
                .iter()
                .map(|r| r[t].as_str())
                .collect::<Vec<_>>()
                .join(", ")
        )),
    }
}

/// The `summary` table from its rows.
pub fn summary_table(rows: Vec<Vec<String>>) -> Table {
    Table::new(
        "summary",
        SUMMARY_HEADERS.iter().map(|s| s.to_string()).collect(),
        rows,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(a: [&str; 6]) -> [String; 6] {
        a.map(str::to_string)
    }

    #[test]
    fn numbers_are_cleaned_like_the_macro_sheet() {
        assert_eq!(clean_number(" 3,955 "), "3955");
        assert_eq!(clean_number("94.08"), "94.08");
        assert_eq!(clean_number("0.00"), "0");
        assert_eq!(clean_number("n/a"), "n/a");
    }

    #[test]
    fn the_wanted_storage_type_row_is_picked() {
        let t = screen_table(&[
            row(["ST02", "Other", "1", "2", "3", "4"]),
            row(["ST01", "Racks", "3,955", "249", "94.08", "0.00"]),
        ]);
        assert_eq!(
            summary_row("V1", &t, "st01").unwrap(),
            ["V1", "3955", "249", "94.08", "0"]
        );
        let e = summary_row("V1", &t, "ST09").unwrap_err().to_string();
        assert!(e.contains("ST09") && e.contains("ST02, ST01"), "{e}");
        // a row with missing labels is an error, never a blank summary cell
        let t = screen_table(&[row(["ST01", "Racks", "3,955", "249", "", ""])]);
        let e = summary_row("V1", &t, "ST01").unwrap_err().to_string();
        assert!(e.contains("incomplete"), "{e}");
    }
}
