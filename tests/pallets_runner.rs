//! `run_pallets` and the `pallets` stages on the anonymised real exports of
//! `tests/fixtures/pallets/real`, loaded through the production loader and compared with the
//! macro sheets of the same day (the three shipments that appeared after the macro run were
//! removed from the raw files, see the fixture README).
mod common;

use anyhow::{anyhow, Result};
use chrono::NaiveDate;
use common::{assert_tables_equal, load_fixture, load_real_in};
use sap_automation::abc::k2xx;
use sap_automation::abc::k2xx_runner::{K2xxSelection, K2xxSteps};
use sap_automation::abc::pallets;
use sap_automation::abc::pallets_runner::run_pallets;
use sap_automation::abc::run::RunDate;
use sap_automation::abc::runner::{NoDataError, OutputSpec, StepOutput};
use sap_automation::abc::table::Table;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Real,
    Vt11NoData,
    Vl06oFail,
    Zvt11NoData,
    Zvt11Fail,
    ZmdetpcNoData,
}

struct Fake {
    mode: Mode,
    vt11: Vec<(String, String, bool)>,
    zvt11: Vec<(Vec<String>, NaiveDate, NaiveDate)>,
}

impl K2xxSteps for Fake {
    fn vt11(
        &mut self,
        _date: &RunDate,
        variant: &str,
        layout: &str,
        monday_include_sunday: bool,
    ) -> Result<StepOutput> {
        self.vt11
            .push((variant.into(), layout.into(), monday_include_sunday));
        if self.mode == Mode::Vt11NoData {
            return Ok(StepOutput::NoData("no shipments".into()));
        }
        Ok(StepOutput::Table(load_real_in(
            "pallets",
            "vt11_inv",
            "raw_vt11.txt",
        )))
    }

    fn vl06o_by_shipments(
        &mut self,
        _shipments: &[String],
        _variant: &str,
        _layout: &str,
    ) -> Result<StepOutput> {
        if self.mode == Mode::Vl06oFail {
            return Err(anyhow!("vl06o export failed"));
        }
        Ok(StepOutput::Table(load_real_in(
            "pallets",
            "vl06o",
            "raw_vl06o.txt",
        )))
    }

    fn zvt11_closed(
        &mut self,
        deliveries: &[String],
        from: NaiveDate,
        to: NaiveDate,
        _variant: &str,
        _layout: &str,
    ) -> Result<StepOutput> {
        self.zvt11.push((deliveries.to_vec(), from, to));
        match self.mode {
            Mode::Zvt11NoData => Ok(StepOutput::NoData("no data".into())),
            Mode::Zvt11Fail => Err(anyhow!("zvt11 export failed")),
            _ => Ok(StepOutput::Table(load_real_in(
                "pallets",
                "zvt11",
                "raw_zvt11.txt",
            ))),
        }
    }

    fn zmdetpc_summarised(
        &mut self,
        _deliveries: &[String],
        _date: &RunDate,
        _variant: &str,
    ) -> Result<StepOutput> {
        if self.mode == Mode::ZmdetpcNoData {
            return Ok(StepOutput::NoData("none".into()));
        }
        Ok(StepOutput::Table(load_real_in(
            "pallets",
            "zmdetpc",
            "raw_zmdetpc.txt",
        )))
    }
}

fn new_fake(mode: Mode) -> Fake {
    Fake {
        mode,
        vt11: vec![],
        zvt11: vec![],
    }
}

fn ymd(y: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, d).unwrap()
}

fn temp_out(tag: &str) -> OutputSpec {
    let dir = std::env::temp_dir().join(format!("pallets_runner_{tag}_{}", std::process::id()));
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

fn selection() -> K2xxSelection {
    K2xxSelection {
        vt11_variant: "V_VT11".into(),
        vt11_layout: "L_VT11".into(),
        monday_include_sunday: false,
        vl06o_variant: String::new(),
        vl06o_layout: "L_VL06O".into(),
        zvt11_variant: "V_ZVT11".into(),
        zvt11_layout: "L_ZVT11".into(),
        zvt11_days: 100,
        zmdetpc_variant: "V_ZMDETPC".into(),
    }
}

fn files_under(dir: &Path) -> usize {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return 0;
    };
    rd.flatten()
        .map(|e| {
            if e.path().is_dir() {
                files_under(&e.path())
            } else {
                1
            }
        })
        .sum()
}

fn read(out: &OutputSpec, table: &str) -> Table {
    let p: PathBuf = out
        .reports_dir
        .join("scorecard")
        .join("2026-12-15")
        .join("pallets")
        .join(format!(
            "12-14-2026_PALLETS_{}.tsv",
            table.to_ascii_uppercase()
        ));
    let text = std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    Table::from_tsv(table, &text).unwrap()
}

#[test]
fn the_stages_reproduce_the_macro_sheets() {
    let zvt11 = load_real_in("pallets", "zvt11", "raw_zvt11.txt");
    let mut vl06o = load_real_in("pallets", "vl06o", "raw_vl06o.txt");
    pallets::prepare_vl06o(&mut vl06o, &zvt11).unwrap();
    let merged = k2xx::merge_zmdetpc(
        &vl06o,
        &load_real_in("pallets", "zmdetpc", "raw_zmdetpc.txt"),
    )
    .unwrap();
    assert_tables_equal(&load_fixture("pallets", "expected_vl06o.tsv"), &merged);
    assert_tables_equal(
        &load_fixture("pallets", "expected_pivot.tsv"),
        &k2xx::pivot_plant_total(&merged).unwrap(),
    );
    assert_tables_equal(&load_fixture("pallets", "expected_zvt11.tsv"), &zvt11);
}

#[test]
fn happy_path_writes_the_four_tables_under_the_scorecard_folder() {
    let out = temp_out("happy");
    let mut fake = new_fake(Mode::Real);
    let s = run_pallets(&mut fake, &day(), &selection(), &out).unwrap();
    assert_eq!(fake.vt11, [("V_VT11".into(), "L_VT11".into(), false)]);
    assert_eq!(
        (fake.zvt11[0].1, fake.zvt11[0].2),
        (
            ymd(2026, 12, 14) - chrono::Duration::days(100),
            ymd(2026, 12, 14) + chrono::Duration::days(100)
        )
    );
    let names: Vec<String> = s
        .outputs
        .iter()
        .map(|p| p.file_name().unwrap().to_string_lossy().to_string())
        .collect();
    assert_eq!(
        names,
        [
            "12-14-2026_PALLETS_VL06O.tsv",
            "12-14-2026_PALLETS_PIVOT.tsv",
            "12-14-2026_PALLETS_VT11.tsv",
            "12-14-2026_PALLETS_ZVT11.tsv",
        ]
    );
    assert_tables_equal(
        &load_fixture("pallets", "expected_vl06o.tsv"),
        &read(&out, "vl06o"),
    );
    assert_tables_equal(
        &load_fixture("pallets", "expected_pivot.tsv"),
        &read(&out, "pivot"),
    );
    assert_tables_equal(
        &load_fixture("pallets", "expected_zvt11.tsv"),
        &read(&out, "zvt11"),
    );
    // the macro sheet holds the same shipments (its text columns differ: cut seals, serials)
    let exp = load_fixture("pallets", "expected_vt11_shipments.tsv");
    let got = read(&out, "vt11");
    let c = got.col("shipment_number").unwrap();
    let got_ships: Vec<&str> = got.rows.iter().map(|r| r[c].as_str()).collect();
    let exp_ships: Vec<&str> = exp.rows.iter().map(|r| r[0].as_str()).collect();
    assert_eq!(got_ships, exp_ships);
    assert_eq!(s.vl06o_rows, 158);
    assert_eq!(s.total, "1042");
    let _ = std::fs::remove_dir_all(&out.reports_dir);
}

#[test]
fn an_empty_zvt11_gives_dashes_and_a_header_only_table() {
    let out = temp_out("zvtnd");
    let mut fake = new_fake(Mode::Zvt11NoData);
    run_pallets(&mut fake, &day(), &selection(), &out).unwrap();
    let v = read(&out, "vl06o");
    let c = v.col("date").unwrap();
    assert!(v.rows.iter().all(|r| r[c] == "-"));
    assert_eq!(read(&out, "zvt11").nrows(), 0);
    let _ = std::fs::remove_dir_all(&out.reports_dir);
}

#[test]
fn no_data_and_errors_write_nothing() {
    for (tag, mode, no_data) in [
        ("vt11nd", Mode::Vt11NoData, true),
        ("vl06ofail", Mode::Vl06oFail, false),
        ("zvtfail", Mode::Zvt11Fail, false),
        ("tpcnd", Mode::ZmdetpcNoData, true),
    ] {
        let out = temp_out(tag);
        let mut fake = new_fake(mode);
        let e = run_pallets(&mut fake, &day(), &selection(), &out).unwrap_err();
        assert_eq!(
            e.downcast_ref::<NoDataError>().is_some(),
            no_data,
            "{tag}: {e:#}"
        );
        assert_eq!(files_under(&out.reports_dir), 0, "{tag}: nothing written");
        let _ = std::fs::remove_dir_all(&out.reports_dir);
    }
}
