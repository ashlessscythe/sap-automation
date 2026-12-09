//! `run_rma` with a fake SAP step serving the anonymised real exports of `tests/fixtures/rma/real`.
mod common;

use anyhow::{anyhow, Result};
use chrono::NaiveDate;
use common::{assert_tables_equal, load_fixture, load_real_in};
use sap_automation::abc::rma;
use sap_automation::abc::rma_runner::{run_rma, RmaSelection, RmaSteps, Vt11DateField};
use sap_automation::abc::run::RunDate;
use sap_automation::abc::runner::{NoDataError, OutputSpec, StepOutput};
use sap_automation::abc::table::Table;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Real,
    Vt11NoData,
    Vt11Fail,
    Vt11MissingColumn,
    Vl06oNoData,
    Vl06oNoDelivery,
    Vl06oMissingColumn,
    Zvt11NoData,
    Zvt11HeaderOnly,
    Zvt11Fail,
    Zvt11MissingColumn,
    Zvt11Partial,
    ZmdetpcNoData,
    ZmdetpcFail,
    ZmdetpcMissingColumn,
}

struct Fake {
    mode: Mode,
    vt11: Vec<(NaiveDate, NaiveDate, String, Vt11DateField)>,
    vl06o: Vec<(Vec<String>, String, String)>,
    zvt11: Vec<(Vec<String>, NaiveDate, NaiveDate, String, String)>,
    zmdetpc: Vec<(Vec<String>, String)>,
}

impl Fake {
    fn new(mode: Mode) -> Self {
        Fake {
            mode,
            vt11: vec![],
            vl06o: vec![],
            zvt11: vec![],
            zmdetpc: vec![],
        }
    }
}

fn drop_col(mut t: Table, name: &str) -> Table {
    let c = t.col(name).unwrap();
    t.headers.remove(c);
    for r in &mut t.rows {
        r.remove(c);
    }
    t
}

impl RmaSteps for Fake {
    fn vt11(
        &mut self,
        date: &RunDate,
        variant: &str,
        date_field: Vt11DateField,
    ) -> Result<StepOutput> {
        let (a, b) = date.as_range();
        self.vt11.push((a, b, variant.into(), date_field));
        let real = load_real_in("rma", "vt11_rma", "raw_vt11.txt");
        match self.mode {
            Mode::Vt11NoData => Ok(StepOutput::NoData("no shipments".into())),
            Mode::Vt11Fail => Err(anyhow!("vt11 export failed")),
            Mode::Vt11MissingColumn => Ok(StepOutput::Table(drop_col(real, "shipment_number"))),
            _ => Ok(StepOutput::Table(real)),
        }
    }

    fn vl06o_by_shipments(
        &mut self,
        shipments: &[String],
        variant: &str,
        layout: &str,
    ) -> Result<StepOutput> {
        self.vl06o
            .push((shipments.to_vec(), variant.into(), layout.into()));
        let mut real = load_real_in("rma", "vl06o", "raw_vl06o.txt");
        match self.mode {
            Mode::Vl06oNoData => Ok(StepOutput::NoData("none".into())),
            Mode::Vl06oNoDelivery => {
                let c = real.col("delivery").unwrap();
                for r in &mut real.rows {
                    r[c].clear();
                }
                Ok(StepOutput::Table(real))
            }
            Mode::Vl06oMissingColumn => Ok(StepOutput::Table(drop_col(real, "plant"))),
            _ => Ok(StepOutput::Table(real)),
        }
    }

    fn zvt11_closed(
        &mut self,
        deliveries: &[String],
        from: NaiveDate,
        to: NaiveDate,
        variant: &str,
        layout: &str,
    ) -> Result<StepOutput> {
        self.zvt11
            .push((deliveries.to_vec(), from, to, variant.into(), layout.into()));
        let mut real = load_real_in("rma", "zvt11", "raw_zvt11.txt");
        match self.mode {
            Mode::Zvt11NoData => Ok(StepOutput::NoData("no data".into())),
            Mode::Zvt11HeaderOnly => {
                Ok(StepOutput::Table(Table::new("zvt11", real.headers, vec![])))
            }
            Mode::Zvt11Fail => Err(anyhow!("zvt11 export failed")),
            Mode::Zvt11MissingColumn => Ok(StepOutput::Table(drop_col(real, "shipment_end_date"))),
            Mode::Zvt11Partial => {
                let c = real.col("delivery").unwrap();
                real.rows.retain(|r| r[c] != "85000001");
                Ok(StepOutput::Table(real))
            }
            _ => Ok(StepOutput::Table(real)),
        }
    }

    fn zmdetpc_summarised(
        &mut self,
        deliveries: &[String],
        _date: &RunDate,
        variant: &str,
    ) -> Result<StepOutput> {
        self.zmdetpc.push((deliveries.to_vec(), variant.into()));
        let real = load_real_in("rma", "zmdetpc", "raw_zmdetpc.txt");
        match self.mode {
            Mode::ZmdetpcNoData => Ok(StepOutput::NoData("none".into())),
            Mode::ZmdetpcFail => Err(anyhow!("zmdetpc export failed")),
            Mode::ZmdetpcMissingColumn => Ok(StepOutput::Table(drop_col(real, "child"))),
            _ => Ok(StepOutput::Table(real)),
        }
    }
}

fn ymd(y: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, d).unwrap()
}

fn temp_out(tag: &str) -> OutputSpec {
    let dir = std::env::temp_dir().join(format!("rma_runner_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    OutputSpec {
        reports_dir: dir,
        today: ymd(2026, 12, 8),
    }
}

fn week() -> RunDate {
    RunDate {
        date1: ymd(2026, 11, 29),
        date2: Some(ymd(2026, 12, 5)),
    }
}

fn selection(date_field: Vt11DateField) -> RmaSelection {
    RmaSelection {
        date_field,
        vt11_variant: "V_VT11".into(),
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
        .join("ABC")
        .join("2026-12-08")
        .join("rma")
        .join(format!("WK_49_RMA_{}.tsv", table.to_ascii_uppercase()));
    let text = std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    Table::from_tsv(table, &text).unwrap()
}

#[test]
fn happy_path_writes_the_four_tables_for_both_date_fields() {
    for (tag, field) in [
        ("actual", Vt11DateField::ActualEnd),
        ("created", Vt11DateField::Created),
    ] {
        let out = temp_out(tag);
        let mut fake = Fake::new(Mode::Real);
        let s = run_rma(&mut fake, &week(), &selection(field), &out).unwrap();
        assert_eq!(
            fake.vt11,
            [(ymd(2026, 11, 29), ymd(2026, 12, 5), "V_VT11".into(), field)],
            "one SAP run for the range"
        );
        assert_eq!(fake.vl06o.len(), 1);
        assert_eq!(fake.vl06o[0].0, ["24000103", "24000102", "24000101"]);
        assert_eq!(
            (fake.vl06o[0].1.as_str(), fake.vl06o[0].2.as_str()),
            ("", "L_VL06O")
        );
        let deliveries = ["8000000012", "8000000011", "85000001"];
        assert_eq!(fake.zvt11[0].0, deliveries);
        assert_eq!(
            (fake.zvt11[0].1, fake.zvt11[0].2),
            (
                ymd(2026, 11, 29) - chrono::Duration::days(100),
                ymd(2026, 12, 5) + chrono::Duration::days(100)
            )
        );
        assert_eq!(
            (fake.zvt11[0].3.as_str(), fake.zvt11[0].4.as_str()),
            ("V_ZVT11", "L_ZVT11")
        );
        assert_eq!(fake.zmdetpc.len(), 1);
        assert_eq!(fake.zmdetpc[0].0, deliveries);
        assert_eq!(fake.zmdetpc[0].1, "V_ZMDETPC");

        let names: Vec<String> = s
            .outputs
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().to_string())
            .collect();
        assert_eq!(
            names,
            [
                "WK_49_RMA_ZVT11.tsv",
                "WK_49_RMA_VL06O.tsv",
                "WK_49_RMA_VT11.tsv",
                "WK_49_RMA_PIVOT.tsv",
            ]
        );
        assert_tables_equal(
            &load_fixture("rma", "expected_zvt11.tsv"),
            &read(&out, "zvt11"),
        );
        assert_tables_equal(
            &load_fixture("rma", "expected_vl06o.tsv"),
            &read(&out, "vl06o"),
        );
        assert_tables_equal(
            &load_real_in("rma", "vt11_rma", "raw_vt11.txt"),
            &read(&out, "vt11"),
        );
        assert_tables_equal(
            &rma::pivot(&load_fixture("rma", "expected_vl06o.tsv")).unwrap(),
            &read(&out, "pivot"),
        );
        assert_eq!(
            (s.zvt11_raw_rows, s.zvt11_rows, s.vl06o_rows, s.pivot_rows),
            (9, 3, 3, 3)
        );
        assert_eq!((s.without_zmdetpc, s.without_date), (1, 0));
        assert_eq!(s.total, "19");
        assert!(!s.zvt11_empty);
        let _ = std::fs::remove_dir_all(&out.reports_dir);
    }
}

fn assert_stops(tag: &str, mode: Mode, no_data: bool, needle: &str) {
    let out = temp_out(tag);
    let mut fake = Fake::new(mode);
    let e = run_rma(
        &mut fake,
        &week(),
        &selection(Vt11DateField::ActualEnd),
        &out,
    )
    .unwrap_err();
    assert_eq!(
        e.downcast_ref::<NoDataError>().is_some(),
        no_data,
        "{tag}: {e:#}"
    );
    assert!(format!("{e:#}").contains(needle), "{tag}: {e:#}");
    assert_eq!(files_under(&out.reports_dir), 0, "{tag}: nothing written");
    let _ = std::fs::remove_dir_all(&out.reports_dir);
}

#[test]
fn no_data_and_errors_write_nothing() {
    assert_stops("vt11nd", Mode::Vt11NoData, true, "vt11");
    assert_stops("vt11fail", Mode::Vt11Fail, false, "vt11");
    assert_stops("vl06ond", Mode::Vl06oNoData, true, "vl06o");
    assert_stops("vl06odel", Mode::Vl06oNoDelivery, true, "no deliveries");
    assert_stops("zvt11fail", Mode::Zvt11Fail, false, "zvt11");
    assert_stops("tpcnd", Mode::ZmdetpcNoData, true, "zmdetpc");
    assert_stops("tpcfail", Mode::ZmdetpcFail, false, "zmdetpc");
}

#[test]
fn a_missing_column_stops_and_is_named() {
    assert_stops("vt11col", Mode::Vt11MissingColumn, false, "shipment_number");
    assert_stops("vl06ocol", Mode::Vl06oMissingColumn, false, "plant");
    assert_stops(
        "zvt11col",
        Mode::Zvt11MissingColumn,
        false,
        "shipment_end_date",
    );
    assert_stops("tpccol", Mode::ZmdetpcMissingColumn, false, "child");
}

#[test]
fn an_empty_zvt11_writes_header_only_zvt11_and_x_dates() {
    for (tag, mode) in [
        ("z_nodata", Mode::Zvt11NoData),
        ("z_header", Mode::Zvt11HeaderOnly),
    ] {
        let out = temp_out(tag);
        let mut fake = Fake::new(mode);
        let s = run_rma(
            &mut fake,
            &week(),
            &selection(Vt11DateField::ActualEnd),
            &out,
        )
        .unwrap();
        assert_eq!(fake.zmdetpc.len(), 1, "{tag}: ZMDETPC still runs");
        assert!(s.zvt11_empty);
        assert_eq!(s.outputs.len(), 4);
        let z = read(&out, "zvt11");
        assert_eq!(
            (z.headers.clone(), z.nrows()),
            (rma::ZVT11_HEADERS.map(String::from).to_vec(), 0)
        );
        let v = read(&out, "vl06o");
        assert_eq!(v.headers[0], "date");
        assert!(v.rows.iter().all(|r| r[0] == "x"), "{tag}");
        assert_eq!(s.total, "19");
        assert!(read(&out, "pivot").rows.iter().all(|r| r[0] == "x"));
        let _ = std::fs::remove_dir_all(&out.reports_dir);
    }
}

#[test]
fn a_delivery_missing_from_zvt11_gets_x() {
    let out = temp_out("partial");
    let mut fake = Fake::new(Mode::Zvt11Partial);
    let s = run_rma(
        &mut fake,
        &week(),
        &selection(Vt11DateField::ActualEnd),
        &out,
    )
    .unwrap();
    assert_eq!(s.without_date, 1);
    let v = read(&out, "vl06o");
    let dates: Vec<&str> = v.rows.iter().map(|r| r[0].as_str()).collect();
    assert_eq!(dates, ["x", "2026-12-04", "2026-12-04"]);
    let _ = std::fs::remove_dir_all(&out.reports_dir);
}
