//! `run_add_del` with a fake SAP step serving the anonymised real exports of
//! `tests/fixtures/add_del/real` (18 shipments of the WK48 run).
mod common;

use anyhow::{anyhow, Result};
use chrono::NaiveDate;
use common::{assert_tables_equal, load_fixture, load_real_in};
use sap_automation::abc::add_del;
use sap_automation::abc::add_del_runner::{run_add_del, AddDelSelection, AddDelSteps, Vt22Output};
use sap_automation::abc::run::RunDate;
use sap_automation::abc::runner::{NoDataError, OutputSpec, StepOutput};
use sap_automation::abc::table::Table;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Real,
    Vt11NoData,
    Vl06oNoData,
    Vl06oNoDelivery,
    ZmdetpcNoData,
    ZmdetpcMissingColumn,
    Zvt11NoData,
    Zvt11HeaderOnly,
    Zvt11MissingColumn,
    Vt22NoData,
    Vt22Fail,
    Vt22Garbage,
    Vt11Fail,
}

struct Fake {
    mode: Mode,
    vt11: Vec<(NaiveDate, NaiveDate, String, String)>,
    vl06o: Vec<(Vec<String>, String, String)>,
    zvt11: Vec<(Vec<String>, NaiveDate, NaiveDate, String, String)>,
    vt22: Vec<(Vec<String>, String, String)>,
    zmdetpc: Vec<(Vec<String>, String)>,
}

impl Fake {
    fn new(mode: Mode) -> Self {
        Fake {
            mode,
            vt11: vec![],
            vl06o: vec![],
            zvt11: vec![],
            vt22: vec![],
            zmdetpc: vec![],
        }
    }
}

fn raw_vt22_bytes() -> Vec<u8> {
    let p: PathBuf = [
        env!("CARGO_MANIFEST_DIR"),
        "tests",
        "fixtures",
        "add_del",
        "real",
        "raw_vt22.txt",
    ]
    .iter()
    .collect();
    std::fs::read(p).unwrap()
}

fn vt11_real() -> Table {
    load_real_in("add_del", "vt11_add_del", "raw_vt11.txt")
}

fn drop_col(mut t: Table, name: &str) -> Table {
    let c = t.col(name).unwrap();
    t.headers.remove(c);
    for r in &mut t.rows {
        r.remove(c);
    }
    t
}

impl AddDelSteps for Fake {
    fn vt11(&mut self, date: &RunDate, variant: &str, layout: &str) -> Result<StepOutput> {
        let (a, b) = date.as_range();
        self.vt11.push((a, b, variant.into(), layout.into()));
        match self.mode {
            Mode::Vt11NoData => Ok(StepOutput::NoData("no shipments".into())),
            Mode::Vt11Fail => Err(anyhow!("vt11 export failed")),
            _ => Ok(StepOutput::Table(vt11_real())),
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
        match self.mode {
            Mode::Vl06oNoData => Ok(StepOutput::NoData("none".into())),
            Mode::Vl06oNoDelivery => {
                let v = load_real_in("add_del", "vl06o", "raw_vl06o.txt");
                let c = v.col("delivery").unwrap();
                let rows = v
                    .rows
                    .iter()
                    .map(|r| {
                        let mut r = r.clone();
                        r[c].clear();
                        r
                    })
                    .collect();
                Ok(StepOutput::Table(Table::new("vl06o", v.headers, rows)))
            }
            _ => Ok(StepOutput::Table(load_real_in(
                "add_del",
                "vl06o",
                "raw_vl06o.txt",
            ))),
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
        let real = load_real_in("add_del", "zvt11", "raw_zvt11.txt");
        match self.mode {
            Mode::Zvt11NoData => Ok(StepOutput::NoData("no data".into())),
            Mode::Zvt11HeaderOnly => {
                Ok(StepOutput::Table(Table::new("zvt11", real.headers, vec![])))
            }
            Mode::Zvt11MissingColumn => Ok(StepOutput::Table(drop_col(real, "plant"))),
            _ => Ok(StepOutput::Table(real)),
        }
    }

    fn vt22_changes(
        &mut self,
        shipments: &[String],
        variant: &str,
        layout: &str,
    ) -> Result<Vt22Output> {
        self.vt22
            .push((shipments.to_vec(), variant.into(), layout.into()));
        match self.mode {
            Mode::Vt22NoData => Ok(Vt22Output::NoData("No changes found".into())),
            Mode::Vt22Fail => Err(anyhow!("vt22 export failed")),
            Mode::Vt22Garbage => Ok(Vt22Output::Raw(b"nothing useful\r\n".to_vec())),
            _ => Ok(Vt22Output::Raw(raw_vt22_bytes())),
        }
    }

    fn zmdetpc_summarised(
        &mut self,
        deliveries: &[String],
        _date: &RunDate,
        variant: &str,
    ) -> Result<StepOutput> {
        self.zmdetpc.push((deliveries.to_vec(), variant.into()));
        let real = load_real_in("add_del", "zmdetpc", "raw_zmdetpc.txt");
        match self.mode {
            Mode::ZmdetpcNoData => Ok(StepOutput::NoData("none".into())),
            Mode::ZmdetpcMissingColumn => Ok(StepOutput::Table(drop_col(real, "child"))),
            _ => Ok(StepOutput::Table(real)),
        }
    }
}

fn ymd(y: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, d).unwrap()
}

fn temp_out(tag: &str) -> OutputSpec {
    let dir = std::env::temp_dir().join(format!("add_del_runner_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    OutputSpec {
        reports_dir: dir,
        today: ymd(2026, 12, 3),
    }
}

fn day() -> RunDate {
    RunDate::single(ymd(2026, 12, 1))
}

fn selection() -> AddDelSelection {
    AddDelSelection {
        vt11_variant: "V_VT11".into(),
        vt11_layout: "L_VT11".into(),
        vl06o_variant: String::new(),
        vl06o_layout: "L_VL06O".into(),
        zvt11_variant: "V_ZVT11".into(),
        zvt11_layout: "L_ZVT11".into(),
        zvt11_days: 100,
        vt22_variant: "V_VT22".into(),
        vt22_layout: "L_VT22".into(),
        zmdetpc_variant: "V_ZMDETPC".into(),
    }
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
        .join("2026-12-03")
        .join("add_del")
        .join(format!("12-01-2026_ADD_DEL_{table}.tsv"))
}

fn read(out: &OutputSpec, table: &str) -> Table {
    let p = out_file(out, &table.to_ascii_uppercase());
    let text = std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    Table::from_tsv(table, &text).unwrap()
}

#[test]
fn happy_path_writes_the_five_tables_equal_to_the_macro() {
    let out = temp_out("happy");
    let mut fake = Fake::new(Mode::Real);
    let s = run_add_del(&mut fake, &day(), &selection(), &out).unwrap();
    assert_eq!(s.outputs.len(), 5);
    assert_eq!(files_under(&out.reports_dir), 5);
    let order: Vec<String> = s
        .outputs
        .iter()
        .map(|p| p.file_name().unwrap().to_string_lossy().to_string())
        .collect();
    assert_eq!(
        order,
        [
            "12-01-2026_ADD_DEL_ZVT11.tsv",
            "12-01-2026_ADD_DEL_VL06O.tsv",
            "12-01-2026_ADD_DEL_VT22.tsv",
            "12-01-2026_ADD_DEL_VT11.tsv",
            "12-01-2026_ADD_DEL_PIVOT.tsv",
        ]
    );
    assert_tables_equal(
        &load_fixture("add_del", "expected_zvt11.tsv"),
        &read(&out, "zvt11"),
    );
    assert_tables_equal(
        &load_fixture("add_del", "expected_vl06o.tsv"),
        &read(&out, "vl06o"),
    );
    assert_tables_equal(
        &load_fixture("add_del", "expected_vt22.tsv"),
        &read(&out, "vt22"),
    );
    // vt11 as exported (canonical names, no `bruh`)
    assert_tables_equal(&vt11_real(), &read(&out, "vt11"));
    // pivot = date / plant / sum of total over the final zvt11
    let pivot = read(&out, "pivot");
    assert_eq!(pivot.headers, ["date", "plant", "total"]);
    assert_tables_equal(
        &add_del::pivot_date_plant_total(&load_fixture("add_del", "expected_zvt11.tsv")).unwrap(),
        &pivot,
    );
    assert_eq!(
        (
            s.shipments,
            s.zvt11_rows,
            s.vl06o_rows,
            s.vt22_rows,
            s.vt11_rows
        ),
        (18, 24, 142, 89, 18)
    );
    assert_eq!(s.zvt11_raw_rows, 68);
    assert_eq!((s.zvt11_shipments, s.zvt11_deliveries), (18, 24));
    assert_eq!(s.without_zmdetpc, 2);
    assert_eq!(s.total, "285");
    assert!(!s.zvt11_empty && !s.vt22_empty);
    assert_eq!(s.export_date, "2026-12-01");
    let _ = std::fs::remove_dir_all(&out.reports_dir);
}

#[test]
fn the_steps_get_the_selection_and_the_right_lists() {
    let out = temp_out("calls");
    let mut fake = Fake::new(Mode::Real);
    run_add_del(&mut fake, &day(), &selection(), &out).unwrap();
    assert_eq!(
        fake.vt11,
        [(
            ymd(2026, 12, 1),
            ymd(2026, 12, 1),
            "V_VT11".into(),
            "L_VT11".into()
        )]
    );
    assert_eq!(fake.vl06o.len(), 1);
    assert_eq!(fake.vl06o[0].0.len(), 18, "all VT11 shipments");
    assert_eq!(
        (fake.vl06o[0].1.as_str(), fake.vl06o[0].2.as_str()),
        ("", "L_VL06O")
    );
    // ZVT11: the distinct VL06O deliveries, +- 100 days around the run date
    let vl = load_real_in("add_del", "vl06o", "raw_vl06o.txt");
    let c = vl.col("delivery").unwrap();
    let distinct: std::collections::BTreeSet<_> = vl.rows.iter().map(|r| r[c].clone()).collect();
    assert_eq!(fake.zvt11.len(), 1);
    assert_eq!(fake.zvt11[0].0.len(), distinct.len());
    assert_eq!(
        fake.zvt11[0].1,
        ymd(2026, 12, 1) - chrono::Duration::days(100)
    );
    assert_eq!(
        fake.zvt11[0].2,
        ymd(2026, 12, 1) + chrono::Duration::days(100)
    );
    assert_eq!(
        (fake.zvt11[0].3.as_str(), fake.zvt11[0].4.as_str()),
        ("V_ZVT11", "L_ZVT11")
    );
    // VT22 and ZMDETPC: the ZVT11 shipments / deliveries
    assert_eq!(fake.vt22.len(), 1);
    assert_eq!(fake.vt22[0].0.len(), 18);
    assert_eq!(
        (fake.vt22[0].1.as_str(), fake.vt22[0].2.as_str()),
        ("V_VT22", "L_VT22")
    );
    assert_eq!(fake.zmdetpc.len(), 1);
    assert_eq!(fake.zmdetpc[0].0.len(), 24);
    assert_eq!(fake.zmdetpc[0].1, "V_ZMDETPC");
    let _ = std::fs::remove_dir_all(&out.reports_dir);
}

#[test]
fn a_range_is_one_run_per_step() {
    let out = temp_out("range");
    let week = RunDate {
        date1: ymd(2026, 11, 22),
        date2: Some(ymd(2026, 11, 28)),
    };
    let mut fake = Fake::new(Mode::Real);
    let s = run_add_del(&mut fake, &week, &selection(), &out).unwrap();
    assert_eq!(fake.vt11.len(), 1);
    assert_eq!(
        (fake.vt11[0].0, fake.vt11[0].1),
        (ymd(2026, 11, 22), ymd(2026, 11, 28))
    );
    assert_eq!(
        fake.zvt11[0].1,
        ymd(2026, 11, 22) - chrono::Duration::days(100)
    );
    assert_eq!(
        fake.zvt11[0].2,
        ymd(2026, 11, 28) + chrono::Duration::days(100)
    );
    assert!(s.outputs[0]
        .file_name()
        .unwrap()
        .to_string_lossy()
        .starts_with("WK_48_"));
    let _ = std::fs::remove_dir_all(&out.reports_dir);
}

fn assert_stops(tag: &str, mode: Mode, no_data: bool, needle: &str) {
    let out = temp_out(tag);
    let mut fake = Fake::new(mode);
    let e = run_add_del(&mut fake, &day(), &selection(), &out).unwrap_err();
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
fn no_data_and_errors_in_vt11_vl06o_zmdetpc_write_nothing() {
    assert_stops("vt11nd", Mode::Vt11NoData, true, "vt11");
    assert_stops("vt11fail", Mode::Vt11Fail, false, "vt11");
    assert_stops("vl06ond", Mode::Vl06oNoData, true, "vl06o");
    assert_stops("vl06odel", Mode::Vl06oNoDelivery, true, "no deliveries");
    assert_stops("zmdetpcnd", Mode::ZmdetpcNoData, true, "zmdetpc");
}

#[test]
fn a_vt22_error_or_unparsable_export_is_hard() {
    assert_stops("vt22fail", Mode::Vt22Fail, false, "vt22");
    assert_stops("vt22bad", Mode::Vt22Garbage, false, "not a VT22 export");
}

#[test]
fn a_missing_column_error_names_it() {
    assert_stops("zvt11col", Mode::Zvt11MissingColumn, false, "plant");
    assert_stops("zmdetpccol", Mode::ZmdetpcMissingColumn, false, "child");
}

#[test]
fn empty_zvt11_gives_header_only_tables_and_skips_vt22_and_zmdetpc() {
    for (tag, mode) in [
        ("z_nodata", Mode::Zvt11NoData),
        ("z_header", Mode::Zvt11HeaderOnly),
    ] {
        let out = temp_out(tag);
        let mut fake = Fake::new(mode);
        let s = run_add_del(&mut fake, &day(), &selection(), &out).unwrap();
        assert!(fake.vt22.is_empty() && fake.zmdetpc.is_empty(), "{tag}");
        assert_eq!(s.outputs.len(), 5, "{tag}");
        assert!(s.zvt11_empty && s.vt22_empty);
        let z = read(&out, "zvt11");
        assert_eq!(
            (z.headers.clone(), z.nrows()),
            (
                add_del::ZVT11_FORMATTED_HEADERS.map(String::from).to_vec(),
                0
            )
        );
        let v = read(&out, "vt22");
        assert_eq!(
            (v.headers.clone(), v.nrows()),
            (add_del::VT22_HEADERS.map(String::from).to_vec(), 0)
        );
        let p = read(&out, "pivot");
        assert_eq!(
            (p.headers.clone(), p.nrows()),
            (vec!["date".to_string(), "plant".into(), "total".into()], 0)
        );
        // vl06o and vt11 are complete
        assert_eq!(read(&out, "vl06o").nrows(), 142);
        assert_eq!(read(&out, "vt11").nrows(), 18);
        let _ = std::fs::remove_dir_all(&out.reports_dir);
    }
}

#[test]
fn empty_vt22_gives_a_header_only_vt22_and_the_rest_is_written() {
    let out = temp_out("vt22nd");
    let mut fake = Fake::new(Mode::Vt22NoData);
    let s = run_add_del(&mut fake, &day(), &selection(), &out).unwrap();
    assert!(s.vt22_empty && !s.zvt11_empty);
    assert_eq!(fake.zmdetpc.len(), 1, "ZMDETPC still runs");
    let v = read(&out, "vt22");
    assert_eq!(
        (v.headers.clone(), v.nrows()),
        (add_del::VT22_HEADERS.map(String::from).to_vec(), 0)
    );
    assert_tables_equal(
        &load_fixture("add_del", "expected_zvt11.tsv"),
        &read(&out, "zvt11"),
    );
    assert_eq!(s.outputs.len(), 5);
    let _ = std::fs::remove_dir_all(&out.reports_dir);
}
