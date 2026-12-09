//! `redtag` stages on a REAL (anonymised) ZMDESNR user-activity export
//! (tests/fixtures/redtag/real/raw_zmdesnr.txt, byte-exact), loaded through the production loader
//! `abc::raw`, compared with the macro sheet of the same run converted to TSV. The pivot is the
//! long form (created_on x plant, count of `serial_`).
mod common;

use common::{assert_tables_equal, load_fixture, load_real_in};
use sap_automation::abc::redtag::{self, RedtagRules};
use sap_automation::abc::table::Table;

fn macro_rules() -> RedtagRules {
    RedtagRules {
        created_by: ["USER01", "USER02", "USER03", "USER04"]
            .map(String::from)
            .to_vec(),
        ..RedtagRules::default()
    }
}

fn raw() -> Table {
    load_real_in("redtag", "redtag", "raw_zmdesnr.txt")
}

#[test]
fn loader_shape_and_totals_row() {
    let t = raw();
    assert_eq!(t.nrows(), 464, "463 data rows + the `*` totals row");
    assert_eq!(
        t.headers,
        load_fixture("redtag", "expected_zmdesnr.tsv").headers
    );
    // totals row: only Qty (the `*` marker column is dropped)
    let first = &t.rows[0];
    assert!(first[t.col("serial_").unwrap()].is_empty());
    assert!(first[t.col("status").unwrap()].is_empty());
    assert!(!first[t.col("qty").unwrap()].is_empty());
}

#[test]
fn full_pipeline_equals_the_macro_sheet_including_the_row_order() {
    let r = redtag::build_tables(raw(), &macro_rules()).unwrap();
    assert_eq!(r.zmdesnr.nrows(), 19);
    assert_tables_equal(&load_fixture("redtag", "expected_zmdesnr.tsv"), &r.zmdesnr);
    assert_tables_equal(&load_fixture("redtag", "expected_pivot.tsv"), &r.pivot);
}

#[test]
fn the_dedup_step_matters() {
    let t = raw();
    let c = |n: &str| t.col(n).unwrap();
    let (st, pl, cb) = (c("status"), c("palletized"), c("created_by"));
    let rules = macro_rules();
    let without_dedup = t
        .rows
        .iter()
        .filter(|r| r[st] == "ASH" && r[pl].is_empty() && rules.created_by.contains(&r[cb]))
        .count();
    assert!(without_dedup > 19, "{without_dedup}");
}

#[test]
fn another_status_or_user_keeps_nothing() {
    let rules = RedtagRules {
        status: "TSP".into(),
        ..macro_rules()
    };
    assert_eq!(redtag::filter(&raw(), &rules).unwrap().nrows(), 0);
    let rules = RedtagRules {
        created_by: vec!["NOBODY".into()],
        ..macro_rules()
    };
    assert_eq!(redtag::filter(&raw(), &rules).unwrap().nrows(), 0);
}
