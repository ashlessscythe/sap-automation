//! Pure stages of the `dispatches` scorecard report (macro rows 25-27, `vt11` + `filter
//! dispatches`; checked against the real run of 2026-12-14, `tests/fixtures/dispatches/`).
//!
//! Input: the VT11 list (layout `button`, optimised column widths so `Seal Number 2` is not cut),
//! canonical headers. What the macro does (VBA `Case "dispatches"` of `sequence_.bas`):
//! 1. `d3` = the list without rows repeating `service_agent` + `trailer_number` + `seal_number_2`
//!    (first kept);
//! 2. **charters** = the rows of `d3` matching one of the charter rule groups;
//! 3. **expedites** = the rows of `d3` that are not charters and match one of the expedite rule
//!    groups;
//! 4. the result starts as the list without rows repeating `service_agent` + `trailer_number`
//!    (first kept); the expedite shipments are removed and the expedite rows appended, then the
//!    charter shipments are removed and the charter rows appended;
//! 5. rows whose trailer contains an excluded trailer word (macro: `tunnel`) or whose seal
//!    contains an excluded seal word (macro: `scrap`) are removed (case-insensitive, substring);
//! 6. sorted by `actualshipmentend`, then `actshipmnt_end_time` (the macro sorts by the time and
//!    then by the end date).
//!
//! The rule groups are configuration (`[[abc.dispatches.expedite_rules]]` / `charter_rules`, see
//! `config.toml.example`): a group is a list of `column = criterion` pairs that must all match
//! (criteria as in [`super::ops::Crit`]: `*` / `?` wildcards, whole cell, case-insensitive), the
//! groups are alternatives (Excel advanced filter semantics: AND in a row, OR between rows). The
//! macro's text criteria are "begins with" (`ATAO*` written without the star would also work in
//! Excel); here a pattern must be whole-cell, so write the `*`.
//!
//! Output: the `dispatches` table (all VT11 columns) and a `counts` table (`dispatches`,
//! `expedites`, `charters`: the macro appended these three numbers under the `seal_number_2`
//! column with yellow / orange fills).
#![allow(dead_code)]

use super::ops::{self, FilterOpts};
use super::table::Table;
use anyhow::{anyhow, Result};
use std::collections::HashSet;

/// One rule group: `(column, criterion)` pairs, all must match.
pub type RuleGroup = Vec<(String, String)>;

/// Configurable rules (site values live only in `config.toml`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DispatchRules {
    pub expedite: Vec<RuleGroup>,
    pub charter: Vec<RuleGroup>,
    /// Rows whose `trailer_number` contains one of these words are removed (case-insensitive).
    pub exclude_trailer: Vec<String>,
    /// Rows whose `seal_number_2` contains one of these words are removed (case-insensitive).
    pub exclude_seal: Vec<String>,
}

/// Columns the stages themselves need (the rule groups name more).
pub const REQUIRED: [&str; 6] = [
    "shipment_number",
    "service_agent",
    "trailer_number",
    "seal_number_2",
    "actualshipmentend",
    "actshipmnt_end_time",
];

/// The 21 canonical columns of the `button` VT11 list; a rule may only name these.
pub const VT11_COLUMNS: [&str; 21] = [
    "shipment_number",
    "ovtransport_status",
    "shipment_type",
    "transportplanningpt",
    "seal_number_2",
    "shipping_type",
    "service_agent",
    "trailer_number",
    "seal_number_1",
    "descripof_shipment",
    "forwarding_agent_tracking_id",
    "actual_checkin_date",
    "actloadstart_time",
    "act_loading_end",
    "act_load_end_time",
    "actshpmtcmpletdate",
    "acttranspproctime",
    "currshipmentstart",
    "acttranspstarttime",
    "actualshipmentend",
    "actshipmnt_end_time",
];

/// Check the rule groups before anything runs: no empty group (it would match every row) and only
/// known columns.
pub fn check_rules(rules: &DispatchRules) -> Result<()> {
    for (kind, groups) in [
        ("expedite_rules", &rules.expedite),
        ("charter_rules", &rules.charter),
    ] {
        for (i, g) in groups.iter().enumerate() {
            if g.is_empty() {
                return Err(anyhow!("dispatches: {kind} block {} is empty", i + 1));
            }
            for (col, _) in g {
                if !VT11_COLUMNS.contains(&col.as_str()) {
                    return Err(anyhow!(
                        "dispatches: {kind} block {}: unknown column '{col}' (known: {})",
                        i + 1,
                        VT11_COLUMNS.join(", ")
                    ));
                }
            }
        }
    }
    if rules.expedite.is_empty() && rules.charter.is_empty() {
        return Err(anyhow!(
            "dispatches: configure [[abc.dispatches.expedite_rules]] and/or [[abc.dispatches.charter_rules]]"
        ));
    }
    Ok(())
}

/// Result tables of one run.
#[derive(Debug, Clone)]
pub struct DispatchTables {
    pub dispatches: Table,
    pub counts: Table,
    pub expedites: usize,
    pub charters: usize,
}

fn contains_ci(hay: &str, word: &str) -> bool {
    hay.to_lowercase().contains(&word.to_lowercase())
}

fn keep_matching(mut t: Table, groups: &[RuleGroup]) -> Result<Table> {
    t.reset_selection();
    ops::adv_filter(
        &mut t,
        groups,
        FilterOpts {
            keep_prev: false,
            delete: true,
        },
    )?;
    Ok(t)
}

fn shipments(t: &Table) -> Result<HashSet<String>> {
    let c = t.col("shipment_number")?;
    Ok(t.rows.iter().map(|r| r[c].trim().to_string()).collect())
}

fn without_shipments(t: &Table, drop: &HashSet<String>) -> Result<Table> {
    let c = t.col("shipment_number")?;
    let rows: Vec<Vec<String>> = t
        .rows
        .iter()
        .filter(|r| !drop.contains(r[c].trim()))
        .cloned()
        .collect();
    Ok(Table::new(&t.name, t.headers.clone(), rows))
}

fn append(t: &mut Table, other: &Table) {
    for r in &other.rows {
        t.rows.push(r.clone());
        t.visible.push(true);
    }
}

/// All stages. `vt11` is the loaded list.
pub fn build(vt11: &Table, rules: &DispatchRules) -> Result<DispatchTables> {
    for c in REQUIRED {
        vt11.col(c)?;
    }
    if rules.expedite.is_empty() && rules.charter.is_empty() {
        return Err(anyhow!(
            "dispatches: no expedite_rules and no charter_rules configured"
        ));
    }
    let mut base = vt11.clone();
    base.name = "dispatches".to_string();
    base.reset_selection();

    // 1-3
    let mut d3 = base.clone();
    ops::dedup(
        &mut d3,
        &["service_agent", "trailer_number", "seal_number_2"],
        false,
    )?;
    let charters = keep_matching(d3.clone(), &rules.charter)?;
    let ch_set = shipments(&charters)?;
    let expedites = keep_matching(without_shipments(&d3, &ch_set)?, &rules.expedite)?;
    let ex_set = shipments(&expedites)?;

    // 4
    let mut out = base.clone();
    ops::dedup(&mut out, &["service_agent", "trailer_number"], false)?;
    let mut out = without_shipments(&out, &ex_set)?;
    out.name = "dispatches".to_string();
    append(&mut out, &expedites);
    let mut out = without_shipments(&out, &ch_set)?;
    out.name = "dispatches".to_string();
    append(&mut out, &charters);

    // 5
    let (tc, sc) = (out.col("trailer_number")?, out.col("seal_number_2")?);
    let keep: Vec<Vec<String>> = out
        .rows
        .iter()
        .filter(|r| {
            !rules.exclude_trailer.iter().any(|w| contains_ci(&r[tc], w))
                && !rules.exclude_seal.iter().any(|w| contains_ci(&r[sc], w))
        })
        .cloned()
        .collect();
    let mut out = Table::new("dispatches", out.headers.clone(), keep);

    // 6
    ops::sort_by(
        &mut out,
        &[("actualshipmentend", false), ("actshipmnt_end_time", false)],
    )?;

    let counts = Table::new(
        "counts",
        vec!["kind".to_string(), "count".to_string()],
        vec![
            vec!["dispatches".to_string(), out.nrows().to_string()],
            vec!["expedites".to_string(), expedites.nrows().to_string()],
            vec!["charters".to_string(), charters.nrows().to_string()],
        ],
    );
    Ok(DispatchTables {
        counts,
        expedites: expedites.nrows(),
        charters: charters.nrows(),
        dispatches: out,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const H: [&str; 8] = [
        "shipment_number",
        "service_agent",
        "trailer_number",
        "seal_number_2",
        "shipping_type",
        "actualshipmentend",
        "actshipmnt_end_time",
        "forwarding_agent_tracking_id",
    ];

    fn t(rows: &[[&str; 8]]) -> Table {
        Table::new(
            "vt11",
            H.iter().map(|s| s.to_string()).collect(),
            rows.iter()
                .map(|r| r.iter().map(|s| s.to_string()).collect())
                .collect(),
        )
    }

    fn g(pairs: &[(&str, &str)]) -> RuleGroup {
        pairs
            .iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect()
    }

    fn rules() -> DispatchRules {
        DispatchRules {
            expedite: vec![
                g(&[("seal_number_2", "*XP*")]),
                g(&[("shipping_type", "E")]),
            ],
            charter: vec![g(&[("seal_number_2", "*CHARTER*")])],
            exclude_trailer: vec!["tunnel".into()],
            exclude_seal: vec!["scrap".into()],
        }
    }

    fn ids(t: &Table) -> Vec<&str> {
        t.rows.iter().map(|r| r[0].as_str()).collect()
    }

    #[test]
    fn expedites_and_charters_replace_the_plain_rows_and_come_last() {
        let x = t(&[
            ["1", "A", "T1", "plain", "M", "2026-12-14", "09:00:00", ""],
            ["2", "A", "T1", "XP one", "M", "2026-12-14", "08:00:00", ""],
            [
                "3",
                "B",
                "T2",
                "CHARTER x",
                "M",
                "2026-12-14",
                "07:00:00",
                "",
            ],
            ["4", "C", "T3", "plain", "E", "2026-12-13", "10:00:00", ""],
            ["5", "D", "T4", "plain", "M", "2026-12-14", "06:00:00", ""],
            [
                "6",
                "D",
                "T5",
                "scrap lot",
                "M",
                "2026-12-14",
                "05:00:00",
                "",
            ],
            [
                "7",
                "E",
                "tunnel 9",
                "plain",
                "M",
                "2026-12-14",
                "04:00:00",
                "",
            ],
        ]);
        let r = build(&x, &rules()).unwrap();
        // d3 keeps 1..7; charters = 3; expedites = 2 (XP) and 4 (type E). Plain rows after the
        // (agent, trailer) dedup: 1 (2 repeats its agent + trailer), 3, 4, 5, 6, 7 -> minus the
        // expedites {2, 4} and the charter {3}: 1, 5, 6, 7; plus 2, 4, then 3. 6 (scrap) and 7
        // (tunnel) are removed; sorted by end date, then time.
        assert_eq!(ids(&r.dispatches), ["4", "5", "3", "2", "1"]);
        assert_eq!((r.expedites, r.charters), (2, 1));
        assert_eq!(
            r.counts.rows,
            vec![
                vec!["dispatches", "5"],
                vec!["expedites", "2"],
                vec!["charters", "1"]
            ]
        );
    }

    #[test]
    fn a_charter_is_never_an_expedite() {
        let x = t(&[[
            "1",
            "A",
            "T1",
            "CHARTER XP",
            "E",
            "2026-12-14",
            "09:00:00",
            "",
        ]]);
        let r = build(&x, &rules()).unwrap();
        assert_eq!((r.expedites, r.charters), (0, 1));
        assert_eq!(r.dispatches.nrows(), 1);
    }

    #[test]
    fn no_rules_or_a_missing_column_is_an_error() {
        let x = t(&[["1", "A", "T1", "s", "M", "2026-12-14", "09:00:00", ""]]);
        assert!(build(&x, &DispatchRules::default()).is_err());
        let mut y = x.clone();
        y.headers[1] = "agent".to_string();
        assert!(build(&y, &rules()).is_err());
    }
}
