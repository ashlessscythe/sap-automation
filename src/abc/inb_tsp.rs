//! Pure stages of the `inb_tsp` report (spec 5.9; notes `docs/private/inb_tsp_notes.md`).
//!
//! The macro only exports the ZMDESNR user-activity information list (variant, layout
//! `u_activity`), saves it and hands it to the external `inb_rs` tool, which does the real
//! work. This module is the native port of that tool (owner decision D-1): no SAP access, no
//! clock, no console. Input columns are matched by canonical header name (see
//! `raw::load_export_canonical("inb_tsp", ..)`); output are the tables `orig`, `filtered`,
//! `pivot`.
//!
//! Stages, in the order of `inb_rs`:
//! 1. complete rows: `created_on`, `plant`, `lm_serial_number`, `created_by`, `storage_bin` and
//!    `time` must be non-blank (the tool dropped every other row); `created_on` becomes ISO
//!    `yyyy-mm-dd`.
//! 2. parent filter: blank `parent_serial_number` only (`drop_nonblank_parent`).
//! 3. plant filter: `exclude_plants` removed (case-insensitive, exact).
//! 4. storage location filter: `storage_location` (numeric, `0004` = 4) must be in
//!    `storage_locations`; blank/non-numeric rows fall out. An empty list disables the stage.
//!    (Deviation from `inb_rs`: its hardcoded `^(4|11)` storage-bin fallback is gone, owner
//!    decision D-2.)
//! 5. sort by `created_on`, `created_by`, `storage_bin` (plain string order), time of day, stable.
//! 6. dedup: per (`created_on`, `created_by`, `storage_bin`) a row within `dedup_seconds` of the
//!    last KEPT row of the same key is dropped (the window is anchored on the last kept row, not
//!    the previous one). Rows whose bin STARTS WITH an `ignore_bins` entry (case-insensitive) are
//!    always kept and do not move the window. (Deviation from `inb_rs`: it matched the entry
//!    anywhere in the bin, so `RT` also hit every bin containing "rt"; owner decision D-2.)
//! 7. wide pivot: rows `created_on` ascending, columns the plants A-Z, count of rows (every row
//!    has a serial after stage 1), `0` for empty cells.
//!
//! Site values (excluded plants, ignored bin prefixes) come from configuration; the code
//! defaults are neutral.
#![allow(dead_code)]

use super::table::Table;
use anyhow::Result;
use chrono::NaiveDate;
use std::collections::{BTreeMap, BTreeSet};

/// Config-driven rules of the report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InbTspRules {
    /// Plants removed entirely (case-insensitive, exact). Default: none.
    pub exclude_plants: Vec<String>,
    /// Allowed `storage_location` codes (numeric). Default `[4, 11]`; empty = no filter.
    pub storage_locations: Vec<u32>,
    /// Bin prefixes (case-insensitive) that are never deduplicated. Default: none.
    pub ignore_bins: Vec<String>,
    /// Dedup window in seconds (default 60).
    pub dedup_seconds: i64,
    /// Drop rows with a non-blank `parent_serial_number` (default true).
    pub drop_nonblank_parent: bool,
}

impl Default for InbTspRules {
    fn default() -> Self {
        InbTspRules {
            exclude_plants: Vec::new(),
            storage_locations: vec![4, 11],
            ignore_bins: Vec::new(),
            dedup_seconds: 60,
            drop_nonblank_parent: true,
        }
    }
}

/// The output tables of one run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InbTspTables {
    pub orig: Table,
    pub filtered: Table,
    pub pivot: Table,
}

/// Columns that must exist and be non-blank for a row to count.
pub const REQUIRED: [&str; 6] = [
    "created_on",
    "plant",
    "lm_serial_number",
    "created_by",
    "storage_bin",
    "time",
];

fn keep_rows(t: &Table, name: &str, keep: impl Fn(&[String]) -> bool) -> Table {
    let rows: Vec<Vec<String>> = t.rows.iter().filter(|r| keep(r)).cloned().collect();
    Table::new(name, t.headers.clone(), rows)
}

/// Any date notation the export or a hand-made file may carry -> `yyyy-mm-dd`; `None` when it
/// is none of them.
pub fn parse_date(s: &str) -> Option<NaiveDate> {
    let s = s.trim();
    let head = s.split([' ', 'T']).next().unwrap_or(s);
    [
        "%Y-%m-%d", "%m/%d/%Y", "%d/%m/%Y", "%Y/%m/%d", "%m-%d-%Y", "%d-%m-%Y", "%Y%m%d",
        "%d.%m.%Y",
    ]
    .iter()
    .find_map(|f| NaiveDate::parse_from_str(head, f).ok())
}

/// Time of day in seconds from `hh:mm:ss`, `hh:mm` (optionally after a date); `None` if
/// unparseable.
pub fn time_seconds(s: &str) -> Option<i64> {
    let s = s.trim();
    let t = s.rsplit([' ', 'T']).next().unwrap_or(s);
    let mut it = t.split(':');
    let h: i64 = it.next()?.parse().ok()?;
    let m: i64 = it.next()?.parse().ok()?;
    let sec: i64 = match it.next() {
        Some(x) => x.parse().ok()?,
        None => 0,
    };
    if it.next().is_some()
        || !(0..24).contains(&h)
        || !(0..60).contains(&m)
        || !(0..60).contains(&sec)
    {
        return None;
    }
    Some(h * 3600 + m * 60 + sec)
}

/// Stage 1: complete rows, `created_on` normalised to ISO. Row order is kept.
pub fn complete_rows(t: &Table) -> Result<Table> {
    let idx: Vec<usize> = REQUIRED.iter().map(|c| t.col(c)).collect::<Result<_>>()?;
    let d = t.col("created_on")?;
    let mut out = keep_rows(t, "filtered", |r| {
        idx.iter().all(|&c| !r[c].trim().is_empty())
    });
    for r in &mut out.rows {
        if let Some(date) = parse_date(&r[d]) {
            r[d] = date.format("%Y-%m-%d").to_string();
        }
    }
    Ok(out)
}

/// Stage 2: blank `parent_serial_number` only (no-op when the rule is off).
pub fn parent_filter(t: &Table, rules: &InbTspRules) -> Result<Table> {
    let p = t.col("parent_serial_number")?;
    if !rules.drop_nonblank_parent {
        return Ok(t.clone());
    }
    Ok(keep_rows(t, &t.name, |r| r[p].trim().is_empty()))
}

/// Stage 3: remove the excluded plants.
pub fn plant_filter(t: &Table, rules: &InbTspRules) -> Result<Table> {
    let p = t.col("plant")?;
    let ex: Vec<String> = rules
        .exclude_plants
        .iter()
        .map(|x| x.trim().to_uppercase())
        .filter(|x| !x.is_empty())
        .collect();
    Ok(keep_rows(t, &t.name, |r| {
        !ex.contains(&r[p].trim().to_uppercase())
    }))
}

/// Stage 4: numeric `storage_location` in the allowed list.
pub fn storage_location_filter(t: &Table, rules: &InbTspRules) -> Result<Table> {
    let s = t.col("storage_location")?;
    if rules.storage_locations.is_empty() {
        return Ok(t.clone());
    }
    Ok(keep_rows(t, &t.name, |r| {
        r[s].trim()
            .parse::<u32>()
            .is_ok_and(|n| rules.storage_locations.contains(&n))
    }))
}

fn is_ignored_bin(bin: &str, rules: &InbTspRules) -> bool {
    let b = bin.trim().to_uppercase();
    rules.ignore_bins.iter().any(|p| {
        let p = p.trim().to_uppercase();
        !p.is_empty() && b.starts_with(&p)
    })
}

/// Stages 5 + 6: sort and window dedup (see the module doc).
pub fn sort_and_dedup(t: &Table, rules: &InbTspRules) -> Result<Table> {
    let (d, u, b, tm) = (
        t.col("created_on")?,
        t.col("created_by")?,
        t.col("storage_bin")?,
        t.col("time")?,
    );
    let secs = |r: &Vec<String>| time_seconds(&r[tm]);
    let mut rows: Vec<&Vec<String>> = t.rows.iter().collect();
    rows.sort_by(|x, y| {
        x[d].cmp(&y[d])
            .then_with(|| x[u].cmp(&y[u]))
            .then_with(|| x[b].cmp(&y[b]))
            .then_with(|| secs(x).unwrap_or(0).cmp(&secs(y).unwrap_or(0)))
    });
    let mut out: Vec<Vec<String>> = Vec::new();
    let mut current: Option<(&str, &str, &str)> = None;
    let mut last: Option<i64> = None;
    for r in rows {
        if is_ignored_bin(&r[b], rules) {
            out.push(r.clone());
            continue;
        }
        let key = (r[d].as_str(), r[u].as_str(), r[b].as_str());
        let t_sec = secs(r);
        let drop = current == Some(key)
            && matches!((last, t_sec), (Some(l), Some(t)) if (t - l).abs() <= rules.dedup_seconds);
        if !drop {
            out.push(r.clone());
            current = Some(key);
            last = t_sec;
        }
    }
    Ok(Table::new("filtered", t.headers.clone(), out))
}

/// Stage 7: wide pivot over `t` (normally `filtered`): `created_on` rows ascending, one column
/// per plant (A-Z, case-insensitive), counts of rows, `0` where empty.
pub fn pivot(t: &Table) -> Result<Table> {
    let (d, p) = (t.col("created_on")?, t.col("plant")?);
    let mut plants: BTreeMap<String, String> = BTreeMap::new(); // lowercase -> label
    let mut counts: BTreeMap<(String, String), usize> = BTreeMap::new(); // (date, plant lc)
    let mut dates: BTreeSet<String> = BTreeSet::new();
    for r in &t.rows {
        let (date, plant) = (r[d].trim().to_string(), r[p].trim().to_string());
        let lc = plant.to_lowercase();
        plants.entry(lc.clone()).or_insert(plant);
        dates.insert(date.clone());
        *counts.entry((date, lc)).or_insert(0) += 1;
    }
    let mut headers = vec!["created_on".to_string()];
    headers.extend(plants.values().cloned());
    let rows = dates
        .iter()
        .map(|date| {
            let mut row = vec![date.clone()];
            for lc in plants.keys() {
                let n = counts
                    .get(&(date.clone(), lc.clone()))
                    .copied()
                    .unwrap_or(0);
                row.push(n.to_string());
            }
            row
        })
        .collect();
    Ok(Table::new("pivot", headers, rows))
}

/// All stages: `raw` is the loaded export (`orig` is a copy of it, named `orig`).
pub fn build_tables(raw: Table, rules: &InbTspRules) -> Result<InbTspTables> {
    let t = complete_rows(&raw)?;
    let mut orig = raw;
    orig.name = "orig".to_string();
    let t = parent_filter(&t, rules)?;
    let t = plant_filter(&t, rules)?;
    let t = storage_location_filter(&t, rules)?;
    let filtered = sort_and_dedup(&t, rules)?;
    let pivot = pivot(&filtered)?;
    Ok(InbTspTables {
        orig,
        filtered,
        pivot,
    })
}
