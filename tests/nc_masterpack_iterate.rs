//! `nc_masterpack` through the shared iterate / merge / completeness code: a `DayRunner` whose
//! `run` is the real `run_nc_masterpack` over a fake SAP step (the anonymised real exports,
//! served per variant for every day), `complete` / `merge` are the real disk-backed ones.
mod common;

use anyhow::{anyhow, Result};
use calamine::{open_workbook, Data, Reader, Xlsx};
use chrono::NaiveDate;
use common::load_real_in;
use sap_automation::abc::iterate::{run_iteration_with, run_single_with, DayRunner, IterOpts};
use sap_automation::abc::merge::{merge_chain, MergeOutcome};
use sap_automation::abc::nc_masterpack::NcMasterpackRules;
use sap_automation::abc::nc_masterpack_runner::{
    run_nc_masterpack, NcMasterpackSelection, NcMasterpackSteps,
};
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

fn selection() -> NcMasterpackSelection {
    NcMasterpackSelection {
        tsp_variant: "V_TSP".into(),
        ash_variant: "V_ASH".into(),
        pal_variant: "V_PAL".into(),
        layout_columns: vec!["Serial #".into()],
        rules: NcMasterpackRules {
            excluded_plants: vec!["P9".into()],
            ..NcMasterpackRules::default()
        },
    }
}

/// Records every SAP call; each serves the real export of its variant.
#[derive(Default)]
struct Fake {
    calls: Vec<(NaiveDate, NaiveDate, String)>,
}

impl NcMasterpackSteps for Fake {
    fn masterpack_report(
        &mut self,
        date: &RunDate,
        variant: &str,
        _layout_columns: &[String],
    ) -> Result<StepOutput> {
        let (a, b) = date.as_range();
        self.calls.push((a, b, variant.to_string()));
        let file = match variant {
            "V_TSP" => "raw_tsp.txt",
            "V_ASH" => "raw_ash.txt",
            "V_PAL" => "raw_pal.txt",
            other => return Err(anyhow!("unexpected variant {other}")),
        };
        Ok(StepOutput::Table(load_real_in(
            "nc_masterpack",
            "nc_masterpack",
            file,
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
        assert_eq!(report, "nc_masterpack");
        let out = OutputSpec {
            reports_dir: self.dir.to_path_buf(),
            today,
        };
        run_nc_masterpack(&mut self.fake, date, &selection(), &out).map(|_| ())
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
    let def = registry::find_report("nc_masterpack").unwrap();
    let p = registry::output_path(dir, def, today(), &RunDate::single(d(day)), table);
    let text = std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    text.lines().filter(|l| !l.trim().is_empty()).count() - 1
}

#[test]
fn single_day_writes_the_three_tables_and_is_complete() {
    let tmp = tempfile::tempdir().unwrap();
    let mut r = Runner::new(tmp.path());
    let day = RunDate::single(d(30));
    let def = registry::find_report("nc_masterpack").unwrap();
    assert_eq!(
        registry::output_complete(tmp.path(), def, today(), &day),
        Completeness::None
    );
    run_single_with(&mut r, "nc_masterpack", &day, IterOpts::default(), today()).unwrap();
    // one SAP run per variant, in the order tsp, ash, pal
    let variants: Vec<&str> = r.fake.calls.iter().map(|c| c.2.as_str()).collect();
    assert_eq!(variants, ["V_TSP", "V_ASH", "V_PAL"]);
    assert!(registry::output_complete(tmp.path(), def, today(), &day).is_complete());
    for t in ["tsp", "pal", "ash"] {
        assert!(tsv_rows(tmp.path(), 30, t) >= 30, "{t}");
    }
    assert!(tsv_rows(tmp.path(), 30, "pivot") >= 1);
}

#[test]
fn a_range_is_one_call_per_variant_and_one_file_set() {
    let tmp = tempfile::tempdir().unwrap();
    let mut r = Runner::new(tmp.path());
    let def = registry::find_report("nc_masterpack").unwrap();
    run_single_with(
        &mut r,
        "nc_masterpack",
        &two_days(),
        IterOpts::default(),
        today(),
    )
    .unwrap();
    assert_eq!(
        r.fake.calls,
        vec![
            (d(29), d(30), "V_TSP".to_string()),
            (d(29), d(30), "V_ASH".to_string()),
            (d(29), d(30), "V_PAL".to_string()),
        ],
        "one SAP run per variant"
    );
    assert!(registry::output_complete(tmp.path(), def, today(), &two_days()).is_complete());
}

#[test]
fn loop_merge_over_two_days_gives_the_three_sheets_and_no_weekly_pivot() {
    let tmp = tempfile::tempdir().unwrap();
    let mut r = Runner::new(tmp.path());
    let opts = IterOpts {
        merge: true,
        ..IterOpts::default()
    };
    let s = run_iteration_with(&mut r, "nc_masterpack", &two_days(), opts, today()).unwrap();
    // loop mode: three variant runs per day
    assert_eq!(r.fake.calls.len(), 6);
    assert_eq!(r.fake.calls[0], (d(29), d(29), "V_TSP".to_string()));
    assert_eq!(r.fake.calls[3], (d(30), d(30), "V_TSP".to_string()));
    assert_eq!(s.done.len(), 2);
    assert_eq!(s.merge_failures(), 0);

    let def = registry::find_report("nc_masterpack").unwrap();
    let path = registry::merged_path(tmp.path(), def, today(), &two_days());
    assert!(path.is_file());
    let wb: Xlsx<_> = open_workbook(&path).unwrap();
    assert_eq!(
        wb.sheet_names(),
        ["tsp", "pal", "ash", "pivot"],
        "no weekly_pivot"
    );
    drop(wb);
    for t in ["tsp", "pal", "ash", "pivot"] {
        let rows = sheet_rows(&path, t);
        let per_day = tsv_rows(tmp.path(), 29, t);
        assert_eq!(per_day, tsv_rows(tmp.path(), 30, t));
        assert_eq!(rows.len() - 1, 2 * per_day, "{t}");
        assert_eq!(rows[0][0], "run_date", "{t}");
        if t != "pivot" {
            assert!(rows[0].contains(&"serial_".to_string()), "{t}");
        }
    }
    // the pivot counts the ash rows whose stat_2 is PAL (per day) and nothing else
    let pivot = sheet_rows(&path, "pivot");
    assert_eq!(pivot[0], ["run_date", "created_on", "plant", "count"]);
    let ash = sheet_rows(&path, "ash");
    let s2 = ash[0].iter().position(|h| h == "stat_2").unwrap();
    let pal_rows = ash[1..].iter().filter(|r| r[s2] == "PAL").count();
    let counted: usize = pivot[1..]
        .iter()
        .map(|r| r[3].parse::<usize>().unwrap())
        .sum();
    assert!(
        pal_rows > 0 && pal_rows < ash.len() - 1,
        "fixture mixes PAL and non-PAL"
    );
    assert_eq!(counted, pal_rows);
    // the ash sheet keeps the lookup columns between the others
    let ash = sheet_rows(&path, "ash");
    let pos = |n: &str| ash[0].iter().position(|h| h == n).unwrap();
    assert_eq!(pos("stat_1") + 1, pos("status"));
    assert_eq!(pos("status") + 1, pos("stat_2"));
}

#[test]
fn skip_existing_and_no_sap_use_the_three_table_completeness_rule() {
    let tmp = tempfile::tempdir().unwrap();
    let def = registry::find_report("nc_masterpack").unwrap();
    let mut r = Runner::new(tmp.path());
    run_iteration_with(
        &mut r,
        "nc_masterpack",
        &two_days(),
        IterOpts::default(),
        today(),
    )
    .unwrap();
    assert_eq!(r.fake.calls.len(), 6);

    // all complete: nothing runs again
    let mut r = Runner::new(tmp.path());
    let opts = IterOpts {
        skip_existing: true,
        ..IterOpts::default()
    };
    let s = run_iteration_with(&mut r, "nc_masterpack", &two_days(), opts, today()).unwrap();
    assert!(r.fake.calls.is_empty());
    assert_eq!(s.existing.len(), 2);

    // a missing `ash` table makes day 30 partial: only that day runs again (all three variants)
    let p = registry::output_path(tmp.path(), def, today(), &RunDate::single(d(30)), "ash");
    std::fs::remove_file(&p).unwrap();
    assert_eq!(
        registry::output_complete(tmp.path(), def, today(), &RunDate::single(d(30))),
        Completeness::Missing(vec!["ash".to_string()])
    );
    let mut r = Runner::new(tmp.path());
    run_iteration_with(&mut r, "nc_masterpack", &two_days(), opts, today()).unwrap();
    assert_eq!(r.fake.calls.len(), 3);
    assert!(r.fake.calls.iter().all(|c| (c.0, c.1) == (d(30), d(30))));

    // --no-sap: verifies and merges only
    let mut r = Runner::new(tmp.path());
    let opts = IterOpts {
        merge: true,
        no_sap: true,
        ..IterOpts::default()
    };
    let s = run_iteration_with(&mut r, "nc_masterpack", &two_days(), opts, today()).unwrap();
    assert!(r.fake.calls.is_empty());
    assert_eq!(s.done.len(), 2);
    assert!(registry::merged_path(tmp.path(), def, today(), &two_days()).is_file());

    // --no-sap with a gap is an error, nothing merged
    std::fs::remove_file(&p).unwrap();
    let other = tempfile::tempdir().unwrap();
    let mut r = Runner::new(other.path());
    assert!(run_iteration_with(&mut r, "nc_masterpack", &two_days(), opts, today()).is_err());
}
