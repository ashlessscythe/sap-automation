//! `run_inb_tsp` with a fake SAP step serving the real (anonymised, first 1500 rows) ZMDESNR
//! user-activity export.
mod common;

use anyhow::{anyhow, Result};
use chrono::NaiveDate;
use common::{assert_tables_equal, load_fixture, load_real_in};
use sap_automation::abc::inb_tsp::InbTspRules;
use sap_automation::abc::inb_tsp_runner::{run_inb_tsp, InbTspSelection, InbTspSteps};
use sap_automation::abc::run::RunDate;
use sap_automation::abc::runner::{NoDataError, OutputSpec, StepOutput};
use sap_automation::abc::table::Table;
use sap_automation::zmdesnr_activity::LayoutChoice;
use std::path::{Path, PathBuf};

enum Mode {
    Real,
    NoData,
    Fail,
    HeaderOnly,
    NoColumn,
}

struct Fake {
    mode: Mode,
    calls: Vec<(NaiveDate, NaiveDate, String, LayoutChoice)>,
}

impl Fake {
    fn new(mode: Mode) -> Self {
        Fake {
            mode,
            calls: Vec::new(),
        }
    }
}

impl InbTspSteps for Fake {
    fn user_activity_information(
        &mut self,
        date: &RunDate,
        variant: &str,
        layout: &LayoutChoice,
    ) -> Result<StepOutput> {
        let (a, b) = date.as_range();
        self.calls.push((a, b, variant.to_string(), layout.clone()));
        let real = || load_real_in("inb_tsp", "inb_tsp", "raw_zmdesnr.txt");
        match self.mode {
            Mode::Real => Ok(StepOutput::Table(real())),
            Mode::NoData => Ok(StepOutput::NoData("no data selected".into())),
            Mode::Fail => Err(anyhow!("export failed")),
            Mode::HeaderOnly => {
                let r = real();
                Ok(StepOutput::Table(Table::new("raw", r.headers, vec![])))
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
    let dir = std::env::temp_dir().join(format!("inb_tsp_runner_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    OutputSpec {
        reports_dir: dir,
        today: ymd(2026, 12, 2),
    }
}

/// Same stand-in site values as `inb_tsp_golden`.
fn selection() -> InbTspSelection {
    InbTspSelection {
        variant: "MY_VARIANT".into(),
        layout: LayoutChoice::OnTheFly(vec!["LM Serial".into(), "".into(), "Status".into()]),
        rules: InbTspRules {
            exclude_plants: vec!["PL90".into()],
            ignore_bins: ["XA-", "XB-", "RT", "FLOOR"].map(String::from).to_vec(),
            ..Default::default()
        },
    }
}

fn day() -> RunDate {
    RunDate::single(ymd(2026, 12, 1))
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
        .join("2026-12-02")
        .join("inb_tsp")
        .join(format!("12-01-2026_INB_TSP_{table}.tsv"))
}

fn read(p: &Path, name: &str) -> Table {
    let text = std::fs::read_to_string(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    Table::from_tsv(name, &text).unwrap()
}

#[test]
fn happy_path_counts_files_and_content() {
    let out = temp_out("happy");
    let mut fake = Fake::new(Mode::Real);
    let s = run_inb_tsp(&mut fake, &day(), &selection(), &out).unwrap();
    assert_eq!(s.raw_rows, 1500);
    assert_eq!(s.orig_rows, 1500);
    assert_eq!(s.filtered_rows, 241);
    assert_eq!(s.pivot_rows, 2);
    assert!(s.plants > 0);
    assert_eq!(s.outputs.len(), 3);
    assert_eq!(files_under(&out.reports_dir), 3);
    for t in ["orig", "filtered", "pivot"] {
        let p = out_file(&out, &t.to_ascii_uppercase());
        assert!(s.outputs.contains(&p), "{}", p.display());
        assert_tables_equal(
            &load_fixture("inb_tsp", &format!("expected_{t}.tsv")),
            &read(&p, t),
        );
    }
    // the step got the selection (incl. the blank layout title)
    assert_eq!(fake.calls.len(), 1);
    assert_eq!(fake.calls[0].2, "MY_VARIANT");
    assert_eq!(
        fake.calls[0].3,
        LayoutChoice::OnTheFly(vec!["LM Serial".into(), "".into(), "Status".into()])
    );
    assert_eq!(s.layout, "on the fly, 3 columns, not saved");
    let _ = std::fs::remove_dir_all(&out.reports_dir);
}

#[test]
fn a_saved_layout_reaches_the_step_by_name_and_gives_the_same_tables() {
    let out = temp_out("saved");
    let mut fake = Fake::new(Mode::Real);
    let mut sel = selection();
    sel.layout = LayoutChoice::Saved("U_ACT".into());
    let s = run_inb_tsp(&mut fake, &day(), &sel, &out).unwrap();
    assert_eq!(fake.calls[0].3, LayoutChoice::Saved("U_ACT".into()));
    assert_eq!(s.layout, "saved layout 'U_ACT'");
    // the stages do not depend on how the columns were chosen
    for t in ["orig", "filtered", "pivot"] {
        let p = out_file(&out, &t.to_ascii_uppercase());
        assert_tables_equal(
            &load_fixture("inb_tsp", &format!("expected_{t}.tsv")),
            &read(&p, t),
        );
    }
    let _ = std::fs::remove_dir_all(&out.reports_dir);
}

#[test]
fn single_day_and_range_reach_the_step_in_one_call() {
    let out = temp_out("dates");
    let mut fake = Fake::new(Mode::Real);
    run_inb_tsp(&mut fake, &day(), &selection(), &out).unwrap();
    assert_eq!(fake.calls[0].0, ymd(2026, 12, 1));
    assert_eq!(fake.calls[0].1, ymd(2026, 12, 1));

    let week = RunDate {
        date1: ymd(2026, 11, 22),
        date2: Some(ymd(2026, 11, 28)),
    };
    let mut fake = Fake::new(Mode::Real);
    let s = run_inb_tsp(&mut fake, &week, &selection(), &out).unwrap();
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
    let e = run_inb_tsp(&mut fake, &day(), &selection(), &out).unwrap_err();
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
    assert_stops("nocol", Mode::NoColumn, false);
}

#[test]
fn missing_column_error_names_it() {
    let out = temp_out("nocol_msg");
    let mut fake = Fake::new(Mode::NoColumn);
    let e = run_inb_tsp(&mut fake, &day(), &selection(), &out).unwrap_err();
    assert!(format!("{e:#}").contains("plant"), "{e:#}");
    let _ = std::fs::remove_dir_all(&out.reports_dir);
}

#[test]
fn nothing_left_after_filtering_is_a_valid_result() {
    let out = temp_out("filtered");
    let mut fake = Fake::new(Mode::Real);
    let mut sel = selection();
    sel.rules.storage_locations = vec![99];
    let s = run_inb_tsp(&mut fake, &day(), &sel, &out).unwrap();
    assert_eq!((s.orig_rows, s.filtered_rows, s.pivot_rows), (1500, 0, 0));
    assert_eq!(s.outputs.len(), 3);
    let t = read(&out_file(&out, "FILTERED"), "filtered");
    assert_eq!(t.nrows(), 0);
    assert!(!t.headers.is_empty());
    let _ = std::fs::remove_dir_all(&out.reports_dir);
}
