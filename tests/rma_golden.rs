//! `rma` stages on the REAL (anonymised) exports of `tests/fixtures/rma/real`, loaded through the
//! production loader `abc::raw`, compared with the macro sheets of the same run with the two
//! deliberate differences applied (one `zvt11` row per delivery, `date` column in `vl06o`).
mod common;

use common::{assert_tables_equal, load_fixture, load_real_in};
use sap_automation::abc::k2xx;
use sap_automation::abc::rma;
use sap_automation::abc::table::Table;

fn vt11() -> Table {
    load_real_in("rma", "vt11_rma", "raw_vt11.txt")
}

fn vl06o() -> Table {
    load_real_in("rma", "vl06o", "raw_vl06o.txt")
}

fn zvt11_raw() -> Table {
    load_real_in("rma", "zvt11", "raw_zvt11.txt")
}

fn zmdetpc() -> Table {
    load_real_in("rma", "zmdetpc", "raw_zmdetpc.txt")
}

fn merged() -> Table {
    let z = rma::format_zvt11(&zvt11_raw()).unwrap();
    let mut v = vl06o();
    rma::prepare_vl06o(&mut v, &z).unwrap();
    k2xx::merge_zmdetpc(&v, &zmdetpc()).unwrap()
}

#[test]
fn vt11_equals_the_macro_sheet_except_the_cut_seal() {
    let expected = load_fixture("rma", "expected_vt11.tsv");
    let mut actual = vt11();
    assert_eq!(actual.headers, expected.headers);
    let c = actual.col("seal_number_2").unwrap();
    assert_eq!(actual.nrows(), expected.nrows());
    for (a, e) in actual.rows.iter_mut().zip(&expected.rows) {
        assert!(!a[c].is_empty() && e[c].starts_with(&a[c]));
        a[c] = e[c].clone();
    }
    assert_tables_equal(&expected, &actual);
}

#[test]
fn zvt11_equals_the_macro_sheet_with_one_row_per_delivery() {
    assert_eq!(zvt11_raw().nrows(), 9);
    assert_tables_equal(
        &load_fixture("rma", "expected_zvt11.tsv"),
        &rma::format_zvt11(&zvt11_raw()).unwrap(),
    );
}

#[test]
fn vl06o_equals_the_macro_sheet_plus_date() {
    assert_eq!(vl06o().nrows(), 23);
    assert_tables_equal(&load_fixture("rma", "expected_vl06o.tsv"), &merged());
}

#[test]
fn pivot_of_the_run() {
    let p = rma::pivot(&merged()).unwrap();
    assert_eq!(p.headers, rma::PIVOT_HEADERS);
    let rows: Vec<Vec<&str>> = p
        .rows
        .iter()
        .map(|r| r.iter().map(String::as_str).collect())
        .collect();
    assert_eq!(
        rows,
        [
            ["2026-12-04", "CUSTOMER 001 (PL02)", "PL02", "9"],
            ["2026-12-04", "CUSTOMER 002 (PL01)", "PL01", "10"],
            ["2026-12-04", "CUSTOMER 002 (PL01)", "(blank)", "0"],
        ]
    );
}
