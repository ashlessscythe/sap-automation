//! xlsx output for the ABC reports: one worksheet per table (bold, frozen header row, columns
//! autofitted). Cells holding a date (`yyyy-mm-dd` or `mm/dd/yyyy`, optionally with a time) are
//! written as real Excel dates, shown as ISO.
//! TSV stays the canonical output; the workbook is an additive convenience (plan decision 6).
#![allow(dead_code)]

use super::registry::{self, ReportDef};
use super::run::RunDate;
use super::table::Table;
use crate::utils::cli_overrides::{self, OutputFormat};
use anyhow::{anyhow, Context, Result};
use chrono::{Datelike, NaiveDate, NaiveTime, Timelike};
use rust_xlsxwriter::{ExcelDateTime, Format, Workbook};
use std::path::{Path, PathBuf};

/// Excel sheet-name limit.
const MAX_SHEET_NAME: usize = 31;

/// Widest an autofitted column may get, in pixels (about 80 characters): one very long text cell
/// (e.g. a description) must not push the other columns off the screen.
const AUTOFIT_MAX_PIXELS: u32 = 600;

/// Excel-safe sheet name: forbidden `[]:*?/\` removed, leading/trailing `'` trimmed, at most
/// 31 characters, never empty.
pub fn sanitize_sheet_name(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .filter(|c| !matches!(c, '[' | ']' | ':' | '*' | '?' | '/' | '\\') && !c.is_control())
        .collect();
    let trimmed = cleaned.trim().trim_matches('\'').trim();
    let cut: String = trimmed.chars().take(MAX_SHEET_NAME).collect();
    let cut = cut.trim_end().to_string();
    if cut.is_empty() {
        "Sheet".to_string()
    } else {
        cut
    }
}

/// Sanitise all names and make them unique (case-insensitive) after truncation by replacing
/// the tail with `_2`, `_3`, ...
pub fn unique_sheet_names(names: &[&str]) -> Vec<String> {
    let mut out: Vec<String> = Vec::with_capacity(names.len());
    for raw in names {
        let base = sanitize_sheet_name(raw);
        let mut cand = base.clone();
        let mut n = 2;
        while out.iter().any(|o| o.eq_ignore_ascii_case(&cand)) {
            let suffix = format!("_{n}");
            let keep = MAX_SHEET_NAME - suffix.chars().count();
            cand = format!("{}{suffix}", base.chars().take(keep).collect::<String>());
            n += 1;
        }
        out.push(cand);
    }
    out
}

/// Is `s` a plain number that survives a text -> number -> text round trip? No leading zeros
/// (except `0` and `0.x`), no `+`, no trailing fraction zeros, no exponent, at most 15
/// significant digits. Identifiers such as `00123` therefore stay text.
pub fn is_plain_number(s: &str) -> bool {
    let body = s.strip_prefix('-').unwrap_or(s);
    let (int, frac) = match body.split_once('.') {
        Some((i, f)) => (i, Some(f)),
        None => (body, None),
    };
    if int.is_empty() || !int.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    if int.len() > 1 && int.starts_with('0') {
        return false;
    }
    if let Some(f) = frac {
        if f.is_empty() || !f.bytes().all(|b| b.is_ascii_digit()) || f.ends_with('0') {
            return false;
        }
    }
    let digits = int.len() + frac.map_or(0, str::len);
    if digits > 15 {
        return false;
    }
    // "-0" would come back as "0".
    s != "-0"
}

/// A column is numeric when it has at least one non-empty cell and every non-empty cell is a
/// plain number.
fn numeric_columns(t: &Table) -> Vec<bool> {
    (0..t.headers.len())
        .map(|c| {
            let mut any = false;
            for r in &t.rows {
                let v = r[c].as_str();
                if v.is_empty() {
                    continue;
                }
                if !is_plain_number(v) {
                    return false;
                }
                any = true;
            }
            any
        })
        .collect()
}

/// Width of a column holding date + time, which autofit sizes for a date only.
const DATETIME_COLUMN_PIXELS: u32 = 130;

/// `s` as an Excel date when the WHOLE cell is `yyyy-mm-dd` or `mm/dd/yyyy`, optionally followed
/// by ` hh:mm:ss`. The flag says whether it has a time. Anything else (also `00/00/0000`, years
/// Excel can't hold, text that merely contains a date) is `None` and stays text.
fn parse_date_cell(s: &str) -> Option<(ExcelDateTime, bool)> {
    let (day, time) = match s.split_once(' ') {
        Some((d, t)) => (d, Some(t)),
        None => (s, None),
    };
    let b = day.as_bytes();
    // chrono alone would also take one-digit months and short years
    let digits = |skip: [usize; 2]| {
        b.iter()
            .enumerate()
            .all(|(i, c)| skip.contains(&i) || c.is_ascii_digit())
    };
    let format = match b.len() {
        10 if b[4] == b'-' && b[7] == b'-' && digits([4, 7]) => "%Y-%m-%d",
        10 if b[2] == b'/' && b[5] == b'/' && digits([2, 5]) => "%m/%d/%Y",
        _ => return None,
    };
    let date = NaiveDate::parse_from_str(day, format).ok()?;
    let year = u16::try_from(date.year()).ok().filter(|y| *y >= 1900)?;
    let excel = ExcelDateTime::from_ymd(year, date.month() as u8, date.day() as u8).ok()?;
    match time {
        None => Some((excel, false)),
        Some(t) if t.len() == 8 => {
            let t = NaiveTime::parse_from_str(t, "%H:%M:%S").ok()?;
            let excel = excel
                .and_hms(t.hour() as u16, t.minute() as u8, t.second())
                .ok()?;
            Some((excel, true))
        }
        Some(_) => None,
    }
}

fn build(sheets: &[(&str, &Table)]) -> Result<Workbook> {
    let mut wb = Workbook::new();
    let bold = Format::new().set_bold();
    let date_format = Format::new().set_num_format("yyyy-mm-dd");
    let datetime_format = Format::new().set_num_format("yyyy-mm-dd hh:mm:ss");
    let names: Vec<&str> = sheets.iter().map(|(n, _)| *n).collect();
    let names = unique_sheet_names(&names);
    for ((_, t), name) in sheets.iter().zip(&names) {
        let ws = wb.add_worksheet();
        ws.set_name(name)
            .map_err(|e| anyhow!("sheet name '{name}': {e}"))?;
        let numeric = numeric_columns(t);
        for (c, h) in t.headers.iter().enumerate() {
            ws.write_string_with_format(0, c as u16, h, &bold)
                .map_err(|e| anyhow!("sheet '{name}': {e}"))?;
        }
        let mut timed = vec![false; t.headers.len()];
        for (i, row) in t.rows.iter().enumerate() {
            let r = (i + 1) as u32;
            for (c, v) in row.iter().enumerate() {
                if v.is_empty() {
                    continue;
                }
                let res = if numeric[c] {
                    // is_plain_number guarantees a valid f64.
                    ws.write_number(r, c as u16, v.parse::<f64>().unwrap_or(0.0))
                } else if let Some((date, has_time)) = parse_date_cell(v) {
                    // per cell: a `Total` or `x` in the same column does not turn it to text
                    timed[c] |= has_time;
                    let format = if has_time {
                        &datetime_format
                    } else {
                        &date_format
                    };
                    ws.write_datetime_with_format(r, c as u16, &date, format)
                } else {
                    ws.write_string(r, c as u16, v)
                };
                res.map_err(|e| anyhow!("sheet '{name}' row {r}: {e}"))?;
            }
        }
        ws.set_freeze_panes(1, 0)
            .map_err(|e| anyhow!("sheet '{name}': {e}"))?;
        // always: every workbook (single run, merged, rebuilt offline) comes out autofitted
        ws.set_autofit_max_width(AUTOFIT_MAX_PIXELS);
        ws.autofit();
        for (c, _) in timed.iter().enumerate().filter(|(_, timed)| **timed) {
            ws.set_column_width_pixels(c as u16, DATETIME_COLUMN_PIXELS)
                .map_err(|e| anyhow!("sheet '{name}': {e}"))?;
        }
    }
    Ok(wb)
}

/// Write one worksheet per table. Parent directories are created; the file is written to a
/// temporary sibling and renamed, so a failure leaves no partial file.
pub fn write_workbook(path: &Path, sheets: &[(&str, &Table)]) -> Result<()> {
    if sheets.is_empty() {
        return Err(anyhow!("write_workbook: no sheets for {}", path.display()));
    }
    let mut wb = build(sheets)?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).with_context(|| format!("create {}", dir.display()))?;
    }
    let mut tmp_name = path
        .file_name()
        .ok_or_else(|| anyhow!("no file name in {}", path.display()))?
        .to_os_string();
    tmp_name.push(".tmp");
    let tmp = path.with_file_name(tmp_name);
    if let Err(e) = wb.save(&tmp) {
        let _ = std::fs::remove_file(&tmp);
        return Err(anyhow!("write {}: {e}", path.display()));
    }
    if let Err(e) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(anyhow!("write {}: {e}", path.display()));
    }
    sap_automation::open_files::record(path);
    Ok(())
}

/// If `--output-format=xlsx` is active, also write `<DATE>_<RNAME>.xlsx` (every table as a
/// sheet, named after the table) next to the report's TSV files and return its path. With the
/// default format nothing is written and `None` is returned (legacy behaviour).
pub fn write_report_workbook(
    def: &ReportDef,
    reports_dir: &Path,
    today: chrono::NaiveDate,
    run_date: &RunDate,
    tables: &[(&str, &Table)],
) -> Result<Option<PathBuf>> {
    if cli_overrides::output_format() != OutputFormat::Xlsx {
        return Ok(None);
    }
    let path = registry::workbook_path(reports_dir, def, today, run_date);
    write_workbook(&path, tables)?;
    Ok(Some(path))
}

#[cfg(test)]
mod tests {
    use super::*;
    use calamine::{open_workbook, Data, Reader, Xlsx};

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn plain_number_rules() {
        for ok in ["0", "7", "-3", "0.5", "12.25", "123456789012345"] {
            assert!(is_plain_number(ok), "{ok}");
        }
        for bad in [
            "",
            "-",
            "007",
            "+5",
            "1.50",
            "1.",
            ".5",
            "1e5",
            "1,5",
            "-0",
            "1234567890123456",
            "0.1234567890123456",
            "abc",
            "2026-11-05",
        ] {
            assert!(!is_plain_number(bad), "{bad}");
        }
    }

    #[test]
    fn sheet_names_sanitised_and_unique() {
        assert_eq!(sanitize_sheet_name("a[b]:c*d?e/f\\g"), "abcdefg");
        assert_eq!(sanitize_sheet_name("'x'"), "x");
        assert_eq!(sanitize_sheet_name(""), "Sheet");
        let long = "a".repeat(40);
        let names = unique_sheet_names(&[&long, &long, "PIVOT", "pivot"]);
        assert_eq!(names[0].len(), 31);
        assert_eq!(names[1].len(), 31);
        assert!(names[1].ends_with("_2"));
        assert_eq!(names[3], "pivot_2");
    }

    #[test]
    fn round_trip_with_calamine() {
        let dir = std::env::temp_dir().join(format!("xlsx_out_rt_{}", std::process::id()));
        let path = dir.join("sub").join("book.xlsx");
        let t1 = Table::new(
            "t1",
            s(&["id", "qty", "note"]),
            vec![s(&["00123", "5", "a"]), s(&["00456", "2.5", ""])],
        );
        let t2 = Table::new("t2", s(&["x"]), vec![s(&["1"])]);
        let long = "L".repeat(45);
        write_workbook(&path, &[("first", &t1), (long.as_str(), &t2)]).unwrap();
        assert!(!dir.join("sub").join("book.xlsx.tmp").exists());

        let mut wb: Xlsx<_> = open_workbook(&path).unwrap();
        let names = wb.sheet_names();
        assert_eq!(names[0], "first");
        assert_eq!(names[1], "L".repeat(31));
        let r = wb.worksheet_range("first").unwrap();
        let cell = |row: usize, col: usize| r.get((row, col)).cloned();
        assert_eq!(cell(0, 0), Some(Data::String("id".into())));
        assert_eq!(cell(1, 0), Some(Data::String("00123".into())));
        match cell(1, 1) {
            Some(Data::Float(f)) => assert_eq!(f, 5.0),
            Some(Data::Int(i)) => assert_eq!(i, 5),
            other => panic!("expected number, got {other:?}"),
        }
        match cell(2, 1) {
            Some(Data::Float(f)) => assert!((f - 2.5).abs() < 1e-12),
            other => panic!("expected number, got {other:?}"),
        }
        assert_eq!(cell(1, 2), Some(Data::String("a".into())));
        let r2 = wb.worksheet_range(&"L".repeat(31)).unwrap();
        assert!(matches!(
            r2.get((1, 0)),
            Some(Data::Float(_)) | Some(Data::Int(_))
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// `<col min max width ...>` widths of `xl/worksheets/<sheet>.xml` as (min, width).
    fn col_widths(path: &Path, sheet_xml: &str) -> Vec<(u32, f64)> {
        use std::io::Read;
        let f = std::fs::File::open(path).unwrap();
        let mut z = zip::ZipArchive::new(f).unwrap();
        let mut xml = String::new();
        z.by_name(sheet_xml)
            .unwrap()
            .read_to_string(&mut xml)
            .unwrap();
        let attr = |tag: &str, name: &str| -> Option<String> {
            let k = format!("{name}=\"");
            let i = tag.find(&k)? + k.len();
            Some(tag[i..i + tag[i..].find('"')?].to_string())
        };
        xml.split("<col ")
            .skip(1)
            .map(|c| {
                (
                    attr(c, "min").unwrap().parse().unwrap(),
                    attr(c, "width").unwrap().parse().unwrap(),
                )
            })
            .collect()
    }

    #[test]
    fn every_sheet_is_autofitted_with_a_cap() {
        let dir = std::env::temp_dir().join(format!("xlsx_autofit_{}", std::process::id()));
        let path = dir.join("fit.xlsx");
        let long = "x".repeat(400);
        let a = Table::new(
            "a",
            s(&["id", "name", "note"]),
            vec![
                s(&["1", "Short", "ok"]),
                s(&["2", "A much longer customer name", &long]),
            ],
        );
        let b = Table::new("b", s(&["k"]), vec![s(&["v"])]);
        write_workbook(&path, &[("a", &a), ("b", &b)]).unwrap();
        for sheet in ["xl/worksheets/sheet1.xml", "xl/worksheets/sheet2.xml"] {
            assert!(!col_widths(&path, sheet).is_empty(), "{sheet} has widths");
        }
        let w = col_widths(&path, "xl/worksheets/sheet1.xml");
        let width = |col: u32| w.iter().find(|(m, _)| *m == col).map(|(_, x)| *x).unwrap();
        // the longer text gets the wider column, the 400-character cell is capped
        assert!(width(2) > width(1), "{w:?}");
        assert!(width(3) > width(2), "{w:?}");
        assert!(width(3) < 100.0, "capped: {w:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn date_cells_are_excel_dates() {
        let dir = std::env::temp_dir().join(format!("xlsx_dates_{}", std::process::id()));
        let path = dir.join("dates.xlsx");
        let t = Table::new(
            "t",
            s(&["created_on", "datetime", "text"]),
            vec![
                s(&["2026-11-05", "2026-11-05 13:45:10", "10/19/2026 1500"]),
                s(&["11/05/2026", "", "00/00/0000"]),
                s(&["Total", "", "2026-1-5"]),
            ],
        );
        write_workbook(&path, &[("t", &t)]).unwrap();
        let mut wb: Xlsx<_> = open_workbook(&path).unwrap();
        let r = wb.worksheet_range("t").unwrap();
        // 2026-11-05 is Excel serial 46331, from either input format
        let serial = |row: usize, col: usize| match r.get((row, col)) {
            Some(Data::DateTime(d)) => d.as_f64(),
            other => panic!("expected a date at {row},{col}, got {other:?}"),
        };
        assert_eq!(serial(1, 0), 46331.0);
        assert_eq!(serial(2, 0), 46331.0);
        assert!((serial(1, 1) - (46331.0 + 49510.0 / 86400.0)).abs() < 1e-6);
        for (row, col, text) in [
            (3, 0, "Total"),
            (1, 2, "10/19/2026 1500"),
            (2, 2, "00/00/0000"),
            (3, 2, "2026-1-5"),
        ] {
            assert_eq!(r.get((row, col)), Some(&Data::String(text.into())));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn no_sheets_is_an_error() {
        assert!(write_workbook(Path::new("never.xlsx"), &[]).is_err());
    }
}
