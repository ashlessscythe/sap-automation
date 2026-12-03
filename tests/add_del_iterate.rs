//! `add_del` through the shared iterate / merge / completeness code: a `DayRunner` whose `run`
//! is the real `run_add_del` over a fake SAP step (the anonymised real exports, served for every
//! day), `complete` / `merge` are the real disk-backed ones.
mod common;

use anyhow::Result;
use calamine::{open_workbook, Data, Reader, Xlsx};
use chrono::NaiveDate;
use common::load_real_in;
use sap_automation::abc::add_del_runner::{run_add_del, AddDelSelection, AddDelSteps, Vt22Output};
use sap_automation::abc::iterate::{run_iteration_with, run_single_with, DayRunner, IterOpts};
use sap_automation::abc::merge::{merge_chain, MergeOutcome};
use sap_automation::abc::registry::{self, Completeness};
use sap_automation::abc::run::RunDate;
use sap_automation::abc::runner::{OutputSpec, StepOutput};
use std::path::Path;

fn d(day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 11, day).unwrap()
}

fn today() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 12, 3).unwrap()
}

fn two_days() -> RunDate {
    RunDate {
        date1: d(29),
        date2: Some(d(30)),
    }
}

/// Counts the VT11 calls (one per SAP run); every step serves the real exports.
#[derive(Default)]
struct Fake {
    calls: Vec<(NaiveDate, NaiveDate)>,
}

impl AddDelSteps for Fake {
    fn vt11(&mut self, date: &RunDate, _v: &str, _l: &str) -> Result<StepOutput> {
        self.calls.push(date.as_range());
        Ok(StepOutput::Table(load_real_in(
            "add_del",
            "vt11_add_del",
            "raw_vt11.txt",
        )))
    }
    fn vl06o_by_shipments(&mut self, _s: &[String], _v: &str, _l: &str) -> Result<StepOutput> {
        Ok(StepOutput::Table(load_real_in(
            "add_del",
            "vl06o",
            "raw_vl06o.txt",
        )))
    }
    fn zvt11_closed(
        &mut self,
        _d: &[String],
        _f: NaiveDate,
        _t: NaiveDate,
        _v: &str,
        _l: &str,
    ) -> Result<StepOutput> {
        Ok(StepOutput::Table(load_real_in(
            "add_del",
            "zvt11",
            "raw_zvt11.txt",
        )))
    }
    fn vt22_changes(&mut self, _s: &[String], _v: &str, _l: &str) -> Result<Vt22Output> {
        let p =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/add_del/real/raw_vt22.txt");
        Ok(Vt22Output::Raw(std::fs::read(p)?))
    }
    fn zmdetpc_summarised(&mut self, _d: &[String], _dt: &RunDate, _v: &str) -> Result<StepOutput> {
        Ok(StepOutput::Table(load_real_in(
            "add_del",
            "zmdetpc",
            "raw_zmdetpc.txt",
        )))
    }
}

struct Runner<'a> {
    dir: &'a Path,
    fake: Fake,
}

impl<'a> Runner<'a> {
    fn new(dir: &'a Path) -> Self {
        Runner {
            dir,
            fake: Fake::default(),
        }
    }
}

impl DayRunner for Runner<'_> {
    fn run(&mut self, report: &str, date: &RunDate, today: NaiveDate) -> Result<()> {
        assert_eq!(report, "add_del");
        let out = OutputSpec {
            reports_dir: self.dir.to_path_buf(),
            today,
        };
        run_add_del(&mut self.fake, date, &AddDelSelection::default(), &out).map(|_| ())
    }

    fn complete(&mut self, report: &str, date: &RunDate, today: NaiveDate) -> Completeness {
        let def = registry::find_report(report).unwrap();
        registry::output_complete(self.dir, def, today, date)
    }

    fn merge(
        &mut self,
        rname: &str,
        today: NaiveDate,
        range: &RunDate,
        days: &[NaiveDate],
    ) -> Result<Vec<(String, Result<MergeOutcome>)>> {
        merge_chain(self.dir, rname, today, range, days)
    }
}

fn sheet_rows(path: &Path, sheet: &str) -> Vec<Vec<String>> {
    let mut wb: Xlsx<_> = open_workbook(path).unwrap();
    wb.worksheet_range(sheet)
        .unwrap()
        .rows()
        .map(|r| {
            r.iter()
                .map(|c| match c {
                    Data::String(s) => s.clone(),
                    Data::Empty => String::new(),
                    Data::Float(f) if f.fract() == 0.0 => format!("{}", *f as i64),
                    other => other.to_string(),
                })
                .collect()
        })
        .collect()
}

fn tsv_rows(dir: &Path, day: u32, table: &str) -> usize {
    let def = registry::find_report("add_del").unwrap();
    let p = registry::output_path(dir, def, today(), &RunDate::single(d(day)), table);
    let text = std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    text.lines().filter(|l| !l.trim().is_empty()).count() - 1
}

#[test]
fn single_day_writes_the_five_tables_and_is_complete() {
    let tmp = tempfile::tempdir().unwrap();
    let mut r = Runner::new(tmp.path());
    let day = RunDate::single(d(30));
    let def = registry::find_report("add_del").unwrap();
    assert_eq!(
        registry::output_complete(tmp.path(), def, today(), &day),
        Completeness::None
    );
    run_single_with(&mut r, "add_del", &day, IterOpts::default(), today()).unwrap();
    assert_eq!(r.fake.calls, vec![(d(30), d(30))]);
    assert!(registry::output_complete(tmp.path(), def, today(), &day).is_complete());
    assert_eq!(tsv_rows(tmp.path(), 30, "zvt11"), 24);
}

#[test]
fn a_range_goes_to_sap_in_one_run_and_one_file_set() {
    let tmp = tempfile::tempdir().unwrap();
    let mut r = Runner::new(tmp.path());
    let def = registry::find_report("add_del").unwrap();
    run_single_with(&mut r, "add_del", &two_days(), IterOpts::default(), today()).unwrap();
    assert_eq!(r.fake.calls, vec![(d(29), d(30))], "one SAP run");
    assert!(registry::output_complete(tmp.path(), def, today(), &two_days()).is_complete());
}

#[test]
fn loop_merge_over_two_days_concatenates_every_table_and_adds_the_weekly_pivot() {
    let tmp = tempfile::tempdir().unwrap();
    let mut r = Runner::new(tmp.path());
    let opts = IterOpts {
        merge: true,
        ..IterOpts::default()
    };
    let s = run_iteration_with(&mut r, "add_del", &two_days(), opts, today()).unwrap();
    assert_eq!(r.fake.calls, vec![(d(29), d(29)), (d(30), d(30))]);
    assert_eq!(s.done.len(), 2);
    assert_eq!(s.merge_failures(), 0);

    let def = registry::find_report("add_del").unwrap();
    let path = registry::merged_path(tmp.path(), def, today(), &two_days());
    assert!(path.is_file());
    let wb: Xlsx<_> = open_workbook(&path).unwrap();
    assert_eq!(
        wb.sheet_names(),
        ["zvt11", "vl06o", "vt22", "vt11", "pivot", "weekly_pivot"]
    );
    drop(wb);
    for t in ["zvt11", "vl06o", "vt22", "vt11", "pivot"] {
        let rows = sheet_rows(&path, t);
        let per_day = tsv_rows(tmp.path(), 29, t);
        assert_eq!(per_day, tsv_rows(tmp.path(), 30, t));
        assert_eq!(rows.len() - 1, 2 * per_day, "{t}");
        assert_eq!(rows[0][0], "run_date", "{t}");
    }
    // the long pivot keeps its three columns after run_date (same headers on both days)
    let pivot = sheet_rows(&path, "pivot");
    assert_eq!(pivot[0], ["run_date", "date", "plant", "total"]);
    // weekly pivot: sum of total per run_date x plant, plants as columns, Total row/column
    let wp = sheet_rows(&path, "weekly_pivot");
    assert!(wp.len() >= 4, "{wp:?}");
    let total_row = wp.last().unwrap();
    assert_eq!(total_row[0], "Total");
    assert_eq!(
        total_row.last().unwrap(),
        "570",
        "2 days x 285 total: {wp:?}"
    );
}

#[test]
fn skip_existing_and_no_sap_use_the_five_table_completeness_rule() {
    let tmp = tempfile::tempdir().unwrap();
    let def = registry::find_report("add_del").unwrap();
    let mut r = Runner::new(tmp.path());
    run_iteration_with(&mut r, "add_del", &two_days(), IterOpts::default(), today()).unwrap();
    assert_eq!(r.fake.calls.len(), 2);

    let mut r = Runner::new(tmp.path());
    let opts = IterOpts {
        skip_existing: true,
        ..IterOpts::default()
    };
    let s = run_iteration_with(&mut r, "add_del", &two_days(), opts, today()).unwrap();
    assert!(r.fake.calls.is_empty());
    assert_eq!(s.existing.len(), 2);

    // a missing vt22 makes day 30 partial: only that day runs again
    let p = registry::output_path(tmp.path(), def, today(), &RunDate::single(d(30)), "vt22");
    std::fs::remove_file(&p).unwrap();
    assert_eq!(
        registry::output_complete(tmp.path(), def, today(), &RunDate::single(d(30))),
        Completeness::Missing(vec!["vt22".to_string()])
    );
    let mut r = Runner::new(tmp.path());
    run_iteration_with(&mut r, "add_del", &two_days(), opts, today()).unwrap();
    assert_eq!(r.fake.calls, vec![(d(30), d(30))]);

    // --no-sap verifies and merges only
    let mut r = Runner::new(tmp.path());
    let opts = IterOpts {
        merge: true,
        no_sap: true,
        ..IterOpts::default()
    };
    let s = run_iteration_with(&mut r, "add_del", &two_days(), opts, today()).unwrap();
    assert!(r.fake.calls.is_empty());
    assert_eq!(s.done.len(), 2);
    assert!(registry::merged_path(tmp.path(), def, today(), &two_days()).is_file());

    // --no-sap without any output is an error
    let other = tempfile::tempdir().unwrap();
    let mut r = Runner::new(other.path());
    assert!(run_iteration_with(&mut r, "add_del", &two_days(), opts, today()).is_err());
}
