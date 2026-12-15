//! Caller layer of the headless runner: resolves the effective settings (CLI > config > default)
//! and runs a report by name against a live SAP session. The resolver and the message helpers
//! are pure and unit tested; [`run_report`] is deliberately thin (it cannot be tested offline).
//!
//! Optional config section (all keys optional), read from the raw `config.toml`:
//! ```toml
//! [abc.mustgo]
//! vt11_variant = "VT11_XDOCK_VARIANT"
//! zmdesnr_variant = "ZMDESNR_MUSTGO_VARIANT"
//! zmdesnr_layout = "ZMDESNR_MUSTGO_LAYOUT"
//! lt23_layout = "LT23_MUSTGO_LAYOUT"
//! lt23_create_layout = false      # true: create the layout from the spec column list when missing
//! warehouse = "WH01"
//! delete_exports = true
//! ignore_display_error = true
//!
//! [abc.k2xx]
//! vt11_variant = "VT11_K2XX_VARIANT"
//! vt11_layout = "VT11_LAYOUT"
//! monday_include_sunday = true    # a Monday run date makes VT11 start on the Sunday
//! vl06o_variant = ""              # optional; empty = no variant
//! vl06o_layout = "VL06O_K2XX_LAYOUT"
//! zvt11_variant = "ZVT11_K2XX_VARIANT"
//! zvt11_layout = "ZVT11_K2XX_LAYOUT"
//! zvt11_days = 100                # ZVT11 Closed dates = run date -/+ this many days
//! zmdetpc_variant = "ZMDETPC_VARIANT"
//!
//! [abc.relabel]                      # needs the k2xx output of the same run (same date, today's folder)
//! zmdesnr_variant = "ZMDESNR_RELABEL_VARIANT"   # used by both ZMDESNR calls (by deliveries, by serial / History)
//! zmdesnr_layout = "ZMDESNR_RELABEL_LAYOUT"
//! label_plant = "PL55"               # plant of the label rows
//! alias_plant = "AL55"               # label_plant rows of an alias customer count as this plant
//! alias_customers = ["ALIAS_A*", "ALIAS_B*", "ALIAS_C*"]
//! # 2 labels per row; 4 only for rows matching a [[abc.relabel.four_label_rules]] block (keys customer, plant, container), see CONFIG.md
//! delete_exports = true
//! ignore_display_error = true
//!
//! [abc.repack]                      # needs the k2xx and the relabel output of the same run (same date, today's folder)
//! zmdesnr_variant = "ZMDESNR_REPACK_VARIANT"    # used by both ZMDESNR calls (by deliveries excluding parents, by serial / History)
//! zmdesnr_layout = "ZMDESNR_REPACK_LAYOUT"
//! label_plant = "PL55"               # same keys and defaults as [abc.relabel]
//! alias_plant = "AL55"
//! alias_customers = ["ALIAS_A*", "ALIAS_B*", "ALIAS_C*"]
//! history_warehouse = "WH01"         # History rows of this warehouse number (and status UNP) are kept
//! delete_exports = true
//! ignore_display_error = true
//!
//! [abc.nc_tsp]                       # needs [layouts.ZMDESNR.nc_mp] (column titles, built on the fly, never saved)
//! variant = "ZMDESNR_NC_TSP_VARIANT"
//! status = "TSP"                     # rows with this status are kept
//! warehouse = "E01"                  # warehouse number of the kept rows
//! excluded_containers = ["KC*"]      # container patterns (* and ?) dropped by the first filter
//!
//! [abc.redtag]                       # needs [layouts.ZMDESNR.rtg] (column titles, built on the fly, never saved)
//! variant = "ZMDESNR_REDTAG_VARIANT"
//! status = "ASH"                     # rows with this status (and blank palletized) are kept
//! created_by = ["USER01", "USER02"]  # REQUIRED, no default: rows created by these users are kept
//!
//! [abc.rma]                          # VT11 -> VL06O -> ZVT11 Closed -> ZMDETPC (placeholders; real names only in config.toml)
//! date_field = "actual_end"          # VT11 date selection: "actual_end" (default) or "created"; anything else is an error
//! vt11_variant = "VT11_RMA_VARIANT"
//! vl06o_variant = ""                 # optional; empty = no variant
//! vl06o_layout = "VL06O_RMA_LAYOUT"
//! zvt11_variant = "ZVT11_RMA_VARIANT"
//! zvt11_layout = "ZVT11_RMA_LAYOUT"
//! zvt11_days = 100                   # ZVT11 Closed dates = run date -/+ this many days
//! zmdetpc_variant = "ZMDETPC_VARIANT"
//!
//! [abc.nc_masterpack]                # needs [layouts.ZMDESNR.nc_mp]; three ZMDESNR exports (one SAP run per variant), tables tsp / pal / ash / pivot (ash rows with stat_2 = PAL)
//! tsp_variant = "ZMDESNR_NC_MP_TSP_VARIANT"
//! ash_variant = "ZMDESNR_NC_MP_ASH_VARIANT"
//! pal_variant = "ZMDESNR_NC_MP_PAL_VARIANT"
//! warehouse = "E01"                  # warehouse number of the kept rows
//! excluded_plants = ["PL90"]         # plants dropped (wildcards * and ?, case-insensitive)
//! excluded_containers = ["KC*"]      # container patterns dropped
//! min_gross_weight = 60              # gross weight must be greater than this (integer or decimal)
//!
//! [abc.inb_tsp]                      # layout = "SAVED" selects a saved SAP layout by name; without it needs [layouts.ZMDESNR.u_activity] (column titles, "" = blank title, "Storage Bin" twice = both SAP columns; built on the fly, never saved)
//! variant = "ZMDESNR_INB_TSP_VARIANT"
//! exclude_plants = ["PL90"]          # plants dropped entirely (case-insensitive)
//! ignore_bins = ["XA-", "XB-"]       # bin PREFIXES that are never deduplicated
//! storage_locations = [4, 11]        # kept storage locations
//! dedup_seconds = 60
//! drop_nonblank_parent = true        # keep only rows with a blank parent serial
//!
//! [abc.add_del]                     # variants and layouts of the add_del report (placeholders below; real names only in config.toml)
//! vt11_variant = "VT11_ADD_DEL_VARIANT"
//! vt11_layout = "VT11_ADD_DEL_LAYOUT"
//! vl06o_variant = ""              # optional; empty = no variant
//! vl06o_layout = "VL06O_ADD_DEL_LAYOUT"
//! zvt11_variant = "ZVT11_ADD_DEL_VARIANT"
//! zvt11_layout = "ZVT11_ADD_DEL_LAYOUT"
//! zvt11_days = 100                # ZVT11 Closed dates = run date -/+ this many days
//! vt22_variant = "VT22_ADD_DEL_VARIANT"
//! vt22_layout = "VT22_ADD_DEL_LAYOUT"
//! zmdetpc_variant = "ZMDETPC_VARIANT"
//!
//! [abc.misc]                         # vt11_variant = "VT11_MISC_VARIANT", vt11_layout, vl06o_layout = "VL06O_INV_LAYOUT"
//! ship_point_marker = "PLACEHOLDER_SP"  # shipping points containing this text are replaced by the ship-to "(...)"
//!
//! [abc.toyota]                       # same keys as [abc.xdock]; only the defaults differ
//! vt11_variant = "VT11_TOYOTA_VARIANT"        # (vt11_layout, vl06o_layout, zmdetpc_variant: as xdock)
//!
//! [abc.xdock]
//! vt11_variant = "VT11_XDOCK_VARIANT"
//! vt11_layout = "VT11_LAYOUT"
//! vl06o_layout = "VL06O_XDOCK_LAYOUT"
//! zmdetpc_variant = "ZMDETPC_VARIANT"   # from the toyota row of the spec; check the variant exists
//! delete_exports = true
//! ignore_display_error = true
//! date_range_buffer = 3           # any [abc.<report>]: days added each side of the run date range of
//!                                 # every tcode; unset = 3 for ZMDETPC on a week (WK<n>), else 0
//! ```
//! `reports_dir` and `date_format` come from `--reports-dir`/`--date-format`, else `[global]`.
#![allow(dead_code)]

use super::adapters::{MustgoSapConfig, RealSapSteps};
use super::add_del_runner::{run_add_del, AddDelSelection, AddDelSummary};
use super::dispatches::{self, DispatchRules, RuleGroup};
use super::dispatches_runner::{run_dispatches, DispatchesSelection, DispatchesSummary};
use super::inb_tsp::InbTspRules;
use super::inb_tsp_runner::{run_inb_tsp, InbTspSelection, InbTspSummary};
use super::inv_runner::{run_misc, run_toyota, run_xdock, InvSelection, InvSummary};
use super::k2xx_runner::{run_k2xx, K2xxSelection, K2xxSummary};
use super::n999_runner::{run_n999, N999Selection, N999Summary};
use super::nc_masterpack::NcMasterpackRules;
use super::nc_masterpack_runner::{run_nc_masterpack, NcMasterpackSelection, NcMasterpackSummary};
use super::nc_tsp::NcTspRules;
use super::nc_tsp_runner::{run_nc_tsp, NcTspSelection, NcTspSummary};
use super::pallets_runner::run_pallets;
use super::raw::RawOptions;
use super::redtag::RedtagRules;
use super::redtag_runner::{run_redtag, RedtagSelection, RedtagSummary};
use super::registry;
use super::relabel::{FourLabelRule, RelabelRules};
use super::relabel_runner::{run_relabel, RelabelSelection, RelabelSummary};
use super::repack::RepackRules;
use super::repack_runner::{run_repack, RepackSelection, RepackSummary};
use super::rma_runner::{run_rma, RmaSelection, RmaSummary, Vt11DateField};
use super::run::RunDate;
use super::runner::{run_mustgo, NoDataError, OutputSpec, RunSummary};
use super::util_runner::{run_util, UtilSelection, UtilSummary};
use anyhow::{anyhow, Result};
use sap_scripting::GuiSession;
use std::path::PathBuf;

/// Inputs of the resolver (already extracted from CLI / config by the caller).
#[derive(Debug, Clone, Default)]
pub struct ResolveInput {
    pub cli_reports_dir: Option<String>,
    pub cli_date_format: Option<String>,
    pub cli_ignore_display_error: Option<bool>,
    /// `--date-range-buffer` (days).
    pub cli_date_range_buffer: Option<u32>,
    pub global_reports_dir: Option<String>,
    pub global_date_format: Option<String>,
    /// The `[abc.mustgo]` table, if present.
    pub section: Option<toml::Value>,
}

/// Effective settings of a `mustgo` run.
#[derive(Debug, Clone)]
pub struct ResolvedMustgo {
    pub cfg: MustgoSapConfig,
    /// Root of the outputs (`<reports_dir>\K2XX\<today>\mustgo\...`); exports go to
    /// `<reports_dir>\<TCODE>\...`.
    pub reports_dir: PathBuf,
}

/// Chrono pattern for a config-style date format name (`mm/dd/yyyy`, ...). Unknown names give
/// ISO, like `config_ops::format_date_with`.
pub fn chrono_date_format(name: &str) -> &'static str {
    match name {
        "mm/dd/yyyy" => "%m/%d/%Y",
        "dd-mm-yy" => "%d-%m-%y",
        "dd-mm-yyyy" => "%d-%m-%Y",
        _ => "%Y-%m-%d",
    }
}

pub(crate) fn s(section: &Option<toml::Value>, key: &str) -> Option<String> {
    section
        .as_ref()?
        .get(key)?
        .as_str()
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_string)
}

fn str_list(section: &Option<toml::Value>, key: &str) -> Option<Vec<String>> {
    let v: Vec<String> = section
        .as_ref()?
        .get(key)?
        .as_array()?
        .iter()
        .filter_map(|x| x.as_str())
        .map(str::trim)
        .filter(|x| !x.is_empty())
        .map(str::to_string)
        .collect();
    (!v.is_empty()).then_some(v)
}

/// `[[abc.relabel.four_label_rules]]`: array of tables with the optional keys `customer`,
/// `plant`, `container` (blank = not set). An empty block is kept (and rejected later).
fn four_label_rules(section: &Option<toml::Value>) -> Vec<FourLabelRule> {
    let Some(arr) = section
        .as_ref()
        .and_then(|v| v.get("four_label_rules"))
        .and_then(|v| v.as_array())
    else {
        return Vec::new();
    };
    arr.iter()
        .map(|t| {
            let g = |k: &str| {
                t.get(k)
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|v| !v.is_empty())
                    .map(str::to_string)
            };
            FourLabelRule {
                customer: g("customer"),
                plant: g("plant"),
                container: g("container"),
            }
        })
        .collect()
}

pub(crate) fn int(section: &Option<toml::Value>, key: &str) -> Option<i64> {
    section.as_ref()?.get(key)?.as_integer()
}

pub(crate) fn b(section: &Option<toml::Value>, key: &str) -> Option<bool> {
    section.as_ref()?.get(key)?.as_bool()
}

/// CLI > `[abc.mustgo]` > `[global]` > defaults.
pub fn resolve_mustgo(input: &ResolveInput) -> ResolvedMustgo {
    let d = MustgoSapConfig::default();
    let reports_dir = input
        .cli_reports_dir
        .clone()
        .or_else(|| input.global_reports_dir.clone())
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| d.export_dir.clone());
    let date_format = input
        .cli_date_format
        .clone()
        .or_else(|| input.global_date_format.clone())
        .filter(|v| !v.trim().is_empty());
    let raw = RawOptions {
        date_format: chrono_date_format(date_format.as_deref().unwrap_or("yyyy-mm-dd")).to_string(),
        ..RawOptions::default()
    };
    let create = b(&input.section, "lt23_create_layout").unwrap_or(false);
    let cfg = MustgoSapConfig {
        vt11_variant: s(&input.section, "vt11_variant").unwrap_or(d.vt11_variant),
        zmdesnr_variant: s(&input.section, "zmdesnr_variant").unwrap_or(d.zmdesnr_variant),
        zmdesnr_layout: s(&input.section, "zmdesnr_layout").unwrap_or(d.zmdesnr_layout),
        lt23_layout: s(&input.section, "lt23_layout").unwrap_or(d.lt23_layout),
        lt23_create_layout_columns: create.then(|| {
            crate::lt23::TO_MG_COLUMNS
                .iter()
                .map(|c| c.to_string())
                .collect()
        }),
        warehouse: s(&input.section, "warehouse").unwrap_or(d.warehouse),
        export_dir: reports_dir.clone(),
        date_format,
        ignore_display_error: input
            .cli_ignore_display_error
            .or_else(|| b(&input.section, "ignore_display_error"))
            .unwrap_or(d.ignore_display_error),
        delete_exports: b(&input.section, "delete_exports").unwrap_or(d.delete_exports),
        raw,
        // CLI > `[abc.<report>] date_range_buffer` > none (the per-tcode defaults apply:
        // 3 days for ZMDETPC on a week run, otherwise 0)
        date_range_buffer: input
            .cli_date_range_buffer
            .map(i64::from)
            .or_else(|| int(&input.section, "date_range_buffer")),
    };
    ResolvedMustgo {
        cfg,
        reports_dir: PathBuf::from(reports_dir),
    }
}

/// Effective settings of an INV run (`xdock`, `toyota`, `misc`).
#[derive(Debug, Clone)]
pub struct ResolvedInv {
    /// Export/session settings shared with `mustgo` (its VT11/ZMDESNR/LT23 names are unused).
    pub cfg: MustgoSapConfig,
    pub sel: InvSelection,
    /// Root of the outputs (`<reports_dir>\INV\<today>\xdock\...`).
    pub reports_dir: PathBuf,
}

/// CLI > `[abc.xdock]` > `[global]` > defaults.
pub fn resolve_xdock(input: &ResolveInput) -> ResolvedInv {
    resolve_inv(input, InvSelection::xdock())
}

/// CLI > `[abc.toyota]` > `[global]` > defaults.
pub fn resolve_toyota(input: &ResolveInput) -> ResolvedInv {
    resolve_inv(input, InvSelection::toyota())
}

/// CLI > `[abc.misc]` > `[global]` > defaults.
pub fn resolve_misc(input: &ResolveInput) -> ResolvedInv {
    resolve_inv(input, InvSelection::misc())
}

fn resolve_inv(input: &ResolveInput, d: InvSelection) -> ResolvedInv {
    let base = resolve_mustgo(input);
    let sel = InvSelection {
        vt11_variant: s(&input.section, "vt11_variant").unwrap_or(d.vt11_variant),
        vt11_layout: s(&input.section, "vt11_layout").unwrap_or(d.vt11_layout),
        vl06o_layout: s(&input.section, "vl06o_layout").unwrap_or(d.vl06o_layout),
        zmdetpc_variant: s(&input.section, "zmdetpc_variant").unwrap_or(d.zmdetpc_variant),
        ship_point_marker: s(&input.section, "ship_point_marker").unwrap_or(d.ship_point_marker),
    };
    ResolvedInv {
        cfg: base.cfg,
        sel,
        reports_dir: base.reports_dir,
    }
}

/// Effective settings of a `k2xx` run.
#[derive(Debug, Clone)]
pub struct ResolvedK2xx {
    /// Export/session settings shared with `mustgo` (its VT11/ZMDESNR/LT23 names are unused).
    pub cfg: MustgoSapConfig,
    pub sel: K2xxSelection,
    /// Root of the outputs (`<reports_dir>\K2XX\<today>\k2xx\...`).
    pub reports_dir: PathBuf,
}

/// CLI > `[abc.k2xx]` > `[global]` > defaults (spec 5.5). A negative `zvt11_days` is ignored.
pub fn resolve_k2xx(input: &ResolveInput) -> ResolvedK2xx {
    resolve_k2xx_like(input, K2xxSelection::default())
}

/// The `k2xx` keys over the defaults `d` (also used by `pallets`, which runs the same steps).
fn resolve_k2xx_like(input: &ResolveInput, d: K2xxSelection) -> ResolvedK2xx {
    let base = resolve_mustgo(input);
    let sel = K2xxSelection {
        vt11_variant: s(&input.section, "vt11_variant").unwrap_or(d.vt11_variant),
        vt11_layout: s(&input.section, "vt11_layout").unwrap_or(d.vt11_layout),
        monday_include_sunday: b(&input.section, "monday_include_sunday")
            .unwrap_or(d.monday_include_sunday),
        vl06o_variant: s(&input.section, "vl06o_variant").unwrap_or(d.vl06o_variant),
        vl06o_layout: s(&input.section, "vl06o_layout").unwrap_or(d.vl06o_layout),
        zvt11_variant: s(&input.section, "zvt11_variant").unwrap_or(d.zvt11_variant),
        zvt11_layout: s(&input.section, "zvt11_layout").unwrap_or(d.zvt11_layout),
        zvt11_days: int(&input.section, "zvt11_days")
            .filter(|n| *n >= 0)
            .unwrap_or(d.zvt11_days),
        zmdetpc_variant: s(&input.section, "zmdetpc_variant").unwrap_or(d.zmdetpc_variant),
    };
    ResolvedK2xx {
        cfg: base.cfg,
        sel,
        reports_dir: base.reports_dir,
    }
}

/// Resolve `k2xx` from the CLI overrides and `config.toml` (section `[abc.k2xx]`).
pub fn resolve_k2xx_from_environment() -> ResolvedK2xx {
    resolve_k2xx(&environment_input("k2xx"))
}

/// Effective settings of a `dispatches` run.
#[derive(Debug, Clone)]
pub struct ResolvedDispatches {
    pub cfg: MustgoSapConfig,
    pub sel: DispatchesSelection,
    /// Root of the outputs (`<reports_dir>\scorecard\<today>\dispatches\...`).
    pub reports_dir: PathBuf,
}

/// `[[abc.dispatches.<key>]]`: array of tables `column = "criterion"` (all strings).
fn rule_groups(section: &Option<toml::Value>, key: &str) -> Result<Vec<RuleGroup>> {
    let Some(v) = section.as_ref().and_then(|v| v.get(key)) else {
        return Ok(Vec::new());
    };
    let arr = v.as_array().ok_or_else(|| {
        anyhow!("dispatches: {key} must be an array of tables ([[abc.dispatches.{key}]])")
    })?;
    arr.iter()
        .enumerate()
        .map(|(i, t)| {
            let tbl = t
                .as_table()
                .ok_or_else(|| anyhow!("dispatches: {key} block {} must be a table", i + 1))?;
            tbl.iter()
                .map(|(col, val)| {
                    val.as_str()
                        .map(|s| (col.clone(), s.to_string()))
                        .ok_or_else(|| {
                            anyhow!(
                                "dispatches: {key} block {}: '{col}' must be a string",
                                i + 1
                            )
                        })
                })
                .collect::<Result<RuleGroup>>()
        })
        .collect()
}

/// CLI > `[abc.dispatches]` > `[global]` > placeholder defaults. The rule groups have no default:
/// a missing or malformed rule set is an error before SAP is touched.
pub fn resolve_dispatches(input: &ResolveInput) -> Result<ResolvedDispatches> {
    let base = resolve_mustgo(input);
    let d = DispatchesSelection::default();
    let rules = DispatchRules {
        expedite: rule_groups(&input.section, "expedite_rules")?,
        charter: rule_groups(&input.section, "charter_rules")?,
        exclude_trailer: str_list(&input.section, "exclude_trailer").unwrap_or_default(),
        exclude_seal: str_list(&input.section, "exclude_seal").unwrap_or_default(),
    };
    dispatches::check_rules(&rules)?;
    Ok(ResolvedDispatches {
        cfg: base.cfg,
        sel: DispatchesSelection {
            vt11_variant: s(&input.section, "vt11_variant").unwrap_or(d.vt11_variant),
            vt11_layout: s(&input.section, "vt11_layout").unwrap_or(d.vt11_layout),
            rules,
        },
        reports_dir: base.reports_dir,
    })
}

/// Resolve `dispatches` from the CLI overrides and `config.toml` (section `[abc.dispatches]`).
pub fn resolve_dispatches_from_environment() -> Result<ResolvedDispatches> {
    resolve_dispatches(&environment_input("dispatches"))
}

/// Printable summary lines of a finished `dispatches` run.
pub fn dispatches_summary_lines(name: &str, s: &DispatchesSummary) -> Vec<String> {
    let mut v = vec![
        format!("{name} finished (date {})", s.export_date),
        format!(
            "  vt11 rows {}, dispatches {} (expedites {}, charters {})",
            s.vt11_rows, s.dispatches, s.expedites, s.charters
        ),
    ];
    v.extend(s.outputs.iter().map(|p| format!("  wrote {}", p.display())));
    v
}

/// Effective settings of a `util` run.
#[derive(Debug, Clone)]
pub struct ResolvedUtil {
    pub cfg: MustgoSapConfig,
    pub sel: UtilSelection,
    /// Root of the outputs (`<reports_dir>\scorecard\<today>\util\...`).
    pub reports_dir: PathBuf,
}

/// CLI > `[abc.util]` (`variants`, `storage_type`) > `[global]` > neutral placeholder defaults. An
/// empty `variants` list is an error.
pub fn resolve_util(input: &ResolveInput) -> Result<ResolvedUtil> {
    let base = resolve_mustgo(input);
    let d = UtilSelection::default();
    let variants = match input.section.as_ref().and_then(|v| v.get("variants")) {
        None => d.variants,
        Some(_) => str_list(&input.section, "variants").ok_or_else(|| {
            anyhow!("util: [abc.util] variants must be a non-empty list of names")
        })?,
    };
    Ok(ResolvedUtil {
        cfg: base.cfg,
        sel: UtilSelection {
            variants,
            storage_type: s(&input.section, "storage_type").unwrap_or(d.storage_type),
        },
        reports_dir: base.reports_dir,
    })
}

/// Resolve `util` from the CLI overrides and `config.toml` (section `[abc.util]`).
pub fn resolve_util_from_environment() -> Result<ResolvedUtil> {
    resolve_util(&environment_input("util"))
}

/// Printable summary lines of a finished `util` run.
pub fn util_summary_lines(name: &str, s: &UtilSummary) -> Vec<String> {
    let mut v = vec![
        format!("{name} finished (date {})", s.export_date),
        format!("  variants {}", s.variants),
    ];
    v.extend(s.outputs.iter().map(|p| format!("  wrote {}", p.display())));
    v
}

/// Effective settings of an `n999` run.
#[derive(Debug, Clone)]
pub struct ResolvedN999 {
    pub cfg: MustgoSapConfig,
    pub sel: N999Selection,
    /// Root of the outputs (`<reports_dir>\scorecard\<today>\n999\...`).
    pub reports_dir: PathBuf,
}

/// CLI > `[abc.n999]` (`lx03_variant`, `lx03_layout`, `drop_text_bins`) > `[global]` > neutral placeholder defaults.
pub fn resolve_n999(input: &ResolveInput) -> ResolvedN999 {
    let base = resolve_mustgo(input);
    let d = N999Selection::default();
    ResolvedN999 {
        cfg: base.cfg,
        sel: N999Selection {
            lx03_variant: s(&input.section, "lx03_variant").unwrap_or(d.lx03_variant),
            lx03_layout: s(&input.section, "lx03_layout").unwrap_or(d.lx03_layout),
            drop_text_bins: b(&input.section, "drop_text_bins").unwrap_or(d.drop_text_bins),
        },
        reports_dir: base.reports_dir,
    }
}

/// Resolve `n999` from the CLI overrides and `config.toml` (section `[abc.n999]`).
pub fn resolve_n999_from_environment() -> ResolvedN999 {
    resolve_n999(&environment_input("n999"))
}

/// Printable summary lines of a finished `n999` run.
pub fn n999_summary_lines(name: &str, s: &N999Summary) -> Vec<String> {
    let mut v = vec![
        format!("{name} finished (date {})", s.export_date),
        format!("  rows: lx03 {}, pivot {}", s.lx03_rows, s.pivot_rows),
    ];
    if s.empty {
        v.push("  no error bins: the tables are header-only".to_string());
    }
    v.extend(s.outputs.iter().map(|p| format!("  wrote {}", p.display())));
    v
}

/// Resolve `pallets` (`[abc.pallets]`, the `k2xx` keys; neutral placeholder defaults, no Monday
/// shift).
pub fn resolve_pallets(input: &ResolveInput) -> ResolvedK2xx {
    resolve_k2xx_like(
        input,
        K2xxSelection {
            vt11_variant: "VT11_PALLETS_VARIANT".to_string(),
            vt11_layout: "VT11_PALLETS_LAYOUT".to_string(),
            monday_include_sunday: false,
            vl06o_layout: "VL06O_PALLETS_LAYOUT".to_string(),
            zvt11_variant: "ZVT11_PALLETS_VARIANT".to_string(),
            zvt11_layout: "ZVT11_PALLETS_LAYOUT".to_string(),
            ..K2xxSelection::default()
        },
    )
}

/// Resolve `pallets` from the CLI overrides and `config.toml` (section `[abc.pallets]`).
pub fn resolve_pallets_from_environment() -> ResolvedK2xx {
    resolve_pallets(&environment_input("pallets"))
}

/// Printable summary lines of a finished `k2xx` run.
pub fn k2xx_summary_lines(name: &str, s: &K2xxSummary) -> Vec<String> {
    let mut v = vec![
        format!("{name} finished (date {})", s.export_date),
        format!(
            "  shipments {}, deliveries {}, zmdetpc rows {} ({} deliveries without one)",
            s.shipments, s.deliveries, s.zmdetpc_rows, s.without_zmdetpc
        ),
        format!(
            "  rows: zvt11 {}, vl06o {}, pivot {} (total {})",
            s.zvt11_rows, s.vl06o_rows, s.pivot_rows, s.total
        ),
    ];
    v.extend(s.outputs.iter().map(|p| format!("  wrote {}", p.display())));
    v
}

/// Effective settings of a `relabel` run.
#[derive(Debug, Clone)]
pub struct ResolvedRelabel {
    /// Export/session settings shared with `mustgo` (its VT11/ZMDESNR/LT23 names are unused).
    pub cfg: MustgoSapConfig,
    pub sel: RelabelSelection,
    /// Root of the outputs (`<reports_dir>\K2XX\<today>\relabel\...`) and where the k2xx
    /// block's `vl06o` TSV is read from (`...\K2XX\<today>\k2xx\`).
    pub reports_dir: PathBuf,
}

/// CLI > `[abc.relabel]` > `[global]` > defaults (spec 5.6).
pub fn resolve_relabel(input: &ResolveInput) -> ResolvedRelabel {
    let base = resolve_mustgo(input);
    let d = RelabelSelection::default();
    let sel = RelabelSelection {
        zmdesnr_variant: s(&input.section, "zmdesnr_variant").unwrap_or(d.zmdesnr_variant),
        zmdesnr_layout: s(&input.section, "zmdesnr_layout").unwrap_or(d.zmdesnr_layout),
        rules: RelabelRules {
            label_plant: s(&input.section, "label_plant").unwrap_or(d.rules.label_plant),
            alias_plant: s(&input.section, "alias_plant").unwrap_or(d.rules.alias_plant),
            alias_customers: str_list(&input.section, "alias_customers")
                .unwrap_or(d.rules.alias_customers),
            four_label_rules: four_label_rules(&input.section),
        },
    };
    ResolvedRelabel {
        cfg: base.cfg,
        sel,
        reports_dir: base.reports_dir,
    }
}

/// Resolve `relabel` from the CLI overrides and `config.toml` (section `[abc.relabel]`).
pub fn resolve_relabel_from_environment() -> ResolvedRelabel {
    resolve_relabel(&environment_input("relabel"))
}

/// Printable summary lines of a finished `relabel` run.
pub fn relabel_summary_lines(name: &str, s: &RelabelSummary) -> Vec<String> {
    let b = s.blocks;
    let mut v = vec![
        format!("{name} finished (date {})", s.export_date),
        format!(
            "  deliveries {} (from the k2xx vl06o file), sn_del rows {} ({} treated as alias plant)",
            s.deliveries, s.sn_del_rows, s.alias_rows
        ),
        format!(
            "  blocks B1 {}, B2 {}, B3 {}, B4 {} (history: {} serials, {} rows), B5 {}, B6 {}, B7 {}",
            b[0], b[1], b[2], b[3], s.history_serials, s.history_rows, b[4], b[5], b[6]
        ),
        format!(
            "  rows: combined {} ({} yellow, {} with 4 labels), pivot {} (labels {})",
            s.combined_rows, s.yellow_rows, s.rows_with_4, s.pivot_rows, s.labels
        ),
    ];
    v.extend(s.outputs.iter().map(|p| format!("  wrote {}", p.display())));
    v
}

/// Effective settings of a `repack` run.
#[derive(Debug, Clone)]
pub struct ResolvedRepack {
    /// Export/session settings shared with `mustgo` (its VT11/ZMDESNR/LT23 names are unused).
    pub cfg: MustgoSapConfig,
    pub sel: RepackSelection,
    /// Root of the outputs (`<reports_dir>\K2XX\<today>\repack\...`) and where the k2xx and
    /// relabel TSVs of the same run are read from (`...\K2XX\<today>\k2xx\`, `...\relabel\`).
    pub reports_dir: PathBuf,
}

/// CLI > `[abc.repack]` > `[global]` > defaults (spec 5.7). The plant rules use the same keys as
/// `[abc.relabel]`.
pub fn resolve_repack(input: &ResolveInput) -> ResolvedRepack {
    let base = resolve_mustgo(input);
    let d = RepackSelection::default();
    let sel = RepackSelection {
        zmdesnr_variant: s(&input.section, "zmdesnr_variant").unwrap_or(d.zmdesnr_variant),
        zmdesnr_layout: s(&input.section, "zmdesnr_layout").unwrap_or(d.zmdesnr_layout),
        rules: RepackRules {
            plants: RelabelRules {
                label_plant: s(&input.section, "label_plant").unwrap_or(d.rules.plants.label_plant),
                alias_plant: s(&input.section, "alias_plant").unwrap_or(d.rules.plants.alias_plant),
                alias_customers: str_list(&input.section, "alias_customers")
                    .unwrap_or(d.rules.plants.alias_customers),
                four_label_rules: Vec::new(),
            },
            history_warehouse: s(&input.section, "history_warehouse")
                .unwrap_or(d.rules.history_warehouse),
        },
    };
    ResolvedRepack {
        cfg: base.cfg,
        sel,
        reports_dir: base.reports_dir,
    }
}

/// Resolve `repack` from the CLI overrides and `config.toml` (section `[abc.repack]`).
pub fn resolve_repack_from_environment() -> ResolvedRepack {
    resolve_repack(&environment_input("repack"))
}

/// Printable summary lines of a finished `repack` run.
pub fn repack_summary_lines(name: &str, s: &RepackSummary) -> Vec<String> {
    let b = s.blocks;
    let mut v = vec![
        format!("{name} finished (date {})", s.export_date),
        format!(
            "  deliveries {} (from the k2xx vl06o file), {} yellow rows in relabel combined ({} serials excluded), repack_sn rows {} ({} treated as alias plant)",
            s.deliveries, s.yellow_rows, s.excluded, s.repack_sn_rows, s.alias_rows
        ),
        format!(
            "  blocks R1 {}, R2 {} (history: {} serials, {} rows, {} appended), R3 {}, deleted KC/SC {}, R4 {}",
            b[0], b[1], s.history_serials, s.history_rows, b[2], b[3], b[4], b[5]
        ),
        format!(
            "  rows: snr_repack {}, pivot {} (count {})",
            s.snr_rows, s.pivot_rows, s.total
        ),
    ];
    v.extend(s.outputs.iter().map(|p| format!("  wrote {}", p.display())));
    v
}

/// Name of the on-the-fly ZMDESNR layout of `nc_tsp` (`[layouts.ZMDESNR.nc_mp]`; the macro's
/// layout name, never saved to SAP).
pub const NC_TSP_LAYOUT: &str = "nc_mp";

/// Effective settings of an `nc_tsp` run.
#[derive(Debug, Clone)]
pub struct ResolvedNcTsp {
    /// Export/session settings shared with `mustgo` (its VT11/ZMDESNR/LT23 names are unused).
    pub cfg: MustgoSapConfig,
    pub sel: NcTspSelection,
    /// Root of the outputs (`<reports_dir>\ABC\<today>\nc_tsp\...`).
    pub reports_dir: PathBuf,
}

/// CLI > `[abc.nc_tsp]` > `[global]` > defaults. The layout columns come from
/// `[layouts.ZMDESNR.nc_mp]`; a missing or invalid section, an empty column list or a blank-titled
/// column is an error (the layout is rebuilt on the fly and cannot contain a blank title).
pub fn resolve_nc_tsp(
    input: &ResolveInput,
    layouts: &crate::utils::layout_store::LayoutStore,
) -> Result<ResolvedNcTsp> {
    let base = resolve_mustgo(input);
    let spec = layouts
        .lookup("ZMDESNR", NC_TSP_LAYOUT)
        .map_err(|e| anyhow!("nc_tsp needs the on-the-fly layout: {e}"))?;
    if spec.columns.is_empty() {
        return Err(anyhow!(
            "[layouts.ZMDESNR.{NC_TSP_LAYOUT}] has no columns (nc_tsp needs the column list)"
        ));
    }
    if spec.columns.iter().any(|c| c.trim().is_empty()) {
        return Err(anyhow!(
            "[layouts.ZMDESNR.{NC_TSP_LAYOUT}] contains a blank column title (not supported by nc_tsp)"
        ));
    }
    let d = NcTspSelection::default();
    let sel = NcTspSelection {
        variant: s(&input.section, "variant").unwrap_or(d.variant),
        layout_columns: spec.columns.clone(),
        rules: NcTspRules {
            status: s(&input.section, "status").unwrap_or(d.rules.status),
            warehouse: s(&input.section, "warehouse").unwrap_or(d.rules.warehouse),
            excluded_containers: str_list(&input.section, "excluded_containers")
                .unwrap_or(d.rules.excluded_containers),
            pallet_excluded: d.rules.pallet_excluded,
        },
    };
    Ok(ResolvedNcTsp {
        cfg: base.cfg,
        sel,
        reports_dir: base.reports_dir,
    })
}

/// Resolve `nc_tsp` from the CLI overrides and `config.toml` (`[abc.nc_tsp]`, `[layouts.*]`).
pub fn resolve_nc_tsp_from_environment() -> Result<ResolvedNcTsp> {
    resolve_nc_tsp(
        &environment_input("nc_tsp"),
        &crate::utils::layout_store::LayoutStore::load(),
    )
}

/// Printable summary lines of a finished `nc_tsp` run.
pub fn nc_tsp_summary_lines(name: &str, date: &RunDate, s: &NcTspSummary) -> Vec<String> {
    let (a, z) = date.as_range();
    let range = if a == z {
        a.to_string()
    } else {
        format!("{a}..{z}")
    };
    let mut v = vec![
        format!("{name} finished (date {range})"),
        format!(
            "  rows: export {}, orig {}, tsp {}, main {}, pivot {} ({} plants)",
            s.raw_rows, s.orig_rows, s.tsp_rows, s.main_rows, s.pivot_rows, s.plants
        ),
    ];
    v.extend(s.outputs.iter().map(|p| format!("  wrote {}", p.display())));
    v
}

/// Name of the on-the-fly ZMDESNR layout of `redtag` (`[layouts.ZMDESNR.rtg]`, never saved to SAP).
pub const REDTAG_LAYOUT: &str = "rtg";

/// Effective settings of a `redtag` run.
#[derive(Debug, Clone)]
pub struct ResolvedRedtag {
    /// Export/session settings shared with `mustgo` (its VT11/ZMDESNR/LT23 names are unused).
    pub cfg: MustgoSapConfig,
    pub sel: RedtagSelection,
    /// Root of the outputs (`<reports_dir>\ABC\<today>\redtag\...`).
    pub reports_dir: PathBuf,
}

/// CLI > `[abc.redtag]` > `[global]` > defaults. `created_by` has no default: a missing or empty
/// list is an error. The layout columns come from `[layouts.ZMDESNR.rtg]`, with the same rules as
/// the `nc_tsp` layout.
pub fn resolve_redtag(
    input: &ResolveInput,
    layouts: &crate::utils::layout_store::LayoutStore,
) -> Result<ResolvedRedtag> {
    let base = resolve_mustgo(input);
    let spec = layouts
        .lookup("ZMDESNR", REDTAG_LAYOUT)
        .map_err(|e| anyhow!("redtag needs the on-the-fly layout: {e}"))?;
    if spec.columns.is_empty() {
        return Err(anyhow!(
            "[layouts.ZMDESNR.{REDTAG_LAYOUT}] has no columns (redtag needs the column list)"
        ));
    }
    if spec.columns.iter().any(|c| c.trim().is_empty()) {
        return Err(anyhow!(
            "[layouts.ZMDESNR.{REDTAG_LAYOUT}] contains a blank column title (not supported by redtag)"
        ));
    }
    let created_by = str_list(&input.section, "created_by").ok_or_else(|| {
        anyhow!("redtag: [abc.redtag] created_by is missing or empty (an array of SAP user ids)")
    })?;
    let d = RedtagSelection::default();
    let sel = RedtagSelection {
        variant: s(&input.section, "variant").unwrap_or(d.variant),
        layout_columns: spec.columns.clone(),
        rules: RedtagRules {
            status: s(&input.section, "status").unwrap_or(d.rules.status),
            created_by,
        },
    };
    Ok(ResolvedRedtag {
        cfg: base.cfg,
        sel,
        reports_dir: base.reports_dir,
    })
}

/// Resolve `redtag` from the CLI overrides and `config.toml` (`[abc.redtag]`, `[layouts.*]`).
pub fn resolve_redtag_from_environment() -> Result<ResolvedRedtag> {
    resolve_redtag(
        &environment_input("redtag"),
        &crate::utils::layout_store::LayoutStore::load(),
    )
}

/// Printable summary lines of a finished `redtag` run.
pub fn redtag_summary_lines(name: &str, date: &RunDate, s: &RedtagSummary) -> Vec<String> {
    let (a, z) = date.as_range();
    let range = if a == z {
        a.to_string()
    } else {
        format!("{a}..{z}")
    };
    let mut v = vec![
        format!("{name} finished (date {range})"),
        format!(
            "  rows: export {}, zmdesnr {}, pivot {} ({} plants)",
            s.raw_rows, s.zmdesnr_rows, s.pivot_rows, s.plants
        ),
    ];
    v.extend(s.outputs.iter().map(|p| format!("  wrote {}", p.display())));
    v
}

/// Effective settings of an `nc_masterpack` run.
#[derive(Debug, Clone)]
pub struct ResolvedNcMasterpack {
    /// Export/session settings shared with `mustgo` (its VT11/ZMDESNR/LT23 names are unused).
    pub cfg: MustgoSapConfig,
    pub sel: NcMasterpackSelection,
    /// Root of the outputs (`<reports_dir>\ABC\<today>\nc_masterpack\...`).
    pub reports_dir: PathBuf,
}

/// A TOML number (integer or float) of `section`; `None` when absent or not a number.
fn number(section: &Option<toml::Value>, key: &str) -> Option<f64> {
    let v = section.as_ref()?.get(key)?;
    v.as_float().or_else(|| v.as_integer().map(|i| i as f64))
}

/// CLI > `[abc.nc_masterpack]` > `[global]` > defaults. The layout is the one of `nc_tsp`
/// (`[layouts.ZMDESNR.nc_mp]`); the same errors apply (missing, empty, blank title).
pub fn resolve_nc_masterpack(
    input: &ResolveInput,
    layouts: &crate::utils::layout_store::LayoutStore,
) -> Result<ResolvedNcMasterpack> {
    let base = resolve_mustgo(input);
    let spec = layouts
        .lookup("ZMDESNR", NC_TSP_LAYOUT)
        .map_err(|e| anyhow!("nc_masterpack needs the on-the-fly layout: {e}"))?;
    if spec.columns.is_empty() {
        return Err(anyhow!(
            "[layouts.ZMDESNR.{NC_TSP_LAYOUT}] has no columns (nc_masterpack needs the column list)"
        ));
    }
    if spec.columns.iter().any(|c| c.trim().is_empty()) {
        return Err(anyhow!(
            "[layouts.ZMDESNR.{NC_TSP_LAYOUT}] contains a blank column title (not supported by nc_masterpack)"
        ));
    }
    let d = NcMasterpackSelection::default();
    let sel = NcMasterpackSelection {
        tsp_variant: s(&input.section, "tsp_variant").unwrap_or(d.tsp_variant),
        ash_variant: s(&input.section, "ash_variant").unwrap_or(d.ash_variant),
        pal_variant: s(&input.section, "pal_variant").unwrap_or(d.pal_variant),
        layout_columns: spec.columns.clone(),
        rules: NcMasterpackRules {
            warehouse: s(&input.section, "warehouse").unwrap_or(d.rules.warehouse),
            excluded_plants: str_list(&input.section, "excluded_plants")
                .unwrap_or(d.rules.excluded_plants),
            excluded_containers: str_list(&input.section, "excluded_containers")
                .unwrap_or(d.rules.excluded_containers),
            min_gross_weight: number(&input.section, "min_gross_weight")
                .unwrap_or(d.rules.min_gross_weight),
            pallet_excluded: d.rules.pallet_excluded,
        },
    };
    Ok(ResolvedNcMasterpack {
        cfg: base.cfg,
        sel,
        reports_dir: base.reports_dir,
    })
}

/// Resolve `nc_masterpack` from the CLI overrides and `config.toml` (`[abc.nc_masterpack]`,
/// `[layouts.*]`).
pub fn resolve_nc_masterpack_from_environment() -> Result<ResolvedNcMasterpack> {
    resolve_nc_masterpack(
        &environment_input("nc_masterpack"),
        &crate::utils::layout_store::LayoutStore::load(),
    )
}

/// Printable summary lines of a finished `nc_masterpack` run.
pub fn nc_masterpack_summary_lines(
    name: &str,
    date: &RunDate,
    s: &NcMasterpackSummary,
) -> Vec<String> {
    let (a, z) = date.as_range();
    let range = if a == z {
        a.to_string()
    } else {
        format!("{a}..{z}")
    };
    let mut v = vec![
        format!("{name} finished (date {range})"),
        format!(
            "  rows: exports tsp {} / ash {} / pal {}, tables tsp {}, pal {}, ash {}, pivot {}",
            s.raw_tsp_rows,
            s.raw_ash_rows,
            s.raw_pal_rows,
            s.tsp_rows,
            s.pal_rows,
            s.ash_rows,
            s.pivot_rows
        ),
    ];
    v.extend(s.outputs.iter().map(|p| format!("  wrote {}", p.display())));
    v
}

/// Name of the on-the-fly ZMDESNR layout of `inb_tsp` (`[layouts.ZMDESNR.u_activity]`; the macro's
/// layout name, never saved to SAP).
pub const INB_TSP_LAYOUT: &str = "u_activity";

/// Effective settings of an `inb_tsp` run.
#[derive(Debug, Clone)]
pub struct ResolvedInbTsp {
    /// Export/session settings shared with `mustgo` (its VT11/ZMDESNR/LT23 names are unused).
    pub cfg: MustgoSapConfig,
    pub sel: InbTspSelection,
    /// Root of the outputs (`<reports_dir>\ABC\<today>\inb_tsp\...`).
    pub reports_dir: PathBuf,
}

/// Positive integers of a TOML array (`storage_locations = [4, 11]`); `None` when absent, empty
/// or not an array. Non-integer / negative entries are skipped.
fn u32_list(section: &Option<toml::Value>, key: &str) -> Option<Vec<u32>> {
    let v: Vec<u32> = section
        .as_ref()?
        .get(key)?
        .as_array()?
        .iter()
        .filter_map(|x| x.as_integer())
        .filter_map(|n| u32::try_from(n).ok())
        .collect();
    (!v.is_empty()).then_some(v)
}

/// The layout choice of `inb_tsp`: `layout = "NAME"` in `[abc.inb_tsp]` selects the saved SAP
/// layout NAME (blank = not set; a non-string value is an error) and then needs no `[layouts.*]`
/// section; without it the columns come from `[layouts.ZMDESNR.u_activity]` and are applied on
/// the fly (a missing or invalid section, an empty column list or a list of blank titles only is
/// an error; one `""` entry is the column with a blank title, the customer column).
fn inb_tsp_layout_choice(
    section: &Option<toml::Value>,
    layouts: &crate::utils::layout_store::LayoutStore,
) -> Result<crate::zmdesnr_activity::LayoutChoice> {
    use crate::zmdesnr_activity::LayoutChoice;
    if let Some(v) = section.as_ref().and_then(|t| t.get("layout")) {
        let name = v.as_str().ok_or_else(|| {
            anyhow!("[abc.inb_tsp] layout must be a string (the saved SAP layout name)")
        })?;
        if !name.trim().is_empty() {
            return Ok(LayoutChoice::Saved(name.trim().to_string()));
        }
    }
    let spec = layouts
        .lookup("ZMDESNR", INB_TSP_LAYOUT)
        .map_err(|e| anyhow!("inb_tsp needs the on-the-fly layout (or `layout = \"NAME\"` in [abc.inb_tsp] for a saved one): {e}"))?;
    if spec.columns.iter().all(|c| c.trim().is_empty()) {
        return Err(anyhow!(
            "[layouts.ZMDESNR.{INB_TSP_LAYOUT}] has no columns (inb_tsp needs the column list)"
        ));
    }
    Ok(LayoutChoice::OnTheFly(spec.columns.clone()))
}

/// CLI > `[abc.inb_tsp]` > `[global]` > defaults (there is no CLI layout flag for `--rname`
/// runs). Layout: see [`inb_tsp_layout_choice`].
pub fn resolve_inb_tsp(
    input: &ResolveInput,
    layouts: &crate::utils::layout_store::LayoutStore,
) -> Result<ResolvedInbTsp> {
    let base = resolve_mustgo(input);
    let layout = inb_tsp_layout_choice(&input.section, layouts)?;
    let d = InbTspSelection::default();
    let sel = InbTspSelection {
        variant: s(&input.section, "variant").unwrap_or(d.variant),
        layout,
        rules: InbTspRules {
            exclude_plants: str_list(&input.section, "exclude_plants")
                .unwrap_or(d.rules.exclude_plants),
            storage_locations: u32_list(&input.section, "storage_locations")
                .unwrap_or(d.rules.storage_locations),
            ignore_bins: str_list(&input.section, "ignore_bins").unwrap_or(d.rules.ignore_bins),
            dedup_seconds: int(&input.section, "dedup_seconds")
                .filter(|n| *n >= 0)
                .unwrap_or(d.rules.dedup_seconds),
            drop_nonblank_parent: b(&input.section, "drop_nonblank_parent")
                .unwrap_or(d.rules.drop_nonblank_parent),
        },
    };
    Ok(ResolvedInbTsp {
        cfg: base.cfg,
        sel,
        reports_dir: base.reports_dir,
    })
}

/// Resolve `inb_tsp` from the CLI overrides and `config.toml` (`[abc.inb_tsp]`, `[layouts.*]`).
pub fn resolve_inb_tsp_from_environment() -> Result<ResolvedInbTsp> {
    resolve_inb_tsp(
        &environment_input("inb_tsp"),
        &crate::utils::layout_store::LayoutStore::load(),
    )
}

/// Printable summary lines of a finished `inb_tsp` run.
pub fn inb_tsp_summary_lines(name: &str, date: &RunDate, s: &InbTspSummary) -> Vec<String> {
    let (a, z) = date.as_range();
    let range = if a == z {
        a.to_string()
    } else {
        format!("{a}..{z}")
    };
    let mut v = vec![
        format!("{name} finished (date {range})"),
        format!(
            "  rows: export {}, orig {}, filtered {}, pivot {} ({} plants)",
            s.raw_rows, s.orig_rows, s.filtered_rows, s.pivot_rows, s.plants
        ),
        format!("  layout: {}", s.layout),
    ];
    v.extend(s.outputs.iter().map(|p| format!("  wrote {}", p.display())));
    v
}

/// Effective settings of an `add_del` run.
#[derive(Debug, Clone)]
pub struct ResolvedAddDel {
    /// Export/session settings shared with `mustgo` (its VT11/ZMDESNR/LT23 names are unused).
    pub cfg: MustgoSapConfig,
    pub sel: AddDelSelection,
    /// Root of the outputs (`<reports_dir>\ABC\<today>\add_del\...`).
    pub reports_dir: PathBuf,
}

/// CLI > `[abc.add_del]` > `[global]` > defaults (neutral placeholders). A negative `zvt11_days`
/// is ignored.
pub fn resolve_add_del(input: &ResolveInput) -> ResolvedAddDel {
    let base = resolve_mustgo(input);
    let d = AddDelSelection::default();
    let sel = AddDelSelection {
        vt11_variant: s(&input.section, "vt11_variant").unwrap_or(d.vt11_variant),
        vt11_layout: s(&input.section, "vt11_layout").unwrap_or(d.vt11_layout),
        vl06o_variant: s(&input.section, "vl06o_variant").unwrap_or(d.vl06o_variant),
        vl06o_layout: s(&input.section, "vl06o_layout").unwrap_or(d.vl06o_layout),
        zvt11_variant: s(&input.section, "zvt11_variant").unwrap_or(d.zvt11_variant),
        zvt11_layout: s(&input.section, "zvt11_layout").unwrap_or(d.zvt11_layout),
        zvt11_days: int(&input.section, "zvt11_days")
            .filter(|n| *n >= 0)
            .unwrap_or(d.zvt11_days),
        vt22_variant: s(&input.section, "vt22_variant").unwrap_or(d.vt22_variant),
        vt22_layout: s(&input.section, "vt22_layout").unwrap_or(d.vt22_layout),
        zmdetpc_variant: s(&input.section, "zmdetpc_variant").unwrap_or(d.zmdetpc_variant),
    };
    ResolvedAddDel {
        cfg: base.cfg,
        sel,
        reports_dir: base.reports_dir,
    }
}

/// Resolve `add_del` from the CLI overrides and `config.toml` (section `[abc.add_del]`).
pub fn resolve_add_del_from_environment() -> ResolvedAddDel {
    resolve_add_del(&environment_input("add_del"))
}

/// Printable summary lines of a finished `add_del` run.
pub fn add_del_summary_lines(name: &str, s: &AddDelSummary) -> Vec<String> {
    let mut v = vec![
        format!("{name} finished (date {})", s.export_date),
        format!(
            "  shipments {}, deliveries {}, zvt11 shipments {} / deliveries {}, zmdetpc rows {} ({} zvt11 rows without one)",
            s.shipments,
            s.deliveries,
            s.zvt11_shipments,
            s.zvt11_deliveries,
            s.zmdetpc_rows,
            s.without_zmdetpc
        ),
        format!(
            "  rows: zvt11 {}, vl06o {}, vt22 {}, vt11 {}, pivot {} (total {})",
            s.zvt11_rows, s.vl06o_rows, s.vt22_rows, s.vt11_rows, s.pivot_rows, s.total
        ),
    ];
    if s.zvt11_empty {
        v.push("  WARNING: ZVT11 returned no data (VT22 and ZMDETPC skipped)".to_string());
    } else if s.vt22_empty {
        v.push("  WARNING: VT22 returned no changes (vt22 is header-only)".to_string());
    }
    v.extend(s.outputs.iter().map(|p| format!("  wrote {}", p.display())));
    v
}

/// Effective settings of an `rma` run.
#[derive(Debug, Clone)]
pub struct ResolvedRma {
    /// Export/session settings shared with `mustgo` (its VT11/ZMDESNR/LT23 names are unused).
    pub cfg: MustgoSapConfig,
    pub sel: RmaSelection,
    /// Root of the outputs (`<reports_dir>\ABC\<today>\rma\...`).
    pub reports_dir: PathBuf,
}

/// CLI > `[abc.rma]` > `[global]` > defaults (neutral placeholders). A `date_field` other than
/// `actual_end` / `created` is an error; a negative `zvt11_days` is ignored.
pub fn resolve_rma(input: &ResolveInput) -> Result<ResolvedRma> {
    let base = resolve_mustgo(input);
    let d = RmaSelection::default();
    let date_field = match input.section.as_ref().and_then(|v| v.get("date_field")) {
        None => d.date_field,
        Some(v) => v.as_str().and_then(Vt11DateField::parse).ok_or_else(|| {
            anyhow!("rma: [abc.rma] date_field must be \"actual_end\" or \"created\", not {v}")
        })?,
    };
    let sel = RmaSelection {
        date_field,
        vt11_variant: s(&input.section, "vt11_variant").unwrap_or(d.vt11_variant),
        vl06o_variant: s(&input.section, "vl06o_variant").unwrap_or(d.vl06o_variant),
        vl06o_layout: s(&input.section, "vl06o_layout").unwrap_or(d.vl06o_layout),
        zvt11_variant: s(&input.section, "zvt11_variant").unwrap_or(d.zvt11_variant),
        zvt11_layout: s(&input.section, "zvt11_layout").unwrap_or(d.zvt11_layout),
        zvt11_days: int(&input.section, "zvt11_days")
            .filter(|n| *n >= 0)
            .unwrap_or(d.zvt11_days),
        zmdetpc_variant: s(&input.section, "zmdetpc_variant").unwrap_or(d.zmdetpc_variant),
    };
    Ok(ResolvedRma {
        cfg: base.cfg,
        sel,
        reports_dir: base.reports_dir,
    })
}

/// Resolve `rma` from the CLI overrides and `config.toml` (section `[abc.rma]`).
pub fn resolve_rma_from_environment() -> Result<ResolvedRma> {
    resolve_rma(&environment_input("rma"))
}

/// Printable summary lines of a finished `rma` run.
pub fn rma_summary_lines(name: &str, s: &RmaSummary) -> Vec<String> {
    let mut v = vec![
        format!("{name} finished (date {})", s.export_date),
        format!(
            "  shipments {}, deliveries {} ({} not in zvt11), zmdetpc rows {} ({} deliveries without one)",
            s.shipments, s.deliveries, s.without_date, s.zmdetpc_rows, s.without_zmdetpc
        ),
        format!(
            "  rows: zvt11 {}, vl06o {}, vt11 {}, pivot {} (total {})",
            s.zvt11_rows, s.vl06o_rows, s.vt11_rows, s.pivot_rows, s.total
        ),
    ];
    if s.zvt11_empty {
        v.push("  WARNING: ZVT11 returned no data (vl06o dates are 'x')".to_string());
    }
    v.extend(s.outputs.iter().map(|p| format!("  wrote {}", p.display())));
    v
}

/// Resolve from the CLI overrides and `config.toml` (caller layer: this reads the config).
pub fn resolve_from_environment() -> ResolvedMustgo {
    resolve_mustgo(&environment_input("mustgo"))
}

/// Same for `xdock` (section `[abc.xdock]`).
pub fn resolve_xdock_from_environment() -> ResolvedInv {
    resolve_xdock(&environment_input("xdock"))
}

/// Same for `toyota` (section `[abc.toyota]`).
pub fn resolve_toyota_from_environment() -> ResolvedInv {
    resolve_toyota(&environment_input("toyota"))
}

/// Same for `misc` (section `[abc.misc]`).
pub fn resolve_misc_from_environment() -> ResolvedInv {
    resolve_misc(&environment_input("misc"))
}

/// The resolver input for report `name`: CLI overrides, `[global]` and `[abc.<name>]`.
pub fn environment_input(name: &str) -> ResolveInput {
    let cli = crate::utils::cli_overrides::cli_overrides();
    let config = crate::utils::config_types::SapConfig::load().ok();
    let section = config
        .as_ref()
        .and_then(|c| c.raw_config.as_ref())
        .and_then(|r| r.get("abc"))
        .and_then(|a| a.get(name))
        .cloned();
    ResolveInput {
        cli_reports_dir: cli.reports_dir.clone(),
        cli_date_format: cli.date_format.clone(),
        cli_ignore_display_error: cli.ignore_display_error,
        cli_date_range_buffer: cli.date_range_buffer,
        global_reports_dir: config
            .as_ref()
            .and_then(|c| c.global.as_ref())
            .map(|g| g.reports_dir.clone()),
        global_date_format: config
            .as_ref()
            .and_then(|c| c.global.as_ref())
            .map(|g| g.date_format.clone()),
        section,
    }
}

/// Resolved reports dir of report `name` (CLI > `[global]` > default), where the outputs and the
/// merged workbooks go.
pub fn reports_dir_for(name: &str) -> PathBuf {
    resolve_mustgo(&environment_input(name)).reports_dir
}

/// Names of the reports that have a runner.
pub fn runnable_reports() -> &'static [&'static str] {
    &[
        "mustgo",
        "xdock",
        "toyota",
        "misc",
        "k2xx",
        "relabel",
        "repack",
        "nc_tsp",
        "inb_tsp",
        "add_del",
        "nc_masterpack",
        "redtag",
        "rma",
        "pallets",
        "n999",
        "dispatches",
        "util",
    ]
}

/// Check that `name` is a registered report with a runner; returns the canonical name.
pub fn check_report(name: &str) -> Result<&'static str> {
    let def = registry::find_report(name).ok_or_else(|| {
        anyhow!(
            "unknown report '{name}'. Known reports: {}",
            registry::report_names().join(", ")
        )
    })?;
    if !runnable_reports().contains(&def.name) {
        return Err(anyhow!(
            "report '{}' is registered but has no headless runner yet (runnable: {})",
            def.name,
            runnable_reports().join(", ")
        ));
    }
    Ok(def.name)
}

/// One-line description of a failed run; "no data" is told apart from other errors.
pub fn describe_error(e: &anyhow::Error) -> String {
    match e.downcast_ref::<NoDataError>() {
        Some(nd) => format!("NO DATA at step '{}': {}", nd.step, nd.message),
        None => format!("ERROR: {e:#}"),
    }
}

/// Printable summary lines of a finished run.
pub fn summary_lines(name: &str, s: &RunSummary) -> Vec<String> {
    let mut v = vec![
        format!("{name} finished (export_date {})", s.export_date),
        format!(
            "  shipments {}, deliveries {}, transfer orders {}",
            s.shipments, s.deliveries, s.transfer_orders
        ),
        format!(
            "  rows: lt23 {}, snr_copy {}, pivot {}",
            s.lt23_rows, s.snr_copy_rows, s.pivot_rows
        ),
    ];
    v.extend(s.outputs.iter().map(|p| format!("  wrote {}", p.display())));
    v
}

/// Printable summary lines of a finished `xdock` run.
pub fn inv_summary_lines(name: &str, s: &InvSummary) -> Vec<String> {
    let mut v = vec![
        format!("{name} finished (date {})", s.export_date),
        format!(
            "  shipments {}, deliveries {}, zmdetpc rows {} ({} deliveries without one)",
            s.shipments, s.deliveries, s.zmdetpc_rows, s.without_zmdetpc
        ),
        format!(
            "  rows: vl06o {}, pivot {} (total {})",
            s.vl06o_rows, s.pivot_rows, s.total
        ),
    ];
    if !s.trailers.is_empty() {
        let t: Vec<String> = s.trailers.iter().map(|(p, n)| format!("{p} {n}")).collect();
        v.push(format!("  trailers (total / 14.5): {}", t.join(", ")));
    }
    v.extend(s.outputs.iter().map(|p| format!("  wrote {}", p.display())));
    v
}

/// Printable summary lines of a finished `misc` run.
pub fn misc_summary_lines(name: &str, s: &InvSummary) -> Vec<String> {
    let mut v = vec![
        format!("{name} finished (date {})", s.export_date),
        format!(
            "  shipments {}, deliveries {}, marked shipping points replaced {}",
            s.shipments, s.deliveries, s.regex_replaced
        ),
        format!(
            "  rows: vl06o {}, pivot {} (total packages {})",
            s.vl06o_rows, s.pivot_rows, s.total
        ),
    ];
    v.extend(s.outputs.iter().map(|p| format!("  wrote {}", p.display())));
    v
}

/// Run report `name` for `date` on a live session and print the summary; returns the files
/// written. Thin: attach/login checks are the caller's; everything else is tested through the
/// pieces above.
pub fn run_report(session: &GuiSession, name: &str, date: &RunDate) -> Result<Vec<PathBuf>> {
    run_report_on(
        session,
        name,
        date,
        crate::utils::cli_overrides::effective_today(),
    )
}

/// Same as [`run_report`] with an explicit `today` (the date folder of the outputs). A per-day
/// iteration captures `today` once so every run and the final merge use the same folder, even
/// across midnight.
pub fn run_report_on(
    session: &GuiSession,
    name: &str,
    date: &RunDate,
    today: chrono::NaiveDate,
) -> Result<Vec<PathBuf>> {
    let name = check_report(name)?;
    let result: Result<(Vec<String>, Vec<PathBuf>)> = match name {
        "mustgo" => {
            let resolved = resolve_from_environment();
            let out = OutputSpec {
                reports_dir: resolved.reports_dir.clone(),
                today,
            };
            announce(name, date, &resolved.cfg.export_dir, &out);
            let mut steps = RealSapSteps::new(session, resolved.cfg);
            run_mustgo(&mut steps, date, &out).map(|s| (summary_lines(name, &s), s.outputs))
        }
        "xdock" => {
            let resolved = resolve_xdock_from_environment();
            let out = OutputSpec {
                reports_dir: resolved.reports_dir.clone(),
                today,
            };
            announce(name, date, &resolved.cfg.export_dir, &out);
            let mut steps = RealSapSteps::new(session, resolved.cfg);
            run_xdock(&mut steps, date, &resolved.sel, &out)
                .map(|s| (inv_summary_lines(name, &s), s.outputs))
        }
        "toyota" => {
            let resolved = resolve_toyota_from_environment();
            let out = OutputSpec {
                reports_dir: resolved.reports_dir.clone(),
                today,
            };
            announce(name, date, &resolved.cfg.export_dir, &out);
            let mut steps = RealSapSteps::new(session, resolved.cfg);
            run_toyota(&mut steps, date, &resolved.sel, &out)
                .map(|s| (inv_summary_lines(name, &s), s.outputs))
        }
        "misc" => {
            let resolved = resolve_misc_from_environment();
            let out = OutputSpec {
                reports_dir: resolved.reports_dir.clone(),
                today,
            };
            announce(name, date, &resolved.cfg.export_dir, &out);
            let mut steps = RealSapSteps::new(session, resolved.cfg);
            run_misc(&mut steps, date, &resolved.sel, &out)
                .map(|s| (misc_summary_lines(name, &s), s.outputs))
        }
        "k2xx" => {
            let resolved = resolve_k2xx_from_environment();
            let out = OutputSpec {
                reports_dir: resolved.reports_dir.clone(),
                today,
            };
            announce(name, date, &resolved.cfg.export_dir, &out);
            let mut steps = RealSapSteps::new(session, resolved.cfg);
            run_k2xx(&mut steps, date, &resolved.sel, &out)
                .map(|s| (k2xx_summary_lines(name, &s), s.outputs))
        }
        "pallets" => {
            let resolved = resolve_pallets_from_environment();
            let out = OutputSpec {
                reports_dir: resolved.reports_dir.clone(),
                today,
            };
            announce(name, date, &resolved.cfg.export_dir, &out);
            let mut steps = RealSapSteps::new(session, resolved.cfg);
            run_pallets(&mut steps, date, &resolved.sel, &out)
                .map(|s| (k2xx_summary_lines(name, &s), s.outputs))
        }
        "dispatches" => resolve_dispatches_from_environment().and_then(|resolved| {
            let out = OutputSpec {
                reports_dir: resolved.reports_dir.clone(),
                today,
            };
            announce(name, date, &resolved.cfg.export_dir, &out);
            let mut steps = RealSapSteps::new(session, resolved.cfg);
            run_dispatches(&mut steps, date, &resolved.sel, &out)
                .map(|s| (dispatches_summary_lines(name, &s), s.outputs))
        }),
        "util" => resolve_util_from_environment().and_then(|resolved| {
            let out = OutputSpec {
                reports_dir: resolved.reports_dir.clone(),
                today,
            };
            announce(name, date, &resolved.cfg.export_dir, &out);
            let mut steps = RealSapSteps::new(session, resolved.cfg);
            run_util(&mut steps, date, &resolved.sel, &out)
                .map(|s| (util_summary_lines(name, &s), s.outputs))
        }),
        "n999" => {
            let resolved = resolve_n999_from_environment();
            let out = OutputSpec {
                reports_dir: resolved.reports_dir.clone(),
                today,
            };
            announce(name, date, &resolved.cfg.export_dir, &out);
            let mut steps = RealSapSteps::new(session, resolved.cfg);
            run_n999(&mut steps, date, &resolved.sel, &out)
                .map(|s| (n999_summary_lines(name, &s), s.outputs))
        }
        "relabel" => {
            let resolved = resolve_relabel_from_environment();
            let out = OutputSpec {
                reports_dir: resolved.reports_dir.clone(),
                today,
            };
            announce(name, date, &resolved.cfg.export_dir, &out);
            let mut steps = RealSapSteps::new(session, resolved.cfg);
            run_relabel(&mut steps, date, &resolved.sel, &out)
                .map(|s| (relabel_summary_lines(name, &s), s.outputs))
        }
        "repack" => {
            let resolved = resolve_repack_from_environment();
            let out = OutputSpec {
                reports_dir: resolved.reports_dir.clone(),
                today,
            };
            announce(name, date, &resolved.cfg.export_dir, &out);
            let mut steps = RealSapSteps::new(session, resolved.cfg);
            run_repack(&mut steps, date, &resolved.sel, &out)
                .map(|s| (repack_summary_lines(name, &s), s.outputs))
        }
        "nc_tsp" => resolve_nc_tsp_from_environment().and_then(|resolved| {
            let out = OutputSpec {
                reports_dir: resolved.reports_dir.clone(),
                today,
            };
            announce(name, date, &resolved.cfg.export_dir, &out);
            let mut steps = RealSapSteps::new(session, resolved.cfg);
            run_nc_tsp(&mut steps, date, &resolved.sel, &out)
                .map(|s| (nc_tsp_summary_lines(name, date, &s), s.outputs))
        }),
        "redtag" => resolve_redtag_from_environment().and_then(|resolved| {
            let out = OutputSpec {
                reports_dir: resolved.reports_dir.clone(),
                today,
            };
            announce(name, date, &resolved.cfg.export_dir, &out);
            let mut steps = RealSapSteps::new(session, resolved.cfg);
            run_redtag(&mut steps, date, &resolved.sel, &out)
                .map(|s| (redtag_summary_lines(name, date, &s), s.outputs))
        }),
        "nc_masterpack" => resolve_nc_masterpack_from_environment().and_then(|resolved| {
            let out = OutputSpec {
                reports_dir: resolved.reports_dir.clone(),
                today,
            };
            announce(name, date, &resolved.cfg.export_dir, &out);
            let mut steps = RealSapSteps::new(session, resolved.cfg);
            run_nc_masterpack(&mut steps, date, &resolved.sel, &out)
                .map(|s| (nc_masterpack_summary_lines(name, date, &s), s.outputs))
        }),
        "inb_tsp" => resolve_inb_tsp_from_environment().and_then(|resolved| {
            let out = OutputSpec {
                reports_dir: resolved.reports_dir.clone(),
                today,
            };
            announce(name, date, &resolved.cfg.export_dir, &out);
            let mut steps = RealSapSteps::new(session, resolved.cfg);
            run_inb_tsp(&mut steps, date, &resolved.sel, &out)
                .map(|s| (inb_tsp_summary_lines(name, date, &s), s.outputs))
        }),
        "add_del" => {
            let resolved = resolve_add_del_from_environment();
            let out = OutputSpec {
                reports_dir: resolved.reports_dir.clone(),
                today,
            };
            announce(name, date, &resolved.cfg.export_dir, &out);
            let mut steps = RealSapSteps::new(session, resolved.cfg);
            run_add_del(&mut steps, date, &resolved.sel, &out)
                .map(|s| (add_del_summary_lines(name, &s), s.outputs))
        }
        "rma" => resolve_rma_from_environment().and_then(|resolved| {
            let out = OutputSpec {
                reports_dir: resolved.reports_dir.clone(),
                today,
            };
            announce(name, date, &resolved.cfg.export_dir, &out);
            let mut steps = RealSapSteps::new(session, resolved.cfg);
            run_rma(&mut steps, date, &resolved.sel, &out)
                .map(|s| (rma_summary_lines(name, &s), s.outputs))
        }),
        other => Err(anyhow!("no runner for '{other}'")),
    };
    match result {
        Ok((lines, outputs)) => {
            for l in lines {
                println!("{l}");
            }
            Ok(outputs)
        }
        Err(e) => {
            eprintln!("{}", describe_error(&e));
            Err(e)
        }
    }
}

fn announce(name: &str, date: &RunDate, export_dir: &str, out: &OutputSpec) {
    println!(
        "Running report '{name}' for {} (exports under {export_dir}, outputs under {})",
        super::runner::export_date_label(date),
        out.reports_dir.display()
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::zmdesnr_activity::LayoutChoice;

    fn section(t: &str) -> Option<toml::Value> {
        Some(toml::from_str::<toml::Value>(t).unwrap())
    }

    #[test]
    fn defaults() {
        let r = resolve_mustgo(&ResolveInput::default());
        let d = MustgoSapConfig::default();
        assert_eq!(r.cfg.vt11_variant, d.vt11_variant);
        assert_eq!(r.cfg.zmdesnr_layout, "ZMDESNR_MUSTGO_LAYOUT");
        assert_eq!(r.cfg.lt23_layout, "LT23_MUSTGO_LAYOUT");
        assert!(r.cfg.lt23_create_layout_columns.is_none());
        assert!(r.cfg.delete_exports && r.cfg.ignore_display_error);
        assert_eq!(r.reports_dir, PathBuf::from("reports"));
        assert_eq!(r.cfg.export_dir, "reports");
        assert_eq!(r.cfg.raw.date_format, "%Y-%m-%d");
    }

    #[test]
    fn precedence_cli_over_section_over_global() {
        let input = ResolveInput {
            cli_reports_dir: Some("C:/cli".into()),
            global_reports_dir: Some("C:/global".into()),
            cli_date_format: Some("mm/dd/yyyy".into()),
            global_date_format: Some("yyyy-mm-dd".into()),
            cli_ignore_display_error: Some(false),
            cli_date_range_buffer: None,
            section: section(
                "vt11_variant = \"V1\"\nwarehouse = \"E02\"\ndelete_exports = false\nignore_display_error = true\nlt23_create_layout = true\n",
            ),
        };
        let r = resolve_mustgo(&input);
        assert_eq!(r.reports_dir, PathBuf::from("C:/cli"));
        assert_eq!(r.cfg.export_dir, "C:/cli");
        assert_eq!(r.cfg.date_format.as_deref(), Some("mm/dd/yyyy"));
        assert_eq!(r.cfg.raw.date_format, "%m/%d/%Y");
        assert!(!r.cfg.ignore_display_error, "CLI beats the section");
        assert_eq!(r.cfg.vt11_variant, "V1");
        assert_eq!(r.cfg.warehouse, "E02");
        assert!(!r.cfg.delete_exports);
        assert_eq!(r.cfg.lt23_create_layout_columns.as_ref().unwrap().len(), 11);

        let g = resolve_mustgo(&ResolveInput {
            global_reports_dir: Some("C:/global".into()),
            global_date_format: Some("dd-mm-yyyy".into()),
            ..ResolveInput::default()
        });
        assert_eq!(g.reports_dir, PathBuf::from("C:/global"));
        assert_eq!(g.cfg.raw.date_format, "%d-%m-%Y");
    }

    #[test]
    fn blank_values_fall_through() {
        let r = resolve_mustgo(&ResolveInput {
            cli_reports_dir: Some("  ".into()),
            section: section("vt11_variant = \"\"\nwarehouse = 5\n"),
            ..ResolveInput::default()
        });
        assert_eq!(r.reports_dir, PathBuf::from("reports"));
        assert_eq!(r.cfg.vt11_variant, "VT11_XDOCK_VARIANT");
        assert_eq!(r.cfg.warehouse, "WH01", "wrong type is ignored");
    }

    #[test]
    fn xdock_defaults_and_precedence() {
        let r = resolve_xdock(&ResolveInput::default());
        assert_eq!(r.sel, InvSelection::xdock());
        assert_eq!(r.sel.vt11_variant, "VT11_XDOCK_VARIANT");
        assert_eq!(r.sel.vt11_layout, "VT11_LAYOUT");
        assert_eq!(r.sel.vl06o_layout, "VL06O_XDOCK_LAYOUT");
        assert_eq!(r.sel.zmdetpc_variant, "ZMDETPC_VARIANT");
        assert_eq!(r.reports_dir, PathBuf::from("reports"));
        assert!(r.cfg.delete_exports && r.cfg.ignore_display_error);

        let r = resolve_xdock(&ResolveInput {
            cli_reports_dir: Some("C:/cli".into()),
            global_reports_dir: Some("C:/global".into()),
            cli_date_format: Some("mm/dd/yyyy".into()),
            cli_ignore_display_error: Some(false),
            section: section(
                "zmdetpc_variant = \"MYVAR\"\nvl06o_layout = \"xd2\"\nvt11_layout = \"\"\ndelete_exports = false\nignore_display_error = true\n",
            ),
            ..ResolveInput::default()
        });
        assert_eq!(r.reports_dir, PathBuf::from("C:/cli"));
        assert_eq!(r.cfg.date_format.as_deref(), Some("mm/dd/yyyy"));
        assert!(!r.cfg.ignore_display_error, "CLI beats the section");
        assert!(!r.cfg.delete_exports);
        assert_eq!(r.sel.zmdetpc_variant, "MYVAR");
        assert_eq!(r.sel.vl06o_layout, "xd2");
        assert_eq!(
            r.sel.vt11_layout, "VT11_LAYOUT",
            "blank value falls through"
        );
        assert_eq!(r.sel.vt11_variant, "VT11_XDOCK_VARIANT");
    }

    #[test]
    fn date_range_buffer_default_and_override() {
        // nothing set: no explicit value (the per-tcode defaults apply later)
        assert_eq!(
            resolve_xdock(&ResolveInput::default())
                .cfg
                .date_range_buffer,
            None
        );
        let r = resolve_toyota(&ResolveInput {
            section: section("date_range_buffer = 5\n"),
            ..ResolveInput::default()
        });
        assert_eq!(r.cfg.date_range_buffer, Some(5));
        // the CLI flag beats the section, and 0 is a valid value (no buffer)
        let r = resolve_toyota(&ResolveInput {
            cli_date_range_buffer: Some(0),
            section: section("date_range_buffer = 5\n"),
            ..ResolveInput::default()
        });
        assert_eq!(r.cfg.date_range_buffer, Some(0));
        let r = resolve_xdock(&ResolveInput {
            cli_date_range_buffer: Some(7),
            ..ResolveInput::default()
        });
        assert_eq!(r.cfg.date_range_buffer, Some(7));
        // a wrong type is ignored
        let r = resolve_xdock(&ResolveInput {
            section: section("date_range_buffer = \"x\"\n"),
            ..ResolveInput::default()
        });
        assert_eq!(r.cfg.date_range_buffer, None);
    }

    #[test]
    fn toyota_defaults_and_precedence() {
        let r = resolve_toyota(&ResolveInput::default());
        assert_eq!(r.sel, InvSelection::toyota());
        assert_eq!(r.sel.vt11_variant, "VT11_TOYOTA_VARIANT");
        assert_eq!(r.sel.vt11_layout, "VT11_LAYOUT");
        assert_eq!(r.sel.vl06o_layout, "VL06O_XDOCK_LAYOUT");
        assert_eq!(r.sel.zmdetpc_variant, "ZMDETPC_VARIANT");
        let r = resolve_toyota(&ResolveInput {
            section: section("vt11_variant = \"MYTOYO\"\n"),
            ..ResolveInput::default()
        });
        assert_eq!(r.sel.vt11_variant, "MYTOYO");
        // xdock keeps its own default
        assert_eq!(
            resolve_xdock(&ResolveInput::default()).sel.vt11_variant,
            "VT11_XDOCK_VARIANT"
        );
    }

    fn nc_layouts(columns: &str) -> crate::utils::layout_store::LayoutStore {
        crate::utils::layout_store::LayoutStore::from_toml_str(&format!(
            "[layouts.ZMDESNR.nc_mp]\ncolumns = {columns}\n"
        ))
        .unwrap()
    }

    #[test]
    fn nc_tsp_defaults_precedence_and_summary() {
        let l = nc_layouts("[\"Serial #\", \"Pallet\"]");
        let r = resolve_nc_tsp(&ResolveInput::default(), &l).unwrap();
        assert_eq!(r.sel.variant, "ZMDESNR_NC_TSP_VARIANT");
        assert_eq!(r.sel.layout_columns, ["Serial #", "Pallet"]);
        assert_eq!(r.sel.rules, NcTspRules::default());
        assert_eq!(r.sel.rules.excluded_containers, ["KC*"]);
        assert_eq!(r.reports_dir, PathBuf::from("reports"));
        let r = resolve_nc_tsp(
            &ResolveInput {
                cli_reports_dir: Some("C:/cli".into()),
                global_reports_dir: Some("C:/global".into()),
                cli_date_format: Some("mm/dd/yyyy".into()),
                section: section(
                    "variant = \"V9\"\nstatus = \"ABC\"\nwarehouse = \"W2\"\nexcluded_containers = [\"X*\", \"Y?\"]\n",
                ),
                ..ResolveInput::default()
            },
            &l,
        )
        .unwrap();
        assert_eq!(r.sel.variant, "V9");
        assert_eq!(r.sel.rules.status, "ABC");
        assert_eq!(r.sel.rules.warehouse, "W2");
        assert_eq!(r.sel.rules.excluded_containers, ["X*", "Y?"]);
        assert_eq!(r.reports_dir, PathBuf::from("C:/cli"));
        assert_eq!(r.cfg.date_format.as_deref(), Some("mm/dd/yyyy"));
        // a wrong type or an empty list keeps the default
        let r = resolve_nc_tsp(
            &ResolveInput {
                section: section("excluded_containers = []\nstatus = 5\n"),
                ..ResolveInput::default()
            },
            &l,
        )
        .unwrap();
        assert_eq!(r.sel.rules, NcTspRules::default());
        assert_eq!(check_report("NC_TSP").unwrap(), "nc_tsp");

        let day = |d: u32| chrono::NaiveDate::from_ymd_opt(2026, 11, d).unwrap();
        let sum = NcTspSummary {
            outputs: vec![PathBuf::from("n.tsv")],
            raw_rows: 10,
            orig_rows: 8,
            tsp_rows: 4,
            main_rows: 3,
            pivot_rows: 2,
            plants: 2,
        };
        let one = nc_tsp_summary_lines("nc_tsp", &RunDate::single(day(30)), &sum);
        assert!(one[0].contains("2026-11-30") && !one[0].contains(".."));
        assert!(one[1].contains("export 10") && one[1].contains("main 3"));
        assert!(one.last().unwrap().contains("n.tsv"));
        let range = RunDate {
            date1: day(24),
            date2: Some(day(30)),
        };
        assert!(nc_tsp_summary_lines("nc_tsp", &range, &sum)[0].contains("2026-11-24..2026-11-30"));
    }

    #[test]
    fn nc_tsp_layout_problems_are_clear_errors() {
        let input = ResolveInput::default();
        let none = crate::utils::layout_store::LayoutStore::default();
        let e = resolve_nc_tsp(&input, &none).unwrap_err().to_string();
        assert!(e.contains("[layouts.ZMDESNR.nc_mp]"), "{e}");
        let e = resolve_nc_tsp(&input, &nc_layouts("[]"))
            .unwrap_err()
            .to_string();
        assert!(e.contains("nc_mp"), "{e}");
        let e = resolve_nc_tsp(&input, &nc_layouts("[\"Serial #\", \"\"]"))
            .unwrap_err()
            .to_string();
        assert!(e.contains("blank column title"), "{e}");
    }

    #[test]
    fn rma_defaults_precedence_and_summary() {
        let d = RmaSelection::default();
        let r = resolve_rma(&ResolveInput::default()).unwrap();
        assert_eq!(r.sel, d);
        assert_eq!(r.sel.date_field, Vt11DateField::ActualEnd);
        assert_eq!(r.sel.zvt11_days, 100);
        let r = resolve_rma(&ResolveInput {
            section: section(
                "date_field = \"created\"\nvt11_variant = \"A\"\nvl06o_variant = \"B\"\nvl06o_layout = \"C\"\nzvt11_variant = \"D\"\nzvt11_layout = \"E\"\nzvt11_days = 7\nzmdetpc_variant = \"F\"\n",
            ),
            ..ResolveInput::default()
        })
        .unwrap();
        assert_eq!(
            r.sel,
            RmaSelection {
                date_field: Vt11DateField::Created,
                vt11_variant: "A".into(),
                vl06o_variant: "B".into(),
                vl06o_layout: "C".into(),
                zvt11_variant: "D".into(),
                zvt11_layout: "E".into(),
                zvt11_days: 7,
                zmdetpc_variant: "F".into(),
            }
        );
        for bad in ["\"Created\"", "\"end\"", "\"\"", "1", "true"] {
            let e = resolve_rma(&ResolveInput {
                section: section(&format!("date_field = {bad}\n")),
                ..ResolveInput::default()
            })
            .unwrap_err()
            .to_string();
            assert!(e.contains("date_field"), "{bad}: {e}");
        }
        assert_eq!(check_report("RMA").unwrap(), "rma");

        let sum = RmaSummary {
            export_date: "WK_49".into(),
            zvt11_empty: true,
            outputs: vec![PathBuf::from("r.tsv")],
            ..RmaSummary::default()
        };
        let lines = rma_summary_lines("rma", &sum);
        assert!(lines[0].contains("WK_49"));
        assert!(lines.iter().any(|l| l.contains("WARNING: ZVT11")));
        assert!(lines.last().unwrap().contains("r.tsv"));
    }

    fn rtg_layouts(columns: &str) -> crate::utils::layout_store::LayoutStore {
        crate::utils::layout_store::LayoutStore::from_toml_str(&format!(
            "[layouts.ZMDESNR.rtg]\ncolumns = {columns}\n"
        ))
        .unwrap()
    }

    #[test]
    fn redtag_defaults_precedence_and_summary() {
        let l = rtg_layouts("[\"Serial #\", \"Pallet\"]");
        let input = |text: &str| ResolveInput {
            section: section(text),
            ..ResolveInput::default()
        };
        let r = resolve_redtag(&input("created_by = [\"USER01\", \" USER02 \"]\n"), &l).unwrap();
        assert_eq!(r.sel.variant, "ZMDESNR_REDTAG_VARIANT");
        assert_eq!(r.sel.layout_columns, ["Serial #", "Pallet"]);
        assert_eq!(r.sel.rules.status, "ASH");
        assert_eq!(r.sel.rules.created_by, ["USER01", "USER02"]);
        let r = resolve_redtag(
            &input("variant = \"V9\"\nstatus = \"ABC\"\ncreated_by = [\"U\"]\n"),
            &l,
        )
        .unwrap();
        assert_eq!(
            (r.sel.variant.as_str(), r.sel.rules.status.as_str()),
            ("V9", "ABC")
        );
        assert_eq!(check_report("REDTAG").unwrap(), "redtag");

        let sum = RedtagSummary {
            outputs: vec![PathBuf::from("r.tsv")],
            raw_rows: 10,
            zmdesnr_rows: 3,
            pivot_rows: 2,
            plants: 2,
        };
        let day = chrono::NaiveDate::from_ymd_opt(2026, 11, 30).unwrap();
        let lines = redtag_summary_lines("redtag", &RunDate::single(day), &sum);
        assert!(lines[0].contains("2026-11-30") && !lines[0].contains(".."));
        assert!(lines[1].contains("export 10") && lines[1].contains("zmdesnr 3"));
        assert!(lines.last().unwrap().contains("r.tsv"));
    }

    #[test]
    fn redtag_config_problems_are_clear_errors() {
        let l = rtg_layouts("[\"Serial #\"]");
        for text in [
            "",
            "created_by = []\n",
            "created_by = [\" \"]\n",
            "created_by = \"U\"\n",
        ] {
            let input = ResolveInput {
                section: section(text),
                ..ResolveInput::default()
            };
            let e = resolve_redtag(&input, &l).unwrap_err().to_string();
            assert!(e.contains("created_by"), "{text:?}: {e}");
        }
        let input = ResolveInput {
            section: section("created_by = [\"U\"]\n"),
            ..ResolveInput::default()
        };
        let none = crate::utils::layout_store::LayoutStore::default();
        let e = resolve_redtag(&input, &none).unwrap_err().to_string();
        assert!(e.contains("[layouts.ZMDESNR.rtg]"), "{e}");
        assert!(resolve_redtag(&input, &rtg_layouts("[]")).is_err());
        let e = resolve_redtag(&input, &rtg_layouts("[\"Serial #\", \"\"]"))
            .unwrap_err()
            .to_string();
        assert!(e.contains("blank column title"), "{e}");
    }

    #[test]
    fn nc_masterpack_defaults_precedence_and_summary() {
        let l = nc_layouts("[\"Serial #\", \"Pallet\"]");
        let r = resolve_nc_masterpack(&ResolveInput::default(), &l).unwrap();
        assert_eq!(r.sel.tsp_variant, "ZMDESNR_NC_MP_TSP_VARIANT");
        assert_eq!(r.sel.ash_variant, "ZMDESNR_NC_MP_ASH_VARIANT");
        assert_eq!(r.sel.pal_variant, "ZMDESNR_NC_MP_PAL_VARIANT");
        assert_eq!(r.sel.layout_columns, ["Serial #", "Pallet"]);
        assert_eq!(r.sel.rules, NcMasterpackRules::default());
        assert_eq!(r.reports_dir, PathBuf::from("reports"));
        let r = resolve_nc_masterpack(
            &ResolveInput {
                cli_reports_dir: Some("C:/cli".into()),
                global_reports_dir: Some("C:/global".into()),
                section: section(
                    "tsp_variant = \"V1\"\nash_variant = \"V2\"\npal_variant = \"V3\"\nwarehouse = \"W2\"\nexcluded_plants = [\"P9\", \"Q*\"]\nexcluded_containers = [\"X*\"]\nmin_gross_weight = 12.5\n",
                ),
                ..ResolveInput::default()
            },
            &l,
        )
        .unwrap();
        assert_eq!(
            (
                r.sel.tsp_variant.as_str(),
                r.sel.ash_variant.as_str(),
                r.sel.pal_variant.as_str()
            ),
            ("V1", "V2", "V3")
        );
        assert_eq!(r.sel.rules.warehouse, "W2");
        assert_eq!(r.sel.rules.excluded_plants, ["P9", "Q*"]);
        assert_eq!(r.sel.rules.excluded_containers, ["X*"]);
        assert_eq!(r.sel.rules.min_gross_weight, 12.5);
        assert_eq!(r.reports_dir, PathBuf::from("C:/cli"));
        // an integer weight is accepted; a wrong type or an empty list keeps the default
        let r = resolve_nc_masterpack(
            &ResolveInput {
                section: section("min_gross_weight = 75\nexcluded_plants = []\nwarehouse = 5\n"),
                ..ResolveInput::default()
            },
            &l,
        )
        .unwrap();
        assert_eq!(r.sel.rules.min_gross_weight, 75.0);
        assert_eq!(
            r.sel.rules.excluded_plants,
            NcMasterpackRules::default().excluded_plants
        );
        assert_eq!(
            r.sel.rules.warehouse,
            NcMasterpackRules::default().warehouse
        );
        let r = resolve_nc_masterpack(
            &ResolveInput {
                section: section("min_gross_weight = \"x\"\n"),
                ..ResolveInput::default()
            },
            &l,
        )
        .unwrap();
        assert_eq!(r.sel.rules.min_gross_weight, 60.0);
        assert_eq!(check_report("NC_MASTERPACK").unwrap(), "nc_masterpack");

        let day = |d: u32| chrono::NaiveDate::from_ymd_opt(2026, 11, d).unwrap();
        let sum = NcMasterpackSummary {
            outputs: vec![PathBuf::from("n.tsv")],
            raw_tsp_rows: 10,
            raw_ash_rows: 9,
            raw_pal_rows: 8,
            tsp_rows: 4,
            pal_rows: 3,
            ash_rows: 2,
            pivot_rows: 1,
        };
        let one = nc_masterpack_summary_lines("nc_masterpack", &RunDate::single(day(30)), &sum);
        assert!(one[0].contains("2026-11-30") && !one[0].contains(".."));
        assert!(one[1].contains("tsp 10") && one[1].contains("ash 2"));
        assert!(one.last().unwrap().contains("n.tsv"));
        let range = RunDate {
            date1: day(24),
            date2: Some(day(30)),
        };
        assert!(
            nc_masterpack_summary_lines("nc_masterpack", &range, &sum)[0]
                .contains("2026-11-24..2026-11-30")
        );
    }

    #[test]
    fn nc_masterpack_layout_problems_are_clear_errors() {
        let input = ResolveInput::default();
        let none = crate::utils::layout_store::LayoutStore::default();
        let e = resolve_nc_masterpack(&input, &none)
            .unwrap_err()
            .to_string();
        assert!(e.contains("[layouts.ZMDESNR.nc_mp]"), "{e}");
        let e = resolve_nc_masterpack(&input, &nc_layouts("[]"))
            .unwrap_err()
            .to_string();
        assert!(e.contains("nc_mp"), "{e}");
        let e = resolve_nc_masterpack(&input, &nc_layouts("[\"Serial #\", \"\"]"))
            .unwrap_err()
            .to_string();
        assert!(e.contains("blank column title"), "{e}");
    }

    fn inb_layouts(columns: &str) -> crate::utils::layout_store::LayoutStore {
        crate::utils::layout_store::LayoutStore::from_toml_str(&format!(
            "[layouts.ZMDESNR.u_activity]\ncolumns = {columns}\n"
        ))
        .unwrap()
    }

    #[test]
    fn add_del_defaults_precedence_and_summary() {
        let d = AddDelSelection::default();
        let r = resolve_add_del(&ResolveInput::default());
        assert_eq!(r.sel, d);
        assert_eq!(r.sel.vt11_variant, "VT11_ADD_DEL_VARIANT");
        assert_eq!(r.sel.vl06o_variant, "");
        assert_eq!(r.sel.zvt11_days, 100);
        assert_eq!(r.sel.vt22_layout, "VT22_ADD_DEL_LAYOUT");
        let r = resolve_add_del(&ResolveInput {
            cli_reports_dir: Some("C:/cli".into()),
            global_reports_dir: Some("C:/global".into()),
            section: section(
                "vt11_variant = \"V1\"\nvt11_layout = \"L1\"\nvl06o_variant = \"V2\"\nvl06o_layout = \"L2\"\nzvt11_variant = \"V3\"\nzvt11_layout = \"L3\"\nzvt11_days = 7\nvt22_variant = \"V4\"\nvt22_layout = \"L4\"\nzmdetpc_variant = \"V5\"",
            ),
            ..ResolveInput::default()
        });
        assert_eq!(
            r.sel,
            AddDelSelection {
                vt11_variant: "V1".into(),
                vt11_layout: "L1".into(),
                vl06o_variant: "V2".into(),
                vl06o_layout: "L2".into(),
                zvt11_variant: "V3".into(),
                zvt11_layout: "L3".into(),
                zvt11_days: 7,
                vt22_variant: "V4".into(),
                vt22_layout: "L4".into(),
                zmdetpc_variant: "V5".into(),
            }
        );
        assert_eq!(r.reports_dir, PathBuf::from("C:/cli"));
        // [global] reports dir without a CLI one; a negative day count is ignored
        let r = resolve_add_del(&ResolveInput {
            global_reports_dir: Some("C:/global".into()),
            section: section("zvt11_days = -3"),
            ..ResolveInput::default()
        });
        assert_eq!(r.reports_dir, PathBuf::from("C:/global"));
        assert_eq!(r.sel.zvt11_days, 100);
        assert_eq!(check_report("ADD_DEL").unwrap(), "add_del");
        assert!(runnable_reports().contains(&"add_del"));

        let sum = AddDelSummary {
            export_date: "WK_48".into(),
            shipments: 5,
            deliveries: 9,
            zvt11_rows: 8,
            total: "8".into(),
            outputs: vec![PathBuf::from("x.tsv")],
            ..AddDelSummary::default()
        };
        let lines = add_del_summary_lines("add_del", &sum);
        assert!(lines[0].contains("WK_48"));
        assert!(lines
            .iter()
            .any(|l| l.contains("zvt11 8") && l.contains("total 8")));
        assert!(lines.last().unwrap().contains("x.tsv"));
        assert!(!lines.iter().any(|l| l.contains("WARNING")));
        let warn = AddDelSummary {
            zvt11_empty: true,
            ..sum.clone()
        };
        assert!(add_del_summary_lines("add_del", &warn)
            .iter()
            .any(|l| l.contains("ZVT11 returned no data")));
        let warn = AddDelSummary {
            vt22_empty: true,
            ..sum
        };
        assert!(add_del_summary_lines("add_del", &warn)
            .iter()
            .any(|l| l.contains("VT22 returned no changes")));
    }

    #[test]
    fn inb_tsp_layout_keeps_a_repeated_title_as_two_columns() {
        // SAP lists two columns titled `Storage Bin`; the layout asks for both
        let l = inb_layouts("[\"LM Serial\", \"Storage Bin\", \"\", \"Storage Bin\"]");
        let r = resolve_inb_tsp(&ResolveInput::default(), &l).unwrap();
        assert_eq!(
            r.sel.layout,
            LayoutChoice::OnTheFly(vec![
                "LM Serial".into(),
                "Storage Bin".into(),
                "".into(),
                "Storage Bin".into()
            ])
        );
    }

    #[test]
    fn inb_tsp_defaults_precedence_and_summary() {
        let l = inb_layouts("[\"LM Serial\", \"\", \"Status\"]");
        let r = resolve_inb_tsp(&ResolveInput::default(), &l).unwrap();
        assert_eq!(r.sel.variant, "ZMDESNR_INB_TSP_VARIANT");
        // the blank title is kept (the customer column of the export)
        assert_eq!(
            r.sel.layout,
            LayoutChoice::OnTheFly(vec!["LM Serial".into(), "".into(), "Status".into()])
        );
        assert_eq!(r.sel.rules, InbTspRules::default());
        assert_eq!(r.sel.rules.storage_locations, [4, 11]);
        assert_eq!(r.reports_dir, PathBuf::from("reports"));
        let r = resolve_inb_tsp(
            &ResolveInput {
                cli_reports_dir: Some("C:/cli".into()),
                section: section(
                    "variant = \"V9\"\nexclude_plants = [\"PL90\"]\nignore_bins = [\"XA-\", \"XB-\"]\nstorage_locations = [7, 8]\ndedup_seconds = 30\ndrop_nonblank_parent = false\n",
                ),
                ..ResolveInput::default()
            },
            &l,
        )
        .unwrap();
        assert_eq!(r.sel.variant, "V9");
        assert_eq!(r.sel.rules.exclude_plants, ["PL90"]);
        assert_eq!(r.sel.rules.ignore_bins, ["XA-", "XB-"]);
        assert_eq!(r.sel.rules.storage_locations, [7, 8]);
        assert_eq!(r.sel.rules.dedup_seconds, 30);
        assert!(!r.sel.rules.drop_nonblank_parent);
        assert_eq!(r.reports_dir, PathBuf::from("C:/cli"));
        // wrong types / empty lists / a negative number keep the defaults
        let r = resolve_inb_tsp(
            &ResolveInput {
                section: section(
                    "exclude_plants = []\nstorage_locations = [-1]\ndedup_seconds = -5\ndrop_nonblank_parent = \"x\"\n",
                ),
                ..ResolveInput::default()
            },
            &l,
        )
        .unwrap();
        assert_eq!(r.sel.rules, InbTspRules::default());
        assert_eq!(check_report("INB_TSP").unwrap(), "inb_tsp");

        let day = |d: u32| chrono::NaiveDate::from_ymd_opt(2026, 11, d).unwrap();
        let sum = InbTspSummary {
            outputs: vec![PathBuf::from("i.tsv")],
            raw_rows: 10,
            orig_rows: 10,
            filtered_rows: 4,
            pivot_rows: 2,
            plants: 3,
            layout: "saved layout 'U_ACT'".into(),
        };
        let one = inb_tsp_summary_lines("inb_tsp", &RunDate::single(day(30)), &sum);
        assert!(one
            .iter()
            .any(|l| l.contains("layout: saved layout 'U_ACT'")));
        assert!(one[0].contains("2026-11-30") && !one[0].contains(".."));
        assert!(one[1].contains("export 10") && one[1].contains("filtered 4"));
        assert!(one.last().unwrap().contains("i.tsv"));
        let range = RunDate {
            date1: day(24),
            date2: Some(day(30)),
        };
        assert!(
            inb_tsp_summary_lines("inb_tsp", &range, &sum)[0].contains("2026-11-24..2026-11-30")
        );
    }

    #[test]
    fn inb_tsp_saved_layout_needs_no_layouts_section() {
        let none = crate::utils::layout_store::LayoutStore::default();
        let input = |t: &str| ResolveInput {
            section: section(t),
            ..ResolveInput::default()
        };
        // `layout = "NAME"` selects the saved layout; no [layouts.*] section needed
        let r = resolve_inb_tsp(
            &input(
                "layout = \"  U_ACT \"
variant = \"V1\"
",
            ),
            &none,
        )
        .unwrap();
        assert_eq!(r.sel.layout, LayoutChoice::Saved("U_ACT".into()));
        assert_eq!(r.sel.variant, "V1");
        // the saved name wins over an existing [layouts] section
        let l = inb_layouts("[\"LM Serial\"]");
        let r = resolve_inb_tsp(
            &input(
                "layout = \"U_ACT\"
",
            ),
            &l,
        )
        .unwrap();
        assert_eq!(r.sel.layout, LayoutChoice::Saved("U_ACT".into()));
        // blank = not set: back to the on-the-fly columns (and its errors)
        let r = resolve_inb_tsp(
            &input(
                "layout = \"  \"
",
            ),
            &l,
        )
        .unwrap();
        assert_eq!(
            r.sel.layout,
            LayoutChoice::OnTheFly(vec!["LM Serial".into()])
        );
        let e = resolve_inb_tsp(
            &input(
                "layout = \"\"
",
            ),
            &none,
        )
        .unwrap_err()
        .to_string();
        assert!(e.contains("u_activity") && e.contains("layout ="), "{e}");
        // a non-string value is an error, not a silent fallback
        let e = resolve_inb_tsp(
            &input(
                "layout = 5
",
            ),
            &l,
        )
        .unwrap_err()
        .to_string();
        assert!(e.contains("layout must be a string"), "{e}");
    }

    #[test]
    fn inb_tsp_layout_problems_are_clear_errors() {
        let input = ResolveInput::default();
        let none = crate::utils::layout_store::LayoutStore::default();
        let e = resolve_inb_tsp(&input, &none).unwrap_err().to_string();
        assert!(e.contains("[layouts.ZMDESNR.u_activity]"), "{e}");
        let e = resolve_inb_tsp(&input, &inb_layouts("[]"))
            .unwrap_err()
            .to_string();
        assert!(e.contains("u_activity"), "{e}");
    }

    #[test]
    fn misc_defaults_and_summary() {
        let r = resolve_misc(&ResolveInput::default());
        assert_eq!(r.sel, InvSelection::misc());
        assert_eq!(r.sel.vt11_variant, "VT11_MISC_VARIANT");
        assert_eq!(r.sel.vt11_layout, "VT11_LAYOUT");
        assert_eq!(r.sel.vl06o_layout, "VL06O_INV_LAYOUT");
        let r = resolve_misc(&ResolveInput {
            section: section("vl06o_layout = \"inv2\"\n"),
            ..ResolveInput::default()
        });
        assert_eq!(r.sel.vl06o_layout, "inv2");
        assert_eq!(check_report("MISC").unwrap(), "misc");
        let s = InvSummary {
            outputs: vec![PathBuf::from("m.tsv")],
            export_date: "2026-11-05".into(),
            shipments: 3,
            deliveries: 3,
            vl06o_rows: 3,
            pivot_rows: 2,
            total: "2".into(),
            regex_replaced: 1,
            ..InvSummary::default()
        };
        let l = misc_summary_lines("misc", &s);
        assert!(l[1].contains("replaced 1") && l[2].contains("pivot 2"));
        assert!(!l.iter().any(|x| x.contains("zmdetpc")));
        assert!(l.last().unwrap().contains("m.tsv"));
    }

    #[test]
    fn k2xx_defaults_precedence_and_summary() {
        let r = resolve_k2xx(&ResolveInput::default());
        assert_eq!(r.sel, K2xxSelection::default());
        assert_eq!(r.sel.vt11_variant, "VT11_K2XX_VARIANT");
        assert_eq!(r.sel.vt11_layout, "VT11_LAYOUT");
        assert!(r.sel.monday_include_sunday);
        assert_eq!(r.sel.vl06o_layout, "VL06O_K2XX_LAYOUT");
        assert_eq!(r.sel.zvt11_variant, "ZVT11_K2XX_VARIANT");
        assert_eq!(r.sel.zvt11_layout, "ZVT11_K2XX_LAYOUT");
        assert_eq!(r.sel.zvt11_days, 100);
        assert_eq!(r.sel.zmdetpc_variant, "ZMDETPC_VARIANT");
        assert_eq!(r.reports_dir, PathBuf::from("reports"));

        let r = resolve_k2xx(&ResolveInput {
            cli_reports_dir: Some("C:/cli".into()),
            cli_ignore_display_error: Some(false),
            section: section(
                "vt11_variant = \"V\"\nmonday_include_sunday = false\nzvt11_variant = \"Z\"\nzvt11_layout = \"\"\nzvt11_days = 30\nvl06o_layout = \"p2\"\ndelete_exports = false\ndate_range_buffer = 2\n",
            ),
            ..ResolveInput::default()
        });
        assert_eq!(r.reports_dir, PathBuf::from("C:/cli"));
        assert!(!r.cfg.ignore_display_error && !r.cfg.delete_exports);
        assert_eq!(r.cfg.date_range_buffer, Some(2));
        assert_eq!(r.sel.vt11_variant, "V");
        assert!(!r.sel.monday_include_sunday);
        assert_eq!(r.sel.zvt11_variant, "Z");
        assert_eq!(
            r.sel.zvt11_layout, "ZVT11_K2XX_LAYOUT",
            "blank value falls through"
        );
        assert_eq!(r.sel.zvt11_days, 30);
        assert_eq!(r.sel.vl06o_layout, "p2");
        // a negative or wrongly typed day count is ignored
        for bad in ["zvt11_days = -1\n", "zvt11_days = \"x\"\n"] {
            let r = resolve_k2xx(&ResolveInput {
                section: section(bad),
                ..ResolveInput::default()
            });
            assert_eq!(r.sel.zvt11_days, 100);
        }

        assert_eq!(check_report(" K2XX ").unwrap(), "k2xx");
        let s = K2xxSummary {
            outputs: vec![PathBuf::from("k.tsv")],
            export_date: "2026-11-05".into(),
            shipments: 54,
            deliveries: 107,
            zvt11_rows: 409,
            zmdetpc_rows: 106,
            without_zmdetpc: 1,
            vl06o_rows: 107,
            pivot_rows: 12,
            total: "900".into(),
        };
        let l = k2xx_summary_lines("k2xx", &s);
        assert!(l[0].contains("k2xx") && l[0].contains("2026-11-05"));
        assert!(l[1].contains("54") && l[1].contains("107") && l[1].contains("106"));
        assert!(l[2].contains("409") && l[2].contains("pivot 12") && l[2].contains("900"));
        assert!(l.last().unwrap().contains("k.tsv"));
    }

    #[test]
    fn relabel_rules_and_misc_marker_come_from_the_section() {
        let r = resolve_relabel(&ResolveInput {
            section: section(
                "label_plant = \" P1 \"
alias_plant = \"P1X\"
alias_customers = [\"AB*\", \" \", \"CD\"]
",
            ),
            ..ResolveInput::default()
        });
        assert_eq!(r.sel.rules.label_plant, "P1");
        assert_eq!(r.sel.rules.alias_plant, "P1X");
        assert_eq!(r.sel.rules.alias_customers, ["AB*", "CD"]);

        // an empty or wrong-typed list falls back to the default
        let r = resolve_relabel(&ResolveInput {
            section: section(
                "alias_customers = []
label_plant = 5
",
            ),
            ..ResolveInput::default()
        });
        assert_eq!(r.sel.rules, RelabelRules::default());

        let r = resolve_misc(&ResolveInput {
            section: section(
                "ship_point_marker = \"SITE\"
",
            ),
            ..ResolveInput::default()
        });
        assert_eq!(r.sel.ship_point_marker, "SITE");
        assert_eq!(
            resolve_misc(&ResolveInput::default()).sel.ship_point_marker,
            "PLACEHOLDER_SP"
        );
    }

    #[test]
    fn relabel_defaults_precedence_and_summary() {
        let r = resolve_relabel(&ResolveInput::default());
        assert_eq!(r.sel, RelabelSelection::default());
        assert_eq!(r.sel.zmdesnr_variant, "ZMDESNR_RELABEL_VARIANT");
        assert_eq!(r.sel.zmdesnr_layout, "ZMDESNR_RELABEL_LAYOUT");
        assert_eq!(r.reports_dir, PathBuf::from("reports"));
        assert_eq!(r.sel.rules, RelabelRules::default());

        let r = resolve_relabel(&ResolveInput {
            cli_reports_dir: Some("C:/cli".into()),
            cli_ignore_display_error: Some(false),
            global_reports_dir: Some("C:/global".into()),
            section: section(
                "zmdesnr_variant = \"V\"
zmdesnr_layout = \"  \"
delete_exports = false
",
            ),
            ..ResolveInput::default()
        });
        assert_eq!(r.reports_dir, PathBuf::from("C:/cli"));
        assert!(!r.cfg.ignore_display_error && !r.cfg.delete_exports);
        assert_eq!(r.sel.zmdesnr_variant, "V");
        assert_eq!(
            r.sel.zmdesnr_layout, "ZMDESNR_RELABEL_LAYOUT",
            "blank falls through"
        );

        assert_eq!(check_report(" RELABEL ").unwrap(), "relabel");
        let s = RelabelSummary {
            outputs: vec![PathBuf::from("r.tsv")],
            export_date: "2026-11-05".into(),
            deliveries: 107,
            sn_del_rows: 6939,
            alias_rows: 11,
            blocks: [87, 262, 48, 5, 9, 15, 0],
            history_serials: 5,
            history_rows: 5,
            combined_rows: 421,
            yellow_rows: 5,
            rows_with_4: 4,
            labels: "850".into(),
            pivot_rows: 20,
        };
        let l = relabel_summary_lines("relabel", &s);
        assert!(l[0].contains("relabel") && l[0].contains("2026-11-05"));
        assert!(l[1].contains("107") && l[1].contains("6939") && l[1].contains("11"));
        assert!(l[2].contains("B1 87") && l[2].contains("B3 48") && l[2].contains("5 serials"));
        assert!(l[3].contains("421") && l[3].contains("4 with 4") && l[3].contains("850"));
        assert!(l.last().unwrap().contains("r.tsv"));
    }

    #[test]
    fn repack_defaults_precedence_rules_and_summary() {
        let r = resolve_repack(&ResolveInput::default());
        assert_eq!(r.sel, RepackSelection::default());
        assert_eq!(r.sel.zmdesnr_variant, "ZMDESNR_REPACK_VARIANT");
        assert_eq!(r.sel.zmdesnr_layout, "ZMDESNR_REPACK_LAYOUT");
        assert_eq!(r.sel.rules.plants, RelabelRules::default());
        assert_eq!(r.sel.rules.history_warehouse, "WH01");
        assert_eq!(r.reports_dir, PathBuf::from("reports"));

        let r = resolve_repack(&ResolveInput {
            cli_reports_dir: Some("C:/cli".into()),
            cli_ignore_display_error: Some(false),
            global_reports_dir: Some("C:/global".into()),
            section: section(
                "zmdesnr_variant = \"V\"
zmdesnr_layout = \"  \"
label_plant = \" P1 \"
alias_plant = \"P1X\"
alias_customers = [\"AB*\", \" \", \"CD\"]
history_warehouse = \"W9\"
delete_exports = false
",
            ),
            ..ResolveInput::default()
        });
        assert_eq!(r.reports_dir, PathBuf::from("C:/cli"));
        assert!(!r.cfg.ignore_display_error && !r.cfg.delete_exports);
        assert_eq!(r.sel.zmdesnr_variant, "V");
        assert_eq!(
            r.sel.zmdesnr_layout, "ZMDESNR_REPACK_LAYOUT",
            "blank falls through"
        );
        assert_eq!(r.sel.rules.plants.label_plant, "P1");
        assert_eq!(r.sel.rules.plants.alias_plant, "P1X");
        assert_eq!(r.sel.rules.plants.alias_customers, ["AB*", "CD"]);
        assert_eq!(r.sel.rules.history_warehouse, "W9");

        // an empty or wrong-typed list falls back to the default
        let r = resolve_repack(&ResolveInput {
            section: section(
                "alias_customers = []
label_plant = 5
history_warehouse = \"\"
",
            ),
            ..ResolveInput::default()
        });
        assert_eq!(r.sel.rules, RepackRules::default());

        assert_eq!(check_report(" REPACK ").unwrap(), "repack");
        assert!(runnable_reports().contains(&"repack"));
        let s = RepackSummary {
            outputs: vec![PathBuf::from("p.tsv")],
            export_date: "2026-11-05".into(),
            deliveries: 107,
            yellow_rows: 5,
            excluded: 5,
            repack_sn_rows: 5839,
            alias_rows: 525,
            blocks: [26, 36, 4, 228, 52, 22],
            history_serials: 36,
            history_rows: 380,
            snr_rows: 280,
            total: "280".into(),
            pivot_rows: 9,
        };
        let l = repack_summary_lines("repack", &s);
        assert!(l[0].contains("repack") && l[0].contains("2026-11-05"));
        assert!(l[1].contains("107") && l[1].contains("5839") && l[1].contains("525"));
        assert!(l[2].contains("R1 26") && l[2].contains("36 serials") && l[2].contains("R4 22"));
        assert!(l[3].contains("280") && l[3].contains("pivot 9"));
        assert!(l.last().unwrap().contains("p.tsv"));
    }

    #[test]
    fn inv_summary_text() {
        let s = InvSummary {
            outputs: vec![PathBuf::from("b.tsv")],
            export_date: "2026-11-05".into(),
            shipments: 91,
            deliveries: 148,
            zmdetpc_rows: 140,
            without_zmdetpc: 8,
            vl06o_rows: 148,
            pivot_rows: 13,
            total: "1493".into(),
            trailers: vec![("PL55".into(), "0".into())],
            regex_replaced: 0,
        };
        let l = inv_summary_lines("xdock", &s);
        assert!(l[0].contains("xdock") && l[0].contains("2026-11-05"));
        assert!(l[1].contains("91") && l[1].contains("148") && l[1].contains('8'));
        assert!(l[2].contains("1493"));
        assert!(l
            .iter()
            .any(|x| x.contains("trailers") && x.contains("PL55 0")));
        assert!(l.last().unwrap().contains("b.tsv"));
    }

    #[test]
    fn report_checks() {
        assert_eq!(check_report(" XDock ").unwrap(), "xdock");
        assert_eq!(check_report("TOYOTA").unwrap(), "toyota");
        assert_eq!(check_report(" MustGo ").unwrap(), "mustgo");
        let e = check_report("nope").unwrap_err().to_string();
        assert!(e.contains("unknown report") && e.contains("mustgo"), "{e}");
    }

    #[test]
    fn error_descriptions() {
        let nd: anyhow::Error = NoDataError {
            step: "vt11".into(),
            message: "none".into(),
        }
        .into();
        assert_eq!(describe_error(&nd), "NO DATA at step 'vt11': none");
        let other = anyhow!("boom").context("mustgo step 'lt23'");
        let m = describe_error(&other);
        assert!(m.starts_with("ERROR:") && m.contains("boom"), "{m}");
    }

    #[test]
    fn summary_text() {
        let s = RunSummary {
            outputs: vec![PathBuf::from("a.tsv")],
            export_date: "2026-11-05".into(),
            shipments: 54,
            deliveries: 107,
            transfer_orders: 87,
            lt23_rows: 15,
            snr_copy_rows: 92,
            pivot_rows: 6,
        };
        let l = summary_lines("mustgo", &s);
        assert!(l[0].contains("2026-11-05"));
        assert!(l[1].contains("54") && l[1].contains("107") && l[1].contains("87"));
        assert!(l.last().unwrap().contains("a.tsv"));
    }
}
