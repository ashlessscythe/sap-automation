//! `run_nc_tsp` with a fake SAP step serving the real (anonymised) ZMDESNR export.
mod common;

use anyhow::{anyhow, Result};
use chrono::NaiveDate;
use common::{assert_tables_equal, load_fixture, load_real_in};
use sap_automation::abc::nc_tsp::NcTspRules;
use sap_automation::abc::nc_tsp_runner::{run_nc_tsp, NcTspSelection, NcTspSteps};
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

impl NcTspSteps for Fake {
    fn user_activity_report(
        &mut self,
        date: &RunDate,
        variant: &str,
        layout_columns: &[String],
    ) -> Result<StepOutput> {
        let (a, b) = date.as_range();
        self.calls
            .push((a, b, variant.to_string(), layout_columns.to_vec()));
        let real = || load_real_in("nc_tsp", "nc_tsp", "raw_zmdesnr.txt");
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
                let c = r.col("plant").unwrap();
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
    let dir = std::env::temp_dir().join(format!("nc_tsp_runner_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    OutputSpec {
        reports_dir: dir,
        today: ymd(2026, 12, 1),
    }
}

fn macro_selection() -> NcTspSelection {
    let mut rules = NcTspRules::default();
    rules
        .excluded_containers
        .extend(["C9000001*", "C9000002*", "C9000003*", "C9000004*"].map(String::from));
    NcTspSelection {
        variant: "MY_VARIANT".into(),
        layout_columns: vec!["Serial #".into(), "Pallet".into()],
        rules,
    }
}

fn day() -> RunDate {
    RunDate::single(ymd(2026, 11, 30))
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
        .join("nc_tsp")
        .join(format!("11-30-2026_NC_TSP_{table}.tsv"))
}

fn read(p: &Path, name: &str) -> Table {
    let text = std::fs::read_to_string(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    Table::from_tsv(name, &text).unwrap()
}

#[test]
fn happy_path_counts_files_and_content() {
    let out = temp_out("happy");
    let mut fake = Fake::new(Mode::Real);
    let s = run_nc_tsp(&mut fake, &day(), &macro_selection(), &out).unwrap();
    assert_eq!(s.raw_rows, 12057);
    assert_eq!(s.orig_rows, 8907);
    assert_eq!(s.tsp_rows, 138);
    assert_eq!(s.main_rows, 111);
    assert!(s.plants > 0 && s.pivot_rows >= s.plants);
    assert_eq!(s.outputs.len(), 4);
    assert_eq!(files_under(&out.reports_dir), 4);
    for t in ["orig", "tsp", "main", "pivot"] {
        let p = out_file(&out, &t.to_ascii_uppercase());
        assert!(s.outputs.contains(&p), "{}", p.display());
        assert_tables_equal(
            &load_fixture("nc_tsp", &format!("expected_{t}.tsv")),
            &read(&p, t),
        );
    }
    // the step got the selection
    assert_eq!(fake.calls.len(), 1);
    assert_eq!(fake.calls[0].2, "MY_VARIANT");
    assert_eq!(fake.calls[0].3, ["Serial #", "Pallet"]);
    let _ = std::fs::remove_dir_all(&out.reports_dir);
}

#[test]
fn single_day_and_range_reach_the_step_in_one_call() {
    let out = temp_out("dates");
    let mut fake = Fake::new(Mode::Real);
    run_nc_tsp(&mut fake, &day(), &macro_selection(), &out).unwrap();
    assert_eq!(fake.calls[0].0, ymd(2026, 11, 30));
    assert_eq!(fake.calls[0].1, ymd(2026, 11, 30));

    let week = RunDate {
        date1: ymd(2026, 11, 22),
        date2: Some(ymd(2026, 11, 28)),
    };
    let mut fake = Fake::new(Mode::Real);
    let s = run_nc_tsp(&mut fake, &week, &macro_selection(), &out).unwrap();
    assert_eq!(fake.calls.len(), 1, "one SAP run for the whole range");
    assert_eq!(fake.calls[0].0, ymd(2026, 11, 22));
    assert_eq!(fake.calls[0].1, ymd(2026, 11, 28));
    assert!(s.outputs[0]
        .file_name()
        .unwrap()
        .to_string_lossy()
        .starts_with("WK_"));
    let _ = std::fs::remove_dir_all(&out.reports_dir);
}

fn assert_stops(tag: &str, mode: Mode, no_data: bool) {
    let out = temp_out(tag);
    let mut fake = Fake::new(mode);
    let e = run_nc_tsp(&mut fake, &day(), &macro_selection(), &out).unwrap_err();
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
fn nothing_left_after_filtering_is_a_valid_result() {
    let out = temp_out("filtered");
    let mut fake = Fake::new(Mode::Real);
    let mut sel = macro_selection();
    sel.rules.warehouse = "NOPE".into();
    let s = run_nc_tsp(&mut fake, &day(), &sel, &out).unwrap();
    assert_eq!(
        (s.orig_rows, s.tsp_rows, s.main_rows, s.pivot_rows),
        (0, 0, 0, 0)
    );
    assert_eq!(s.outputs.len(), 4);
    let t = read(&out_file(&out, "MAIN"), "main");
    assert_eq!(t.nrows(), 0);
    assert!(!t.headers.is_empty());
    let _ = std::fs::remove_dir_all(&out.reports_dir);
}
