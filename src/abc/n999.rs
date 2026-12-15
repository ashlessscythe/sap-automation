//! Pure stages of the `n999` scorecard report (macro rows 29-31, "999": the bins with errors,
//! LX03 variant `ERR_CHECK`, layout `check_err`; checked against the real run of 2026-12-14,
//! `tests/fixtures/n999/`).
//!
//! * `lx03`: the export in SAP's order (by plant) without the rows whose `storage_bin` is text
//!   (macro: filter `storage_bin` "`<>*`", delete hidden: only blank or numeric bins stay; the
//!   live comparison of 2026-12-15 dropped the `NOT-IN-BIN` rows, so the pivot has no `999`
//!   column). The macro's `SortCol storage_type` changes nothing in the observed output (same
//!   order as the export), so no sort is applied.
//! * `pivot`: plant rows, one column per storage type, counts of non-blank `time` cells, `0` where
//!   empty (the macro shows blanks), and a `total` column. No grand-total row (as every pivot of
//!   this tool).
#![allow(dead_code)]

use super::ops;
use super::table::Table;
use anyhow::Result;
use std::collections::{BTreeMap, BTreeSet};

/// Canonical headers of the LX03 list (`ERR_CHECK` layout), used for the header-only table of an
/// empty list.
pub const LX03_HEADERS: [&str; 11] = [
    "plant",
    "storage_location",
    "storage_type",
    "storage_bin",
    "material",
    "total_stock",
    "pick_quantity",
    "stock_for_putaway",
    "transfer_order_no",
    "gr_date",
    "time",
];

/// Header-only `lx03` (no error bins is a valid outcome).
pub fn empty_lx03() -> Table {
    Table::new(
        "lx03",
        LX03_HEADERS.iter().map(|s| s.to_string()).collect(),
        Vec::new(),
    )
}

/// Columns the stages need.
pub const REQUIRED: [&str; 4] = ["plant", "storage_type", "storage_bin", "time"];

/// Number text as a spreadsheet would treat it (`123`, `-5`, `1,234.5`).
fn is_number(s: &str) -> bool {
    s.trim().replace(',', "").parse::<f64>().is_ok()
}

/// Drop the rows whose `storage_bin` is text (a blank or numeric bin stays). Returns the table
/// without them.
pub fn drop_text_bins(lx03: &Table) -> Result<Table> {
    let b = lx03.col("storage_bin")?;
    let rows = lx03
        .rows
        .iter()
        .filter(|r| r[b].trim().is_empty() || is_number(&r[b]))
        .cloned()
        .collect();
    Ok(Table::new("lx03", lx03.headers.clone(), rows))
}

/// Wide pivot: `plant`, one column per storage type (ascending, numbers by value), `total`.
pub fn pivot(lx03: &Table) -> Result<Table> {
    let (p, s, t) = (
        lx03.col("plant")?,
        lx03.col("storage_type")?,
        lx03.col("time")?,
    );
    let mut plants: BTreeMap<String, String> = BTreeMap::new(); // lowercase -> label
    let mut types: BTreeSet<String> = BTreeSet::new();
    let mut counts: BTreeMap<(String, String), usize> = BTreeMap::new();
    for r in &lx03.rows {
        let (plant, typ) = (r[p].trim().to_string(), r[s].trim().to_string());
        let lc = plant.to_lowercase();
        plants.entry(lc.clone()).or_insert(plant);
        types.insert(typ.clone());
        if !r[t].trim().is_empty() {
            *counts.entry((lc, typ)).or_insert(0) += 1;
        }
    }
    let mut types: Vec<String> = types.into_iter().collect();
    types.sort_by(|a, b| {
        ops::cmp_values(a, b).unwrap_or_else(|| a.to_lowercase().cmp(&b.to_lowercase()))
    });
    let mut headers = vec!["plant".to_string()];
    headers.extend(types.iter().cloned());
    headers.push("total".to_string());
    let rows = plants
        .iter()
        .map(|(lc, label)| {
            let mut row = vec![label.clone()];
            let mut total = 0;
            for ty in &types {
                let n = counts.get(&(lc.clone(), ty.clone())).copied().unwrap_or(0);
                total += n;
                row.push(n.to_string());
            }
            row.push(total.to_string());
            row
        })
        .collect();
    Ok(Table::new("pivot", headers, rows))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(rows: &[[&str; 3]]) -> Table {
        Table::new(
            "lx03",
            ["plant", "storage_type", "time"]
                .iter()
                .map(|s| s.to_string())
                .collect(),
            rows.iter()
                .map(|r| r.iter().map(|s| s.to_string()).collect())
                .collect(),
        )
    }

    #[test]
    fn pivot_counts_time_per_plant_and_type() {
        let x = t(&[
            ["PL2", "921", "10:00:00"],
            ["PL1", "921", "10:00:00"],
            ["PL1", "999", "11:00:00"],
            ["PL1", "921", ""],
            ["PL2", "921", "12:00:00"],
        ]);
        let p = pivot(&x).unwrap();
        assert_eq!(p.headers, ["plant", "921", "999", "total"]);
        assert_eq!(
            p.rows,
            vec![vec!["PL1", "1", "1", "2"], vec!["PL2", "2", "0", "2"]]
        );
    }

    #[test]
    fn text_bins_are_dropped_numeric_and_blank_stay() {
        let x = Table::new(
            "lx03",
            ["plant", "storage_type", "storage_bin", "time"]
                .iter()
                .map(|s| s.to_string())
                .collect(),
            [
                ["A", "921", "9055643815", "1"],
                ["A", "999", "NOT-IN-BIN", "2"],
                ["B", "921", "", "3"],
                ["B", "921", "A-01", "4"],
            ]
            .iter()
            .map(|r| r.iter().map(|s| s.to_string()).collect())
            .collect(),
        );
        let y = drop_text_bins(&x).unwrap();
        let t: Vec<&str> = y.rows.iter().map(|r| r[3].as_str()).collect();
        assert_eq!(t, ["1", "3"]);
    }

    #[test]
    fn pivot_of_nothing_has_only_plant_and_total() {
        let p = pivot(&t(&[])).unwrap();
        assert_eq!(p.headers, ["plant", "total"]);
        assert!(p.rows.is_empty());
    }
}
