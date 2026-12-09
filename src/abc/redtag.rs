//! Pure stages of the `redtag` report (spec 5.15, macro rows 123-124).
//!
//! Input is the ZMDESNR user-activity export (columns matched by sanitised header name, see
//! `raw::load_export_canonical("redtag", ..)`), output the tables `zmdesnr` and `pivot`. No SAP
//! access, no clock, no console.
//!
//! Order of the stages (it matters): de-duplicate by `serial_` (first row of the export kept),
//! THEN keep `status` = rule, `palletized` blank and `created_by` in the configured list, THEN a
//! stable sort by `created_on` ascending. A serial whose first row is palletized is therefore
//! gone, even when a later row of it is not.
//!
//! `pivot`: long form like `nc_tsp` (`created_on`, `plant`, count of non-blank `serial_`).
//!
//! The user ids are NOT in code: they come from configuration ([`RedtagRules::created_by`], no
//! built-in default).
#![allow(dead_code)]

use super::nc_tsp;
use super::ops;
use super::table::Table;
use anyhow::Result;

/// Config-driven rules of the report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RedtagRules {
    /// Required `status` (default `ASH`), compared case-insensitively.
    pub status: String,
    /// Users whose rows are kept (`created_by`, case-insensitive). Empty by default: it must be
    /// configured.
    pub created_by: Vec<String>,
}

impl Default for RedtagRules {
    fn default() -> Self {
        RedtagRules {
            status: "ASH".to_string(),
            created_by: Vec::new(),
        }
    }
}

/// The two output tables of one run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RedtagTables {
    pub zmdesnr: Table,
    pub pivot: Table,
}

fn eq_ci(a: &str, b: &str) -> bool {
    a.trim().eq_ignore_ascii_case(b.trim())
}

/// De-duplicate, filter and sort (see the module doc). Returns a new table named `zmdesnr`.
pub fn filter(raw: &Table, rules: &RedtagRules) -> Result<Table> {
    let mut t = ops::copy_table(raw, "zmdesnr");
    ops::dedup(&mut t, &["serial_"], false)?;
    let (st, pl, cb) = (t.col("status")?, t.col("palletized")?, t.col("created_by")?);
    let rows: Vec<Vec<String>> = t
        .rows
        .iter()
        .filter(|r| {
            eq_ci(&r[st], &rules.status)
                && r[pl].trim().is_empty()
                && rules.created_by.iter().any(|u| eq_ci(&r[cb], u))
        })
        .cloned()
        .collect();
    let mut out = Table::new("zmdesnr", t.headers.clone(), rows);
    ops::sort_by(&mut out, &[("created_on", false)])?;
    Ok(out)
}

/// All stages: `zmdesnr` = [`filter`], `pivot` over it.
pub fn build_tables(raw: Table, rules: &RedtagRules) -> Result<RedtagTables> {
    let zmdesnr = filter(&raw, rules)?;
    let pivot = nc_tsp::pivot(&zmdesnr)?;
    Ok(RedtagTables { zmdesnr, pivot })
}

#[cfg(test)]
mod tests {
    use super::*;

    const H: [&str; 6] = [
        "serial_",
        "status",
        "created_on",
        "plant",
        "created_by",
        "palletized",
    ];

    fn tbl(rows: &[[&str; 6]]) -> Table {
        Table::new(
            "raw",
            H.iter().map(|s| s.to_string()).collect(),
            rows.iter()
                .map(|r| r.iter().map(|s| s.to_string()).collect())
                .collect(),
        )
    }

    fn rules() -> RedtagRules {
        RedtagRules {
            created_by: vec!["USER1".into(), "user2".into()],
            ..RedtagRules::default()
        }
    }

    fn serials(t: &Table) -> Vec<String> {
        t.rows.iter().map(|r| r[0].clone()).collect()
    }

    #[test]
    fn status_palletized_and_users() {
        let d = "2026-11-30";
        let t = tbl(&[
            ["", "", "", "", "", ""], // totals row
            ["1", "ASH", d, "P1", "USER1", ""],
            ["2", "TSP", d, "P1", "USER1", ""],
            ["3", "ash", d, "P1", "User2", ""],
            ["4", "ASH", d, "P1", "USER1", "X"],
            ["5", "ASH", d, "P1", "OTHER", ""],
            ["6", "ASH", d, "P1", "", ""],
        ]);
        let f = filter(&t, &rules()).unwrap();
        assert_eq!(serials(&f), ["1", "3"]);
        assert_eq!(f.name, "zmdesnr");
        assert!(filter(&t, &RedtagRules::default()).unwrap().rows.is_empty());
    }

    #[test]
    fn dedup_comes_before_the_filter() {
        let d = "2026-11-30";
        let t = tbl(&[
            ["1", "ASH", d, "P1", "USER1", "X"],
            ["1", "ASH", d, "P1", "USER1", ""], // gone with its first row
            ["2", "ASH", d, "P1", "USER1", ""],
            ["2", "ASH", d, "P2", "USER1", ""], // duplicate
        ]);
        let f = filter(&t, &rules()).unwrap();
        assert_eq!(serials(&f), ["2"]);
        assert_eq!(f.rows[0][3], "P1");
    }

    #[test]
    fn stable_sort_by_created_on() {
        let t = tbl(&[
            ["9", "ASH", "2026-12-01", "P1", "USER1", ""],
            ["5", "ASH", "2026-11-30", "P1", "USER1", ""],
            ["7", "ASH", "2026-12-01", "P1", "USER1", ""],
            ["3", "ASH", "2026-11-30", "P1", "USER1", ""],
        ]);
        assert_eq!(
            serials(&filter(&t, &rules()).unwrap()),
            ["5", "3", "9", "7"]
        );
    }

    #[test]
    fn build_tables_pivot_and_empty_result() {
        let t = tbl(&[
            ["1", "ASH", "2026-11-30", "P2", "USER1", ""],
            ["2", "ASH", "2026-11-30", "P1", "USER1", ""],
            ["3", "ASH", "2026-11-30", "P2", "USER1", ""],
        ]);
        let r = build_tables(t.clone(), &rules()).unwrap();
        assert_eq!(
            r.pivot.rows,
            [["2026-11-30", "P1", "1"], ["2026-11-30", "P2", "2"]]
        );
        let none = build_tables(t, &RedtagRules::default()).unwrap();
        assert_eq!((none.zmdesnr.nrows(), none.pivot.nrows()), (0, 0));
        assert_eq!(none.zmdesnr.headers.len(), H.len());
        assert_eq!(none.pivot.headers, ["created_on", "plant", "count"]);
    }

    #[test]
    fn missing_column_is_an_error() {
        let t = Table::new("raw", vec!["serial_".into()], vec![]);
        assert!(filter(&t, &rules()).is_err());
    }
}
