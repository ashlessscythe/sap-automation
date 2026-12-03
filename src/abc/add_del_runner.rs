//! Runner for the `add_del` report (spec 5.18; owner decisions in
//! `docs/private/add_del_notes.md`), parameterised by a SAP-step seam of its own
//! ([`AddDelSteps`]). The pure stages are in [`super::add_del`].
//!
//! Flow (macro rows 131-141, only the checked ones): VT11 (variant + layout, NO
//! `monday_include_sunday`) -> shipments -> VL06O item view for them (layout `pallets`-style, kept
//! as exported, NOT deduped) -> distinct deliveries -> ZVT11 Closed for the deliveries (window
//! +- `zvt11_days` around the run date) -> VT22 change documents for the ZVT11 shipments ->
//! ZMDETPC summarised for the ZVT11 deliveries -> [`add_del::build_zvt11`] /
//! [`add_del::build_vt22`] -> long pivot `date` / `plant` / sum of `total` -> outputs.
//!
//! Error semantics:
//! * VT11 / VL06O / ZMDETPC: no data, a step error, a missing required column or an empty list
//!   stops the run and nothing is written (outputs are written only after the last step).
//! * ZVT11 with no data (or an empty list) does NOT stop the run (as in `k2xx`): a warning is
//!   logged, VT22 and ZMDETPC are skipped (there is nothing to send), and the run writes
//!   header-only `zvt11`, `vt22` and `pivot` tables next to the complete `vl06o` and `vt11`.
//! * VT22 with no changes does NOT stop the run either (owner prefers the rest of the report): a
//!   warning is logged and `vt22` is header-only. A VT22 step error or an unparsable export is a
//!   hard error (nothing written).
//!
//! Outputs (TSV, `registry::output_path`, folder `ABC`), in this order:
//! `<reports_dir>\ABC\<today>\add_del\<date>_ADD_DEL_{ZVT11,VL06O,VT22,VT11,PIVOT}.tsv`.
//!
//! Canonical columns each step must deliver (a missing one stops the run naming it):
//! * vt11 (loader key `vt11_add_del`): `shipment_number`
//! * vl06o: `delivery`
//! * zvt11 (non-empty list): the 7 raw columns `date`, `trailer_number`, `shipment_number`,
//!   `delivery`, `plant`, `ship_tofrom_name`, `shipment_end_date`
//! * zmdetpc: `delivery`, `pallet`, `child`
//! * vt22: raw bytes, parsed by [`add_del::parse_vt22`] (a bad layout is an error there)
#![allow(dead_code)]

use super::add_del;
use super::inv;
use super::inv_runner::{
    count_without_zmdetpc, log, no_data, shipment_list, stage, take, write_outputs,
};
use super::registry::ADD_DEL;
use super::run::RunDate;
use super::runner::{export_date_label, OutputSpec, StepOutput};
use super::table::Table;
use anyhow::{anyhow, Context, Result};
use chrono::NaiveDate;
use std::path::PathBuf;

/// Result of the VT22 step: the raw export bytes (parsed by [`add_del::build_vt22`]) or no data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Vt22Output {
    /// Text-with-tabs export, as saved by SAP.
    Raw(Vec<u8>),
    /// SAP reported that there are no changes.
    NoData(String),
}

/// Names of the SAP variants/layouts an `add_del` run uses (resolved by the caller; neutral
/// placeholder defaults, the real names live in the git-ignored `config.toml`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddDelSelection {
    pub vt11_variant: String,
    pub vt11_layout: String,
    /// VL06O variant; empty = none.
    pub vl06o_variant: String,
    pub vl06o_layout: String,
    pub zvt11_variant: String,
    pub zvt11_layout: String,
    /// Days on either side of the run date for ZVT11 Closed.
    pub zvt11_days: i64,
    pub vt22_variant: String,
    pub vt22_layout: String,
    pub zmdetpc_variant: String,
}

impl Default for AddDelSelection {
    fn default() -> Self {
        Self {
            vt11_variant: "VT11_ADD_DEL_VARIANT".to_string(),
            vt11_layout: "VT11_ADD_DEL_LAYOUT".to_string(),
            vl06o_variant: String::new(),
            vl06o_layout: "VL06O_ADD_DEL_LAYOUT".to_string(),
            zvt11_variant: "ZVT11_ADD_DEL_VARIANT".to_string(),
            zvt11_layout: "ZVT11_ADD_DEL_LAYOUT".to_string(),
            zvt11_days: add_del::ZVT11_WINDOW_DAYS,
            vt22_variant: "VT22_ADD_DEL_VARIANT".to_string(),
            vt22_layout: "VT22_ADD_DEL_LAYOUT".to_string(),
            zmdetpc_variant: "ZMDETPC_VARIANT".to_string(),
        }
    }
}

/// One method per SAP call of `add_del`. Inputs are plain, distinct, blank-free lists.
pub trait AddDelSteps {
    /// VT11 for the run date (range for week runs) with `variant` and `layout`; no
    /// `monday_include_sunday`. Loaded with the `vt11_add_del` aliases.
    fn vt11(&mut self, date: &RunDate, variant: &str, layout: &str) -> Result<StepOutput>;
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
    /// VT22 change documents of the shipments (overall transportation status), raw export.
    fn vt22_changes(
        &mut self,
        shipments: &[String],
        variant: &str,
        layout: &str,
    ) -> Result<Vt22Output>;
    /// ZMDETPC summarised for the deliveries and the run date with `variant`.
    fn zmdetpc_summarised(
        &mut self,
        deliveries: &[String],
        date: &RunDate,
        variant: &str,
    ) -> Result<StepOutput>;
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AddDelSummary {
    /// `zvt11`, `vl06o`, `vt22`, `vt11`, `pivot` files (plus the workbook for xlsx output).
    pub outputs: Vec<PathBuf>,
    pub export_date: String,
    pub shipments: usize,
    /// Distinct deliveries of VL06O (sent to ZVT11).
    pub deliveries: usize,
    /// Rows of the raw ZVT11 export.
    pub zvt11_raw_rows: usize,
    /// Distinct ZVT11 shipments (sent to VT22) / deliveries (sent to ZMDETPC).
    pub zvt11_shipments: usize,
    pub zvt11_deliveries: usize,
    pub zmdetpc_rows: usize,
    /// Final `zvt11` rows without a ZMDETPC row (merge cells stay blank).
    pub without_zmdetpc: usize,
    pub zvt11_rows: usize,
    pub vl06o_rows: usize,
    pub vt22_rows: usize,
    pub vt11_rows: usize,
    pub pivot_rows: usize,
    /// Sum of `total` over the final `zvt11` (= sum of the pivot).
    pub total: String,
    /// ZVT11 returned no data (VT22 / ZMDETPC skipped).
    pub zvt11_empty: bool,
    /// VT22 returned no changes (or was skipped).
    pub vt22_empty: bool,
}

/// Error naming the missing required columns of a step's table.
fn require(step: &str, t: &Table, cols: &[&str]) -> Result<()> {
    let missing: Vec<&str> = cols.iter().copied().filter(|c| t.col(c).is_err()).collect();
    if missing.is_empty() {
        Ok(())
    } else {
        Err(anyhow!(
            "add_del step '{step}': missing column(s) {} (found: {})",
            missing.join(", "),
            t.headers.join(", ")
        ))
    }
}

fn empty_vt22() -> Table {
    Table::new(
        "vt22",
        add_del::VT22_HEADERS
            .iter()
            .map(|s| s.to_string())
            .collect(),
        Vec::new(),
    )
}

/// Raw ZVT11 columns the stages read.
pub const ZVT11_REQUIRED: [&str; 7] = [
    "date",
    "trailer_number",
    "shipment_number",
    "delivery",
    "plant",
    "ship_tofrom_name",
    "shipment_end_date",
];

/// Run `add_del` for `date` and write the five tables.
pub fn run_add_del(
    steps: &mut impl AddDelSteps,
    date: &RunDate,
    sel: &AddDelSelection,
    out: &OutputSpec,
) -> Result<AddDelSummary> {
    let rep = ADD_DEL.name;

    // row 131: VT11
    let vt11 = take(
        rep,
        "vt11",
        steps.vt11(date, &sel.vt11_variant, &sel.vt11_layout),
        &["shipment_number"],
    )?;
    let shipments = stage(rep, "vt11 shipments", shipment_list(&vt11))?;
    if shipments.is_empty() {
        return Err(no_data("vt11", "no shipments"));
    }
    log(rep, &format!("{} shipments", shipments.len()));

    // row 134: VL06O, kept as exported
    let vl06o = take(
        rep,
        "vl06o",
        steps.vl06o_by_shipments(&shipments, &sel.vl06o_variant, &sel.vl06o_layout),
        &["delivery"],
    )?;
    let deliveries = match inv::delivery_values(&vl06o) {
        Ok(d) => d,
        Err(_) => return Err(no_data("vl06o", "no deliveries")),
    };
    log(rep, &format!("{} deliveries", deliveries.len()));

    // row 135: ZVT11 Closed. An empty list does not stop the run (header-only zvt11).
    let (from, to) = add_del::zvt11_window(date, sel.zvt11_days);
    let zv_out = steps
        .zvt11_closed(&deliveries, from, to, &sel.zvt11_variant, &sel.zvt11_layout)
        .with_context(|| format!("{rep} step 'zvt11' failed"))?;
    let raw_zvt11 = match zv_out {
        StepOutput::Table(t) if !t.is_empty_import() && t.nrows() > 0 => Some(t),
        StepOutput::Table(_) | StepOutput::NoData(_) => None,
    };

    let (zvt11, vt22, zmdetpc_rows, without, zvt11_raw_rows, z_ship, z_del, vt22_empty);
    match raw_zvt11 {
        None => {
            log(
                rep,
                "WARNING: ZVT11 Closed returned no data; continuing, VT22 and ZMDETPC are skipped and zvt11, vt22 and pivot are header-only",
            );
            zvt11 = add_del::empty_zvt11();
            vt22 = empty_vt22();
            zmdetpc_rows = 0;
            without = 0;
            zvt11_raw_rows = 0;
            z_ship = 0;
            z_del = 0;
            vt22_empty = true;
        }
        Some(raw) => {
            stage(
                rep,
                "zvt11 columns",
                require("zvt11", &raw, &ZVT11_REQUIRED),
            )?;
            log(rep, &format!("zvt11: {} rows", raw.nrows()));
            zvt11_raw_rows = raw.nrows();
            let z_shipments = stage(rep, "zvt11 shipments", add_del::shipment_values(&raw))?;
            let z_deliveries = match inv::delivery_values(&raw) {
                Ok(d) => d,
                Err(_) => return Err(no_data("zvt11", "no deliveries")),
            };
            z_ship = z_shipments.len();
            z_del = z_deliveries.len();

            // row 137: VT22. No changes does not stop the run (header-only vt22).
            if z_shipments.is_empty() {
                log(rep, "WARNING: the ZVT11 list has no shipment numbers; VT22 skipped, vt22 is header-only");
                vt22 = empty_vt22();
                vt22_empty = true;
            } else {
                let o = steps
                    .vt22_changes(&z_shipments, &sel.vt22_variant, &sel.vt22_layout)
                    .with_context(|| format!("{rep} step 'vt22' failed"))?;
                match o {
                    Vt22Output::NoData(m) => {
                        log(
                            rep,
                            &format!("WARNING: VT22 returned no changes ({m}); continuing, vt22 is header-only"),
                        );
                        vt22 = empty_vt22();
                        vt22_empty = true;
                    }
                    Vt22Output::Raw(bytes) => {
                        vt22 = stage(rep, "vt22", add_del::build_vt22(&bytes))?;
                        vt22_empty = vt22.nrows() == 0;
                        log(rep, &format!("vt22: {} records", vt22.nrows()));
                        if vt22_empty {
                            log(
                                rep,
                                "WARNING: the VT22 export has no records; vt22 is header-only",
                            );
                        }
                    }
                }
            }

            // row 139: ZMDETPC for the ZVT11 deliveries
            let zmdetpc = take(
                rep,
                "zmdetpc",
                steps.zmdetpc_summarised(&z_deliveries, date, &sel.zmdetpc_variant),
                &["delivery", "pallet", "child"],
            )?;
            zmdetpc_rows = zmdetpc.nrows();
            // row 136 + 139: format, merge, pallets rule
            let built = stage(rep, "zvt11 build", add_del::build_zvt11(&raw, &zmdetpc))?;
            without = stage(
                rep,
                "zmdetpc coverage",
                count_without_zmdetpc(&built, &zmdetpc),
            )?;
            if without > 0 {
                log(
                    rep,
                    &format!(
                        "{without} zvt11 deliveries have no ZMDETPC row (merge cells stay blank)"
                    ),
                );
            }
            zvt11 = built;
        }
    }

    let total = stage(rep, "total", add_del::total_sum(&zvt11))?;
    let pivot = stage(rep, "pivot", add_del::pivot_date_plant_total(&zvt11))?;

    // row 141: save (only now, so a failed run leaves no output)
    let tables: Vec<(&str, &Table)> = vec![
        ("zvt11", &zvt11),
        ("vl06o", &vl06o),
        ("vt22", &vt22),
        ("vt11", &vt11),
        ("pivot", &pivot),
    ];
    let outputs = stage(rep, "save", write_outputs(&ADD_DEL, out, date, &tables))?;
    for p in &outputs {
        log(rep, &format!("wrote {}", p.display()));
    }
    debug_assert_eq!(super::registry::tables(rep).len(), tables.len());
    Ok(AddDelSummary {
        outputs,
        export_date: export_date_label(date),
        shipments: shipments.len(),
        deliveries: deliveries.len(),
        zvt11_raw_rows,
        zvt11_shipments: z_ship,
        zvt11_deliveries: z_del,
        zmdetpc_rows,
        without_zmdetpc: without,
        zvt11_rows: zvt11.nrows(),
        vl06o_rows: vl06o.nrows(),
        vt22_rows: vt22.nrows(),
        vt11_rows: vt11.nrows(),
        pivot_rows: pivot.nrows(),
        total: inv::fmt_num(total),
        zvt11_empty: zvt11_raw_rows == 0,
        vt22_empty,
    })
}
