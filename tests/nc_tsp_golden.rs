//! `nc_tsp` stages on the REAL (anonymised) ZMDESNR user-activity export of 2026-12-01
//! (tests/fixtures/nc_tsp/real/raw_zmdesnr.txt, byte-exact), loaded through the production
//! loader `abc::raw`, compared stage by stage with the macro output `11-30-2026_NC_TSP.xlsx`
//! (sheets orig, NC_TSP_tsp, main) converted to TSV. The pivot is the long form of owner
//! decision D-3 (created_on x plant, count of `serial_`) over `main`; its plant totals equal the
//! macro's cross-tab pivot sheet (checked offline before anonymising).
mod common;

use common::{assert_tables_equal, load_fixture, load_real_in};
use sap_automation::abc::nc_tsp::{self, NcTspRules};
use sap_automation::abc::table::Table;

/// Stand-ins for the four site-specific container patterns of the macro: they match nothing in
/// this export (as the real ones did not on that day), so the counts equal the macro's.
fn macro_rules() -> NcTspRules {
    let mut r = NcTspRules::default();
    r.excluded_containers
        .extend(["C9000001*", "C9000002*", "C9000003*", "C9000004*"].map(String::from));
    r
}

fn raw() -> Table {
    load_real_in("nc_tsp", "nc_tsp", "raw_zmdesnr.txt")
}

fn col(t: &Table, name: &str) -> Vec<String> {
    let c = t.col(name).unwrap();
    t.rows.iter().map(|r| r[c].clone()).collect()
}

#[test]
fn loader_shape_and_totals_row() {
    let t = raw();
    assert_eq!(t.nrows(), 12058, "12057 data rows + the `*` totals row");
    assert_eq!(
        t.headers,
        [
            "serial_",
            "pallet",
            "parent_serial_number",
            "storage_location",
            "status",
            "customer_name",
            "storage_bin",
            "material_number",
            "qty",
            "part_description",
            "created_on",
            "delivery",
            "plant",
            "warehouse_number",
            "gross_weight",
            "container"
        ]
    );
    // totals row: only Qty, blank status
    let first = &t.rows[0];
    assert_eq!(first[t.col("qty").unwrap()], "186082");
    assert!(first[t.col("status").unwrap()].is_empty());
    // normalisation: zero-stripped, `576.000` -> `576`, `0004` -> `4`
    let r = &t.rows[1];
    assert_eq!(r[t.col("qty").unwrap()], "576");
    assert_eq!(r[t.col("storage_location").unwrap()], "4");
    assert!(!r[0].starts_with('0') && r[0].len() == 9);
}

#[test]
fn filter_a_equals_orig() {
    let orig = nc_tsp::filter_a(&raw(), &macro_rules()).unwrap();
    assert_eq!(orig.nrows(), 8907);
    assert_tables_equal(&load_fixture("nc_tsp", "expected_orig.tsv"), &orig);
}

#[test]
fn filter_b_equals_tsp() {
    let orig = load_fixture("nc_tsp", "expected_orig.tsv");
    let tsp = nc_tsp::filter_b(&orig, &macro_rules()).unwrap();
    assert_eq!(tsp.nrows(), 138);
    assert_tables_equal(&load_fixture("nc_tsp", "expected_tsp.tsv"), &tsp);
}

#[test]
fn remove_first_per_bin_equals_main() {
    let tsp = load_fixture("nc_tsp", "expected_tsp.tsv");
    let main = nc_tsp::remove_first_per_bin(&tsp).unwrap();
    assert_eq!(main.nrows(), 111);
    assert_tables_equal(&load_fixture("nc_tsp", "expected_main.tsv"), &main);
}

#[test]
fn pivot_long_form_matches_macro_plant_totals() {
    let main = load_fixture("nc_tsp", "expected_main.tsv");
    let p = nc_tsp::pivot(&main).unwrap();
    assert_tables_equal(&load_fixture("nc_tsp", "expected_pivot.tsv"), &p);
    // macro cross-tab (plants FV34 55, FV50 32, FV55 21, FV56 1, FV59 2; anonymised PLxx)
    let got: Vec<(String, usize)> = col(&p, "plant")
        .into_iter()
        .zip(col(&p, "count"))
        .map(|(a, b)| (a, b.parse().unwrap()))
        .collect();
    let want = [
        ("PL34", 55),
        ("PL50", 32),
        ("PL55", 21),
        ("PL56", 1),
        ("PL59", 2),
    ]
    .map(|(a, b)| (a.to_string(), b));
    assert_eq!(got, want);
    assert_eq!(got.iter().map(|g| g.1).sum::<usize>(), 111);
    assert!(col(&p, "created_on").iter().all(|d| d == "2026-11-30"));
}

#[test]
fn full_pipeline_from_the_raw_export() {
    let r = nc_tsp::build_tables(raw(), &macro_rules()).unwrap();
    assert_eq!(
        (r.orig.nrows(), r.tsp.nrows(), r.main.nrows()),
        (8907, 138, 111)
    );
    assert_tables_equal(&load_fixture("nc_tsp", "expected_orig.tsv"), &r.orig);
    assert_tables_equal(&load_fixture("nc_tsp", "expected_tsp.tsv"), &r.tsp);
    assert_tables_equal(&load_fixture("nc_tsp", "expected_main.tsv"), &r.main);
    assert_tables_equal(&load_fixture("nc_tsp", "expected_pivot.tsv"), &r.pivot);
}

#[test]
fn kc_is_the_only_default_exclusion_and_it_matters() {
    let t = raw();
    let default = nc_tsp::filter_a(&t, &NcTspRules::default()).unwrap();
    assert_eq!(default.nrows(), 8907, "the stand-in patterns drop nothing");
    let no_kc = NcTspRules {
        excluded_containers: vec![],
        ..NcTspRules::default()
    };
    let without = nc_tsp::filter_a(&t, &no_kc).unwrap();
    assert!(without.nrows() > 8907, "KC* containers are in the data");
    assert!(col(&without, "container")
        .iter()
        .any(|c| c.starts_with("KC")));
}

#[test]
fn configured_container_patterns_are_applied_to_real_data() {
    // pick patterns that really occur among the `orig` containers and check the exact effect
    let orig = load_fixture("nc_tsp", "expected_orig.tsv");
    let mut counts: std::collections::BTreeMap<String, usize> = Default::default();
    for c in col(&orig, "container") {
        *counts.entry(c).or_default() += 1;
    }
    let mut by_size: Vec<(&String, &usize)> = counts.iter().filter(|(c, _)| c.len() > 3).collect();
    by_size.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
    let picked: Vec<String> = by_size.iter().take(4).map(|(c, _)| (*c).clone()).collect();
    assert_eq!(picked.len(), 4);
    let dropped: usize = picked.iter().map(|c| counts[c]).sum();
    let mut rules = NcTspRules::default();
    // two as exact values, two as prefix wildcards in the other case
    rules.excluded_containers.push(picked[0].clone());
    rules.excluded_containers.push(picked[1].to_lowercase());
    rules.excluded_containers.push(format!("{}*", &picked[2]));
    rules
        .excluded_containers
        .push(format!("{}?", &picked[3][..picked[3].len() - 1]));
    let a = nc_tsp::filter_a(&orig, &rules).unwrap();
    assert_eq!(a.nrows(), orig.nrows() - dropped);
    let left = col(&a, "container");
    assert!(picked.iter().all(|p| !left.contains(p)));
}
