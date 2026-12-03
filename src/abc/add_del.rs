//! Pure stages of the `add_del` report (spec 5.18, 3.7, 9.2; owner decisions in
//! `docs/private/add_del_notes.md`).
//!
//! Same rules as `k2xx.rs` / `inb_tsp.rs`: tables with canonical headers in, tables out, columns
//! matched by name, no SAP access, no clock, no console.
//!
//! What the report does to its tables:
//! * `zvt11` (macro row 136 + the ZMDETPC merge of row 139): sort ascending by `delivery`
//!   (numeric), one row per delivery (**first row kept**), `date` := `shipment_end_date` (the
//!   macro value), `shipment_end_date` dropped, an empty `pallets` column after
//!   `ship_tofrom_name`, then the plain ZMDETPC merge of spec 4.12
//!   ([`inv::merge_zmdetpc_with`] with [`MergeRules::Plain`]: columns `delivery_`, `pallet`,
//!   `child`, `total`; a delivery without a ZMDETPC row keeps them blank) and finally the
//!   `pallets` rule: an empty or non-numeric cell becomes `1`. Result columns:
//!   [`ZVT11_FORMATTED_HEADERS`]. Use [`build_zvt11`] for the whole chain.
//!   Open spec items 29 / 30 (first row kept even with a blank plant, blank date): the macro
//!   behaviour is reproduced, nothing is filtered.
//! * `vt22` (row 137): [`parse_vt22`] reads the raw change-document list (3 lines per record),
//!   [`vt22_changes`] builds `datetime`, sorts by `shipment_number` then `datetime` (stable) and
//!   fills `changes` (see there).
//! * `pivot` (owner decision D-1): long form `date`, `plant`, `pallets` over the final `zvt11`
//!   ([`pivot_date_plant_pallets`]); conventions of [`inv::pivot_sum`] / `nc_tsp::pivot`:
//!   ascending (ISO dates, plants case-insensitive), `(blank)` label last in either column, no
//!   grand-total row, the sum of the numeric `pallets` cells (formatted by [`inv::fmt_num`]).
//! * `vl06o` and `vt11` are written as exported (the macro keeps all VL06O item rows).
//!
//! Required canonical columns per step (for the runner): VT11 `shipment_number` (list of the
//! shipments for VL06O); VL06O `delivery`; ZVT11 `date`, `trailer_number`, `shipment_number`,
//! `delivery`, `plant`, `ship_tofrom_name`, `shipment_end_date`; ZMDETPC `delivery`, `pallet`,
//! `child`; VT22 raw: [`VT22_RAW_HEADERS`].
#![allow(dead_code)]

use super::inv::{self, MergeRules};
use super::ops;
use super::raw;
use super::run::RunDate;
use super::table::{ColPos, Table};
use anyhow::{anyhow, Result};
use chrono::{Duration, NaiveDate, NaiveDateTime};
use std::collections::BTreeMap;

/// Days on either side of the run date for the ZVT11 Closed selection (macro row 135).
pub const ZVT11_WINDOW_DAYS: i64 = super::k2xx::ZVT11_WINDOW_DAYS;

/// `(from, to)` of the ZVT11 Closed selection, same rule as `k2xx` (the delivery list is the
/// real filter, the dates only have to be wide enough).
pub fn zvt11_window(date: &RunDate, days: i64) -> (NaiveDate, NaiveDate) {
    super::k2xx::zvt11_window(date, days)
}

/// Canonical headers of the final `zvt11` table.
pub const ZVT11_FORMATTED_HEADERS: [&str; 11] = [
    "date",
    "trailer_number",
    "shipment_number",
    "delivery",
    "plant",
    "ship_tofrom_name",
    "pallets",
    "delivery_",
    "pallet",
    "child",
    "total",
];

/// Header-only `zvt11` with the formatted columns (an empty ZVT11 list does not stop the
/// report, as in `k2xx`).
pub fn empty_zvt11() -> Table {
    Table::new(
        "zvt11",
        ZVT11_FORMATTED_HEADERS
            .iter()
            .map(|s| s.to_string())
            .collect(),
        Vec::new(),
    )
}

/// Macro row 136 (without the merge): sort by `delivery` numerically (blank last, stable), keep
/// the first row of every delivery, `date` := `shipment_end_date`, drop `shipment_end_date`,
/// insert an empty `pallets` column after `ship_tofrom_name`. Returns a new table named `zvt11`.
pub fn format_zvt11(raw: &Table) -> Result<Table> {
    let mut t = raw.clone();
    t.reset_selection();
    t.materialize();
    for c in ["date", "delivery", "ship_tofrom_name", "shipment_end_date"] {
        t.col(c)?;
    }
    ops::sort_by(&mut t, &[("delivery", false)])?;
    ops::dedup(&mut t, &["delivery"], false)?;
    let (d, e) = (t.col("date")?, t.col("shipment_end_date")?);
    for r in &mut t.rows {
        r[d] = r[e].clone();
    }
    t.headers.remove(e);
    for r in &mut t.rows {
        r.remove(e);
    }
    let fill = vec![String::new(); t.rows.len()];
    t.insert_column("pallets", &ColPos::After("ship_tofrom_name".into()), fill)?;
    t.name = "zvt11".to_string();
    Ok(t)
}

/// ZMDETPC merge of the formatted `zvt11` (spec 4.12, plain rules; do not change `inv.rs`).
/// Outer join on the delivery, ascending; the result is named `zvt11`.
pub fn merge_zmdetpc(zvt11: &Table, zmdetpc: &Table) -> Result<Table> {
    let mut t = inv::merge_zmdetpc_with(zvt11, zmdetpc, MergeRules::Plain)?;
    t.name = "zvt11".to_string();
    Ok(t)
}

/// `pallets` rule (macro row 139): an empty or non-numeric cell becomes `1`; a numeric value is
/// kept (trimmed).
pub fn apply_pallets_rule(t: &mut Table) -> Result<()> {
    let c = t.col("pallets")?;
    for r in &mut t.rows {
        let v = r[c].trim().to_string();
        r[c] = if inv::parse_num(&v).is_some() {
            v
        } else {
            "1".to_string()
        };
    }
    Ok(())
}

/// The whole `zvt11` chain: [`format_zvt11`], [`merge_zmdetpc`], [`apply_pallets_rule`]. A raw
/// ZVT11 without rows gives [`empty_zvt11`] (ZMDETPC is not looked at then).
pub fn build_zvt11(raw_zvt11: &Table, zmdetpc: &Table) -> Result<Table> {
    if raw_zvt11.nrows() == 0 {
        return Ok(empty_zvt11());
    }
    let formatted = format_zvt11(raw_zvt11)?;
    let mut merged = merge_zmdetpc(&formatted, zmdetpc)?;
    apply_pallets_rule(&mut merged)?;
    Ok(merged)
}

/// Distinct non-blank shipment numbers of a table (order of first appearance), for the VT22 call.
pub fn shipment_values(t: &Table) -> Result<Vec<String>> {
    let c = t.col("shipment_number")?;
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for r in &t.rows {
        let v = r[c].trim();
        if !v.is_empty() && seen.insert(v.to_string()) {
            out.push(v.to_string());
        }
    }
    Ok(out)
}

/// Pivot (owner decision D-1, revised 2026-12-03): long table `date`, `plant`, `total` with the sum of
/// the numeric `total` cells (ZMDETPC `pallet + child`; blank adds nothing) per `date` x `plant`. Ascending by date (ISO text order), then plant
/// (case-insensitive); a blank date or plant is labelled `(blank)` and sorts last in its column.
pub fn pivot_date_plant_total(zvt11: &Table) -> Result<Table> {
    let (d, p, s) = (zvt11.col("date")?, zvt11.col("plant")?, zvt11.col("total")?);
    type Key = (bool, String, bool, String);
    let mut groups: BTreeMap<Key, (String, String, f64)> = BTreeMap::new();
    for r in &zvt11.rows {
        let (date, plant) = (r[d].trim(), r[p].trim());
        let key = (
            date.is_empty(),
            date.to_string(),
            plant.is_empty(),
            plant.to_lowercase(),
        );
        let e = groups
            .entry(key)
            .or_insert_with(|| (date.to_string(), plant.to_string(), 0.0));
        e.2 += inv::parse_num(&r[s]).unwrap_or(0.0);
    }
    let label = |v: &str| {
        if v.is_empty() {
            inv::BLANK_LABEL.to_string()
        } else {
            v.to_string()
        }
    };
    let rows = groups
        .into_values()
        .map(|(date, plant, n)| vec![label(&date), label(&plant), inv::fmt_num(n)])
        .collect();
    Ok(Table::new(
        "pivot",
        vec!["date".into(), "plant".into(), "total".into()],
        rows,
    ))
}

/// Sum of the numeric `total` cells (blank / text add nothing), for the run summary.
pub fn total_sum(zvt11: &Table) -> Result<f64> {
    let c = zvt11.col("total")?;
    Ok(zvt11
        .rows
        .iter()
        .filter_map(|r| inv::parse_num(&r[c]))
        .sum())
}

// ---------------------------------------------------------------- VT22

/// Headers of the table [`parse_vt22`] returns.
pub const VT22_RAW_HEADERS: [&str; 5] =
    ["shipment_number", "date", "time", "old_value", "new_value"];

/// Headers of the final `vt22` table.
pub const VT22_HEADERS: [&str; 7] = [
    "shipment_number",
    "date",
    "time",
    "datetime",
    "old_value",
    "new_value",
    "changes",
];

/// Old status value that opens a tracking cycle (`7` = completed) and the threshold below
/// which a status counts as "reopened".
const STATUS_COMPLETED: f64 = 7.0;
/// A cycle longer than this is `YES`.
const GAP_HOURS: i64 = 24;

fn is_date(s: &str) -> bool {
    NaiveDate::parse_from_str(s, "%Y-%m-%d").is_ok()
}

fn is_time(s: &str) -> bool {
    chrono::NaiveTime::parse_from_str(s, "%H:%M:%S").is_ok()
}

fn strip_zeros(s: &str) -> String {
    let t = s.trim().trim_start_matches('0');
    if t.is_empty() && !s.trim().is_empty() {
        "0".to_string()
    } else {
        t.to_string()
    }
}

/// Is `line` (tab split) a record line: blank first field, an all-digit shipment number in the
/// second one.
fn is_record_line(f: &[&str]) -> bool {
    f.len() >= 10
        && f[0].trim().is_empty()
        && !f[1].trim().is_empty()
        && f[1].trim().chars().all(|c| c.is_ascii_digit())
}

/// Parse the raw VT22 export (text with tabs, change documents of the shipment header, spec
/// 9.2) from text. Layout, verified against a real export: a title block (`Changes in`,
/// `Field:`, blank line, two column-title lines) and then per change three lines: the record
/// line (tab split: 1 shipment number zero padded, 4 document, 5 user, 7 date `yyyy-mm-dd`, 9
/// time `hh:mm:ss`, 10 transaction), the detail line (13 old value, 15 new value) and a blank
/// line (missing after the last record). Blank lines and lines that are not records after the
/// last one are ignored. Header but no record = header-only table; text without the title
/// line (`Shipment number` and `Document Number`) = error, as is a record whose date or time is
/// not `yyyy-mm-dd` / `hh:mm:ss` or that has no detail line.
pub fn parse_vt22_text(text: &str) -> Result<Table> {
    let lines: Vec<&str> = text.lines().collect();
    let title = lines
        .iter()
        .position(|l| l.contains("Shipment number") && l.contains("Document Number"))
        .ok_or_else(|| {
            anyhow!("not a VT22 export: no 'Shipment number' / 'Document Number' title line")
        })?;
    let mut rows = Vec::new();
    let mut i = title + 1;
    while i < lines.len() {
        let f: Vec<&str> = lines[i].split('\t').collect();
        if !is_record_line(&f) {
            i += 1;
            continue;
        }
        let at = i + 1;
        let (date, time) = (
            f.get(7).map(|s| s.trim()).unwrap_or(""),
            f.get(9).map(|s| s.trim()).unwrap_or(""),
        );
        if !is_date(date) || !is_time(time) {
            return Err(anyhow!(
                "VT22 line {at}: record with date {date:?} / time {time:?} (expected yyyy-mm-dd / hh:mm:ss)"
            ));
        }
        // the detail line is the next non-blank line
        let mut j = i + 1;
        while j < lines.len() && lines[j].trim().is_empty() {
            j += 1;
        }
        let detail: Vec<&str> = lines
            .get(j)
            .map(|l| l.split('\t').collect())
            .unwrap_or_default();
        if j >= lines.len() || is_record_line(&detail) {
            return Err(anyhow!("VT22 line {at}: record without a detail line"));
        }
        let cell = |k: usize| detail.get(k).map(|s| s.trim()).unwrap_or("").to_string();
        rows.push(vec![
            strip_zeros(f[1]),
            date.to_string(),
            time.to_string(),
            cell(13),
            cell(15),
        ]);
        i = j + 1;
    }
    Ok(Table::new(
        "vt22",
        VT22_RAW_HEADERS.iter().map(|s| s.to_string()).collect(),
        rows,
    ))
}

/// [`parse_vt22_text`] over the bytes of the file (UTF-8, else Windows-1252, like every export).
pub fn parse_vt22(bytes: &[u8]) -> Result<Table> {
    parse_vt22_text(&raw::decode_export(bytes)?)
}

fn parse_dt(date: &str, time: &str) -> Result<NaiveDateTime> {
    NaiveDateTime::parse_from_str(&format!("{date} {time}"), "%Y-%m-%d %H:%M:%S")
        .map_err(|e| anyhow!("vt22: bad date/time {date:?} {time:?}: {e}"))
}

/// Macro row 137 on the raw table of [`parse_vt22`] (columns `shipment_number`, `date`, `time`,
/// `old_value`, `new_value`; a `datetime` or `changes` column already there is replaced):
/// builds `datetime` (`yyyy-mm-dd hh:mm:ss`, after `time`), sorts by `shipment_number`
/// (numeric) then `datetime` (stable) and fills `changes` per shipment: when `old_value = 7` and
/// `new_value < 7` tracking starts at that `datetime` (a further such row while tracking moves
/// the start); while tracking, when `old_value < 7` and `new_value = 7`, `changes` is `YES` if
/// more than 24 hours passed since the start, else `NO`, and tracking stops. Every other row is
/// blank; a cycle that never closes leaves no mark. Values compare numerically (non-numeric
/// never triggers). All records are kept. Result headers: [`VT22_HEADERS`].
pub fn vt22_changes(t: &mut Table) -> Result<()> {
    let (s, d, tm, o, n) = (
        t.col("shipment_number")?,
        t.col("date")?,
        t.col("time")?,
        t.col("old_value")?,
        t.col("new_value")?,
    );
    let mut rows: Vec<Vec<String>> = Vec::with_capacity(t.rows.len());
    for r in &t.rows {
        let dt = parse_dt(r[d].trim(), r[tm].trim())?;
        rows.push(vec![
            r[s].trim().to_string(),
            r[d].trim().to_string(),
            r[tm].trim().to_string(),
            dt.format("%Y-%m-%d %H:%M:%S").to_string(),
            r[o].trim().to_string(),
            r[n].trim().to_string(),
            String::new(),
        ]);
    }
    let mut out = Table::new(
        "vt22",
        VT22_HEADERS.iter().map(|s| s.to_string()).collect(),
        rows,
    );
    ops::sort_by(&mut out, &[("shipment_number", false), ("datetime", false)])?;
    let mut tracking: Option<(String, NaiveDateTime)> = None;
    for r in &mut out.rows {
        if tracking.as_ref().is_some_and(|(sh, _)| *sh != r[0]) {
            tracking = None; // a new shipment never inherits an open cycle
        }
        let (old, new) = (inv::parse_num(&r[4]), inv::parse_num(&r[5]));
        let (Some(old), Some(new)) = (old, new) else {
            continue;
        };
        let dt = parse_dt(&r[1], &r[2])?;
        if old == STATUS_COMPLETED && new < STATUS_COMPLETED {
            tracking = Some((r[0].clone(), dt));
        } else if old < STATUS_COMPLETED && new == STATUS_COMPLETED {
            if let Some((_, start)) = tracking.take() {
                r[6] = if dt - start > Duration::hours(GAP_HOURS) {
                    "YES"
                } else {
                    "NO"
                }
                .to_string();
            }
        }
    }
    *t = out;
    Ok(())
}

/// [`parse_vt22`] + [`vt22_changes`] in one call.
pub fn build_vt22(bytes: &[u8]) -> Result<Table> {
    let mut t = parse_vt22(bytes)?;
    vt22_changes(&mut t)?;
    Ok(t)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(name: &str, headers: &[&str], rows: &[&[&str]]) -> Table {
        Table::new(
            name,
            headers.iter().map(|s| s.to_string()).collect(),
            rows.iter()
                .map(|r| r.iter().map(|s| s.to_string()).collect())
                .collect(),
        )
    }

    fn raw_z(rows: &[&[&str]]) -> Table {
        t(
            "zvt11",
            &[
                "date",
                "trailer_number",
                "shipment_number",
                "delivery",
                "plant",
                "ship_tofrom_name",
                "shipment_end_date",
            ],
            rows,
        )
    }

    fn tpc(rows: &[&[&str]]) -> Table {
        t("zmdetpc", &["delivery", "pallet", "child"], rows)
    }

    #[test]
    fn zvt11_sorted_deduped_dated_and_merged() {
        let z = raw_z(&[
            &["2026-11-02", "T2", "20", "300", "P2", "B", "2026-11-09"],
            &["2026-11-01", "T1", "10", "9", "P1", "A", "2026-11-08"],
            &["2026-11-03", "T9", "99", "300", "P9", "Z", "2026-11-10"],
            &["2026-11-01", "T1", "10", "40", "P1", "A", "2026-11-08"],
        ]);
        let m = tpc(&[&["9", "1", "2"], &["300", "0", "3"]]);
        let r = build_zvt11(&z, &m).unwrap();
        assert_eq!(r.headers, ZVT11_FORMATTED_HEADERS);
        let cells: Vec<Vec<&str>> = r
            .rows
            .iter()
            .map(|x| x.iter().map(String::as_str).collect())
            .collect();
        assert_eq!(
            cells,
            vec![
                vec![
                    "2026-11-08",
                    "T1",
                    "10",
                    "9",
                    "P1",
                    "A",
                    "1",
                    "9",
                    "1",
                    "2",
                    "3"
                ],
                // no ZMDETPC row: merge cells blank, pallets still 1
                vec![
                    "2026-11-08",
                    "T1",
                    "10",
                    "40",
                    "P1",
                    "A",
                    "1",
                    "",
                    "",
                    "",
                    ""
                ],
                // duplicate delivery 300: the first row in input order (shipment 20) is kept
                vec![
                    "2026-11-09",
                    "T2",
                    "20",
                    "300",
                    "P2",
                    "B",
                    "1",
                    "300",
                    "0",
                    "3",
                    "3"
                ],
            ]
        );
    }

    #[test]
    fn delivery_sort_is_numeric_not_textual() {
        let z = raw_z(&[
            &["d", "t", "1", "1000", "P", "n", "e"],
            &["d", "t", "1", "99", "P", "n", "e"],
        ]);
        let f = format_zvt11(&z).unwrap();
        let c = f.col("delivery").unwrap();
        assert_eq!(f.rows[0][c], "99");
        assert_eq!(f.rows[1][c], "1000");
    }

    #[test]
    fn pallets_rule_keeps_numbers_and_fixes_the_rest() {
        let mut x = t(
            "zvt11",
            &["pallets"],
            &[&[""], &["abc"], &["2"], &[" 3 "], &["0"], &["1.5"]],
        );
        apply_pallets_rule(&mut x).unwrap();
        let v: Vec<&str> = x.rows.iter().map(|r| r[0].as_str()).collect();
        assert_eq!(v, ["1", "1", "2", "3", "0", "1.5"]);
    }

    #[test]
    fn empty_zvt11_is_header_only_and_ignores_zmdetpc() {
        let z = raw_z(&[]);
        let r = build_zvt11(&z, &tpc(&[&["5", "1", "1"]])).unwrap();
        assert_eq!(r.headers, ZVT11_FORMATTED_HEADERS);
        assert_eq!(r.nrows(), 0);
        let p = pivot_date_plant_total(&r).unwrap();
        assert_eq!(p.headers, ["date", "plant", "total"]);
        assert_eq!(p.nrows(), 0);
        assert_eq!(total_sum(&r).unwrap(), 0.0);
    }

    #[test]
    fn missing_zvt11_column_is_an_error() {
        let z = t("zvt11", &["date", "delivery"], &[&["a", "1"]]);
        assert!(build_zvt11(&z, &tpc(&[])).is_err());
    }

    #[test]
    fn pivot_sums_orders_and_labels_blanks() {
        let z = t(
            "zvt11",
            &["date", "plant", "total"],
            &[
                &["2026-11-02", "b1", "2"],
                &["2026-11-01", "B1", "1"], // plant sorts case-insensitively, first label kept
                &["2026-11-01", "a1", "3"],
                &["2026-11-01", "", "4"],
                &["", "a1", "5"],
                &["2026-11-01", "a1", "x"], // non-numeric adds nothing
                &["2026-11-01", "a1", "1"],
            ],
        );
        let p = pivot_date_plant_total(&z).unwrap();
        let cells: Vec<Vec<&str>> = p
            .rows
            .iter()
            .map(|x| x.iter().map(String::as_str).collect())
            .collect();
        assert_eq!(
            cells,
            vec![
                vec!["2026-11-01", "a1", "4"],
                vec!["2026-11-01", "B1", "1"],
                vec!["2026-11-01", "(blank)", "4"],
                vec!["2026-11-02", "b1", "2"],
                vec!["(blank)", "a1", "5"],
            ]
        );
        assert_eq!(total_sum(&z).unwrap(), 16.0);
    }

    // ---- VT22

    const HEAD: &str = "Changes in\t\t\tShipment Header\r\nField:\t\tOverall transportation status\r\n\r\n\tShipment number\t\t\tDocument Number\tUser\t\tDate\t\tTime\tTransaction\t\tLanguage Key\r\n\tTable Name\r\n\r\n";

    fn rec(ship: &str, date: &str, time: &str, old: &str, new: &str) -> String {
        format!(
            "\t{ship}\t\t\t3200000001\tUSR01\t\t{date}\t\t{time}\tVT02N\t\tEN\t\t000\r\n\tVTTK\t\t\tShipment Header\t\tSTTRG\t\tOverall transportation status\t\t\tU\t\t{old}\t\t{new}\r\n\r\n"
        )
    }

    fn vt22(records: &[(&str, &str, &str, &str, &str)]) -> Table {
        let mut s = HEAD.to_string();
        for r in records {
            s.push_str(&rec(r.0, r.1, r.2, r.3, r.4));
        }
        build_vt22(s.as_bytes()).unwrap()
    }

    fn changes(t: &Table) -> Vec<&str> {
        let c = t.col("changes").unwrap();
        t.rows.iter().map(|r| r[c].as_str()).collect()
    }

    #[test]
    fn parse_basic_record() {
        let s = format!(
            "{HEAD}{}",
            rec("0024624869", "2026-11-05", "18:17:50", "1", "2")
        );
        let t = parse_vt22(s.as_bytes()).unwrap();
        assert_eq!(t.headers, VT22_RAW_HEADERS);
        assert_eq!(
            t.rows,
            vec![["24624869", "2026-11-05", "18:17:50", "1", "2"]
                .map(String::from)
                .to_vec()]
        );
    }

    #[test]
    fn parse_tolerates_lf_blank_lines_missing_final_blank_and_junk() {
        let mut s = HEAD.replace("\r\n", "\n");
        s.push_str("\n\n");
        s.push_str(&rec("0000000012", "2026-11-05", "01:02:03", "7", "3").replace("\r\n", "\n"));
        s.push_str("junk line without tabs\n\n\t\t\t\n");
        s.push_str(&rec("0000000013", "2026-11-05", "01:02:04", "3", "7").replace("\r\n", "\n"));
        let s = s.trim_end().to_string(); // the last record has no trailing blank line
        let t = parse_vt22(s.as_bytes()).unwrap();
        assert_eq!(t.nrows(), 2);
        assert_eq!(t.rows[0][0], "12");
        assert_eq!(t.rows[1][3], "3");
        assert_eq!(t.rows[1][4], "7");
    }

    #[test]
    fn parse_windows_1252_bytes() {
        let mut b = HEAD.as_bytes().to_vec();
        b.extend_from_slice(b"\tVTTK\tcaf\xE9\r\n"); // not a record, 0xE9 is not UTF-8
        b.extend_from_slice(rec("0000000012", "2026-11-05", "01:02:03", "7", "3").as_bytes());
        assert_eq!(parse_vt22(&b).unwrap().nrows(), 1);
    }

    #[test]
    fn parse_header_only_is_an_empty_table_and_other_text_an_error() {
        let t = parse_vt22(HEAD.as_bytes()).unwrap();
        assert_eq!(t.nrows(), 0);
        assert_eq!(t.headers, VT22_RAW_HEADERS);
        let mut c = t.clone();
        vt22_changes(&mut c).unwrap();
        assert_eq!(c.headers, VT22_HEADERS);
        assert!(parse_vt22(b"").is_err());
        assert!(parse_vt22(b"\tDelivery\tShip-to\r\n\r\n\t1\t2\r\n").is_err());
    }

    #[test]
    fn parse_rejects_odd_records() {
        let bad_date = format!(
            "{HEAD}{}",
            rec("0000000012", "11/05/2026", "01:02:03", "7", "3")
        );
        assert!(parse_vt22(bad_date.as_bytes()).is_err());
        let no_detail = format!(
            "{HEAD}{}{}",
            "\t0000000012\t\t\t3200000001\tU\t\t2026-11-05\t\t01:02:03\tVT02N\t\tEN\t\t000\r\n\r\n",
            rec("0000000013", "2026-11-05", "01:02:04", "3", "7")
        );
        assert!(parse_vt22(no_detail.as_bytes()).is_err());
    }

    #[test]
    fn changes_yes_no_blank_and_sorting() {
        // shipment 5 reopened 30 h (YES), 3 reopened 2 h (NO), 4 never reopened, input unsorted
        let t = vt22(&[
            ("0000000005", "2026-11-03", "08:00:00", "3", "7"),
            ("0000000003", "2026-11-01", "10:00:00", "7", "4"),
            ("0000000004", "2026-11-01", "10:00:00", "1", "2"),
            ("0000000005", "2026-11-01", "08:00:00", "7", "4"),
            ("0000000003", "2026-11-01", "12:00:00", "4", "7"),
            ("0000000005", "2026-11-02", "08:00:00", "4", "3"),
        ]);
        assert_eq!(t.headers, VT22_HEADERS);
        let ship: Vec<&str> = t.rows.iter().map(|r| r[0].as_str()).collect();
        assert_eq!(ship, ["3", "3", "4", "5", "5", "5"]);
        assert_eq!(changes(&t), ["", "NO", "", "", "", "YES"]);
        assert_eq!(t.rows[0][3], "2026-11-01 10:00:00");
    }

    #[test]
    fn changes_exactly_24h_is_no_and_just_over_is_yes() {
        let t = vt22(&[
            ("0000000001", "2026-11-01", "08:00:00", "7", "4"),
            ("0000000001", "2026-11-02", "08:00:00", "4", "7"),
            ("0000000002", "2026-11-01", "08:00:00", "7", "4"),
            ("0000000002", "2026-11-02", "08:00:01", "4", "7"),
        ]);
        assert_eq!(changes(&t), ["", "NO", "", "YES"]);
    }

    #[test]
    fn changes_two_cycles_and_unclosed_cycle() {
        let t = vt22(&[
            ("0000000001", "2026-11-01", "08:00:00", "7", "4"),
            ("0000000001", "2026-11-01", "09:00:00", "4", "7"),
            ("0000000001", "2026-11-05", "08:00:00", "7", "2"),
            ("0000000001", "2026-11-07", "08:00:00", "2", "7"),
            ("0000000001", "2026-11-09", "08:00:00", "7", "1"), // never closed
            ("0000000002", "2026-11-10", "08:00:00", "1", "7"), // closing without a start
        ]);
        assert_eq!(changes(&t), ["", "NO", "", "YES", "", ""]);
    }

    #[test]
    fn changes_open_cycle_does_not_leak_into_the_next_shipment() {
        let t = vt22(&[
            ("0000000001", "2026-11-01", "08:00:00", "7", "4"),
            ("0000000002", "2026-11-09", "08:00:00", "4", "7"),
        ]);
        assert_eq!(changes(&t), ["", ""]);
    }

    #[test]
    fn changes_ignores_non_numeric_and_blank_values() {
        let t = vt22(&[
            ("0000000001", "2026-11-01", "08:00:00", "", "4"),
            ("0000000001", "2026-11-02", "08:00:00", "x", "7"),
        ]);
        assert_eq!(changes(&t), ["", ""]);
    }

    #[test]
    fn shipment_values_distinct_in_order() {
        let z = raw_z(&[
            &["d", "t", "5", "1", "P", "n", "e"],
            &["d", "t", "3", "2", "P", "n", "e"],
            &["d", "t", "5", "3", "P", "n", "e"],
            &["d", "t", "", "4", "P", "n", "e"],
        ]);
        assert_eq!(shipment_values(&z).unwrap(), ["5", "3"]);
    }
}
