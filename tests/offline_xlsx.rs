//! `--no-sap --output-format=xlsx`: the plain per-run workbooks are rebuilt from the TSV files
//! only. Tables are small synthetic TSVs (one distinct row count per table) written through the
//! registry paths, for three different reports (xdock, nc_tsp and the relabel chain).
use calamine::{open_workbook, Reader, Xlsx};
use chrono::NaiveDate;
use sap_automation::abc::iterate::{
    run_iteration_with, run_rname_routed, run_single_with, DayRunner, IterOpts, SingleOutcome,
    WorkbookOutcome,
};
use sap_automation::abc::merge::{merge_chain, write_run_workbook, MergeOutcome};
use sap_automation::abc::registry::{self, output_path, workbook_path, Completeness};
use sap_automation::abc::run::RunDate;
use std::path::{Path, PathBuf};

fn d(day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 11, day).unwrap()
}

fn today() -> NaiveDate {
    d(12)
}

fn range() -> RunDate {
    RunDate {
        date1: d(1),
        date2: Some(d(3)),
    }
}

/// Disk-backed offline runner like the real one (`run` must never be called).
struct Disk<'a> {
    dir: &'a Path,
}

impl DayRunner for Disk<'_> {
    fn run(&mut self, report: &str, _d: &RunDate, _t: NaiveDate) -> anyhow::Result<()> {
        panic!("SAP step '{report}' must not run offline");
    }

    fn complete(&mut self, report: &str, date: &RunDate, today: NaiveDate) -> Completeness {
        registry::output_complete(
            self.dir,
            registry::find_report(report).unwrap(),
            today,
            date,
        )
    }

    fn merge(
        &mut self,
        rname: &str,
        today: NaiveDate,
        range: &RunDate,
        days: &[NaiveDate],
    ) -> anyhow::Result<Vec<(String, anyhow::Result<MergeOutcome>)>> {
        merge_chain(self.dir, rname, today, range, days)
    }

    fn write_workbook(
        &mut self,
        report: &str,
        date: &RunDate,
        today: NaiveDate,
    ) -> anyhow::Result<Option<WorkbookOutcome>> {
        let def = registry::find_report(report).unwrap();
        write_run_workbook(self.dir, def, today, date).map(Some)
    }
}

/// Number of data rows of table `i` of a report: distinct per table so sheets can be told apart.
fn rows_of(i: usize) -> usize {
    i + 1
}

/// Write every table of `rname` for `date` (header-only is valid, so table 0 of nc_tsp style
/// reports may be empty: here every table has at least one row except the LAST, header-only).
fn put(dir: &Path, rname: &str, date: &RunDate) {
    let def = registry::find_report(rname).unwrap();
    let names = registry::tables(rname);
    for (i, t) in names.iter().enumerate() {
        let mut text = String::from("plant\tqty\tnote\n");
        if i + 1 != names.len() {
            for r in 0..rows_of(i) {
                text.push_str(&format!("P{r}\t{}\t{t}\n", r + 7));
            }
        }
        let p = output_path(dir, def, today(), date, t);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }
}

fn opts(xlsx: bool, merge: bool) -> IterOpts {
    IterOpts {
        no_sap: true,
        xlsx,
        merge,
        ..IterOpts::default()
    }
}

/// Sheet names and data-row counts of a workbook.
fn sheets(path: &Path) -> Vec<(String, usize)> {
    let mut wb: Xlsx<_> = open_workbook(path).unwrap();
    wb.sheet_names()
        .into_iter()
        .map(|n| {
            let rows = wb.worksheet_range(&n).unwrap().rows().count();
            (n, rows.saturating_sub(1))
        })
        .collect()
}

fn expect_sheets(rname: &str) -> Vec<(String, usize)> {
    let names = registry::tables(rname);
    names
        .iter()
        .enumerate()
        .map(|(i, t)| {
            let n = if i + 1 == names.len() { 0 } else { rows_of(i) };
            (t.to_string(), n)
        })
        .collect()
}

fn wb(dir: &Path, rname: &str, date: &RunDate) -> PathBuf {
    workbook_path(dir, registry::find_report(rname).unwrap(), today(), date)
}

#[test]
fn every_report_name_is_known() {
    // the feature is generic over the registry: all of them have tables and a workbook path
    for n in registry::report_names() {
        assert!(!registry::tables(n).is_empty(), "{n}");
    }
}

#[test]
fn single_date_writes_one_workbook_for_two_reports() {
    let tmp = tempfile::tempdir().unwrap();
    for rname in ["xdock", "nc_tsp"] {
        let date = RunDate::single(d(5));
        put(tmp.path(), rname, &date);
        let mut r = Disk { dir: tmp.path() };
        let out = run_single_with(&mut r, rname, &date, opts(true, false), today()).unwrap();
        assert_eq!(out, SingleOutcome::Ready);
        let p = wb(tmp.path(), rname, &date);
        assert!(p.is_file(), "{}", p.display());
        assert_eq!(sheets(&p), expect_sheets(rname), "{rname}");
    }
}

#[test]
fn without_xlsx_nothing_is_written() {
    let tmp = tempfile::tempdir().unwrap();
    let date = RunDate::single(d(5));
    put(tmp.path(), "xdock", &date);
    let mut r = Disk { dir: tmp.path() };
    run_single_with(&mut r, "xdock", &date, opts(false, false), today()).unwrap();
    assert!(!wb(tmp.path(), "xdock", &date).exists());
}

#[test]
fn range_without_loop_writes_one_workbook_named_by_the_range_label() {
    let tmp = tempfile::tempdir().unwrap();
    put(tmp.path(), "xdock", &range());
    let mut r = Disk { dir: tmp.path() };
    run_single_with(&mut r, "xdock", &range(), opts(true, false), today()).unwrap();
    let p = wb(tmp.path(), "xdock", &range());
    assert!(
        p.file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with(&registry::date_label(&range())),
        "{}",
        p.display()
    );
    assert_eq!(sheets(&p), expect_sheets("xdock"));
    // exactly one workbook in the folder, no per-day ones
    let n = std::fs::read_dir(p.parent().unwrap())
        .unwrap()
        .filter(|e| {
            e.as_ref()
                .unwrap()
                .path()
                .extension()
                .is_some_and(|x| x == "xlsx")
        })
        .count();
    assert_eq!(n, 1);
}

#[test]
fn missing_table_is_a_gap_error_and_writes_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let date = RunDate::single(d(5));
    put(tmp.path(), "xdock", &date);
    let def = registry::find_report("xdock").unwrap();
    let gone = registry::tables("xdock")[0];
    std::fs::remove_file(output_path(tmp.path(), def, today(), &date, gone)).unwrap();
    let mut r = Disk { dir: tmp.path() };
    let e = run_single_with(&mut r, "xdock", &date, opts(true, false), today())
        .unwrap_err()
        .to_string();
    assert!(e.contains("--no-sap") && e.contains(gone), "{e}");
    assert!(!wb(tmp.path(), "xdock", &date).exists());
}

#[test]
fn loop_writes_one_workbook_per_day_and_merge_still_runs() {
    let tmp = tempfile::tempdir().unwrap();
    for day in range().days() {
        put(tmp.path(), "nc_tsp", &RunDate::single(day));
    }
    let mut r = Disk { dir: tmp.path() };
    let s = run_iteration_with(&mut r, "nc_tsp", &range(), opts(true, true), today()).unwrap();
    assert_eq!(s.workbooks.len(), 3);
    for day in range().days() {
        let p = wb(tmp.path(), "nc_tsp", &RunDate::single(day));
        assert!(s.workbooks.contains(&p));
        assert_eq!(sheets(&p), expect_sheets("nc_tsp"));
    }
    let merged = s.merged.expect("merged");
    assert_eq!(merged.len(), 1);
    assert!(merged[0].1.as_ref().unwrap().path.is_file());
}

#[test]
fn loop_gap_writes_no_workbook_at_all() {
    let tmp = tempfile::tempdir().unwrap();
    let days = range().days();
    for day in &days[..2] {
        put(tmp.path(), "xdock", &RunDate::single(*day));
    }
    let mut r = Disk { dir: tmp.path() };
    let e = run_iteration_with(&mut r, "xdock", &range(), opts(true, false), today())
        .unwrap_err()
        .to_string();
    assert!(e.contains("--no-sap") && e.contains("2026-11-03"), "{e}");
    for day in days {
        assert!(!wb(tmp.path(), "xdock", &RunDate::single(day)).exists());
    }
}

#[test]
fn chain_report_in_a_loop_writes_a_workbook_per_chain_member() {
    let tmp = tempfile::tempdir().unwrap();
    let day = RunDate::single(d(5));
    let two = RunDate {
        date1: d(5),
        date2: Some(d(6)),
    };
    for rn in ["k2xx", "relabel"] {
        put(tmp.path(), rn, &day);
        put(tmp.path(), rn, &RunDate::single(d(6)));
    }
    let mut r = Disk { dir: tmp.path() };
    let s = run_iteration_with(&mut r, "relabel", &two, opts(true, false), today()).unwrap();
    assert_eq!(s.workbooks.len(), 4);
    for rn in ["k2xx", "relabel"] {
        assert_eq!(sheets(&wb(tmp.path(), rn, &day)), expect_sheets(rn));
    }
    // a missing prerequisite blocks the dependent report's workbooks too
    let tmp2 = tempfile::tempdir().unwrap();
    put(tmp2.path(), "relabel", &day);
    let mut r2 = Disk { dir: tmp2.path() };
    let e = run_single_with(
        &mut r2,
        "relabel",
        &day,
        IterOpts {
            with_prereqs: true,
            ..opts(true, false)
        },
        today(),
    )
    .unwrap_err()
    .to_string();
    assert!(e.contains("k2xx"), "{e}");
    assert!(!wb(tmp2.path(), "relabel", &day).exists());
    // without --with-prereqs a single run only covers the report itself
    let mut r3 = Disk { dir: tmp2.path() };
    run_single_with(&mut r3, "relabel", &day, opts(true, false), today()).unwrap();
    assert!(wb(tmp2.path(), "relabel", &day).is_file());
    assert!(!wb(tmp2.path(), "k2xx", &day).exists());
}

#[test]
fn existing_workbook_is_replaced_and_output_date_folder_is_honoured() {
    let tmp = tempfile::tempdir().unwrap();
    let date = RunDate::single(d(5));
    put(tmp.path(), "xdock", &date);
    let p = wb(tmp.path(), "xdock", &date);
    std::fs::write(&p, b"stale").unwrap();
    let mut r = Disk { dir: tmp.path() };
    run_single_with(&mut r, "xdock", &date, opts(true, false), today()).unwrap();
    assert_eq!(sheets(&p), expect_sheets("xdock"));
    // another folder date: nothing under it, so it is a gap error
    let other = NaiveDate::from_ymd_opt(2026, 10, 1).unwrap();
    assert!(run_single_with(&mut r, "xdock", &date, opts(true, false), other).is_err());
}

#[test]
fn routing_never_connects_and_still_writes_the_workbook() {
    let tmp = tempfile::tempdir().unwrap();
    let date = RunDate::single(d(5));
    put(tmp.path(), "xdock", &date);
    let mut r = Disk { dir: tmp.path() };
    run_rname_routed(
        &mut r,
        "xdock",
        &date,
        false,
        opts(true, false),
        today(),
        || panic!("SAP must not be connected"),
    )
    .unwrap();
    assert!(wb(tmp.path(), "xdock", &date).is_file());
}
