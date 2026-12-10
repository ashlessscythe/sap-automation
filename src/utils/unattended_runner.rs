//! Unattended / headless-style flows; symbols are used from the `sap_automation` binary crate,
//! which does not count toward the library crate's `dead_code` reachability (policy 4.A).
#![allow(dead_code)]

use crate::app::get_or_create_connection;
use crate::utils::cli_overrides::cli_overrides;
use crate::utils::loop_config::LoopConfig;
use crate::utils::sequence_config::{execute_menu_option, get_menu_option_name, SequenceConfig};
use anyhow::Result;
use sap_scripting::*;
use std::thread;
use std::time::Duration;

/// Run the loop configuration unattended
pub fn run_loop_unattended(session: &GuiSession, skip_sap_check: bool) -> Result<()> {
    println!("Starting unattended loop execution...");

    if !skip_sap_check {
        // Check if logged in
        let transaction = session.info()?.transaction()?;
        if transaction.contains("S000") {
            return Err(anyhow::anyhow!("Not logged into SAP. Please log in first."));
        }
    }

    println!("Running loop configuration...");
    run_loop_unattended_internal(session)?;
    println!("Loop execution completed successfully.");

    Ok(())
}

/// Internal non-interactive loop execution function
fn run_loop_unattended_internal(session: &GuiSession) -> Result<()> {
    println!("Run Loop from Configuration (Unattended Mode)");
    println!("============================================");

    // Load loop configuration (CLI overrides already merged in by LoopConfig::load)
    let config = match LoopConfig::load() {
        Ok(cfg) => cfg,
        Err(e) => {
            return Err(anyhow::anyhow!("Error loading loop configuration: {e}"));
        }
    };

    // Required-field validation (no sane default → must come from flag or config)
    if config.tcode.is_empty() {
        return Err(anyhow::anyhow!(
            "Missing flag for tcode, enter with --tcode (or set [loop].tcode in config.toml)"
        ));
    }
    // 149 tcode_run_type is optional: omitted / empty / "none" → regular plant-loop flow.

    if let Some(line) = cli_overrides().summary_line() {
        println!("CLI overrides applied (these win over config.toml): {line}");
    }

    println!(
        "Running TCode '{}' in a loop with the following configuration:",
        config.tcode
    );
    if let Some(run_type) = &config.tcode_run_type {
        println!("TCode Run Type: {run_type}");
    } else {
        println!("TCode Run Type: (default)");
    }
    if config.iterations == 0 {
        println!("Iterations: infinite (until Ctrl+C)");
    } else {
        println!("Iterations: {}", config.iterations);
    }
    println!("Delay: {} seconds", config.delay_seconds);

    if !config.params.is_empty() {
        println!("\nParameters:");
        for (key, value) in &config.params {
            println!("  {key}: {value}");
        }
    }

    println!("\nStarting loop execution...");

    // Run the TCode in a loop
    let mut iteration = 1;
    loop {
        // Display iteration information
        if config.iterations == 0 {
            println!("\nIteration {iteration} (infinite loop, press Ctrl+C to stop)");
        } else {
            println!("\nIteration {}/{}", iteration, config.iterations);
        }

        // Check if the TCode is active
        if !crate::utils::sap_tcode_utils::check_tcode(
            session,
            &config.tcode,
            Some(true),
            Some(true),
        )? {
            println!("Failed to activate TCode '{}'", config.tcode);
            break;
        }

        // Run the TCode with the configured parameters
        match config.tcode.as_str() {
            "VL06O" => {
                crate::vl06o_module::run_vl06o_auto(session)?;
            }
            "VT11" => {
                crate::vt11_module::run_vt11_auto(session)?;
            }
            "ZMDESNR" => {
                crate::zmdesnr_module::run_zmdesnr_auto(session)?;
            }
            "LX03" => {
                crate::lx03_module::run_lx03_auto(session)?;
            }
            "MM60" => {
                crate::mm60_module::run_mm60_auto(session)?;
            }
            "LT03" => {
                crate::lt03_module::run_lt03_auto(session)?;
            }
            "y_dn3_47000149" | "Y_DN3_47000149" => {
                // Handle 149 report with different run types
                let run_type = config
                    .tcode_run_type
                    .as_deref()
                    .map(|s| s.to_ascii_lowercase());
                match run_type.as_deref() {
                    Some("rcv") => {
                        println!("Running 149 RCV auto...");
                        crate::y_149_rcv_module::run_149_rcv_auto(session)?;
                    }
                    Some("mat") | Some("tsp") => {
                        println!("Running 149 Material Not TSP auto...");
                        crate::y_149_material_module::run_149_material_auto(session)?;
                    }
                    Some("none") | Some("") | None => {
                        println!("Running 149 regular auto...");
                        crate::y_149_module::run_149_auto(session)?;
                    }
                    Some(unknown_type) => {
                        println!("Unknown run type '{unknown_type}', using default");
                        crate::y_149_module::run_149_auto(session)?;
                    }
                }
            }
            _ => {
                println!("Unknown TCode '{}', skipping", config.tcode);
            }
        }

        // Check if we should continue the loop
        if config.iterations > 0 && iteration >= config.iterations {
            break;
        }

        // Wait before next iteration (unless this was the last one)
        if config.iterations == 0 || iteration < config.iterations {
            println!(
                "Waiting {} seconds before next iteration...",
                config.delay_seconds
            );
            thread::sleep(Duration::from_secs(config.delay_seconds));
        }

        iteration += 1;
    }

    println!("Loop execution completed.");
    Ok(())
}

/// Run the sequence configuration unattended
pub fn run_sequence_unattended(session: &GuiSession, skip_sap_check: bool) -> Result<()> {
    println!("Starting unattended sequence execution...");

    if !skip_sap_check {
        // Check if logged in
        let transaction = session.info()?.transaction()?;
        if transaction.contains("S000") {
            return Err(anyhow::anyhow!("Not logged into SAP. Please log in first."));
        }
    }

    println!("Running sequence configuration...");
    run_sequence_unattended_internal(session)?;
    println!("Sequence execution completed successfully.");

    Ok(())
}

/// Internal non-interactive sequence execution function
fn run_sequence_unattended_internal(session: &GuiSession) -> Result<()> {
    println!("Run Sequence from Configuration (Unattended Mode)");
    println!("================================================");

    // Load sequence configuration (CLI sequence-level overrides already merged in)
    let config = match SequenceConfig::load() {
        Ok(cfg) => cfg,
        Err(e) => {
            return Err(anyhow::anyhow!("Error loading sequence configuration: {e}"));
        }
    };

    // Required: sequence options. There is no sane default — the user must
    // pick which menu items run (via the interactive `Configure Sequence`).
    if config.options.is_empty() {
        return Err(anyhow::anyhow!(
            "No sequence options configured. Sequence uses config.toml — \
             create and set up [sequence].options (run interactively and pick \
             `Configure Sequence`, or hand-edit config.toml)."
        ));
    }

    if let Some(line) = cli_overrides().summary_line() {
        println!("CLI overrides applied (these win over config.toml): {line}");
    }

    println!("Running sequence with the following configuration:");
    println!("Options:");
    if config.options.is_empty() {
        println!("  No options configured");
    } else {
        for (i, option_id) in config.options.iter().enumerate() {
            println!("  {}. {}", i + 1, get_menu_option_name(option_id));
        }
    }

    if config.iterations == 0 {
        println!("Iterations: infinite (until Ctrl+C)");
    } else {
        println!("Iterations: {}", config.iterations);
    }
    println!("Delay between iterations: {} seconds", config.delay_seconds);
    println!(
        "Interval between steps: {} seconds",
        config.interval_seconds
    );

    if !config.params.is_empty() {
        println!("\nParameters:");
        for (key, value) in &config.params {
            println!("  {key}: {value}");
        }
    }

    println!("\nStarting sequence execution...");

    // Run the sequence in a loop
    let mut iteration = 1;
    loop {
        // Display iteration information
        if config.iterations == 0 {
            println!("\nIteration {iteration} (infinite loop, press Ctrl+C to stop)");
        } else {
            println!("\nIteration {}/{}", iteration, config.iterations);
        }

        // Run each step in the sequence
        for (step_index, option) in config.options.iter().enumerate() {
            println!(
                "\nRunning step {} of {}: Option {}",
                step_index + 1,
                config.options.len(),
                option
            );

            // Execute the selected option
            println!("Running: {}", get_menu_option_name(option));
            if let Err(e) = execute_menu_option(session, option) {
                eprintln!("Error executing option: {e}");
            }

            // If this is not the last step, wait for the interval
            if step_index < config.options.len() - 1 {
                println!(
                    "Waiting {} seconds before next step...",
                    config.interval_seconds
                );
                thread::sleep(Duration::from_secs(config.interval_seconds));
            }
        }

        // Check if we should continue the loop
        if config.iterations > 0 && iteration >= config.iterations {
            break;
        }

        // Wait before next iteration (unless this was the last one)
        if config.iterations == 0 || iteration < config.iterations {
            println!(
                "Waiting {} seconds before next iteration...",
                config.delay_seconds
            );
            thread::sleep(Duration::from_secs(config.delay_seconds));
        }

        iteration += 1;
    }

    println!("Sequence execution completed.");
    Ok(())
}

/// Run a single TCode auto-flow once (single-shot mode, used when `--tcode=...`
/// is passed without `--run-loop` or `--run-sequence`).
///
/// `tcode` should be the resolved (already uppercased) TCode name from CLI
/// overrides. For 149, `tcode_run_type` is optional: omitted / empty / `none`
/// runs the regular plant-loop flow; `rcv` / `mat` / `tsp` select sub-flows.
pub fn run_single_tcode_unattended(
    session: &GuiSession,
    tcode: &str,
    tcode_run_type: Option<&str>,
    skip_sap_check: bool,
) -> Result<()> {
    println!("Starting single-shot TCode execution...");

    if !skip_sap_check {
        let transaction = session.info()?.transaction()?;
        if transaction.contains("S000") {
            return Err(anyhow::anyhow!("Not logged into SAP. Please log in first."));
        }
    }

    if let Some(line) = cli_overrides().summary_line() {
        println!("CLI overrides applied (these win over config.toml): {line}");
    }

    println!("Running TCode '{tcode}' once...");

    // Activate the TCode (start_at_main=true, exit_existing=true) just like the
    // loop runner does so we don't pile up sessions.
    if !crate::utils::sap_tcode_utils::check_tcode(session, tcode, Some(true), Some(true))? {
        return Err(anyhow::anyhow!("Failed to activate TCode '{tcode}'"));
    }

    match tcode {
        "VL06O" => crate::vl06o_module::run_vl06o_auto(session)?,
        "VT11" => crate::vt11_module::run_vt11_auto(session)?,
        "ZVT11" => crate::zvt11_module::run_zvt11_auto(session)?,
        "ZMDESNR" => crate::zmdesnr_module::run_zmdesnr_auto(session)?,
        "LX03" => crate::lx03_module::run_lx03_auto(session)?,
        "MM60" => crate::mm60_module::run_mm60_auto(session)?,
        "LT03" => crate::lt03_module::run_lt03_auto(session)?,
        "Y_DN3_47000149" => {
            let run_type = tcode_run_type.map(|s| s.to_ascii_lowercase());
            match run_type.as_deref() {
                Some("rcv") => {
                    println!("Running 149 RCV auto...");
                    crate::y_149_rcv_module::run_149_rcv_auto(session)?;
                }
                Some("mat") | Some("tsp") => {
                    println!("Running 149 Material Not TSP auto...");
                    crate::y_149_material_module::run_149_material_auto(session)?;
                }
                Some("none") | Some("") | None => {
                    println!("Running 149 regular auto...");
                    crate::y_149_module::run_149_auto(session)?;
                }
                Some(other) => {
                    return Err(anyhow::anyhow!(
                        "Unknown --tcode-run-type='{other}'. Use rcv | mat | tsp | none \
                         (omit or none = regular plant-loop 149)."
                    ));
                }
            }
        }
        other => {
            return Err(anyhow::anyhow!(
                "Single-shot mode does not support TCode '{other}'. Supported: \
                 VT11, ZVT11, VL06O, ZMDESNR, LX03, MM60, Y_DN3_47000149."
            ));
        }
    }

    println!("Single-shot TCode execution completed.");
    Ok(())
}

/// Run a headless report (`--rname`/`--run-date`) once. No prompts; any failure (including
/// "no data") is an `Err`, which the binary turns into a non-zero exit code.
pub fn run_rname_unattended(
    session: &GuiSession,
    rname: &str,
    date: &crate::abc::run::RunDate,
    skip_sap_check: bool,
) -> Result<()> {
    println!("Starting unattended report '{rname}'...");

    if !skip_sap_check {
        let transaction = session.info()?.transaction()?;
        if transaction.contains("S000") {
            return Err(anyhow::anyhow!("Not logged into SAP. Please log in first."));
        }
    }

    if let Some(line) = cli_overrides().summary_line() {
        println!("CLI overrides applied (these win over config.toml): {line}");
    }

    let opts = crate::abc::iterate::IterOpts::from_overrides();
    if cli_overrides().iterate_loop {
        return crate::abc::iterate::run_iteration(session, rname, date, opts).map(|_| ());
    }

    // single run: honours --skip-existing (a --no-sap run never reaches a session)
    let today = crate::utils::cli_overrides::effective_today();
    crate::abc::iterate::run_single_with(
        &mut crate::abc::iterate::RealDayRunner { session },
        rname,
        date,
        opts,
        today,
    )
    .map(|_| ())
}

/// Entry of `--rname` in the binary: reuses existing outputs without touching SAP when the flags
/// allow it (`--no-sap`, or `--skip-existing` with everything present); `live` (keep-awake, SAP
/// connection and [`run_rname_unattended`]) is only called when SAP is really needed.
pub fn run_rname_entry(
    rname: &str,
    date: &crate::abc::run::RunDate,
    live: impl FnOnce() -> Result<()>,
) -> Result<()> {
    let o = cli_overrides();
    crate::abc::iterate::run_rname_routed(
        &mut crate::abc::iterate::OfflineDayRunner,
        rname,
        date,
        o.iterate_loop,
        crate::abc::iterate::IterOpts::from_overrides(),
        crate::utils::cli_overrides::effective_today(),
        live,
    )
}

/// Initialize SAP connection for unattended execution
pub fn init_sap_connection() -> Result<(
    SAPComInstance,
    SAPWrapper,
    GuiApplication,
    GuiConnection,
    GuiSession,
)> {
    let r = init_sap_connection_inner();
    // footer of the full-screen shell (no-op without one)
    sap_automation::shell::set_sap_status(if r.is_ok() {
        sap_automation::shell::SapStatus::Connected(None)
    } else {
        sap_automation::shell::SapStatus::Disconnected
    });
    r
}

fn init_sap_connection_inner() -> Result<(
    SAPComInstance,
    SAPWrapper,
    GuiApplication,
    GuiConnection,
    GuiSession,
)> {
    crate::utils::cli_overrides::set_unattended(true);
    println!("Initializing SAP connection for unattended execution...");

    // Initialize COM environment
    let com_instance = SAPComInstance::new()?;
    println!("✓ COM environment initialized");

    // Get SAP wrapper
    let wrapper = com_instance.sap_wrapper()?;
    println!("✓ SAP wrapper obtained");

    // Get the scripting engine
    let engine = wrapper.scripting_engine()?;
    println!("✓ Scripting engine obtained");

    use crate::utils::cli_overrides::NewConnMode;
    let mode = crate::utils::cli_overrides::new_conn_mode();
    if matches!(mode, NewConnMode::Logon | NewConnMode::Sso) {
        // a brand-new connection through SAP Logon; connection 0 (the macro's) is never touched
        let (connection, session) =
            sap_automation::new_conn::open_logon_connection(&engine, mode == NewConnMode::Sso)?;
        println!("✓ SAP session obtained");
        println!("SAP connection initialized successfully.");
        return Ok((com_instance, wrapper, engine, connection, session));
    }

    // Get connection or create a new one
    let connection = get_or_create_connection(&engine)?;
    println!("✓ SAP connection established");

    // Get the first session, or (--new-conn) a NEW window that is closed again at the end of the
    // process (`new_conn::CloseOnDrop` in main); never falls back to the existing session.
    let session = if mode == NewConnMode::Window {
        sap_automation::new_conn::open_new_session(&connection)?
    } else {
        let children = GuiConnectionExt::children(&connection)?;
        let element = children.element_at(0)?;
        element
            .downcast()
            .ok_or_else(|| anyhow::anyhow!("Failed to get SAP session"))?
    };
    println!("✓ SAP session obtained");

    println!("SAP connection initialized successfully.");
    Ok((com_instance, wrapper, engine, connection, session))
}
