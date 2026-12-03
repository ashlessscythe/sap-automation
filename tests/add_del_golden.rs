//! `add_del` stages on an anonymised subset (18 shipments) of the real WK48 raw exports
//! (tests/fixtures/add_del/real, byte-exact in structure), loaded through the production loader
//! `abc::raw`; the expected tables are the macro workbook's own sheets restricted to the same
//! shipments (see tests/fixtures/add_del/README.md). The full-size comparison (749 `zvt11`,
//! 1310 `vt22` rows) is the `#[ignore]`d test at the end.
mod common;

use common::{assert_tables_equal, load_fixture, load_real_in};
use sap_automation::abc::add_del;
use sap_automation::abc::raw::{load_export_canonical, RawOptions};
use sap_automation::abc::table::Table;
use std::path::PathBuf;

fn raw_vt22_bytes() -> Vec<u8> {
    let p: PathBuf = [
        env!("CARGO_MANIFEST_DIR"),
        "tests",
        "fixtures",
        "add_del",
        "real",
        "raw_vt22.txt",
    ]
    .iter()
    .collect();
    std::fs::read(p).unwrap()
}

fn expected(name: &str) -> Table {
    load_fixture("add_del", name)
}

fn zvt11() -> Table {
    add_del::build_zvt11(
        &load_real_in("add_del", "zvt11", "raw_zvt11.txt"),
        &load_real_in("add_del", "zmdetpc", "raw_zmdetpc.txt"),
    )
    .unwrap()
}

fn col(t: &Table, name: &str) -> Vec<String> {
    let c = t.col(name).unwrap();
    t.rows.iter().map(|r| r[c].clone()).collect()
}

#[test]
fn zvt11_equals_the_macro_sheet() {
    let z = zvt11();
    assert_eq!(z.nrows(), 24);
    assert_tables_equal(&expected("expected_zvt11.tsv"), &z);
}

#[test]
fn zvt11_covers_the_special_rows() {
    let z = zvt11();
    // deliveries without a ZMDETPC row keep blank merge cells, pallets is 1 everywhere
    let blanks = z
        .rows
        .iter()
        .filter(|r| r[7].is_empty() && r[8].is_empty() && r[9].is_empty() && r[10].is_empty())
        .count();
    assert_eq!(blanks, 2);
    assert!(col(&z, "pallets").iter().all(|p| p == "1"));
    assert!(col(&z, "trailer_number").iter().any(String::is_empty));
    assert!(col(&z, "trailer_number").iter().any(|t| t == "NA"));
    // the raw fixture holds more rows than the deduplicated table
    let raw = load_real_in("add_del", "zvt11", "raw_zvt11.txt");
    assert_eq!(raw.nrows(), 68);
    // first row of a delivery wins: the edited later duplicate (other plant) is not used
    let plants: std::collections::BTreeSet<_> = raw
        .rows
        .iter()
        .map(|r| {
            (
                r[raw.col("delivery").unwrap()].clone(),
                r[raw.col("plant").unwrap()].clone(),
            )
        })
        .collect();
    assert!(plants.len() > z.nrows());
}

#[test]
fn zvt11_pivot_arithmetic() {
    let z = zvt11();
    let p = add_del::pivot_date_plant_total(&z).unwrap();
    assert_eq!(p.headers, ["date", "plant", "total"]);
    assert_eq!(add_del::total_sum(&z).unwrap(), 285.0);
    let total: f64 = col(&p, "total")
        .iter()
        .map(|v| v.parse::<f64>().unwrap())
        .sum();
    assert_eq!(total, 285.0);
    // independent count per (date, plant) from the expected macro table
    let e = expected("expected_zvt11.tsv");
    let mut want: std::collections::BTreeMap<(String, String), f64> = Default::default();
    for r in &e.rows {
        *want.entry((r[0].clone(), r[4].clone())).or_default() +=
            r[10].parse::<f64>().unwrap_or(0.0);
    }
    let got: std::collections::BTreeMap<(String, String), f64> = p
        .rows
        .iter()
        .map(|r| ((r[0].clone(), r[1].clone()), r[2].parse().unwrap()))
        .collect();
    assert_eq!(got, want);
    // ascending by date, then plant
    let keys: Vec<_> = p
        .rows
        .iter()
        .map(|r| (r[0].clone(), r[1].clone()))
        .collect();
    let mut sorted = keys.clone();
    sorted.sort();
    assert_eq!(keys, sorted);
}

#[test]
fn vt22_equals_the_macro_sheet_including_yes_no_blank() {
    let t = add_del::build_vt22(&raw_vt22_bytes()).unwrap();
    assert_eq!(t.nrows(), 89);
    assert_tables_equal(&expected("expected_vt22.tsv"), &t);
    let ch = col(&t, "changes");
    for v in ["YES", "NO", ""] {
        assert!(ch.iter().any(|c| c == v), "no {v:?} in the fixture");
    }
}

#[test]
fn vt22_raw_parse_keeps_every_record() {
    let t = add_del::parse_vt22(&raw_vt22_bytes()).unwrap();
    assert_eq!(t.headers, add_del::VT22_RAW_HEADERS);
    assert_eq!(t.nrows(), 89);
    assert!(col(&t, "shipment_number")
        .iter()
        .all(|s| !s.starts_with('0')));
}

#[test]
fn vl06o_loads_with_canonical_names_and_is_not_deduped() {
    let v = load_real_in("add_del", "vl06o", "raw_vl06o.txt");
    assert_eq!(v.nrows(), 142);
    assert_tables_equal(&expected("expected_vl06o.tsv"), &v);
}

#[test]
fn vt11_loads_with_canonical_names() {
    // the list export cuts `Seal Number 2` (column width): the raw seal is a prefix of the
    // macro's full text, every other column must be equal
    let mut v = load_real_in("add_del", "vt11_add_del", "raw_vt11.txt");
    let mut e = expected("expected_vt11.tsv");
    assert_eq!(v.nrows(), 18);
    assert_eq!(v.headers, e.headers);
    let c = v.col("seal_number_2").unwrap();
    let mut cut = 0;
    for (vr, er) in v.rows.iter_mut().zip(e.rows.iter_mut()) {
        assert!(er[c].starts_with(&vr[c]), "{:?} vs {:?}", vr[c], er[c]);
        assert_eq!(vr[c].is_empty(), er[c].is_empty());
        if vr[c] != er[c] {
            cut += 1;
        }
        er[c] = vr[c].clone();
    }
    assert!(cut > 0, "the fixture should contain a cut seal number");
    assert_tables_equal(&e, &v);
}

#[test]
fn shipments_for_vt22_come_from_the_zvt11_table() {
    let z = zvt11();
    let s = add_del::shipment_values(&z).unwrap();
    assert_eq!(s.len(), 18);
    // every shipment of VT22 is one of them
    let t = add_del::build_vt22(&raw_vt22_bytes()).unwrap();
    for sh in col(&t, "shipment_number") {
        assert!(s.contains(&sh));
    }
}

#[test]
fn stages_are_deterministic_on_unsorted_input() {
    let mut raw = load_real_in("add_del", "zvt11", "raw_zvt11.txt");
    let mut tpc = load_real_in("add_del", "zmdetpc", "raw_zmdetpc.txt");
    raw.rows.reverse();
    // reversing makes the former LAST row of a delivery the first one: only compare the shape
    tpc.rows.reverse();
    let z = add_del::build_zvt11(&raw, &tpc).unwrap();
    assert_eq!(z.nrows(), 24);
    let d = col(&z, "delivery");
    let mut s = d.clone();
    s.sort_by_key(|x| x.parse::<u64>().unwrap());
    assert_eq!(d, s);
}

/// Full-size WK48 run against the real (non-anonymised, git-ignored) exports. Run with
/// `ADD_DEL_FULL_RAW=<dir with the raw .txt files> ADD_DEL_FULL_EXPECTED=<dir with expected_*.tsv>
/// cargo test --test add_del_golden -- --ignored`.
#[test]
#[ignore]
fn full_size_week_matches_the_macro_sheets() {
    let raw = PathBuf::from(std::env::var("ADD_DEL_FULL_RAW").expect("ADD_DEL_FULL_RAW"));
    let exp = PathBuf::from(std::env::var("ADD_DEL_FULL_EXPECTED").expect("ADD_DEL_FULL_EXPECTED"));
    let find = |suffix: &str| -> Vec<u8> {
        let p = std::fs::read_dir(&raw)
            .unwrap()
            .map(|e| e.unwrap().path())
            .find(|p| p.to_string_lossy().ends_with(suffix))
            .unwrap_or_else(|| panic!("no *{suffix} in {}", raw.display()));
        std::fs::read(p).unwrap()
    };
    let load = |tc: &str, suffix: &str| {
        load_export_canonical(tc, suffix, &find(suffix), &RawOptions::default()).unwrap()
    };
    let tsv = |f: &str| Table::from_tsv(f, &std::fs::read_to_string(exp.join(f)).unwrap()).unwrap();
    let z = add_del::build_zvt11(
        &load("zvt11", "-zvt11.txt"),
        &load("zmdetpc", "-zmdetpc.txt"),
    )
    .unwrap();
    println!("zvt11 rows: {}", z.nrows());
    assert_tables_equal(&tsv("expected_zvt11.tsv"), &z);
    let v = add_del::build_vt22(&find("_vt22.txt")).unwrap();
    println!("vt22 rows: {}", v.nrows());
    assert_tables_equal(&tsv("expected_vt22.tsv"), &v);
    let vl = load("vl06o", "-vl06o.txt");
    assert_tables_equal(&tsv("expected_vl06o.tsv"), &vl);
}
