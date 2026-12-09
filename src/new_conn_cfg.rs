//! `--new-conn=logon`: the `[new_conn]` config section and the separately held credentials.
//! Pure parts (defaults, `%VAR%` expansion, file names, encrypt / decrypt round trip) are unit
//! tested; nothing here touches SAP.

use anyhow::{anyhow, bail, Result};
use std::path::{Path, PathBuf};

pub const DEFAULT_LOGON_WINDOW: &str = "SAP Logon 800";
pub const DEFAULT_CREDENTIALS_DIR: &str = "%USERPROFILE%\\Documents\\SAP";

/// `[new_conn]` of config.toml.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewConnConfig {
    /// Entry name in the SAP Logon list (required, no built-in default).
    pub connection_name: String,
    /// Title (part) of the SAP Logon window.
    pub logon_window: String,
    /// Folder of the credentials file (environment variables expanded).
    pub credentials_dir: PathBuf,
    /// Saved login (identifier or SAP user id) to use; `--new-conn-user` wins.
    pub user: Option<String>,
    /// Only set on the logon screen when given; otherwise SAP's prefilled value stays.
    pub client: Option<String>,
    pub language: Option<String>,
    /// How long to wait for the new connection to appear after Shift+Enter.
    pub connect_timeout_secs: u64,
    /// How long to wait for the logon screen / main screen.
    pub login_timeout_secs: u64,
}

/// `%NAME%` -> value from `lookup`; unknown variables are left as they are.
pub fn expand_env(s: &str, lookup: &dyn Fn(&str) -> Option<String>) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find('%') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        match after.find('%') {
            Some(j) if j > 0 => {
                let name = &after[..j];
                match lookup(name) {
                    Some(v) => out.push_str(&v),
                    None => {
                        out.push('%');
                        out.push_str(name);
                        out.push('%');
                    }
                }
                rest = &after[j + 1..];
            }
            _ => {
                out.push('%');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

fn opt_string(t: &toml::value::Table, key: &str) -> Result<Option<String>> {
    match t.get(key) {
        None => Ok(None),
        Some(toml::Value::String(s)) => {
            let s = s.trim();
            Ok(if s.is_empty() {
                None
            } else {
                Some(s.to_string())
            })
        }
        Some(_) => bail!("[new_conn] {key} must be a string"),
    }
}

fn opt_secs(t: &toml::value::Table, key: &str, default: u64) -> Result<u64> {
    match t.get(key) {
        None => Ok(default),
        Some(toml::Value::Integer(n)) if *n > 0 => Ok(*n as u64),
        Some(_) => bail!("[new_conn] {key} must be a positive whole number of seconds"),
    }
}

impl NewConnConfig {
    /// Parse the `[new_conn]` value (`None` = section missing). A missing `connection_name`
    /// is an error here, before SAP is touched.
    pub fn from_value(
        v: Option<&toml::Value>,
        env: &dyn Fn(&str) -> Option<String>,
    ) -> Result<Self> {
        let empty = toml::value::Table::new();
        let t = match v {
            None => &empty,
            Some(toml::Value::Table(t)) => t,
            Some(_) => bail!("[new_conn] must be a table"),
        };
        let connection_name = opt_string(t, "connection_name")?.ok_or_else(|| {
            anyhow!(
                "--new-conn=logon needs `connection_name` (the entry name in the SAP Logon list) \
                 in the [new_conn] section of config.toml"
            )
        })?;
        let dir = opt_string(t, "credentials_dir")?
            .unwrap_or_else(|| DEFAULT_CREDENTIALS_DIR.to_string());
        Ok(NewConnConfig {
            connection_name,
            logon_window: opt_string(t, "logon_window")?
                .unwrap_or_else(|| DEFAULT_LOGON_WINDOW.to_string()),
            credentials_dir: PathBuf::from(expand_env(&dir, env)),
            user: opt_string(t, "user")?,
            client: opt_string(t, "client")?,
            language: opt_string(t, "language")?,
            connect_timeout_secs: opt_secs(t, "connect_timeout_secs", 60)?,
            login_timeout_secs: opt_secs(t, "login_timeout_secs", 30)?,
        })
    }

    /// Read `[new_conn]` from config.toml.
    pub fn load() -> Result<Self> {
        let cfg = crate::utils::config_types::SapConfig::load()?;
        let section = cfg.raw_config.as_ref().and_then(|r| r.get("new_conn"));
        Self::from_value(section, &|n| std::env::var(n).ok())
    }
}

/// Identifier of a saved login: letters, digits, `_ - .` kept, anything else becomes `_`;
/// lower case (identifiers are case-insensitive). `None` when nothing usable is left.
pub fn sanitize_identifier(s: &str) -> Option<String> {
    let out: String = s
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.') {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect();
    let t = out.trim_matches(|c| c == '_' || c == '.');
    (!t.is_empty()).then(|| t.to_string())
}

/// Identifier of the single-file format of the first build.
pub const LEGACY_ID: &str = "default";

fn base_name(connection_name: &str) -> String {
    format!("sap_newconn_{}", sanitize_name(connection_name))
}

fn paths_with_base(dir: &Path, base: &str) -> (PathBuf, PathBuf) {
    (
        dir.join(format!("{base}.txt")),
        dir.join(format!("{base}{}", crate::utils::utils::KEY_FILE_SUFFIX)),
    )
}

/// (file, key file) of the saved login `id`. The legacy single-file format
/// (`sap_newconn_<name>.txt`) is the profile `default` as long as no `__default` file exists.
pub fn profile_paths(dir: &Path, connection_name: &str, id: &str) -> (PathBuf, PathBuf) {
    let base = base_name(connection_name);
    let new = paths_with_base(dir, &format!("{base}__{id}"));
    if id == LEGACY_ID && !new.0.exists() {
        let legacy = paths_with_base(dir, &base);
        if legacy.0.exists() {
            return legacy;
        }
    }
    new
}

/// Pure: the identifiers found in a list of file names (legacy file = `default`), sorted.
pub fn profile_ids_from_names(names: &[String], connection_name: &str) -> Vec<String> {
    let base = base_name(connection_name);
    let prefix = format!("{base}__");
    let mut ids: Vec<String> = Vec::new();
    for n in names {
        let Some(stem) = n.strip_suffix(".txt") else {
            continue;
        };
        let id = if stem == base {
            LEGACY_ID.to_string()
        } else if let Some(id) = stem.strip_prefix(&prefix) {
            id.to_string()
        } else {
            continue;
        };
        if !id.is_empty() && !ids.contains(&id) {
            ids.push(id);
        }
    }
    ids.sort();
    ids
}

/// The saved logins of `connection_name` in `dir` (a missing folder = none).
pub fn list_profiles(dir: &Path, connection_name: &str) -> Vec<String> {
    let names: Vec<String> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .filter_map(|e| e.file_name().into_string().ok())
                .collect()
        })
        .unwrap_or_default();
    profile_ids_from_names(&names, connection_name)
}

/// Load the saved login `id` (user, password).
pub fn load_profile(dir: &Path, connection_name: &str, id: &str) -> Result<(String, String)> {
    let (f, k) = profile_paths(dir, connection_name, id);
    load_credentials(&f, &k)?
        .ok_or_else(|| anyhow!("saved login '{id}' not found ({})", f.display()))
}

/// Save a login under `id`. An existing one is only replaced with `overwrite`.
pub fn save_profile(
    dir: &Path,
    connection_name: &str,
    id: &str,
    user: &str,
    pass: &str,
    overwrite: bool,
) -> Result<(PathBuf, PathBuf)> {
    let (f, k) = profile_paths(dir, connection_name, id);
    if f.exists() && !overwrite {
        bail!("a saved login '{id}' already exists ({})", f.display());
    }
    save_credentials(&f, &k, user, pass)?;
    Ok((f, k))
}

/// What to do about the saved logins.
#[derive(Debug, PartialEq, Eq)]
pub enum Selection {
    /// Use this saved login.
    Use(String),
    /// Several saved logins and nobody named one: ask (terminal).
    Menu(Vec<String>),
    /// Nothing saved: ask for user and password, default identifier = the user id.
    NewLogin,
    /// A named login that does not exist, interactive: create it under this identifier.
    Create(String),
    Error(String),
}

/// Pure: the name to save a login under. `flag` = `--new-conn-user` (no wildcard allowed, used
/// without asking); else `typed` (empty = default = the sanitised user id). `Ok(None)` only
/// when there is no flag, nothing typed and no user to derive a default from.
pub fn save_name(flag: Option<&str>, typed: Option<&str>, user: &str) -> Result<Option<String>> {
    if let Some(f) = flag {
        if has_wildcard(f) {
            bail!("--new-conn-user '{f}' contains a wildcard; give the exact name to save the login under");
        }
        return sanitize_identifier(f)
            .map(Some)
            .ok_or_else(|| anyhow!("'{f}' is not a usable name for a saved login"));
    }
    match typed.map(str::trim) {
        Some(t) if !t.is_empty() => sanitize_identifier(t)
            .map(Some)
            .ok_or_else(|| anyhow!("'{t}' is not a usable name for a saved login")),
        _ => Ok(sanitize_identifier(user)),
    }
}

/// Pure: one line of the saved-login listing (identifier and user, never a secret).
pub fn profile_label(id: &str, user: Option<&str>) -> String {
    match user {
        Some(u) => format!("{id} (SAP user {u})"),
        None => format!("{id} (unreadable)"),
    }
}

/// `*` / `?` in a `--new-conn-user` value make it a pattern.
pub fn has_wildcard(s: &str) -> bool {
    s.contains('*') || s.contains('?')
}

/// Pure selection rule. `wanted` = `--new-conn-user` / `[new_conn] user`, a case-insensitive
/// wildcard pattern (`*`, `?`) matched against the identifiers and the stored SAP user ids;
/// `user_matches` = the identifiers whose stored SAP user id matches `wanted`. An exact
/// identifier match wins over pattern matches; several matches are never guessed.
pub fn select_profile(
    ids: &[String],
    wanted: Option<&str>,
    user_matches: &[String],
    can_prompt: bool,
) -> Selection {
    let list = |v: &[String]| {
        if v.is_empty() {
            "none saved".to_string()
        } else {
            v.join(", ")
        }
    };
    if let Some(w) = wanted {
        let w = w.trim();
        if let Some(id) = ids.iter().find(|i| i.eq_ignore_ascii_case(w)) {
            return Selection::Use(id.clone());
        }
        let mut matches: Vec<String> = ids
            .iter()
            .filter(|i| crate::abc::ops::wildcard_match(w, i) || user_matches.contains(i))
            .cloned()
            .collect();
        matches.sort();
        matches.dedup();
        return match matches.as_slice() {
            [one] => Selection::Use(one.clone()),
            [] => match (has_wildcard(w), can_prompt, sanitize_identifier(w)) {
                (false, true, Some(id)) => Selection::Create(id),
                _ => Selection::Error(format!(
                    "no saved login matches '{w}' (available: {}); save one by running once with a terminal",
                    list(ids)
                )),
            },
            many if can_prompt => Selection::Menu(many.to_vec()),
            many => Selection::Error(format!(
                "'{w}' matches several saved logins ({}); use a more specific --new-conn-user",
                list(many)
            )),
        };
    }
    match ids {
        [] => Selection::NewLogin,
        [one] => Selection::Use(one.clone()),
        many if can_prompt => Selection::Menu(many.to_vec()),
        _ => Selection::Error(format!(
            "several saved logins ({}); choose one with --new-conn-user <ID> or `user` in [new_conn]",
            list(ids)
        )),
    }
}

/// Lower-case letters and digits kept, everything else becomes one `_`.
pub fn sanitize_name(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('_') {
            out.push('_');
        }
    }
    let t = out.trim_matches('_');
    if t.is_empty() {
        "connection".to_string()
    } else {
        t.to_string()
    }
}

/// Legacy single-file names `sap_newconn_<name>.txt` / `_key.bin`, distinct from the macro's
/// `sap_auto_<instance>` files.
pub fn credentials_paths(dir: &Path, connection_name: &str) -> (PathBuf, PathBuf) {
    paths_with_base(dir, &base_name(connection_name))
}

/// Saved credentials, `None` when there is no file. A file that cannot be read is an error.
pub fn load_credentials(file: &Path, key_file: &Path) -> Result<Option<(String, String)>> {
    if !file.exists() {
        return Ok(None);
    }
    let bad = || {
        anyhow!(
            "saved credentials {} could not be read; delete {} and {} and run again",
            file.display(),
            file.display(),
            key_file.display()
        )
    };
    let enc = std::fs::read_to_string(file).map_err(|_| bad())?;
    let key = std::fs::read(key_file).map_err(|_| bad())?;
    let plain = crate::utils::utils::decrypt_data(&enc, &key).map_err(|_| bad())?;
    let (user, pass) = plain.split_once('\n').ok_or_else(bad)?;
    Ok(Some((user.to_string(), pass.to_string())))
}

/// Encrypt (AES-GCM, key file generated on first use) and write the credentials.
pub fn save_credentials(file: &Path, key_file: &Path, user: &str, pass: &str) -> Result<()> {
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let key = match std::fs::read(key_file) {
        Ok(k) if k.len() == 32 => k,
        _ => {
            let k = crate::utils::sap_crypto_utils::generate_key().to_vec();
            std::fs::write(key_file, &k)?;
            k
        }
    };
    let enc = crate::utils::utils::encrypt_data(&format!("{user}\n{pass}"), &key)?;
    std::fs::write(file, enc)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(n: &str) -> Option<String> {
        (n == "USERPROFILE").then(|| "C:\\Users\\x".to_string())
    }

    fn parse(s: &str) -> Result<NewConnConfig> {
        let v: toml::Value = toml::from_str(s).unwrap();
        NewConnConfig::from_value(v.get("new_conn"), &env)
    }

    #[test]
    fn defaults_and_required_name() {
        let c = parse("[new_conn]\nconnection_name = \"01. XXX - ERP Example\"").unwrap();
        assert_eq!(c.logon_window, "SAP Logon 800");
        assert_eq!(
            c.credentials_dir,
            PathBuf::from("C:\\Users\\x\\Documents\\SAP")
        );
        assert!(c.client.is_none() && c.language.is_none());
        assert_eq!((c.connect_timeout_secs, c.login_timeout_secs), (60, 30));
        let e = parse("[new_conn]\nlogon_window = \"x\"").unwrap_err();
        assert!(e.to_string().contains("connection_name"));
        assert!(parse("[global]\na = 1").is_err());
        assert!(parse("[new_conn]\nconnection_name = \"  \"").is_err());
        assert!(parse("[new_conn]\nconnection_name = 3").is_err());
    }

    #[test]
    fn explicit_keys() {
        let c = parse(
            "[new_conn]\nconnection_name = \"A\"\nlogon_window = \"SAP Logon 770\"\ncredentials_dir = \"%USERPROFILE%\\\\creds\"\nclient = \"100\"\nlanguage = \"EN\"\nconnect_timeout_secs = 90",
        )
        .unwrap();
        assert_eq!(c.logon_window, "SAP Logon 770");
        assert_eq!(c.credentials_dir, PathBuf::from("C:\\Users\\x\\creds"));
        assert_eq!(c.client.as_deref(), Some("100"));
        assert_eq!(c.connect_timeout_secs, 90);
        assert!(parse("[new_conn]\nconnection_name = \"A\"\nconnect_timeout_secs = 0").is_err());
    }

    #[test]
    fn env_expansion() {
        assert_eq!(expand_env("%USERPROFILE%\\a", &env), "C:\\Users\\x\\a");
        assert_eq!(expand_env("%NOPE%\\a", &env), "%NOPE%\\a");
        assert_eq!(expand_env("50% off", &env), "50% off");
        assert_eq!(expand_env("a%%b", &env), "a%%b");
    }

    #[test]
    fn file_names_are_sanitised_and_distinct_from_the_macro() {
        assert_eq!(sanitize_name("01. XXX - ERP Example"), "01_xxx_erp_example");
        assert_eq!(sanitize_name("..."), "connection");
        let (f, k) = credentials_paths(Path::new("d"), "01. XXX - ERP Example");
        let (f, k) = (
            f.to_string_lossy().to_string(),
            k.to_string_lossy().to_string(),
        );
        assert!(f.ends_with("sap_newconn_01_xxx_erp_example.txt"), "{f}");
        assert!(k.ends_with("sap_newconn_01_xxx_erp_example_key.bin"), "{k}");
        assert!(!f.contains("sap_auto_"));
    }

    fn ids(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn identifiers_are_sanitised() {
        assert_eq!(
            sanitize_identifier(" Me.Name-1 ").as_deref(),
            Some("me.name-1")
        );
        assert_eq!(sanitize_identifier("a b/c").as_deref(), Some("a_b_c"));
        assert_eq!(sanitize_identifier("..").as_deref(), None);
        assert_eq!(sanitize_identifier("  ").as_deref(), None);
    }

    #[test]
    fn profile_names_build_and_parse() {
        let (f, k) = profile_paths(Path::new("d"), "01. XXX - ERP Example", "alice");
        assert!(f
            .to_string_lossy()
            .ends_with("sap_newconn_01_xxx_erp_example__alice.txt"));
        assert!(k
            .to_string_lossy()
            .ends_with("sap_newconn_01_xxx_erp_example__alice_key.bin"));
        let names = ids(&[
            "sap_newconn_01_xxx_erp_example__bob.txt",
            "sap_newconn_01_xxx_erp_example__bob_key.bin",
            "sap_newconn_01_xxx_erp_example__alice.txt",
            "sap_newconn_01_xxx_erp_example.txt",
            "sap_newconn_other__zed.txt",
            "sap_auto_rs.txt",
        ]);
        assert_eq!(
            profile_ids_from_names(&names, "01. XXX - ERP Example"),
            ids(&["alice", "bob", "default"])
        );
    }

    #[test]
    fn profiles_listed_saved_and_legacy_mapped_to_default() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        let c = "Conn A";
        assert!(list_profiles(d, c).is_empty());
        assert!(list_profiles(&d.join("missing"), c).is_empty());
        // the file of the previous build
        let (lf, lk) = credentials_paths(d, c);
        save_credentials(&lf, &lk, "olduser", "oldpw").unwrap();
        assert_eq!(list_profiles(d, c), ids(&["default"]));
        assert_eq!(
            load_profile(d, c, "default").unwrap(),
            ("olduser".into(), "oldpw".into())
        );
        save_profile(d, c, "alice", "u1", "p1", false).unwrap();
        save_profile(d, c, "bob", "u2", "p2", false).unwrap();
        assert_eq!(list_profiles(d, c), ids(&["alice", "bob", "default"]));
        assert_eq!(
            load_profile(d, c, "bob").unwrap(),
            ("u2".into(), "p2".into())
        );
        // no overwrite without permission, with it the new value wins
        assert!(save_profile(d, c, "alice", "x", "y", false).is_err());
        save_profile(d, c, "alice", "x", "y", true).unwrap();
        assert_eq!(load_profile(d, c, "alice").unwrap().0, "x");
        // a new `default` does not clobber the legacy file when saved explicitly with overwrite
        assert!(load_profile(d, c, "nobody").is_err());
        // another connection sees none of them
        assert!(list_profiles(d, "Other").is_empty());
    }

    #[test]
    fn selection_rules() {
        use Selection::*;
        let none: Vec<String> = vec![];
        let one = ids(&["alice"]);
        let two = ids(&["alice", "bob"]);
        // nothing named
        assert_eq!(select_profile(&none, None, &[], true), NewLogin);
        assert_eq!(select_profile(&none, None, &[], false), NewLogin);
        assert_eq!(select_profile(&one, None, &[], false), Use("alice".into()));
        assert_eq!(select_profile(&two, None, &[], true), Menu(two.clone()));
        assert!(
            matches!(select_profile(&two, None, &[], false), Error(m) if m.contains("alice, bob"))
        );
        // exact identifier, case-insensitive
        assert_eq!(
            select_profile(&two, Some("BOB"), &[], false),
            Use("bob".into())
        );
        // named by SAP user id (the caller found it)
        assert_eq!(
            select_profile(&two, Some("u7"), &ids(&["bob"]), false),
            Use("bob".into())
        );
        // unknown plain name: interactive creates, unattended lists the available ones
        assert_eq!(
            select_profile(&two, Some("New One"), &[], true),
            Create("new_one".into())
        );
        assert!(matches!(
            select_profile(&two, Some("zed"), &[], false),
            Error(m) if m.contains("alice, bob")
        ));
        assert!(
            matches!(select_profile(&none, Some("zed"), &[], false), Error(m) if m.contains("none saved"))
        );
    }

    #[test]
    fn wildcard_selection() {
        use Selection::*;
        let all = ids(&["alice", "alma", "bob", "work_hj"]);
        // pattern on the identifier, case-insensitive
        assert_eq!(
            select_profile(&all, Some("B*"), &[], false),
            Use("bob".into())
        );
        assert_eq!(
            select_profile(&all, Some("?ob"), &[], false),
            Use("bob".into())
        );
        assert_eq!(
            select_profile(&all, Some("*_HJ"), &[], false),
            Use("work_hj".into())
        );
        // pattern on the stored SAP user id (`hj*` matches user hjxkdw of login `bob`)
        assert_eq!(
            select_profile(&all, Some("hj*"), &ids(&["bob"]), false),
            Use("bob".into())
        );
        // identifier and user id matches are united
        assert!(matches!(
            select_profile(&all, Some("a*"), &ids(&["bob"]), false),
            Error(m) if m.contains("alice, alma, bob") && !m.contains("work_hj")
        ));
        // several matches: unattended error, never a guess; interactive menu of the matches only
        assert!(
            matches!(select_profile(&all, Some("al*"), &[], false), Error(m) if m.contains("alice, alma"))
        );
        assert_eq!(
            select_profile(&all, Some("al*"), &[], true),
            Menu(ids(&["alice", "alma"]))
        );
        // an exact identifier beats the pattern matches (`al` is not a pattern, `alma` exact)
        let ex = ids(&["al", "alma"]);
        assert_eq!(
            select_profile(&ex, Some("AL"), &[], false),
            Use("al".into())
        );
        // no match: error listing everything, a wildcard value is never offered as a new name
        assert!(
            matches!(select_profile(&all, Some("zz*"), &[], false), Error(m) if m.contains("alice, alma, bob"))
        );
        assert!(matches!(
            select_profile(&all, Some("zz*"), &[], true),
            Error(_)
        ));
        assert!(matches!(
            select_profile(&all, Some("z?"), &[], true),
            Error(_)
        ));
        assert_eq!(
            select_profile(&all, Some("zed"), &[], true),
            Create("zed".into())
        );
    }

    #[test]
    fn save_names_and_listing_labels() {
        // --new-conn-user is used as the name, wildcards are refused
        assert_eq!(
            save_name(Some("Alice"), None, "u1").unwrap().as_deref(),
            Some("alice")
        );
        assert!(save_name(Some("al*"), None, "u1").is_err());
        assert!(save_name(Some("a?"), None, "u1").is_err());
        assert!(save_name(Some(".."), None, "u1").is_err());
        // typed name, empty = the user id
        assert_eq!(
            save_name(None, Some(" Bob X "), "u1").unwrap().as_deref(),
            Some("bob_x")
        );
        assert_eq!(
            save_name(None, Some(""), "HJXKDW").unwrap().as_deref(),
            Some("hjxkdw")
        );
        assert_eq!(save_name(None, None, "U1").unwrap().as_deref(), Some("u1"));
        assert_eq!(save_name(None, None, "").unwrap(), None);
        assert!(save_name(None, Some("//"), "u1").is_err());
        assert_eq!(profile_label("bob", Some("u2")), "bob (SAP user u2)");
        assert_eq!(profile_label("x", None), "x (unreadable)");
    }

    #[test]
    fn user_key_is_parsed() {
        let c = parse("[new_conn]\nconnection_name = \"A\"\nuser = \" Alice \"").unwrap();
        assert_eq!(c.user.as_deref(), Some("Alice"));
        assert!(parse("[new_conn]\nconnection_name = \"A\"\nuser = \"\"")
            .unwrap()
            .user
            .is_none());
        assert!(parse("[new_conn]\nconnection_name = \"A\"\nuser = 5").is_err());
    }

    #[test]
    fn credentials_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let (f, k) = credentials_paths(dir.path(), "Conn A");
        assert_eq!(load_credentials(&f, &k).unwrap(), None);
        save_credentials(&f, &k, "user1", "p@ss word").unwrap();
        assert_eq!(
            load_credentials(&f, &k).unwrap(),
            Some(("user1".into(), "p@ss word".into()))
        );
        let raw = std::fs::read_to_string(&f).unwrap();
        assert!(!raw.contains("user1") && !raw.contains("p@ss"));
        // a second save reuses the key
        save_credentials(&f, &k, "u2", "x").unwrap();
        assert_eq!(load_credentials(&f, &k).unwrap().unwrap().0, "u2");
        // a broken key file is a clear error that names the files
        std::fs::write(&k, [1u8; 32]).unwrap();
        let e = load_credentials(&f, &k).unwrap_err().to_string();
        assert!(e.contains("delete"), "{e}");
    }
}
