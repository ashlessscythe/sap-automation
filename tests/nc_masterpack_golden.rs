//! `nc_masterpack` stages against anonymised subsets of the real WK48 exports
//! (`tests/fixtures/nc_masterpack/`) and the macro output sheets restricted to them, plus an
//! `#[ignore]`d full-size comparison (real, git-ignored data). Run the latter with
//! `NC_MP_FULL_RAW=<dir with *-zmdesnr_tsp.txt / _ash.txt / _pal.txt>
//!  NC_MP_FULL_EXPECTED=<dir with expected_tsp.tsv / _pal.tsv / _ash.tsv>
//!  NC_MP_EXCLUDED_PLANTS=<comma separated site plants> cargo test --test nc_masterpack_golden -- --ignored`.
mod common;

use common::{assert_tables_equal, load_fixture, load_real_in};
use sap_automation::abc::nc_masterpack::{self, parse_weight, NcMasterpackRules};
use sap_automation::abc::raw::{load_export_canonical, RawOptions};
use sap_automation::abc::table::Table;
use std::path::PathBuf;

#[test]
#[ignore]
fn full_size_week_matches_the_macro_sheets() {
    let raw = PathBuf::from(std::env::var("NC_MP_FULL_RAW").expect("NC_MP_FULL_RAW"));
    let exp = PathBuf::from(std::env::var("NC_MP_FULL_EXPECTED").expect("NC_MP_FULL_EXPECTED"));
    let rules = NcMasterpackRules {
        excluded_plants: std::env::var("NC_MP_EXCLUDED_PLANTS")
            .unwrap_or_default()
            .split(',')
            .map(str::to_string)
            .collect(),
        ..NcMasterpackRules::default()
    };
    let load = |suffix: &str| -> Table {
        let p = std::fs::read_dir(&raw)
            .unwrap()
            .map(|e| e.unwrap().path())
            .find(|p| p.to_string_lossy().ends_with(suffix))
            .unwrap_or_else(|| panic!("no *{suffix} in {}", raw.display()));
        load_export_canonical(
            "nc_masterpack",
            suffix,
            &std::fs::read(p).unwrap(),
            &RawOptions::default(),
        )
        .unwrap()
    };
    let tsv = |f: &str| Table::from_tsv(f, &std::fs::read_to_string(exp.join(f)).unwrap()).unwrap();
    let r = nc_masterpack::build_tables(
        &load("zmdesnr_tsp.txt"),
        &load("zmdesnr_ash.txt"),
        &load("zmdesnr_pal.txt"),
        &rules,
    )
    .unwrap();
    println!(
        "tsp {} pal {} ash {}",
        r.tsp.nrows(),
        r.pal.nrows(),
        r.ash.nrows()
    );
    // the macro workbook stores `gross_weight` as a number (no thousands comma)
    let fix = |mut t: Table| -> Table {
        let c = t.col("gross_weight").unwrap();
        for row in &mut t.rows {
            row[c] = row[c].replace(',', "");
        }
        t
    };
    // the text export cuts `delivery` to 7 characters on some rows (as VT11 cuts `Seal Number 2`):
    // compare it as a prefix of the macro value
    let cut = |mut e: Table, a: &Table| -> Table {
        let c = e.col("delivery").unwrap();
        for (er, ar) in e.rows.iter_mut().zip(&a.rows) {
            if er[c].starts_with(&ar[c]) {
                er[c] = ar[c].clone();
            }
        }
        e
    };
    for (name, t) in [("tsp", r.tsp), ("pal", r.pal), ("ash", r.ash)] {
        let t = fix(t);
        assert_tables_equal(&cut(tsv(&format!("expected_{name}.tsv")), &t), &t);
    }
}

// ---------------------------------------------------------------------------------------------
// anonymised fixture subset (tests/fixtures/nc_masterpack, see its README)

fn raw(kind: &str) -> Table {
    load_real_in("nc_masterpack", "nc_masterpack", &format!("raw_{kind}.txt"))
}

fn expected(kind: &str) -> Table {
    load_fixture("nc_masterpack", &format!("expected_{kind}.tsv"))
}

/// Site rules of the tests: the committed defaults (warehouse `E01`, `KC*`, min weight 60) and a
/// neutral excluded plant that is not in the data.
fn rules() -> NcMasterpackRules {
    NcMasterpackRules {
        excluded_plants: vec!["P9".to_string()],
        ..NcMasterpackRules::default()
    }
}

/// The macro sheet stores `gross_weight` as a number (no thousands comma).
fn no_comma(mut t: Table) -> Table {
    let c = t.col("gross_weight").unwrap();
    for row in &mut t.rows {
        row[c] = row[c].replace(',', "");
    }
    t
}

/// The text export cuts `delivery` to 7 characters on some rows: compare as a prefix.
fn delivery_prefix(mut e: Table, a: &Table) -> Table {
    let c = e.col("delivery").unwrap();
    for (er, ar) in e.rows.iter_mut().zip(&a.rows) {
        if er[c].starts_with(&ar[c]) {
            er[c] = ar[c].clone();
        }
    }
    e
}

fn built() -> nc_masterpack::NcMasterpackTables {
    nc_masterpack::build_tables(&raw("tsp"), &raw("ash"), &raw("pal"), &rules()).unwrap()
}

fn cells(t: &Table, col: &str) -> Vec<String> {
    let c = t.col(col).unwrap();
    t.rows.iter().map(|r| r[c].clone()).collect()
}

#[test]
fn fixture_stages_match_the_macro_sheets() {
    let r = built();
    for (name, t) in [("tsp", r.tsp), ("pal", r.pal), ("ash", r.ash)] {
        let t = no_comma(t);
        let e = delivery_prefix(expected(name), &t);
        assert!(t.nrows() >= 30, "{name}: {} rows", t.nrows());
        assert_tables_equal(&e, &t);
    }
}

#[test]
fn every_filter_branch_is_present_in_the_raw_subsets() {
    for kind in ["tsp", "ash"] {
        let t = raw(kind);
        let c = |n: &str| t.col(n).unwrap();
        let rows = &t.rows;
        let data: Vec<&Vec<String>> = rows
            .iter()
            .filter(|r| !r[c("serial_")].is_empty())
            .collect();
        assert!(data.len() >= 60, "{kind}: {} data rows", data.len());
        let any = |f: &dyn Fn(&Vec<String>) -> bool| data.iter().any(|r| f(r));
        assert!(any(&|r| r[c("pallet")] == "1"), "{kind}: pallet = 1");
        assert!(
            any(&|r| !r[c("parent_serial_number")].is_empty()),
            "{kind}: parent"
        );
        assert!(
            any(&|r| parse_weight(&r[c("gross_weight")]).is_some_and(|w| w < 60.0)),
            "{kind}: weight below 60"
        );
        assert!(any(&|r| r[c("warehouse_number")] != "E01"), "{kind}: wh");
        assert!(any(&|r| r[c("container")].starts_with("KC")), "{kind}: KC*");
        // the production loader strips the thousands comma of the text export
        assert!(
            any(&|r| parse_weight(&r[c("gross_weight")]).is_some_and(|w| w >= 1000.0)),
            "{kind}: weight of 1,000 or more"
        );
        assert!(
            data.iter()
                .all(|r| r[c("status")].eq_ignore_ascii_case(&kind.to_uppercase())),
            "{kind}: status"
        );
    }
    let tsp = raw("tsp");
    let w = tsp.col("gross_weight").unwrap();
    assert!(
        tsp.rows.iter().any(|r| parse_weight(&r[w]) == Some(60.0)),
        "a weight of exactly 60 (dropped: the rule is strictly greater)"
    );
    // the files really hold a thousands comma, and a KEPT row of tsp / ash has such a weight
    // (edited, see README): the loader strips the comma, the filter compares the number
    let r = built();
    for (kind, t) in [("tsp", &r.tsp), ("ash", &r.ash)] {
        let text = std::fs::read_to_string(format!(
            "{}/tests/fixtures/nc_masterpack/real/raw_{kind}.txt",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap();
        assert!(
            text.contains(",0") || text.contains(",1"),
            "{kind}: comma in file"
        );
        assert!(
            cells(t, "gross_weight")
                .iter()
                .any(|g| parse_weight(g).is_some_and(|w| w >= 1000.0)),
            "{kind}: kept row with a weight of 1,000 or more"
        );
    }
    let pal = raw("pal");
    let wh = pal.col("warehouse_number").unwrap();
    assert!(pal.rows.iter().any(|r| r[wh] == "E01"));
    assert!(pal.rows.iter().any(|r| r[wh] != "E01" && !r[wh].is_empty()));
    // the text export cuts the pal delivery to 7 characters, the macro sheet has 8
    let d = expected("pal");
    let (rd, ed) = (cells(&r.pal, "delivery"), cells(&d, "delivery"));
    assert!(rd
        .iter()
        .zip(&ed)
        .any(|(a, b)| a.len() < b.len() && b.starts_with(a.as_str())));
}

#[test]
fn ash_lookups_hit_and_miss() {
    let r = built();
    let s1 = cells(&r.ash, "stat_1");
    let s2 = cells(&r.ash, "stat_2");
    for (a, b) in [("TSP", "PAL"), ("TSP", "-"), ("-", "PAL"), ("-", "-")] {
        assert!(
            s1.iter().zip(&s2).any(|(x, y)| x == a && y == b),
            "no ash row with stat_1 {a} / stat_2 {b}"
        );
    }
    // positions: stat_1 before status, stat_2 after it
    let h = &r.ash.headers;
    let pos = |n: &str| h.iter().position(|x| x == n).unwrap();
    assert_eq!(pos("stat_1") + 1, pos("status"));
    assert_eq!(pos("status") + 1, pos("stat_2"));
    // a hit means the serial is really in the other (filtered) table
    let tsp = cells(&r.tsp, "serial_");
    let pal = cells(&r.pal, "serial_");
    for (i, s) in cells(&r.ash, "serial_").iter().enumerate() {
        assert_eq!(s1[i] == "TSP", tsp.contains(s), "stat_1 of {s}");
        assert_eq!(s2[i] == "PAL", pal.contains(s), "stat_2 of {s}");
    }
}

#[test]
fn an_excluded_plant_drops_its_rows_from_tsp_and_ash() {
    // the WK48 data has no plant that the owner excludes, so exclude a plant of the data and derive
    // the expectation from the macro sheets: rows of that plant leave, a serial that was a TSP hit
    // only through such a row becomes `-`.
    let e_tsp = expected("tsp");
    let plant = e_tsp.col("plant").unwrap();
    let victim = e_tsp.rows[0][plant].clone();
    let rules = NcMasterpackRules {
        excluded_plants: vec![victim.clone()],
        ..NcMasterpackRules::default()
    };
    let r = nc_masterpack::build_tables(&raw("tsp"), &raw("ash"), &raw("pal"), &rules).unwrap();

    let want_tsp: Vec<Vec<String>> = e_tsp
        .rows
        .iter()
        .filter(|row| row[plant] != victim)
        .cloned()
        .collect();
    assert!(want_tsp.len() < e_tsp.nrows(), "the plant has kept rows");
    let (sc, dc) = (
        e_tsp.col("serial_").unwrap(),
        e_tsp.col("delivery").unwrap(),
    );
    let got = no_comma(r.tsp);
    assert_eq!(
        cells(&got, "serial_"),
        want_tsp.iter().map(|x| x[sc].clone()).collect::<Vec<_>>()
    );
    let _ = dc;
    assert!(cells(&got, "plant").iter().all(|p| *p != victim));

    let e_ash = expected("ash");
    let (ap, ash_s, s1) = (
        e_ash.col("plant").unwrap(),
        e_ash.col("serial_").unwrap(),
        e_ash.col("stat_1").unwrap(),
    );
    let lost: Vec<&String> = e_tsp
        .rows
        .iter()
        .filter(|row| row[plant] == victim)
        .map(|row| &row[sc])
        .collect();
    let want_ash: Vec<(String, String)> = e_ash
        .rows
        .iter()
        .filter(|row| row[ap] != victim)
        .map(|row| {
            let st = if lost.contains(&&row[ash_s]) {
                "-".to_string()
            } else {
                row[s1].clone()
            };
            (row[ash_s].clone(), st)
        })
        .collect();
    let got: Vec<(String, String)> = cells(&r.ash, "serial_")
        .into_iter()
        .zip(cells(&r.ash, "stat_1"))
        .collect();
    assert_eq!(got, want_ash);
    // wildcard patterns work the same way
    let wild = NcMasterpackRules {
        excluded_plants: vec![format!("{}*", &victim[..victim.len() - 1])],
        ..NcMasterpackRules::default()
    };
    let w = nc_masterpack::build_tables(&raw("tsp"), &raw("ash"), &raw("pal"), &wild).unwrap();
    assert!(w.tsp.nrows() <= got_len(&rules, &raw("tsp")));
}

fn got_len(rules: &NcMasterpackRules, tsp: &Table) -> usize {
    nc_masterpack::filter_main(tsp, "TSP", rules)
        .unwrap()
        .nrows()
}

#[test]
fn row_order_is_export_order() {
    // no sorting, no dedup: the serials of each table are a subsequence of the raw export
    let r = built();
    for (kind, t) in [("tsp", &r.tsp), ("ash", &r.ash), ("pal", &r.pal)] {
        let raw_serials = cells(&raw(kind), "serial_");
        let mut it = raw_serials.iter();
        for s in cells(t, "serial_") {
            assert!(it.any(|x| *x == s), "{kind}: {s} out of order");
        }
    }
}
