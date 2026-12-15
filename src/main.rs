use sap_automation::cli::{Cli, Commands};
use sap_automation::utils::cli_overrides::{cli_overrides, set_cli_overrides};
use sap_automation::utils::config_types::SapConfig;
use sap_automation::utils::keep_awake;
use sap_automation::utils::unattended_runner::{
    init_sap_connection, run_loop_unattended, run_sequence_unattended, run_single_tcode_unattended,
};
use sap_scripting::*;
use std::thread;
use std::time::Duration;

// Route this binary's println!/eprintln! (and those of its module copies below) through the
// library's logging, so they land in the full-screen shell log while it is active. Without the
// shell they are plain std printing.
macro_rules! println {
    () => {
        sap_automation::logging::emit(false, format_args!(""))
    };
    ($($arg:tt)*) => {
        sap_automation::logging::emit(false, format_args!($($arg)*))
    };
}
macro_rules! print {
    ($($arg:tt)*) => {
        sap_automation::logging::emit_partial(format_args!($($arg)*))
    };
}
macro_rules! eprintln {
    () => {
        sap_automation::logging::emit(true, format_args!(""))
    };
    ($($arg:tt)*) => {
        sap_automation::logging::emit(true, format_args!($($arg)*))
    };
}

mod abc;
mod abc_menu;
mod app;
mod inbond_shipment;
mod inbond_shipment_module;
mod layout_menu;
mod lt03;
mod lt03_db;
mod lt03_module;
mod lt03_plan;
mod lt03_runner;
mod lt03_summary;
mod lt23;
mod lx03;
mod lx03_module;
mod lx04;
mod mm60;
mod mm60_module;
mod tui;
mod utils;
mod vl06o;
mod vl06o_delivery_module;
mod vl06o_module;
mod vt11;
mod vt11_module;
mod vt22;
mod y_149;
mod y_149_material;
mod y_149_material_module;
mod y_149_module;
mod y_149_rcv;
mod y_149_rcv_module;
mod zmdesnr;
mod zmdesnr_activity;
mod zmdesnr_module;
mod zmdetpc;
mod zvt11;
mod zvt11_module;

use app::*;
use inbond_shipment_module::run_inbond_shipment_module;
use lx03_module::{run_lx03_auto, run_lx03_module};
use utils::config_types::get_default_menu_option;
use utils::excel_file_ops::handle_read_excel_file;
use utils::loop_config::{handle_configure_loop, run_loop};
use utils::sequence_config::{handle_configure_sequence, run_sequence};
use utils::utils::format_windows_error;
use vl06o_delivery_module::{run_vl06o_delivery_packages_auto, run_vl06o_delivery_packages_module};
use vl06o_module::{run_vl06o_auto, run_vl06o_date_update_module, run_vl06o_module};
use vt11_module::{run_vt11_auto, run_vt11_module};
use y_149_material_module::run_149_material_module;
use y_149_module::{run_149_auto, run_149_module};
use y_149_rcv_module::{run_149_rcv_auto, run_149_rcv_module};
use zmdesnr_module::{run_zmdesnr_auto, run_zmdesnr_module};
use zvt11_module::{run_zvt11_auto, run_zvt11_module};

fn main() -> anyhow::Result<()> {
    // `--new-conn`: closes the window this process created on every way out (also on panic)
    let _close_new_window = sap_automation::new_conn::CloseOnDrop;
    let r = real_main();
    // `--open-output`: open the workbooks that were written, also after a failed run (good ones stay)
    sap_automation::open_files::finish();
    // `--json` (LT03): an error that no result line covered still ends in one JSON line
    if let Err(e) = &r {
        sap_automation::lt03_module::print_json_error(e);
    }
    r
}

fn real_main() -> anyhow::Result<()> {
    // Parse command line arguments
    let cli = Cli::parse();

    // `--open-config`: open config.toml in the default editor, nothing else
    if cli.open_config {
        return sap_automation::open_files::open_config();
    }
    if cli.open_output && cli.run_plan.is_none() {
        sap_automation::open_files::enable_output();
    }

    // Parallel-session feasibility spike (hidden): `--test --tcodes=zvt11,vt11`
    if cli.test {
        return sap_automation::parallel_test::run(cli.tcodes.as_deref().unwrap_or_default());
    }

    // Meta run: starts child processes, touches no SAP itself
    if let Some(name) = &cli.run_plan {
        if cli.command.is_some() {
            return Err(anyhow::anyhow!(
                "--run-plan can't be combined with the run-loop / run-sequence subcommands"
            ));
        }
        let fmt = cli.output_format.map(|f| match f {
            sap_automation::utils::cli_overrides::OutputFormat::Xlsx => "xlsx",
            _ => "tsv",
        });
        return sap_automation::plan::run_cli(
            name,
            cli.run_date.as_deref(),
            &cli.plan_job,
            cli.plan_dry_run,
            fmt,
            cli.open_output,
        );
    }

    // Project the CLI surface into the override struct (this also validates ISO
    // dates and other parseable fields up-front).
    let overrides = cli.to_overrides()?;

    // Cross-flag validation BEFORE installing the overrides so we don't pollute
    // the process slot with something we'll reject anyway.
    let by_delivery_true = matches!(overrides.by_delivery, Some(true));
    let by_shipment_true = matches!(overrides.by_shipment, Some(true));
    if by_delivery_true && by_shipment_true {
        return Err(anyhow::anyhow!(
            "--by-delivery=true and --by-shipment=true cannot both be set; \
             the SAP flow handles them as separate branches (one filters by \
             deliveries, the other by shipments)."
        ));
    }
    if overrides.by_shipment.is_some() {
        // by_shipment is VL06O-only (in code today). `--tcode` may be omitted in
        // single-shot mode if the user wired up `--run-loop` instead, but in
        // either case the target tcode at run time must be VL06O.
        let target = overrides.tcode.clone().unwrap_or_default().to_uppercase();
        if !target.is_empty() && target != "VL06O" {
            return Err(anyhow::anyhow!(
                "--by-shipment is only supported for VL06O (got --tcode={target})"
            ));
        }
    }

    // --ignore-display-error is wired into the VT11 export flow only.
    if overrides.ignore_display_error.is_some() {
        let target = overrides.tcode.clone().unwrap_or_default().to_uppercase();
        if !target.is_empty() && target != "VT11" {
            return Err(anyhow::anyhow!(
                "--ignore-display-error is only supported for VT11 (got --tcode={target})"
            ));
        }
    }

    if overrides.vt11_closed_date.is_some() || overrides.vt11_created_date.is_some() {
        let target = overrides.tcode.clone().unwrap_or_default().to_uppercase();
        if !target.is_empty() && target != "VT11" {
            return Err(anyhow::anyhow!(
                "--vt11-closed-date/--vt11-created-date are only supported for VT11 (got --tcode={target})"
            ));
        }
    }

    // --pre-export-back is wired into the ZMDESNR export flow only. Reject early
    // when paired with any other --tcode so the user doesn't think it's silently
    // applied to (say) VT11.
    if overrides.pre_export_back.is_some() {
        let target = overrides.tcode.clone().unwrap_or_default().to_uppercase();
        if !target.is_empty() && target != "ZMDESNR" {
            return Err(anyhow::anyhow!(
                "--pre-export-back is only supported for ZMDESNR (got --tcode={target})"
            ));
        }
    }

    // --tab-number selects a ZMDESNR results tab. Other report flows have no
    // matching tab strip and would silently ignore it, so reject early.
    if overrides.tab_number.is_some() {
        let target = overrides.tcode.clone().unwrap_or_default().to_uppercase();
        if !target.is_empty() && target != "ZMDESNR" {
            return Err(anyhow::anyhow!(
                "--tab-number is only supported for ZMDESNR (got --tcode={target})"
            ));
        }
    }

    // --bin-filter sets ZMDESNR Storage Bin (LGPLA) and skips delivery paste.
    if overrides.bin_filter.is_some() {
        let target = overrides.tcode.clone().unwrap_or_default().to_uppercase();
        if !target.is_empty() && target != "ZMDESNR" {
            return Err(anyhow::anyhow!(
                "--bin-filter is only supported for ZMDESNR (got --tcode={target})"
            ));
        }
    }

    // --rname (headless report) pairing/conflict rules that need the parsed overrides.
    cli.validate_rname(&overrides)?;

    // Install CLI overrides into the process-wide slot BEFORE any config load,
    // so every `*Config::load()` call site sees the merged view.
    set_cli_overrides(overrides);
    if sap_automation::utils::cli_overrides::new_conn() {
        sap_automation::new_conn::install_ctrl_c_cleanup();
    }
    // Nothing to run. These come AFTER the overrides are installed: loading the config reads
    // them, and reading before `set_cli_overrides` would pin the defaults for good.
    // `--new-conn=sso`, or `--new-conn=logon --new-conn-user X` with X saved: open the
    // connection, log in and leave it open. Otherwise `--new-conn=logon` only saves a login.
    if cli.is_open_only_sso() {
        return sap_automation::new_conn::open_only(true);
    }
    if cli.is_save_login_only() {
        let saved = match cli.new_conn_user.as_deref() {
            Some(u) => sap_automation::new_conn::saved_login_exists(u)?,
            None => false,
        };
        return if saved {
            sap_automation::new_conn::open_only(false)
        } else {
            sap_automation::new_conn::save_login_only(cli.new_conn_user.as_deref())
        };
    }

    // LT03: show the table of the last dry run again (no SAP, no shipments needed)
    if cli_overrides().lt03.show_last {
        return sap_automation::lt03_module::show_last_table();
    }
    // LT03: HTML summary of a run that is already on disk (no SAP, no shipments needed)
    if cli_overrides().lt03.summarize {
        return sap_automation::lt03_summary::run_summarize(cli_overrides().lt03.summarize_date);
    }

    // --run-sequence is config-driven: per-tcode flags are not allowed.
    if cli.run_sequence || matches!(cli.command, Some(Commands::RunSequence { .. })) {
        let bad = cli_overrides().per_tcode_flag_names();
        if !bad.is_empty() {
            return Err(anyhow::anyhow!(
                "{} can't be used with --run-sequence; sequence uses config.toml — \
                 create and set up [sequence] / [tcode.X] (configure interactively or hand-edit).",
                bad.join(", ")
            ));
        }
    }

    // Parallel sessions (opt-in): several --rname (one session each) or the days of a --loop
    // range (one session per day, or exactly --conn-count). See cli.rs for the flag docs.
    if cli.multi_conn == Some(true) || cli.conn_count.is_some() {
        if cli_overrides().tcode.as_deref() == Some("LT03") {
            if sap_automation::utils::cli_overrides::use_clipboard() {
                return Err(anyhow::anyhow!(
                    "parallel sessions can't be combined with --use-clipboard (one shared Windows clipboard)"
                ));
            }
            if cli.keep_awake {
                let _ = keep_awake::start_keep_awake_thread();
            }
            let conn_count = cli.conn_count.map(usize::from);
            return shell_run("Parallel LT03", Some("LT03".into()), move || {
                sap_automation::parallel_test::run_lt03_parallel(conn_count)
            });
        }
        if sap_automation::utils::cli_overrides::use_clipboard() {
            return Err(anyhow::anyhow!(
                "parallel sessions can't be combined with --use-clipboard (one shared Windows clipboard)"
            ));
        }
        let date = cli_overrides()
            .run_date
            .ok_or_else(|| anyhow::anyhow!("parallel sessions need --run-date"))?;
        if cli.keep_awake {
            let _ = keep_awake::start_keep_awake_thread();
        }
        if cli.iterate_loop {
            let rname = cli_overrides()
                .rname
                .clone()
                .ok_or_else(|| anyhow::anyhow!("parallel days need --rname"))?;
            let conn_count = cli.conn_count.map(usize::from);
            return shell_run("Parallel report days", Some(rname.clone()), || {
                sap_automation::parallel_test::run_loop_parallel(
                    &rname,
                    &date,
                    conn_count,
                    sap_automation::abc::iterate::IterOpts::from_overrides(),
                    sap_automation::utils::cli_overrides::effective_today(),
                )
            });
        }
        let rnames = cli.rnames();
        if rnames.len() < 2 {
            return Err(anyhow::anyhow!(
                "--multi-conn needs several --rname (one session each) or --loop over a date range"
            ));
        }
        let names = sap_automation::parallel_test::parse_rnames(&rnames)?;
        return shell_run("Parallel reports", Some(rnames.join(",")), || {
            sap_automation::parallel_test::run_reports(&names, &date, true)
        });
    }

    // Headless report by name: --rname=<name> --run-date=<date>
    if cli_overrides().rname.is_some() {
        if let Some(date) = cli_overrides().run_date {
            return run_unattended_rname(&cli.rnames(), &date, cli.skip_sap_check, cli.keep_awake);
        }
    }

    // Handle top-level --run-loop / --run-sequence flag aliases for the subcommands
    if cli.run_loop {
        return run_unattended_loop(cli.skip_sap_check, cli.keep_awake);
    }
    if cli.run_sequence {
        return run_unattended_sequence(cli.skip_sap_check, cli.keep_awake);
    }

    // If a subcommand was provided, run in unattended mode
    if let Some(command) = cli.command {
        return match command {
            Commands::RunLoop {
                skip_sap_check,
                keep_awake,
            } => run_unattended_loop(skip_sap_check, keep_awake),
            Commands::RunSequence {
                skip_sap_check,
                keep_awake,
            } => run_unattended_sequence(skip_sap_check, keep_awake),
        };
    }

    // --create-layout <NAME>: create and save an ALV layout from [layouts.<TCODE>.<NAME>] on the
    // current screen of the attached session (unattended, never prompts).
    if let Some(name) = cli_overrides().create_layout.clone() {
        let tcode = cli_overrides().tcode.clone().unwrap_or_default();
        return run_create_layout(&tcode, &name, cli_overrides().overwrite, cli.keep_awake);
    }

    // Single-shot mode: --tcode without --run-loop/--run-sequence runs the
    // tcode auto flow once.
    if let Some(tcode) = cli_overrides().tcode.clone() {
        return run_unattended_single_tcode(
            &tcode,
            cli_overrides().tcode_run_type.clone(),
            cli.skip_sap_check,
            cli.keep_awake,
        );
    }

    // Otherwise, run in interactive mode
    run_interactive_mode()
}

/// Run an unattended flow under the full-screen shell (plain output when the shell is off:
/// no TTY, `SAP_NO_STATUS` / `SAP_NO_SHELL`, `--json`).
fn shell_run<T: Send>(
    title: &str,
    tcode: Option<String>,
    work: impl FnOnce() -> anyhow::Result<T> + Send,
) -> anyhow::Result<T> {
    sap_automation::shell::run_with_shell(
        title,
        sap_automation::shell::Mode::Unattended,
        tcode,
        |_| {
            let r = work();
            // `--open-output`: all workbooks at once now, not after the `q` that closes the shell
            sap_automation::open_files::open_recorded();
            r
        },
    )
}

fn run_unattended_loop(skip_sap_check: bool, keep_awake: bool) -> anyhow::Result<()> {
    shell_run("Unattended loop", None, move || {
        run_unattended_loop_inner(skip_sap_check, keep_awake)
    })
}

fn run_unattended_loop_inner(skip_sap_check: bool, keep_awake: bool) -> anyhow::Result<()> {
    println!("SAP Automation - Unattended Loop Mode");
    println!("=====================================");

    // Enable keep-awake if requested
    if keep_awake {
        match keep_awake::enable_keep_awake(true) {
            Ok(_) => println!("Keep-awake enabled - system will stay awake during execution"),
            Err(e) => eprintln!("Warning: Failed to enable keep-awake: {e}"),
        }
    }

    // Initialize SAP connection
    let (_com_instance, _wrapper, _engine, _connection, session) = init_sap_connection()?;

    // Run the loop unattended
    run_loop_unattended(&session, skip_sap_check)?;

    println!("Unattended loop execution completed successfully.");
    Ok(())
}

fn run_unattended_sequence(skip_sap_check: bool, keep_awake: bool) -> anyhow::Result<()> {
    shell_run("Unattended sequence", None, move || {
        run_unattended_sequence_inner(skip_sap_check, keep_awake)
    })
}

fn run_unattended_sequence_inner(skip_sap_check: bool, keep_awake: bool) -> anyhow::Result<()> {
    println!("SAP Automation - Unattended Sequence Mode");
    println!("=========================================");

    // Enable keep-awake if requested
    if keep_awake {
        match keep_awake::enable_keep_awake(true) {
            Ok(_) => println!("Keep-awake enabled - system will stay awake during execution"),
            Err(e) => eprintln!("Warning: Failed to enable keep-awake: {e}"),
        }
    }

    // Initialize SAP connection
    let (_com_instance, _wrapper, _engine, _connection, session) = init_sap_connection()?;

    // Run the sequence unattended
    run_sequence_unattended(&session, skip_sap_check)?;

    println!("Unattended sequence execution completed successfully.");
    Ok(())
}

fn run_unattended_rname(
    rnames: &[String],
    date: &sap_automation::abc::run::RunDate,
    skip_sap_check: bool,
    keep_awake: bool,
) -> anyhow::Result<()> {
    shell_run("Unattended report", Some(rnames.join(",")), move || {
        run_unattended_rname_inner(rnames, date, skip_sap_check, keep_awake)
    })
}

/// The reports run in the order given on ONE SAP session. A failed report is reported and the
/// next one still runs.
fn run_unattended_rname_inner(
    rnames: &[String],
    date: &sap_automation::abc::run::RunDate,
    skip_sap_check: bool,
    keep_awake: bool,
) -> anyhow::Result<()> {
    println!("SAP Automation - Unattended Report Mode");
    println!("=======================================");

    // Connected on the first report that needs SAP, then reused.
    let mut sap = None;
    let mut failed: Vec<&str> = Vec::new();
    let mut last_error = None;
    for (i, rname) in rnames.iter().enumerate() {
        if rnames.len() > 1 {
            println!("=== Report {}/{}: {rname} ===", i + 1, rnames.len());
        }
        // --no-sap (and --skip-existing with everything present) are handled without a session:
        // the closure below (keep-awake + SAP connection) is only called when SAP is needed.
        let result = sap_automation::utils::unattended_runner::run_rname_entry(rname, date, || {
            if sap.is_none() {
                if keep_awake {
                    match keep_awake::enable_keep_awake(true) {
                        Ok(_) => {
                            println!("Keep-awake enabled - system will stay awake during execution")
                        }
                        Err(e) => eprintln!("Warning: Failed to enable keep-awake: {e}"),
                    }
                }
                sap = Some(init_sap_connection()?);
            }
            let (.., session) = sap.as_ref().expect("connected above");
            sap_automation::utils::unattended_runner::run_rname_unattended(
                session,
                rname,
                date,
                skip_sap_check,
            )
        });
        if let Err(e) = result {
            if rnames.len() > 1 {
                eprintln!("Error in report '{rname}': {e:#}");
            }
            failed.push(rname);
            last_error = Some(e);
        }
    }
    // Release the COM objects before the COM instance (reverse order of the bindings).
    if let Some((_com_instance, _wrapper, _engine, _connection, _session)) = sap {}

    match last_error {
        None => {}
        Some(e) if rnames.len() == 1 => return Err(e),
        Some(_) => {
            return Err(anyhow::anyhow!(
                "{} of {} reports failed: {}",
                failed.len(),
                rnames.len(),
                failed.join(", ")
            ))
        }
    }
    println!("Unattended report execution completed successfully.");
    Ok(())
}

/// `--create-layout`: the user has run the report in SAP so its result list is displayed.
fn run_create_layout(
    tcode: &str,
    name: &str,
    overwrite: bool,
    keep_awake: bool,
) -> anyhow::Result<()> {
    shell_run("Create layout", Some(tcode.to_string()), move || {
        run_create_layout_inner(tcode, name, overwrite, keep_awake)
    })
}

fn run_create_layout_inner(
    tcode: &str,
    name: &str,
    overwrite: bool,
    keep_awake: bool,
) -> anyhow::Result<()> {
    println!("SAP Automation - Create Layout");
    println!("==============================");

    if keep_awake {
        let _ = keep_awake::enable_keep_awake(true);
    }

    let (_com_instance, _wrapper, _engine, _connection, session) = init_sap_connection()?;

    let outcome = sap_automation::utils::layout_create::create_layout_on_current_screen(
        &session, tcode, name, overwrite,
    )?;
    // Created / Overwritten / Exists (skipped) all exit 0; errors exit non-zero
    println!("{}", outcome.describe(name));
    Ok(())
}

fn run_unattended_single_tcode(
    tcode: &str,
    tcode_run_type: Option<String>,
    skip_sap_check: bool,
    keep_awake: bool,
) -> anyhow::Result<()> {
    shell_run(
        "Unattended single-shot",
        Some(tcode.to_uppercase()),
        move || {
            run_unattended_single_tcode_inner(tcode, tcode_run_type, skip_sap_check, keep_awake)
        },
    )
}

fn run_unattended_single_tcode_inner(
    tcode: &str,
    tcode_run_type: Option<String>,
    skip_sap_check: bool,
    keep_awake: bool,
) -> anyhow::Result<()> {
    println!("SAP Automation - Unattended Single-Shot Mode");
    println!("===========================================");

    if keep_awake {
        match keep_awake::enable_keep_awake(true) {
            Ok(_) => println!("Keep-awake enabled - system will stay awake during execution"),
            Err(e) => eprintln!("Warning: Failed to enable keep-awake: {e}"),
        }
    }

    let (_com_instance, _wrapper, _engine, _connection, session) = init_sap_connection()?;

    run_single_tcode_unattended(&session, tcode, tcode_run_type.as_deref(), skip_sap_check)?;

    println!("Unattended single-shot execution completed successfully.");
    Ok(())
}

/// COM + SAP GUI handles for interactive mode. Keeps partial progress on failure
/// so COM objects stay alive when scripting fails at a later step.
#[allow(clippy::type_complexity)]
fn connect_interactive_sap() -> (
    Option<SAPComInstance>,
    Option<SAPWrapper>,
    Option<GuiApplication>,
    Option<GuiConnection>,
    Option<GuiSession>,
    bool,
) {
    match SAPComInstance::new() {
        Err(e) => {
            eprintln!(
                "Warning: Couldn't initialize COM environment: {}",
                format_windows_error(&e)
            );
            (None, None, None, None, None, false)
        }
        Ok(instance) => {
            let com_instance = Some(instance);
            match com_instance.as_ref().unwrap().sap_wrapper() {
                Err(e) => {
                    eprintln!(
                        "Warning: Error getting SAP wrapper: {}",
                        format_windows_error(&e)
                    );
                    eprintln!("Make sure SAP GUI is installed and properly configured.");
                    (com_instance, None, None, None, None, false)
                }
                Ok(w) => {
                    let wrapper = Some(w);
                    match wrapper.as_ref().unwrap().scripting_engine() {
                        Err(e) => {
                            eprintln!(
                                "Warning: Error getting SAP scripting engine: {}",
                                format_windows_error(&e)
                            );
                            eprintln!("Make sure SAP GUI is running and scripting is enabled.");
                            (com_instance, wrapper, None, None, None, false)
                        }
                        Ok(engine) => {
                            let engine = Some(engine);
                            match get_or_create_connection(engine.as_ref().unwrap()) {
                                Err(e) => {
                                    eprintln!(
                                        "Warning: Error getting SAP connection: {}",
                                        format_windows_error(&e)
                                    );
                                    (com_instance, wrapper, engine, None, None, false)
                                }
                                Ok(conn) => {
                                    let connection = Some(conn);
                                    match GuiConnectionExt::children(connection.as_ref().unwrap()) {
                                        Err(e) => {
                                            eprintln!(
                                                "Warning: Failed to get SAP session: {}",
                                                format_windows_error(&e)
                                            );
                                            (com_instance, wrapper, engine, connection, None, false)
                                        }
                                        Ok(children) => {
                                            let session = match children.element_at(0) {
                                                Ok(element) => element.downcast(),
                                                Err(_) => None,
                                            };
                                            let sap_connected = session.is_some();
                                            (
                                                com_instance,
                                                wrapper,
                                                engine,
                                                connection,
                                                session,
                                                sap_connected,
                                            )
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Interactive mode. With a terminal this is one persistent full-screen shell for the whole
/// session: the UI thread owns the terminal, this whole function (COM, the SAP session, the menu
/// loop and every action) runs on the worker thread, prompts suspend / resume the shell
/// (`shell::prompt`). Without a terminal or with `SAP_NO_SHELL` / `SAP_NO_STATUS` it is the
/// classic menu loop, unchanged.
fn run_interactive_mode() -> anyhow::Result<()> {
    // never block on (or paint escape codes into) a pipe: a calling program must pick a headless mode
    if !sap_automation::shell::prompt::prompts_allowed() {
        return Err(anyhow::anyhow!(
            "interactive mode needs a terminal on stdin and stdout; for unattended use pass              --tcode, --run-loop, --run-sequence or --rname (see COMMAND_LINE_USAGE.md,              \"Driving from another program\")"
        ));
    }
    sap_automation::shell::run_with_shell_opts(
        "SAP Automation",
        sap_automation::shell::Mode::Interactive,
        None,
        sap_automation::shell::ShellOpts::interactive(),
        |_| run_interactive_session(),
    )
}

fn run_interactive_session() -> anyhow::Result<()> {
    // Initialize logging if needed
    // pretty_env_logger::init();

    let (_com_instance, _wrapper, _engine, _connection, session, sap_connected) =
        connect_interactive_sap();

    if !sap_connected {
        println!("SAP connection not available. Some features will be disabled.");
        thread::sleep(Duration::from_secs(2));
    }

    // Main application loop
    loop {
        clear_screen();

        // Check if already logged in (only if SAP is connected)
        let is_logged_in = if sap_connected {
            let transaction = session
                .as_ref()
                .unwrap()
                .info()
                .unwrap()
                .transaction()
                .unwrap();
            !transaction.contains("S000")
        } else {
            false
        };
        sap_automation::shell::set_sap_status(if !sap_connected {
            sap_automation::shell::SapStatus::Disconnected
        } else if is_logged_in {
            sap_automation::shell::SapStatus::Connected(Some("logged in".into()))
        } else {
            sap_automation::shell::SapStatus::Connected(Some("not logged in".into()))
        });

        // Default option for the menu from config else 0
        let default_option = SapConfig::load()
            .map(|config| config.global?.default_menu_option)
            .unwrap_or_else(|_| Some(get_default_menu_option()));

        // Create menu options based on SAP connection and login status
        let options = if sap_connected {
            if is_logged_in {
                vec![
                    "Log in to SAP",
                    "VT11 - Shipment List Planning",
                    "VT11 - Auto Run (from config)",
                    "VT11 - ListCheck",
                    "VT11 - ListCheck Auto (from config)",
                    "ZVT11 - Shipment Report",
                    "ZVT11 - Auto Run (from config)",
                    "VL06O - List of Outbound Deliveries",
                    "VL06O - Auto Run (from config)",
                    "VL06O - Change Delivery Date",
                    "VL06O - List of Delivery Packages",
                    "VL06O - Auto Run Delivery Packages",
                    "ZMDESNR - Serial Number History",
                    "ZMDESNR - Auto Run (from config)",
                    "LX03 - Bin Status Report",
                    "LX03 - Auto Run (from config)",
                    "149 Report - y_dn3_47000149",
                    "149 Report - Material Not TSP",
                    "149 Report - RCV",
                    "149 Report - RCV Auto Run (from config)",
                    "149 Report - Auto Run (from config)",
                    "Inbond - Shipment to 149",
                    "Run Loop (using config)",
                    "Run Sequence (using config)",
                    "Configure Reports Directory",
                    "Configure Global and SAP Parameters",
                    "Configure Loop",
                    "Configure Sequence",
                    "Read Excel File",
                    "Log out of SAP",
                    "ABC Headless >",
                    "Create / save layout >",
                    "Exit",
                ]
            } else {
                vec![
                    "Log in to SAP",
                    "VT11 - Shipment List Planning (Not available - Login required)",
                    "VT11 - Auto Run (Not available - Login required)",
                    "VT11 - ListCheck (Not available - Login required)",
                    "VT11 - ListCheck Auto (Not available - Login required)",
                    "ZVT11 - Shipment Report (Not available - Login required)",
                    "ZVT11 - Auto Run (Not available - Login required)",
                    "VL06O - List of Outbound Deliveries (Not available - Login required)",
                    "VL06O - Auto Run (Not available - Login required)",
                    "VL06O - Change Delivery Date (Not available - Login required)",
                    "VL06O - List of Delivery Packages (Not available - Login required)",
                    "VL06O - Auto Run Delivery Packages (Not available - Login required)",
                    "ZMDESNR - Serial Number History (Not available - Login required)",
                    "ZMDESNR - Auto Run (Not available - Login required)",
                    "LX03 - Bin Status Report (Not available - Login required)",
                    "LX03 - Auto Run (Not available - Login required)",
                    "149 Report - y_dn3_47000149 (Not available - Login required)",
                    "149 Report - Material Not TSP (Not available - Login required)",
                    "149 Report - RCV (Not available - Login required)",
                    "149 Report - RCV Auto Run (Not available - Login required)",
                    "149 Report - Auto Run (Not available - Login required)",
                    "Inbond - Shipment to 149 (Not available - Login required)",
                    "Run Loop (Not available - Login required)",
                    "Run Sequence (Not available - Login required)",
                    "Configure Reports Directory",
                    "Configure Global and SAP Parameters",
                    "Configure Loop",
                    "Configure Sequence",
                    "Read Excel File",
                    "Log out of SAP (Not available - Login required)",
                    "ABC Headless > (Not available - Login required)",
                    "Create / save layout > (Not available - Login required)",
                    "Exit",
                ]
            }
        } else {
            vec![
                "Log in to SAP (Not available - SAP connection required)",
                "VT11 - Shipment List Planning (Not available - SAP connection required)",
                "VT11 - Auto Run (Not available - SAP connection required)",
                "VT11 - ListCheck (Not available - SAP connection required)",
                "VT11 - ListCheck Auto (Not available - SAP connection required)",
                "ZVT11 - Shipment Report (Not available - SAP connection required)",
                "ZVT11 - Auto Run (Not available - SAP connection required)",
                "VL06O - List of Outbound Deliveries (Not available - SAP connection required)",
                "VL06O - Auto Run (Not available - SAP connection required)",
                "VL06O - Change Delivery Date (Not available - SAP connection required)",
                "VL06O - List of Delivery Packages (Not available - SAP connection required)",
                "VL06O - Auto Run Delivery Packages (Not available - SAP connection required)",
                "ZMDESNR - Serial Number History (Not available - SAP connection required)",
                "ZMDESNR - Auto Run (Not available - SAP connection required)",
                "LX03 - Bin Status Report (Not available - SAP connection required)",
                "LX03 - Auto Run (Not available - SAP connection required)",
                "149 Report - y_dn3_47000149 (Not available - SAP connection required)",
                "149 Report - Material Not TSP (Not available - SAP connection required)",
                "149 Report - RCV (Not available - SAP connection required)",
                "149 Report - RCV Auto Run (Not available - SAP connection required)",
                "149 Report - Auto Run (Not available - SAP connection required)",
                "Inbond - Shipment to 149 (Not available - SAP connection required)",
                "Run Loop (Not available - SAP connection required)",
                "Run Sequence (Not available - SAP connection required)",
                "Configure Reports Directory",
                "Configure Global and SAP Parameters",
                "Configure Loop",
                "Configure Sequence",
                "Read Excel File",
                "Log out of SAP (Not available - SAP connection required)",
                "ABC Headless > (Not available - SAP connection required)",
                "Create / save layout > (Not available - SAP connection required)",
                "Exit",
            ]
        };

        let labels: Vec<String> = options.into_iter().map(|s| s.to_string()).collect();
        let choice = match tui::show_selection_menu(
            "SAP Automation - Main Menu",
            labels.clone(),
            default_option,
        ) {
            Ok(Some(selected)) => selected,
            Ok(None) => {
                // User pressed Esc or q to exit
                clear_screen();
                println!("Exiting application...");
                return Ok(());
            }
            Err(e) => {
                eprintln!("Error with TUI: {e}");
                return Err(anyhow::anyhow!("TUI error: {e}"));
            }
        };

        // shell: switch to the running view (header, command row); no-op without the shell
        let scope = (choice != 32).then(|| {
            sap_automation::shell::begin_action(labels.get(choice).map_or("", |s| s.as_str()))
        });

        match choice {
            0 => {
                // Log in to SAP
                if sap_connected {
                    if let Err(e) = handle_login(session.as_ref().unwrap()) {
                        eprintln!("Error logging in: {e}");
                        thread::sleep(Duration::from_secs(2));
                    }
                } else {
                    println!("SAP connection not available. Cannot log in.");
                    thread::sleep(Duration::from_secs(2));
                }
            }
            1 => {
                // Run VT11 module (only if logged in and SAP connected)
                if sap_connected && is_logged_in {
                    if let Err(e) = run_vt11_module(session.as_ref().unwrap()) {
                        eprintln!("Error running VT11 module: {e}");
                        thread::sleep(Duration::from_secs(2));
                    }
                } else if sap_connected {
                    println!("You need to log in first.");
                    thread::sleep(Duration::from_secs(2));
                } else {
                    println!("SAP connection not available. Cannot run VT11 module.");
                    thread::sleep(Duration::from_secs(2));
                }
            }
            2 => {
                // Run VT11 Auto module (only if logged in and SAP connected)
                if sap_connected && is_logged_in {
                    if let Err(e) = run_vt11_auto(session.as_ref().unwrap()) {
                        eprintln!("Error running VT11 auto module: {e}");
                        thread::sleep(Duration::from_secs(2));
                    }
                } else if sap_connected {
                    println!("You need to log in first.");
                    thread::sleep(Duration::from_secs(2));
                } else {
                    println!("SAP connection not available. Cannot run VT11 auto module.");
                    thread::sleep(Duration::from_secs(2));
                }
            }
            3 => {
                // Run VT11 ListCheck (only if logged in and SAP connected)
                if sap_connected && is_logged_in {
                    if let Err(e) =
                        vt11_module::run_vt11_listcheck_module(session.as_ref().unwrap())
                    {
                        eprintln!("Error running VT11 ListCheck: {e}");
                        thread::sleep(Duration::from_secs(2));
                    }
                } else if sap_connected {
                    println!("You need to log in first.");
                    thread::sleep(Duration::from_secs(2));
                } else {
                    println!("SAP connection not available. Cannot run VT11 ListCheck.");
                    thread::sleep(Duration::from_secs(2));
                }
            }
            4 => {
                // Run VT11 ListCheck Auto module (only if logged in and SAP connected)
                if sap_connected && is_logged_in {
                    if let Err(e) = vt11_module::run_vt11_listcheck_auto(session.as_ref().unwrap())
                    {
                        eprintln!("Error running VT11 ListCheck Auto: {e}");
                        thread::sleep(Duration::from_secs(2));
                    }
                } else if sap_connected {
                    println!("You need to log in first.");
                    thread::sleep(Duration::from_secs(2));
                } else {
                    println!("SAP connection not available. Cannot run VT11 ListCheck Auto.");
                    thread::sleep(Duration::from_secs(2));
                }
            }
            5 => {
                // Run ZVT11 module (only if logged in and SAP connected)
                if sap_connected && is_logged_in {
                    if let Err(e) = run_zvt11_module(session.as_ref().unwrap()) {
                        eprintln!("Error running ZVT11 module: {e}");
                        thread::sleep(Duration::from_secs(2));
                    }
                } else if sap_connected {
                    println!("You need to log in first.");
                    thread::sleep(Duration::from_secs(2));
                } else {
                    println!("SAP connection not available. Cannot run ZVT11 module.");
                    thread::sleep(Duration::from_secs(2));
                }
            }
            6 => {
                // Run ZVT11 Auto module (only if logged in and SAP connected)
                if sap_connected && is_logged_in {
                    if let Err(e) = run_zvt11_auto(session.as_ref().unwrap()) {
                        eprintln!("Error running ZVT11 auto module: {e}");
                        thread::sleep(Duration::from_secs(2));
                    }
                } else if sap_connected {
                    println!("You need to log in first.");
                    thread::sleep(Duration::from_secs(2));
                } else {
                    println!("SAP connection not available. Cannot run ZVT11 auto module.");
                    thread::sleep(Duration::from_secs(2));
                }
            }
            7 => {
                // Run VL06O module (only if logged in and SAP connected)
                if sap_connected && is_logged_in {
                    if let Err(e) = run_vl06o_module(session.as_ref().unwrap()) {
                        eprintln!("Error running VL06O module: {e}");
                        thread::sleep(Duration::from_secs(2));
                    }
                } else if sap_connected {
                    println!("You need to log in first.");
                    thread::sleep(Duration::from_secs(2));
                } else {
                    println!("SAP connection not available. Cannot run VL06O module.");
                    thread::sleep(Duration::from_secs(2));
                }
            }
            8 => {
                // Run VL06O Auto module (only if logged in and SAP connected)
                if sap_connected && is_logged_in {
                    if let Err(e) = run_vl06o_auto(session.as_ref().unwrap()) {
                        eprintln!("Error running VL06O auto module: {e}");
                        thread::sleep(Duration::from_secs(2));
                    }
                } else if sap_connected {
                    println!("You need to log in first.");
                    thread::sleep(Duration::from_secs(2));
                } else {
                    println!("SAP connection not available. Cannot run VL06O auto module.");
                    thread::sleep(Duration::from_secs(2));
                }
            }
            9 => {
                // Run VL06O Date Update module (only if logged in and SAP connected)
                if sap_connected && is_logged_in {
                    if let Err(e) = run_vl06o_date_update_module(session.as_ref().unwrap()) {
                        eprintln!("Error running VL06O date update module: {e}");
                        thread::sleep(Duration::from_secs(2));
                    }
                } else if sap_connected {
                    println!("You need to log in first.");
                    thread::sleep(Duration::from_secs(2));
                } else {
                    println!("SAP connection not available. Cannot run VL06O date update module.");
                    thread::sleep(Duration::from_secs(2));
                }
            }
            10 => {
                // Run VL06O Delivery Packages module (only if logged in and SAP connected)
                if sap_connected && is_logged_in {
                    if let Err(e) = run_vl06o_delivery_packages_module(session.as_ref().unwrap()) {
                        eprintln!("Error running VL06O delivery packages module: {e}");
                        thread::sleep(Duration::from_secs(2));
                    }
                } else if sap_connected {
                    println!("You need to log in first.");
                    thread::sleep(Duration::from_secs(2));
                } else {
                    println!(
                        "SAP connection not available. Cannot run VL06O delivery packages module."
                    );
                    thread::sleep(Duration::from_secs(2));
                }
            }
            11 => {
                // Run VL06O Delivery Packages Auto module (only if logged in and SAP connected)
                if sap_connected && is_logged_in {
                    if let Err(e) = run_vl06o_delivery_packages_auto(session.as_ref().unwrap()) {
                        eprintln!("Error running VL06O delivery packages auto module: {e}");
                        thread::sleep(Duration::from_secs(2));
                    }
                } else if sap_connected {
                    println!("You need to log in first.");
                    thread::sleep(Duration::from_secs(2));
                } else {
                    println!("SAP connection not available. Cannot run VL06O delivery packages auto module.");
                    thread::sleep(Duration::from_secs(2));
                }
            }
            12 => {
                // Run ZMDESNR module (only if logged in and SAP connected)
                if sap_connected && is_logged_in {
                    if let Err(e) = run_zmdesnr_module(session.as_ref().unwrap()) {
                        eprintln!("Error running ZMDESNR module: {e}");
                        thread::sleep(Duration::from_secs(2));
                    }
                } else if sap_connected {
                    println!("You need to log in first.");
                    thread::sleep(Duration::from_secs(2));
                } else {
                    println!("SAP connection not available. Cannot run ZMDESNR module.");
                    thread::sleep(Duration::from_secs(2));
                }
            }
            13 => {
                // Run ZMDESNR Auto module (only if logged in and SAP connected)
                if sap_connected && is_logged_in {
                    if let Err(e) = run_zmdesnr_auto(session.as_ref().unwrap()) {
                        eprintln!("Error running ZMDESNR auto module: {e}");
                        thread::sleep(Duration::from_secs(2));
                    }
                } else if sap_connected {
                    println!("You need to log in first.");
                    thread::sleep(Duration::from_secs(2));
                } else {
                    println!("SAP connection not available. Cannot run ZMDESNR auto module.");
                    thread::sleep(Duration::from_secs(2));
                }
            }
            14 => {
                // Run LX03 module (only if logged in and SAP connected)
                if sap_connected && is_logged_in {
                    if let Err(e) = run_lx03_module(session.as_ref().unwrap()) {
                        eprintln!("Error running LX03 module: {e}");
                        thread::sleep(Duration::from_secs(2));
                    }
                } else if sap_connected {
                    println!("You need to log in first.");
                    thread::sleep(Duration::from_secs(2));
                } else {
                    println!("SAP connection not available. Cannot run LX03 module.");
                    thread::sleep(Duration::from_secs(2));
                }
            }
            15 => {
                // Run LX03 Auto module (only if logged in and SAP connected)
                if sap_connected && is_logged_in {
                    if let Err(e) = run_lx03_auto(session.as_ref().unwrap()) {
                        eprintln!("Error running LX03 auto module: {e}");
                        thread::sleep(Duration::from_secs(2));
                    }
                } else if sap_connected {
                    println!("You need to log in first.");
                    thread::sleep(Duration::from_secs(2));
                } else {
                    println!("SAP connection not available. Cannot run LX03 auto module.");
                    thread::sleep(Duration::from_secs(2));
                }
            }
            16 => {
                // Run 149 Report module (only if logged in and SAP connected)
                if sap_connected && is_logged_in {
                    if let Err(e) = run_149_module(session.as_ref().unwrap()) {
                        eprintln!("Error running 149 report module: {e}");
                        thread::sleep(Duration::from_secs(2));
                    }
                } else if sap_connected {
                    println!("You need to log in first.");
                    thread::sleep(Duration::from_secs(2));
                } else {
                    println!("SAP connection not available. Cannot run 149 report module.");
                    thread::sleep(Duration::from_secs(2));
                }
            }
            17 => {
                // Run 149 Material Not TSP module (only if logged in and SAP connected)
                if sap_connected && is_logged_in {
                    if let Err(e) = run_149_material_module(session.as_ref().unwrap()) {
                        eprintln!("Error running 149 material not TSP module: {e}");
                        thread::sleep(Duration::from_secs(2));
                    }
                } else if sap_connected {
                    println!("You need to log in first.");
                    thread::sleep(Duration::from_secs(2));
                } else {
                    println!(
                        "SAP connection not available. Cannot run 149 material not TSP module."
                    );
                    thread::sleep(Duration::from_secs(2));
                }
            }
            18 => {
                // Run 149 RCV module (only if logged in and SAP connected)
                if sap_connected && is_logged_in {
                    if let Err(e) = run_149_rcv_module(session.as_ref().unwrap()) {
                        eprintln!("Error running 149 RCV module: {e}");
                        thread::sleep(Duration::from_secs(2));
                    }
                } else if sap_connected {
                    println!("You need to log in first.");
                    thread::sleep(Duration::from_secs(2));
                } else {
                    println!("SAP connection not available. Cannot run 149 RCV module.");
                    thread::sleep(Duration::from_secs(2));
                }
            }
            19 => {
                // Run 149 RCV Auto module (only if logged in and SAP connected)
                if sap_connected && is_logged_in {
                    if let Err(e) = run_149_rcv_auto(session.as_ref().unwrap()) {
                        eprintln!("Error running 149 RCV auto module: {e}");
                        thread::sleep(Duration::from_secs(2));
                    }
                } else if sap_connected {
                    println!("You need to log in first.");
                    thread::sleep(Duration::from_secs(2));
                } else {
                    println!("SAP connection not available. Cannot run 149 RCV auto module.");
                    thread::sleep(Duration::from_secs(2));
                }
            }
            20 => {
                // Run 149 Report Auto module (only if logged in and SAP connected)
                if sap_connected && is_logged_in {
                    if let Err(e) = run_149_auto(session.as_ref().unwrap()) {
                        eprintln!("Error running 149 report auto module: {e}");
                        thread::sleep(Duration::from_secs(2));
                    }
                } else if sap_connected {
                    println!("You need to log in first.");
                    thread::sleep(Duration::from_secs(2));
                } else {
                    println!("SAP connection not available. Cannot run 149 report auto module.");
                    thread::sleep(Duration::from_secs(2));
                }
            }
            21 => {
                // Inbond - Shipment to 149
                if sap_connected && is_logged_in {
                    if let Err(e) = run_inbond_shipment_module(session.as_ref().unwrap()) {
                        eprintln!("Error running inbond shipment module: {e}");
                        thread::sleep(Duration::from_secs(2));
                    }
                } else if sap_connected {
                    println!("You need to log in first.");
                    thread::sleep(Duration::from_secs(2));
                } else {
                    println!("SAP connection not available. Cannot run inbond shipment module.");
                    thread::sleep(Duration::from_secs(2));
                }
            }
            22 => {
                // Run Loop (using config) (only if logged in and SAP connected)
                if sap_connected && is_logged_in {
                    if let Err(e) = run_loop(session.as_ref().unwrap()) {
                        eprintln!("Error running loop: {e}");
                        thread::sleep(Duration::from_secs(2));
                    }
                } else if sap_connected {
                    println!("You need to log in first.");
                    thread::sleep(Duration::from_secs(2));
                } else {
                    println!("SAP connection not available. Cannot run loop.");
                    thread::sleep(Duration::from_secs(2));
                }
            }
            23 => {
                // Run Sequence (using config) (only if logged in and SAP connected)
                if sap_connected && is_logged_in {
                    if let Err(e) = run_sequence(session.as_ref().unwrap()) {
                        eprintln!("Error running sequence: {e}");
                        thread::sleep(Duration::from_secs(2));
                    }
                } else if sap_connected {
                    println!("You need to log in first.");
                    thread::sleep(Duration::from_secs(2));
                } else {
                    println!("SAP connection not available. Cannot run sequence.");
                    thread::sleep(Duration::from_secs(2));
                }
            }
            24 => {
                // Configure Reports Directory (available regardless of SAP connection)
                if let Err(e) = handle_configure_reports_dir() {
                    eprintln!("Error configuring reports directory: {e}");
                    thread::sleep(Duration::from_secs(2));
                }
            }
            25 => {
                // Configure SAP Parameters (available regardless of SAP connection)
                if let Err(e) = utils::config_handlers::handle_configure_sap_params() {
                    eprintln!("Error configuring SAP parameters: {e}");
                    thread::sleep(Duration::from_secs(2));
                }
            }
            26 => {
                // Configure Loop (available regardless of SAP connection)
                if let Err(e) = handle_configure_loop() {
                    eprintln!("Error configuring loop: {e}");
                    thread::sleep(Duration::from_secs(2));
                }
            }
            27 => {
                // Configure Sequence (available regardless of SAP connection)
                if let Err(e) = handle_configure_sequence() {
                    eprintln!("Error configuring sequence: {e}");
                    thread::sleep(Duration::from_secs(2));
                }
            }
            28 => {
                // Read Excel File (available regardless of SAP connection)
                if let Err(e) = handle_read_excel_file() {
                    eprintln!("Error reading Excel file: {e}");
                    thread::sleep(Duration::from_secs(2));
                }
            }
            29 => {
                // Log out of SAP (only if logged in and SAP connected)
                if sap_connected && is_logged_in {
                    if let Err(e) = handle_logout(session.as_ref().unwrap()) {
                        eprintln!("Error logging out: {e}");
                        thread::sleep(Duration::from_secs(2));
                    }
                } else if sap_connected {
                    println!("You are not logged in.");
                    thread::sleep(Duration::from_secs(2));
                } else {
                    println!("SAP connection not available. Cannot log out.");
                    thread::sleep(Duration::from_secs(2));
                }
            }
            30 => {
                // ABC Headless submenu (only if logged in and SAP connected)
                if sap_connected && is_logged_in {
                    abc_menu::run_abc_menu(session.as_ref());
                } else if sap_connected {
                    println!("You need to log in first.");
                    thread::sleep(Duration::from_secs(2));
                } else {
                    println!("SAP connection not available. Cannot open ABC Headless menu.");
                    thread::sleep(Duration::from_secs(2));
                }
            }
            31 => {
                // Create / save an ALV layout from [layouts.<TCODE>.<NAME>] (current screen)
                if sap_connected && is_logged_in {
                    layout_menu::run_layout_menu(session.as_ref().unwrap());
                } else if sap_connected {
                    println!("You need to log in first.");
                    thread::sleep(Duration::from_secs(2));
                } else {
                    println!("SAP connection not available. Cannot create layouts.");
                    thread::sleep(Duration::from_secs(2));
                }
            }
            32 => {
                // Exit application
                clear_screen();
                println!("Exiting application...");
                return Ok(());
            }
            _ => {} // no-op
        }

        // shell: "done / FAILED - press any key" then back to the menu
        if let Some(scope) = scope {
            sap_automation::shell::end_action(scope);
        }
    }
}
