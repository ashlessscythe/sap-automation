//! `--new-conn`: work in a NEW SAP window instead of the current session, so a macro or another
//! process using the existing session is left undisturbed.
//!
//! * window mode (`--new-conn`): a new session on connection 0 (`create_session`). Needs the
//!   session it is created from to be idle; the call runs on a worker thread with a timeout.
//! * logon mode (`--new-conn=logon`): a brand-new CONNECTION opened through the SAP Logon window
//!   (see [`crate::new_conn_win32`]), logged in with separately held credentials
//!   ([`crate::new_conn_cfg`]). Never touches connection 0.
//!
//! What this process created (a session id or a connection id) sits in one process-wide slot
//! and is closed by [`close_created`] (called from a drop guard in `main`, which also runs on
//! error returns and panics, and from the Ctrl-C exit of the shell). Only that one is closed.

use crate::new_conn_cfg::NewConnConfig;
use anyhow::{anyhow, bail, Result};
use sap_scripting::*;
use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

/// How long the window mode waits for SAP to create the window.
pub const WINDOW_TIMEOUT: Duration = Duration::from_secs(20);

enum Created {
    /// Session id (`/app/con[0]/ses[N]`) of a window created on connection 0.
    Window(String),
    /// Connection id (`/app/con[N]`) opened through SAP Logon.
    Connection(String),
}

static CREATED: Mutex<Option<Created>> = Mutex::new(None);

/// Pure: the id that appeared between `before` and `after`.
/// None new = not appeared (yet, `Ok(None)`); more than one = ambiguous (somebody else opened
/// one at the same moment, closing the wrong one would disturb them), an error.
pub fn pick_new_id(before: &[String], after: &[String]) -> Result<Option<String>> {
    let new: Vec<&String> = after.iter().filter(|id| !before.contains(id)).collect();
    match new.len() {
        0 => Ok(None),
        1 => Ok(Some(new[0].clone())),
        n => bail!(
            "{n} new SAP windows/connections appeared at once ({}); cannot tell which one is ours",
            new.iter()
                .map(|s| s.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        ),
    }
}

/// Pure: export-name tag of a session id. Connection 0 gives `s3` (as the parallel runs), any
/// other connection `c1s0`, so exports never collide with the macro's.
pub fn tag_for_id(id: &str) -> String {
    let num = |marker: &str| -> Option<String> {
        let (_, rest) = id.rsplit_once(marker)?;
        let n: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        (!n.is_empty()).then_some(n)
    };
    match (num("con["), num("ses[")) {
        (Some(c), Some(s)) if c != "0" => format!("c{c}s{s}"),
        (_, Some(s)) => format!("s{s}"),
        (Some(c), None) => format!("c{c}"),
        _ => crate::parallel_test::session_tag(id),
    }
}

fn ids_of(children: &GuiComponentCollection) -> Result<Vec<String>> {
    let mut ids = Vec::new();
    for i in 0..children.count()? {
        let c = children.element_at(i)?;
        ids.push(GuiComponentExt::id(&c)?);
    }
    Ok(ids)
}

fn session_by_id(connection: &GuiConnection, id: &str) -> Result<GuiSession> {
    let children = GuiConnectionExt::children(connection)?;
    for i in 0..children.count()? {
        let c = children.element_at(i)?;
        if GuiComponentExt::id(&c)? == id {
            return c
                .downcast()
                .ok_or_else(|| anyhow!("{id} is not a GuiSession"));
        }
    }
    bail!("the new SAP window {id} is no longer listed")
}

fn set_created(c: Created) {
    if let Ok(mut g) = CREATED.lock() {
        *g = Some(c);
    }
}

// ---------------------------------------------------------------- window mode

/// Window mode: create the new window (once per process) and return its session; tags this
/// thread's export names. Never falls back to an existing session.
pub fn open_new_session(connection: &GuiConnection) -> Result<GuiSession> {
    let existing = match CREATED.lock().map_err(|_| anyhow!("lock"))?.as_ref() {
        Some(Created::Window(id)) => Some(id.clone()),
        _ => None,
    };
    let id = match existing {
        Some(id) => id,
        None => create_window_with_timeout(WINDOW_TIMEOUT)?,
    };
    crate::utils::sap_export_utils::set_session_tag(&tag_for_id(&id));
    println!("Working in the new SAP window {id} (--new-conn)");
    session_by_id(connection, &id)
}

const BUSY_HINT: &str =
    "the existing SAP session is busy (a macro running a transaction?); try --new-conn=logon";

fn create_window_with_timeout(timeout: Duration) -> Result<String> {
    let (tx, rx) = mpsc::channel();
    let abandoned = Arc::new(AtomicBool::new(false));
    let ab = abandoned.clone();
    // own thread and own COM objects: COM proxies are not Send, and the call can hang
    thread::spawn(move || {
        let _ = tx.send(create_window_worker(&ab));
    });
    match rx.recv_timeout(timeout) {
        Ok(r) => r,
        Err(mpsc::RecvTimeoutError::Timeout) => {
            abandoned.store(true, Ordering::SeqCst);
            bail!(
                "--new-conn: SAP did not open the new window within {} s: {BUSY_HINT}",
                timeout.as_secs()
            )
        }
        Err(mpsc::RecvTimeoutError::Disconnected) => {
            bail!("--new-conn: the window creation thread died")
        }
    }
}

fn create_window_worker(abandoned: &AtomicBool) -> Result<String> {
    let com = SAPComInstance::new()?;
    let wrapper = com.sap_wrapper()?;
    let engine = wrapper.scripting_engine()?;
    let connection = crate::app::get_or_create_connection(&engine)?;
    let before = session_ids(&connection)?;
    if before.is_empty() {
        bail!("--new-conn: the SAP connection has no session to open a new window from");
    }
    crate::parallel_test::check_limit(before.len(), 1)
        .map_err(|e| anyhow!("--new-conn: cannot open a new window: {e}"))?;

    // try the existing sessions in order; a busy one is skipped, the first that can create wins
    let children = GuiConnectionExt::children(&connection)?;
    let mut last_err = None;
    let (mut created, mut busy) = (false, 0usize);
    let n = children.count()?;
    for i in 0..n {
        let Ok(c) = children.element_at(i) else {
            continue;
        };
        let Some(s) = c.downcast::<GuiSession>() else {
            continue;
        };
        if s.busy().unwrap_or(false) {
            busy += 1;
            continue;
        }
        match s.create_session() {
            Ok(_) => {
                created = true;
                break;
            }
            Err(e) => last_err = Some(e),
        }
    }
    if !created {
        if busy > 0 && busy == n as usize {
            bail!("--new-conn: {BUSY_HINT}");
        }
        bail!(
            "--new-conn: no existing session could open a new window{}",
            last_err
                .map(|e| format!(" (last error: {e})"))
                .unwrap_or_default()
        );
    }

    let deadline = Instant::now() + Duration::from_secs(12);
    loop {
        if let Some(id) = pick_new_id(&before, &session_ids(&connection)?)? {
            if abandoned.load(Ordering::SeqCst) {
                // the caller gave up: do not leave the window behind
                let _ = connection.close_session(id.clone());
                bail!("abandoned");
            }
            set_created(Created::Window(id.clone()));
            return Ok(id);
        }
        if Instant::now() > deadline {
            bail!("--new-conn: the new SAP window did not appear within 12 s: {BUSY_HINT}");
        }
        thread::sleep(Duration::from_millis(300));
    }
}

// ---------------------------------------------------------------- logon mode

fn flush() {
    let _ = std::io::stdout().flush();
}

/// Credentials of the logon mode plus the files of the saved login they came from (if any).
struct Creds {
    user: String,
    pass: String,
    files: Option<(std::path::PathBuf, std::path::PathBuf)>,
}

fn ask_line(prompt: &str, err: &dyn Fn(std::io::Error) -> anyhow::Error) -> Result<String> {
    print!("{prompt}");
    flush();
    let mut s = String::new();
    crate::shell::read_line(&mut s).map_err(err)?;
    Ok(s.trim().to_string())
}

/// Ask for a new login; offer to save it under a name (default: `default_name`, else the user id).
fn ask_new_login(cfg: &NewConnConfig, default_name: Option<String>) -> Result<Creds> {
    use crate::new_conn_cfg as c;
    let dir = &cfg.credentials_dir;
    let no_terminal = |e: std::io::Error| {
        anyhow!(
            "--new-conn=logon needs credentials: none usable in {} and they cannot be asked ({e})",
            dir.display()
        )
    };
    println!(
        "--new-conn=logon: enter the SAP user and password for '{}' (not the macro's account)",
        cfg.connection_name
    );
    let user = ask_line("Username: ", &no_terminal)?;
    print!("Password: ");
    flush();
    let pass = crate::shell::read_password().map_err(no_terminal)?;
    if user.is_empty() || pass.is_empty() {
        bail!("--new-conn=logon: user and password must not be empty");
    }
    let mut files = None;
    if ask_line("Save credentials for next time? (y/n): ", &no_terminal)?.eq_ignore_ascii_case("y")
    {
        let default = default_name
            .or_else(|| c::sanitize_identifier(&user))
            .unwrap_or_else(|| c::LEGACY_ID.to_string());
        let typed = ask_line(&format!("Name for this login [{default}]: "), &no_terminal)?;
        let id = if typed.is_empty() {
            default
        } else {
            c::sanitize_identifier(&typed)
                .ok_or_else(|| anyhow!("'{typed}' is not a usable name for a saved login"))?
        };
        files = store_login(cfg, &id, &user, &pass, &no_terminal)?;
        if files.is_none() {
            println!("Not saved (keeping the existing login '{id}').");
        }
    }
    Ok(Creds { user, pass, files })
}

/// The one save step (shared by the logon mode and `save_login_only`): an existing login of that
/// name is only replaced after a y/n question. `None` = the owner declined.
fn store_login(
    cfg: &NewConnConfig,
    id: &str,
    user: &str,
    pass: &str,
    err: &dyn Fn(std::io::Error) -> anyhow::Error,
) -> Result<Option<(std::path::PathBuf, std::path::PathBuf)>> {
    use crate::new_conn_cfg as c;
    let dir = &cfg.credentials_dir;
    let exists = c::list_profiles(dir, &cfg.connection_name)
        .iter()
        .any(|i| i.eq_ignore_ascii_case(id));
    let overwrite = exists
        && ask_line(
            &format!("A saved login '{id}' exists. Overwrite it? (y/n): "),
            err,
        )?
        .eq_ignore_ascii_case("y");
    if exists && !overwrite {
        return Ok(None);
    }
    let f = c::save_profile(dir, &cfg.connection_name, id, user, pass, overwrite)?;
    println!("Encrypted credentials saved as '{id}' ({})", f.0.display());
    Ok(Some(f))
}

/// `sap_automation --new-conn=logon [--new-conn-user NAME]` without a run directive: only save a
/// login. No SAP, no COM, no window. Lists the saved logins first (identifier and user, no secrets).
pub fn save_login_only(name_flag: Option<&str>) -> Result<()> {
    use crate::new_conn_cfg as c;
    let cfg = NewConnConfig::load()?;
    if !crate::shell::prompt::prompts_allowed() {
        bail!("--new-conn=logon without a run directive saves a login and needs a terminal to ask for it");
    }
    let name = c::save_name(name_flag, None, "")?;
    println!(
        "Saved logins for '{}' in {}:",
        cfg.connection_name,
        cfg.credentials_dir.display()
    );
    let ids = c::list_profiles(&cfg.credentials_dir, &cfg.connection_name);
    if ids.is_empty() {
        println!("  (none)");
    }
    for id in &ids {
        let user = c::load_profile(&cfg.credentials_dir, &cfg.connection_name, id).map(|x| x.0);
        println!("  {}", c::profile_label(id, user.ok().as_deref()));
    }
    let no_terminal = |e: std::io::Error| anyhow!("cannot ask for the login: {e}");
    let user = ask_line("SAP username (empty = cancel): ", &no_terminal)?;
    if user.is_empty() {
        bail!("cancelled: no username, nothing saved");
    }
    print!("Password (empty = cancel): ");
    flush();
    let pass = crate::shell::read_password().map_err(no_terminal)?;
    if pass.is_empty() {
        bail!("cancelled: no password, nothing saved");
    }
    let id = match name {
        Some(id) => id,
        None => {
            let default = c::save_name(None, None, &user)?.unwrap_or_default();
            let typed = ask_line(&format!("Name for this login [{default}]: "), &no_terminal)?;
            c::save_name(None, Some(&typed), &user)?.unwrap_or(default)
        }
    };
    match store_login(&cfg, &id, &user, &pass, &no_terminal)? {
        Some(_) => Ok(()),
        None => bail!("cancelled: the existing login '{id}' was kept, nothing written"),
    }
}

/// Is there a saved login for `--new-conn-user <flag>` (exact identifier, or a wildcard / name
/// matching an identifier or a stored SAP user id)? Decides between "log in and leave the
/// window open" and "save a new login" for `--new-conn=logon` without a run directive.
pub fn saved_login_exists(flag: &str) -> Result<bool> {
    use crate::new_conn_cfg as c;
    let cfg = NewConnConfig::load()?;
    let w = flag.trim();
    let ids = c::list_profiles(&cfg.credentials_dir, &cfg.connection_name);
    Ok(ids.iter().any(|i| {
        i.eq_ignore_ascii_case(w)
            || crate::abc::ops::wildcard_match(w, i)
            || c::load_profile(&cfg.credentials_dir, &cfg.connection_name, i)
                .map(|(u, _)| crate::abc::ops::wildcard_match(w, &u))
                .unwrap_or(false)
    }))
}

/// Forget what this process created without closing it: the connection stays open for the
/// user when the process ends.
pub fn leave_open() {
    if let Ok(mut g) = CREATED.lock() {
        *g = None;
    }
}

/// `--new-conn=sso`, or `--new-conn=logon --new-conn-user X` with a saved login, and nothing
/// to run: open the connection, log in, leave it open and return.
pub fn open_only(sso: bool) -> Result<()> {
    let com = SAPComInstance::new()?;
    let wrapper = com.sap_wrapper()?;
    let engine = wrapper.scripting_engine()?;
    let (connection, session) = open_logon_connection(&engine, sso)?;
    let sid = GuiComponentExt::id(&session)?;
    leave_open();
    println!("SAP connection is open and logged in ({sid}); left open, nothing was run.");
    drop(session);
    drop(connection);
    Ok(())
}

fn use_profile(cfg: &NewConnConfig, id: &str) -> Result<Creds> {
    use crate::new_conn_cfg as c;
    let (user, pass) = c::load_profile(&cfg.credentials_dir, &cfg.connection_name, id)?;
    let files = c::profile_paths(&cfg.credentials_dir, &cfg.connection_name, id);
    println!("Using the saved login '{id}' (SAP user {user})");
    Ok(Creds {
        user,
        pass,
        files: Some(files),
    })
}

/// Credentials of the logon mode: a saved login chosen by `--new-conn-user` / `[new_conn] user`,
/// the only saved one, a menu choice (terminal), or asked and optionally saved.
fn get_credentials(cfg: &NewConnConfig) -> Result<Creds> {
    use crate::new_conn_cfg as c;
    let wanted = crate::utils::cli_overrides::new_conn_user().or_else(|| cfg.user.clone());
    let ids = c::list_profiles(&cfg.credentials_dir, &cfg.connection_name);
    let can = crate::shell::prompt::prompts_allowed();
    let user_matches: Vec<String> = match &wanted {
        Some(w) if !ids.iter().any(|i| i.eq_ignore_ascii_case(w.trim())) => ids
            .iter()
            .filter(|i| {
                c::load_profile(&cfg.credentials_dir, &cfg.connection_name, i)
                    .map(|(u, _)| crate::abc::ops::wildcard_match(w.trim(), &u))
                    .unwrap_or(false)
            })
            .cloned()
            .collect(),
        _ => Vec::new(),
    };
    match c::select_profile(&ids, wanted.as_deref(), &user_matches, can) {
        c::Selection::Use(id) => use_profile(cfg, &id),
        c::Selection::NewLogin => ask_new_login(cfg, None),
        c::Selection::Create(id) => {
            println!("No saved login '{id}'; creating it");
            ask_new_login(cfg, Some(id))
        }
        c::Selection::Menu(ids) => {
            let mut items: Vec<String> = ids
                .iter()
                .map(|i| {
                    let u = c::load_profile(&cfg.credentials_dir, &cfg.connection_name, i)
                        .ok()
                        .map(|x| x.0);
                    c::profile_label(i, u.as_deref())
                })
                .collect();
            items.push("new login...".to_string());
            let n = crate::shell::dialog::Select::new()
                .with_prompt("Which saved login?")
                .items(&items)
                .default(0)
                .interact()
                .map_err(|e| anyhow!("login choice failed: {e}"))?;
            match ids.get(n) {
                Some(id) => use_profile(cfg, id),
                None => ask_new_login(cfg, None),
            }
        }
        c::Selection::Error(m) => bail!("--new-conn=logon: {m}"),
    }
}

fn connection_ids(engine: &GuiApplication) -> Result<Vec<String>> {
    ids_of(&GuiApplicationExt::children(engine)?)
}

fn session_ids(connection: &GuiConnection) -> Result<Vec<String>> {
    ids_of(&GuiConnectionExt::children(connection)?)
}

/// Logon mode: validate config and credentials (before SAP is touched), open a new connection
/// through SAP Logon, log in and return it with its first session. `sso`: the entry is started
/// with plain Enter and SAP logs in by itself (no credentials are read or typed).
pub fn open_logon_connection(
    engine: &GuiApplication,
    sso: bool,
) -> Result<(GuiConnection, GuiSession)> {
    let cfg = NewConnConfig::load()?;
    let creds = if sso {
        None
    } else {
        Some(get_credentials(&cfg)?)
    };

    // One logon at a time per machine: held until this connection is logged in, so a second
    // process cannot start its own logon (and be mistaken for ours) in the meantime.
    println!("Waiting for the logon lock (other sap_automation logons run first)...");
    let _logon_lock = crate::new_conn_win32::LogonLock::acquire(Duration::from_secs(
        cfg.connect_timeout_secs + cfg.login_timeout_secs + 120,
    ))?;

    let before = connection_ids(engine)?;
    open_via_logon_window(&cfg, sso)?;

    let deadline = Instant::now() + Duration::from_secs(cfg.connect_timeout_secs);
    let id = loop {
        if let Some(id) = pick_new_id(&before, &connection_ids(engine)?)? {
            break id;
        }
        if Instant::now() > deadline {
            bail!(
                "--new-conn=logon: no new SAP connection appeared within {} s (is '{}' in the \
                 SAP Logon list, and is the SAP Logon window '{}' open?)",
                cfg.connect_timeout_secs,
                cfg.connection_name,
                cfg.logon_window
            );
        }
        thread::sleep(Duration::from_millis(500));
    };
    // ours from here on: closed at the end of the run
    set_created(Created::Connection(id.clone()));
    println!("New SAP connection {id}");

    let comp = GuiContainerExt::find_by_id(engine, id.clone())?;
    let connection: GuiConnection = comp
        .downcast()
        .ok_or_else(|| anyhow!("{id} is not a GuiConnection"))?;
    let session = wait_for_session(&connection, cfg.login_timeout_secs)?;
    match &creds {
        Some(c) => login_new_session(&session, &cfg, c)?,
        None => wait_for_sso_login(&session, &cfg)?,
    }
    let sid = GuiComponentExt::id(&session)?;
    crate::utils::sap_export_utils::set_session_tag(&tag_for_id(&sid));
    println!(
        "Working in the new SAP connection {id}, session {sid} (--new-conn={})",
        if sso { "sso" } else { "logon" }
    );
    Ok((connection, session))
}

fn open_via_logon_window(cfg: &NewConnConfig, sso: bool) -> Result<()> {
    let hwnd = crate::new_conn_win32::find_window(&cfg.logon_window).ok_or_else(|| {
        anyhow!(
            "--new-conn=logon: the SAP Logon window '{}' was not found (open SAP Logon, or set \
             `logon_window` in [new_conn])",
            cfg.logon_window
        )
    })?;
    crate::new_conn_win32::bring_to_front(hwnd);
    match crate::new_conn_win32::select_list_item(hwnd, &cfg.connection_name) {
        Ok(true) => println!("Selected '{}' in SAP Logon", cfg.connection_name),
        Ok(false) => println!(
            "Warning: entry '{}' not found by UI Automation; assuming it is already selected",
            cfg.connection_name
        ),
        Err(e) => println!(
            "Warning: could not select '{}' ({e:#}); assuming it is already selected",
            cfg.connection_name
        ),
    }
    thread::sleep(Duration::from_millis(300));
    if sso {
        crate::new_conn_win32::send_enter();
    } else {
        crate::new_conn_win32::send_shift_enter();
    }
    Ok(())
}

fn wait_for_session(connection: &GuiConnection, secs: u64) -> Result<GuiSession> {
    let deadline = Instant::now() + Duration::from_secs(secs);
    loop {
        if let Ok(children) = GuiConnectionExt::children(connection) {
            if children.count().unwrap_or(0) > 0 {
                if let Some(s) = children
                    .element_at(0)
                    .ok()
                    .and_then(|c| c.downcast::<GuiSession>())
                {
                    return Ok(s);
                }
            }
        }
        if Instant::now() > deadline {
            bail!("--new-conn=logon: the new connection has no session after {secs} s");
        }
        thread::sleep(Duration::from_millis(500));
    }
}

fn logon_screen(session: &GuiSession) -> bool {
    session
        .find_by_id("wnd[0]/usr/txtRSYST-BNAME".to_string())
        .is_ok()
}

fn set_text(session: &GuiSession, id: &str, text: &str) -> Result<()> {
    let c = session.find_by_id(id.to_string())?;
    if let Some(t) = c.downcast::<GuiTextField>() {
        t.set_text(text.to_string())?;
    } else if let Some(t) = c.downcast::<GuiCTextField>() {
        t.set_text(text.to_string())?;
    } else if let Some(t) = c.downcast::<GuiPasswordField>() {
        t.set_text(text.to_string())?;
    } else {
        bail!("{id} is not a text field");
    }
    Ok(())
}

fn status_text(session: &GuiSession) -> String {
    session
        .find_by_id("wnd[0]/sbar".to_string())
        .ok()
        .and_then(|c| c.downcast::<GuiStatusbar>())
        .and_then(|s| s.text().ok())
        .unwrap_or_default()
}

fn press_enter(session: &GuiSession) -> Result<()> {
    let w = session.find_by_id("wnd[0]".to_string())?;
    let w: GuiMainWindow = w
        .downcast()
        .ok_or_else(|| anyhow!("wnd[0] is not a GuiMainWindow"))?;
    w.send_v_key(0)?;
    Ok(())
}

/// Log the new session in. A rejected logon is an error and is NEVER retried (lockout risk);
/// when SSO already logged in (no logon screen) nothing is typed.
fn login_new_session(session: &GuiSession, cfg: &NewConnConfig, creds: &Creds) -> Result<()> {
    let (user, pass) = (creds.user.as_str(), creds.pass.as_str());
    let deadline = Instant::now() + Duration::from_secs(cfg.login_timeout_secs);
    // wait for either the logon screen or a logged-in screen
    loop {
        if logon_screen(session) {
            break;
        }
        let tcode = session
            .info()
            .and_then(|i| i.transaction())
            .unwrap_or_default();
        if !tcode.is_empty() && !tcode.contains("S000") {
            println!("No logon screen (already logged in, transaction {tcode})");
            return Ok(());
        }
        if Instant::now() > deadline {
            bail!(
                "--new-conn=logon: neither the logon screen nor a main screen appeared within {} s",
                cfg.login_timeout_secs
            );
        }
        thread::sleep(Duration::from_millis(500));
    }

    // client / language only when configured; otherwise SAP's prefilled values stay
    if let Some(c) = &cfg.client {
        let _ = set_text(session, "wnd[0]/usr/txtRSYST-MANDT", c);
    }
    if let Some(l) = &cfg.language {
        let _ = set_text(session, "wnd[0]/usr/txtRSYST-LANGU", l);
    }
    set_text(session, "wnd[0]/usr/txtRSYST-BNAME", user)?;
    set_text(session, "wnd[0]/usr/pwdRSYST-BCODE", pass)?;
    println!("Logging in as {user} ...");
    press_enter(session)?;

    let started = Instant::now();
    let mut seen_popup = false;
    loop {
        thread::sleep(Duration::from_millis(500));
        if session.find_by_id("wnd[1]".to_string()).is_ok() {
            handle_popup(session, &mut seen_popup)?;
        } else if !logon_screen(session) {
            println!("Logged in.");
            return Ok(());
        } else if started.elapsed() > Duration::from_millis(2500) {
            let msg = status_text(session);
            if !msg.is_empty() {
                let hint = match &creds.files {
                    Some((f, k)) => format!(
                        "If the saved password is wrong, delete {} and {} and run again to \
                         enter new credentials",
                        f.display(),
                        k.display()
                    ),
                    None => "Run again and enter the right password".to_string(),
                };
                bail!(
                    "--new-conn=logon: SAP rejected the logon: {msg}. Not retried (account \
                     lockout risk). {hint}"
                );
            }
        }
        if Instant::now() > deadline + Duration::from_secs(cfg.login_timeout_secs) {
            bail!("--new-conn=logon: the logon did not finish in time");
        }
    }
}

/// SSO: SAP logs the user in itself, so nothing is typed. Waits for a logged-in screen; the
/// multiple-logon popup is answered, any other popup (e.g. a notice about earlier failed logon
/// attempts) is logged and confirmed with Enter. A logon screen that stays means SSO did not
/// work: an error, nothing is typed into it.
fn wait_for_sso_login(session: &GuiSession, cfg: &NewConnConfig) -> Result<()> {
    let deadline = Instant::now() + Duration::from_secs(cfg.login_timeout_secs);
    let mut seen_popup = false;
    loop {
        if session.find_by_id("wnd[1]".to_string()).is_ok() {
            handle_popup(session, &mut seen_popup)?;
            // not the multiple-logon popup: a notice, confirm it
            let multi = session
                .find_by_id("wnd[1]/usr/radMULTI_LOGON_OPT2".to_string())
                .is_ok();
            if !multi {
                if let Ok(w) = session.find_by_id("wnd[1]".to_string()) {
                    if let Some(w) = w.downcast::<GuiModalWindow>() {
                        println!("SSO logon: confirming a notice popup");
                        let _ = w.send_v_key(0);
                    }
                }
            }
        } else if !logon_screen(session) {
            let tcode = session
                .info()
                .and_then(|i| i.transaction())
                .unwrap_or_default();
            let has_command_field = session
                .find_by_id("wnd[0]/tbar[0]/okcd".to_string())
                .is_ok();
            if has_command_field || (!tcode.is_empty() && !tcode.contains("S000")) {
                println!("Logged in through SSO (transaction '{tcode}').");
                return Ok(());
            }
        }
        if Instant::now() > deadline {
            if logon_screen(session) {
                bail!(
                    "--new-conn=sso: SAP still shows the logon screen after {} s, so SSO did not \
                     log in (use --new-conn=logon with a saved login instead)",
                    cfg.login_timeout_secs
                );
            }
            bail!(
                "--new-conn=sso: no logged-in screen within {} s",
                cfg.login_timeout_secs
            );
        }
        thread::sleep(Duration::from_millis(500));
    }
}

/// A popup during logon. Only the multiple-logon popup is answered; its texts and control ids
/// are logged once so a failure is diagnosable. UNVERIFIED: the radio id comes from memory.
fn handle_popup(session: &GuiSession, seen: &mut bool) -> Result<()> {
    if !*seen {
        *seen = true;
        let title = session
            .find_by_id("wnd[1]".to_string())
            .ok()
            .and_then(|c| c.downcast::<GuiModalWindow>())
            .and_then(|w| w.text().ok())
            .unwrap_or_default();
        println!("Logon popup: title '{title}'");
        if let Ok(usr) = session.find_by_id("wnd[1]/usr".to_string()) {
            if let Some(area) = usr.downcast::<GuiUserArea>() {
                if let Ok(ids) = GuiContainerExt::children(&area)
                    .map_err(anyhow::Error::from)
                    .and_then(|c| ids_of(&c))
                {
                    for id in ids {
                        println!("  popup control: {id}");
                    }
                }
            }
        }
    }
    if let Ok(r) = session.find_by_id("wnd[1]/usr/radMULTI_LOGON_OPT2".to_string()) {
        if let Some(rb) = r.downcast::<GuiRadioButton>() {
            println!("Multiple-logon popup: continue without ending other logons");
            rb.select()?;
            if let Ok(w) = session.find_by_id("wnd[1]".to_string()) {
                if let Some(w) = w.downcast::<GuiModalWindow>() {
                    w.send_v_key(0)?;
                }
            }
        }
    }
    Ok(())
}

// ---------------------------------------------------------------- closing

/// Close what this process created, if anything (idempotent, best effort, never panics).
/// Uses its own COM objects, so it works from any thread after the run's objects are gone.
pub fn close_created() {
    let Some(created) = CREATED.lock().ok().and_then(|mut g| g.take()) else {
        return;
    };
    let (what, id) = match &created {
        Created::Window(id) => ("window", id.clone()),
        Created::Connection(id) => ("connection", id.clone()),
    };
    let r = (|| -> Result<()> {
        let com = SAPComInstance::new()?;
        let wrapper = com.sap_wrapper()?;
        let engine = wrapper.scripting_engine()?;
        match &created {
            Created::Window(id) => {
                let connection = crate::app::get_or_create_connection(&engine)?;
                connection.close_session(id.clone())?;
            }
            Created::Connection(id) => {
                let comp = GuiContainerExt::find_by_id(&engine, id.clone())?;
                let c: GuiConnection = comp
                    .downcast()
                    .ok_or_else(|| anyhow!("{id} is not a GuiConnection"))?;
                c.close_connection()?;
            }
        }
        Ok(())
    })();
    match r {
        Ok(()) => println!("Closed the new SAP {what} {id}"),
        Err(e) => eprintln!("could not close the new SAP {what} {id}: {e:#}"),
    }
}

/// Ctrl-C (or closing the console window) in a plain console: close the SAP window / connection
/// this process created, then end with 130. Not used in the full-screen shell (raw mode makes
/// Ctrl-C a key, handled in `shell/runner.rs`). Only installed with `--new-conn`.
pub fn install_ctrl_c_cleanup() {
    let r = crate::new_conn_win32::on_console_ctrl(|_| {
        eprintln!("Aborted (Ctrl-C): closing what this run opened in SAP...");
        close_created();
        std::process::exit(130);
    });
    if let Err(e) = r {
        eprintln!("Warning: Ctrl-C will not close the new SAP session: {e:#}");
    }
}

/// Closes what was created when dropped (error return, panic unwinding, normal end).
pub struct CloseOnDrop;

impl Drop for CloseOnDrop {
    fn drop(&mut self) {
        close_created();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn picks_the_single_new_id() {
        let before = v(&["/app/con[0]/ses[0]", "/app/con[0]/ses[1]"]);
        let after = v(&[
            "/app/con[0]/ses[0]",
            "/app/con[0]/ses[1]",
            "/app/con[0]/ses[2]",
        ]);
        assert_eq!(
            pick_new_id(&before, &after).unwrap().as_deref(),
            Some("/app/con[0]/ses[2]")
        );
    }

    #[test]
    fn new_connection_ids_are_diffed_the_same_way() {
        let before = v(&["/app/con[0]"]);
        assert_eq!(pick_new_id(&before, &before).unwrap(), None);
        assert_eq!(
            pick_new_id(&before, &v(&["/app/con[0]", "/app/con[1]"]))
                .unwrap()
                .as_deref(),
            Some("/app/con[1]")
        );
        assert!(pick_new_id(&before, &v(&["/app/con[0]", "/app/con[1]", "/app/con[2]"])).is_err());
    }

    #[test]
    fn nothing_new_is_not_yet() {
        let before = v(&["/app/con[0]/ses[0]"]);
        assert_eq!(pick_new_id(&before, &before).unwrap(), None);
        assert_eq!(pick_new_id(&before, &[]).unwrap(), None);
    }

    #[test]
    fn tags_tell_the_connections_apart() {
        assert_eq!(tag_for_id("/app/con[0]/ses[3]"), "s3");
        assert_eq!(tag_for_id("/app/con[1]/ses[0]"), "c1s0");
        assert_eq!(tag_for_id("/app/con[12]"), "c12");
        assert_eq!(tag_for_id("weird id"), "weirdid");
    }
}
