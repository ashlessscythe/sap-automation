//! `run_redtag` with a fake SAP step serving the real (anonymised) ZMDESNR export.
mod common;

use anyhow::{anyhow, Result};
use chrono::NaiveDate;
use common::{assert_tables_equal, load_fixture, load_real_in};
use sap_automation::abc::redtag::RedtagRules;
use sap_automation::abc::redtag_runner::{run_redtag, RedtagSelection, RedtagSteps};
use sap_automation::abc::run::RunDate;
use sap_automation::abc::runner::{NoDataError, OutputSpec, StepOutput};
use sap_automation::abc::table::Table;
use std::path::{Path, PathBuf};

enum Mode {
    Real,
    NoData,
    Fail,
    HeaderOnly,
    TotalsOnly,
    NoColumn,
}

struct Fake {
    mode: Mode,
    calls: Vec<(NaiveDate, NaiveDate, String, Vec<String>)>,
}

impl Fake {
    fn new(mode: Mode) -> Self {
        Fake {
            mode,
            calls: Vec::new(),
        }
    }
}

impl RedtagSteps for Fake {
    fn redtag_report(
        &mut self,
        date: &RunDate,
        variant: &str,
        layout_columns: &[String],
    ) -> Result<StepOutput> {
        let (a, b) = date.as_range();
        self.calls
            .push((a, b, variant.to_string(), layout_columns.to_vec()));
        let real = || load_real_in("redtag", "redtag", "raw_zmdesnr.txt");
        match self.mode {
            Mode::Real => Ok(StepOutput::Table(real())),
            Mode::NoData => Ok(StepOutput::NoData("no data selected".into())),
            Mode::Fail => Err(anyhow!("export failed")),
            Mode::HeaderOnly => {
                let r = real();
                Ok(StepOutput::Table(Table::new("raw", r.headers, vec![])))
            }
            Mode::TotalsOnly => {
                let mut r = real();
                r.rows.truncate(1);
                Ok(StepOutput::Table(r))
            }
            Mode::NoColumn => {
                let mut r = real();
                let c = r.col("palletized").unwrap();
                r.headers.remove(c);
                for row in &mut r.rows {
                    row.remove(c);
                }
                Ok(StepOutput::Table(r))
            }
        }
    }
}

fn ymd(y: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, d).unwrap()
}

fn temp_out(tag: &str) -> OutputSpec {
    let dir = std::env::temp_dir().join(format!("redtag_runner_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    OutputSpec {
        reports_dir: dir,
        today: ymd(2026, 12, 1),
    }
}

fn selection() -> RedtagSelection {
    RedtagSelection {
        variant: "MY_VARIANT".into(),
        layout_columns: vec!["Serial #".into(), "Pallet".into()],
        rules: RedtagRules {
            created_by: vec!["USER01".into()],
            ..RedtagRules::default()
        },
    }
}

fn day() -> RunDate {
    RunDate::single(ymd(2026, 11, 20))
}

fn files_under(dir: &Path) -> usize {
    fn walk(d: &Path, n: &mut usize) {
        if let Ok(rd) = std::fs::read_dir(d) {
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() {
                    walk(&p, n);
                } else {
                    *n += 1;
                }
            }
        }
    }
    let mut n = 0;
    walk(dir, &mut n);
    n
}

fn out_file(out: &OutputSpec, table: &str) -> PathBuf {
    out.reports_dir
        .join("ABC")
        .join("2026-12-01")
        .join("redtag")
        .join(format!("11-20-2026_REDTAG_{table}.tsv"))
}

fn read(p: &Path, name: &str) -> Table {
    let text = std::fs::read_to_string(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    Table::from_tsv(name, &text).unwrap()
}

#[test]
fn happy_path_counts_files_and_content() {
    let out = temp_out("happy");
    let mut fake = Fake::new(Mode::Real);
    let s = run_redtag(&mut fake, &day(), &selection(), &out).unwrap();
    assert_eq!(
        (s.raw_rows, s.zmdesnr_rows, s.pivot_rows, s.plants),
        (463, 19, 2, 2)
    );
    assert_eq!(s.outputs.len(), 2);
    assert_eq!(files_under(&out.reports_dir), 2);
    for t in ["zmdesnr", "pivot"] {
        let p = out_file(&out, &t.to_ascii_uppercase());
        assert!(s.outputs.contains(&p), "{}", p.display());
        assert_tables_equal(
            &load_fixture("redtag", &format!("expected_{t}.tsv")),
            &read(&p, t),
        );
    }
    assert_eq!(fake.calls.len(), 1);
    assert_eq!(fake.calls[0].2, "MY_VARIANT");
    assert_eq!(fake.calls[0].3, ["Serial #", "Pallet"]);
    let _ = std::fs::remove_dir_all(&out.reports_dir);
}

#[test]
fn a_week_reaches_the_step_in_one_call() {
    let out = temp_out("week");
    let week = RunDate {
        date1: ymd(2026, 11, 29),
        date2: Some(ymd(2026, 12, 5)),
    };
    let mut fake = Fake::new(Mode::Real);
    let s = run_redtag(&mut fake, &week, &selection(), &out).unwrap();
    assert_eq!(fake.calls.len(), 1, "one SAP run for the whole range");
    assert_eq!(
        (fake.calls[0].0, fake.calls[0].1),
        (ymd(2026, 11, 29), ymd(2026, 12, 5))
    );
    assert!(s.outputs[0]
        .file_name()
        .unwrap()
        .to_string_lossy()
        .starts_with("WK_49_REDTAG"));
    let _ = std::fs::remove_dir_all(&out.reports_dir);
}

fn assert_stops(tag: &str, mode: Mode, no_data: bool) {
    let out = temp_out(tag);
    let mut fake = Fake::new(mode);
    let e = run_redtag(&mut fake, &day(), &selection(), &out).unwrap_err();
    let is_nd = e.downcast_ref::<NoDataError>().is_some();
    assert_eq!(is_nd, no_data, "{tag}: {e:#}");
    assert_eq!(files_under(&out.reports_dir), 0, "{tag}: nothing written");
    let _ = std::fs::remove_dir_all(&out.reports_dir);
}

#[test]
fn no_data_error_and_empty_exports_write_nothing() {
    assert_stops("nodata", Mode::NoData, true);
    assert_stops("fail", Mode::Fail, false);
    assert_stops("header", Mode::HeaderOnly, true);
    assert_stops("totals", Mode::TotalsOnly, true);
    assert_stops("nocol", Mode::NoColumn, false);
}

#[test]
fn an_empty_user_list_never_reaches_sap() {
    let out = temp_out("nousers");
    let mut fake = Fake::new(Mode::Real);
    let mut sel = selection();
    sel.rules.created_by.clear();
    assert!(run_redtag(&mut fake, &day(), &sel, &out).is_err());
    assert!(fake.calls.is_empty());
    assert_eq!(files_under(&out.reports_dir), 0);
}

#[test]
fn nothing_left_after_filtering_is_a_valid_result() {
    let out = temp_out("filtered");
    let mut fake = Fake::new(Mode::Real);
    let mut sel = selection();
    sel.rules.status = "NOPE".into();
    let s = run_redtag(&mut fake, &day(), &sel, &out).unwrap();
    assert_eq!((s.zmdesnr_rows, s.pivot_rows), (0, 0));
    assert_eq!(s.outputs.len(), 2);
    let t = read(&out_file(&out, "ZMDESNR"), "zmdesnr");
    assert_eq!(t.nrows(), 0);
    assert!(!t.headers.is_empty());
    let _ = std::fs::remove_dir_all(&out.reports_dir);
}
