//! `run_nc_masterpack` with a fake SAP step serving tiny synthetic exports, plus the merge path.
mod common;

use anyhow::{anyhow, Result};
use chrono::NaiveDate;
use sap_automation::abc::merge::merge_report;
use sap_automation::abc::nc_masterpack_runner::{
    run_nc_masterpack, NcMasterpackSelection, NcMasterpackSteps,
};
use sap_automation::abc::registry::{self, output_path};
use sap_automation::abc::run::RunDate;
use sap_automation::abc::runner::{NoDataError, OutputSpec, StepOutput};
use sap_automation::abc::table::Table;
use std::path::Path;

const H: [&str; 9] = [
    "serial_",
    "pallet",
    "parent_serial_number",
    "status",
    "plant",
    "warehouse_number",
    "gross_weight",
    "container",
    "created_on",
];

fn row(serial: &str, status: &str, plant: &str, weight: &str, container: &str) -> Vec<String> {
    [serial, "", "", status, plant, "E01", weight, container, "d"]
        .iter()
        .map(|s| s.to_string())
        .collect()
}

fn tbl(rows: Vec<Vec<String>>) -> Table {
    Table::new("raw", H.iter().map(|s| s.to_string()).collect(), rows)
}

/// The `*` totals row of a real export: blank serial and status.
fn totals() -> Vec<String> {
    let mut r = row("", "", "", "", "");
    r[0] = String::new();
    r
}

#[derive(Clone, Copy, PartialEq)]
enum Fault {
    None,
    NoData(usize),
    Fail(usize),
    Empty(usize),
    Totals(usize),
    NoColumn(usize),
}

struct Fake {
    fault: Fault,
    calls: Vec<(NaiveDate, NaiveDate, String, Vec<String>)>,
}

impl Fake {
    fn new(fault: Fault) -> Self {
        Fake {
            fault,
            calls: Vec::new(),
        }
    }
}

impl NcMasterpackSteps for Fake {
    fn masterpack_report(
        &mut self,
        date: &RunDate,
        variant: &str,
        layout_columns: &[String],
    ) -> Result<StepOutput> {
        let (a, b) = date.as_range();
        self.calls
            .push((a, b, variant.to_string(), layout_columns.to_vec()));
        let i = self.calls.len() - 1; // 0 = tsp, 1 = ash, 2 = pal
        let mut t = match i {
            0 => tbl(vec![
                row("T1", "TSP", "P9", "100", "C1"),
                row("T2", "TSP", "P9", "10", "C1"),   // too light
                row("T3", "TSP", "P9", "100", "KC1"), // excluded container
                totals(),
            ]),
            1 => tbl(vec![
                row("A1", "ASH", "P9", "100", "C1"),
                row("T1", "ASH", "P9", "100", "C1"),
                row("P1", "ASH", "P9", "100", "C1"),
                totals(),
            ]),
            _ => tbl(vec![
                row("P1", "PAL", "P9", "1", "C1"),
                row("P2", "PAL", "P9", "1", "C1"),
                row("X1", "OTH", "P9", "1", "C1"),
            ]),
        };
        match self.fault {
            Fault::NoData(n) if n == i => Ok(StepOutput::NoData("no data selected".into())),
            Fault::Fail(n) if n == i => Err(anyhow!("export failed")),
            Fault::Empty(n) if n == i => {
                t.rows.clear();
                t.visible.clear();
                Ok(StepOutput::Table(t))
            }
            Fault::Totals(n) if n == i => {
                t.rows = vec![totals()];
                t.visible = vec![true];
                Ok(StepOutput::Table(t))
            }
            Fault::NoColumn(n) if n == i => {
                let c = t.col("status").unwrap();
                t.headers.remove(c);
                for r in &mut t.rows {
                    r.remove(c);
                }
                Ok(StepOutput::Table(t))
            }
            _ => Ok(StepOutput::Table(t)),
        }
    }
}

fn d(day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 11, day).unwrap()
}

fn sel() -> NcMasterpackSelection {
    NcMasterpackSelection {
        tsp_variant: "V_TSP".into(),
        ash_variant: "V_ASH".into(),
        pal_variant: "V_PAL".into(),
        layout_columns: vec!["Serial #".into(), "Status".into()],
        ..NcMasterpackSelection::default()
    }
}

fn out(dir: &Path) -> OutputSpec {
    OutputSpec {
        reports_dir: dir.to_path_buf(),
        today: d(12),
    }
}

fn file(dir: &Path, day: u32, table: &str) -> std::path::PathBuf {
    let def = registry::find_report("nc_masterpack").unwrap();
    output_path(dir, def, d(12), &RunDate::single(d(day)), table)
}

fn written(dir: &Path, day: u32) -> usize {
    ["tsp", "pal", "ash", "pivot"]
        .iter()
        .filter(|t| file(dir, day, t).exists())
        .count()
}

fn read(dir: &Path, day: u32, table: &str) -> Table {
    Table::from_tsv(
        table,
        &std::fs::read_to_string(file(dir, day, table)).unwrap(),
    )
    .unwrap()
}

#[test]
fn happy_path_writes_three_tables_in_order() {
    let tmp = tempfile::tempdir().unwrap();
    let mut f = Fake::new(Fault::None);
    let run = RunDate {
        date1: d(24),
        date2: Some(d(30)),
    };
    let s = run_nc_masterpack(&mut f, &run, &sel(), &out(tmp.path())).unwrap();
    // three SAP runs over the whole range, variants in order tsp, ash, pal, layout passed on
    assert_eq!(f.calls.len(), 3);
    let variants: Vec<&str> = f.calls.iter().map(|c| c.2.as_str()).collect();
    assert_eq!(variants, ["V_TSP", "V_ASH", "V_PAL"]);
    assert!(f
        .calls
        .iter()
        .all(|c| (c.0, c.1) == (d(24), d(30)) && c.3 == ["Serial #", "Status"]));
    assert_eq!((s.raw_tsp_rows, s.raw_ash_rows, s.raw_pal_rows), (3, 3, 3));
    assert_eq!((s.tsp_rows, s.pal_rows, s.ash_rows), (1, 2, 3));
    assert_eq!(s.outputs.len(), 4);
    let names: Vec<String> = s
        .outputs
        .iter()
        .map(|p| p.file_name().unwrap().to_string_lossy().to_string())
        .collect();
    assert!(names[0].ends_with("_NC_MASTERPACK_TSP.tsv"), "{names:?}");
    assert!(names[1].ends_with("_NC_MASTERPACK_PAL.tsv"), "{names:?}");
    assert!(names[2].ends_with("_NC_MASTERPACK_ASH.tsv"), "{names:?}");
    assert!(names[3].ends_with("_NC_MASTERPACK_PIVOT.tsv"), "{names:?}");
    assert!(s.outputs.iter().all(|p| p.is_file()));
}

#[test]
fn ash_gets_the_lookup_columns() {
    let tmp = tempfile::tempdir().unwrap();
    let run = RunDate::single(d(30));
    run_nc_masterpack(&mut Fake::new(Fault::None), &run, &sel(), &out(tmp.path())).unwrap();
    let ash = read(tmp.path(), 30, "ash");
    let (sc, s1, s2) = (
        ash.col("serial_").unwrap(),
        ash.col("stat_1").unwrap(),
        ash.col("stat_2").unwrap(),
    );
    let find = |serial: &str| ash.rows.iter().find(|r| r[sc] == serial).unwrap().clone();
    // A1 is in neither list, T1 is a kept tsp serial, P1 is a pal serial
    assert_eq!(
        (find("A1")[s1].as_str(), find("A1")[s2].as_str()),
        ("-", "-")
    );
    assert_eq!(
        (find("T1")[s1].as_str(), find("T1")[s2].as_str()),
        ("TSP", "-")
    );
    assert_eq!(
        (find("P1")[s1].as_str(), find("P1")[s2].as_str()),
        ("-", "PAL")
    );
    assert!(s1 < s2, "stat_1 before stat_2: {:?}", ash.headers);
}

#[test]
fn any_of_the_three_exports_failing_writes_nothing() {
    for i in 0..3 {
        for fault in [
            Fault::NoData(i),
            Fault::Fail(i),
            Fault::Empty(i),
            Fault::Totals(i),
            Fault::NoColumn(i),
        ] {
            let tmp = tempfile::tempdir().unwrap();
            let run = RunDate::single(d(30));
            let mut f = Fake::new(fault);
            let e = run_nc_masterpack(&mut f, &run, &sel(), &out(tmp.path())).unwrap_err();
            assert_eq!(written(tmp.path(), 30), 0, "export {i}");
            // a failing export stops the run: later exports are never requested
            assert_eq!(f.calls.len(), i + 1, "export {i}");
            match fault {
                Fault::NoData(_) | Fault::Empty(_) | Fault::Totals(_) => {
                    assert!(e.downcast_ref::<NoDataError>().is_some(), "{e:#}")
                }
                Fault::NoColumn(_) => assert!(format!("{e:#}").contains("status"), "{e:#}"),
                _ => assert!(format!("{e:#}").contains("export failed"), "{e:#}"),
            }
        }
    }
}

#[test]
fn tables_empty_after_filtering_are_valid_header_only_files() {
    struct Light;
    impl NcMasterpackSteps for Light {
        fn masterpack_report(&mut self, _: &RunDate, _: &str, _: &[String]) -> Result<StepOutput> {
            // data rows exist, but none passes any filter
            Ok(StepOutput::Table(tbl(vec![row(
                "Z1", "OTH", "P9", "1", "C1",
            )])))
        }
    }
    let tmp = tempfile::tempdir().unwrap();
    let run = RunDate::single(d(30));
    let s = run_nc_masterpack(&mut Light, &run, &sel(), &out(tmp.path())).unwrap();
    assert_eq!((s.tsp_rows, s.pal_rows, s.ash_rows), (0, 0, 0));
    assert_eq!(written(tmp.path(), 30), 4);
    let tsp = read(tmp.path(), 30, "tsp");
    assert_eq!(tsp.nrows(), 0);
    assert!(tsp.headers.contains(&"serial_".to_string()));
}

#[test]
fn merge_concatenates_the_three_tables_without_a_weekly_sheet() {
    let tmp = tempfile::tempdir().unwrap();
    for day in [2, 3] {
        run_nc_masterpack(
            &mut Fake::new(Fault::None),
            &RunDate::single(d(day)),
            &sel(),
            &out(tmp.path()),
        )
        .unwrap();
    }
    let def = registry::find_report("nc_masterpack").unwrap();
    let range = RunDate {
        date1: d(1),
        date2: Some(d(7)),
    };
    let m = merge_report(tmp.path(), def, d(12), &range, &range.days()).unwrap();
    assert_eq!(m.days_merged, [d(2), d(3)]);
    let names: Vec<&str> = m.tables.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, ["tsp", "pal", "ash", "pivot"]);
    let rows: Vec<usize> = m.tables.iter().map(|(_, n)| *n).collect();
    assert_eq!(rows, [2, 4, 6, 2]);
    assert!(
        m.notes.iter().any(|n| n.contains("no weekly pivot")),
        "{:?}",
        m.notes
    );
    assert!(m.path.is_file());

    // run_date is the first column of every merged table
    use calamine::{open_workbook, Reader, Xlsx};
    let mut wb: Xlsx<_> = open_workbook(&m.path).unwrap();
    assert_eq!(wb.sheet_names(), ["tsp", "pal", "ash", "pivot"]);
    let r = wb.worksheet_range("pal").unwrap();
    let first: Vec<String> = r
        .rows()
        .next()
        .unwrap()
        .iter()
        .map(|c| c.to_string())
        .collect();
    assert_eq!(first[0], "run_date");
}

mod fixtures {
    //! The runner over the anonymised real exports: counts equal the macro sheets.
    use super::*;

    struct Real;

    impl NcMasterpackSteps for Real {
        fn masterpack_report(
            &mut self,
            _date: &RunDate,
            variant: &str,
            _layout_columns: &[String],
        ) -> Result<StepOutput> {
            let file = match variant {
                "T" => "raw_tsp.txt",
                "A" => "raw_ash.txt",
                _ => "raw_pal.txt",
            };
            Ok(StepOutput::Table(common::load_real_in(
                "nc_masterpack",
                "nc_masterpack",
                file,
            )))
        }
    }

    #[test]
    fn runner_over_the_real_fixtures_writes_the_macro_row_counts() {
        let tmp = tempfile::tempdir().unwrap();
        let sel = NcMasterpackSelection {
            tsp_variant: "T".into(),
            ash_variant: "A".into(),
            pal_variant: "P".into(),
            ..NcMasterpackSelection::default()
        };
        let out = OutputSpec {
            reports_dir: tmp.path().to_path_buf(),
            today: NaiveDate::from_ymd_opt(2026, 12, 1).unwrap(),
        };
        let day = RunDate::single(NaiveDate::from_ymd_opt(2026, 11, 30).unwrap());
        let s = run_nc_masterpack(&mut Real, &day, &sel, &out).unwrap();
        let n = |f: &str| common::load_fixture("nc_masterpack", f).nrows();
        assert_eq!(s.tsp_rows, n("expected_tsp.tsv"));
        assert_eq!(s.pal_rows, n("expected_pal.tsv"));
        assert_eq!(s.ash_rows, n("expected_ash.tsv"));
        assert!(s.raw_tsp_rows > s.tsp_rows && s.raw_ash_rows > s.ash_rows);
        assert_eq!(s.outputs.len(), 4);
    }
}
