//! ZMDESNR "User Activity" tab (tab 7), generic headless step (nc_tsp plan, step 2).
//!
//! Port of the `zmdesnr` branch of `run_tcode_w_variant` for `nc_*`, `inb*`, `out_*`, `redtag`,
//! `knock-offs` (`sequence_.bas` ~3427-3462). Config-agnostic: everything arrives through
//! [`ZmdesnrActivityParams`]; no `SapConfig`, no CLI overrides, no clock. The export target is
//! built by the caller. The layout is NOT chosen by name: this tab does not support saving
//! layouts (owner decision D-2), so `layout_columns` are applied on the fly through
//! `layout_create::apply_columns` (the column picker, confirmed, never saved).
//!
//! NOT run against SAP by the author. Every id below comes from the VBA only.
//!
//! Live verification checklist (all UNVERIFIED live):
//! * the tab `tabpUCOMM7` of `tabsTABSTRIP_TABB1` and the sub-screen prefix
//!   `ssub%_SUBSCREEN_TABB1:ZMDE_SERIALNUMBER_HISTORY:9007/` ([`SUBSCREEN`]),
//! * radio `radP_PENSKE` (report), `radP_USER` (information), checkbox `chkP_ALV`,
//! * date fields `ctxtS_ERDAT1-LOW/HIGH` (report) and `ctxtS_DATE-LOW/HIGH` (information) and
//!   that SAP accepts the configured date format there,
//! * that the selection screen stays (tab strip present) when nothing is found, and the status
//!   text (read by the shared classifier),
//! * what one Back (VKey 3, `pre_export_back`) leaves on screen in the report radial and that the
//!   column picker (`btn[32]` / menu fallback of the ZMDESNR profile) opens from there,
//! * that the on-the-fly column pick is applied to the displayed list at export time,
//! * the local file export menu `menu[0]/menu[3]/menu[2]` and the export file name.
#![allow(dead_code)]

use chrono::NaiveDate;
use sap_scripting::*;
use windows::core::Result;

use crate::utils::export_outcome::{classify_after_execute, ClassifyOptions, ExportOutcome};
use crate::utils::sap_export_utils::{export_to_target, ExportTarget};
use crate::utils::sap_tcode_utils::{assert_tcode, variant_select};

/// Tab strip of the ZMDESNR selection screen.
pub const TAB_STRIP: &str = "wnd[0]/usr/tabsTABSTRIP_TABB1";
/// Tab number of "User Activity" (the macro default, `arg "tab"`).
pub const ACTIVITY_TAB: u8 = 7;
/// Sub-screen of tab 7 (relative to `wnd[0]/usr/tabsTABSTRIP_TABB1/tabpUCOMM7/`).
pub const SUBSCREEN: &str = "ssub%_SUBSCREEN_TABB1:ZMDE_SERIALNUMBER_HISTORY:9007";
pub const EXECUTE_BUTTON: &str = "wnd[0]/tbar[1]/btn[8]";
/// Local file entry of the export menu (sibling of the Excel export `menu[3]/menu[1]`).
pub const LOCAL_FILE_MENUS: &[&str] = &["wnd[0]/mbar/menu[0]/menu[3]/menu[2]"];
const BACK_VKEY: i16 = 3;

/// Which radio button of tab 7 is used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActivityRadial {
    /// "User Activity Report" (`radP_PENSKE`, ALV list, dates `S_ERDAT1`): nc_*, redtag, ...
    Report,
    /// "User Activity Information" (`radP_USER`, dates `S_DATE`): inb_*, out_*.
    Information,
}

/// Parameters of the tab-7 step.
#[derive(Debug, Clone)]
pub struct ZmdesnrActivityParams {
    pub radial: ActivityRadial,
    pub date_from: NaiveDate,
    /// Equal to `date_from` for a single date; an earlier value is raised to `date_from`.
    pub date_to: NaiveDate,
    /// Config-style date format typed into SAP (`mm/dd/yyyy`, ...); `None` = `mm/dd/yyyy`.
    pub date_format: Option<String>,
    pub variant: Option<String>,
    /// Columns applied to the displayed list WITHOUT saving a layout; empty = leave as is.
    pub layout_columns: Vec<String>,
    /// One Back (VKey 3) after execute, before the column step (the macro does this for nc_*).
    pub pre_export_back: bool,
    /// Required: this step only runs headless.
    pub export_target: Option<ExportTarget>,
    pub ignore_display_error: bool,
}

impl ZmdesnrActivityParams {
    pub fn new(radial: ActivityRadial, date_from: NaiveDate, date_to: NaiveDate) -> Self {
        Self {
            radial,
            date_from,
            date_to,
            date_format: None,
            variant: None,
            layout_columns: Vec::new(),
            pre_export_back: false,
            export_target: None,
            ignore_display_error: false,
        }
    }
}

/// One edit of the selection screen (pure description, executed by [`apply_field_step`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FieldStep {
    SelectRadio(String),
    SetChecked(String, bool),
    SetText(String, String),
}

/// Full id of a control on the tab-7 sub-screen.
pub fn field_id(name: &str) -> String {
    format!("{TAB_STRIP}/tabpUCOMM{ACTIVITY_TAB}/{SUBSCREEN}/{name}")
}

/// Id of the tab button.
pub fn tab_id() -> String {
    format!("{TAB_STRIP}/tabpUCOMM{ACTIVITY_TAB}")
}

/// The two date strings typed into SAP (pure). A reversed range is raised to `date_from`.
pub fn date_fields(params: &ZmdesnrActivityParams) -> (String, String) {
    let fmt = params.date_format.as_deref().unwrap_or("mm/dd/yyyy");
    let to = params.date_to.max(params.date_from);
    (
        crate::utils::config_ops::format_date_with(fmt, params.date_from),
        crate::utils::config_ops::format_date_with(fmt, to),
    )
}

/// The ordered edits of tab 7 for `params` (pure, mirrors the VBA `Select Case radial`).
pub fn selection_steps(params: &ZmdesnrActivityParams) -> Vec<FieldStep> {
    let (low, high) = date_fields(params);
    match params.radial {
        ActivityRadial::Report => vec![
            FieldStep::SelectRadio(field_id("radP_PENSKE")),
            FieldStep::SetChecked(field_id("chkP_ALV"), true),
            FieldStep::SetText(field_id("ctxtS_ERDAT1-LOW"), low),
            FieldStep::SetText(field_id("ctxtS_ERDAT1-HIGH"), high),
        ],
        ActivityRadial::Information => vec![
            FieldStep::SelectRadio(field_id("radP_USER")),
            FieldStep::SetText(field_id("ctxtS_DATE-LOW"), low),
            FieldStep::SetText(field_id("ctxtS_DATE-HIGH"), high),
        ],
    }
}

/// Parameter check before touching SAP (pure). `Err` carries the message.
pub fn validate(params: &ZmdesnrActivityParams) -> std::result::Result<(), String> {
    if params.export_target.is_none() {
        return Err("no export target (this step only runs headless)".to_string());
    }
    Ok(())
}

fn fail(msg: &str) -> Result<ExportOutcome> {
    Ok(ExportOutcome::Error(format!("ZMDESNR activity: {msg}")))
}

/// Execute one [`FieldStep`]; `Ok(false)` when the control is missing.
fn apply_field_step(session: &GuiSession, step: &FieldStep) -> Result<bool> {
    match step {
        FieldStep::SelectRadio(id) => crate::zmdetpc::select_radio(session, id),
        FieldStep::SetText(id, text) => crate::zmdetpc::set_ctext(session, id, text),
        FieldStep::SetChecked(id, on) => {
            match session
                .find_by_id(id.clone())
                .ok()
                .and_then(|c| c.downcast::<GuiCheckBox>())
            {
                Some(c) => {
                    c.set_selected(*on)?;
                    Ok(true)
                }
                None => Ok(false),
            }
        }
    }
}

fn step_id(step: &FieldStep) -> &str {
    match step {
        FieldStep::SelectRadio(id) | FieldStep::SetChecked(id, _) | FieldStep::SetText(id, _) => id,
    }
}

/// Run the User Activity report/information and export it to `params.export_target`.
pub fn run_activity_export_outcome(
    session: &GuiSession,
    params: &ZmdesnrActivityParams,
) -> Result<ExportOutcome> {
    println!("Running ZMDESNR user activity export...");
    if let Err(m) = validate(params) {
        return fail(&m);
    }
    let target = params.export_target.as_ref().expect("validated");
    if !assert_tcode(session, "ZMDESNR", Some(0))? {
        return fail("could not start transaction ZMDESNR");
    }

    // variant first: it may carry defaults that the steps below overwrite
    if let Some(v) = params.variant.as_deref().filter(|v| !v.trim().is_empty()) {
        if !variant_select(session, "ZMDESNR", v)? {
            return fail(&format!("variant '{v}' could not be selected"));
        }
    }

    match session
        .find_by_id(tab_id())
        .ok()
        .and_then(|t| t.downcast::<GuiTab>())
    {
        Some(t) => t.select()?,
        None => return fail("tab tabpUCOMM7 not found"),
    }

    for step in selection_steps(params) {
        if !apply_field_step(session, &step)? {
            return fail(&format!("control not found: {}", step_id(&step)));
        }
    }

    if !crate::zmdetpc::press(session, EXECUTE_BUTTON)? {
        return fail("execute button not found");
    }

    if let Some(outcome) = classify_after_execute(
        session,
        "ZMDESNR",
        "/usr/tabsTABSTRIP_TABB1",
        ClassifyOptions {
            ignore_display_error: params.ignore_display_error,
        },
    )? {
        println!("ZMDESNR activity outcome after execute: {outcome:?}");
        return Ok(outcome);
    }

    if params.pre_export_back {
        if let Some(w) = session
            .find_by_id("wnd[0]".to_string())
            .ok()
            .and_then(|w| w.downcast::<GuiMainWindow>())
        {
            w.send_v_key(BACK_VKEY)?;
        }
    }

    // Columns on the fly, never saved (D-2). A missing column is an error: never export with an
    // unexpected column set.
    if !params.layout_columns.is_empty() {
        if let Err(e) =
            crate::utils::layout_create::apply_columns(session, "ZMDESNR", &params.layout_columns)
        {
            return fail(&format!("columns could not be applied: {e}"));
        }
    }

    export_to_target(session, "ZMDESNR", LOCAL_FILE_MENUS, target)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    fn p(radial: ActivityRadial) -> ZmdesnrActivityParams {
        ZmdesnrActivityParams::new(radial, d(2026, 11, 30), d(2026, 12, 2))
    }

    #[test]
    fn ids_are_built_from_one_place() {
        assert_eq!(
            field_id("radP_PENSKE"),
            "wnd[0]/usr/tabsTABSTRIP_TABB1/tabpUCOMM7/ssub%_SUBSCREEN_TABB1:ZMDE_SERIALNUMBER_HISTORY:9007/radP_PENSKE"
        );
        assert_eq!(tab_id(), "wnd[0]/usr/tabsTABSTRIP_TABB1/tabpUCOMM7");
    }

    #[test]
    fn report_steps_follow_the_macro() {
        let s = selection_steps(&p(ActivityRadial::Report));
        assert_eq!(
            s,
            vec![
                FieldStep::SelectRadio(field_id("radP_PENSKE")),
                FieldStep::SetChecked(field_id("chkP_ALV"), true),
                FieldStep::SetText(field_id("ctxtS_ERDAT1-LOW"), "11/30/2026".into()),
                FieldStep::SetText(field_id("ctxtS_ERDAT1-HIGH"), "12/02/2026".into()),
            ]
        );
    }

    #[test]
    fn information_steps_use_user_radio_and_s_date() {
        let s = selection_steps(&p(ActivityRadial::Information));
        assert_eq!(s.len(), 3);
        assert_eq!(s[0], FieldStep::SelectRadio(field_id("radP_USER")));
        assert_eq!(
            s[1],
            FieldStep::SetText(field_id("ctxtS_DATE-LOW"), "11/30/2026".into())
        );
        assert_eq!(
            s[2],
            FieldStep::SetText(field_id("ctxtS_DATE-HIGH"), "12/02/2026".into())
        );
    }

    #[test]
    fn date_format_and_reversed_range() {
        let mut a = p(ActivityRadial::Report);
        a.date_format = Some("yyyy-mm-dd".into());
        assert_eq!(date_fields(&a), ("2026-11-30".into(), "2026-12-02".into()));
        a.date_to = d(2026, 11, 1);
        assert_eq!(date_fields(&a), ("2026-11-30".into(), "2026-11-30".into()));
    }

    #[test]
    fn validate_requires_a_target() {
        let mut a = p(ActivityRadial::Report);
        assert!(validate(&a).unwrap_err().contains("export target"));
        a.export_target = Some(ExportTarget {
            export_type: 1,
            dir: "C:\\out".into(),
            file_name: "x.txt".into(),
        });
        assert!(validate(&a).is_ok());
    }
}
