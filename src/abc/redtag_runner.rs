//! Runner for `redtag` (spec 5.15), parameterised by a SAP-step seam of its own
//! ([`RedtagSteps`]). The pure stages are in [`super::redtag`].
//!
//! Flow: ZMDESNR user-activity report (ONE SAP run for the whole run date, a single day or a
//! range) -> `zmdesnr` (dedup, filter, sort) -> long pivot created_on x plant.
//!
//! Error semantics are those of the other reports: a SAP no-data, a step error, a missing column
//! or an export without any data row (header-only, or only the `*` totals row) stops the run and
//! nothing is written. Rows exported but none passing the filter is a valid result (header-only
//! tables).
//!
//! Outputs (TSV, `registry::output_path`, folder `ABC`):
//! `<reports_dir>\ABC\<today>\redtag\<date>_REDTAG_{ZMDESNR,PIVOT}.tsv`.
//!
//! Canonical columns the step must deliver (a missing one stops the run naming it): `serial_`,
//! `status`, `created_on`, `plant`, `created_by`, `palletized`.
#![allow(dead_code)]

use super::inv_runner::write_outputs;
use super::redtag::{self, RedtagRules};
use super::registry::{self, REDTAG};
use super::run::RunDate;
use super::runner::{NoDataError, OutputSpec, StepOutput};
use super::table::Table;
use anyhow::{anyhow, Context, Result};
use std::path::PathBuf;

/// Default SAP variant of the report (neutral placeholder, overridden by config).
pub const DEFAULT_VARIANT: &str = "ZMDESNR_REDTAG_VARIANT";

/// Columns every export must have.
const REQUIRED: [&str; 6] = [
    "serial_",
    "status",
    "created_on",
    "plant",
    "created_by",
    "palletized",
];

/// The one SAP call of `redtag`.
pub trait RedtagSteps {
    /// ZMDESNR user-activity report (tab 7) for `date` (`date.as_range()` = `S_ERDAT1` low /
    /// high, one SAP run for a single day and for a range alike) with `variant`; `layout_columns`
    /// are applied on the fly (never saved). Returns the loaded export (canonical headers,
    /// `raw::load_export_canonical("redtag", ..)`) or no-data.
    fn redtag_report(
        &mut self,
        date: &RunDate,
        variant: &str,
        layout_columns: &[String],
    ) -> Result<StepOutput>;
}

/// Config-resolved values of a run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RedtagSelection {
    pub variant: String,
    /// Display names of the on-the-fly layout (`[layouts.ZMDESNR.rtg]`).
    pub layout_columns: Vec<String>,
    pub rules: RedtagRules,
}

impl Default for RedtagSelection {
    fn default() -> Self {
        Self {
            variant: DEFAULT_VARIANT.to_string(),
            layout_columns: Vec::new(),
            rules: RedtagRules::default(),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RedtagSummary {
    /// `zmdesnr`, `pivot` files (plus the workbook when xlsx output is on).
    pub outputs: Vec<PathBuf>,
    /// Data rows of the export (the `*` totals row not counted).
    pub raw_rows: usize,
    pub zmdesnr_rows: usize,
    pub pivot_rows: usize,
    /// Distinct plants of `zmdesnr` (blank counts as one).
    pub plants: usize,
}

fn log(msg: &str) {
    println!("[redtag] {msg}");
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

/// Run `redtag` for `date` (single day or range, one SAP run) and write the two tables.
pub fn run_redtag(
    steps: &mut impl RedtagSteps,
    date: &RunDate,
    sel: &RedtagSelection,
    out: &OutputSpec,
) -> Result<RedtagSummary> {
    if sel.rules.created_by.is_empty() {
        return Err(anyhow!("redtag: the created_by user list is empty"));
    }
    let step = "user_activity";
    let raw = match steps
        .redtag_report(date, &sel.variant, &sel.layout_columns)
        .context("redtag step 'user_activity' failed")?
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
            "redtag step '{step}': missing column(s) {} (found: {})",
            missing.join(", "),
            raw.headers.join(", ")
        ));
    }
    let raw_rows = data_rows(&raw)?;
    if raw_rows == 0 {
        return Err(no_data(step, "the export has no data rows"));
    }
    log(&format!("{step}: {raw_rows} rows"));

    let t = redtag::build_tables(raw, &sel.rules).context("redtag stages")?;
    log(&format!(
        "zmdesnr {} / pivot {} rows",
        t.zmdesnr.nrows(),
        t.pivot.nrows()
    ));
    if t.zmdesnr.nrows() == 0 {
        log("note: nothing left after filtering, header-only tables are written");
    }

    let pc = t.zmdesnr.col("plant")?;
    let mut plants: Vec<&str> = t.zmdesnr.rows.iter().map(|r| r[pc].as_str()).collect();
    plants.sort_unstable();
    plants.dedup();

    let tables: Vec<(&str, &Table)> = vec![("zmdesnr", &t.zmdesnr), ("pivot", &t.pivot)];
    let outputs = write_outputs(&REDTAG, out, date, &tables).context("redtag step 'save'")?;
    for p in &outputs {
        log(&format!("wrote {}", p.display()));
    }
    debug_assert_eq!(registry::tables("redtag").len(), tables.len());
    Ok(RedtagSummary {
        outputs,
        raw_rows,
        zmdesnr_rows: t.zmdesnr.nrows(),
        pivot_rows: t.pivot.nrows(),
        plants: plants.len(),
    })
}
