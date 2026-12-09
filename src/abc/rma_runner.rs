//! Runner for the `rma` report (spec 5.14, macro rows 114-120), parameterised by a SAP-step seam
//! of its own ([`RmaSteps`]). The pure stages are in [`super::rma`].
//!
//! Flow: VT11 (variant, NO layout; date selection by [`Vt11DateField`]) -> shipments -> VL06O item
//! view for them (layout) -> distinct deliveries -> ZVT11 Closed for the deliveries (window +-
//! `zvt11_days` around the run date) -> [`rma::format_zvt11`] -> [`rma::prepare_vl06o`] (one row
//! per delivery, `date` first) -> ZMDETPC summarised for the deliveries -> plain merge into
//! `vl06o` -> long pivot -> outputs.
//!
//! Error semantics: no data, a step error, a missing required column or an empty list in VT11,
//! VL06O or ZMDETPC stops the run and nothing is written. An empty ZVT11 list does NOT stop it (as
//! in `add_del`): a warning is logged, `zvt11` is header-only and every `vl06o` date is `x`. A
//! ZVT11 step error or a non-empty list without its columns stops the run.
//!
//! Outputs (TSV, `registry::output_path`, folder `ABC`), in this order:
//! `<reports_dir>\ABC\<today>\rma\<date>_RMA_{ZVT11,VL06O,VT11,PIVOT}.tsv`.
//!
//! Canonical columns each step must deliver:
//! * vt11 (loader key `vt11_rma`): `shipment_number`
//! * vl06o: `delivery`, `name_of_the_shipto_party`, `plant`
//! * zvt11 (non-empty list): the 7 raw columns of [`super::add_del_runner::ZVT11_REQUIRED`]
//! * zmdetpc: `delivery`, `pallet`, `child`
#![allow(dead_code)]

use super::add_del_runner::ZVT11_REQUIRED;
use super::inv;
use super::inv_runner::{
    count_without_zmdetpc, log, no_data, shipment_list, stage, take, write_outputs,
};
use super::k2xx;
use super::registry::RMA;
use super::rma;
use super::run::RunDate;
use super::runner::{export_date_label, OutputSpec, StepOutput};
use super::table::Table;
use anyhow::{anyhow, Context, Result};
use chrono::NaiveDate;
use std::path::PathBuf;

/// Which VT11 date the run date is typed into (`[abc.rma] date_field`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Vt11DateField {
    /// Actual shipment end (`K_DATEN`), as every other report.
    #[default]
    ActualEnd,
    /// Creation date (`K_ERDAT`); no actual-end date is left in the selection.
    Created,
}

impl Vt11DateField {
    /// `"actual_end"` or `"created"` (exact, surrounding blanks ignored).
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim() {
            "actual_end" => Some(Self::ActualEnd),
            "created" => Some(Self::Created),
            _ => None,
        }
    }
}

/// Names of the SAP variants/layouts an `rma` run uses (resolved by the caller; neutral
/// placeholder defaults, the real names live in the git-ignored `config.toml`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RmaSelection {
    pub date_field: Vt11DateField,
    pub vt11_variant: String,
    /// VL06O variant; empty = none.
    pub vl06o_variant: String,
    pub vl06o_layout: String,
    pub zvt11_variant: String,
    pub zvt11_layout: String,
    /// Days on either side of the run date for ZVT11 Closed.
    pub zvt11_days: i64,
    pub zmdetpc_variant: String,
}

impl Default for RmaSelection {
    fn default() -> Self {
        Self {
            date_field: Vt11DateField::ActualEnd,
            vt11_variant: "VT11_RMA_VARIANT".to_string(),
            vl06o_variant: String::new(),
            vl06o_layout: "VL06O_RMA_LAYOUT".to_string(),
            zvt11_variant: "ZVT11_RMA_VARIANT".to_string(),
            zvt11_layout: "ZVT11_RMA_LAYOUT".to_string(),
            zvt11_days: k2xx::ZVT11_WINDOW_DAYS,
            zmdetpc_variant: "ZMDETPC_VARIANT".to_string(),
        }
    }
}

/// One method per SAP call of `rma`. Inputs are plain, distinct, blank-free lists.
pub trait RmaSteps {
    /// VT11 for the run date (range for week runs) with `variant`, no layout, selected by
    /// `date_field`. Loaded with the `vt11_rma` aliases.
    fn vt11(
        &mut self,
        date: &RunDate,
        variant: &str,
        date_field: Vt11DateField,
    ) -> Result<StepOutput>;
    /// VL06O (item view) for the shipments with `variant` (empty = none) and `layout`.
    fn vl06o_by_shipments(
        &mut self,
        shipments: &[String],
        variant: &str,
        layout: &str,
    ) -> Result<StepOutput>;
    /// ZVT11 Closed for the deliveries, selection dates `from`..`to`.
    fn zvt11_closed(
        &mut self,
        deliveries: &[String],
        from: NaiveDate,
        to: NaiveDate,
        variant: &str,
        layout: &str,
    ) -> Result<StepOutput>;
    /// ZMDETPC summarised for the deliveries and the run date with `variant`.
    fn zmdetpc_summarised(
        &mut self,
        deliveries: &[String],
        date: &RunDate,
        variant: &str,
    ) -> Result<StepOutput>;
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RmaSummary {
    /// `zvt11`, `vl06o`, `vt11`, `pivot` files (plus the workbook for xlsx output).
    pub outputs: Vec<PathBuf>,
    pub export_date: String,
    pub shipments: usize,
    /// Distinct deliveries of VL06O (sent to ZVT11 and ZMDETPC).
    pub deliveries: usize,
    /// Rows of the raw ZVT11 export.
    pub zvt11_raw_rows: usize,
    pub zmdetpc_rows: usize,
    /// Deliveries without a ZMDETPC row (their `total` stays blank).
    pub without_zmdetpc: usize,
    /// `vl06o` rows whose delivery is not in ZVT11 (`date` = `x`).
    pub without_date: usize,
    pub zvt11_rows: usize,
    pub vl06o_rows: usize,
    pub vt11_rows: usize,
    pub pivot_rows: usize,
    /// Sum of `total` over the merged `vl06o` (= sum of the pivot).
    pub total: String,
    /// ZVT11 returned no data.
    pub zvt11_empty: bool,
}

/// Error naming the missing required columns of the ZVT11 list.
fn require_zvt11(t: &Table) -> Result<()> {
    let missing: Vec<&str> = ZVT11_REQUIRED
        .iter()
        .copied()
        .filter(|c| t.col(c).is_err())
        .collect();
    if missing.is_empty() {
        Ok(())
    } else {
        Err(anyhow!(
            "missing column(s) {} (found: {})",
            missing.join(", "),
            t.headers.join(", ")
        ))
    }
}

/// Run `rma` for `date` and write the four tables.
pub fn run_rma(
    steps: &mut impl RmaSteps,
    date: &RunDate,
    sel: &RmaSelection,
    out: &OutputSpec,
) -> Result<RmaSummary> {
    let rep = RMA.name;

    // row 114: VT11
    let vt11 = take(
        rep,
        "vt11",
        steps.vt11(date, &sel.vt11_variant, sel.date_field),
        &["shipment_number"],
    )?;
    let shipments = stage(rep, "vt11 shipments", shipment_list(&vt11))?;
    if shipments.is_empty() {
        return Err(no_data("vt11", "no shipments"));
    }
    log(rep, &format!("{} shipments", shipments.len()));

    // row 115: VL06O
    let mut vl06o = take(
        rep,
        "vl06o",
        steps.vl06o_by_shipments(&shipments, &sel.vl06o_variant, &sel.vl06o_layout),
        &["delivery", "name_of_the_shipto_party", "plant"],
    )?;
    let deliveries = match inv::delivery_values(&vl06o) {
        Ok(d) => d,
        Err(_) => return Err(no_data("vl06o", "no deliveries")),
    };
    log(rep, &format!("{} deliveries", deliveries.len()));

    // rows 116-117: ZVT11 Closed + format. An empty list does not stop the run.
    let (from, to) = k2xx::zvt11_window(date, sel.zvt11_days);
    let zv_out = steps
        .zvt11_closed(&deliveries, from, to, &sel.zvt11_variant, &sel.zvt11_layout)
        .with_context(|| format!("{rep} step 'zvt11' failed"))?;
    let (zvt11, zvt11_raw_rows) = match zv_out {
        StepOutput::Table(raw) if !raw.is_empty_import() && raw.nrows() > 0 => {
            stage(rep, "zvt11 columns", require_zvt11(&raw))?;
            log(rep, &format!("zvt11: {} rows", raw.nrows()));
            let z = stage(rep, "zvt11 format", rma::format_zvt11(&raw))?;
            (z, raw.nrows())
        }
        StepOutput::Table(_) | StepOutput::NoData(_) => {
            log(
                rep,
                "WARNING: ZVT11 Closed returned no data; continuing, zvt11 is header-only and every vl06o date is 'x'",
            );
            (rma::empty_zvt11(), 0)
        }
    };

    // row 118: `date` into vl06o
    stage(rep, "vl06o date", rma::prepare_vl06o(&mut vl06o, &zvt11))?;
    let without_date = {
        let c = stage(rep, "vl06o date", vl06o.col("date"))?;
        vl06o
            .rows
            .iter()
            .filter(|r| r[c] == rma::NOT_FOUND_DATE)
            .count()
    };
    if without_date > 0 && zvt11_raw_rows > 0 {
        log(
            rep,
            &format!("{without_date} deliveries are not in ZVT11 (date 'x')"),
        );
    }

    // row 119: ZMDETPC + merge
    let zmdetpc = take(
        rep,
        "zmdetpc",
        steps.zmdetpc_summarised(&deliveries, date, &sel.zmdetpc_variant),
        &["delivery", "pallet", "child"],
    )?;
    let without_zmdetpc = stage(
        rep,
        "zmdetpc coverage",
        count_without_zmdetpc(&vl06o, &zmdetpc),
    )?;
    if without_zmdetpc > 0 {
        log(
            rep,
            &format!("{without_zmdetpc} deliveries have no ZMDETPC row (total stays blank)"),
        );
    }
    let merged = stage(rep, "merge", k2xx::merge_zmdetpc(&vl06o, &zmdetpc))?;
    let total = stage(rep, "total", k2xx::total_sum(&merged))?;
    let pivot = stage(rep, "pivot", rma::pivot(&merged))?;

    // row 120: save (only now, so a failed run leaves no output)
    let tables: Vec<(&str, &Table)> = vec![
        ("zvt11", &zvt11),
        ("vl06o", &merged),
        ("vt11", &vt11),
        ("pivot", &pivot),
    ];
    let outputs = stage(rep, "save", write_outputs(&RMA, out, date, &tables))?;
    for p in &outputs {
        log(rep, &format!("wrote {}", p.display()));
    }
    debug_assert_eq!(super::registry::tables(rep).len(), tables.len());
    Ok(RmaSummary {
        outputs,
        export_date: export_date_label(date),
        shipments: shipments.len(),
        deliveries: deliveries.len(),
        zvt11_raw_rows,
        zmdetpc_rows: zmdetpc.nrows(),
        without_zmdetpc,
        without_date,
        zvt11_rows: zvt11.nrows(),
        vl06o_rows: merged.nrows(),
        vt11_rows: vt11.nrows(),
        pivot_rows: pivot.nrows(),
        total: inv::fmt_num(total),
        zvt11_empty: zvt11_raw_rows == 0,
    })
}
