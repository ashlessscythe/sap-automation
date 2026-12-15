//! `--open-output` / `--open-config`: hand files to the Windows default program.
//!
//! Lib only (the bin calls `sap_automation::open_files::...`): the workbook writers are compiled
//! into both targets, so they must reach ONE shared list through the lib.

use anyhow::{anyhow, Result};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

static ENABLED: AtomicBool = AtomicBool::new(false);
static MINIMIZERS: Mutex<Vec<std::thread::JoinHandle<()>>> = Mutex::new(Vec::new());
static OPENED_ANY: AtomicBool = AtomicBool::new(false);
static WRITTEN: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// Turn `--open-output` on (before the run starts).
pub fn enable_output() {
    ENABLED.store(true, Ordering::SeqCst);
}

/// A workbook was written: remember it (only while `--open-output` is on; a path is kept once).
/// Nothing opens yet: `open_recorded` opens them all together when the work ends.
pub fn record(path: &Path) {
    if !ENABLED.load(Ordering::SeqCst) {
        return;
    }
    if let Ok(mut v) = WRITTEN.lock() {
        let p = path.to_path_buf();
        if !v.contains(&p) {
            v.push(p);
        }
    }
}

/// Open every workbook written so far, all at once, minimised. Called when the work of a run is
/// done (before the full-screen shell waits for `q`) and again at process end; a workbook is
/// opened once. Best effort: a failure is a warning, the run itself succeeded.
pub fn open_recorded() {
    let files: Vec<PathBuf> = WRITTEN
        .lock()
        .map(|mut v| std::mem::take(&mut *v))
        .unwrap_or_default();
    for f in files {
        OPENED_ANY.store(true, Ordering::SeqCst);
        println!("Opening {}", f.display());
        if let Err(e) = open_with_default(&f, true) {
            eprintln!("Warning: could not open {}: {e}", f.display());
        }
    }
}

/// Last call of the process: opens what is left, says so when `--open-output` found nothing, and
/// waits (20 s at most) for the minimise threads, else the process could end before Excel has
/// shown its window.
pub fn finish() {
    open_recorded();
    if ENABLED.load(Ordering::SeqCst) && !OPENED_ANY.load(Ordering::SeqCst) {
        println!("--open-output: no workbook was written (use --output-format=xlsx)");
    }
    let hs: Vec<_> = MINIMIZERS
        .lock()
        .map(|mut v| std::mem::take(&mut *v))
        .unwrap_or_default();
    for h in hs {
        let _ = h.join();
    }
}

/// `--open-config`: open `config.toml` (the file every run reads, in the working directory) in
/// the default text editor.
pub fn open_config() -> Result<()> {
    let p = Path::new("config.toml");
    if !p.is_file() {
        return Err(anyhow!(
            "config.toml not found in {} (copy config.toml.example to config.toml)",
            std::env::current_dir()
                .map(|d| d.display().to_string())
                .unwrap_or_default()
        ));
    }
    let abs = std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    println!("Opening {}", abs.display());
    open_with_default(&abs, false)
}

/// `cmd /C start "" <path>`: the shell's own verb, i.e. the program Windows has associated with
/// the file type (if `.toml` has none, Windows shows its "open with" chooser once).
/// `minimized` adds `/min`: the window opens minimized, so it does not take the focus from what
/// the user is doing (workbooks open while a run is still going).
fn open_with_default(path: &Path, minimized: bool) -> Result<()> {
    let mut c = std::process::Command::new("cmd");
    c.args(["/C", "start"]);
    if minimized {
        c.arg("/min");
    }
    c.arg("").arg(path).spawn().map_err(|e| anyhow!("{e}"))?;
    if minimized {
        // Excel ignores the start request for a minimised window: find its window by the file
        // name (the title is `<name> - Excel`, with or without the extension) and minimise it
        // without activating it, once it shows up
        if let Some(stem) = path.file_stem().map(|s| s.to_string_lossy().to_string()) {
            let h = std::thread::spawn(move || {
                crate::new_conn_win32::minimize_when_shown(
                    &stem,
                    std::time::Duration::from_secs(20),
                );
            });
            if let Ok(mut v) = MINIMIZERS.lock() {
                v.push(h);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn record_is_inert_until_enabled() {
        // enabled would launch the default program, so only the inert path is tested
        record(Path::new("a.xlsx"));
        assert!(WRITTEN.lock().unwrap().is_empty());
    }
}
