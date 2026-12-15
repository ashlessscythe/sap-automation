//! Runner for the `dispatches` scorecard report (macro rows 25-27), parameterised by a SAP-step
//! seam of its own ([`DispatchesSteps`]); the pure stages are in [`super::dispatches`].
//!
//! Flow: VT11 (variant, layout `button`, column widths optimised so the seal text is complete)
//! for the run date -> expedite / charter split ([`dispatches::build`]) -> outputs.
//!
//! No data / an error / a missing column stops the run and nothing is written.
//!
//! Outputs (TSV, folder `scorecard`):
//! `<reports_dir>\scorecard\<today>\dispatches\<date>_DISPATCHES_{DISPATCHES,COUNTS}.tsv`.
#![allow(dead_code)]

use super::dispatches::{self, DispatchRules};
use super::inv_runner::{log, stage, take, write_outputs};
use super::registry::DISPATCHES;
use super::run::RunDate;
use super::runner::{export_date_label, OutputSpec, StepOutput};
use super::table::Table;
use anyhow::Result;
use std::path::PathBuf;

/// SAP names and filter rules of a `dispatches` run (neutral placeholders; the real names and the
/// site's rules live in the git-ignored `config.toml`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DispatchesSelection {
    pub vt11_variant: String,
    pub vt11_layout: String,
    pub rules: DispatchRules,
}

impl Default for DispatchesSelection {
    fn default() -> Self {
        Self {
            vt11_variant: "VT11_DISPATCHES_VARIANT".to_string(),
            vt11_layout: "VT11_DISPATCHES_LAYOUT".to_string(),
            rules: DispatchRules::default(),
        }
    }
}

/// The one SAP call of `dispatches`.
pub trait DispatchesSteps {
    /// VT11 for the run date with `variant` and `layout`, column widths optimised, loaded with the
    /// `vt11_dispatches` aliases.
    fn vt11(&mut self, date: &RunDate, variant: &str, layout: &str) -> Result<StepOutput>;
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DispatchesSummary {
    /// `dispatches` and `counts` files (plus the workbook for xlsx output).
    pub outputs: Vec<PathBuf>,
    pub export_date: String,
    pub vt11_rows: usize,
    pub dispatches: usize,
    pub expedites: usize,
    pub charters: usize,
}

/// Run `dispatches` for `date` and write the two tables.
pub fn run_dispatches(
    steps: &mut impl DispatchesSteps,
    date: &RunDate,
    sel: &DispatchesSelection,
    out: &OutputSpec,
) -> Result<DispatchesSummary> {
    let rep = DISPATCHES.name;
    let vt11 = take(
        rep,
        "vt11",
        steps.vt11(date, &sel.vt11_variant, &sel.vt11_layout),
        &dispatches::REQUIRED,
    )?;
    log(rep, &format!("vt11: {} rows", vt11.nrows()));
    let t = stage(rep, "filter", dispatches::build(&vt11, &sel.rules))?;
    log(
        rep,
        &format!(
            "{} dispatches ({} expedites, {} charters)",
            t.dispatches.nrows(),
            t.expedites,
            t.charters
        ),
    );
    let tables: Vec<(&str, &Table)> = vec![("dispatches", &t.dispatches), ("counts", &t.counts)];
    let outputs = stage(rep, "save", write_outputs(&DISPATCHES, out, date, &tables))?;
    for p in &outputs {
        log(rep, &format!("wrote {}", p.display()));
    }
    debug_assert_eq!(super::registry::tables(rep).len(), tables.len());
    Ok(DispatchesSummary {
        outputs,
        export_date: export_date_label(date),
        vt11_rows: vt11.nrows(),
        dispatches: t.dispatches.nrows(),
        expedites: t.expedites,
        charters: t.charters,
    })
}
