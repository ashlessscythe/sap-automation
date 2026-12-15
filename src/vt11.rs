use crate::utils::export_outcome::ExportOutcome;
use chrono::NaiveDate;
use sap_scripting::*;
use windows::core::Result;

use crate::utils::{choose_layout, sap_file_utils::*};
// Import specific functions to avoid ambiguity
use crate::utils::config_ops::get_reports_dir;
use crate::utils::excel_file_ops::read_excel_column;
use crate::utils::excel_path_utils::get_newest_file;
use crate::utils::sap_ctrl_utils::exist_ctrl;
use crate::utils::sap_export_utils::{export_local_file, export_to_target, ExportTarget};
use crate::utils::sap_tcode_utils::*;
use crate::utils::sap_wnd_utils::*;
use crate::utils::source_overrides::*;
use chrono::Local;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs::{create_dir_all, File};
use std::io::Write;

/// Struct to hold VT11 export parameters
#[derive(Debug)]
pub struct VT11Params {
    pub start_date: NaiveDate,
    pub end_date: NaiveDate,
    pub sap_variant_name: Option<String>,
    pub layout_row: Option<String>,
    pub by_date: bool,
    pub by_delivery: bool,
    pub limiter: Option<String>,
    pub t_code: String,
    /// Shipment status range (`K_STTRG` low/high), applied only when no variant is used.
    pub shipment_status: Option<(String, String)>,
    /// Use the creation date field (`K_ERDAT`) instead of actual shipment end (`K_DATEN`).
    pub by_created_date: bool,
    /// Optional shipment numbers pasted into `K_TKNUM`.
    pub shipment_numbers: Vec<String>,
    /// If the start date is a Monday, start from the previous day (Sunday).
    pub monday_include_sunday: bool,
    /// Treat "no display authorization" in the status bar as harmless.
    pub ignore_display_error: bool,
    /// Config-style date format used when typing dates into SAP (`mm/dd/yyyy`, `yyyy-mm-dd`, ...).
    /// `None` means `mm/dd/yyyy`. The caller resolves CLI > config > default.
    pub date_format: Option<String>,
    /// Actual shipment end ("closed") date range, typed into `K_DATEN`. Independent of `by_date`.
    pub closed_range: Option<(NaiveDate, NaiveDate)>,
    /// Creation date range, typed into `K_ERDAT`. Independent of `by_date`.
    pub created_range: Option<(NaiveDate, NaiveDate)>,
    /// Headless runner: write a local text/HTML file straight to this target and read no config.
    /// `None` keeps the legacy behaviour (export type from config, else Excel).
    pub export_target: Option<ExportTarget>,
    /// Select by creation date only (`rma`, `date_field = "created"`): `K_DATEN-LOW/HIGH` are
    /// blanked (a variant may prefill them), no actual-end date is typed, and a `K_ERDAT` field
    /// that cannot be set is an error. `false` keeps the behaviour of every other flow.
    pub created_only: bool,
    /// `dispatches`: select the list menu entry that optimises the column widths before the export,
    /// so long texts (`Seal Number 2`) are not cut in the text file. `false` keeps every other flow.
    pub optimize_columns: bool,
}

impl Default for VT11Params {
    fn default() -> Self {
        Self {
            start_date: chrono::Local::now().date_naive(),
            end_date: chrono::Local::now().date_naive(),
            sap_variant_name: None,
            layout_row: None,
            by_date: false,
            by_delivery: false,
            limiter: None,
            t_code: "VT11".to_string(),
            shipment_status: None,
            by_created_date: false,
            shipment_numbers: Vec::new(),
            monday_include_sunday: false,
            ignore_display_error: false,
            date_format: None,
            closed_range: None,
            created_range: None,
            export_target: None,
            created_only: false,
            optimize_columns: false,
        }
    }
}

/// Get delivery numbers from the latest ZMDESNR export file (same as VL06O delivery module)
fn get_delivery_numbers_from_zmdesnr() -> Result<Vec<String>> {
    let reports_dir = get_reports_dir();
    let zmdesnr_dir = format!("{reports_dir}\\zmdesnr");

    // Load configuration to get ZMDESNR effective export type
    let config = match crate::utils::config_types::SapConfig::load() {
        Ok(cfg) => cfg,
        Err(e) => {
            println!("Error loading configuration: {e}");
            return Ok(Vec::new());
        }
    };

    // Determine expected extension from ZMDESNR effective export type
    let ext = match config.get_effective_export_type("ZMDESNR") {
        Some(0) | Some(1) => "txt", // unconverted or text with tabs
        Some(2) => "rtf",           // rich text
        Some(3) => "html",          // HTML
        Some(4) => {
            println!("ZMDESNR export is set to clipboard; no file available. Looking for Excel fallback...");
            "xlsx"
        }
        _ => "txt", // Default to text
    };

    println!("Looking for ZMDESNR files with extension: .{ext}");

    // Get the newest file in the ZMDESNR directory with the chosen extension
    let newest_path = get_newest_file(&zmdesnr_dir, ext)?;

    if newest_path.is_empty() {
        println!("No ZMDESNR export files found in: {zmdesnr_dir}");
        return Ok(Vec::new());
    }

    println!("Reading delivery numbers from: {newest_path}");

    // Read delivery numbers trying multiple header variants
    let header_candidates = ["Delivery", "delivery", "delivery number", "delivery_number"];
    let delivery_numbers = if ext.eq_ignore_ascii_case("xlsx") {
        let mut nums: Vec<String> = Vec::new();
        for h in header_candidates.iter() {
            let v = read_excel_column(&newest_path, "Sheet1", h).unwrap_or_default();
            if !v.is_empty() {
                nums = v;
                break;
            }
        }
        nums
    } else if ext.eq_ignore_ascii_case("txt") {
        let mut nums: Vec<String> = Vec::new();
        for h in header_candidates.iter() {
            match crate::vl06o_delivery_module::read_tab_delimited_column(&newest_path, h) {
                Ok(v) => {
                    if !v.is_empty() {
                        nums = v;
                        break;
                    }
                }
                Err(e) => {
                    println!("Error reading text file: {e}");
                    return Ok(Vec::new());
                }
            }
        }
        nums
    } else {
        // For other file types, try Excel reader as fallback
        let mut nums: Vec<String> = Vec::new();
        for h in header_candidates.iter() {
            if let Ok(v) = read_excel_column(&newest_path, "Sheet1", h) {
                if !v.is_empty() {
                    nums = v;
                    break;
                }
            }
        }
        if nums.is_empty() {
            println!("Failed to read file with extension .{ext}");
        }
        nums
    };

    if delivery_numbers.is_empty() {
        println!("No delivery numbers found in the 'Delivery' column");
    } else {
        println!("Found {} delivery numbers", delivery_numbers.len());
    }

    Ok(delivery_numbers)
}

/// Get delivery numbers from the newest, unused VT11 ListCheck CSV (do not mark here)
fn get_delivery_numbers_from_listcheck() -> Result<Vec<String>> {
    let mut results: Vec<String> = Vec::new();

    let reports_dir = get_reports_dir();
    let subdir = format!("{reports_dir}\\vt11_listcheck");

    // Find newest CSV that is NOT already marked as used (filename not ending with "_.csv")
    let mut newest_path = String::new();
    if let Ok(entries) = std::fs::read_dir(&subdir) {
        let mut newest_time: Option<std::time::SystemTime> = None;
        for entry in entries.flatten() {
            let path = entry.path();
            if let Some(ext) = path.extension().and_then(|s| s.to_str()) {
                if ext.eq_ignore_ascii_case("csv") {
                    if let Some(name) = path.file_name().and_then(|s| s.to_str()) {
                        // Skip files already marked as used ("_.csv" suffix)
                        if name.ends_with("_.csv") {
                            continue;
                        }
                        if let Ok(meta) = entry.metadata() {
                            if let Ok(modified) = meta.modified() {
                                if newest_time.map(|t| modified > t).unwrap_or(true) {
                                    newest_time = Some(modified);
                                    newest_path = path.to_string_lossy().to_string();
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    if newest_path.is_empty() {
        println!("No unused VT11 ListCheck CSV found in {subdir}");
        return Ok(results);
    }

    // Read CSV and collect the Delivery column (second column)
    if let Ok(contents) = std::fs::read_to_string(&newest_path) {
        for (idx, line) in contents.lines().enumerate() {
            if idx == 0 {
                continue; // skip header
            }
            let cols: Vec<&str> = line.split(',').collect();
            if let Some(deliv) = cols.get(1) {
                let d = deliv.trim().trim_matches('"').to_string();
                if !d.is_empty() {
                    results.push(d);
                }
            }
        }
    }

    Ok(results)
}

/// Menu paths tried (in order) by the headless export; same list as `try_open_local_file_export`.
/// A candidate is only accepted when it opens a dialog titled "save list in file".
/// List menu entry that optimises the column widths (recorded by the owner).
const VT11_OPTIMIZE_COLUMNS_MENU: &str = "wnd[0]/mbar/menu[3]/menu[2]";

const VT11_LOCAL_FILE_MENUS: &[&str] = &[
    "wnd[0]/mbar/menu[0]/menu[9]/menu[2]",
    "wnd[0]/mbar/menu[0]/menu[9]/menu[0]",
    "wnd[0]/mbar/menu[0]/menu[3]/menu[2]",
    "wnd[0]/mbar/menu[0]/menu[3]/menu[0]",
];

/// Try to open the local file export dialog for VT11
fn try_open_local_file_export(session: &GuiSession) -> bool {
    // Prioritize VB-observed path for 'Save list in file...'
    let candidates = [
        "wnd[0]/mbar/menu[0]/menu[9]/menu[2]", // List -> Export -> Local file (VB example)
        "wnd[0]/mbar/menu[0]/menu[9]/menu[0]", // List -> Export -> Local file (common)
        "wnd[0]/mbar/menu[0]/menu[3]/menu[2]", // Alt path (used in 149)
        "wnd[0]/mbar/menu[0]/menu[3]/menu[0]", // Alt path
    ];

    for path in candidates.iter() {
        if let Ok(menu) = session.find_by_id((*path).to_string()) {
            if let Some(menu_item) = menu.downcast::<GuiMenu>() {
                if menu_item.select().is_ok() {
                    // Consider success if a modal window appeared
                    if let Ok(err_wnd) = exist_ctrl(session, 1, "", true) {
                        if err_wnd.cband {
                            return true;
                        }
                    }
                }
            }
        }
    }

    false
}

/// Start date after applying `monday_include_sunday` (a Monday becomes the previous Sunday).
pub fn effective_start_date(start: NaiveDate, monday_include_sunday: bool) -> NaiveDate {
    use chrono::{Datelike, Weekday};
    if monday_include_sunday && start.weekday() == Weekday::Mon {
        start - chrono::Duration::days(1)
    } else {
        start
    }
}

/// Text for the `-HIGH` date field: blank when both dates are equal (single-date rule).
pub fn high_date_text(start: NaiveDate, end: NaiveDate, fmt: &str) -> String {
    if start == end {
        String::new()
    } else {
        crate::utils::config_ops::format_date_with(fmt, end)
    }
}

/// The `(field, LOW text, HIGH text)` entries to type into the selection screen, in order.
pub fn date_entries(params: &VT11Params, date_fmt: &str) -> Vec<(&'static str, String, String)> {
    // Set date fields based on by_date parameter
    let date_field = if params.by_created_date {
        "K_ERDAT"
    } else {
        "K_DATEN"
    };
    // Explicit per-field ranges (--vt11-closed-date / --vt11-created-date) win over the
    // generic by_date range when they target the same field.
    let mut date_fields: Vec<(&'static str, NaiveDate, NaiveDate)> = Vec::new();
    if params.by_date {
        date_fields.push((date_field, params.start_date, params.end_date));
    }
    for (field, range) in [
        ("K_DATEN", params.closed_range),
        ("K_ERDAT", params.created_range),
    ] {
        if let Some((s, e)) = range {
            date_fields.retain(|(f, _, _)| *f != field);
            date_fields.push((field, s, e));
        }
    }
    let mut out = Vec::new();
    if params.created_only {
        date_fields.retain(|(f, _, _)| *f != "K_DATEN");
        out.push(("K_DATEN", String::new(), String::new()));
    }
    for (field, s, e) in date_fields {
        let eff = effective_start_date(s, params.monday_include_sunday);
        let low = crate::utils::config_ops::format_date_with(date_fmt, eff);
        let high = high_date_text(eff, e, date_fmt);
        out.push((field, low, high));
    }
    out
}

/// Open the multi-select popup behind `button_id`, paste `values` (distinct, normalised,
/// blank-free) and confirm. Returns `Ok(false)` if the popup or paste failed.
fn paste_multi_values(session: &GuiSession, button_id: &str, values: &[String]) -> Result<bool> {
    let values = crate::utils::export_outcome::paste_value_list(values, false);
    if values.is_empty() {
        return Ok(true);
    }
    if let Ok(btn) = session.find_by_id(button_id.to_string()) {
        if let Some(button) = btn.downcast::<GuiButton>() {
            button.press()?;
        }
    }
    std::thread::sleep(std::time::Duration::from_millis(1000));
    if !exist_ctrl(session, 1, "", true)?.cband {
        println!("Multi-select popup did not open for {button_id}");
        return Ok(false);
    }
    let table_id = "tabsTAB_STRIP/tabpSIVA/ssubSCREEN_HEADER:SAPLALDB:3010/tblSAPLALDBSINGLE";
    let ok = crate::utils::sap_ctrl_utils::paste_values_with_scroll(
        session, 1, table_id, &values, 7, "ctxt",
    )?;
    if let Ok(window) = session.find_by_id("wnd[1]".to_string()) {
        if let Some(modal_window) = window.downcast::<GuiModalWindow>() {
            modal_window.send_v_key(8)?;
        }
    }
    Ok(ok)
}

/// LT03's optional last step (port of the macro's `vt11_display_screen_info`): open VT11, apply
/// `variant`, paste `shipments` into `K_TKNUM` from the clipboard (Shift+F12, falls back to row
/// by row), execute and tick all shipment checkmarks (`tbar[1]/btn[30]`). Leaves the session on
/// the VT11 list. `Ok(false)` = nothing found / a step failed (message printed). Control ids come
/// from the macro and have not been run live.
pub fn show_shipments(session: &GuiSession, variant: &str, shipments: &[String]) -> Result<bool> {
    let values = crate::utils::export_outcome::paste_value_list(shipments, false);
    if values.is_empty() {
        println!("VT11 display: no shipments");
        return Ok(false);
    }
    println!(
        "VT11 display: {} shipment(s), variant '{variant}'",
        values.len()
    );
    if !assert_tcode(session, "VT11", Some(0))? {
        println!("VT11 display: could not open VT11");
        return Ok(false);
    }
    if !variant_select(session, "VT11", variant)? {
        println!("VT11 display: variant '{variant}' not selected");
        return Ok(false);
    }

    // multi-selection popup of the shipment field
    if let Ok(btn) = session.find_by_id("wnd[0]/usr/btn%_K_TKNUM_%_APP_%-VALU_PUSH".to_string()) {
        if let Some(button) = btn.downcast::<GuiButton>() {
            button.press()?;
        }
    }
    std::thread::sleep(std::time::Duration::from_millis(1000));
    if !exist_ctrl(session, 1, "", true)?.cband {
        println!(
            "VT11 display: the shipment multi-selection did not open (variant hides K_TKNUM?)"
        );
        return Ok(false);
    }
    let popup_key = |key: i16| -> Result<()> {
        if let Ok(w) = session.find_by_id("wnd[1]".to_string()) {
            if let Some(m) = w.downcast::<GuiModalWindow>() {
                m.send_v_key(key)?;
            }
        }
        Ok(())
    };
    popup_key(16)?; // clear the table first, as the macro does
    let table_id = "tabsTAB_STRIP/tabpSIVA/ssubSCREEN_HEADER:SAPLALDB:3010/tblSAPLALDBSINGLE";
    let mut ok = crate::utils::sap_ctrl_utils::paste_values_via_clipboard(
        session,
        1,
        table_id,
        &values,
        crate::utils::sap_ctrl_utils::PasteKind::Text,
    )?;
    if !ok {
        println!("VT11 display: clipboard paste failed, entering row by row");
        popup_key(16)?;
        ok = crate::utils::sap_ctrl_utils::paste_values_with_scroll(
            session, 1, table_id, &values, 7, "ctxt",
        )?;
    }
    popup_key(8)?; // confirm without the save question, as the other paste paths do
    if !ok {
        println!("VT11 display: shipments not pasted");
        return Ok(false);
    }

    // execute; an information popup means nothing was found
    if let Ok(btn) = session.find_by_id("wnd[0]/tbar[1]/btn[8]".to_string()) {
        if let Some(button) = btn.downcast::<GuiButton>() {
            button.press()?;
        }
    }
    std::thread::sleep(std::time::Duration::from_millis(1000));
    let popup = exist_ctrl(session, 1, "", true)?;
    if popup.cband {
        println!("VT11 display: SAP says '{}' (no shipments?)", popup.ctext);
        return Ok(false);
    }

    // tick all shipment checkmarks
    if let Ok(btn) = session.find_by_id("wnd[0]/tbar[1]/btn[30]".to_string()) {
        if let Some(button) = btn.downcast::<GuiButton>() {
            button.press()?;
            println!("VT11 display: all shipments ticked");
            return Ok(true);
        }
    }
    println!("VT11 display: tick button wnd[0]/tbar[1]/btn[30] not found");
    Ok(false)
}

/// Run VT11 export with the given parameters
///
/// This function is a port of the VBA function VT11_Run_Export
pub fn run_export_outcome(session: &GuiSession, params: &VT11Params) -> Result<ExportOutcome> {
    println!("Running VT11 export...");

    // Check if tCode is active
    if !assert_tcode(session, "VT11", Some(0))? {
        println!("Failed to activate VT11 transaction");
        return Ok(ExportOutcome::Error("VT11: export step failed".to_string()));
    }

    // SAP date format comes from the params (resolved by the caller from CLI/config)
    let date_fmt = params.date_format.as_deref().unwrap_or("mm/dd/yyyy");

    // Format dates for SAP
    let eff_start = effective_start_date(params.start_date, params.monday_include_sunday);
    let start_date_str = crate::utils::config_ops::format_date_with(date_fmt, eff_start);
    let end_date_str = crate::utils::config_ops::format_date_with(date_fmt, params.end_date);

    // Apply variant if provided
    if let Some(variant_name) = &params.sap_variant_name {
        if !variant_name.is_empty() && !variant_select(session, &params.t_code, variant_name)? {
            println!(
                "Failed to select variant '{}' for tCode '{}'",
                variant_name, params.t_code
            );
            // Continue with export even if variant selection failed
        }
    }

    // Shipment status range, only when no variant carries it
    let has_variant = params
        .sap_variant_name
        .as_deref()
        .is_some_and(|v| !v.is_empty());
    if !has_variant {
        if let Some((lo, hi)) = &params.shipment_status {
            for (id, val) in [("K_STTRG-LOW", lo), ("K_STTRG-HIGH", hi)] {
                if let Ok(c) = session.find_by_id(format!("wnd[0]/usr/ctxt{id}")) {
                    if let Some(f) = c.downcast::<GuiCTextField>() {
                        f.set_text(val.clone())?;
                    }
                }
            }
        }
    }

    for (field, low, high) in date_entries(params, date_fmt) {
        println!("Setting {field} to {low} .. {high}");
        for (suffix, text) in [("LOW", low), ("HIGH", high)] {
            let mut set = false;
            if let Ok(txt) = session.find_by_id(format!("wnd[0]/usr/ctxt{field}-{suffix}")) {
                if let Some(text_field) = txt.downcast::<GuiCTextField>() {
                    text_field.set_text(text)?;
                    set = true;
                } else {
                    println!("Error with txt.downcast for {field}-{suffix}");
                }
            } else {
                println!("Error with find_by_id for {field}-{suffix}");
            }
            // creation-date selection: without the field the run would not be limited by date
            if !set && params.created_only && field == "K_ERDAT" {
                return Ok(ExportOutcome::Error(format!(
                    "VT11: cannot set the creation date field {field}-{suffix} (hidden by the variant?)"
                )));
            }
        }
    }

    // Handle delivery limitation if by_delivery is true
    if params.by_delivery {
        println!("Filtering by delivery numbers...");

        // CLI override (--delivery-file / --delivery-col) wins over legacy merge.
        let mut delivery_numbers = match cli_delivery_numbers_override() {
            Ok(Some(nums)) => nums,
            Ok(None) => {
                let mut delivery_numbers = get_delivery_numbers_from_zmdesnr()?;
                let listcheck_numbers = get_delivery_numbers_from_listcheck()?;
                if !listcheck_numbers.is_empty() {
                    println!(
                        "Appending {} deliveries from VT11 ListCheck CSV",
                        listcheck_numbers.len()
                    );
                    delivery_numbers.extend(listcheck_numbers);
                }
                delivery_numbers
            }
            Err(e) => {
                println!("CLI delivery-source error: {e}; falling back to legacy merge");
                let mut delivery_numbers = get_delivery_numbers_from_zmdesnr()?;
                let listcheck_numbers = get_delivery_numbers_from_listcheck()?;
                if !listcheck_numbers.is_empty() {
                    delivery_numbers.extend(listcheck_numbers);
                }
                delivery_numbers
            }
        };

        delivery_numbers = delivery_numbers
            .into_iter()
            .filter(|s| !s.trim().is_empty())
            .collect::<std::collections::HashSet<_>>()
            .into_iter()
            .collect::<Vec<_>>();
        delivery_numbers.sort();
        println!("Sanitized delivery numbers: {}", delivery_numbers.len());

        if !delivery_numbers.is_empty() {
            // Press the multi delivery button
            if let Ok(btn) =
                session.find_by_id("wnd[0]/usr/btn%_S_VBELN_%_APP_%-VALU_PUSH".to_string())
            {
                if let Some(button) = btn.downcast::<GuiButton>() {
                    button.press()?;
                    println!("Pressed multi delivery button");
                }
            }

            // Wait for the popup window to appear
            std::thread::sleep(std::time::Duration::from_millis(1000));

            // Check if popup window exists
            let popup_exists = exist_ctrl(session, 1, "", true)?;
            if popup_exists.cband {
                println!(
                    "Pasting {} delivery numbers using scrollable paste...",
                    delivery_numbers.len()
                );

                // Use the same table ID pattern as VL06O
                let table_id =
                    "tabsTAB_STRIP/tabpSIVA/ssubSCREEN_HEADER:SAPLALDB:3010/tblSAPLALDBSINGLE";
                let batch_size = 7; // Number of visible rows in the table

                // Use paste_values_with_scroll for efficient pasting
                let paste_result = crate::utils::sap_ctrl_utils::paste_values_with_scroll(
                    session,
                    1, // Window index for popup
                    table_id,
                    &delivery_numbers,
                    batch_size,
                    "ctxt",
                )?;

                if !paste_result {
                    println!("Failed to paste delivery numbers");
                    return Ok(ExportOutcome::Error("VT11: export step failed".to_string()));
                }

                println!(
                    "Successfully pasted {} delivery numbers",
                    delivery_numbers.len()
                );

                // Close the popup by pressing Enter to confirm
                if let Ok(window) = session.find_by_id("wnd[1]".to_string()) {
                    if let Some(modal_window) = window.downcast::<GuiModalWindow>() {
                        modal_window.send_v_key(8)?; // (F8) to close modal
                        println!("Confirmed delivery selection and closed popup");
                    }
                }
            }
        } else {
            println!("No delivery numbers found, but delivery limitation is required.");
            println!("VT11 export cannot proceed without delivery numbers.");
            return Ok(ExportOutcome::Error("VT11: export step failed".to_string()));
        }
    }

    // Optional shipment numbers (K_TKNUM)
    if !params.shipment_numbers.is_empty()
        && !paste_multi_values(
            session,
            "wnd[0]/usr/btn%_K_TKNUM_%_APP_%-VALU_PUSH",
            &params.shipment_numbers,
        )?
    {
        return Ok(ExportOutcome::Error(
            "VT11: failed to paste shipment numbers (K_TKNUM)".to_string(),
        ));
    }

    // Handle other limiters if provided
    if let Some(limiter) = &params.limiter {
        if !limiter.is_empty() {
            match limiter.to_lowercase().as_str() {
                "date_range" => {
                    // Blank 2nd description to prevent issues
                    if let Ok(txt) = session.find_by_id("wnd[0]/usr/txtK_TPBEZ-HIGH".to_string()) {
                        if let Some(text_field) = txt.downcast::<GuiTextField>() {
                            text_field.set_text("".to_string())?;
                        }
                    }
                }
                _ => {
                    println!("Unknown limiter type: {limiter}");
                }
            }
        }
    }

    // Execute the transaction
    if let Ok(wnd) = session.find_by_id("wnd[0]".to_string()) {
        if let Some(window) = wnd.downcast::<GuiMainWindow>() {
            window.send_v_key(8)?;
            println!("Sent Execute (F8) key");
        }
    }

    // Check for error (No Shipments Found)
    let err_ctl = exist_ctrl(session, 1, "/usr/txtMESSTXT1", false)?;
    if err_ctl.cband {
        if let Ok(txt) = session.find_by_id("wnd[1]/usr/txtMESSTXT1".to_string()) {
            if let Some(text_field) = txt.downcast::<GuiTextField>() {
                let error_text = text_field.text()?;
                if error_text.contains("No shipments were found for the selection criteria") {
                    println!("No shipments found from dates ({start_date_str} to {end_date_str})");

                    // Close window
                    if let Ok(window) = session.find_by_id("wnd[1]".to_string()) {
                        if let Some(modal_window) = window.downcast::<GuiFrameWindow>() {
                            modal_window.close()?;
                        }
                    }

                    return Ok(ExportOutcome::NoData(error_text));
                }
            }
        }
    }

    // P6: classify status bar / popups after execute
    if let Some(outcome) = crate::utils::export_outcome::classify_screen(
        session,
        crate::utils::export_outcome::ClassifyOptions {
            ignore_display_error: params.ignore_display_error,
        },
    )? {
        println!("VT11 outcome after execute: {outcome:?}");
        return Ok(outcome);
    }

    // Check if layout exists and select it
    if let Some(layout_row) = &params.layout_row {
        if !layout_row.is_empty() {
            // Choose Layout - only open layout selection if a layout is provided
            if let Ok(menu) = session.find_by_id("wnd[0]/mbar/menu[3]/menu[0]/menu[1]".to_string())
            {
                if let Some(menu_item) = menu.downcast::<GuiMenu>() {
                    menu_item.select()?;
                }
            }

            // Check if window exists
            let err_ctl = exist_ctrl(session, 1, "", true)?;

            if err_ctl.cband {
                // String layout name
                let msg = choose_layout(session, &params.t_code, layout_row);
                match msg {
                    Ok(message) if message.is_empty() => {} // no-op
                    Ok(message) => {
                        eprintln!("Message after choosing layout {layout_row}: {message}");
                    }
                    Err(e) => {
                        eprintln!("Error after choosing layout {layout_row}: {e:?}");
                    }
                }

                // If we get here and the layout window is still open, the layout wasn't found
                let err_ctl = exist_ctrl(session, 1, "", true)?;
                if err_ctl.cband {
                    if let Ok(window) = session.find_by_id("wnd[1]".to_string()) {
                        if let Some(modal_window) = window.downcast::<GuiFrameWindow>() {
                            modal_window.close()?;
                        }
                    }

                    println!("Layout ({layout_row}) not found. Setting up layout...");
                    // Setup layout functionality would be implemented here
                }
            }
        } else {
            // If layout is empty or zero-length, close popup window and export as-is
            let err_ctl = exist_ctrl(session, 1, "", true)?;
            if err_ctl.cband {
                if let Ok(window) = session.find_by_id("wnd[1]".to_string()) {
                    if let Some(modal_window) = window.downcast::<GuiFrameWindow>() {
                        modal_window.close()?;
                    }
                }
            }

            println!("Layout is empty or zero-length. Exporting as-is.");
        }
    }

    // `dispatches`: optimise the column widths (the list's Settings menu, from the owner's
    // recording; the export shows the full seal text). Run live 2026-12-15 (works).
    if params.optimize_columns {
        let selected = session
            .find_by_id(VT11_OPTIMIZE_COLUMNS_MENU.to_string())
            .ok()
            .and_then(|c| c.downcast::<GuiMenu>())
            .map(|m| m.select().is_ok())
            .unwrap_or(false);
        if !selected {
            return Ok(ExportOutcome::Error(
                "VT11: optimize column width menu not found or not selectable".to_string(),
            ));
        }
    }

    // Headless runner: explicit target, no config, no Excel fallback.
    // UNVERIFIED live: the local-file menu path (same candidates as `try_open_local_file_export`).
    if let Some(target) = &params.export_target {
        return export_to_target(session, "VT11", VT11_LOCAL_FILE_MENUS, target);
    }

    // Export preference: try local file export if configured; otherwise Excel
    if let Ok(config) = crate::utils::config_types::SapConfig::load() {
        if let Some(exp_type) = config.get_effective_export_type("VT11") {
            if try_open_local_file_export(session) {
                if let Ok(p) = export_local_file(session, "VT11", exp_type, None) {
                    return Ok(ExportOutcome::from_exported_path(&p));
                }
            }
            println!("Local file export path not available; falling back to Excel export...");
        }
    }

    // Export as Excel (fallback)
    if let Ok(menu) = session.find_by_id("wnd[0]/mbar/menu[0]/menu[10]/menu[0]".to_string()) {
        if let Some(menu_item) = menu.downcast::<GuiMenu>() {
            menu_item.select()?;
        }
    }

    // debug
    eprintln!("DEBUG: Exporting to Excel");
    // Check export window
    let run_check = check_export_window(session, "VT11", "SHIPMENT LIST: PLANNING")?;
    match run_check {
        true => {
            println!("Export window opened successfully.");
        }
        false => {
            eprintln!("Error checking export window.");
        }
    }

    // Get file path using the utility function
    let (file_path, file_name) = get_tcode_file_path("VT11", "xlsx");

    // save sap file with prevent_excel_open set to true
    let run_check = save_sap_file(session, &file_path, &file_name, Some(true))?;

    Ok(ExportOutcome::from_saved(run_check, &file_path, &file_name))
}

/// Boolean wrapper kept for menus/sequence; see [`run_export_outcome`].
pub fn run_export(session: &GuiSession, params: &VT11Params) -> Result<bool> {
    Ok(run_export_outcome(session, params)?.into_bool())
}

/// Run VT11 and scan the shipment list to find deliveries/shipments that cannot be entered
/// Returns a vector of delivery numbers to act on
pub fn run_listcheck(session: &GuiSession, params: &VT11Params) -> Result<Vec<String>> {
    println!("Running VT11 listcheck...");

    // Ensure tcode is active
    if !assert_tcode(session, "VT11", Some(0))? {
        println!("Failed to activate VT11 transaction");
        return Ok(Vec::new());
    }

    // Determine effective variant/layout: prefer params, fallback to config
    let mut eff_variant = params.sap_variant_name.clone();
    let mut eff_layout = params.layout_row.clone();
    if eff_variant.is_none() || eff_layout.is_none() {
        if let Ok(config) = crate::utils::config_types::SapConfig::load() {
            // Prefer dedicated listcheck section first
            if let Some(cfg) = config.get_tcode_config("VT11.listcheck", Some(false)) {
                if eff_variant.is_none() {
                    eff_variant = cfg.get("variant").cloned();
                }
                if eff_layout.is_none() {
                    eff_layout = cfg.get("layout").cloned();
                }
            }
            // Fallback to standard VT11 section
            if eff_variant.is_none() || eff_layout.is_none() {
                if let Some(cfg) = config.get_tcode_config("VT11", Some(false)) {
                    if eff_variant.is_none() {
                        eff_variant = cfg.get("variant").cloned();
                    }
                    if eff_layout.is_none() {
                        eff_layout = cfg.get("layout").cloned();
                    }
                }
            }
        }
    }

    // Variant (if configured)
    if let Some(variant_name) = &eff_variant {
        if !variant_name.is_empty() && !variant_select(session, &params.t_code, variant_name)? {
            println!(
                "Failed to select variant '{}' for tCode '{}'",
                variant_name, params.t_code
            );
        }
    }

    // Date range (if by_date)
    println!("DEBUG: params.by_date: {}", params.by_date);
    if params.by_date {
        let today = chrono::Local::now().date_naive();
        let mut start = params.start_date;
        let mut end = params.end_date;
        // If no explicit high provided (same day), default to yesterday..tomorrow
        if start == end {
            start = today - chrono::Duration::days(1);
            end = today + chrono::Duration::days(1);
        }
        let start_date_str = format!("{}*", start.format("%m/%d/%Y"));
        let end_date_str = format!("{}*", end.format("%m/%d/%Y"));
        if let Ok(txt) = session.find_by_id("wnd[0]/usr/txtK_TPBEZ-LOW".to_string()) {
            if let Some(text_field) = txt.downcast::<GuiTextField>() {
                text_field.set_text(start_date_str)?;
            }
        }
        if let Ok(txt) = session.find_by_id("wnd[0]/usr/txtK_TPBEZ-HIGH".to_string()) {
            if let Some(text_field) = txt.downcast::<GuiTextField>() {
                text_field.set_text(end_date_str)?;
            }
        }
    }

    // Execute (F8)
    if let Ok(wnd) = session.find_by_id("wnd[0]".to_string()) {
        if let Some(window) = wnd.downcast::<GuiMainWindow>() {
            window.send_v_key(8)?;
        }
    }

    // Optional layout selection
    if let Some(layout_row) = &eff_layout {
        if !layout_row.is_empty() {
            if let Ok(menu) = session.find_by_id("wnd[0]/mbar/menu[3]/menu[0]/menu[1]".to_string())
            {
                if let Some(menu_item) = menu.downcast::<GuiMenu>() {
                    let _ = menu_item.select();
                }
            }
            let _ = exist_ctrl(session, 1, "", true)?;
            let _ = choose_layout(session, &params.t_code, layout_row);
            if let Ok(window) = session.find_by_id("wnd[1]".to_string()) {
                if let Some(modal_window) = window.downcast::<GuiFrameWindow>() {
                    let _ = modal_window.close();
                }
            }
        }
    }

    // Iterate list to collect blocked and unblocked deliveries from status bar
    // Structure: (shipment, delivery, user, timestamp, is_blocked)
    let mut shipments_data: Vec<(String, String, String, String, bool)> = Vec::new();
    let mut deliveries: Vec<String> = Vec::new();
    let mut rows: Vec<(String, String, String)> = Vec::new(); // (shipment, delivery, user) - blocked only
    let mut total_attempted: u32 = 0;
    let mut blocked_count: u32 = 0;
    let re_specific = Regex::new(r"(?s)This delivery \((\d+)\) is currently being processed[^\(]*\(([A-Za-z][A-Za-z0-9_]+)\)").unwrap();
    let re_any = Regex::new(r"\b\d{7,}\b").unwrap();
    let re_user = Regex::new(r"\(([A-Za-z][A-Za-z0-9_]+)\)").unwrap();

    // We will attempt a fixed range of row label positions as per VBA notes: lbl[8,n]
    // Try multiple pages; between pages send VKey 82 (Page Down) to scroll
    let mut seen_first_rows: HashSet<String> = HashSet::new();
    loop {
        // Detect short lists by checking the first visible row label text.
        let mut first_row_key = String::new();
        if let Ok(lbl0) = session.find_by_id("wnd[0]/usr/lbl[8,4]".to_string()) {
            if let Some(label0) = lbl0.downcast::<GuiLabel>() {
                first_row_key = label0.text().unwrap_or_default();
            }
        }
        if !first_row_key.is_empty() {
            if seen_first_rows.contains(&first_row_key) {
                // We are seeing the same first row again; break to avoid looping
                break;
            }
            seen_first_rows.insert(first_row_key);
        } else {
            // No first row visible; end
            break;
        }

        // Walk down visible rows until a row is not found
        let mut row = 4;
        loop {
            let lbl_path = format!("wnd[0]/usr/lbl[8,{row}]");
            if let Ok(lbl) = session.find_by_id(lbl_path.clone()) {
                if let Some(label) = lbl.downcast::<GuiLabel>() {
                    let _ = label.set_focus();
                    let shipment_text = label.text().unwrap_or_default();
                    let shipment_number = re_any
                        .captures(&shipment_text)
                        .and_then(|c| c.get(0))
                        .map(|m| m.as_str().to_string())
                        .unwrap_or_default();
                    // Enter - count this as an attempt to go deeper
                    total_attempted += 1;
                    if let Ok(wnd0) = session.find_by_id("wnd[0]".to_string()) {
                        if let Some(win0) = wnd0.downcast::<GuiMainWindow>() {
                            win0.send_v_key(2)?; // F2 (not ENTER)
                        }
                    }

                    std::thread::sleep(std::time::Duration::from_millis(250));

                    // Handle popups that might appear after pressing F2
                    // There might be up to 3 popups, check and send vkey 0 if they exist
                    for _ in 0..3 {
                        if let Ok(popup_check) = exist_ctrl(session, 1, "", true) {
                            if popup_check.cband {
                                // Try to send vkey 0 to the popup window
                                if let Ok(popup_window) = session.find_by_id("wnd[1]".to_string()) {
                                    if let Some(modal_window) =
                                        popup_window.downcast::<GuiModalWindow>()
                                    {
                                        let _ = modal_window.send_v_key(0);
                                    }
                                }
                                // // Also try sending vkey 0 via main window as fallback
                                // if let Ok(wnd0) = session.find_by_id("wnd[0]".to_string()) {
                                //     if let Some(win0) = wnd0.downcast::<GuiMainWindow>() {
                                //         let _ = win0.send_v_key(0);
                                //     }
                                // }
                                // Small delay to allow popup to process
                                std::thread::sleep(std::time::Duration::from_millis(100));
                            } else {
                                // No popup found, break early
                                break;
                            }
                        } else {
                            // Error checking for popup, break
                            break;
                        }
                    }

                    let timestamp = Local::now().format("%Y-%m-%d %H:%M:%S").to_string();

                    // Extract delivery and user from status bar (available for both blocked and unblocked)
                    // The status bar shows delivery and userid when pressing ENTER on shipment
                    let mut delivery = String::new();
                    let mut user = String::new();
                    let mut is_blocked = false;

                    if let Ok(sbar) = session.find_by_id("wnd[0]/sbar".to_string()) {
                        if let Some(status) = sbar.downcast::<GuiStatusbar>() {
                            let msg = status.text().unwrap_or_default();

                            // Try to extract delivery and user from status bar message
                            if let Some(caps) = re_specific.captures(&msg) {
                                // Specific pattern: "This delivery (1234567) is currently being processed... (USERID)"
                                delivery = caps
                                    .get(1)
                                    .map(|m| m.as_str().to_string())
                                    .unwrap_or_default();
                                user = caps
                                    .get(2)
                                    .map(|m| m.as_str().to_string())
                                    .unwrap_or_default();
                                is_blocked = true;
                            } else if msg.to_lowercase().contains("process")
                                || msg.to_lowercase().contains("lock")
                            {
                                // Generic blocked message - try to extract delivery and user
                                if let Some(cap) = re_any.captures(&msg) {
                                    if let Some(m) = cap.get(0) {
                                        delivery = m.as_str().to_string();
                                    }
                                }
                                if let Some(ucap) = re_user.captures(&msg) {
                                    if let Some(m) = ucap.get(1) {
                                        let candidate = m.as_str().to_string();
                                        if candidate != delivery {
                                            user = candidate;
                                        }
                                    }
                                }
                                is_blocked = true;
                            } else {
                                // No error message - shipment is unblocked
                                // Try to extract delivery/user if they're shown in status bar
                                // (delivery and userid are shown when pressing ENTER, even for unblocked)
                                if let Some(cap) = re_any.captures(&msg) {
                                    if let Some(m) = cap.get(0) {
                                        let candidate = m.as_str().to_string();
                                        // Check if it looks like a delivery number (7+ digits)
                                        if candidate.len() >= 7 {
                                            delivery = candidate;
                                        }
                                    }
                                }
                                if let Some(ucap) = re_user.captures(&msg) {
                                    if let Some(m) = ucap.get(1) {
                                        let candidate = m.as_str().to_string();
                                        if candidate != delivery {
                                            user = candidate;
                                        }
                                    }
                                }
                                is_blocked = false;
                            }
                        }
                    }

                    // Check for navigation vs status bar message
                    let mut went_deeper = false;
                    if let Ok(info) = session.info() {
                        if let Ok(tx) = info.transaction() {
                            went_deeper = !tx.contains("VT11");
                        }
                    }

                    if went_deeper {
                        // Successfully entered - this shipment is unblocked
                        // We already extracted delivery/user from status bar above
                        if !shipment_number.is_empty() {
                            shipments_data.push((
                                shipment_number.clone(),
                                delivery.clone(),
                                user.clone(),
                                timestamp.clone(),
                                false,
                            ));
                        }
                        if let Ok(wnd0) = session.find_by_id("wnd[0]".to_string()) {
                            if let Some(win0) = wnd0.downcast::<GuiMainWindow>() {
                                win0.send_v_key(3)?; // Back
                            }
                        }
                    } else {
                        // Check if blocked
                        if is_blocked {
                            blocked_count += 1;
                            if !delivery.is_empty() {
                                deliveries.push(delivery.clone());
                            }
                            if !shipment_number.is_empty() {
                                shipments_data.push((
                                    shipment_number.clone(),
                                    delivery.clone(),
                                    user.clone(),
                                    timestamp.clone(),
                                    true,
                                ));
                                if !delivery.is_empty() {
                                    rows.push((shipment_number.clone(), delivery, user));
                                }
                            }
                        } else {
                            // Not blocked - shipment is unblocked
                            if !shipment_number.is_empty() {
                                shipments_data.push((
                                    shipment_number.clone(),
                                    delivery.clone(),
                                    user.clone(),
                                    timestamp.clone(),
                                    false,
                                ));
                            }
                        }
                        if let Ok(w1) = session.find_by_id("wnd[1]".to_string()) {
                            if let Some(modal) = w1.downcast::<GuiModalWindow>() {
                                let _ = modal.send_v_key(3);
                            }
                        }
                    }

                    // Next row
                    row += 1;
                }
            } else {
                // Row not found in current viewport; proceed to next page
                break;
            }
        }
        // Page down to scroll list
        if let Ok(wnd0) = session.find_by_id("wnd[0]".to_string()) {
            if let Some(win0) = wnd0.downcast::<GuiMainWindow>() {
                let _ = win0.send_v_key(82); // Page Down
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(150));
    }

    // Dedup
    deliveries = deliveries
        .into_iter()
        .filter(|s| !s.trim().is_empty())
        .collect::<std::collections::HashSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();

    // Write CSV if we captured any (shipment, delivery, user) rows
    let reports_dir = get_reports_dir();
    let subdir = format!("{reports_dir}\\vt11_listcheck");
    let _ = create_dir_all(&subdir);
    let ts = Local::now().format("%Y%m%d_%H%M%S");
    let csv_path = format!("{subdir}\\vt11_listcheck_{ts}.csv");
    if let Ok(mut f) = File::create(&csv_path) {
        let _ = writeln!(f, "Shipment,Delivery,User");
        for (ship, deliv, user) in rows {
            let ship_s = ship.trim();
            let deliv_s = deliv.trim();
            let user_s = user.trim();
            if !ship_s.is_empty() && !deliv_s.is_empty() {
                let _ = writeln!(f, "{ship_s},{deliv_s},{user_s}");
            }
        }
        println!("VT11 ListCheck CSV written: {csv_path}");
    } else {
        eprintln!("Failed to create VT11 ListCheck CSV file");
    }

    // Write statistics to JSON file
    #[derive(Serialize, Deserialize)]
    struct ShipmentInfo {
        shipment: String,
        delivery: String,
        user: String,
        timestamp: String,
    }

    #[derive(Serialize, Deserialize)]
    struct ListCheckStats {
        total_attempted: u32,
        blocked_count: u32,
        unblocked_count: u32,
        blocked_shipments: Vec<ShipmentInfo>,
        unblocked_shipments: Vec<ShipmentInfo>,
        timestamp: String,
    }

    // Separate blocked and unblocked shipments, deduplicating by shipment number
    let mut blocked_shipments_dedup: Vec<ShipmentInfo> = Vec::new();
    let mut unblocked_shipments_dedup: Vec<ShipmentInfo> = Vec::new();
    let mut seen_blocked: HashSet<String> = HashSet::new();
    let mut seen_unblocked: HashSet<String> = HashSet::new();

    for (shipment, delivery, user, timestamp, is_blocked) in shipments_data {
        if is_blocked {
            if !seen_blocked.contains(&shipment) {
                seen_blocked.insert(shipment.clone());
                blocked_shipments_dedup.push(ShipmentInfo {
                    shipment: shipment.clone(),
                    delivery: delivery.clone(),
                    user: user.clone(),
                    timestamp: timestamp.clone(),
                });
            }
        } else if !seen_unblocked.contains(&shipment) {
            seen_unblocked.insert(shipment.clone());
            unblocked_shipments_dedup.push(ShipmentInfo {
                shipment: shipment.clone(),
                delivery: delivery.clone(),
                user: user.clone(),
                timestamp: timestamp.clone(),
            });
        }
    }

    let stats = ListCheckStats {
        total_attempted,
        blocked_count,
        unblocked_count: unblocked_shipments_dedup.len() as u32,
        blocked_shipments: blocked_shipments_dedup,
        unblocked_shipments: unblocked_shipments_dedup,
        timestamp: Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
    };

    let json_path = format!("{subdir}\\vt11_listcheck_{ts}.json");
    if let Ok(json_content) = serde_json::to_string_pretty(&stats) {
        if let Ok(mut f) = File::create(&json_path) {
            if writeln!(f, "{json_content}").is_ok() {
                println!("VT11 ListCheck stats written: {json_path}");
            } else {
                eprintln!("Failed to write VT11 ListCheck stats JSON file");
            }
        } else {
            eprintln!("Failed to create VT11 ListCheck stats JSON file");
        }
    } else {
        eprintln!("Failed to serialize VT11 ListCheck stats");
    }

    println!("Found {blocked_count} blocked shipments out of {total_attempted} total attempted");
    println!("Found {} blocked deliveries", deliveries.len());
    Ok(deliveries)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    #[test]
    fn monday_rule() {
        // 2026-11-09 is a Monday
        assert_eq!(effective_start_date(d(2026, 11, 9), true), d(2026, 11, 8));
        assert_eq!(effective_start_date(d(2026, 11, 9), false), d(2026, 11, 9));
        assert_eq!(effective_start_date(d(2026, 11, 10), true), d(2026, 11, 10));
    }

    #[test]
    fn date_entries_default_and_created_only() {
        let range = (d(2026, 11, 29), d(2026, 12, 5));
        let p = VT11Params {
            closed_range: Some(range),
            ..VT11Params::default()
        };
        assert_eq!(
            date_entries(&p, "yyyy-mm-dd"),
            [("K_DATEN", "2026-11-29".into(), "2026-12-05".into())]
        );
        // legacy creation-date range: K_DATEN is not touched
        let p = VT11Params {
            created_range: Some(range),
            ..VT11Params::default()
        };
        assert_eq!(
            date_entries(&p, "yyyy-mm-dd"),
            [("K_ERDAT", "2026-11-29".into(), "2026-12-05".into())]
        );
        // created only: K_DATEN is blanked, also when a closed range was given
        let p = VT11Params {
            created_range: Some((d(2026, 11, 30), d(2026, 11, 30))),
            closed_range: Some(range),
            created_only: true,
            ..VT11Params::default()
        };
        assert_eq!(
            date_entries(&p, "yyyy-mm-dd"),
            [
                ("K_DATEN", String::new(), String::new()),
                ("K_ERDAT", "2026-11-30".into(), String::new()),
            ]
        );
        // nothing selected: nothing typed
        assert!(date_entries(&VT11Params::default(), "yyyy-mm-dd").is_empty());
    }

    #[test]
    fn single_date_rule() {
        assert_eq!(
            high_date_text(d(2026, 11, 10), d(2026, 11, 10), "mm/dd/yyyy"),
            ""
        );
        assert_eq!(
            high_date_text(d(2026, 11, 8), d(2026, 11, 9), "mm/dd/yyyy"),
            "11/09/2026"
        );
        assert_eq!(
            high_date_text(d(2026, 11, 8), d(2026, 11, 9), "yyyy-mm-dd"),
            "2026-11-09"
        );
    }
}
