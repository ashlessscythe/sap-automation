//! `--run-plan <NAME>`: the meta run. A `[plan.<NAME>]` section of config.toml lists jobs (one
//! saved SAP login each); the jobs run in parallel, the steps of a job one after another. Every
//! step is one child process of this same exe (`--rname ... --new-conn=logon --new-conn-user
//! <login>`), so each step logs on, runs and closes its own SAP connection. The machine-wide
//! logon lock (`new_conn_win32::LogonLock`) lets the jobs start together.
//!
//! ```toml
//! [plan.weekly]
//! output_format = "xlsx"                 # plan default, a job or a step may override it
//! jobs = [
//!   { user = "a*", steps = [ { rname = "xdock,misc,toyota", loop = true, merge = true } ] },
//!   { user = "b*", out_suffix = "cs", stop_on_error = false, steps = [
//!       { rname = "xdock,misc,toyota", loop = true, merge = true },
//!       { rname = "add_del" },
//!   ] },
//! ]
//! ```
//!
//! Inherited options (`out_suffix`, `out_folder`, `output_format`, `skip_existing`): step > job > plan >
//! `--output-format` of the `--run-plan` command. Pure parts (parsing, inheritance, argument
//! building, job selection, the scheduler over a `StepRunner` seam) are unit tested; nothing
//! here touches SAP itself.

use anyhow::{anyhow, bail, Result};
use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::time::Instant;

static CANCELLED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Ctrl-C was pressed in the launcher: no new step starts.
pub fn cancelled() -> bool {
    CANCELLED.load(std::sync::atomic::Ordering::SeqCst)
}

fn request_cancel() {
    CANCELLED.store(true, std::sync::atomic::Ordering::SeqCst);
}

/// How long a step gets to close its SAP connection after Ctrl-C before it is killed.
const CANCEL_GRACE: std::time::Duration = std::time::Duration::from_secs(45);

/// Options a plan, a job and a step may all set; the closest level wins.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Inherit {
    pub out_suffix: Option<String>,
    /// Top-level report folder instead of the report's own (`--out-folder`).
    pub out_folder: Option<String>,
    pub output_format: Option<String>,
    pub skip_existing: Option<bool>,
    /// `--open-output`: only from the command line (never a config key), passed to every step.
    pub open_output: Option<bool>,
}

impl Inherit {
    /// `self` wins, `base` fills the gaps.
    fn over(&self, base: &Inherit) -> Inherit {
        Inherit {
            out_suffix: self.out_suffix.clone().or_else(|| base.out_suffix.clone()),
            out_folder: self.out_folder.clone().or_else(|| base.out_folder.clone()),
            output_format: self
                .output_format
                .clone()
                .or_else(|| base.output_format.clone()),
            skip_existing: self.skip_existing.or(base.skip_existing),
            open_output: self.open_output.or(base.open_output),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    pub rnames: Vec<String>,
    pub looped: bool,
    pub merge: bool,
    pub opts: Inherit,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Job {
    /// Saved login: identifier, SAP user id or a wildcard pattern (`--new-conn-user`).
    pub user: String,
    /// `--new-conn=sso` instead of a saved login (`user` is then the label `sso`).
    pub sso: bool,
    pub stop_on_error: bool,
    pub opts: Inherit,
    pub steps: Vec<Step>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub name: String,
    pub opts: Inherit,
    pub jobs: Vec<Job>,
}

const PLAN_KEYS: &[&str] = &[
    "out_suffix",
    "out_folder",
    "output_format",
    "skip_existing",
    "jobs",
];
const JOB_KEYS: &[&str] = &[
    "user",
    "sso",
    "stop_on_error",
    "out_suffix",
    "out_folder",
    "output_format",
    "skip_existing",
    "steps",
];
const STEP_KEYS: &[&str] = &[
    "rname",
    "loop",
    "merge",
    "out_suffix",
    "out_folder",
    "output_format",
    "skip_existing",
];

fn check_keys(t: &toml::value::Table, allowed: &[&str], what: &str) -> Result<()> {
    for k in t.keys() {
        if !allowed.contains(&k.as_str()) {
            bail!(
                "{what}: unknown key `{k}` (allowed: {})",
                allowed.join(", ")
            );
        }
    }
    Ok(())
}

fn get_bool(t: &toml::value::Table, key: &str, what: &str) -> Result<Option<bool>> {
    match t.get(key) {
        None => Ok(None),
        Some(toml::Value::Boolean(b)) => Ok(Some(*b)),
        Some(_) => bail!("{what}: `{key}` must be true or false"),
    }
}

fn get_str(t: &toml::value::Table, key: &str, what: &str) -> Result<Option<String>> {
    match t.get(key) {
        None => Ok(None),
        Some(toml::Value::String(s)) if !s.trim().is_empty() => Ok(Some(s.trim().to_string())),
        Some(_) => bail!("{what}: `{key}` must be a non-empty string"),
    }
}

fn inherit_from(t: &toml::value::Table, what: &str) -> Result<Inherit> {
    let out_suffix = get_str(t, "out_suffix", what)?;
    if let Some(s) = &out_suffix {
        check_suffix(s).map_err(|e| anyhow!("{what}: {e}"))?;
    }
    let out_folder = get_str(t, "out_folder", what)?;
    if let Some(s) = &out_folder {
        crate::abc::registry::check_folder_name(s).map_err(|e| anyhow!("{what}: {e}"))?;
    }
    let output_format = get_str(t, "output_format", what)?;
    if let Some(f) = &output_format {
        check_format(f).map_err(|e| anyhow!("{what}: {e}"))?;
    }
    Ok(Inherit {
        out_suffix,
        out_folder,
        output_format: output_format.map(|f| f.to_ascii_lowercase()),
        skip_existing: get_bool(t, "skip_existing", what)?,
        open_output: None,
    })
}

fn check_suffix(s: &str) -> Result<()> {
    if s.chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        Ok(())
    } else {
        bail!("`out_suffix` takes letters, digits, `_` and `-` only (got `{s}`)")
    }
}

fn check_format(f: &str) -> Result<()> {
    match f.to_ascii_lowercase().as_str() {
        "tsv" | "xlsx" => Ok(()),
        _ => bail!("`output_format` must be `tsv` or `xlsx` (got `{f}`)"),
    }
}

fn parse_rnames(v: &toml::Value, what: &str) -> Result<Vec<String>> {
    let raw: Vec<String> = match v {
        toml::Value::String(s) => vec![s.clone()],
        toml::Value::Array(a) => a
            .iter()
            .map(|x| {
                x.as_str()
                    .map(str::to_string)
                    .ok_or_else(|| anyhow!("{what}: `rname` entries must be strings"))
            })
            .collect::<Result<_>>()?,
        _ => bail!("{what}: `rname` must be a string (\"a,b\") or a list of strings"),
    };
    let names: Vec<String> = raw
        .iter()
        .flat_map(|s| s.split(','))
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .collect();
    if names.is_empty() {
        bail!("{what}: `rname` is empty");
    }
    for n in &names {
        crate::abc::dispatch::check_report(n).map_err(|e| anyhow!("{what}: {e}"))?;
    }
    Ok(names)
}

fn parse_step(v: &toml::Value, what: &str) -> Result<Step> {
    let t = v
        .as_table()
        .ok_or_else(|| anyhow!("{what} must be an inline table {{ rname = ... }}"))?;
    check_keys(t, STEP_KEYS, what)?;
    let rnames = parse_rnames(
        t.get("rname")
            .ok_or_else(|| anyhow!("{what}: `rname` is required"))?,
        what,
    )?;
    let looped = get_bool(t, "loop", what)?.unwrap_or(false);
    let merge = get_bool(t, "merge", what)?.unwrap_or(false);
    if merge && !looped {
        bail!("{what}: `merge = true` needs `loop = true`");
    }
    Ok(Step {
        rnames,
        looped,
        merge,
        opts: inherit_from(t, what)?,
    })
}

fn parse_job(v: &toml::Value, what: &str) -> Result<Job> {
    let t = v
        .as_table()
        .ok_or_else(|| anyhow!("{what} must be an inline table {{ user = ..., steps = [...] }}"))?;
    check_keys(t, JOB_KEYS, what)?;
    let sso = get_bool(t, "sso", what)?.unwrap_or(false);
    let user = match (get_str(t, "user", what)?, sso) {
        (Some(_), true) => bail!("{what}: `sso = true` and `user` exclude each other"),
        (Some(u), false) => u,
        (None, true) => "sso".to_string(),
        (None, false) => bail!("{what}: `user` (a saved login) or `sso = true` is required"),
    };
    let steps_v = t
        .get("steps")
        .and_then(|s| s.as_array())
        .ok_or_else(|| anyhow!("{what}: `steps` must be a list of {{ rname = ... }} tables"))?;
    if steps_v.is_empty() {
        bail!("{what}: `steps` is empty");
    }
    let steps = steps_v
        .iter()
        .enumerate()
        .map(|(i, s)| parse_step(s, &format!("{what}, step {}", i + 1)))
        .collect::<Result<Vec<_>>>()?;
    Ok(Job {
        user,
        sso,
        stop_on_error: get_bool(t, "stop_on_error", what)?.unwrap_or(false),
        opts: inherit_from(t, what)?,
        steps,
    })
}

/// Parse `[plan.<name>]` (`section` = the value under `plan`, i.e. the table of plans).
pub fn parse_plan(plans: Option<&toml::Value>, name: &str) -> Result<Plan> {
    let table = plans
        .and_then(|p| p.as_table())
        .ok_or_else(|| anyhow!("config.toml has no [plan.*] section (wanted plan `{name}`)"))?;
    let what = format!("[plan.{name}]");
    let t = table.get(name).and_then(|v| v.as_table()).ok_or_else(|| {
        let known: Vec<&str> = table.keys().map(String::as_str).collect();
        anyhow!(
            "no plan `{name}` in config.toml (known plans: {})",
            if known.is_empty() {
                "none".to_string()
            } else {
                known.join(", ")
            }
        )
    })?;
    check_keys(t, PLAN_KEYS, &what)?;
    let jobs_v = t.get("jobs").and_then(|j| j.as_array()).ok_or_else(|| {
        anyhow!("{what}: `jobs` must be a list of {{ user = ..., steps = [...] }}")
    })?;
    if jobs_v.is_empty() {
        bail!("{what}: `jobs` is empty");
    }
    let jobs = jobs_v
        .iter()
        .enumerate()
        .map(|(i, j)| parse_job(j, &format!("{what}, job {}", i + 1)))
        .collect::<Result<Vec<_>>>()?;
    Ok(Plan {
        name: name.to_string(),
        opts: inherit_from(t, &what)?,
        jobs,
    })
}

/// Indices of the jobs whose `user` matches one of the `--plan-job` patterns (case-insensitive
/// wildcards, or the 1-based job number). No patterns = every job.
pub fn select_jobs(plan: &Plan, patterns: &[String]) -> Result<Vec<usize>> {
    if patterns.is_empty() {
        return Ok((0..plan.jobs.len()).collect());
    }
    let mut out = Vec::new();
    for (i, job) in plan.jobs.iter().enumerate() {
        let hit = patterns.iter().any(|p| {
            p.trim().parse::<usize>() == Ok(i + 1)
                || crate::abc::ops::wildcard_match(p.trim(), &job.user)
        });
        if hit {
            out.push(i);
        }
    }
    if out.is_empty() {
        bail!(
            "--plan-job {} matches no job of plan `{}` (jobs: {})",
            patterns.join(","),
            plan.name,
            plan.jobs
                .iter()
                .enumerate()
                .map(|(i, j)| format!("{}={}", i + 1, j.user))
                .collect::<Vec<_>>()
                .join(", ")
        );
    }
    Ok(out)
}

/// The command-line arguments of one step's child process.
pub fn step_args(
    run_date: &str,
    cli_defaults: &Inherit,
    plan: &Plan,
    job: &Job,
    step: &Step,
) -> Vec<String> {
    let eff = step
        .opts
        .over(&job.opts)
        .over(&plan.opts)
        .over(cli_defaults);
    let mut a = vec![
        format!("--rname={}", step.rnames.join(",")),
        format!("--run-date={run_date}"),
    ];
    if job.sso {
        a.push("--new-conn=sso".to_string());
    } else {
        a.push("--new-conn=logon".to_string());
        a.push(format!("--new-conn-user={}", job.user));
    }
    if step.looped {
        a.push("--loop".into());
    }
    if step.merge {
        a.push("--merge".into());
    }
    if let Some(s) = eff.out_suffix {
        a.push(format!("--out-suffix={s}"));
    }
    if let Some(s) = eff.out_folder {
        a.push(format!("--out-folder={s}"));
    }
    if let Some(f) = eff.output_format {
        a.push(format!("--output-format={f}"));
    }
    if eff.skip_existing == Some(true) {
        a.push("--skip-existing".into());
    }
    if eff.open_output == Some(true) {
        a.push("--open-output".into());
    }
    a
}

/// Check the run date against the plan before anything starts: it must parse, and a `loop`
/// step needs a range or a week.
pub fn check_run_date(plan: &Plan, run_date: &str) -> Result<()> {
    use chrono::Datelike;
    let rd = crate::abc::run::parse_run_date(run_date, chrono::Local::now().year())
        .map_err(|e| anyhow!("--run-date: {e}"))?;
    if rd.days().len() < 2 {
        for (ji, job) in plan.jobs.iter().enumerate() {
            for (si, step) in job.steps.iter().enumerate() {
                if step.looped {
                    bail!(
                        "plan `{}`, job {}, step {} has `loop = true`, which needs a date range \
                         or a week for --run-date (got `{run_date}`)",
                        plan.name,
                        ji + 1,
                        si + 1
                    );
                }
            }
        }
    }
    Ok(())
}

/// How one step ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StepStatus {
    Ok,
    Failed(String),
    /// Not started because an earlier step of the job failed and `stop_on_error` is set.
    Skipped,
}

#[derive(Debug, Clone)]
pub struct StepReport {
    pub label: String,
    pub status: StepStatus,
    pub secs: u64,
}

#[derive(Debug, Clone)]
pub struct JobReport {
    pub user: String,
    pub steps: Vec<StepReport>,
}

impl JobReport {
    pub fn failed(&self) -> bool {
        self.steps
            .iter()
            .any(|s| matches!(s.status, StepStatus::Failed(_)))
    }
}

/// Runs one step; `Err(text)` = the step failed.
pub trait StepRunner: Sync {
    fn run(&self, tag: &str, args: &[String]) -> std::result::Result<(), String>;
}

fn step_label(step: &Step) -> String {
    format!(
        "{}{}",
        step.rnames.join(","),
        match (step.looped, step.merge) {
            (true, true) => " (loop, merge)",
            (true, false) => " (loop)",
            _ => "",
        }
    )
}

/// Run the selected jobs: one thread per job, the steps of a job in order.
pub fn run_jobs(
    plan: &Plan,
    selected: &[usize],
    run_date: &str,
    cli_defaults: &Inherit,
    runner: &dyn StepRunner,
) -> Vec<JobReport> {
    std::thread::scope(|scope| {
        let handles: Vec<_> = selected
            .iter()
            .map(|&ji| {
                scope.spawn(move || {
                    let job = &plan.jobs[ji];
                    let mut steps = Vec::new();
                    let mut stopped = false;
                    for (si, step) in job.steps.iter().enumerate() {
                        let label = step_label(step);
                        if stopped || cancelled() {
                            steps.push(StepReport {
                                label,
                                status: StepStatus::Skipped,
                                secs: 0,
                            });
                            continue;
                        }
                        let tag = format!("{} {}/{}", job.user, si + 1, job.steps.len());
                        let args = step_args(run_date, cli_defaults, plan, job, step);
                        let t0 = Instant::now();
                        let res = runner.run(&tag, &args);
                        let status = match res {
                            Ok(()) => StepStatus::Ok,
                            Err(e) => {
                                stopped = job.stop_on_error;
                                StepStatus::Failed(e)
                            }
                        };
                        steps.push(StepReport {
                            label,
                            status,
                            secs: t0.elapsed().as_secs(),
                        });
                    }
                    JobReport {
                        user: job.user.clone(),
                        steps,
                    }
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|h| h.join().expect("plan job thread panicked"))
            .collect()
    })
}

/// Quote an argument for display as a PowerShell command.
fn quote(a: &str) -> String {
    if a.chars()
        .any(|c| c.is_whitespace() || matches!(c, '*' | '?' | ';' | '&' | '|' | '(' | ')' | '$'))
    {
        format!("'{}'", a.replace('\'', "''"))
    } else {
        a.to_string()
    }
}

/// The commands of the selected jobs, as printed by `--plan-dry-run`.
pub fn describe(
    plan: &Plan,
    selected: &[usize],
    run_date: &str,
    cli_defaults: &Inherit,
) -> Vec<String> {
    let mut out = Vec::new();
    for &ji in selected {
        let job = &plan.jobs[ji];
        out.push(format!(
            "job {} (login {}){}",
            ji + 1,
            job.user,
            if job.stop_on_error {
                ", stops at the first failed step"
            } else {
                ""
            }
        ));
        for (si, step) in job.steps.iter().enumerate() {
            let args: Vec<String> = step_args(run_date, cli_defaults, plan, job, step)
                .iter()
                .map(|a| quote(a))
                .collect();
            out.push(format!(
                "  step {}: sap_automation {}",
                si + 1,
                args.join(" ")
            ));
        }
    }
    out
}

/// Runs a step as a child process of this exe with piped output (no terminal, so no shell and
/// no prompts: the login must be saved); its lines are echoed with a `[job step]` prefix.
pub struct ExeRunner;

impl StepRunner for ExeRunner {
    fn run(&self, tag: &str, args: &[String]) -> std::result::Result<(), String> {
        let exe = std::env::current_exe().map_err(|e| format!("cannot find this exe: {e}"))?;
        let mut child = Command::new(exe)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("cannot start the step: {e}"))?;
        let out = child.stdout.take().expect("piped");
        let err = child.stderr.take().expect("piped");
        let status = std::thread::scope(|s| {
            for pipe in [
                Box::new(out) as Box<dyn std::io::Read + Send>,
                Box::new(err) as Box<dyn std::io::Read + Send>,
            ] {
                s.spawn(move || {
                    for line in BufReader::new(pipe).lines().map_while(|l| l.ok()) {
                        println!("[{tag}] {line}");
                    }
                });
            }
            // Ctrl-C reaches the children too (same console): they close their own SAP
            // connection; only a straggler is killed after the grace period.
            let mut cancelled_at: Option<Instant> = None;
            loop {
                match child.try_wait() {
                    Ok(Some(st)) => break Ok(st),
                    Ok(None) => {}
                    Err(e) => break Err(format!("wait failed: {e}")),
                }
                if cancelled() {
                    let t0 = *cancelled_at.get_or_insert_with(Instant::now);
                    if t0.elapsed() > CANCEL_GRACE {
                        let _ = child.kill();
                    }
                }
                std::thread::sleep(std::time::Duration::from_millis(200));
            }
        })?;
        if cancelled() {
            return Err("cancelled (Ctrl-C)".to_string());
        }
        if status.success() {
            Ok(())
        } else {
            Err(match status.code() {
                Some(c) => format!("exit code {c}"),
                None => "ended without an exit code".to_string(),
            })
        }
    }
}

fn summary(reports: &[JobReport]) -> Vec<String> {
    let mut out = vec!["=== Plan summary ===".to_string()];
    for r in reports {
        out.push(format!("login {}", r.user));
        for (i, s) in r.steps.iter().enumerate() {
            let what = match &s.status {
                StepStatus::Ok => "ok".to_string(),
                StepStatus::Failed(e) => format!("FAILED ({e})"),
                StepStatus::Skipped => "skipped".to_string(),
            };
            out.push(format!(
                "  {}. {:<40} {:<24} {}s",
                i + 1,
                s.label,
                what,
                s.secs
            ));
        }
    }
    out
}

/// `--run-plan`: load, validate, then print (`dry_run`) or run the plan.
pub fn run_cli(
    name: &str,
    run_date: Option<&str>,
    job_patterns: &[String],
    dry_run: bool,
    output_format: Option<&str>,
    open_output: bool,
) -> Result<()> {
    let run_date = run_date.ok_or_else(|| anyhow!("--run-plan needs --run-date"))?;
    let cfg = crate::utils::config_types::SapConfig::load()?;
    let plan = parse_plan(cfg.raw_config.as_ref().and_then(|r| r.get("plan")), name)?;
    check_run_date(&plan, run_date)?;
    let selected = select_jobs(&plan, job_patterns)?;
    let defaults = Inherit {
        output_format: output_format.map(str::to_string),
        open_output: open_output.then_some(true),
        ..Inherit::default()
    };
    if dry_run {
        println!("Plan `{name}` for {run_date} (dry run, nothing is started):");
        for l in describe(&plan, &selected, run_date, &defaults) {
            println!("{l}");
        }
        return Ok(());
    }
    println!(
        "Plan `{name}` for {run_date}: {} job(s) in parallel (Ctrl-C closes what the steps opened)",
        selected.len()
    );
    // Ctrl-C reaches the children as well: they close their SAP connection and end; here only
    // the "cancelled" mark is set so no further step starts.
    if let Err(e) = crate::new_conn_win32::on_console_ctrl(|_| request_cancel()) {
        println!("Warning: Ctrl-C handling is off: {e:#}");
    }
    let reports = run_jobs(&plan, &selected, run_date, &defaults, &ExeRunner);
    for l in summary(&reports) {
        println!("{l}");
    }
    if cancelled() {
        bail!("cancelled (Ctrl-C)");
    }
    let bad = reports.iter().filter(|r| r.failed()).count();
    if bad > 0 {
        bail!("{bad} of {} job(s) had a failed step", reports.len());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    fn plans(s: &str) -> toml::Value {
        let v: toml::Value = toml::from_str(s).unwrap();
        v.get("plan").cloned().unwrap()
    }

    const SAMPLE: &str = r#"
[plan.weekly]
output_format = "xlsx"
jobs = [
  { user = "a*", steps = [ { rname = "xdock,misc,toyota,repack", loop = true, merge = true } ] },
  { user = "b*", out_suffix = "cs", output_format = "tsv", stop_on_error = true, steps = [
      { rname = "xdock, misc", loop = true, merge = true },
      { rname = ["add_del"], output_format = "xlsx" },
  ] },
]
"#;

    fn sample() -> Plan {
        parse_plan(Some(&plans(SAMPLE)), "weekly").unwrap()
    }

    #[test]
    fn parses_jobs_and_steps() {
        let p = sample();
        assert_eq!(p.jobs.len(), 2);
        assert_eq!(
            p.jobs[0].steps[0].rnames,
            ["xdock", "misc", "toyota", "repack"]
        );
        assert_eq!(p.jobs[1].steps[0].rnames, ["xdock", "misc"]);
        assert_eq!(p.jobs[1].steps[1].rnames, ["add_del"]);
        assert!(p.jobs[1].stop_on_error && !p.jobs[0].stop_on_error);
    }

    #[test]
    fn out_folder_is_inherited_validated_and_passed_on() {
        let has = |a: &[String], s: &str| a.iter().any(|x| x == s);
        let p = parse_plan(
            Some(&plans(
                "[plan.p]\nout_folder = \"scorecard\"\njobs = [ { user = \"u\", steps = [ { rname = \"pallets,inb_tsp\" }, { rname = \"xdock\", out_folder = \"other\" } ] } ]",
            )),
            "p",
        )
        .unwrap();
        let d = Inherit::default();
        let a = step_args("2026-12-14", &d, &p, &p.jobs[0], &p.jobs[0].steps[0]);
        assert!(has(&a, "--out-folder=scorecard"));
        let a = step_args("2026-12-14", &d, &p, &p.jobs[0], &p.jobs[0].steps[1]);
        assert!(has(&a, "--out-folder=other") && !has(&a, "--out-folder=scorecard"));
        let bad = parse_plan(
            Some(&plans(
                "[plan.p]\nout_folder = \"a b\"\njobs = [ { user = \"u\", steps = [ { rname = \"xdock\" } ] } ]",
            )),
            "p",
        )
        .unwrap_err()
        .to_string();
        assert!(bad.contains("folder name"), "{bad}");
    }

    #[test]
    fn output_format_inheritance_step_job_plan_cli() {
        let p = sample();
        let d = Inherit::default();
        let has = |a: &[String], s: &str| a.iter().any(|x| x == s);
        // job 1: plan default
        let a = step_args("WK49", &d, &p, &p.jobs[0], &p.jobs[0].steps[0]);
        assert!(has(&a, "--output-format=xlsx"));
        // job 2 step 1: the job says tsv
        let a = step_args("WK49", &d, &p, &p.jobs[1], &p.jobs[1].steps[0]);
        assert!(has(&a, "--output-format=tsv") && has(&a, "--out-suffix=cs"));
        // job 2 step 2: the step says xlsx
        let a = step_args("WK49", &d, &p, &p.jobs[1], &p.jobs[1].steps[1]);
        assert!(has(&a, "--output-format=xlsx") && !has(&a, "--loop"));
        // the command line only fills gaps
        let cli = Inherit {
            output_format: Some("tsv".into()),
            ..Inherit::default()
        };
        let none = parse_plan(
            Some(&plans(
                "[plan.p]\njobs = [ { user = \"u\", steps = [ { rname = \"xdock\" } ] } ]",
            )),
            "p",
        )
        .unwrap();
        let a = step_args(
            "2026-12-01",
            &cli,
            &none,
            &none.jobs[0],
            &none.jobs[0].steps[0],
        );
        assert!(has(&a, "--output-format=tsv"));
        let a = step_args(
            "2026-12-01",
            &d,
            &none,
            &none.jobs[0],
            &none.jobs[0].steps[0],
        );
        assert!(!a.iter().any(|x| x.starts_with("--output-format")));
        assert!(has(&a, "--new-conn=logon") && has(&a, "--new-conn-user=u"));
        assert!(has(&a, "--rname=xdock") && has(&a, "--run-date=2026-12-01"));
    }

    #[test]
    fn rejects_bad_config() {
        let bad = |body: &str| {
            parse_plan(Some(&plans(&format!("[plan.p]\n{body}"))), "p")
                .unwrap_err()
                .to_string()
        };
        let job = |extra: &str| {
            format!("jobs = [ {{ user = \"u\", steps = [ {{ rname = \"xdock\"{extra} }} ] }} ]")
        };
        assert!(bad("jobs = []").contains("empty"));
        assert!(bad("jobz = []").contains("unknown key"));
        assert!(bad(&job(", merge = true")).contains("needs `loop"));
        assert!(bad(&job(", output_format = \"csv\"")).contains("tsv"));
        assert!(bad(&job(", out_suffix = \"a b\"")).contains("out_suffix"));
        assert!(bad(&job(", colour = 1")).contains("unknown key"));
        assert!(bad("jobs = [ { steps = [ { rname = \"xdock\" } ] } ]").contains("`user`"));
        assert!(
            bad("jobs = [ { user = \"u\", steps = [ { rname = \"nope\" } ] } ]")
                .contains("unknown report")
        );
        assert!(bad("jobs = [ { user = \"u\", steps = [] } ]").contains("empty"));
        assert!(parse_plan(Some(&plans(SAMPLE)), "other")
            .unwrap_err()
            .to_string()
            .contains("known plans: weekly"));
    }

    #[test]
    fn sso_jobs_use_new_conn_sso() {
        let p = parse_plan(
            Some(&plans(
                "[plan.p]\njobs = [ { sso = true, steps = [ { rname = \"xdock\" } ] } ]",
            )),
            "p",
        )
        .unwrap();
        assert!(p.jobs[0].sso && p.jobs[0].user == "sso");
        let a = step_args(
            "2026-12-01",
            &Inherit::default(),
            &p,
            &p.jobs[0],
            &p.jobs[0].steps[0],
        );
        assert!(a.contains(&"--new-conn=sso".to_string()));
        assert!(!a
            .iter()
            .any(|x| x.contains("new-conn-user") || x == "--new-conn=logon"));
        let both =
            "[plan.p]\njobs = [ { sso = true, user = \"u\", steps = [ { rname = \"xdock\" } ] } ]";
        assert!(parse_plan(Some(&plans(both)), "p").is_err());
    }

    #[test]
    fn job_selection() {
        let p = sample();
        assert_eq!(select_jobs(&p, &[]).unwrap(), [0, 1]);
        assert_eq!(select_jobs(&p, &["B*".into()]).unwrap(), [1]);
        assert_eq!(select_jobs(&p, &["1".into()]).unwrap(), [0]);
        assert!(select_jobs(&p, &["zzz".into()]).is_err());
    }

    #[test]
    fn loop_steps_need_a_range() {
        let p = sample();
        assert!(check_run_date(&p, "2026-12-01").is_err());
        assert!(check_run_date(&p, "WK49").is_ok());
        assert!(check_run_date(&p, "2026-12-01..2026-12-05").is_ok());
        assert!(check_run_date(&p, "nonsense").is_err());
    }

    struct Fake {
        fail_on: &'static str,
        seen: Mutex<Vec<String>>,
    }
    impl StepRunner for Fake {
        fn run(&self, tag: &str, args: &[String]) -> std::result::Result<(), String> {
            self.seen
                .lock()
                .unwrap()
                .push(format!("{tag}: {}", args[0]));
            if args[0].contains(self.fail_on) {
                Err("exit code 1".into())
            } else {
                Ok(())
            }
        }
    }

    #[test]
    fn stop_on_error_skips_the_rest_of_that_job_only() {
        let p = sample();
        let fake = Fake {
            fail_on: "xdock,misc",
            seen: Mutex::new(Vec::new()),
        };
        // job 1 (a*) also runs xdock,misc,toyota,repack, which does not contain "xdock,misc,t"?
        // it does start with it: both jobs fail on step 1, job 2 stops (stop_on_error)
        let r = run_jobs(&p, &[0, 1], "WK49", &Inherit::default(), &fake);
        assert_eq!(r.len(), 2);
        assert!(r[0].failed() && r[1].failed());
        assert_eq!(r[1].steps[1].status, StepStatus::Skipped);
        let seen = fake.seen.lock().unwrap();
        assert!(!seen.iter().any(|s| s.contains("add_del")));
    }

    #[test]
    fn without_stop_on_error_the_next_step_runs() {
        let mut p = sample();
        p.jobs[1].stop_on_error = false;
        let fake = Fake {
            fail_on: "xdock,misc",
            seen: Mutex::new(Vec::new()),
        };
        let r = run_jobs(&p, &[1], "WK49", &Inherit::default(), &fake);
        assert!(matches!(r[0].steps[0].status, StepStatus::Failed(_)));
        assert_eq!(r[0].steps[1].status, StepStatus::Ok);
    }

    #[test]
    fn dry_run_text_quotes_wildcards() {
        let p = sample();
        let lines = describe(&p, &[0], "WK49", &Inherit::default());
        assert!(lines[1].contains("'--new-conn-user=a*'"), "{}", lines[1]);
    }
}
