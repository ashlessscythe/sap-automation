//! Pure stages of the `nc_masterpack` report (spec 5.17; macro rows 144-153).
//!
//! Three ZMDESNR user-activity exports (tab 7, radial Report, layout `nc_mp`, one per variant)
//! are loaded with `raw::load_export_canonical("nc_masterpack", ..)` (same shape as `nc_tsp`)
//! and turned into three tables. No SAP access, no clock, no console.
//!
//! * `tsp` = `filter_main(raw_tsp, "TSP")`, `ash` = `filter_main(raw_ash, "ASH")`: `pallet` <> 1,
//!   `plant` not excluded, `parent_serial_number` blank, `status` = the given one,
//!   `gross_weight` > `min_gross_weight`, `warehouse_number` = rule, `container` matches none of
//!   the excluded patterns. The `*` totals row of the export falls out (blank status).
//! * `pal` = `filter_pal(raw_pal)`: `status` = `PAL` AND `warehouse_number` = rule only.
//! * `ash` gets `stat_2` (status of the serial in `pal`, missing `-`) at position 6, THEN `stat_1`
//!   (status of the serial in `tsp`, missing `-`) at position 5.
//!
//! * `pivot` (owner addition, the macro writes none): long form over `ash` rows whose `stat_2` is
//!   `PAL`: one row per `created_on` x `plant`, count of non-blank `serial_` (see `nc_tsp::pivot`).
//!
//! Row order = export order (no sorting, no dedup). Site values come from
//! configuration (`NcMasterpackRules`); the statuses are structural constants.
#![allow(dead_code)]

use super::ops::{self, Crit, LookupSpec};
use super::table::{ColPos, Table};
use anyhow::Result;

pub const STATUS_TSP: &str = "TSP";
pub const STATUS_ASH: &str = "ASH";
pub const STATUS_PAL: &str = "PAL";

/// Config-driven rules of the report.
#[derive(Debug, Clone, PartialEq)]
pub struct NcMasterpackRules {
    /// Required `warehouse_number` (default `E01`), compared case-insensitively.
    pub warehouse: String,
    /// Plants dropped by `filter_main` (wildcards allowed, case-insensitive). Default: none.
    pub excluded_plants: Vec<String>,
    /// Wildcard patterns of containers dropped by `filter_main`. Default: `KC*`.
    pub excluded_containers: Vec<String>,
    /// `gross_weight` must be strictly greater than this (default 60).
    pub min_gross_weight: f64,
    /// `pallet` value that `filter_main` drops (default `1`).
    pub pallet_excluded: String,
}

impl Default for NcMasterpackRules {
    fn default() -> Self {
        NcMasterpackRules {
            warehouse: "E01".to_string(),
            excluded_plants: Vec::new(),
            excluded_containers: vec!["KC*".to_string()],
            min_gross_weight: 60.0,
            pallet_excluded: "1".to_string(),
        }
    }
}

/// The output tables of one run, in output order `tsp`, `pal`, `ash`, `pivot`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NcMasterpackTables {
    pub tsp: Table,
    pub pal: Table,
    pub ash: Table,
    pub pivot: Table,
}

fn eq_ci(a: &str, b: &str) -> bool {
    a.trim().eq_ignore_ascii_case(b.trim())
}

fn patterns(list: &[String]) -> Vec<&str> {
    list.iter()
        .map(|p| p.trim())
        .filter(|p| !p.is_empty())
        .collect()
}

/// Parse a SAP weight such as `1,035.308` or `108.925` (comma = thousands separator). `None` if
/// blank or not a number.
pub fn parse_weight(s: &str) -> Option<f64> {
    let t: String = s
        .chars()
        .filter(|c| *c != ',' && !c.is_whitespace())
        .collect();
    if t.is_empty() {
        return None;
    }
    t.parse::<f64>().ok().filter(|f| f.is_finite())
}

fn keep_rows(t: &Table, name: &str, keep: impl Fn(&[String]) -> bool) -> Table {
    let rows: Vec<Vec<String>> = t.rows.iter().filter(|r| keep(r)).cloned().collect();
    Table::new(name, t.headers.clone(), rows)
}

/// `nc_mp_zmdesnr_filter_tsp` (also used for ASH): see the module doc. `name` of the result is
/// the lowercase `status` (`tsp` / `ash`). A row with an unparseable gross weight is dropped.
pub fn filter_main(t: &Table, status: &str, rules: &NcMasterpackRules) -> Result<Table> {
    let (pa, pl, pt, st, gw, wh, ct) = (
        t.col("pallet")?,
        t.col("plant")?,
        t.col("parent_serial_number")?,
        t.col("status")?,
        t.col("gross_weight")?,
        t.col("warehouse_number")?,
        t.col("container")?,
    );
    let not_pallet = Crit::Ne(rules.pallet_excluded.trim().to_string());
    let plants = patterns(&rules.excluded_plants);
    let conts = patterns(&rules.excluded_containers);
    Ok(keep_rows(t, &status.to_ascii_lowercase(), |r| {
        not_pallet.matches(&r[pa])
            && !plants.iter().any(|p| ops::wildcard_match(p, r[pl].trim()))
            && r[pt].trim().is_empty()
            && eq_ci(&r[st], status)
            && parse_weight(&r[gw]).is_some_and(|w| w > rules.min_gross_weight)
            && eq_ci(&r[wh], &rules.warehouse)
            && !conts.iter().any(|p| ops::wildcard_match(p, r[ct].trim()))
    }))
}

/// `nc_mp_zmdesnr_filter_2`: `status` = `PAL` AND `warehouse_number` = rule. Named `pal`.
pub fn filter_pal(t: &Table, rules: &NcMasterpackRules) -> Result<Table> {
    let (st, wh) = (t.col("status")?, t.col("warehouse_number")?);
    Ok(keep_rows(t, "pal", |r| {
        eq_ci(&r[st], STATUS_PAL) && eq_ci(&r[wh], &rules.warehouse)
    }))
}

/// Insert `stat_2` (position 6, looked up in `pal`) then `stat_1` (position 5, looked up in
/// `tsp`) into `ash`, both by `serial_`, missing = `-`.
pub fn add_lookups(ash: &mut Table, tsp: &Table, pal: &Table) -> Result<()> {
    for (src, new_col, pos) in [(pal, "stat_2", 6), (tsp, "stat_1", 5)] {
        ops::lookup(
            ash,
            src,
            &LookupSpec {
                src_key: "serial_",
                src_val: "status",
                dst_col: "serial_",
                new_col,
                pos: ColPos::Index(pos),
                not_found: "-",
                found_value: None,
                skip_hidden: false,
            },
        )?;
    }
    Ok(())
}

/// Long pivot over the `ash` rows with `stat_2` = `PAL`: `created_on`, `plant`, `count`.
pub fn pivot_pal(ash: &Table) -> Result<Table> {
    let c = ash.col("stat_2")?;
    let rows = ash
        .rows
        .iter()
        .filter(|r| eq_ci(&r[c], STATUS_PAL))
        .cloned()
        .collect();
    super::nc_tsp::pivot(&Table::new("ash_pal", ash.headers.clone(), rows))
}

/// All stages over the three raw exports.
pub fn build_tables(
    raw_tsp: &Table,
    raw_ash: &Table,
    raw_pal: &Table,
    rules: &NcMasterpackRules,
) -> Result<NcMasterpackTables> {
    let tsp = filter_main(raw_tsp, STATUS_TSP, rules)?;
    let pal = filter_pal(raw_pal, rules)?;
    let mut ash = filter_main(raw_ash, STATUS_ASH, rules)?;
    add_lookups(&mut ash, &tsp, &pal)?;
    let pivot = pivot_pal(&ash)?;
    Ok(NcMasterpackTables {
        tsp,
        pal,
        ash,
        pivot,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const H: [&str; 11] = [
        "serial_",
        "pallet",
        "parent_serial_number",
        "storage_location",
        "status",
        "customer_name",
        "plant",
        "warehouse_number",
        "gross_weight",
        "container",
        "created_on",
    ];

    fn row(serial: &str, status: &str) -> Vec<String> {
        [
            serial,
            "",
            "",
            "S1",
            status,
            "Cust",
            "PL1",
            "E01",
            "100.5",
            "C1",
            "2026-11-30",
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

    fn rules() -> NcMasterpackRules {
        NcMasterpackRules::default()
    }

    #[test]
    fn weights_parse_with_thousands_comma() {
        assert_eq!(parse_weight("1,035.308"), Some(1035.308));
        assert_eq!(parse_weight("108.925"), Some(108.925));
        assert_eq!(parse_weight(""), None);
        assert_eq!(parse_weight("abc"), None);
    }

    #[test]
    fn main_filter_each_rule() {
        let mut pallet = row("2", "TSP");
        pallet[1] = "1".into();
        let mut plant = row("3", "TSP");
        plant[6] = "p9".into();
        let mut parent = row("4", "TSP");
        parent[2] = "X1".into();
        let mut w60 = row("5", "TSP");
        w60[8] = "60".into();
        let mut w61 = row("6", "TSP");
        w61[8] = "60.001".into();
        let mut big = row("7", "TSP");
        big[8] = "1,035.308".into();
        let mut bad = row("8", "TSP");
        bad[8] = "n/a".into();
        let mut kc = row("9", "TSP");
        kc[9] = "kc77".into();
        let mut wh = row("10", "TSP");
        wh[7] = "L01".into();
        let mut p2 = row("11", "TSP");
        p2[1] = "2".into();
        let mut totals = row("", "");
        totals[7] = String::new();
        let t = tbl(vec![
            totals,
            row("1", "TSP"),
            pallet,
            plant,
            parent,
            w60,
            w61,
            big,
            bad,
            kc,
            wh,
            p2,
            row("12", "ASH"),
        ]);
        let r = NcMasterpackRules {
            excluded_plants: vec!["P9".into()],
            ..rules()
        };
        let f = filter_main(&t, "TSP", &r).unwrap();
        assert_eq!(serials(&f), ["1", "6", "7", "11"]);
        assert_eq!(f.name, "tsp");
        assert_eq!(serials(&filter_main(&t, "ash", &r).unwrap()), ["12"]);
    }

    #[test]
    fn pal_filter_status_and_warehouse_only() {
        let mut heavy_kc = row("1", "PAL");
        heavy_kc[8] = "1".into();
        heavy_kc[9] = "KC1".into();
        heavy_kc[1] = "1".into();
        let mut wh = row("2", "PAL");
        wh[7] = "L01".into();
        let t = tbl(vec![heavy_kc, wh, row("3", "TSP"), row("4", "pal")]);
        let f = filter_pal(&t, &rules()).unwrap();
        assert_eq!(serials(&f), ["1", "4"]);
        assert_eq!(f.name, "pal");
    }

    #[test]
    fn pivot_counts_only_pal_ash_rows_by_date_and_plant() {
        let tsp = tbl(vec![row("A", "TSP")]);
        let pal = tbl(vec![row("A", "PAL"), row("B", "PAL"), row("D", "PAL")]);
        let mut e = row("E", "ASH");
        e[10] = "2026-11-29".to_string();
        let mut f = row("D", "ASH");
        f[6] = "PL0".to_string();
        let raw_ash = tbl(vec![
            row("A", "ASH"),
            row("B", "ASH"),
            row("C", "ASH"),
            e,
            f,
        ]);
        let r = build_tables(&tsp, &raw_ash, &pal, &rules()).unwrap();
        assert_eq!(r.pivot.headers, ["created_on", "plant", "count"]);
        // C and E are not in pal (stat_2 = -), so only A, B (PL1) and D (PL0) count
        let got: Vec<String> = r.pivot.rows.iter().map(|x| x.join("|")).collect();
        assert_eq!(got, ["2026-11-30|PL0|1", "2026-11-30|PL1|2"]);
    }

    #[test]
    fn ash_lookup_columns_and_missing() {
        let tsp = tbl(vec![row("A", "TSP")]);
        let pal = tbl(vec![row("B", "PAL")]);
        let raw_ash = tbl(vec![row("A", "ASH"), row("B", "ASH"), row("C", "ASH")]);
        let r = build_tables(&tsp, &raw_ash, &pal, &rules()).unwrap();
        assert_eq!(
            r.ash.headers,
            [
                "serial_",
                "pallet",
                "parent_serial_number",
                "storage_location",
                "stat_1",
                "status",
                "stat_2",
                "customer_name",
                "plant",
                "warehouse_number",
                "gross_weight",
                "container",
                "created_on"
            ]
        );
        let got: Vec<String> = r
            .ash
            .rows
            .iter()
            .map(|x| format!("{}|{}|{}|{}", x[0], x[4], x[5], x[6]))
            .collect();
        assert_eq!(got, ["A|TSP|ASH|-", "B|-|ASH|PAL", "C|-|ASH|-"]);
        assert_eq!(serials(&r.tsp), ["A"]);
        assert_eq!(serials(&r.pal), ["B"]);
    }

    #[test]
    fn empty_inputs_give_empty_tables() {
        let e = tbl(vec![]);
        let r = build_tables(&e, &e, &e, &rules()).unwrap();
        assert_eq!(r.tsp.nrows() + r.pal.nrows() + r.ash.nrows(), 0);
        assert_eq!(r.ash.headers.len(), H.len() + 2);
    }

    #[test]
    fn missing_column_is_an_error() {
        let t = Table::new("raw", vec!["serial_".into(), "status".into()], vec![]);
        assert!(filter_main(&t, "TSP", &rules()).is_err());
        assert!(filter_pal(&t, &rules()).is_err());
        let e = tbl(vec![]);
        assert!(build_tables(&e, &t, &e, &rules()).is_err());
    }
}
