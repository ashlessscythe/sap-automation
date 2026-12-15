//! `run_n999` and the `n999` stages on the anonymised real LX03 export of
//! `tests/fixtures/n999/real`, loaded through the production loader and compared with the macro
//! sheets of the same day.
mod common;

use anyhow::{anyhow, Result};
use chrono::NaiveDate;
use common::{assert_tables_equal, load_fixture, load_real_in};
use sap_automation::abc::n999;
use sap_automation::abc::n999_runner::{run_n999, N999Selection, N999Steps};
use sap_automation::abc::run::RunDate;
use sap_automation::abc::runner::{OutputSpec, StepOutput};
use sap_automation::abc::table::Table;
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Real,
    NoData,
    Fail,
    MissingColumn,
}

struct Fake {
    mode: Mode,
    calls: Vec<(String, String)>,
}

impl N999Steps for Fake {
    fn lx03(&mut self, variant: &str, layout: &str) -> Result<StepOutput> {
        self.calls.push((variant.into(), layout.into()));
        let real = load_real_in("n999", "lx03", "raw_lx03.txt");
        match self.mode {
            Mode::NoData => Ok(StepOutput::NoData("no data".into())),
            Mode::Fail => Err(anyhow!("lx03 export failed")),
            Mode::MissingColumn => {
                let mut t = real;
                let c = t.col("storage_type").unwrap();
                t.headers.remove(c);
                for r in &mut t.rows {
                    r.remove(c);
                }
                Ok(StepOutput::Table(t))
            }
            Mode::Real => Ok(StepOutput::Table(real)),
        }
    }
}

fn ymd(y: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, d).unwrap()
}

fn temp_out(tag: &str) -> OutputSpec {
    let dir = std::env::temp_dir().join(format!("n999_runner_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    OutputSpec {
        reports_dir: dir,
        today: ymd(2026, 12, 15),
    }
}

fn day() -> RunDate {
    RunDate {
        date1: ymd(2026, 12, 14),
        date2: None,
    }
}

fn sel() -> N999Selection {
    N999Selection {
        lx03_variant: "V".into(),
        lx03_layout: "L".into(),
        drop_text_bins: true,
    }
}

fn read(out: &OutputSpec, table: &str) -> Table {
    let p: PathBuf = out
        .reports_dir
        .join("scorecard")
        .join("2026-12-15")
        .join("n999")
        .join(format!(
            "12-14-2026_N999_{}.tsv",
            table.to_ascii_uppercase()
        ));
    let text = std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    Table::from_tsv(table, &text).unwrap()
}

#[test]
fn the_stages_reproduce_the_macro_sheets() {
    let t = load_real_in("n999", "lx03", "raw_lx03.txt");
    assert_eq!(t.nrows(), 109);
    // the macro's storage_bin filter drops the two NOT-IN-BIN rows (live comparison 2026-12-15)
    let t = n999::drop_text_bins(&t).unwrap();
    assert_eq!(t.nrows(), 107);
    assert_tables_equal(&load_fixture("n999", "expected_lx03.tsv"), &t);
    assert_tables_equal(
        &load_fixture("n999", "expected_pivot.tsv"),
        &n999::pivot(&t).unwrap(),
    );
}

#[test]
fn happy_path_writes_lx03_and_pivot() {
    let out = temp_out("happy");
    let mut fake = Fake {
        mode: Mode::Real,
        calls: vec![],
    };
    let s = run_n999(&mut fake, &day(), &sel(), &out).unwrap();
    assert_eq!(fake.calls, [("V".to_string(), "L".to_string())]);
    assert_eq!((s.lx03_rows, s.pivot_rows, s.empty), (107, 12, false));
    assert_tables_equal(
        &load_fixture("n999", "expected_lx03.tsv"),
        &read(&out, "lx03"),
    );
    assert_tables_equal(
        &load_fixture("n999", "expected_pivot.tsv"),
        &read(&out, "pivot"),
    );
    let _ = std::fs::remove_dir_all(&out.reports_dir);
}

#[test]
fn with_the_bin_filter_off_the_text_bins_stay() {
    let out = temp_out("nofilter");
    let mut fake = Fake {
        mode: Mode::Real,
        calls: vec![],
    };
    let sel = N999Selection {
        drop_text_bins: false,
        ..sel()
    };
    let s = run_n999(&mut fake, &day(), &sel, &out).unwrap();
    assert_eq!(s.lx03_rows, 109);
    assert_eq!(
        read(&out, "pivot").headers,
        ["plant", "921", "999", "total"]
    );
    let _ = std::fs::remove_dir_all(&out.reports_dir);
}

#[test]
fn no_data_means_no_error_bins_and_header_only_tables() {
    let out = temp_out("nodata");
    let mut fake = Fake {
        mode: Mode::NoData,
        calls: vec![],
    };
    let s = run_n999(&mut fake, &day(), &sel(), &out).unwrap();
    assert!(s.empty);
    assert_eq!(read(&out, "lx03").nrows(), 0);
    assert_eq!(read(&out, "pivot").headers, ["plant", "total"]);
    let _ = std::fs::remove_dir_all(&out.reports_dir);
}

#[test]
fn an_error_or_a_missing_column_writes_nothing() {
    for (tag, mode, needle) in [
        ("fail", Mode::Fail, "lx03"),
        ("col", Mode::MissingColumn, "storage_type"),
    ] {
        let out = temp_out(tag);
        let mut fake = Fake {
            mode,
            calls: vec![],
        };
        let e = run_n999(&mut fake, &day(), &sel(), &out).unwrap_err();
        assert!(format!("{e:#}").contains(needle), "{tag}: {e:#}");
        assert!(
            !out.reports_dir.join("scorecard").exists(),
            "{tag}: nothing written"
        );
        let _ = std::fs::remove_dir_all(&out.reports_dir);
    }
}
