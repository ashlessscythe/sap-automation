//! ZMDESNR "User Activity" tab (tab 7), generic headless step (nc_tsp plan, step 2).
//!
//! Port of the `zmdesnr` branch of `run_tcode_w_variant` for `nc_*`, `inb*`, `out_*`, `redtag`,
//! `knock-offs` (`sequence_.bas` ~3427-3462). Config-agnostic: everything arrives through
//! [`ZmdesnrActivityParams`]; no `SapConfig`, no CLI overrides, no clock. The export target is
//! built by the caller. The layout is a [`LayoutChoice`]: by default (nc_tsp, owner decision D-2)
//! the columns are applied on the fly through `layout_create::apply_columns` (the column picker,
//! confirmed, never saved); `LayoutChoice::Saved(name)` (inb_tsp `layout = "name"`) selects a
//! layout that already exists in SAP by name, like the macro (`{"layout":"u_activity"}`).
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
//! * Information radial (inb_tsp, macro row 83; ids checked against `sequence_.bas` 3443-3449):
//!   `radP_USER` + `ctxtS_DATE-LOW/HIGH` take a whole range in ONE run; `pre_export_back` is
//!   false (NO Back), so the column picker must open directly from the Information list screen
//!   (the 14-title `u_activity` layout incl. one blank title for the customer column and `Storage Bin`
//!   twice: SAP's picker holds two columns with that title, check that BOTH rows exist with the same
//!   `SELTEXT` and which export header each gets: `StorageBin` is used, `Bin` is dropped), and the
//!   export must contain the columns `LM Serial` ... `Time Stamp` (export header names; the layout picker uses the long titles `LM Serial Number` ... `Time Stamp`),
//! * `LayoutChoice::Saved` (inb_tsp `layout = "..."`): after execute, `btn[33]` opens the layout
//!   chooser on the Information list and `check_select_layout` (the same path as the other
//!   ZMDESNR flows: `zmdesnr::apply_layout`, chooser menu `menu[4]/menu[0]/menu[1]`) picks the
//!   name; check that the chooser really opens on this tab-7 list, that a name SAP does not know
//!   is an error here (never an export with the wrong columns) and that
//!   `--create-missing-layout` + `[layouts.ZMDESNR.<name>]` creates it,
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

/// How the column set of the displayed list is chosen before the export.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LayoutChoice {
    /// Column titles applied to the displayed list WITHOUT saving a layout (a `""` entry is the
    /// column with a blank title); an empty list leaves the list as it is.
    OnTheFly(Vec<String>),
    /// A layout that already exists in SAP, selected by name (never built or saved here, except
    /// by the project's opt-in `--create-missing-layout`).
    Saved(String),
}

impl Default for LayoutChoice {
    fn default() -> Self {
        LayoutChoice::OnTheFly(Vec::new())
    }
}

impl LayoutChoice {
    /// Short text for logs and summaries.
    pub fn describe(&self) -> String {
        match self {
            LayoutChoice::OnTheFly(c) if c.is_empty() => "list as it is".to_string(),
            LayoutChoice::OnTheFly(c) => format!("on the fly, {} columns, not saved", c.len()),
            LayoutChoice::Saved(n) => format!("saved layout '{}'", n.trim()),
        }
    }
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
    /// Columns on the fly (never saved) or a saved layout by name; default = leave as is.
    pub layout: LayoutChoice,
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
            layout: LayoutChoice::default(),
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
    if let LayoutChoice::Saved(n) = &params.layout {
        if n.trim().is_empty() {
            return Err("saved layout name is blank".to_string());
        }
    }
    Ok(())
}

/// What happens between execute and export (pure, decided from the params only).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PostExecutePlan {
    /// One Back (VKey 3) first (`pre_export_back`; inb_tsp / macro row 83 sets it to false).
    pub back: bool,
    /// Apply the on-the-fly columns (never saved). A blank title `""` is a real column.
    pub apply_columns: bool,
    /// Select this saved layout by name (mutually exclusive with `apply_columns`).
    pub select_saved: Option<String>,
}

pub fn post_execute_plan(params: &ZmdesnrActivityParams) -> PostExecutePlan {
    let (apply_columns, select_saved) = match &params.layout {
        LayoutChoice::OnTheFly(c) => (!c.is_empty(), None),
        LayoutChoice::Saved(n) => (false, Some(n.trim().to_string()).filter(|n| !n.is_empty())),
    };
    PostExecutePlan {
        back: params.pre_export_back,
        apply_columns,
        select_saved,
    }
}

/// Select the saved layout `name` on the displayed list: layout button, then the chooser of the
/// other ZMDESNR flows. Strict (unlike `zmdesnr::apply_layout`): a name SAP does not know
/// (`Params.err`) is an error, never an export with another column set.
fn select_saved_layout(session: &GuiSession, name: &str) -> std::result::Result<(), String> {
    if let Ok(btn) = session.find_by_id("wnd[0]/tbar[1]/btn[33]".to_string()) {
        if let Some(button) = btn.downcast::<GuiButton>() {
            button.press().map_err(|e| e.to_string())?;
        }
    }
    match crate::utils::select_layout_utils::check_select_layout(session, "ZMDESNR", name, None) {
        Ok(p) if p.err.trim().is_empty() => Ok(()),
        Ok(p) => Err(p.err),
        Err(e) => {
            let _ = crate::utils::sap_wnd_utils::close_popups(session, None, None);
            Err(e.to_string())
        }
    }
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

    if post_execute_plan(params).back {
        if let Some(w) = session
            .find_by_id("wnd[0]".to_string())
            .ok()
            .and_then(|w| w.downcast::<GuiMainWindow>())
        {
            w.send_v_key(BACK_VKEY)?;
        }
    }

    // Columns on the fly, never saved (D-2), or a saved layout by name. A missing column or
    // layout is an error: never export with an unexpected column set.
    let plan = post_execute_plan(params);
    if plan.apply_columns {
        if let LayoutChoice::OnTheFly(cols) = &params.layout {
            if let Err(e) = crate::utils::layout_create::apply_columns(session, "ZMDESNR", cols) {
                return fail(&format!("columns could not be applied: {e}"));
            }
        }
    }
    if let Some(name) = &plan.select_saved {
        if let Err(e) = select_saved_layout(session, name) {
            return fail(&format!("layout '{name}' could not be selected: {e}"));
        }
        println!("ZMDESNR activity: saved layout '{name}' selected");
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
    fn information_single_day_uses_the_same_date_twice() {
        let a =
            ZmdesnrActivityParams::new(ActivityRadial::Information, d(2026, 12, 1), d(2026, 12, 1));
        let s = selection_steps(&a);
        assert_eq!(
            s[1],
            FieldStep::SetText(field_id("ctxtS_DATE-LOW"), "12/01/2026".into())
        );
        assert_eq!(
            s[2],
            FieldStep::SetText(field_id("ctxtS_DATE-HIGH"), "12/01/2026".into())
        );
    }

    #[test]
    fn back_only_when_asked_and_blank_title_layout_is_applied() {
        let mut a = p(ActivityRadial::Information);
        // default: no Back, no columns
        assert_eq!(
            post_execute_plan(&a),
            PostExecutePlan {
                back: false,
                apply_columns: false,
                select_saved: None
            }
        );
        let cols: Vec<String> = vec!["LM Serial".into(), "".into(), "Time Stamp".into()];
        a.layout = LayoutChoice::OnTheFly(cols.clone());
        assert!(post_execute_plan(&a).apply_columns);
        assert!(post_execute_plan(&a).select_saved.is_none());
        assert!(!post_execute_plan(&a).back);
        // the blank title survives normalisation (it is a real, blank-titled column)
        let n = crate::utils::layout_store::normalize_columns(&cols);
        assert_eq!(n, vec!["LM Serial", "", "Time Stamp"]);
        a.pre_export_back = true;
        assert!(post_execute_plan(&a).back);
    }

    #[test]
    fn saved_layout_is_selected_by_name_and_builds_no_columns() {
        let mut a = p(ActivityRadial::Information);
        a.layout = LayoutChoice::Saved("  MY_LAYOUT ".into());
        assert_eq!(
            post_execute_plan(&a),
            PostExecutePlan {
                back: false,
                apply_columns: false,
                select_saved: Some("MY_LAYOUT".into())
            }
        );
        // a blank name selects nothing in the plan and is rejected by validate
        a.layout = LayoutChoice::Saved("   ".into());
        assert_eq!(post_execute_plan(&a).select_saved, None);
        a.export_target = Some(ExportTarget {
            export_type: 1,
            dir: "C:\\out".into(),
            file_name: "x.txt".into(),
        });
        assert!(validate(&a).unwrap_err().contains("blank"));
        a.layout = LayoutChoice::Saved("X".into());
        assert!(validate(&a).is_ok());
    }

    #[test]
    fn layout_choice_defaults_to_on_the_fly_and_describes_itself() {
        assert_eq!(LayoutChoice::default(), LayoutChoice::OnTheFly(vec![]));
        assert_eq!(
            p(ActivityRadial::Report).layout,
            LayoutChoice::OnTheFly(vec![])
        );
        assert_eq!(LayoutChoice::default().describe(), "list as it is");
        assert_eq!(
            LayoutChoice::OnTheFly(vec!["A".into(), "".into()]).describe(),
            "on the fly, 2 columns, not saved"
        );
        assert_eq!(
            LayoutChoice::Saved(" L1 ".into()).describe(),
            "saved layout 'L1'"
        );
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
