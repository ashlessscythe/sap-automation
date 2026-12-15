//! Win32 / UI Automation helpers of `--new-conn=logon`: find the SAP Logon window, bring it to
//! the front, select a list entry by name and press Shift+Enter. UNVERIFIED live.

use anyhow::{anyhow, bail, Result};
use std::thread;
use std::time::Duration;
use windows::core::ComInterface;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{
    CloseHandle, BOOL, HANDLE, HWND, LPARAM, TRUE, WAIT_ABANDONED, WAIT_OBJECT_0,
};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::System::Console::{
    SetConsoleCtrlHandler, CTRL_BREAK_EVENT, CTRL_CLOSE_EVENT, CTRL_C_EVENT,
};
use windows::Win32::System::Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject};
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationSelectionItemPattern, TreeScope_Descendants,
    UIA_SelectionItemPatternId,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    keybd_event, KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP, VK_MENU, VK_RETURN, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowTextW, IsIconic, IsWindowVisible, SetForegroundWindow, ShowWindow,
    SW_RESTORE, SW_SHOW,
};

/// Name of the cross-process logon lock (one per Windows session).
const LOGON_LOCK_NAME: &str = "Local\\sap_automation_new_conn_logon";

/// Holds the machine-wide logon lock while alive. Two `sap_automation` processes starting
/// `--new-conn=logon` at the same time take turns: the new SAP connection is detected by
/// diffing the engine's connections, which only works while nobody else is logging on.
pub struct LogonLock(HANDLE);

impl LogonLock {
    /// Wait up to `wait` for the lock. `Err` on timeout. An owner that died without releasing
    /// (abandoned mutex) counts as released.
    pub fn acquire(wait: Duration) -> Result<LogonLock> {
        let name: Vec<u16> = LOGON_LOCK_NAME.encode_utf16().chain(Some(0)).collect();
        // SAFETY: `name` is NUL-terminated and outlives the call.
        let handle = unsafe { CreateMutexW(None, false, PCWSTR(name.as_ptr())) }
            .map_err(|e| anyhow!("create the logon lock: {e}"))?;
        let ms = u32::try_from(wait.as_millis()).unwrap_or(u32::MAX - 1);
        // SAFETY: `handle` is a valid mutex handle owned by this function.
        let r = unsafe { WaitForSingleObject(handle, ms) };
        if r == WAIT_OBJECT_0 || r == WAIT_ABANDONED {
            Ok(LogonLock(handle))
        } else {
            // SAFETY: valid handle, not used again.
            unsafe {
                let _ = CloseHandle(handle);
            }
            bail!(
                "another sap_automation logon did not finish within {} s (--new-conn=logon runs \
                 one logon at a time per machine)",
                wait.as_secs()
            )
        }
    }
}

impl Drop for LogonLock {
    fn drop(&mut self) {
        // SAFETY: the handle is ours and is released on the thread that acquired it (the guard
        // is not Send).
        unsafe {
            let _ = ReleaseMutex(self.0);
            let _ = CloseHandle(self.0);
        }
    }
}

static CTRL_HANDLER: std::sync::OnceLock<fn(u32)> = std::sync::OnceLock::new();

unsafe extern "system" fn ctrl_cb(kind: u32) -> BOOL {
    if matches!(kind, CTRL_C_EVENT | CTRL_BREAK_EVENT | CTRL_CLOSE_EVENT) {
        if let Some(f) = CTRL_HANDLER.get() {
            f(kind);
            return TRUE;
        }
    }
    BOOL(0)
}

/// Console Ctrl-C / Ctrl-Break / window close: call `f(kind)` (kind is `CTRL_C_EVENT` = 0,
/// `CTRL_BREAK_EVENT` = 1, `CTRL_CLOSE_EVENT` = 2) on the OS's handler thread instead of the
/// default "end the process". Does not fire while the terminal is in raw mode (the shell reads
/// Ctrl-C as a key itself). One handler per process.
pub fn on_console_ctrl(f: fn(u32)) -> Result<()> {
    CTRL_HANDLER
        .set(f)
        .map_err(|_| anyhow!("a console handler is already installed"))?;
    // SAFETY: `ctrl_cb` has the required signature and lives for the whole process.
    unsafe { SetConsoleCtrlHandler(Some(ctrl_cb), true) }
        .map_err(|e| anyhow!("install the console handler: {e}"))
}

/// `true` for the close-window event (the process is ended soon after the handler returns).
pub fn is_close_event(kind: u32) -> bool {
    kind == CTRL_CLOSE_EVENT
}

struct Search {
    needle: String,
    found: Option<HWND>,
}

unsafe extern "system" fn enum_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let s = &mut *(lparam.0 as *mut Search);
    if IsWindowVisible(hwnd).as_bool() {
        let mut buf = [0u16; 256];
        let n = GetWindowTextW(hwnd, &mut buf);
        if n > 0 {
            let title = String::from_utf16_lossy(&buf[..n as usize]);
            if title.to_lowercase().contains(&s.needle) {
                s.found = Some(hwnd);
                return BOOL(0);
            }
        }
    }
    TRUE
}

/// The visible top-level window whose title contains `title` (case-insensitive).
pub fn find_window(title: &str) -> Option<HWND> {
    let mut s = Search {
        needle: title.to_lowercase(),
        found: None,
    };
    unsafe {
        // returns Err when the callback stops the enumeration, which is the "found" case
        let _ = EnumWindows(Some(enum_cb), LPARAM(&mut s as *mut Search as isize));
    }
    s.found
}

/// Restore (when minimised) and bring the window to the foreground.
pub fn bring_to_front(hwnd: HWND) {
    unsafe {
        let cmd = if IsIconic(hwnd).as_bool() {
            SW_RESTORE
        } else {
            SW_SHOW
        };
        let _ = ShowWindow(hwnd, cmd);
        // a tap on Alt lets SetForegroundWindow through the foreground lock
        keybd_event(VK_MENU.0 as u8, 0, KEYBD_EVENT_FLAGS(0), 0);
        keybd_event(VK_MENU.0 as u8, 0, KEYEVENTF_KEYUP, 0);
        let _ = SetForegroundWindow(hwnd);
    }
    thread::sleep(Duration::from_millis(500));
}

/// Minimise the window whose title contains `title` WITHOUT activating it (nothing loses the
/// focus). Waits up to `wait` for the window to show up: a program started a moment ago (Excel)
/// has none yet. `true` when it was found and minimised.
pub fn minimize_when_shown(title: &str, wait: Duration) -> bool {
    let end = std::time::Instant::now() + wait;
    loop {
        if let Some(hwnd) = find_window(title) {
            unsafe {
                let _ = ShowWindow(
                    hwnd,
                    windows::Win32::UI::WindowsAndMessaging::SW_SHOWMINNOACTIVE,
                );
            }
            return true;
        }
        if std::time::Instant::now() >= end {
            return false;
        }
        thread::sleep(Duration::from_millis(200));
    }
}

/// Plain Enter (starts the selected entry, which logs in through SSO).
pub fn send_enter() {
    unsafe {
        keybd_event(VK_RETURN.0 as u8, 0, KEYBD_EVENT_FLAGS(0), 0);
        thread::sleep(Duration::from_millis(50));
        keybd_event(VK_RETURN.0 as u8, 0, KEYEVENTF_KEYUP, 0);
    }
}

/// Shift+Enter (the owner's way to start the non-SSO logon of the selected entry).
pub fn send_shift_enter() {
    unsafe {
        keybd_event(VK_SHIFT.0 as u8, 0, KEYBD_EVENT_FLAGS(0), 0);
        thread::sleep(Duration::from_millis(50));
        keybd_event(VK_RETURN.0 as u8, 0, KEYBD_EVENT_FLAGS(0), 0);
        thread::sleep(Duration::from_millis(50));
        keybd_event(VK_RETURN.0 as u8, 0, KEYEVENTF_KEYUP, 0);
        keybd_event(VK_SHIFT.0 as u8, 0, KEYEVENTF_KEYUP, 0);
    }
}

/// Pure: does the list item's name stand for `wanted`? Exact (case-insensitive) beats "contains".
pub fn name_match_rank(item: &str, wanted: &str) -> Option<u8> {
    let (i, w) = (item.trim().to_lowercase(), wanted.trim().to_lowercase());
    if w.is_empty() {
        None
    } else if i == w {
        Some(0)
    } else if i.contains(&w) {
        Some(1)
    } else {
        None
    }
}

/// Select the entry named `name` in the window with UI Automation. `Ok(false)` = not found.
pub fn select_list_item(hwnd: HWND, name: &str) -> Result<bool> {
    unsafe {
        let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)
            .map_err(|e| anyhow!("UI Automation unavailable: {e}"))?;
        let root = uia.ElementFromHandle(hwnd)?;
        let all = root.FindAll(TreeScope_Descendants, &uia.CreateTrueCondition()?)?;
        let mut best: Option<(u8, windows::Win32::UI::Accessibility::IUIAutomationElement)> = None;
        for i in 0..all.Length()? {
            let el = all.GetElement(i)?;
            let Ok(n) = el.CurrentName() else { continue };
            if let Some(rank) = name_match_rank(&n.to_string(), name) {
                if best.as_ref().is_none_or(|(r, _)| rank < *r) {
                    best = Some((rank, el));
                }
            }
        }
        let Some((_, el)) = best else {
            return Ok(false);
        };
        match el.GetCurrentPattern(UIA_SelectionItemPatternId) {
            Ok(p) => {
                let sel: IUIAutomationSelectionItemPattern = p.cast()?;
                sel.Select()?;
            }
            Err(_) => bail!("the list entry has no selection pattern"),
        }
        let _ = el.SetFocus();
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logon_lock_serialises_and_releases() {
        let first = LogonLock::acquire(Duration::from_millis(200)).unwrap();
        // the same thread may re-enter a Windows mutex, so take it from another thread
        let t = std::thread::spawn(|| LogonLock::acquire(Duration::from_millis(150)).is_err());
        assert!(t.join().unwrap(), "second holder must time out");
        drop(first);
        let t = std::thread::spawn(|| LogonLock::acquire(Duration::from_millis(500)).is_ok());
        assert!(t.join().unwrap(), "free after release");
    }

    #[test]
    fn name_matching_prefers_exact() {
        assert_eq!(
            name_match_rank("01. XXX - ERP Example", "01. xxx - erp example"),
            Some(0)
        );
        assert_eq!(
            name_match_rank("01. XXX - ERP Example (SSO)", "01. XXX - ERP Example"),
            Some(1)
        );
        assert_eq!(name_match_rank("02. Other", "01. XXX - ERP Example"), None);
        assert_eq!(name_match_rank("anything", " "), None);
    }
}
