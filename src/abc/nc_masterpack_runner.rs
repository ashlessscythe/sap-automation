//! Runner for `nc_masterpack` (spec 5.17; macro rows 144-153), parameterised by a SAP-step seam
//! of its own ([`NcMasterpackSteps`]). The pure stages are in [`super::nc_masterpack`].
//!
//! Flow: the ZMDESNR user-activity report (tab 7, radial Report, layout `nc_mp` on the fly) three
//! times for the run date (a range is ONE SAP run per variant): variant `tsp`, `ash`, `pal` ->
//! `tsp`, `pal`, `ash` tables plus a long `pivot` (created_on x plant, count of `serial_`, `ash` rows with `stat_2` = PAL).
//!
//! All-or-nothing: a SAP no-data, a step error, an export without any data row or a missing
//! column in ANY of the three exports stops the run before anything is written. A table that is
//! empty AFTER filtering is valid (header-only file).
//!
//! Outputs (TSV, `registry::output_path`, folder `ABC`):
//! `<reports_dir>\ABC\<today>\nc_masterpack\<date>_NC_MASTERPACK_{TSP,PAL,ASH}.tsv`.
#![allow(dead_code)]

use super::inv_runner::write_outputs;
use super::nc_masterpack::{self, NcMasterpackRules};
use super::registry::{self, NC_MASTERPACK};
use super::run::RunDate;
use super::runner::{NoDataError, OutputSpec, StepOutput};
use super::table::Table;
use anyhow::{anyhow, Context, Result};
use std::path::PathBuf;

/// Default SAP variants of the three exports (neutral placeholders, overridden by config).
pub const DEFAULT_TSP_VARIANT: &str = "ZMDESNR_NC_MP_TSP_VARIANT";
pub const DEFAULT_ASH_VARIANT: &str = "ZMDESNR_NC_MP_ASH_VARIANT";
pub const DEFAULT_PAL_VARIANT: &str = "ZMDESNR_NC_MP_PAL_VARIANT";

/// Columns of the `tsp` / `ash` exports (`filter_main`) and of the `pal` export (`filter_pal` +
/// the `ash` lookups, which also use `serial_`).
const REQUIRED_MAIN: [&str; 9] = [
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
const REQUIRED_PAL: [&str; 3] = ["serial_", "status", "warehouse_number"];

/// The SAP call of `nc_masterpack` (made once per variant).
pub trait NcMasterpackSteps {
    /// ZMDESNR user-activity report (tab 7) for `date` (`date.as_range()` = `S_ERDAT1` low /
    /// high) with `variant`; `layout_columns` are applied on the fly (never saved). Returns the
    /// loaded export (canonical headers, `raw::load_export_canonical("nc_masterpack", ..)`) or
    /// no-data.
    fn masterpack_report(
        &mut self,
        date: &RunDate,
        variant: &str,
        layout_columns: &[String],
    ) -> Result<StepOutput>;
}

/// Config-resolved values of a run.
#[derive(Debug, Clone, PartialEq)]
pub struct NcMasterpackSelection {
    pub tsp_variant: String,
    pub ash_variant: String,
    pub pal_variant: String,
    /// Display names of the on-the-fly layout (`[layouts.ZMDESNR.nc_mp]`).
    pub layout_columns: Vec<String>,
    pub rules: NcMasterpackRules,
}

impl Default for NcMasterpackSelection {
    fn default() -> Self {
        Self {
            tsp_variant: DEFAULT_TSP_VARIANT.to_string(),
            ash_variant: DEFAULT_ASH_VARIANT.to_string(),
            pal_variant: DEFAULT_PAL_VARIANT.to_string(),
            layout_columns: Vec::new(),
            rules: NcMasterpackRules::default(),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NcMasterpackSummary {
    /// `tsp`, `pal`, `ash`, `pivot` files (plus the workbook when xlsx output is on).
    pub outputs: Vec<PathBuf>,
    /// Data rows of the three exports (the `*` totals row not counted).
    pub raw_tsp_rows: usize,
    pub raw_ash_rows: usize,
    pub raw_pal_rows: usize,
    pub tsp_rows: usize,
    pub pal_rows: usize,
    pub ash_rows: usize,
    pub pivot_rows: usize,
}

fn log(msg: &str) {
    println!("[nc_masterpack] {msg}");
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

/// One export: SAP call, no-data / column / empty checks. Returns the table and its data rows.
fn fetch(
    steps: &mut impl NcMasterpackSteps,
    step: &str,
    date: &RunDate,
    variant: &str,
    layout_columns: &[String],
    required: &[&str],
) -> Result<(Table, usize)> {
    let raw = match steps
        .masterpack_report(date, variant, layout_columns)
        .with_context(|| format!("nc_masterpack step '{step}' failed"))?
    {
        StepOutput::Table(t) => t,
        StepOutput::NoData(m) => return Err(no_data(step, &m)),
    };
    let missing: Vec<&str> = required
        .iter()
        .copied()
        .filter(|c| raw.col(c).is_err())
        .collect();
    if !missing.is_empty() {
        return Err(anyhow!(
            "nc_masterpack step '{step}': missing column(s) {} (found: {})",
            missing.join(", "),
            raw.headers.join(", ")
        ));
    }
    let rows = data_rows(&raw)?;
    if rows == 0 {
        return Err(no_data(step, "the export has no data rows"));
    }
    log(&format!("{step}: {rows} rows"));
    Ok((raw, rows))
}

/// Run `nc_masterpack` for `date` (single day or range, one SAP run per variant) and write the
/// three tables. Nothing is written unless all three exports are usable.
pub fn run_nc_masterpack(
    steps: &mut impl NcMasterpackSteps,
    date: &RunDate,
    sel: &NcMasterpackSelection,
    out: &OutputSpec,
) -> Result<NcMasterpackSummary> {
    let cols = &sel.layout_columns;
    let (raw_tsp, n_tsp) = fetch(
        steps,
        "tsp_export",
        date,
        &sel.tsp_variant,
        cols,
        &REQUIRED_MAIN,
    )?;
    let (raw_ash, n_ash) = fetch(
        steps,
        "ash_export",
        date,
        &sel.ash_variant,
        cols,
        &REQUIRED_MAIN,
    )?;
    let (raw_pal, n_pal) = fetch(
        steps,
        "pal_export",
        date,
        &sel.pal_variant,
        cols,
        &REQUIRED_PAL,
    )?;

    let t = nc_masterpack::build_tables(&raw_tsp, &raw_ash, &raw_pal, &sel.rules)
        .context("nc_masterpack stages")?;
    log(&format!(
        "tsp {} / pal {} / ash {} rows",
        t.tsp.nrows(),
        t.pal.nrows(),
        t.ash.nrows()
    ));
    if t.tsp.nrows() == 0 || t.pal.nrows() == 0 || t.ash.nrows() == 0 {
        log("note: a table is empty after filtering, header-only files are written");
    }

    let tables: Vec<(&str, &Table)> = vec![
        ("tsp", &t.tsp),
        ("pal", &t.pal),
        ("ash", &t.ash),
        ("pivot", &t.pivot),
    ];
    let outputs =
        write_outputs(&NC_MASTERPACK, out, date, &tables).context("nc_masterpack step 'save'")?;
    for p in &outputs {
        log(&format!("wrote {}", p.display()));
    }
    debug_assert_eq!(registry::tables("nc_masterpack").len(), tables.len());
    Ok(NcMasterpackSummary {
        outputs,
        raw_tsp_rows: n_tsp,
        raw_ash_rows: n_ash,
        raw_pal_rows: n_pal,
        tsp_rows: t.tsp.nrows(),
        pal_rows: t.pal.nrows(),
        ash_rows: t.ash.nrows(),
        pivot_rows: t.pivot.nrows(),
    })
}
