//! `redtag` through the shared iterate / merge / completeness code: a `DayRunner` whose `run` is
//! the real `run_redtag` over a fake SAP step (the anonymised real export, served for every day),
//! `complete` / `merge` / `write_workbook` are the real disk-backed ones.
mod common;

use anyhow::Result;
use calamine::{open_workbook, Reader, Xlsx};
use chrono::NaiveDate;
use common::load_real_in;
use sap_automation::abc::iterate::{run_iteration_with, DayRunner, IterOpts, WorkbookOutcome};
use sap_automation::abc::merge::{merge_chain, write_run_workbook, MergeOutcome};
use sap_automation::abc::redtag::RedtagRules;
use sap_automation::abc::redtag_runner::{run_redtag, RedtagSelection, RedtagSteps};
use sap_automation::abc::registry::{self, Completeness};
use sap_automation::abc::run::RunDate;
use sap_automation::abc::runner::{OutputSpec, StepOutput};
use std::path::Path;

fn d(day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 11, day).unwrap()
}

fn today() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 12, 1).unwrap()
}

fn two_days() -> RunDate {
    RunDate {
        date1: d(29),
        date2: Some(d(30)),
    }
}

/// Counts the SAP calls; every call serves the real export.
#[derive(Default)]
struct Fake {
    calls: usize,
}

impl RedtagSteps for Fake {
    fn redtag_report(
        &mut self,
        _date: &RunDate,
        _variant: &str,
        _layout_columns: &[String],
    ) -> Result<StepOutput> {
        self.calls += 1;
        Ok(StepOutput::Table(load_real_in(
            "redtag",
            "redtag",
            "raw_zmdesnr.txt",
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
        assert_eq!(report, "redtag");
        let out = OutputSpec {
            reports_dir: self.dir.to_path_buf(),
            today,
        };
        let sel = RedtagSelection {
            rules: RedtagRules {
                created_by: vec!["USER01".into()],
                ..RedtagRules::default()
            },
            ..RedtagSelection::default()
        };
        run_redtag(&mut self.fake, date, &sel, &out).map(|_| ())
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

    fn write_workbook(
        &mut self,
        report: &str,
        date: &RunDate,
        today: NaiveDate,
    ) -> Result<Option<WorkbookOutcome>> {
        let def = registry::find_report(report).unwrap();
        write_run_workbook(self.dir, def, today, date).map(Some)
    }
}

#[test]
fn loop_merge_then_no_sap_xlsx() {
    let tmp = tempfile::tempdir().unwrap();
    let def = registry::find_report("redtag").unwrap();
    let mut r = Runner::new(tmp.path());
    let opts = IterOpts {
        merge: true,
        ..IterOpts::default()
    };
    let s = run_iteration_with(&mut r, "redtag", &two_days(), opts, today()).unwrap();
    assert_eq!(r.fake.calls, 2);
    assert_eq!((s.done.len(), s.merge_failures()), (2, 0));

    let path = registry::merged_path(tmp.path(), def, today(), &two_days());
    let mut wb: Xlsx<_> = open_workbook(&path).unwrap();
    assert_eq!(wb.sheet_names(), ["zmdesnr", "pivot", "weekly_pivot"]);
    // header + 2 days x 19 rows; header + 2 days + Total
    assert_eq!(wb.worksheet_range("zmdesnr").unwrap().height(), 39);
    assert_eq!(wb.worksheet_range("weekly_pivot").unwrap().height(), 4);

    let mut r = Runner::new(tmp.path());
    let opts = IterOpts {
        no_sap: true,
        xlsx: true,
        ..IterOpts::default()
    };
    let s = run_iteration_with(&mut r, "redtag", &two_days(), opts, today()).unwrap();
    assert_eq!(r.fake.calls, 0);
    assert_eq!(s.workbooks.len(), 2);
}
