//! `inb_tsp` stages on the first 1500 rows of a REAL ZMDESNR user-activity export of 2026-12-01
//! (anonymised, byte-exact: tests/fixtures/inb_tsp/real/raw_zmdesnr.txt), loaded through the
//! production loader `abc::raw`. The expected tables were computed by an independent script
//! and cross-checked with the `inb_rs` tool (identical `Filtered_Data` and `Pivot` when its
//! substring `ignore_bins` match is used). Some rows were edited after anonymising to exercise
//! the rules (see tests/fixtures/inb_tsp/README.txt).
mod common;

use common::{assert_tables_equal, load_fixture, load_real_in};
use sap_automation::abc::inb_tsp::{self, InbTspRules};
use sap_automation::abc::table::Table;

/// Stand-ins for the site values: excluded plant `PL90`, ignored bin prefixes `XA-`, `XB-`,
/// `RT`, `FLOOR`.
fn rules() -> InbTspRules {
    InbTspRules {
        exclude_plants: vec!["PL90".into()],
        ignore_bins: ["XA-", "XB-", "RT", "FLOOR"].map(String::from).to_vec(),
        ..Default::default()
    }
}

fn raw() -> Table {
    load_real_in("inb_tsp", "inb_tsp", "raw_zmdesnr.txt")
}

fn col(t: &Table, name: &str) -> Vec<String> {
    let c = t.col(name).unwrap();
    t.rows.iter().map(|r| r[c].clone()).collect()
}

fn t(rows: &[[&str; 6]]) -> Table {
    // created_on, plant, lm_serial_number, created_by, storage_bin, time (+ blank parent, sloc 4)
    let headers: Vec<String> = [
        "lm_serial_number",
        "parent_serial_number",
        "plant",
        "storage_location",
        "created_by",
        "created_on",
        "time",
        "storage_bin",
    ]
    .map(String::from)
    .to_vec();
    let rows = rows
        .iter()
        .enumerate()
        .map(|(i, r)| {
            vec![
                format!("{}", 100 + i),
                String::new(),
                r[1].to_string(),
                "4".to_string(),
                r[3].to_string(),
                r[0].to_string(),
                r[5].to_string(),
                r[4].to_string(),
            ]
        })
        .collect();
    Table::new("raw", headers, rows)
}

#[test]
fn loader_shape() {
    let r = raw();
    assert_eq!(r.nrows(), 1500);
    assert_eq!(
        r.headers,
        [
            "lm_serial_number",
            "status",
            "parent_serial_number",
            "plant",
            "warehouse_number",
            "storage_location",
            "delivery",
            "customer",
            "created_by",
            "created_on",
            "time",
            "storage_bin",
            "time_stamp"
        ]
    );
    // 0900003676 -> serial without the leading zero, `0004` -> `4`, 21-digit time stamp kept
    assert_eq!(r.rows[0][0], "900003676");
    assert_eq!(r.rows[0][5], "4");
    assert_eq!(r.rows[0][12].len(), 21);
    // rows without the trailing time stamp are padded
    assert!(r.rows.iter().any(|x| x[12].is_empty()));
    assert_tables_equal(&load_fixture("inb_tsp", "expected_orig.tsv"), &raw());
}

#[test]
fn stage_counts_on_the_fixture() {
    let r = raw();
    let c = inb_tsp::complete_rows(&r).unwrap();
    assert_eq!(c.nrows(), 1500);
    let p = inb_tsp::parent_filter(&c, &rules()).unwrap();
    assert_eq!(p.nrows(), 288);
    let pl = inb_tsp::plant_filter(&p, &rules()).unwrap();
    assert_eq!(pl.nrows(), 282);
    let s = inb_tsp::storage_location_filter(&pl, &rules()).unwrap();
    assert_eq!(s.nrows(), 281);
    let d = inb_tsp::sort_and_dedup(&s, &rules()).unwrap();
    assert_eq!(d.nrows(), 241);
}

#[test]
fn full_pipeline_equals_expected_tables() {
    let r = inb_tsp::build_tables(raw(), &rules()).unwrap();
    assert_tables_equal(&load_fixture("inb_tsp", "expected_orig.tsv"), &r.orig);
    assert_tables_equal(
        &load_fixture("inb_tsp", "expected_filtered.tsv"),
        &r.filtered,
    );
    assert_tables_equal(&load_fixture("inb_tsp", "expected_pivot.tsv"), &r.pivot);
    assert_eq!(
        (r.orig.name.as_str(), r.filtered.name.as_str()),
        ("orig", "filtered")
    );
    assert_eq!(r.pivot.name, "pivot");
    // pivot total = filtered rows; two dates; the excluded plant never appears
    let total: usize = r
        .pivot
        .rows
        .iter()
        .flat_map(|x| x[1..].iter())
        .map(|v| v.parse::<usize>().unwrap())
        .sum();
    assert_eq!(total, 241);
    assert_eq!(col(&r.pivot, "created_on"), ["2026-11-30", "2026-12-01"]);
    assert!(!r.pivot.headers.iter().any(|h| h == "PL90"));
}

#[test]
fn ignore_bins_are_a_prefix_match_unlike_inb_rs() {
    // the substring match of inb_rs kept three more rows: 09RT-1-001 contains RT, starts with 09
    let f = inb_tsp::build_tables(raw(), &rules()).unwrap().filtered;
    let bins = col(&f, "storage_bin");
    assert_eq!(bins.iter().filter(|b| *b == "09RT-1-001").count(), 1);
    assert_eq!(bins.iter().filter(|b| *b == "RT-01").count(), 3);
    assert_eq!(bins.iter().filter(|b| *b == "FLOOR").count(), 3);
    // anchored window: 11:00:00 and 11:01:10 kept; 11:00:40, 11:01:40 and 11:02:10 (exactly 60 s) dropped
    let (b, tm) = (f.col("storage_bin").unwrap(), f.col("time").unwrap());
    let anch: Vec<&str> = f
        .rows
        .iter()
        .filter(|r| r[b] == "ANCH-1")
        .map(|r| r[tm].as_str())
        .collect();
    assert_eq!(anch, ["11:00:00", "11:01:10"]);
}

#[test]
fn defaults_are_neutral() {
    let d = InbTspRules::default();
    assert!(d.exclude_plants.is_empty() && d.ignore_bins.is_empty());
    assert_eq!(d.storage_locations, [4, 11]);
    assert_eq!(d.dedup_seconds, 60);
    assert!(d.drop_nonblank_parent);
}

#[test]
fn window_is_anchored_on_the_last_kept_row() {
    let raw = t(&[
        ["2026-12-01", "P1", "x", "U1", "B1", "10:00:00"],
        ["2026-12-01", "P1", "x", "U1", "B1", "10:00:40"],
        ["2026-12-01", "P1", "x", "U1", "B1", "10:01:10"],
        ["2026-12-01", "P1", "x", "U1", "B1", "10:02:10"],
        // other key never dedups against B1
        ["2026-12-01", "P1", "x", "U1", "B2", "10:00:41"],
        ["2026-12-01", "P1", "x", "U2", "B1", "10:00:42"],
    ]);
    let f = inb_tsp::build_tables(raw, &InbTspRules::default())
        .unwrap()
        .filtered;
    let kept: Vec<(String, String, String)> = f
        .rows
        .iter()
        .map(|r| (r[4].clone(), r[7].clone(), r[6].clone()))
        .collect();
    // 10:02:10 is exactly 60 s after 10:01:10 and goes
    assert_eq!(
        kept,
        [
            ("U1".into(), "B1".into(), "10:00:00".into()),
            ("U1".into(), "B1".into(), "10:01:10".into()),
            ("U1".into(), "B2".into(), "10:00:41".into()),
            ("U2".into(), "B1".into(), "10:00:42".into()),
        ]
    );
}

#[test]
fn storage_location_is_numeric_and_listed() {
    let mut raw = t(&[
        ["2026-12-01", "P1", "x", "U1", "B1", "10:00:00"],
        ["2026-12-01", "P1", "x", "U1", "B2", "10:00:00"],
        ["2026-12-01", "P1", "x", "U1", "B3", "10:00:00"],
        ["2026-12-01", "P1", "x", "U1", "B4", "10:00:00"],
    ]);
    let s = raw.col("storage_location").unwrap();
    raw.rows[0][s] = "0011".into();
    raw.rows[1][s] = "7".into();
    raw.rows[2][s] = "".into();
    raw.rows[3][s] = "x".into();
    let f = inb_tsp::build_tables(raw.clone(), &InbTspRules::default())
        .unwrap()
        .filtered;
    assert_eq!(col(&f, "storage_bin"), ["B1"]);
    // an empty list switches the filter off; a bin that looks like a location does not rescue a row
    let off = InbTspRules {
        storage_locations: vec![],
        ..Default::default()
    };
    assert_eq!(
        inb_tsp::build_tables(raw, &off).unwrap().filtered.nrows(),
        4
    );
}

#[test]
fn incomplete_rows_parents_and_plants() {
    let mut raw = t(&[
        ["2026-12-01", "P1", "x", "U1", "B1", "10:00:00"],
        ["2026-12-01", "p9", "x", "U1", "B2", "10:00:00"],
        ["2026-12-01", "P1", "x", "", "B3", "10:00:00"],
        ["12/02/2026", "P2", "x", "U1", "B4", "10:00:00"],
        ["2026-12-01", "P1", "x", "U1", "B5", "10:00:00"],
    ]);
    let pa = raw.col("parent_serial_number").unwrap();
    raw.rows[4][pa] = "99".into();
    let rules = InbTspRules {
        exclude_plants: vec!["P9".into()],
        ..Default::default()
    };
    let f = inb_tsp::build_tables(raw.clone(), &rules).unwrap().filtered;
    // B2 excluded plant (case-insensitive), B3 no user, B5 child; B4's date becomes ISO
    assert_eq!(col(&f, "storage_bin"), ["B1", "B4"]);
    assert_eq!(col(&f, "created_on"), ["2026-12-01", "2026-12-02"]);
    // parent filter off keeps the child
    let keep = InbTspRules {
        drop_nonblank_parent: false,
        ..rules
    };
    assert_eq!(
        inb_tsp::build_tables(raw, &keep).unwrap().filtered.nrows(),
        3
    );
}

#[test]
fn empty_input_and_missing_column() {
    let empty = Table::new("raw", t(&[]).headers, vec![]);
    let r = inb_tsp::build_tables(empty, &InbTspRules::default()).unwrap();
    assert_eq!(
        (r.orig.nrows(), r.filtered.nrows(), r.pivot.nrows()),
        (0, 0, 0)
    );
    assert_eq!(r.pivot.headers, ["created_on"]);

    let mut bad = t(&[["2026-12-01", "P1", "x", "U1", "B1", "10:00:00"]]);
    let c = bad.col("time").unwrap();
    bad.headers.remove(c);
    for row in &mut bad.rows {
        row.remove(c);
    }
    let e = inb_tsp::build_tables(bad, &InbTspRules::default()).unwrap_err();
    assert!(e.to_string().contains("time"), "{e}");
}

// --- the two `Storage Bin` columns of the SAP column list -----------------------------------

fn load_text(text: &str) -> anyhow::Result<Table> {
    sap_automation::abc::raw::load_export_canonical(
        "inb_tsp",
        "t",
        text.as_bytes(),
        &sap_automation::abc::raw::RawOptions::default(),
    )
}

const HEAD_GOOD_FIRST: &str = "\tLM Serial\tStatus\tPlnt\tStorageBin\tBin\tCreated On\r\n\r\n";
const HEAD_BIN_FIRST: &str = "\tLM Serial\tStatus\tPlnt\tBin\tStorageBin\tCreated On\r\n\r\n";

#[test]
fn both_bin_columns_use_storagebin_whatever_the_order() {
    let a = load_text(&format!(
        "{HEAD_GOOD_FIRST}\t1\tTSP\tPL01\tGOOD-1\tWRONG-1\t2026-12-01\r\n"
    ))
    .unwrap();
    let b = load_text(&format!(
        "{HEAD_BIN_FIRST}\t1\tTSP\tPL01\tWRONG-1\tGOOD-1\t2026-12-01\r\n"
    ))
    .unwrap();
    for t in [&a, &b] {
        assert_eq!(
            t.headers,
            [
                "lm_serial_number",
                "status",
                "plant",
                "storage_bin",
                "created_on"
            ]
        );
        assert_eq!(col(t, "storage_bin"), ["GOOD-1"]);
        assert!(t.col("bin").is_err());
    }
}

#[test]
fn only_storagebin_works_and_only_bin_is_an_error() {
    let ok = load_text("\tLM Serial\tPlnt\tStorageBin\r\n\r\n\t1\tPL01\tGOOD-1\r\n").unwrap();
    assert_eq!(col(&ok, "storage_bin"), ["GOOD-1"]);
    let err = load_text("\tLM Serial\tPlnt\tBin\r\n\r\n\t1\tPL01\tWRONG-1\r\n").unwrap_err();
    let msg = format!("{err:#}");
    assert!(
        msg.contains("'Bin' but no 'StorageBin'") && msg.contains("wrong"),
        "{msg}"
    );
}
