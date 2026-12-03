//! VT22 (change documents for shipments), headless export step for the `add_del` report
//! (spec 3.7 / 5.18 row 137, port of `vt22_changes` in `Ops_.bas`).
//!
//! Config-agnostic: everything arrives through [`Vt22Params`]; no `SapConfig`, no CLI overrides,
//! no clock. The export target is built by the caller (`export_file_name("VT22", 1, now)` gives
//! `<yyyymmddhhmmss>[-<session tag>]_VT22.txt`, the session tag of parallel runs included).
//!
//! Flow: start VT22 -> variant (`variant_select`, the variant carries the selection window) ->
//! optional dates (only when `date_from`/`date_to` are set; the add_del flow leaves them `None`)
//! -> multi-selection `OBJECT` (shipments; the shared `paste_values_with_scroll_kind` helper, so
//! `--use-clipboard` applies: Shift+F12 upload, verified, row-by-row fallback) -> radio
//! `radVERSION1` ("changes in shipment") -> execute -> outcome check -> layout (`btn[33]` +
//! `check_select_layout`, STRICT: an unknown layout is an error, never an export with other
//! columns) -> export "text with tabs" (`export_type` 1) to the target.
//!
//! Outcomes: empty `shipments` / no target / wrong export type / blank layout = `Error` BEFORE
//! SAP is touched. After execute: still on the selection screen with a status text, or a status
//! text / popup saying there are no changes = `NoData`; error markers = `Error`; layout not
//! found = `Error`; export saved = `File(path)`.
//!
//! NOT run against SAP by the author. UNVERIFIED live (every id comes from the VBA only):
//! * selection screen: `wnd[0]/usr/btn%_OBJECT_%_APP_%-VALU_PUSH` (shipment multi-selection),
//!   the radio `wnd[0]/usr/radVERSION1`, execute `wnd[0]/tbar[1]/btn[8]`,
//! * the optional date fields `wnd[0]/usr/ctxtG_UDATE-LOW` / `-HIGH` (commented out in the VBA),
//! * the multi-selection popup is the generic `SAPLALDB:3010/tblSAPLALDBSINGLE` table
//!   (`ctxt`/`txt` cells are both tried), the "continue" popup after pasting (`wnd[2]`),
//! * that shipments pasted zero-padded to 10 digits match the change-document object ids (the
//!   macro pastes the raw sheet column; real shipment numbers have 10 digits already),
//! * `radVERSION1` is the marker of the selection screen (`classify_after_execute`),
//! * status / popup texts for "no changes" ([`no_changes_text`]: "no change", "no data",
//!   "no documents"; the real wording is unknown),
//! * the layout button `wnd[0]/tbar[1]/btn[33]` on the VT22 list and the classic list chooser
//!   (`wnd[1]/usr/lbl[1,i]` rows, double click) of `check_select_layout`, and that a layout name
//!   SAP does not know ends in `Params.err` / `run_check = false`,
//! * the export menu `wnd[0]/mbar/menu[0]/menu[1]/menu[2]` (VBA; the `menu[3]/menu[2]` entry of
//!   the other tcodes is tried second), the dialog "Save list in file", the radio
//!   `SPOPLI-SELFLAG[1,0]` (text with tabs) and `wnd[1]/tbar[0]/btn[0]`, then the file dialog
//!   of `export_to_target`.
//!
//! Deviations from the VBA: no clipboard copy is forced (default = row-by-row entry, like the
//! other tcodes, `--use-clipboard` = the VBA's way); no retry loop around the paste; dates are
//! only typed when asked for.
#![allow(dead_code)]

use chrono::NaiveDate;
use sap_scripting::*;
use windows::core::Result;

use crate::utils::export_outcome::{classify_after_execute, ClassifyOptions, ExportOutcome};
use crate::utils::sap_ctrl_utils::{
    clean_paste_values, exist_ctrl, paste_values_with_scroll_kind, PasteKind,
};
use crate::utils::sap_export_utils::{export_to_target, ExportTarget};
use crate::utils::sap_tcode_utils::{assert_tcode, variant_select};
use crate::utils::sap_wnd_utils::answer_popup_yes;

const MULTI_TABLE_ID: &str =
    "tabsTAB_STRIP/tabpSIVA/ssubSCREEN_HEADER:SAPLALDB:3010/tblSAPLALDBSINGLE";
pub const OBJECT_BUTTON: &str = "wnd[0]/usr/btn%_OBJECT_%_APP_%-VALU_PUSH";
pub const VERSION_RADIO: &str = "wnd[0]/usr/radVERSION1";
pub const EXECUTE_BUTTON: &str = "wnd[0]/tbar[1]/btn[8]";
pub const DATE_LOW: &str = "wnd[0]/usr/ctxtG_UDATE-LOW";
pub const DATE_HIGH: &str = "wnd[0]/usr/ctxtG_UDATE-HIGH";
/// Selection-screen marker for `classify_after_execute` (relative to `wnd[0]`).
const SELECTION_MARKER: &str = "/usr/radVERSION1";
/// VBA path first; the local-file entry of the sibling tcodes second (the dialog title is
/// checked, so a wrong entry is closed again).
pub const EXPORT_MENUS: &[&str] = &[
    "wnd[0]/mbar/menu[0]/menu[1]/menu[2]",
    "wnd[0]/mbar/menu[0]/menu[3]/menu[2]",
];
/// Text with tabs.
pub const EXPORT_TYPE: u8 = 1;

/// VT22 parameters.
#[derive(Debug, Clone)]
pub struct Vt22Params {
    /// Shipment numbers (numeric ids; the caller may pass them padded or not).
    pub shipments: Vec<String>,
    /// Variant of the selection screen (carries the selection window); `None` = as it is.
    pub variant: Option<String>,
    /// Saved list layout (strict); `None` / blank = export the list as displayed.
    pub layout: Option<String>,
    /// Change date range `G_UDATE`; `None` (the add_del default) types no dates.
    pub date_from: Option<NaiveDate>,
    pub date_to: Option<NaiveDate>,
    /// Config-style date format typed into SAP; `None` = `mm/dd/yyyy`.
    pub date_format: Option<String>,
    /// Required: this step only runs headless (`export_type` must be 1).
    pub export_target: Option<ExportTarget>,
    pub ignore_display_error: bool,
    pub t_code: String,
}

impl Default for Vt22Params {
    fn default() -> Self {
        Self {
            shipments: Vec::new(),
            variant: None,
            layout: None,
            date_from: None,
            date_to: None,
            date_format: None,
            export_target: None,
            ignore_display_error: false,
            t_code: "VT22".to_string(),
        }
    }
}

/// Shipments as pasted: non-digits removed, blanks dropped, all-digit ids left-padded with zeros
/// to 10 (the form stored in the change documents), duplicates removed keeping the first
/// (pure).
pub fn normalize_shipments(raw: &[String]) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    clean_paste_values(raw, PasteKind::Numeric)
        .into_iter()
        .map(|v| format!("{v:0>10}"))
        .filter(|v| seen.insert(v.clone()))
        .collect()
}

/// Parameter check before touching SAP (pure). `Err` carries the message.
pub fn validate(params: &Vt22Params) -> std::result::Result<(), String> {
    if normalize_shipments(&params.shipments).is_empty() {
        return Err("no shipments given".to_string());
    }
    match &params.export_target {
        None => return Err("no export target (this step only runs headless)".to_string()),
        Some(t) if t.export_type != EXPORT_TYPE => {
            return Err(format!(
                "export type must be {EXPORT_TYPE} (text with tabs), got {}",
                t.export_type
            ))
        }
        _ => {}
    }
    if let Some(l) = &params.layout {
        // check_select_layout ignores names of one character or less: refuse instead of
        // silently exporting with the wrong columns
        let t = l.trim();
        if !t.is_empty() && t.chars().count() < 2 {
            return Err(format!("layout name '{t}' is too short"));
        }
    }
    if params.date_from.is_some() != params.date_to.is_some() {
        return Err("date_from and date_to must be given together".to_string());
    }
    Ok(())
}

/// The layout to select: trimmed, `None` when blank (pure).
pub fn layout_name(params: &Vt22Params) -> Option<String> {
    params
        .layout
        .as_deref()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(str::to_string)
}

/// The two date strings typed into `G_UDATE-LOW` / `-HIGH`, `None` when no dates are asked for.
/// A reversed range is raised to `date_from` (pure).
pub fn date_fields(params: &Vt22Params) -> Option<(String, String)> {
    let (from, to) = (params.date_from?, params.date_to?);
    let fmt = params.date_format.as_deref().unwrap_or("mm/dd/yyyy");
    Some((
        crate::utils::config_ops::format_date_with(fmt, from),
        crate::utils::config_ops::format_date_with(fmt, to.max(from)),
    ))
}

/// True when a status bar / popup text says that no change documents exist (pure, guessed
/// wording, see "Unverified live").
pub fn no_changes_text(text: &str) -> bool {
    let t = text.to_lowercase();
    ["no change", "no data", "no documents", "no entries"]
        .iter()
        .any(|k| t.contains(k))
}

/// Classify the texts shown after execute (pure): a "no changes" text is `NoData`, anything else
/// `None` (the generic classifier handles the rest).
pub fn classify_vt22_texts(status: &str, popup: &str) -> Option<ExportOutcome> {
    [status, popup]
        .into_iter()
        .find(|t| no_changes_text(t))
        .map(|t| ExportOutcome::NoData(t.trim().to_string()))
}

/// Interpret the result of `check_select_layout` (pure): only `run_check` with no error text is
/// a success; a blank error with `run_check` false is "chooser did not select anything".
pub fn layout_result(run_check: bool, err: &str, name: &str) -> std::result::Result<(), String> {
    if !err.trim().is_empty() {
        Err(err.trim().to_string())
    } else if !run_check {
        Err(format!("layout '{name}' was not selected"))
    } else {
        Ok(())
    }
}

fn fail(msg: &str) -> Result<ExportOutcome> {
    Ok(ExportOutcome::Error(format!("VT22: {msg}")))
}

/// Open the shipment multi-selection, clear it, paste, confirm and close it. Ok(false) = failed.
fn paste_shipments(session: &GuiSession, shipments: &[String]) -> Result<bool> {
    if !crate::zmdetpc::press(session, OBJECT_BUTTON)? {
        println!("VT22: shipment multi-selection button not found ({OBJECT_BUTTON})");
        return Ok(false);
    }
    if let Ok(w) = session.find_by_id("wnd[1]".to_string()) {
        if let Some(m) = w.downcast::<GuiModalWindow>() {
            m.send_v_key(16)?; // clear previous entries
        }
    }
    let mut pasted = false;
    for prefix in ["ctxt", "txt"] {
        if paste_values_with_scroll_kind(
            session,
            1,
            MULTI_TABLE_ID,
            shipments,
            7,
            prefix,
            PasteKind::Numeric,
        )? {
            pasted = true;
            break;
        }
    }
    if !pasted {
        println!("VT22: could not paste the shipments");
        return Ok(false);
    }
    let _ = answer_popup_yes(session, 2, 5)?;
    if !crate::zmdetpc::row0_filled(session) {
        println!("VT22: paste not visible in the multi-selection window");
        crate::zmdetpc::close_wnd1(session);
        return Ok(false);
    }
    if let Ok(w) = session.find_by_id("wnd[1]".to_string()) {
        if let Some(m) = w.downcast::<GuiModalWindow>() {
            m.send_v_key(8)?; // close multi-window
        }
    }
    let _ = answer_popup_yes(session, 2, 5)?;
    Ok(true)
}

/// Run VT22 (changes in shipment) for `params.shipments` and export to the target.
pub fn run_export_outcome(session: &GuiSession, params: &Vt22Params) -> Result<ExportOutcome> {
    println!("Running VT22 export...");
    if let Err(m) = validate(params) {
        return fail(&m);
    }
    let target = params.export_target.as_ref().expect("validated");
    let shipments = normalize_shipments(&params.shipments);
    if !assert_tcode(session, "VT22", Some(0))? {
        return fail("could not start transaction VT22");
    }

    // variant first: it may carry defaults that the steps below overwrite
    if let Some(v) = params.variant.as_deref().filter(|v| !v.trim().is_empty()) {
        if !variant_select(session, &params.t_code, v)? {
            return fail(&format!("variant '{v}' could not be selected"));
        }
    }

    if let Some((low, high)) = date_fields(params) {
        if !crate::zmdetpc::set_ctext(session, DATE_LOW, &low)?
            || !crate::zmdetpc::set_ctext(session, DATE_HIGH, &high)?
        {
            return fail("date fields ctxtG_UDATE-LOW/HIGH not found");
        }
    }

    if !paste_shipments(session, &shipments)? {
        return fail("could not paste the shipments");
    }
    if !crate::zmdetpc::select_radio(session, VERSION_RADIO)? {
        return fail("radio button radVERSION1 not found");
    }
    if !crate::zmdetpc::press(session, EXECUTE_BUTTON)? {
        return fail("execute button btn[8] not found");
    }

    // "no changes" wording first (also when SAP stays on the selection screen), then the
    // generic classifier
    let status = exist_ctrl(session, 0, "/sbar", true)?.ctext;
    let popup = exist_ctrl(session, 1, "/usr/txtMESSTXT1", true)?.ctext;
    if let Some(o) = classify_vt22_texts(&status, &popup) {
        println!("VT22 outcome after execute: {o:?}");
        return Ok(o);
    }
    let opts = ClassifyOptions {
        ignore_display_error: params.ignore_display_error,
    };
    if let Some(o) = classify_after_execute(session, "VT22", SELECTION_MARKER, opts)? {
        println!("VT22 outcome after execute: {o:?}");
        return Ok(o);
    }

    if let Some(name) = layout_name(params) {
        match crate::utils::select_layout_utils::check_select_layout(
            session,
            &params.t_code,
            &name,
            None,
        ) {
            Ok(p) => {
                if let Err(e) = layout_result(p.run_check, &p.err, &name) {
                    let _ = crate::utils::sap_wnd_utils::close_popups(session, None, None);
                    return fail(&format!("layout '{name}' could not be selected: {e}"));
                }
            }
            Err(e) => {
                let _ = crate::utils::sap_wnd_utils::close_popups(session, None, None);
                return fail(&format!("layout '{name}' could not be selected: {e}"));
            }
        }
        println!("VT22: layout '{name}' selected");
    }

    export_to_target(session, "VT22", EXPORT_MENUS, target)
}

/// Boolean wrapper like the other tcodes; see [`run_export_outcome`].
pub fn run_export(session: &GuiSession, params: &Vt22Params) -> Result<bool> {
    Ok(run_export_outcome(session, params)?.into_bool())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    fn target(t: u8) -> ExportTarget {
        ExportTarget {
            export_type: t,
            dir: "C:\\out".into(),
            file_name: "x_VT22.txt".into(),
        }
    }

    fn ok_params() -> Vt22Params {
        Vt22Params {
            shipments: s(&["1234567890"]),
            export_target: Some(target(1)),
            ..Vt22Params::default()
        }
    }

    #[test]
    fn defaults() {
        let p = Vt22Params::default();
        assert_eq!(p.t_code, "VT22");
        assert!(p.shipments.is_empty() && p.date_from.is_none() && p.layout.is_none());
    }

    #[test]
    fn shipments_are_cleaned_padded_and_distinct() {
        assert_eq!(
            normalize_shipments(&s(&[
                " 1234567890 ",
                "1234567890",
                "",
                "  ",
                "12345,",
                "ab"
            ])),
            vec!["1234567890", "0000012345"]
        );
        assert!(normalize_shipments(&s(&["", "x"])).is_empty());
    }

    #[test]
    fn empty_shipments_is_an_error_before_sap() {
        let mut p = ok_params();
        p.shipments = s(&["", " "]);
        assert!(validate(&p).unwrap_err().contains("no shipments"));
        p.shipments.clear();
        assert!(validate(&p).is_err());
    }

    #[test]
    fn validate_target_layout_and_dates() {
        assert!(validate(&ok_params()).is_ok());
        let mut p = ok_params();
        p.export_target = None;
        assert!(validate(&p).unwrap_err().contains("export target"));
        p.export_target = Some(target(0));
        assert!(validate(&p).unwrap_err().contains("text with tabs"));
        let mut p = ok_params();
        p.layout = Some("x".into());
        assert!(validate(&p).unwrap_err().contains("too short"));
        p.layout = Some("  ".into());
        assert!(validate(&p).is_ok());
        p.layout = Some("date_change".into());
        assert!(validate(&p).is_ok());
        p.date_from = NaiveDate::from_ymd_opt(2026, 11, 1);
        assert!(validate(&p).unwrap_err().contains("together"));
    }

    #[test]
    fn layout_name_is_trimmed_or_none() {
        let mut p = ok_params();
        assert_eq!(layout_name(&p), None);
        p.layout = Some("   ".into());
        assert_eq!(layout_name(&p), None);
        p.layout = Some(" date_change ".into());
        assert_eq!(layout_name(&p).as_deref(), Some("date_change"));
    }

    #[test]
    fn dates_only_when_asked() {
        let mut p = ok_params();
        assert_eq!(date_fields(&p), None);
        p.date_from = NaiveDate::from_ymd_opt(2026, 11, 30);
        p.date_to = NaiveDate::from_ymd_opt(2026, 12, 2);
        assert_eq!(
            date_fields(&p),
            Some(("11/30/2026".into(), "12/02/2026".into()))
        );
        p.date_format = Some("yyyy-mm-dd".into());
        p.date_to = NaiveDate::from_ymd_opt(2026, 11, 1);
        assert_eq!(
            date_fields(&p),
            Some(("2026-11-30".into(), "2026-11-30".into()))
        );
    }

    #[test]
    fn no_changes_classification() {
        assert!(matches!(
            classify_vt22_texts("No changes found", ""),
            Some(ExportOutcome::NoData(m)) if m == "No changes found"
        ));
        assert!(matches!(
            classify_vt22_texts("", " No data exists "),
            Some(ExportOutcome::NoData(m)) if m == "No data exists"
        ));
        assert_eq!(classify_vt22_texts("", ""), None);
        assert_eq!(classify_vt22_texts("List displayed", ""), None);
        // errors are left to the generic classifier
        assert_eq!(classify_vt22_texts("E: something failed", ""), None);
    }

    #[test]
    fn layout_result_is_strict() {
        assert_eq!(layout_result(true, "", "L"), Ok(()));
        assert_eq!(layout_result(true, "  ", "L"), Ok(()));
        assert!(layout_result(true, "Layout (L) not found", "L")
            .unwrap_err()
            .contains("not found"));
        assert!(layout_result(false, "", "L")
            .unwrap_err()
            .contains("not selected"));
    }

    #[test]
    fn file_name_follows_the_sibling_pattern() {
        let now = NaiveDate::from_ymd_opt(2026, 12, 3)
            .unwrap()
            .and_hms_opt(9, 8, 7)
            .unwrap();
        assert_eq!(
            crate::utils::sap_export_utils::export_file_name("VT22", EXPORT_TYPE, now),
            "20261203090807_VT22.txt"
        );
    }
}
