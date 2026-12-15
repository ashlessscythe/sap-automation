use crate::utils::export_outcome::{classify_after_execute, ClassifyOptions, ExportOutcome};
use crate::utils::sap_export_utils::{export_to_target, ExportTarget};
use sap_scripting::*;
use windows::core::Result;

use crate::utils::choose_layout_utils::choose_layout;
use crate::utils::config_types::SapConfig;
use crate::utils::sap_ctrl_utils::exist_ctrl;
use crate::utils::sap_export_utils::export_local_file;
use crate::utils::sap_file_utils::{get_tcode_file_path, save_sap_file};
use crate::utils::sap_tcode_utils::{assert_tcode, variant_select};
use crate::utils::sap_wnd_utils::check_export_window;

/// Struct to hold LX03 export parameters
#[derive(Debug)]
pub struct LX03Params {
    pub sap_variant_name: Option<String>,
    pub layout_row: Option<String>,
    pub export_type: Option<u8>,
    pub t_code: String,
    /// Headless export (`abc` reports): classify the screen after execute and save the list as a
    /// local file at this target. `None` keeps the legacy behaviour (config export type / Excel).
    pub export_target: Option<ExportTarget>,
    /// With `export_target`: treat "no display authorization" as harmless.
    pub ignore_display_error: bool,
}

impl Default for LX03Params {
    fn default() -> Self {
        Self {
            sap_variant_name: None,
            layout_row: None,
            export_type: None,
            t_code: "LX03".to_string(),
            export_target: None,
            ignore_display_error: false,
        }
    }
}

/// Menu entry of the local-file export (same one the legacy path uses).
const LX03_LOCAL_FILE_MENUS: &[&str] = &["wnd[0]/mbar/menu[0]/menu[1]/menu[2]"];

/// Resolve local-file export type when configured. `None` means use Excel `.xlsx`.
fn resolve_export_type(params: &LX03Params) -> Option<u8> {
    if let Some(export_type) = params.export_type {
        return Some(export_type);
    }
    if let Ok(config) = SapConfig::load() {
        return config.get_effective_export_type("LX03");
    }
    None
}

/// Run LX03 export with the given parameters
pub fn run_export_outcome(session: &GuiSession, params: &LX03Params) -> Result<ExportOutcome> {
    println!("Running LX03 export...");

    if !assert_tcode(session, "LX03", Some(0))? {
        println!("Failed to activate LX03 transaction");
        return Ok(ExportOutcome::Error("LX03: export step failed".to_string()));
    }

    if let Some(variant_name) = &params.sap_variant_name {
        if !variant_name.is_empty() && !variant_select(session, &params.t_code, variant_name)? {
            println!(
                "Failed to select variant '{}' for tCode '{}'",
                variant_name, params.t_code
            );
            return Ok(ExportOutcome::Error("LX03: export step failed".to_string()));
        }
    }

    if let Ok(btn) = session.find_by_id("wnd[0]/tbar[1]/btn[8]".to_string()) {
        if let Some(button) = btn.downcast::<GuiButton>() {
            button.press()?;
        }
    }

    if let Some(layout_row) = &params.layout_row {
        if !layout_row.is_empty() {
            match choose_layout(session, &params.t_code, layout_row) {
                Ok(message) if message.is_empty() => {}
                Ok(message) => {
                    println!("Message after choosing layout {layout_row}: {message}");
                }
                Err(e) => {
                    println!("Error choosing layout {layout_row}: {e}");
                    return Ok(ExportOutcome::Error("LX03: export step failed".to_string()));
                }
            }

            let err_ctl = exist_ctrl(session, 1, "", true)?;
            if err_ctl.cband {
                if let Ok(window) = session.find_by_id("wnd[1]".to_string()) {
                    if let Some(modal_window) = window.downcast::<GuiFrameWindow>() {
                        modal_window.close()?;
                    }
                }
                println!("Layout ({layout_row}) not found.");
                return Ok(ExportOutcome::Error("LX03: export step failed".to_string()));
            }
        }
    }

    // Headless export of the abc reports (`n999`): a screen check, then the local file at the target.
    if let Some(target) = &params.export_target {
        let opts = ClassifyOptions {
            ignore_display_error: params.ignore_display_error,
        };
        if let Some(o) = classify_after_execute(session, "LX03", "/usr/ctxtP_LGNUM", opts)? {
            println!("LX03 outcome after execute: {o:?}");
            return Ok(o);
        }
        return export_to_target(session, "LX03", LX03_LOCAL_FILE_MENUS, target);
    }

    // Local file when export_type is set; otherwise Excel .xlsx (ZMDESNR parity).
    if let Some(export_type) = resolve_export_type(params) {
        if let Ok(menu) = session.find_by_id("wnd[0]/mbar/menu[0]/menu[1]/menu[2]".to_string()) {
            if let Some(menu_item) = menu.downcast::<GuiMenu>() {
                if menu_item.select().is_ok() {
                    return match export_local_file(session, "LX03", export_type, None) {
                        Ok(p) => Ok(ExportOutcome::from_exported_path(&p)),
                        Err(e) => {
                            println!("Error exporting LX03 data: {e}");
                            Ok(ExportOutcome::Error(format!("LX03 export failed: {e}")))
                        }
                    };
                }
            }
            println!("Failed to open LX03 local file export menu");
        } else {
            println!("LX03 local file export menu not found");
        }
        println!("Local file export path not available; falling back to Excel export...");
    }

    // Spreadsheet / Excel export (menu sibling of local-file menu[2])
    if let Ok(menu) = session.find_by_id("wnd[0]/mbar/menu[0]/menu[1]/menu[1]".to_string()) {
        if let Some(menu_item) = menu.downcast::<GuiMenu>() {
            menu_item.select()?;
        } else {
            println!("Failed to open LX03 Excel export menu");
            return Ok(ExportOutcome::Error("LX03: export step failed".to_string()));
        }
    } else {
        println!("LX03 Excel export menu not found");
        return Ok(ExportOutcome::Error("LX03: export step failed".to_string()));
    }

    let run_check = check_export_window(session, "LX03", "BIN STATUS REPORT: OVERVIEW")?;
    if !run_check {
        println!("Error checking LX03 export window");
        return Ok(ExportOutcome::Error("LX03: export step failed".to_string()));
    }

    let (file_path, file_name) = get_tcode_file_path("LX03", "xlsx");
    let run_check = save_sap_file(session, &file_path, &file_name, Some(true))?;
    Ok(ExportOutcome::from_saved(run_check, &file_path, &file_name))
}

/// Boolean wrapper kept for menus/sequence; see [`run_export_outcome`].
pub fn run_export(session: &GuiSession, params: &LX03Params) -> Result<bool> {
    Ok(run_export_outcome(session, params)?.into_bool())
}
