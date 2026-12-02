//! Runner for `inb_tsp` (spec 5.9; owner decisions in `docs/private/inb_tsp_notes.md`),
//! parameterised by a SAP-step seam of its own ([`InbTspSteps`]). The pure stages (the native
//! port of the external `inb_rs` tool) are in [`super::inb_tsp`].
//!
//! Flow: ZMDESNR user-activity INFORMATION list (tab 7, `radP_USER`; ONE SAP run for the whole run
//! date, a single day or a range) -> `orig` (the export) -> `filtered` (parent / plant / storage
//! location filters, sort, dedup) -> wide pivot created_on x plant.
//!
//! Error semantics are those of the other reports: a SAP no-data, a step error, a missing
//! required column or an export without any data row (header-only / empty) stops the run and
//! nothing is written. An EMPTY `filtered` after filtering is a valid result (header-only tables).
//!
//! Outputs (TSV, `registry::output_path`, folder `ABC`):
//! `<reports_dir>\ABC\<today>\inb_tsp\<date>_INB_TSP_{ORIG,FILTERED,PIVOT}.tsv`.
#![allow(dead_code)]

use super::inb_tsp::{self, InbTspRules, REQUIRED as STAGE_REQUIRED};
use super::inv_runner::write_outputs;
use super::registry::{self, INB_TSP};
use super::run::RunDate;
use super::runner::{NoDataError, OutputSpec, StepOutput};
use super::table::Table;
use crate::zmdesnr_activity::LayoutChoice;
use anyhow::{anyhow, Context, Result};
use std::path::PathBuf;

/// Default SAP variant of the report (neutral placeholder, overridden by config).
pub const DEFAULT_VARIANT: &str = "ZMDESNR_INB_TSP_VARIANT";

/// Columns the stages read besides [`STAGE_REQUIRED`].
const EXTRA_REQUIRED: [&str; 2] = ["parent_serial_number", "storage_location"];

/// The one SAP call of `inb_tsp`.
pub trait InbTspSteps {
    /// ZMDESNR user-activity information list (tab 7, radial Information) for `date`
    /// (`date.as_range()` = `S_DATE` low / high, one SAP run for a single day and for a range
    /// alike) with `variant`; `layout` is either the columns applied on the fly (never saved; a
    /// `""` entry is the column with a blank title) or a saved SAP layout selected by name.
    /// Returns the loaded export (canonical headers,
    /// `raw::load_export_canonical("inb_tsp", ..)`) or no-data.
    fn user_activity_information(
        &mut self,
        date: &RunDate,
        variant: &str,
        layout: &LayoutChoice,
    ) -> Result<StepOutput>;
}

/// Config-resolved values of a run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InbTspSelection {
    pub variant: String,
    /// `OnTheFly(columns of [layouts.ZMDESNR.u_activity])` (default) or `Saved(name)` (`layout`).
    pub layout: LayoutChoice,
    pub rules: InbTspRules,
}

impl Default for InbTspSelection {
    fn default() -> Self {
        Self {
            variant: DEFAULT_VARIANT.to_string(),
            layout: LayoutChoice::default(),
            rules: InbTspRules::default(),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InbTspSummary {
    /// `orig`, `filtered`, `pivot` files (plus the workbook when xlsx output is on).
    pub outputs: Vec<PathBuf>,
    /// Data rows of the export.
    pub raw_rows: usize,
    /// How the column set was chosen (`LayoutChoice::describe`).
    pub layout: String,
    pub orig_rows: usize,
    pub filtered_rows: usize,
    pub pivot_rows: usize,
    /// Plant columns of the pivot.
    pub plants: usize,
}

fn log(msg: &str) {
    println!("[inb_tsp] {msg}");
}

fn no_data(step: &str, message: &str) -> anyhow::Error {
    NoDataError {
        step: step.to_string(),
        message: message.to_string(),
    }
    .into()
}

/// Data rows = rows with a non-blank `lm_serial_number`.
fn data_rows(t: &Table) -> Result<usize> {
    let c = t.col("lm_serial_number")?;
    Ok(t.rows.iter().filter(|r| !r[c].trim().is_empty()).count())
}

/// Run `inb_tsp` for `date` (single day or range, one SAP run) and write the three tables.
pub fn run_inb_tsp(
    steps: &mut impl InbTspSteps,
    date: &RunDate,
    sel: &InbTspSelection,
    out: &OutputSpec,
) -> Result<InbTspSummary> {
    let step = "user_activity";
    let raw = match steps
        .user_activity_information(date, &sel.variant, &sel.layout)
        .context("inb_tsp step 'user_activity' failed")?
    {
        StepOutput::Table(t) => t,
        StepOutput::NoData(m) => return Err(no_data(step, &m)),
    };
    let missing: Vec<&str> = STAGE_REQUIRED
        .iter()
        .chain(EXTRA_REQUIRED.iter())
        .copied()
        .filter(|c| raw.col(c).is_err())
        .collect();
    if !missing.is_empty() {
        return Err(anyhow!(
            "inb_tsp step '{step}': missing column(s) {} (found: {})",
            missing.join(", "),
            raw.headers.join(", ")
        ));
    }
    let raw_rows = data_rows(&raw)?;
    if raw_rows == 0 {
        return Err(no_data(step, "the export has no data rows"));
    }
    log(&format!(
        "{step}: {raw_rows} rows (layout: {})",
        sel.layout.describe()
    ));

    let t = inb_tsp::build_tables(raw, &sel.rules).context("inb_tsp stages")?;
    log(&format!(
        "orig {} / filtered {} / pivot {} rows",
        t.orig.nrows(),
        t.filtered.nrows(),
        t.pivot.nrows()
    ));
    if t.filtered.nrows() == 0 {
        log("note: nothing left after filtering, header-only tables are written");
    }

    let tables: Vec<(&str, &Table)> = vec![
        ("orig", &t.orig),
        ("filtered", &t.filtered),
        ("pivot", &t.pivot),
    ];
    let outputs = write_outputs(&INB_TSP, out, date, &tables).context("inb_tsp step 'save'")?;
    for p in &outputs {
        log(&format!("wrote {}", p.display()));
    }
    debug_assert_eq!(registry::tables("inb_tsp").len(), tables.len());
    Ok(InbTspSummary {
        outputs,
        raw_rows,
        layout: sel.layout.describe(),
        orig_rows: t.orig.nrows(),
        filtered_rows: t.filtered.nrows(),
        pivot_rows: t.pivot.nrows(),
        plants: t.pivot.headers.len().saturating_sub(1),
    })
}
