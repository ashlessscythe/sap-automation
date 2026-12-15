//! Runner for the `pallets` scorecard report. It reuses the `k2xx` SAP seam ([`K2xxSteps`]) and
//! selection ([`K2xxSelection`], with its own config section `[abc.pallets]`); the pure stages are
//! in [`super::pallets`].
//!
//! Flow: VT11 (variant + layout) -> VL06O for the shipments (layout) -> one row per delivery, `date`
//! from ZVT11 -> ZVT11 Closed for the deliveries (written as exported) -> ZMDETPC summarised ->
//! merge (plain rules) -> pivot plant / sum of `total` -> outputs.
//!
//! Error semantics are those of `k2xx`: no data / error / empty VT11, VL06O or ZMDETPC stops the
//! run and nothing is written; an empty ZVT11 list does not stop it (header-only `zvt11`, every
//! `date` is `-`, warning).
//!
//! Outputs (TSV, `registry::output_path`, folder `scorecard`), in the macro's sheet order:
//! `<reports_dir>\scorecard\<today>\pallets\<date>_PALLETS_{VL06O,PIVOT,VT11,ZVT11}.tsv`.
#![allow(dead_code)]

use super::inv;
use super::inv_runner::{
    count_without_zmdetpc, log, no_data, shipment_list, stage, take, write_outputs,
};
use super::k2xx;
use super::k2xx_runner::{K2xxSelection, K2xxSteps, K2xxSummary};
use super::pallets;
use super::registry::PALLETS;
use super::run::RunDate;
use super::runner::{export_date_label, OutputSpec, StepOutput};
use super::table::Table;
use anyhow::{Context, Result};

/// Run `pallets` for `date` and write the four tables.
pub fn run_pallets(
    steps: &mut impl K2xxSteps,
    date: &RunDate,
    sel: &K2xxSelection,
    out: &OutputSpec,
) -> Result<K2xxSummary> {
    let rep = PALLETS.name;
    let vt11 = take(
        rep,
        "vt11",
        steps.vt11(
            date,
            &sel.vt11_variant,
            &sel.vt11_layout,
            sel.monday_include_sunday,
        ),
        &["shipment_number"],
    )?;
    let shipments = stage(rep, "vt11 shipments", shipment_list(&vt11))?;
    if shipments.is_empty() {
        return Err(no_data("vt11", "no shipments"));
    }
    log(rep, &format!("{} shipments", shipments.len()));

    let mut vl06o = take(
        rep,
        "vl06o",
        steps.vl06o_by_shipments(&shipments, &sel.vl06o_variant, &sel.vl06o_layout),
        &["delivery", "plant"],
    )?;
    // the deliveries are needed before the `date` column exists: one row per delivery first
    let deliveries = {
        let mut probe = vl06o.clone();
        probe.reset_selection();
        match inv::delivery_values(&probe) {
            Ok(d) => d,
            Err(_) => return Err(no_data("vl06o", "no deliveries")),
        }
    };
    log(rep, &format!("{} deliveries", deliveries.len()));

    // ZVT11 Closed: an empty list does not stop the run
    let (from, to) = k2xx::zvt11_window(date, sel.zvt11_days);
    let zv_out = steps
        .zvt11_closed(&deliveries, from, to, &sel.zvt11_variant, &sel.zvt11_layout)
        .with_context(|| format!("{rep} step 'zvt11' failed"))?;
    let zvt11 = match zv_out {
        StepOutput::Table(t) if !t.is_empty_import() && t.nrows() > 0 => t,
        StepOutput::Table(_) | StepOutput::NoData(_) => {
            log(
                rep,
                "WARNING: ZVT11 Closed returned no data; continuing, zvt11 is header-only and every vl06o date is '-'",
            );
            k2xx::empty_zvt11()
        }
    };
    if zvt11.nrows() > 0 {
        for c in ["delivery", "shipment_number", "shipment_end_date"] {
            stage(rep, "zvt11 columns", zvt11.col(c))?;
        }
    }
    stage(
        rep,
        "vl06o date",
        pallets::prepare_vl06o(&mut vl06o, &zvt11),
    )?;

    let zmdetpc = take(
        rep,
        "zmdetpc",
        steps.zmdetpc_summarised(&deliveries, date, &sel.zmdetpc_variant),
        &["delivery", "pallet", "child"],
    )?;
    let without = stage(
        rep,
        "zmdetpc coverage",
        count_without_zmdetpc(&vl06o, &zmdetpc),
    )?;
    if without > 0 {
        log(
            rep,
            &format!("{without} deliveries have no ZMDETPC row (total stays blank)"),
        );
    }
    let merged = stage(rep, "merge", k2xx::merge_zmdetpc(&vl06o, &zmdetpc))?;
    let total = stage(rep, "total", k2xx::total_sum(&merged))?;
    let pivot = stage(rep, "pivot", k2xx::pivot_plant_total(&merged))?;

    let tables: Vec<(&str, &Table)> = vec![
        ("vl06o", &merged),
        ("pivot", &pivot),
        ("vt11", &vt11),
        ("zvt11", &zvt11),
    ];
    let outputs = stage(rep, "save", write_outputs(&PALLETS, out, date, &tables))?;
    for p in &outputs {
        log(rep, &format!("wrote {}", p.display()));
    }
    debug_assert_eq!(super::registry::tables(rep).len(), tables.len());
    Ok(K2xxSummary {
        outputs,
        export_date: export_date_label(date),
        shipments: shipments.len(),
        deliveries: deliveries.len(),
        zvt11_rows: zvt11.nrows(),
        zmdetpc_rows: zmdetpc.nrows(),
        without_zmdetpc: without,
        vl06o_rows: merged.nrows(),
        pivot_rows: pivot.nrows(),
        total: format!("{total}"),
    })
}
