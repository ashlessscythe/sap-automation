//! `run_util` with a fake LX04 step serving the screen rows of the macro run of 2026-12-15 and
//! compared with the macro's summary sheet (`tests/fixtures/util/expected_summary.tsv`).
mod common;

use anyhow::{anyhow, Result};
use chrono::NaiveDate;
use common::{assert_tables_equal, load_fixture};
use sap_automation::abc::run::RunDate;
use sap_automation::abc::runner::{NoDataError, OutputSpec, StepOutput};
use sap_automation::abc::table::Table;
use sap_automation::abc::util;
use sap_automation::abc::util_runner::{run_util, UtilSelection, UtilSteps};
use std::path::PathBuf;

/// variant -> (occupied, empty, usage %, load %) as the screen shows them.
const SCREENS: [(&str, [&str; 4]); 7] = [
    ("VARIANT_01", ["3,955", "249", "94.08", "0.00"]),
    ("VARIANT_02", ["2,189", "1,183", "64.92", "0.00"]),
    ("VARIANT_03", ["1,882", "76", "96.12", "0.00"]),
    ("VARIANT_04", ["1,745", "2,075", "45.68", "0.00"]),
    ("VARIANT_05", ["169", "644", "20.79", "0.00"]),
    ("VARIANT_06", ["8,538", "1,994", "81.07", "0.00"]),
    ("VARIANT_07", ["1,952", "2,519", "43.66", "0.00"]),
];

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Real,
    NoData,
    Fail,
    OtherTypeOnly,
}

struct Fake {
    mode: Mode,
    calls: Vec<String>,
}

fn row(a: [&str; 6]) -> [String; 6] {
    a.map(str::to_string)
}

impl UtilSteps for Fake {
    fn lx04(&mut self, variant: &str) -> Result<StepOutput> {
        self.calls.push(variant.to_string());
        match self.mode {
            Mode::NoData => return Ok(StepOutput::NoData("no list".into())),
            Mode::Fail => return Err(anyhow!("lx04 failed")),
            _ => {}
        }
        let v = SCREENS.iter().find(|(n, _)| *n == variant).unwrap().1;
        let other = row(["ST02", "Other", "1", "2", "3", "4"]);
        let wanted = if self.mode == Mode::OtherTypeOnly {
            row(["ST03", "Racks", v[0], v[1], v[2], v[3]])
        } else {
            row(["ST01", "Racks", v[0], v[1], v[2], v[3]])
        };
        Ok(StepOutput::Table(util::screen_table(&[other, wanted])))
    }
}

fn ymd(y: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, d).unwrap()
}

fn temp_out(tag: &str) -> OutputSpec {
    let dir = std::env::temp_dir().join(format!("util_runner_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    OutputSpec {
        reports_dir: dir,
        today: ymd(2026, 12, 15),
    }
}

fn day() -> RunDate {
    RunDate {
        date1: ymd(2026, 12, 15),
        date2: None,
    }
}

fn sel() -> UtilSelection {
    UtilSelection {
        variants: SCREENS.iter().map(|(n, _)| n.to_string()).collect(),
        storage_type: "ST01".into(),
    }
}

fn read(out: &OutputSpec) -> Table {
    let p: PathBuf = out
        .reports_dir
        .join("scorecard")
        .join("2026-12-15")
        .join("util")
        .join("12-15-2026_UTIL_SUMMARY.tsv");
    let text = std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    Table::from_tsv("summary", &text).unwrap()
}

#[test]
fn the_summary_equals_the_macro_sheet() {
    let out = temp_out("happy");
    let mut fake = Fake {
        mode: Mode::Real,
        calls: vec![],
    };
    let s = run_util(&mut fake, &day(), &sel(), &out).unwrap();
    assert_eq!(fake.calls.len(), 7);
    assert_eq!(s.variants, 7);
    assert_tables_equal(&load_fixture("util", "expected_summary.tsv"), &read(&out));
    let _ = std::fs::remove_dir_all(&out.reports_dir);
}

#[test]
fn no_data_errors_and_a_missing_storage_type_write_nothing() {
    for (tag, mode, no_data, needle) in [
        ("nd", Mode::NoData, true, "lx04"),
        ("fail", Mode::Fail, false, "lx04"),
        ("type", Mode::OtherTypeOnly, false, "ST01"),
    ] {
        let out = temp_out(tag);
        let mut fake = Fake {
            mode,
            calls: vec![],
        };
        let e = run_util(&mut fake, &day(), &sel(), &out).unwrap_err();
        assert_eq!(
            e.downcast_ref::<NoDataError>().is_some(),
            no_data,
            "{tag}: {e:#}"
        );
        assert!(format!("{e:#}").contains(needle), "{tag}: {e:#}");
        assert!(!out.reports_dir.join("scorecard").exists(), "{tag}");
        let _ = std::fs::remove_dir_all(&out.reports_dir);
    }
}

#[test]
fn no_variants_is_an_error() {
    let out = temp_out("novar");
    let mut fake = Fake {
        mode: Mode::Real,
        calls: vec![],
    };
    let s = UtilSelection {
        variants: vec![],
        storage_type: "ST01".into(),
    };
    assert!(run_util(&mut fake, &day(), &s, &out).is_err());
    assert!(fake.calls.is_empty());
}
