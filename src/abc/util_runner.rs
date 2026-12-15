//! Runner for the `util` scorecard report (macro rows 49-55), parameterised by a SAP-step seam of
//! its own ([`UtilSteps`]); the pure stages are in [`super::util`].
//!
//! Flow: for each configured LX04 variant, read the capacity overview off the screen and keep the
//! row of the configured storage type -> one `summary` table (`variant`, `occupied`, `empty`,
//! `usage`, `load`). LX04 shows the CURRENT state: the run date only names the files.
//!
//! Any no-data, step error, missing column or missing storage type row stops the run and nothing
//! is written. Output (TSV, folder `scorecard`):
//! `<reports_dir>\scorecard\<today>\util\<date>_UTIL_SUMMARY.tsv`.
#![allow(dead_code)]

use super::inv_runner::{log, stage, take, write_outputs};
use super::registry::UTIL;
use super::run::RunDate;
use super::runner::{export_date_label, OutputSpec, StepOutput};
use super::table::Table;
use super::util;
use anyhow::{anyhow, Result};
use std::path::PathBuf;

/// SAP names of a `util` run (neutral placeholders; real names in the git-ignored config).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UtilSelection {
    pub variants: Vec<String>,
    /// Storage type whose row is the summary row.
    pub storage_type: String,
}

impl Default for UtilSelection {
    fn default() -> Self {
        Self {
            variants: vec!["LX04_VARIANT_1".to_string()],
            storage_type: "ST01".to_string(),
        }
    }
}

/// The one SAP call of `util`.
pub trait UtilSteps {
    /// LX04 with `variant`; the overview rows as a table with the [`util::SCREEN_HEADERS`] columns.
    fn lx04(&mut self, variant: &str) -> Result<StepOutput>;
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UtilSummary {
    /// The `summary` file (plus the workbook for xlsx output).
    pub outputs: Vec<PathBuf>,
    pub export_date: String,
    pub variants: usize,
}

/// Run `util` for `date` and write the summary.
pub fn run_util(
    steps: &mut impl UtilSteps,
    date: &RunDate,
    sel: &UtilSelection,
    out: &OutputSpec,
) -> Result<UtilSummary> {
    let rep = UTIL.name;
    if sel.variants.is_empty() {
        return Err(anyhow!(
            "util: no variants configured ([abc.util] variants)"
        ));
    }
    let mut rows: Vec<Vec<String>> = Vec::new();
    for v in &sel.variants {
        let step = format!("lx04 {v}");
        let screen = take(
            rep,
            &step,
            steps.lx04(v),
            &["typ", "occupied", "empty", "usage", "load"],
        )?;
        let row = stage(rep, &step, util::summary_row(v, &screen, &sel.storage_type))?;
        log(
            rep,
            &format!(
                "{v}: occupied {}, empty {}, usage {}, load {}",
                row[1], row[2], row[3], row[4]
            ),
        );
        rows.push(row);
    }
    let summary = util::summary_table(rows);
    let tables: Vec<(&str, &Table)> = vec![("summary", &summary)];
    let outputs = stage(rep, "save", write_outputs(&UTIL, out, date, &tables))?;
    for p in &outputs {
        log(rep, &format!("wrote {}", p.display()));
    }
    debug_assert_eq!(super::registry::tables(rep).len(), tables.len());
    Ok(UtilSummary {
        outputs,
        export_date: export_date_label(date),
        variants: sel.variants.len(),
    })
}
