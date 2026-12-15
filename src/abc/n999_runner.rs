//! Runner for the `n999` scorecard report (macro rows 29-31), parameterised by a SAP-step seam of
//! its own ([`N999Steps`]); the pure stages are in [`super::n999`].
//!
//! Flow: LX03 (variant, layout; no date: the list is the current bin status) -> drop the rows with a
//! text bin -> pivot plant x storage type -> outputs. The run date only names the files.
//!
//! "No data" from SAP means there are no error bins: the report is then written header-only (and a
//! line says so), like an empty ZVT11 list elsewhere. A step error or a missing column stops the
//! run and nothing is written.
//!
//! Outputs (TSV, folder `scorecard`): `<reports_dir>\scorecard\<today>\n999\<date>_N999_{LX03,PIVOT}.tsv`.
#![allow(dead_code)]

use super::inv_runner::{log, stage, take, write_outputs};
use super::n999;
use super::registry::N999;
use super::run::RunDate;
use super::runner::{export_date_label, OutputSpec, StepOutput};
use super::table::Table;
use anyhow::{Context, Result};
use std::path::PathBuf;

/// SAP names of an `n999` run (neutral placeholders; real names in the git-ignored config).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct N999Selection {
    pub lx03_variant: String,
    pub lx03_layout: String,
    /// Drop the rows whose `storage_bin` is text (`NOT-IN-BIN`), like the macro's filter
    /// (`[abc.n999] drop_text_bins`, default `true`).
    pub drop_text_bins: bool,
}

impl Default for N999Selection {
    fn default() -> Self {
        Self {
            lx03_variant: "LX03_N999_VARIANT".to_string(),
            lx03_layout: "LX03_N999_LAYOUT".to_string(),
            drop_text_bins: true,
        }
    }
}

/// The one SAP call of `n999`.
pub trait N999Steps {
    /// LX03 with `variant` and `layout` (empty layout = none), loaded with the `lx03` aliases.
    fn lx03(&mut self, variant: &str, layout: &str) -> Result<StepOutput>;
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct N999Summary {
    /// `lx03` and `pivot` files (plus the workbook for xlsx output).
    pub outputs: Vec<PathBuf>,
    pub export_date: String,
    pub lx03_rows: usize,
    pub pivot_rows: usize,
    /// SAP reported no data (no error bins).
    pub empty: bool,
}

/// Run `n999` for `date` and write the two tables.
pub fn run_n999(
    steps: &mut impl N999Steps,
    date: &RunDate,
    sel: &N999Selection,
    out: &OutputSpec,
) -> Result<N999Summary> {
    let rep = N999.name;
    let out_step = steps
        .lx03(&sel.lx03_variant, &sel.lx03_layout)
        .with_context(|| format!("{rep} step 'lx03' failed"))?;
    let (lx03, empty) = match out_step {
        StepOutput::NoData(msg) => {
            log(
                rep,
                &format!("no data ({msg}): no error bins, tables are header-only"),
            );
            (n999::empty_lx03(), true)
        }
        StepOutput::Table(t) if t.is_empty_import() || t.nrows() == 0 => {
            log(rep, "empty list: no error bins, tables are header-only");
            (n999::empty_lx03(), true)
        }
        other => (take(rep, "lx03", Ok(other), &n999::REQUIRED)?, false),
    };
    log(rep, &format!("lx03: {} rows", lx03.nrows()));
    let lx03 = if sel.drop_text_bins {
        let kept = stage(rep, "bin filter", n999::drop_text_bins(&lx03))?;
        log(
            rep,
            &format!("{} rows with a numeric or blank bin", kept.nrows()),
        );
        kept
    } else {
        lx03
    };
    let pivot = stage(rep, "pivot", n999::pivot(&lx03))?;

    let tables: Vec<(&str, &Table)> = vec![("lx03", &lx03), ("pivot", &pivot)];
    let outputs = stage(rep, "save", write_outputs(&N999, out, date, &tables))?;
    for p in &outputs {
        log(rep, &format!("wrote {}", p.display()));
    }
    debug_assert_eq!(super::registry::tables(rep).len(), tables.len());
    Ok(N999Summary {
        outputs,
        export_date: export_date_label(date),
        lx03_rows: lx03.nrows(),
        pivot_rows: pivot.nrows(),
        empty,
    })
}
