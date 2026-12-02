//! Pure stages of the `nc_tsp` report (spec 5.8, 8.1, 9.4; decision 9 in 7.0; owner decisions
//! D-1..D-7 in `docs/private/nc_tsp_notes.md`).
//!
//! Input is the ZMDESNR user-activity export (columns matched by sanitised header name, see
//! `raw::load_export_canonical("nc_tsp", ..)`), output the four tables `orig`, `tsp`, `main`,
//! `pivot`. No SAP access, no clock, no console.
//!
//! * `filter_a` (macro `tsp_zmdesnr_filter_a`, "filter whse, container"): `status`, `warehouse_number`
//!   and a container that matches none of the excluded wildcard patterns -> `orig`.
//! * `filter_b` (`tsp_zmdesnr_filter_b`, "orphans"): `parent_serial_number` blank and `pallet` not `1` -> `tsp`.
//! * `remove_first_per_bin` (decision 9, the macro's off-by-one is fixed): stable case-insensitive
//!   sort by `storage_bin`, then the FIRST row of every distinct bin is dropped (bins with one
//!   row disappear) -> `main`.
//! * `pivot` (D-3): long form, one row per `created_on` x `plant`, count of non-blank `serial_`,
//!   over `main`.
//!
//! The site-specific container patterns are NOT in code: they come from configuration
//! (`NcTspRules::excluded_containers`); the default is only `KC*`.
#![allow(dead_code)]

use super::ops::{self, Crit, Which};
use super::table::Table;
use anyhow::Result;
use std::collections::BTreeMap;

/// Config-driven rules of the report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NcTspRules {
    /// Required `status` (default `TSP`), compared case-insensitively.
    pub status: String,
    /// Required `warehouse_number` (default `E01`), compared case-insensitively.
    pub warehouse: String,
    /// Excel-style wildcard patterns (`*`, `?`, case-insensitive); a row whose `container`
    /// matches any of them is dropped by `filter_a`. Default: `KC*` only.
    pub excluded_containers: Vec<String>,
    /// `pallet` value that `filter_b` drops (default `1`).
    pub pallet_excluded: String,
}

impl Default for NcTspRules {
    fn default() -> Self {
        NcTspRules {
            status: "TSP".to_string(),
            warehouse: "E01".to_string(),
            excluded_containers: vec!["KC*".to_string()],
            pallet_excluded: "1".to_string(),
        }
    }
}

/// The four output tables of one run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NcTspTables {
    pub orig: Table,
    pub tsp: Table,
    pub main: Table,
    pub pivot: Table,
}

/// Label of a blank pivot key (as in the other pivots, sorts last).
pub const BLANK_LABEL: &str = "(blank)";

fn keep_rows(t: &Table, name: &str, keep: impl Fn(&[String]) -> bool) -> Table {
    let rows: Vec<Vec<String>> = t.rows.iter().filter(|r| keep(r)).cloned().collect();
    Table::new(name, t.headers.clone(), rows)
}

fn eq_ci(a: &str, b: &str) -> bool {
    a.trim().eq_ignore_ascii_case(b.trim())
}

/// `filter_a`: `status` = rule AND `warehouse_number` = rule AND `container` matches none of the
/// excluded patterns. The `*` totals row of the export (blank status) falls out here. Row order
/// is kept.
pub fn filter_a(t: &Table, rules: &NcTspRules) -> Result<Table> {
    let (st, wh, ct) = (
        t.col("status")?,
        t.col("warehouse_number")?,
        t.col("container")?,
    );
    let patterns: Vec<&str> = rules
        .excluded_containers
        .iter()
        .map(|p| p.trim())
        .filter(|p| !p.is_empty())
        .collect();
    Ok(keep_rows(t, "orig", |r| {
        eq_ci(&r[st], &rules.status)
            && eq_ci(&r[wh], &rules.warehouse)
            && !patterns
                .iter()
                .any(|p| ops::wildcard_match(p, r[ct].trim()))
    }))
}

/// `filter_b` ("orphans"): `parent_serial_number` blank AND `pallet` <> the excluded value
/// (`1`). A blank pallet passes. Row order is kept.
pub fn filter_b(t: &Table, rules: &NcTspRules) -> Result<Table> {
    let (pa, pt) = (t.col("parent_serial_number")?, t.col("pallet")?);
    let not_pallet = Crit::Ne(rules.pallet_excluded.trim().to_string());
    Ok(keep_rows(t, "tsp", |r| {
        r[pa].trim().is_empty() && not_pallet.matches(&r[pt])
    }))
}

/// Decision 9: stable, case-insensitive sort by `storage_bin` (rows of a bin keep their SAP
/// order, blank bins last), then the FIRST row of every distinct bin is removed, the last bin
/// included. Returns a new table named `main`.
pub fn remove_first_per_bin(t: &Table) -> Result<Table> {
    let mut m = ops::copy_table(t, "main");
    ops::sort_by(&mut m, &[("storage_bin", false)])?;
    ops::remove_one(&mut m, "storage_bin", Which::First)?;
    Ok(m)
}

/// Long-form pivot over `t` (normally `main`): `created_on`, `plant`, `count` = number of
/// non-blank `serial_` per pair. Sorted by date ascending (ISO), then plant A-Z; blank labels
/// are `(blank)` and sort last.
pub fn pivot(t: &Table) -> Result<Table> {
    let (d, p, s) = (t.col("created_on")?, t.col("plant")?, t.col("serial_")?);
    // key: (date blank, date, plant blank, plant lowercase) -> (labels, count)
    type Key = (bool, String, bool, String);
    let mut groups: BTreeMap<Key, (String, String, usize)> = BTreeMap::new();
    for r in &t.rows {
        let (date, plant) = (r[d].trim(), r[p].trim());
        let key = (
            date.is_empty(),
            date.to_string(),
            plant.is_empty(),
            plant.to_lowercase(),
        );
        let e = groups
            .entry(key)
            .or_insert_with(|| (date.to_string(), plant.to_string(), 0));
        if !r[s].trim().is_empty() {
            e.2 += 1;
        }
    }
    let label = |v: &str| {
        if v.is_empty() {
            BLANK_LABEL.to_string()
        } else {
            v.to_string()
        }
    };
    let rows = groups
        .into_values()
        .map(|(date, plant, n)| vec![label(&date), label(&plant), n.to_string()])
        .collect();
    Ok(Table::new(
        "pivot",
        vec!["created_on".into(), "plant".into(), "count".into()],
        rows,
    ))
}

/// All stages: `orig` = `filter_a(raw)`, `tsp` = `filter_b(orig)`, `main` =
/// `remove_first_per_bin(tsp)`, `pivot` over `main`.
pub fn build_tables(raw: Table, rules: &NcTspRules) -> Result<NcTspTables> {
    let orig = filter_a(&raw, rules)?;
    let tsp = filter_b(&orig, rules)?;
    let main = remove_first_per_bin(&tsp)?;
    let pivot = pivot(&main)?;
    Ok(NcTspTables {
        orig,
        tsp,
        main,
        pivot,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const H: [&str; 9] = [
        "serial_",
        "pallet",
        "parent_serial_number",
        "status",
        "storage_bin",
        "created_on",
        "plant",
        "warehouse_number",
        "container",
    ];

    /// serial, pallet, parent, bin, container (status TSP, warehouse E01, plant PL1, date d1)
    fn row(serial: &str, pallet: &str, parent: &str, bin: &str, container: &str) -> Vec<String> {
        [
            serial,
            pallet,
            parent,
            "TSP",
            bin,
            "2026-11-30",
            "PL1",
            "E01",
            container,
        ]
        .iter()
        .map(|s| s.to_string())
        .collect()
    }

    fn tbl(rows: Vec<Vec<String>>) -> Table {
        Table::new("raw", H.iter().map(|s| s.to_string()).collect(), rows)
    }

    fn serials(t: &Table) -> Vec<String> {
        t.rows.iter().map(|r| r[0].clone()).collect()
    }

    fn rules() -> NcTspRules {
        NcTspRules::default()
    }

    #[test]
    fn filter_a_status_warehouse_and_totals_row() {
        let mut other_wh = row("2", "", "", "B1", "C1");
        other_wh[7] = "L01".into();
        let mut other_st = row("3", "", "", "B1", "C1");
        other_st[3] = "UNP".into();
        let mut totals = row("", "", "", "", "");
        totals[3] = String::new();
        totals[7] = String::new();
        let t = tbl(vec![
            totals,
            row("1", "", "", "B1", "C1"),
            other_wh,
            other_st,
        ]);
        let a = filter_a(&t, &rules()).unwrap();
        assert_eq!(serials(&a), ["1"]);
        assert_eq!(a.name, "orig");
    }

    #[test]
    fn filter_a_kc_and_configured_containers_case_insensitive() {
        let t = tbl(vec![
            row("1", "", "", "B1", "KC123"),
            row("2", "", "", "B1", "kc9"),
            row("3", "", "", "B1", "C9000001X"),
            row("4", "", "", "B1", "C9000002"),
            row("5", "", "", "B1", "SC12"),
            row("6", "", "", "B1", ""),
        ]);
        let a = filter_a(&t, &rules()).unwrap();
        assert_eq!(serials(&a), ["3", "4", "5", "6"]);
        let mut r = rules();
        r.excluded_containers.push("c9000001*".into());
        r.excluded_containers.push("C9000002".into());
        r.excluded_containers.push("  ".into()); // blank pattern ignored
        let a = filter_a(&t, &r).unwrap();
        assert_eq!(serials(&a), ["5", "6"]);
    }

    #[test]
    fn filter_a_rules_are_configurable() {
        let t = tbl(vec![row("1", "", "", "B1", "KC1")]);
        let r = NcTspRules {
            excluded_containers: vec![],
            ..rules()
        };
        assert_eq!(filter_a(&t, &r).unwrap().nrows(), 1);
        let r = NcTspRules {
            status: "unp".into(),
            ..rules()
        };
        assert_eq!(filter_a(&t, &r).unwrap().nrows(), 0);
    }

    #[test]
    fn filter_b_pallet_one_and_parent_set() {
        let t = tbl(vec![
            row("1", "1", "", "B1", "C"),   // pallet: dropped
            row("2", "", "P9", "B1", "C"),  // child: dropped
            row("3", "", "", "B1", "C"),    // kept
            row("4", "2", "", "B1", "C"),   // pallet <> 1: kept
            row("5", "1.0", "", "B1", "C"), // numerically 1: dropped
            row("6", "1", "P9", "B1", "C"), // both: dropped
        ]);
        let b = filter_b(&t, &rules()).unwrap();
        assert_eq!(serials(&b), ["3", "4"]);
        assert_eq!(b.name, "tsp");
    }

    #[test]
    fn single_bin_rows_disappear_first_of_each_bin_goes() {
        let t = tbl(vec![
            row("1", "", "", "B2", "C"),
            row("2", "", "", "B1", "C"),
            row("3", "", "", "B2", "C"),
            row("4", "", "", "B3", "C"), // single: gone
            row("5", "", "", "B1", "C"),
            row("6", "", "", "B2", "C"),
        ]);
        let m = remove_first_per_bin(&t).unwrap();
        // sorted: B1(2,5) B2(1,3,6) B3(4); first of each removed
        assert_eq!(serials(&m), ["5", "3", "6"]);
        assert_eq!(m.name, "main");
    }

    #[test]
    fn last_bin_loses_its_first_row_too() {
        let t = tbl(vec![
            row("1", "", "", "A", "C"),
            row("2", "", "", "A", "C"),
            row("3", "", "", "Z", "C"),
            row("4", "", "", "Z", "C"),
        ]);
        assert_eq!(serials(&remove_first_per_bin(&t).unwrap()), ["2", "4"]);
    }

    #[test]
    fn bins_are_case_insensitive_and_ties_keep_sap_order() {
        let t = tbl(vec![
            row("1", "", "", "b1", "C"),
            row("2", "", "", "A1", "C"),
            row("3", "", "", "B1", "C"),
            row("4", "", "", "a1", "C"),
            row("5", "", "", "B1", "C"),
        ]);
        // a1/A1 is one bin (2,4), b1/B1 another (1,3,5)
        assert_eq!(serials(&remove_first_per_bin(&t).unwrap()), ["4", "3", "5"]);
    }

    #[test]
    fn empty_input_gives_empty_tables() {
        let t = tbl(vec![]);
        let r = build_tables(t, &rules()).unwrap();
        assert_eq!(r.orig.nrows(), 0);
        assert_eq!(r.tsp.nrows(), 0);
        assert_eq!(r.main.nrows(), 0);
        assert_eq!(r.pivot.nrows(), 0);
        assert_eq!(r.pivot.headers, ["created_on", "plant", "count"]);
    }

    #[test]
    fn missing_column_is_an_error() {
        let t = Table::new("raw", vec!["serial_".into()], vec![]);
        assert!(filter_a(&t, &rules()).is_err());
    }

    #[test]
    fn pivot_counts_serials_sorted_blank_last() {
        let mut rows = Vec::new();
        for (serial, date, plant) in [
            ("1", "2026-11-30", "PL2"),
            ("2", "2026-11-29", "PL2"),
            ("3", "2026-11-30", "pl1"),
            ("4", "2026-11-30", ""),
            ("5", "2026-11-30", "PL2"),
            ("", "2026-11-30", "PL2"), // blank serial is not counted
            ("6", "", "PL1"),
        ] {
            let mut r = row(serial, "", "", "B", "C");
            r[5] = date.into();
            r[6] = plant.into();
            rows.push(r);
        }
        let p = pivot(&tbl(rows)).unwrap();
        let got: Vec<String> = p.rows.iter().map(|r| r.join("|")).collect();
        assert_eq!(
            got,
            [
                "2026-11-29|PL2|1",
                "2026-11-30|pl1|1",
                "2026-11-30|PL2|2",
                "2026-11-30|(blank)|1",
                "(blank)|PL1|1",
            ]
        );
    }

    #[test]
    fn build_tables_chains_the_stages() {
        let mut totals = row("", "", "", "", "");
        totals[3] = String::new();
        totals[7] = String::new();
        let t = tbl(vec![
            totals,
            row("1", "", "", "B1", "KC1"),
            row("2", "", "", "B1", "C"),
            row("3", "1", "", "B1", "C"),
            row("4", "", "", "B1", "C"),
            row("5", "", "", "B2", "C"),
            row("6", "", "P", "B2", "C"),
        ]);
        let r = build_tables(t, &rules()).unwrap();
        assert_eq!(serials(&r.orig), ["2", "3", "4", "5", "6"]);
        assert_eq!(serials(&r.tsp), ["2", "4", "5"]);
        assert_eq!(serials(&r.main), ["4"]);
        assert_eq!(r.pivot.rows, [["2026-11-30", "PL1", "1"]]);
    }
}
