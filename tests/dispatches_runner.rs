//! `run_dispatches` and the `dispatches` stages on the anonymised real VT11 export of
//! `tests/fixtures/dispatches/real` (layout `button`, optimised column widths), compared with the
//! macro sheet of the same day. The rule patterns are the macro's rules with the site-specific
//! codes replaced by the neutral ones of the anonymisation (see the fixture README).
mod common;

use anyhow::{anyhow, Result};
use chrono::NaiveDate;
use common::{assert_tables_equal, load_fixture, load_real_in};
use sap_automation::abc::dispatches::{self, DispatchRules, RuleGroup};
use sap_automation::abc::dispatches_runner::{
    run_dispatches, DispatchesSelection, DispatchesSteps,
};
use sap_automation::abc::run::RunDate;
use sap_automation::abc::runner::{NoDataError, OutputSpec, StepOutput};
use sap_automation::abc::table::Table;
use std::path::PathBuf;

fn g(pairs: &[(&str, &str)]) -> RuleGroup {
    pairs
        .iter()
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .collect()
}

/// The macro's dispatch_filter_1 (expedites) and dispatch_filter_2 (charters) with neutral codes
/// (`ATAO` -> `ALFA`, `AA#` -> `XA#`, ...).
fn rules() -> DispatchRules {
    DispatchRules {
        expedite: vec![
            g(&[("seal_number_2", "*XA#*")]),
            g(&[("seal_number_2", "XETC*")]),
            g(&[("seal_number_2", "ALFA*")]),
            g(&[("shipping_type", "E")]),
            g(&[("service_agent", "ALFA*")]),
            g(&[
                ("service_agent", "ZZZZ"),
                ("forwarding_agent_tracking_id", "ESC*"),
            ]),
            g(&[("forwarding_agent_tracking_id", "XPO*")]),
        ],
        charter: vec![
            g(&[("shipping_type", "AE"), ("seal_number_2", "*ALFA*")]),
            g(&[("seal_number_2", "*CHARTER*")]),
            g(&[("forwarding_agent_tracking_id", "TRIP*")]),
            g(&[("forwarding_agent_tracking_id", "*CHARTER*")]),
            g(&[("seal_number_2", "CH#*"), ("service_agent", "ALFA*")]),
            g(&[("transportplanningpt", "TP99"), ("service_agent", "ALFA")]),
            g(&[
                ("forwarding_agent_tracking_id", "TRIP*"),
                ("seal_number_2", "ZZZZ  *"),
                ("service_agent", "ZZZZ"),
            ]),
        ],
        exclude_trailer: vec!["tunnel".into()],
        exclude_seal: vec!["scrap".into()],
    }
}

fn vt11() -> Table {
    load_real_in("dispatches", "vt11_dispatches", "raw_vt11.txt")
}

#[test]
fn the_stages_reproduce_the_macro_sheet() {
    let r = dispatches::build(&vt11(), &rules()).unwrap();
    assert_tables_equal(
        &load_fixture("dispatches", "expected_dispatches.tsv"),
        &r.dispatches,
    );
    assert_tables_equal(
        &load_fixture("dispatches", "expected_counts.tsv"),
        &r.counts,
    );
    assert_eq!((r.expedites, r.charters), (3, 0));
}

#[test]
fn the_configured_rules_name_known_columns() {
    dispatches::check_rules(&rules()).unwrap();
    let mut bad = rules();
    bad.expedite.push(g(&[("nope", "x")]));
    assert!(dispatches::check_rules(&bad).is_err());
}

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

impl DispatchesSteps for Fake {
    fn vt11(&mut self, _date: &RunDate, variant: &str, layout: &str) -> Result<StepOutput> {
        self.calls.push((variant.into(), layout.into()));
        match self.mode {
            Mode::NoData => Ok(StepOutput::NoData("no shipments".into())),
            Mode::Fail => Err(anyhow!("vt11 export failed")),
            Mode::MissingColumn => {
                let mut t = vt11();
                let c = t.col("seal_number_2").unwrap();
                t.headers.remove(c);
                for r in &mut t.rows {
                    r.remove(c);
                }
                Ok(StepOutput::Table(t))
            }
            Mode::Real => Ok(StepOutput::Table(vt11())),
        }
    }
}

fn ymd(y: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, d).unwrap()
}

fn temp_out(tag: &str) -> OutputSpec {
    let dir = std::env::temp_dir().join(format!("dispatches_runner_{tag}_{}", std::process::id()));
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

fn sel() -> DispatchesSelection {
    DispatchesSelection {
        vt11_variant: "V".into(),
        vt11_layout: "L".into(),
        rules: rules(),
    }
}

fn read(out: &OutputSpec, table: &str) -> Table {
    let p: PathBuf = out
        .reports_dir
        .join("scorecard")
        .join("2026-12-15")
        .join("dispatches")
        .join(format!(
            "12-14-2026_DISPATCHES_{}.tsv",
            table.to_ascii_uppercase()
        ));
    let text = std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    Table::from_tsv(table, &text).unwrap()
}

#[test]
fn happy_path_writes_dispatches_and_counts() {
    let out = temp_out("happy");
    let mut fake = Fake {
        mode: Mode::Real,
        calls: vec![],
    };
    let s = run_dispatches(&mut fake, &day(), &sel(), &out).unwrap();
    assert_eq!(fake.calls, [("V".to_string(), "L".to_string())]);
    assert_eq!((s.dispatches, s.expedites, s.charters), (33, 3, 0));
    assert_tables_equal(
        &load_fixture("dispatches", "expected_dispatches.tsv"),
        &read(&out, "dispatches"),
    );
    assert_tables_equal(
        &load_fixture("dispatches", "expected_counts.tsv"),
        &read(&out, "counts"),
    );
    let _ = std::fs::remove_dir_all(&out.reports_dir);
}

#[test]
fn no_data_errors_and_missing_columns_write_nothing() {
    for (tag, mode, no_data, needle) in [
        ("nd", Mode::NoData, true, "vt11"),
        ("fail", Mode::Fail, false, "vt11"),
        ("col", Mode::MissingColumn, false, "seal_number_2"),
    ] {
        let out = temp_out(tag);
        let mut fake = Fake {
            mode,
            calls: vec![],
        };
        let e = run_dispatches(&mut fake, &day(), &sel(), &out).unwrap_err();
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
