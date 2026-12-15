//! rName registry: which steps a report runs and where its output goes (spec section 5, item 11).
//! Only `mustgo` is defined so far. Steps are declarative; executors are wired in later phases.
#![allow(dead_code)]

use super::run::RunDate;
use chrono::NaiveDate;
use std::path::{Path, PathBuf};

/// One step of a report run. Mirrors the spec 5.1 rows; SAP steps are stubs until Phase 4.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// VT11 export (config-agnostic params resolved by caller).
    Vt11,
    /// Keep rows of `vt11` with `transportplanningpt = TPDC`.
    FilterVt11Tpdc,
    /// VL06O by shipment numbers from `vt11`.
    Vl06o,
    /// ZMDESNR by deliveries from `vl06o`.
    ZmdesnrByDeliveries,
    /// Selection/dedup of `sn_del` (spec rows 13-15).
    FilterSnDel,
    /// LT23 by transfer orders from `sn_del`, then `mustgo` post-process.
    Lt23,
    /// Lookup/delete of `sn_del` rows with no matching TO (rows 17-18).
    LookupLt23,
    /// ZMDESNR by deliveries + TOs, `Filter_Copy_MG`, week/export_date columns.
    ZmdesnrByDeliveriesAndTos,
    /// ZMDETPC summarised by deliveries from `vl06o` (xdock/toyota).
    Zmdetpc,
    /// Merge ZMDETPC into `vl06o` (spec 4.12, xdock/toyota rules).
    MergeZmdetpc,
    /// `misc`: replace an marked shipping point by the parenthesised ship-to name part.
    ShipToRegex,
    /// Trailer estimate per plant (toyota, spec 5.2 rows 31-32).
    Trailers,
    /// ZVT11 Closed by deliveries from `vl06o` (k2xx, spec 5.5 row 55).
    Zvt11Closed,
    /// Merge ZMDETPC into `vl06o` without the xdock/toyota rules (k2xx, spec 4.12 steps 1-4).
    MergeZmdetpcPlain,
    /// Read the delivery list from the k2xx block's `vl06o` TSV of the same run (relabel).
    ReadK2xxVl06o,
    /// ZMDESNR by serial / History (relabel: PL55 pallet 1 serials).
    ZmdesnrHistory,
    /// `filter_copy_snr`: AL55 effective plant, blocks B1-B7, `_of_labels`, `export_date`, pivot.
    FilterCopyRelabel,
    /// Read relabel's `combined` TSV of the same run (repack: yellow rows = exclusion list).
    ReadRelabelCombined,
    /// ZMDESNR by deliveries excluding parents (repack, spec 5.7 row 68).
    ZmdesnrByDeliveriesExcluding,
    /// `filter_copy_repack`: blocks R1-R4, History rows, KC/SC deletion, `export_date`, pivot.
    FilterCopyRepack,
    /// ZMDESNR user-activity report (tab 7) for the whole run date (nc_tsp).
    ZmdesnrUserActivity,
    /// `filter_a` / `filter_b` of nc_tsp (tables `orig`, `tsp`).
    FilterNcTsp,
    /// nc_tsp decision 9: drop the first row of every storage bin (table `main`) + pivot.
    RemoveFirstPerBin,
    /// ZMDESNR user-activity INFORMATION list (tab 7, `radP_USER`) for the whole run date (inb_tsp).
    ZmdesnrUserActivityInfo,
    /// inb_tsp: parent / plant / storage location filters, sort + dedup (`orig`, `filtered`) + pivot.
    FilterInbTsp,
    /// VT22 change documents for the shipments of the ZVT11 list (add_del), then `vt22_changes`.
    Vt22Changes,
    /// add_del: format `zvt11` (sort, dedup, `date`, `pallets`), merge ZMDETPC, `pallets` rule.
    BuildZvt11,
    /// ZMDESNR user-activity report three times (variants tsp, ash, pal) (nc_masterpack).
    ZmdesnrUserActivityTriple,
    /// nc_masterpack: `filter_main` (tsp, ash), `filter_pal`, `stat_1` / `stat_2` lookups into `ash`.
    FilterNcMasterpack,
    /// redtag: dedup by serial, status / palletized / user filter, sort (`zmdesnr`) + pivot.
    FilterRedtag,
    /// rma: format `zvt11` as add_del, one `vl06o` row per delivery, `date` looked up from `zvt11`.
    FormatZvt11AndDate,
    /// util: LX04 capacity overview of each variant, summary row.
    Lx04Overview,
    /// dispatches: expedite / charter split of the VT11 list.
    FilterDispatches,
    /// LX03 bin status list (n999) + pivot.
    Lx03Bins,
    /// Write output tables.
    Save,
}

#[derive(Debug, Clone, Copy)]
pub struct ReportDef {
    pub name: &'static str,
    /// Output folder under the reports dir (`K2XX`, `INV`, `ABC`, or the rName itself).
    pub folder: &'static str,
    pub steps: &'static [Step],
    /// Tables written by the save step (spec 5.1: `LT23`, `SNR_COPY`, `PIVOT`).
    pub output_tables: &'static [&'static str],
}

pub const MUSTGO: ReportDef = ReportDef {
    name: "mustgo",
    folder: "K2XX",
    steps: &[
        Step::Vt11,
        Step::FilterVt11Tpdc,
        Step::Vl06o,
        Step::ZmdesnrByDeliveries,
        Step::FilterSnDel,
        Step::Lt23,
        Step::LookupLt23,
        Step::ZmdesnrByDeliveriesAndTos,
        Step::Save,
    ],
    output_tables: &["lt23", "snr_copy", "pivot"],
};

/// `xdock` (spec 5.3): VT11 -> VL06O (layout `xdock`) -> ZMDETPC -> merge -> pivot plant/total.
/// The ZVT11 Closed step of the macro (`A!38`) is dropped: nothing uses its output (item 10).
pub const XDOCK: ReportDef = ReportDef {
    name: "xdock",
    folder: "INV",
    steps: &[
        Step::Vt11,
        Step::Vl06o,
        Step::Zmdetpc,
        Step::MergeZmdetpc,
        Step::Save,
    ],
    output_tables: &["vt11", "vl06o", "pivot"],
};

/// `toyota` (spec 5.2): the `xdock` flow with VT11 variant `VT11_TOYOTA_VARIANT`, plus a trailers table
/// (`ROUND(total / 14.5)` per plant) written next to the pivot instead of cells on its sheet.
pub const TOYOTA: ReportDef = ReportDef {
    name: "toyota",
    folder: "INV",
    steps: &[
        Step::Vt11,
        Step::Vl06o,
        Step::Zmdetpc,
        Step::MergeZmdetpc,
        Step::Trailers,
        Step::Save,
    ],
    output_tables: &["vt11", "vl06o", "pivot", "trailers"],
};

/// `misc` (spec 5.4): VT11 -> VL06O (layout `inv`) -> dedup + date -> regex on the shipping
/// point -> pivot of `number_of_packages` by `shipping_pointreceiving_pt`. No ZMDETPC.
pub const MISC: ReportDef = ReportDef {
    name: "misc",
    folder: "INV",
    steps: &[Step::Vt11, Step::Vl06o, Step::ShipToRegex, Step::Save],
    output_tables: &["vt11", "vl06o", "pivot"],
};

/// `k2xx` (spec 5.5): VT11 -> VL06O (layout `pallets`) -> ZVT11 Closed -> ZMDETPC -> merge
/// (plain rules) -> pivot plant/total (owner decision of 2026-11-10, overrides spec 7.0 item 1
/// "no pivot"). `relabel` / `repack` read its `vl06o`.
pub const K2XX: ReportDef = ReportDef {
    name: "k2xx",
    folder: "K2XX",
    steps: &[
        Step::Vt11,
        Step::Vl06o,
        Step::Zvt11Closed,
        Step::Zmdetpc,
        Step::MergeZmdetpcPlain,
        Step::Save,
    ],
    output_tables: &["zvt11", "vt11", "vl06o", "pivot"],
};

/// `relabel` (spec 5.6, 9.5): the deliveries come from the k2xx block's `vl06o` TSV of the same
/// run (owner decision), ZMDESNR by deliveries, ZMDESNR History for the PL55 pallet-1 serials,
/// then the blocks / `_of_labels` / pivot customer x plant. `save full_label` (A!62) is left out.
pub const RELABEL: ReportDef = ReportDef {
    name: "relabel",
    folder: "K2XX",
    steps: &[
        Step::ReadK2xxVl06o,
        Step::ZmdesnrByDeliveries,
        Step::ZmdesnrHistory,
        Step::FilterCopyRelabel,
        Step::Save,
    ],
    output_tables: &["combined", "sn_del", "snr_orig", "pivot"],
};

/// `repack` (spec 5.7, 9.5): the deliveries come from the k2xx block's `vl06o` TSV and the
/// exclusion list from the yellow rows of relabel's `combined` TSV, both of the same run. ZMDESNR
/// by deliveries excluding parents, ZMDESNR History for the R2 serials, then the blocks R1-R4,
/// `export_date` and the pivot customer x plant (count of `lm_serial_number`).
pub const REPACK: ReportDef = ReportDef {
    name: "repack",
    folder: "K2XX",
    steps: &[
        Step::ReadK2xxVl06o,
        Step::ReadRelabelCombined,
        Step::ZmdesnrByDeliveriesExcluding,
        Step::ZmdesnrHistory,
        Step::FilterCopyRepack,
        Step::Save,
    ],
    output_tables: &["snr_repack", "repack_sn", "pivot"],
};

/// `nc_tsp` (spec 5.8, 9.4): ZMDESNR user activity (tab 7, `radP_PENSKE`) for the run date or the
/// whole range in one SAP run -> `orig` (filter a) -> `tsp` (filter b) -> `main` (first row of
/// every bin removed) -> long pivot created_on x plant. No prerequisites.
pub const NC_TSP: ReportDef = ReportDef {
    name: "nc_tsp",
    folder: "ABC",
    steps: &[
        Step::ZmdesnrUserActivity,
        Step::FilterNcTsp,
        Step::RemoveFirstPerBin,
        Step::Save,
    ],
    output_tables: &["orig", "tsp", "main", "pivot"],
};

/// `nc_masterpack` (spec 5.17): the ZMDESNR user-activity report (tab 7) once per variant (`tsp`,
/// `ash`, `pal`; a range is one SAP run per variant) -> tables `tsp`, `pal`, `ash` (with the
/// `stat_1` / `stat_2` lookup columns) and a long `pivot` of `ash` rows with `stat_2` = PAL
/// (owner addition). No prerequisites.
pub const NC_MASTERPACK: ReportDef = ReportDef {
    name: "nc_masterpack",
    folder: "ABC",
    steps: &[
        Step::ZmdesnrUserActivityTriple,
        Step::FilterNcMasterpack,
        Step::Save,
    ],
    output_tables: &["tsp", "pal", "ash", "pivot"],
};

/// `inb_tsp` (spec 5.9): ZMDESNR user-activity INFORMATION list (tab 7, `radP_USER`) for the run
/// date or the whole range in one SAP run -> `orig` (the export) -> `filtered` (the native port of
/// the external `inb_rs` tool: parent / plant / storage location filters, dedup) -> wide pivot
/// created_on x plant. No prerequisites.
pub const INB_TSP: ReportDef = ReportDef {
    name: "inb_tsp",
    folder: "ABC",
    steps: &[
        Step::ZmdesnrUserActivityInfo,
        Step::FilterInbTsp,
        Step::Save,
    ],
    output_tables: &["orig", "filtered", "pivot"],
};

/// `add_del` (spec 5.18; owner decisions in `docs/private/add_del_notes.md`): VT11 -> VL06O (item
/// view, layout `pallets`, kept as exported) -> ZVT11 Closed for its deliveries -> VT22 changes
/// for the ZVT11 shipments -> ZMDETPC for the ZVT11 deliveries -> `zvt11` formatting + merge ->
/// long pivot date x plant (sum of `total`). No prerequisites.
pub const ADD_DEL: ReportDef = ReportDef {
    name: "add_del",
    folder: "ABC",
    steps: &[
        Step::Vt11,
        Step::Vl06o,
        Step::Zvt11Closed,
        Step::Vt22Changes,
        Step::Zmdetpc,
        Step::BuildZvt11,
        Step::Save,
    ],
    output_tables: &["zvt11", "vl06o", "vt22", "vt11", "pivot"],
};

/// `redtag` (spec 5.15): ZMDESNR user activity (tab 7, `radP_PENSKE`) for the run date or the
/// whole range in one SAP run -> `zmdesnr` (dedup, filter, sort by `created_on`) -> long pivot
/// created_on x plant. No prerequisites.
pub const REDTAG: ReportDef = ReportDef {
    name: "redtag",
    folder: "ABC",
    steps: &[Step::ZmdesnrUserActivity, Step::FilterRedtag, Step::Save],
    output_tables: &["zmdesnr", "pivot"],
};

/// `rma` (spec 5.14): VT11 (by actual end or creation date) -> VL06O -> ZVT11 Closed -> format,
/// `date` into `vl06o` -> ZMDETPC merged into `vl06o` -> long pivot date x ship-to x plant. No
/// prerequisites.
pub const RMA: ReportDef = ReportDef {
    name: "rma",
    folder: "ABC",
    steps: &[
        Step::Vt11,
        Step::Vl06o,
        Step::Zvt11Closed,
        Step::FormatZvt11AndDate,
        Step::Zmdetpc,
        Step::MergeZmdetpcPlain,
        Step::Save,
    ],
    output_tables: &["zvt11", "vl06o", "vt11", "pivot"],
};

/// `pallets` (scorecard workbook rows 15-22): the `k2xx` flow (VT11 -> VL06O -> ZVT11 Closed ->
/// ZMDETPC -> plain merge) with `date` looked up from the raw ZVT11 list; pivot plant / sum of
/// `total`. Folder `scorecard`. No prerequisites.
pub const PALLETS: ReportDef = ReportDef {
    name: "pallets",
    folder: "scorecard",
    steps: &[
        Step::Vt11,
        Step::Vl06o,
        Step::Zvt11Closed,
        Step::Zmdetpc,
        Step::MergeZmdetpcPlain,
        Step::Save,
    ],
    output_tables: &["vl06o", "pivot", "vt11", "zvt11"],
};

/// `n999` (scorecard workbook rows 29-31, "999"): LX03 error-bin list (variant + layout) -> wide pivot plant x storage type. Folder `scorecard`. No prerequisites.
pub const N999: ReportDef = ReportDef {
    name: "n999",
    folder: "scorecard",
    steps: &[Step::Lx03Bins, Step::Save],
    output_tables: &["lx03", "pivot"],
};

/// `dispatches` (scorecard workbook rows 25-27): VT11 (layout `button`, optimised column widths)
/// -> expedite / charter split by configurable rule groups -> `dispatches` + `counts`. Folder
/// `scorecard`. No prerequisites.
pub const DISPATCHES: ReportDef = ReportDef {
    name: "dispatches",
    folder: "scorecard",
    steps: &[Step::Vt11, Step::FilterDispatches, Step::Save],
    output_tables: &["dispatches", "counts"],
};

/// `util` (scorecard workbook rows 49-55): LX04 capacity overview read off the screen for each
/// configured variant -> one `summary` row per variant (occupied, empty, usage, load of the wanted
/// storage type). Folder `scorecard`. No prerequisites.
pub const UTIL: ReportDef = ReportDef {
    name: "util",
    folder: "scorecard",
    steps: &[Step::Lx04Overview, Step::Save],
    output_tables: &["summary"],
};

const REPORTS: &[ReportDef] = &[
    MUSTGO,
    XDOCK,
    TOYOTA,
    MISC,
    K2XX,
    RELABEL,
    REPACK,
    NC_TSP,
    INB_TSP,
    ADD_DEL,
    NC_MASTERPACK,
    REDTAG,
    RMA,
    PALLETS,
    N999,
    DISPATCHES,
    UTIL,
];

/// Case-insensitive lookup by rName.
pub fn find_report(name: &str) -> Option<&'static ReportDef> {
    REPORTS
        .iter()
        .find(|r| r.name.eq_ignore_ascii_case(name.trim()))
}

pub fn report_names() -> Vec<&'static str> {
    REPORTS.iter().map(|r| r.name).collect()
}

/// `<date>` part of output file names: `MM-DD-YYYY` for a single date, `WK_<n>` for a range
/// (week number per Excel `WEEKNUM`, Sunday start, taken from the range start).
pub fn date_label(d: &RunDate) -> String {
    match d.date2 {
        Some(end) if end != d.date1 => format!("WK_{}", excel_weeknum(d.date1)),
        _ => d.date1.format("%m-%d-%Y").to_string(),
    }
}

/// Reports that only work for ONE day per run: relabel (its window is the run date and the day
/// after, checked on every export) and repack (reads relabel's output of that date).
pub fn single_date_only(name: &str) -> bool {
    matches!(
        name.trim().to_ascii_lowercase().as_str(),
        "relabel" | "repack"
    )
}

/// Excel `WEEKNUM(date)` default (week 1 contains Jan 1, weeks start Sunday).
pub fn excel_weeknum(date: NaiveDate) -> u32 {
    use chrono::{Datelike, Duration};
    let jan1 = NaiveDate::from_ymd_opt(date.year(), 1, 1).expect("valid jan 1");
    let w1 = jan1 - Duration::days(i64::from(jan1.weekday().num_days_from_sunday()));
    ((date - w1).num_days() / 7) as u32 + 1
}

/// Top-level output folder: `--out-folder` when given, else the report's own.
pub fn folder_name(def: &ReportDef) -> String {
    crate::utils::cli_overrides::cli_overrides()
        .out_folder
        .clone()
        .unwrap_or_else(|| def.folder.to_string())
}

/// `--out-folder` / plan `out_folder` value check: letters, digits, `_` and `-` only.
pub fn check_folder_name(s: &str) -> Result<(), String> {
    if !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        Ok(())
    } else {
        Err(format!(
            "the folder name takes letters, digits, `_` and `-` only (got `{s}`)"
        ))
    }
}

/// The report's own folder: the rName plus `--out-suffix` when given.
fn dir_name(def: &ReportDef) -> String {
    let suffix = &crate::utils::cli_overrides::cli_overrides().out_suffix;
    format!("{}{}", def.name, suffix.as_deref().unwrap_or_default())
}

/// Output file: `<reports_dir>\<folder>\<today yyyy-mm-dd>\<rName>\<DATE>_<NAME>_<table>.tsv`.
/// With `--output-format=xlsx` the TSVs move into a `tsv` subfolder so the workbooks
/// (`workbook_path`, `merged_path`) are the only files directly in the report folder.
pub fn output_path(
    reports_dir: &Path,
    def: &ReportDef,
    today: NaiveDate,
    run_date: &RunDate,
    table: &str,
) -> PathBuf {
    let mut dir = reports_dir
        .join(folder_name(def))
        .join(today.format("%Y-%m-%d").to_string())
        .join(dir_name(def));
    if crate::utils::cli_overrides::output_format()
        == crate::utils::cli_overrides::OutputFormat::Xlsx
    {
        dir.push("tsv");
    }
    dir.join(format!(
        "{}_{}_{}.tsv",
        date_label(run_date),
        def.name.to_ascii_uppercase(),
        table.to_ascii_uppercase()
    ))
}

/// How much of a report's per-run output exists on disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Completeness {
    /// Every table of `tables(rname)` is a file (header-only files count as present).
    Complete,
    /// Some but not all table files exist: the names of the missing tables.
    Missing(Vec<String>),
    /// None of the table files exist.
    None,
}

impl Completeness {
    pub fn is_complete(&self) -> bool {
        matches!(self, Completeness::Complete)
    }
}

/// Completeness of the output of `def` for `run_date` under the `folder_date` folder. The one
/// rule shared by the merge, `--skip-existing` and `--no-sap`: ALL output tables must exist.
pub fn output_complete(
    reports_dir: &Path,
    def: &ReportDef,
    folder_date: NaiveDate,
    run_date: &RunDate,
) -> Completeness {
    let names = tables(def.name);
    let missing: Vec<String> = names
        .iter()
        .filter(|t| !output_path(reports_dir, def, folder_date, run_date, t).is_file())
        .map(|t| t.to_string())
        .collect();
    if missing.is_empty() {
        Completeness::Complete
    } else if missing.len() == names.len() {
        Completeness::None
    } else {
        Completeness::Missing(missing)
    }
}

/// Reports that must run (same day) before `rname`, in run order. Unknown rName: none.
pub fn prerequisites(rname: &str) -> &'static [&'static str] {
    match rname.trim().to_ascii_lowercase().as_str() {
        "relabel" => &["k2xx"],
        "repack" => &["k2xx", "relabel"],
        _ => &[],
    }
}

/// Prerequisites in order followed by `rname` itself (canonical registry name when known).
pub fn chain(rname: &str) -> Vec<&'static str> {
    let mut out: Vec<&'static str> = prerequisites(rname).to_vec();
    if let Some(def) = find_report(rname) {
        out.push(def.name);
    }
    out
}

/// Output table names of `rname` (including the pivot). Unknown rName: none.
pub fn tables(rname: &str) -> &'static [&'static str] {
    find_report(rname).map_or(&[], |def| def.output_tables)
}

/// Single-run workbook (`--output-format=xlsx`):
/// `<reports_dir>\<folder>\<today yyyy-mm-dd>\<rName>\<DATE>_<RNAME>.xlsx`.
pub fn workbook_path(
    reports_dir: &Path,
    def: &ReportDef,
    today: NaiveDate,
    run_date: &RunDate,
) -> PathBuf {
    reports_dir
        .join(folder_name(def))
        .join(today.format("%Y-%m-%d").to_string())
        .join(dir_name(def))
        .join(format!(
            "{}_{}.xlsx",
            date_label(run_date),
            def.name.to_ascii_uppercase()
        ))
}

/// Merged workbook: `<reports_dir>\<folder>\<today yyyy-mm-dd>\<rName>\<label>_<RNAME>_MERGED.xlsx`
/// (`label` = `date_label`, i.e. `WK_<n>` for a week).
pub fn merged_path(
    reports_dir: &Path,
    def: &ReportDef,
    today: NaiveDate,
    run_date: &RunDate,
) -> PathBuf {
    reports_dir
        .join(folder_name(def))
        .join(today.format("%Y-%m-%d").to_string())
        .join(dir_name(def))
        .join(format!(
            "{}_{}_MERGED.xlsx",
            date_label(run_date),
            def.name.to_ascii_uppercase()
        ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prerequisites_and_chain() {
        assert!(prerequisites("mustgo").is_empty());
        assert!(prerequisites("xdock").is_empty());
        assert_eq!(prerequisites("relabel"), ["k2xx"]);
        assert_eq!(prerequisites("RePack"), ["k2xx", "relabel"]);
        assert_eq!(chain("xdock"), ["xdock"]);
        assert_eq!(chain("k2xx"), ["k2xx"]);
        assert_eq!(chain("relabel"), ["k2xx", "relabel"]);
        assert_eq!(chain("repack"), ["k2xx", "relabel", "repack"]);
        for n in report_names() {
            assert_eq!(*chain(n).last().unwrap(), n);
        }
        assert!(chain("nope").is_empty());
    }

    #[test]
    fn tables_per_report() {
        assert_eq!(tables("mustgo"), ["lt23", "snr_copy", "pivot"]);
        assert_eq!(tables("toyota"), ["vt11", "vl06o", "pivot", "trailers"]);
        assert_eq!(tables("Repack"), ["snr_repack", "repack_sn", "pivot"]);
        assert!(tables("nope").is_empty());
        for n in report_names() {
            // the scorecard reports `dispatches` (counts) and `util` (summary) have no pivot
            if matches!(n, "dispatches" | "util") {
                continue;
            }
            assert!(tables(n).contains(&"pivot"), "{n}");
        }
    }

    #[test]
    fn workbook_paths() {
        let single = RunDate {
            date1: d(2026, 11, 5),
            date2: None,
        };
        let p = workbook_path(Path::new("r"), &XDOCK, d(2026, 11, 10), &single);
        assert_eq!(
            p,
            Path::new("r")
                .join("INV")
                .join("2026-11-10")
                .join("xdock")
                .join("11-05-2026_XDOCK.xlsx")
        );
    }

    #[test]
    fn merged_paths() {
        let week = RunDate {
            date1: d(2026, 11, 1),
            date2: Some(d(2026, 11, 7)),
        };
        let p = merged_path(Path::new("r"), &XDOCK, d(2026, 11, 10), &week);
        assert_eq!(
            p,
            Path::new("r")
                .join("INV")
                .join("2026-11-10")
                .join("xdock")
                .join("WK_45_XDOCK_MERGED.xlsx")
        );
        let p = merged_path(Path::new("r"), &REPACK, d(2026, 11, 10), &week);
        assert!(p.ends_with(Path::new("K2XX/2026-11-10/repack/WK_45_REPACK_MERGED.xlsx")));
    }

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    #[test]
    fn inb_tsp_output_path_and_chain() {
        let def = find_report("INB_TSP").expect("registered");
        assert_eq!(def.folder, "ABC");
        assert_eq!(chain("inb_tsp"), ["inb_tsp"]);
        assert_eq!(tables("inb_tsp"), ["orig", "filtered", "pivot"]);
        let run = RunDate::single(d(2026, 12, 1));
        let p = output_path(Path::new("R"), def, d(2026, 12, 2), &run, "filtered");
        let expect: PathBuf = [
            "R",
            "ABC",
            "2026-12-02",
            "inb_tsp",
            "12-01-2026_INB_TSP_FILTERED.tsv",
        ]
        .iter()
        .collect();
        assert_eq!(p, expect);
    }

    #[test]
    fn nc_masterpack_output_path_and_chain() {
        let def = find_report("NC_MASTERPACK").expect("registered");
        assert_eq!(def.folder, "ABC");
        assert_eq!(chain("nc_masterpack"), ["nc_masterpack"]);
        assert_eq!(tables("nc_masterpack"), ["tsp", "pal", "ash", "pivot"]);
        let run = RunDate::single(d(2026, 11, 30));
        let p = output_path(Path::new("R"), def, d(2026, 12, 1), &run, "ash");
        let expect: PathBuf = [
            "R",
            "ABC",
            "2026-12-01",
            "nc_masterpack",
            "11-30-2026_NC_MASTERPACK_ASH.tsv",
        ]
        .iter()
        .collect();
        assert_eq!(p, expect);
    }

    #[test]
    fn nc_tsp_output_path_and_chain() {
        let def = find_report("NC_TSP").expect("registered");
        assert_eq!(def.folder, "ABC");
        assert_eq!(chain("nc_tsp"), ["nc_tsp"]);
        assert_eq!(tables("nc_tsp"), ["orig", "tsp", "main", "pivot"]);
        let run = RunDate::single(d(2026, 11, 30));
        let p = output_path(Path::new("R"), def, d(2026, 12, 1), &run, "main");
        let expect: PathBuf = [
            "R",
            "ABC",
            "2026-12-01",
            "nc_tsp",
            "11-30-2026_NC_TSP_MAIN.tsv",
        ]
        .iter()
        .collect();
        assert_eq!(p, expect);
    }

    #[test]
    fn rma_output_path_and_chain() {
        let def = find_report("RMA").expect("registered");
        assert_eq!(def.folder, "ABC");
        assert_eq!(chain("rma"), ["rma"]);
        assert!(prerequisites("rma").is_empty());
        assert_eq!(tables("rma"), ["zvt11", "vl06o", "vt11", "pivot"]);
        let run = RunDate::single(d(2026, 11, 30));
        let p = output_path(Path::new("R"), def, d(2026, 12, 1), &run, "vl06o");
        let expect: PathBuf = ["R", "ABC", "2026-12-01", "rma", "11-30-2026_RMA_VL06O.tsv"]
            .iter()
            .collect();
        assert_eq!(p, expect);
    }

    #[test]
    fn redtag_output_path_and_chain() {
        let def = find_report("REDTAG").expect("registered");
        assert_eq!(def.folder, "ABC");
        assert_eq!(chain("redtag"), ["redtag"]);
        assert!(prerequisites("redtag").is_empty());
        assert_eq!(tables("redtag"), ["zmdesnr", "pivot"]);
        let run = RunDate::single(d(2026, 11, 30));
        let p = output_path(Path::new("R"), def, d(2026, 12, 1), &run, "zmdesnr");
        let expect: PathBuf = [
            "R",
            "ABC",
            "2026-12-01",
            "redtag",
            "11-30-2026_REDTAG_ZMDESNR.tsv",
        ]
        .iter()
        .collect();
        assert_eq!(p, expect);
    }

    #[test]
    fn add_del_output_path_and_chain() {
        let def = find_report("ADD_DEL").expect("registered");
        assert_eq!(def.folder, "ABC");
        assert_eq!(chain("add_del"), ["add_del"]);
        assert!(prerequisites("add_del").is_empty());
        assert_eq!(
            tables("add_del"),
            ["zvt11", "vl06o", "vt22", "vt11", "pivot"]
        );
        let run = RunDate::single(d(2026, 11, 30));
        let p = output_path(Path::new("R"), def, d(2026, 12, 1), &run, "zvt11");
        let expect: PathBuf = [
            "R",
            "ABC",
            "2026-12-01",
            "add_del",
            "11-30-2026_ADD_DEL_ZVT11.tsv",
        ]
        .iter()
        .collect();
        assert_eq!(p, expect);
        let wk = RunDate {
            date1: d(2026, 11, 22),
            date2: Some(d(2026, 11, 28)),
        };
        assert!(
            workbook_path(Path::new("R"), def, d(2026, 12, 1), &wk).ends_with("WK_48_ADD_DEL.xlsx")
        );
        assert!(merged_path(Path::new("R"), def, d(2026, 12, 1), &wk)
            .ends_with("WK_48_ADD_DEL_MERGED.xlsx"));
    }

    #[test]
    fn lookup_is_case_insensitive() {
        assert_eq!(find_report(" MustGo ").unwrap().folder, "K2XX");
        assert!(find_report("nope").is_none());
    }

    #[test]
    fn labels() {
        let single = RunDate {
            date1: d(2026, 11, 5),
            date2: None,
        };
        assert_eq!(date_label(&single), "11-05-2026");
        let week = RunDate {
            date1: d(2026, 11, 1),
            date2: Some(d(2026, 11, 7)),
        };
        assert_eq!(date_label(&week), "WK_45");
    }

    #[test]
    fn weeknum_matches_run_rs() {
        assert_eq!(excel_weeknum(d(2026, 11, 1)), 45);
        assert_eq!(excel_weeknum(d(2026, 1, 1)), 1);
        assert_eq!(excel_weeknum(d(2025, 12, 28)), 53);
    }

    #[test]
    fn xdock_output_path() {
        let rd = RunDate {
            date1: d(2026, 11, 5),
            date2: None,
        };
        let p = output_path(Path::new("reports"), &XDOCK, d(2026, 11, 10), &rd, "vl06o");
        assert_eq!(
            p,
            Path::new("reports")
                .join("INV")
                .join("2026-11-10")
                .join("xdock")
                .join("11-05-2026_XDOCK_VL06O.tsv")
        );
        assert_eq!(find_report("XDock").unwrap().folder, "INV");
        let p = output_path(Path::new("r"), &TOYOTA, d(2026, 11, 10), &rd, "trailers");
        assert_eq!(
            p,
            Path::new("r")
                .join("INV")
                .join("2026-11-10")
                .join("toyota")
                .join("11-05-2026_TOYOTA_TRAILERS.tsv")
        );
    }

    #[test]
    fn k2xx_output_path() {
        let rd = RunDate {
            date1: d(2026, 11, 5),
            date2: None,
        };
        let p = output_path(Path::new("r"), &K2XX, d(2026, 11, 10), &rd, "zvt11");
        assert_eq!(
            p,
            Path::new("r")
                .join("K2XX")
                .join("2026-11-10")
                .join("k2xx")
                .join("11-05-2026_K2XX_ZVT11.tsv")
        );
        assert_eq!(
            find_report("K2xx").unwrap().output_tables,
            ["zvt11", "vt11", "vl06o", "pivot"]
        );
        let p = output_path(Path::new("r"), &K2XX, d(2026, 11, 10), &rd, "pivot");
        assert!(p.ends_with("11-05-2026_K2XX_PIVOT.tsv"));
    }

    #[test]
    fn relabel_output_path() {
        let rd = RunDate {
            date1: d(2026, 11, 5),
            date2: None,
        };
        let p = output_path(Path::new("r"), &RELABEL, d(2026, 11, 10), &rd, "combined");
        assert_eq!(
            p,
            Path::new("r")
                .join("K2XX")
                .join("2026-11-10")
                .join("relabel")
                .join("11-05-2026_RELABEL_COMBINED.tsv")
        );
        let r = find_report("Relabel").unwrap();
        assert_eq!(r.folder, "K2XX");
        assert_eq!(r.output_tables, ["combined", "sn_del", "snr_orig", "pivot"]);
    }

    #[test]
    fn repack_output_path() {
        let rd = RunDate {
            date1: d(2026, 11, 5),
            date2: None,
        };
        let p = output_path(Path::new("r"), &REPACK, d(2026, 11, 10), &rd, "snr_repack");
        assert_eq!(
            p,
            Path::new("r")
                .join("K2XX")
                .join("2026-11-10")
                .join("repack")
                .join("11-05-2026_REPACK_SNR_REPACK.tsv")
        );
        let r = find_report("RePack").unwrap();
        assert_eq!(r.folder, "K2XX");
        assert_eq!(r.output_tables, ["snr_repack", "repack_sn", "pivot"]);
    }

    #[test]
    fn misc_output_path() {
        let rd = RunDate {
            date1: d(2026, 11, 5),
            date2: None,
        };
        let p = output_path(Path::new("r"), &MISC, d(2026, 11, 10), &rd, "pivot");
        assert_eq!(
            p,
            Path::new("r")
                .join("INV")
                .join("2026-11-10")
                .join("misc")
                .join("11-05-2026_MISC_PIVOT.tsv")
        );
    }

    #[test]
    fn mustgo_output_path() {
        let rd = RunDate {
            date1: d(2026, 11, 5),
            date2: None,
        };
        let p = output_path(
            Path::new("reports"),
            &MUSTGO,
            d(2026, 11, 9),
            &rd,
            "snr_copy",
        );
        assert_eq!(
            p,
            Path::new("reports")
                .join("K2XX")
                .join("2026-11-09")
                .join("mustgo")
                .join("11-05-2026_MUSTGO_SNR_COPY.tsv")
        );
    }
}
