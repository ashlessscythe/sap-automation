//! LX04 ("Warehouse Capacity Used: Overview"): reads the overview list off the screen (the
//! transaction has no export). Used by the `util` scorecard report.
//!
//! Screen layout, from the owner's recording and screenshot (variant `EPDC_RACKS_48`): the list
//! labels are `wnd[0]/usr/lbl[<col>,<row>]`, one storage type per row starting at row 8, with the
//! storage type in column 1 and its name in column 5. The six labels of a row (type, name,
//! occupied, empty, usage %, load %) do NOT sit in fixed columns: the numbers are right-aligned
//! in their boxes, so their labels start one column further left for every extra digit (live run
//! of 2026-12-15: with a 4-digit `Empty` the `Usage` and `Load` labels were not at columns 45 /
//! 56). So a row is read as its first six labels in column order. Run live 2026-12-15 (works). Not seen live: rows below the
//! first (variants with several storage types).
//!
//! Control ids that come only from that recording: the labels above, `wnd[0]/tbar[1]/btn[8]`
//! (execute).
#![allow(dead_code)]

use crate::utils::export_outcome::{classify_after_execute, ClassifyOptions, ExportOutcome};
use crate::utils::sap_ctrl_utils::exist_ctrl;
use crate::utils::sap_tcode_utils::{assert_tcode, variant_select};
use sap_scripting::*;
use windows::core::Result;

/// First list row with data.
pub const FIRST_ROW: i32 = 8;
/// Last row looked at (a safety limit).
pub const LAST_ROW: i32 = 80;
/// Column of the storage type label (every list row has one).
pub const TYPE_COLUMN: i32 = 1;
/// Last column looked at on a row (the labels end well before it).
pub const LAST_COLUMN: i32 = 110;
/// Labels per row: storage type, name, occupied, empty, usage %, load %.
pub const LABELS_PER_ROW: usize = 6;

/// One list row as shown on screen (label texts, trimmed).
pub type Lx04Row = [String; 6];

/// What the screen showed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Lx04Reading {
    Rows(Vec<Lx04Row>),
    /// No list (the status bar text or why).
    NoData(String),
    Error(String),
}

/// Parameters of one LX04 run.
#[derive(Debug, Clone, Default)]
pub struct Lx04Params {
    pub variant: Option<String>,
    pub ignore_display_error: bool,
}

fn label(session: &GuiSession, col: i32, row: i32) -> Result<Option<String>> {
    let c = exist_ctrl(session, 0, &format!("/usr/lbl[{col},{row}]"), true)?;
    Ok(c.cband.then(|| c.ctext.trim().to_string()))
}

/// Run LX04 with the variant and read the overview rows.
pub fn read_overview(session: &GuiSession, params: &Lx04Params) -> Result<Lx04Reading> {
    println!("Running LX04...");
    if !assert_tcode(session, "LX04", Some(0))? {
        return Ok(Lx04Reading::Error(
            "LX04: could not open the transaction".to_string(),
        ));
    }
    if let Some(v) = params.variant.as_deref().filter(|v| !v.trim().is_empty()) {
        if !variant_select(session, "LX04", v)? {
            return Ok(Lx04Reading::Error(format!(
                "LX04: variant '{v}' could not be selected"
            )));
        }
    }
    if let Ok(btn) = session.find_by_id("wnd[0]/tbar[1]/btn[8]".to_string()) {
        if let Some(b) = btn.downcast::<GuiButton>() {
            b.press()?;
        }
    } else {
        return Ok(Lx04Reading::Error(
            "LX04: execute button not found".to_string(),
        ));
    }
    let opts = ClassifyOptions {
        ignore_display_error: params.ignore_display_error,
    };
    // the selection-screen marker (only used to notice "still on the selection screen")
    if let Some(o) = classify_after_execute(session, "LX04", "/usr/ctxtP_LGNUM", opts)? {
        return Ok(match o {
            ExportOutcome::NoData(m) => Lx04Reading::NoData(m),
            ExportOutcome::Error(m) => Lx04Reading::Error(m),
            other => Lx04Reading::Error(format!("LX04: unexpected outcome {other:?}")),
        });
    }
    let mut rows: Vec<Lx04Row> = Vec::new();
    for row in FIRST_ROW..=LAST_ROW {
        // a row exists when its storage type label does
        let Some(first) = label(session, TYPE_COLUMN, row)? else {
            continue;
        };
        if first.is_empty() {
            continue;
        }
        let mut cells: Lx04Row = Default::default();
        cells[0] = first;
        let mut n = 1;
        for col in (TYPE_COLUMN + 1)..=LAST_COLUMN {
            if n == LABELS_PER_ROW {
                break;
            }
            if let Some(text) = label(session, col, row)? {
                if !text.is_empty() {
                    cells[n] = text;
                    n += 1;
                }
            }
        }
        rows.push(cells);
    }
    if rows.is_empty() {
        return Ok(Lx04Reading::NoData(
            "LX04: no list rows found on screen".to_string(),
        ));
    }
    Ok(Lx04Reading::Rows(rows))
}
