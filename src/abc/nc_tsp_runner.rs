//! Runner for `nc_tsp` (spec 5.8, 9.4; owner decisions D-1..D-7 in `docs/private/nc_tsp_notes.md`),
//! parameterised by a SAP-step seam of its own ([`NcTspSteps`]). The pure stages are in
//! [`super::nc_tsp`].
//!
//! Flow: ZMDESNR user-activity report (ONE SAP run for the whole run date, a single day or a
//! range, D-1) -> `orig` (filter a) -> `tsp` (filter b) -> `main` (first row of every bin
//! removed) -> long pivot created_on x plant.
//!
//! Error semantics are those of the other reports: a SAP no-data, a step error or an export
//! without any data row (header-only, or only the `*` totals row) stops the run and nothing is
//! written. An EMPTY `tsp` / `main` after filtering is a valid result (header-only tables).
//!
//! Outputs (TSV, `registry::output_path`, folder `ABC`):
//! `<reports_dir>\ABC\<today>\nc_tsp\<date>_NC_TSP_{ORIG,TSP,MAIN,PIVOT}.tsv`.
//!
//! Canonical columns the step must deliver (a missing one stops the run naming it): `serial_`,
//! `pallet`, `parent_serial_number`, `status`, `storage_bin`, `created_on`, `plant`,
//! `warehouse_number`, `container`.
#![allow(dead_code)]

use super::inv_runner::write_outputs;
use super::nc_tsp::{self, NcTspRules};
use super::registry::{self, NC_TSP};
use super::run::RunDate;
use super::runner::{NoDataError, OutputSpec, StepOutput};
use super::table::Table;
use anyhow::{anyhow, Context, Result};
use std::path::PathBuf;

/// Default SAP variant of the report (neutral placeholder, overridden by config).
pub const DEFAULT_VARIANT: &str = "ZMDESNR_NC_TSP_VARIANT";

/// Columns every export must have.
const REQUIRED: [&str; 9] = [
    "serial_",
    "pallet",
    "parent_serial_number",
    "status",
    "storage_bin",
    "created_on",
    "plant",
    "warehouse_number",
    "container",
];

/// The one SAP call of `nc_tsp`.
pub trait NcTspSteps {
    /// ZMDESNR user-activity report (tab 7) for `date` (`date.as_range()` = `S_ERDAT1` low /
    /// high, one SAP run for a single day and for a range alike) with `variant`; `layout_columns`
    /// are applied on the fly (never saved). Returns the loaded export (canonical headers,
    /// `raw::load_export_canonical("nc_tsp", ..)`) or no-data.
    fn user_activity_report(
        &mut self,
        date: &RunDate,
        variant: &str,
        layout_columns: &[String],
    ) -> Result<StepOutput>;
}

/// Config-resolved values of a run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NcTspSelection {
    pub variant: String,
    /// Display names of the on-the-fly layout (`[layouts.ZMDESNR.nc_mp]`).
    pub layout_columns: Vec<String>,
    pub rules: NcTspRules,
}

impl Default for NcTspSelection {
    fn default() -> Self {
        Self {
            variant: DEFAULT_VARIANT.to_string(),
            layout_columns: Vec::new(),
            rules: NcTspRules::default(),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NcTspSummary {
    /// `orig`, `tsp`, `main`, `pivot` files (plus the workbook when xlsx output is on).
    pub outputs: Vec<PathBuf>,
    /// Data rows of the export (the `*` totals row not counted).
    pub raw_rows: usize,
    pub orig_rows: usize,
    pub tsp_rows: usize,
    pub main_rows: usize,
    pub pivot_rows: usize,
    /// Distinct plants of `main` (blank counts as one).
    pub plants: usize,
}

fn log(msg: &str) {
    println!("[nc_tsp] {msg}");
}

fn no_data(step: &str, message: &str) -> anyhow::Error {
    NoDataError {
        step: step.to_string(),
        message: message.to_string(),
    }
    .into()
}

/// Data rows = rows with a non-blank `serial_` (the `*` totals row has none).
fn data_rows(t: &Table) -> Result<usize> {
    let c = t.col("serial_")?;
    Ok(t.rows.iter().filter(|r| !r[c].trim().is_empty()).count())
}

/// Run `nc_tsp` for `date` (single day or range, one SAP run) and write the four tables.
pub fn run_nc_tsp(
    steps: &mut impl NcTspSteps,
    date: &RunDate,
    sel: &NcTspSelection,
    out: &OutputSpec,
) -> Result<NcTspSummary> {
    let step = "user_activity";
    let raw = match steps
        .user_activity_report(date, &sel.variant, &sel.layout_columns)
        .context("nc_tsp step 'user_activity' failed")?
    {
        StepOutput::Table(t) => t,
        StepOutput::NoData(m) => return Err(no_data(step, &m)),
    };
    let missing: Vec<&str> = REQUIRED
        .iter()
        .copied()
        .filter(|c| raw.col(c).is_err())
        .collect();
    if !missing.is_empty() {
        return Err(anyhow!(
            "nc_tsp step '{step}': missing column(s) {} (found: {})",
            missing.join(", "),
            raw.headers.join(", ")
        ));
    }
    let raw_rows = data_rows(&raw)?;
    if raw_rows == 0 {
        return Err(no_data(step, "the export has no data rows"));
    }
    log(&format!("{step}: {raw_rows} rows"));

    let t = nc_tsp::build_tables(raw, &sel.rules).context("nc_tsp stages")?;
    log(&format!(
        "orig {} / tsp {} / main {} / pivot {} rows",
        t.orig.nrows(),
        t.tsp.nrows(),
        t.main.nrows(),
        t.pivot.nrows()
    ));
    if t.tsp.nrows() == 0 || t.main.nrows() == 0 {
        log("note: nothing left after filtering, header-only tables are written");
    }

    let pc = t.main.col("plant")?;
    let mut plants: Vec<&str> = t.main.rows.iter().map(|r| r[pc].as_str()).collect();
    plants.sort_unstable();
    plants.dedup();

    let tables: Vec<(&str, &Table)> = vec![
        ("orig", &t.orig),
        ("tsp", &t.tsp),
        ("main", &t.main),
        ("pivot", &t.pivot),
    ];
    let outputs = write_outputs(&NC_TSP, out, date, &tables).context("nc_tsp step 'save'")?;
    for p in &outputs {
        log(&format!("wrote {}", p.display()));
    }
    debug_assert_eq!(registry::tables("nc_tsp").len(), tables.len());
    Ok(NcTspSummary {
        outputs,
        raw_rows,
        orig_rows: t.orig.nrows(),
        tsp_rows: t.tsp.nrows(),
        main_rows: t.main.nrows(),
        pivot_rows: t.pivot.nrows(),
        plants: plants.len(),
    })
}
