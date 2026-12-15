use anyhow::{anyhow, Result};
use chrono::{Datelike, NaiveDate};
use clap::{Parser, Subcommand};

use crate::utils::cli_overrides::{CliOverrides, OutputFormat};

#[derive(Parser)]
#[command(name = "sap_automation")]
#[command(about = "SAP GUI Automation utilities")]
#[command(version)]
#[command(group(clap::ArgGroup::new("run_target").args(["rname", "run_plan"]).multiple(true)))]
pub struct Cli {
    #[command(subcommand)]
    pub command: Option<Commands>,

    /// Run the loop configuration unattended (alias for the `run-loop` subcommand)
    #[arg(long = "run-loop", conflicts_with = "run_sequence")]
    pub run_loop: bool,

    /// Run the sequence configuration unattended (alias for the `run-sequence` subcommand)
    #[arg(long = "run-sequence", conflicts_with = "run_loop")]
    pub run_sequence: bool,

    /// Feasibility test: open one new SAP session per tcode of `--tcodes` and start each
    /// tcode in its own session at the same time (no exports).
    #[arg(
        long = "test",
        hide = true,
        requires = "tcodes",
        conflicts_with_all = ["run_loop", "run_sequence", "rname", "tcode"]
    )]
    pub test: bool,

    /// Comma-separated tcodes for `--test`, e.g. `zvt11,vt11` (2 to 6).
    #[arg(long, hide = true, value_name = "T1,T2", requires = "test")]
    pub tcodes: Option<String>,

    /// PARALLEL SESSIONS for `--rname`: repeat `--rname` (`--rname xdock --rname k2xx`, 2 to 6)
    /// and each report runs its single-run flow for `--run-date` in its own NEW SAP session at
    /// the same time (sessions are created and closed by the tool; max 6 per connection,
    /// counting the ones already open; export files get a `-s<N>` session tag). Accepts bare /
    /// `true` / `1` / `yes`. Opt-in: without it several reports run one after another. The number of
    /// sessions follows the work: one per `--rname`, or with `--loop` one per day of the range
    /// (at most 6, fewer if some windows are already open); `--conn-count` sets it explicitly.
    /// Not combinable with `--no-sap`, `--skip-existing`, `--with-prereqs` or `--use-clipboard`
    /// (one shared Windows clipboard); parallel several `--rname` can't be combined with `--loop`.
    #[arg(
        long = "multi-conn",
        value_name = "BOOL",
        num_args = 0..=1,
        default_missing_value = "true",
        value_parser = clap::builder::BoolishValueParser::new(),
        conflicts_with_all = ["no_sap", "skip_existing", "with_prereqs"]
    )]
    pub multi_conn: Option<bool>,

    /// PARALLEL DAYS for `--rname ... --loop`: run the days of the range or week on exactly N new
    /// SAP sessions at the same time (2 to 6; max 6 per connection, counting the ones already
    /// open). Implies parallel mode (`--multi-conn` with `--loop` picks N itself: one per day).
    /// The sessions stay open and take the next day when free (reused, not respawned); with
    /// `--merge` the merge runs once at the end. Same policy as the sequential loop: a day without
    /// data is skipped, any other error stops new days and nothing is merged. Opt-in; not
    /// combinable with `--no-sap` or `--use-clipboard` (shared clipboard).
    #[arg(
        long = "conn-count",
        value_name = "N",
        value_parser = clap::value_parser!(u8).range(2..=6),
        conflicts_with_all = ["no_sap"]
    )]
    pub conn_count: Option<u8>,

    /// Work in a NEW SAP window instead of the current session, so a macro or another process
    /// using that session is not disturbed. Bare / `true` / `1` / `yes` / `window`: a new window
    /// (session) on the existing connection; the existing session must be idle, otherwise the
    /// run stops after 20 s with a "session is busy" error. `logon`: a brand-new CONNECTION
    /// opened through the SAP Logon window (entry and credentials from `[new_conn]` and a
    /// prompt / saved file, a different SAP user than the macro's), which works while the
    /// other session is busy. `sso`: the same new connection, but the SAP Logon entry is started
    /// with plain Enter and SAP logs the Windows user in itself (no saved login, no
    /// `--new-conn-user`; a notice popup about earlier failed logons is confirmed; a logon screen
    /// that stays is an error). What the run opened is closed again when it ends (success, error or
    /// Ctrl-C), only that. Export file names get a session tag. Applies to unattended runs
    /// (`--rname`, `--tcode`, `--run-loop`, `--run-sequence`), not to the interactive menu. Not
    /// combinable with `--multi-conn`, `--conn-count`, `--use-clipboard` (one shared Windows
    /// clipboard) or `--create-layout`; with `--no-sap` nothing is opened. `--new-conn=logon`
    /// alone (no run directive) only saves a login: it lists the saved ones, asks for user and
    /// password and a name (`--new-conn-user NAME` = the name), and never touches SAP.
    #[arg(
        long = "new-conn",
        value_name = "MODE",
        num_args = 0..=1,
        default_missing_value = "window",
        value_parser = crate::utils::cli_overrides::NewConnMode::parse,
        conflicts_with_all = ["multi_conn", "conn_count"]
    )]
    pub new_conn: Option<crate::utils::cli_overrides::NewConnMode>,

    /// Which saved login `--new-conn=logon` uses, unattended: a case-insensitive wildcard
    /// pattern (`*`, `?`, e.g. `hj*`) matched against the identifier (the name it was saved
    /// under) and the SAP user id stored in it; an exact identifier wins, several matches are an
    /// error (a menu on a terminal). Without it: the only saved login, else a menu on a
    /// terminal, else an error listing the saved logins. Also settable as `user` in
    /// `[new_conn]`; the flag wins.
    #[arg(long = "new-conn-user", value_name = "ID", requires = "new_conn", value_parser = parse_nonempty)]
    pub new_conn_user: Option<String>,

    /// Skip SAP connection check (for testing)
    #[arg(long, default_value = "false")]
    pub skip_sap_check: bool,

    /// Keep the system awake during execution
    #[arg(long, default_value = "false")]
    pub keep_awake: bool,

    /// Run a headless report by name (see `--run-date`), e.g. `--rname=mustgo`. Drives all
    /// SAP steps of the report unattended and writes TSV outputs under the reports dir.
    /// Cannot be combined with --run-loop / --run-sequence / per-tcode flags.
    /// SEVERAL reports: a list (`--rname xdock,misc,toyota`, spaces after the commas are fine)
    /// or a repeated `--rname`. They run one after another with the same flags; a failed report
    /// does not stop the next ones and the exit code is non-zero. Add `--multi-conn` to run
    /// them at the same time in parallel sessions instead.
    #[arg(
        long,
        value_name = "NAME[,NAME...]",
        action = clap::ArgAction::Append,
        num_args = 1..,
        value_delimiter = ',',
        requires = "run_date",
        conflicts_with_all = ["run_loop", "run_sequence"]
    )]
    pub rname: Vec<String>,

    /// Suffix of the report output folders of `--rname`: `--out-suffix cs` writes (and reads)
    /// `<reports_dir>\<folder>\<date>\xdock_cs\` instead of `...\xdock\`, for every report of
    /// the run. A `_` is added unless the value starts with `_` or `-`. File names are
    /// unchanged. Give it again with `--skip-existing` / `--no-sap` to find those outputs.
    #[arg(long = "out-suffix", value_name = "TEXT", requires = "rname")]
    pub out_suffix: Option<String>,

    /// Top-level output folder of `--rname` instead of the report's own (`ABC`, `INV`, ...):
    /// `--out-folder scorecard` writes `<reports_dir>\scorecard\<date>\<rname>\`. Letters, digits,
    /// `_` and `-` only. Give it again with `--skip-existing` / `--no-sap` to find those outputs.
    #[arg(long = "out-folder", value_name = "NAME", requires = "rname")]
    pub out_folder: Option<String>,

    /// Run date of --rname: `YYYY-MM-DD`, `YYYY-MM-DD..YYYY-MM-DD`, or a week `WK45` /
    /// `WK45/2026` (Sunday..Saturday, Excel WEEKNUM). A range or week is one run.
    #[arg(long, value_name = "DATE|A..B|WKnn", requires = "run_target")]
    pub run_date: Option<String>,

    /// META RUN: run the plan `[plan.<NAME>]` of config.toml for `--run-date`. Its jobs (one saved
    /// SAP login each, `--new-conn=logon`) run in parallel, the steps of a job one after another;
    /// every step is a child process of this exe running `--rname ...` for that login, with
    /// `loop` / `merge` / `out_suffix` / `output_format` from the plan. Child output comes back
    /// prefixed `[login step]`; the logins must be saved (no prompts). See COMMAND_LINE_USAGE.md.
    #[arg(
        long = "run-plan",
        value_name = "NAME",
        conflicts_with_all = ["rname", "tcode", "new_conn", "iterate_loop", "merge", "no_sap",
            "skip_existing", "with_prereqs", "multi_conn", "conn_count", "out_suffix",
            "out_folder"]
    )]
    pub run_plan: Option<String>,

    /// With `--run-plan`: run only the jobs whose login matches (wildcards, case-insensitive) or
    /// whose 1-based number is given; repeat or comma-separate.
    #[arg(
        long = "plan-job",
        value_name = "LOGIN|N",
        requires = "run_plan",
        value_delimiter = ','
    )]
    pub plan_job: Vec<String>,

    /// With `--run-plan`: print the command of every step and start nothing.
    #[arg(long = "plan-dry-run", requires = "run_plan")]
    pub plan_dry_run: bool,

    /// Per-day runs of a `--rname` report: every day of the `--run-date` range or week runs as
    /// its own single-day run (prerequisite reports first, e.g. repack: k2xx, relabel, repack).
    /// A day without data is skipped, any other error stops the iteration. Needs a range or
    /// week. Unrelated to `--run-loop` (the config-driven tcode loop).
    #[arg(
        long = "loop",
        requires = "rname",
        conflicts_with_all = ["run_loop", "run_sequence"]
    )]
    pub iterate_loop: bool,

    /// With `--loop`: after the per-day runs, merge the outputs into one `.xlsx` per report
    /// (all tables as sheets, a `run_date` column). Unrelated to `--run-loop` / `--iterations`.
    #[arg(long = "merge", requires = "iterate_loop")]
    pub merge: bool,

    /// STRICT OFFLINE for `--rname`: SAP is never touched (no session is created, SAP GUI may be
    /// closed). The final TSVs of the report and its prerequisites must already exist for every
    /// day (all output tables), else it is an error listing what is missing. With `--loop
    /// --merge` it re-merges an exported week; with `--loop` alone or a single date it only
    /// verifies the files. Use `--output-date` for the date folder. A single run checks only
    /// the report itself unless `--with-prereqs` is given. With `--output-format=xlsx` the plain
    /// per-run workbook `<DATE>_<RNAME>.xlsx` of each verified report is rebuilt from its TSV
    /// files (no SAP, no re-processing; an existing workbook is replaced). Not combinable with
    /// `--skip-existing`.
    #[arg(long = "no-sap", requires = "rname", conflicts_with = "skip_existing")]
    pub no_sap: bool,

    /// When the run ends, open every `.xlsx` workbook it wrote (single, merged or rebuilt offline)
    /// with the default program, i.e. Excel. Needs `--output-format=xlsx`. With `--run-plan`
    /// every step opens its own workbooks when it ends.
    #[arg(long = "open-output")]
    pub open_output: bool,

    /// Open `config.toml` (working directory) in the default editor and exit. Nothing else runs.
    #[arg(long = "open-config", conflicts_with_all = ["rname", "tcode", "run_plan", "run_loop", "run_sequence"])]
    pub open_config: bool,

    /// RESUME for `--rname`: a day+report whose output tables are ALL present is not run again
    /// ("exists, skipped"); SAP only runs for what is missing or incomplete (e.g. after a hard
    /// error stop). Skipped days still count for the summary and `--merge`. Works with `--loop`
    /// and for a single run (which considers only the report itself unless `--with-prereqs` is
    /// given). Not combinable with `--no-sap`.
    #[arg(long = "skip-existing", requires = "rname")]
    pub skip_existing: bool,

    /// SINGLE runs of `--rname`: also cover the report's prerequisite chain for that one date,
    /// in order (relabel: k2xx, relabel; repack: k2xx, relabel, repack), never anything
    /// downstream. No data in a chain member skips the rest of the chain. `--loop` already
    /// includes the prerequisites, so this flag has no extra effect there. With `--skip-existing`
    /// only the incomplete chain members run. With `--no-sap` EVERY chain member must already
    /// be on disk, else it is an error listing what is missing (nothing can be generated
    /// without SAP). Needs `--rname`; unrelated to `--run-loop` / `--run-sequence` /
    /// `--iterations`.
    #[arg(long = "with-prereqs", requires = "rname")]
    pub with_prereqs: bool,

    /// Date folder of the outputs (`<reports_dir>\<folder>\<DATE>\<rName>\...`) to read and
    /// write instead of today's, `YYYY-MM-DD`. For `--rname` runs, `--loop`, `--merge`,
    /// `--skip-existing` and `--no-sap` (relabel / repack re-read the k2xx / relabel TSVs of this
    /// folder too).
    #[arg(long, value_name = "YYYY-MM-DD", requires = "rname")]
    pub output_date: Option<String>,

    /// Override target TCode (case-insensitive: vt11, VL06O, y_dn3_47000149, ...).
    /// On its own runs the TCode auto-flow once. With --run-loop, drives the loop.
    #[arg(long)]
    pub tcode: Option<String>,

    /// Override layout for the target TCode.
    #[arg(long)]
    pub layout: Option<String>,

    /// CREATE AN ALV LAYOUT in SAP from the column list of `[layouts.<TCODE>.<NAME>]` in
    /// config.toml (needs `--tcode`; VT11, VL06O, LT23, LX03, LX02, ZMDESNR, ZVT11,
    /// Y_DN3_47000149). Works on the CURRENT screen of the attached SAP session: run the report
    /// in SAP so its result list is displayed, then run this command. A layout that already
    /// exists in SAP is skipped (exit code 0) unless `--overwrite` is given. Never prompts.
    #[arg(
        long = "create-layout",
        value_name = "NAME",
        requires = "tcode",
        conflicts_with_all = ["run_loop", "run_sequence", "rname", "layout"]
    )]
    pub create_layout: Option<String>,

    /// With `--create-layout`: replace the layout when it already exists in SAP (default: it is
    /// left unchanged and reported as "exists, skipped").
    #[arg(long, requires = "create_layout")]
    pub overwrite: bool,

    /// AUTO-CREATE MISSING LAYOUTS in export runs: when the layout an export run wants is not
    /// found in SAP and `[layouts.<TCODE>.<NAME>]` exists in config.toml, create and save it and
    /// carry on. Bare flag, `true`, `1`, `yes` or `on` enables it. Default off (a missing layout
    /// is then an error or a prompt as before). Overrides `[global] create_missing_layout`.
    #[arg(
        long = "create-missing-layout",
        value_name = "BOOL",
        num_args = 0..=1,
        default_missing_value = "true",
        value_parser = clap::builder::BoolishValueParser::new()
    )]
    pub create_missing_layout: Option<bool>,

    /// Override variant for the target TCode.
    #[arg(long)]
    pub variant: Option<String>,

    /// Override export type for the target TCode (0=unconverted, 1=text-tabs, 2=rich-text, 3=HTML, 4=clipboard).
    #[arg(long)]
    pub export_type: Option<u8>,

    /// Override TCode run-type for 149 reports: `rcv` | `mat` | `tsp` | `none`.
    /// Optional; omit or `none` runs the regular plant-loop 149 flow.
    #[arg(long)]
    pub tcode_run_type: Option<String>,

    /// Comma-separated plant list for regular 149 (e.g. `PLT1,PLT2`).
    /// Overrides `[tcode.y_dn3_47000149].plants` in config.toml.
    #[arg(long, value_name = "LIST")]
    pub plants: Option<String>,

    /// Override iterations for --run-loop / --run-sequence (0 = infinite).
    #[arg(long)]
    pub iterations: Option<usize>,

    /// Override seconds between sequence steps (--run-sequence only).
    #[arg(long)]
    pub interval_seconds: Option<u64>,

    /// Override seconds between iterations of --run-loop / --run-sequence.
    #[arg(long)]
    pub delay_seconds: Option<u64>,

    /// Override [global].reports_dir.
    #[arg(long)]
    pub reports_dir: Option<String>,

    /// Override [global].date_format (e.g. yyyy-mm-dd, mm/dd/yyyy, dd-mm-yy).
    #[arg(long)]
    pub date_format: Option<String>,

    /// Override [global].timezone (e.g. UTC, MDT, America/Denver).
    #[arg(long)]
    pub timezone: Option<String>,

    // ---- per-tcode delivery / shipment / date filter overrides ----
    /// Filter the report by date range (true|false).
    #[arg(long, value_name = "BOOL")]
    pub by_date: Option<bool>,

    /// Filter the report by delivery numbers (VT11 | ZVT11 | VL06O) (true|false).
    #[arg(long, value_name = "BOOL")]
    pub by_delivery: Option<bool>,

    /// Filter the report by shipment numbers — VL06O ONLY (true|false).
    #[arg(long, value_name = "BOOL")]
    pub by_shipment: Option<bool>,

    /// VT11/ZVT11 limiter type. Currently only `date_range` is implemented;
    /// other values are accepted but no-ops.
    #[arg(long)]
    pub limiter: Option<String>,

    /// VT11 ONLY: actual shipment end ("closed") date, field `K_DATEN`. `YYYY-MM-DD`,
    /// `YYYY-MM-DD..YYYY-MM-DD`, or a week `WK45` / `WK45/2026` (Sunday..Saturday, Excel
    /// WEEKNUM). Independent of --by-date; may be combined with --vt11-created-date.
    #[arg(long, value_name = "DATE|A..B|WKnn")]
    pub vt11_closed_date: Option<String>,

    /// VT11 ONLY: creation date, field `K_ERDAT`. Same formats as --vt11-closed-date.
    #[arg(long, value_name = "DATE|A..B|WKnn")]
    pub vt11_created_date: Option<String>,

    /// Inclusive date-range start in ISO format (YYYY-MM-DD).
    #[arg(long, value_name = "YYYY-MM-DD")]
    pub date_start: Option<String>,

    /// Inclusive date-range end in ISO format (YYYY-MM-DD).
    #[arg(long, value_name = "YYYY-MM-DD")]
    pub date_end: Option<String>,

    /// Where to read delivery numbers from. A bare slug like `vt11` is
    /// resolved to `<reports_dir>\<slug-lowercased>\` (newest file). A path
    /// like `C:\out\dn.csv` or `./out.xlsx` is used literally.
    #[arg(long)]
    pub delivery_file: Option<String>,

    /// Header column to read for delivery numbers. Default `Delivery`.
    /// Only used when --delivery-file points at a header CSV/XLSX.
    #[arg(long)]
    pub delivery_col: Option<String>,

    /// MM60 ONLY: LX03 export the material list is read from (`.txt` or `.xlsx`). A path is
    /// used literally (a directory = its newest file); a bare slug like `lx03` is
    /// `<reports_dir>\<slug>`. Default: newest file in the LX03 export dir (honours
    /// --rname-dir). Overrides `[tcode.MM60].lx03_file`.
    #[arg(long, value_name = "SLUG|PATH")]
    pub lx03_file: Option<String>,

    /// Where to read shipment numbers from (VL06O only). Same resolution as
    /// --delivery-file.
    #[arg(long)]
    pub shipment_file: Option<String>,

    /// Header column to read for shipment numbers. Default `Shipment Number`.
    #[arg(long)]
    pub shipment_col: Option<String>,

    /// VT11 ONLY: treat a "no display authorization" status-bar message as harmless
    /// (true|false). Overrides `[tcode.VT11].ignore_display_error`.
    #[arg(long, value_name = "BOOL", num_args = 0..=1, default_missing_value = "true")]
    pub ignore_display_error: Option<bool>,

    /// Subdirectory for exports. Relative paths (`./mustgo`, `mustgo`) are placed under
    /// the reports dir and files go to `{reports_dir}\<rname-dir>\{tcode}`. An absolute
    /// path is used as is: `<rname-dir>\{tcode}`.
    #[arg(long, value_name = "DIR")]
    pub rname_dir: Option<String>,

    /// ZMDESNR ONLY: send vkey 3 (back) after export, before layout selection
    /// (true|false). Overrides `[tcode.ZMDESNR].pre_export_back`.
    #[arg(long, value_name = "BOOL")]
    pub pre_export_back: Option<bool>,

    /// Fill multi-selection popups (delivery / shipment / TO / material numbers, ...) from the
    /// Windows clipboard (SAP "upload from clipboard", Shift+F12) instead of entering the values
    /// row by row with Page Down. Bare flag, `true`, `1`, `yes` or `on` enables it; default off.
    /// The paste is verified and falls back to the row-by-row entry if it did not take.
    #[arg(
        long,
        value_name = "BOOL",
        num_args = 0..=1,
        default_missing_value = "true",
        value_parser = clap::builder::BoolishValueParser::new()
    )]
    pub use_clipboard: Option<bool>,

    /// Output format of a headless `--rname` report run: `tsv` (default) writes the TSV
    /// files only; `xlsx` writes the TSV files (always the canonical output) AND one
    /// `<DATE>_<RNAME>.xlsx` workbook next to them with every output table as a sheet.
    #[arg(long, value_enum, value_name = "FORMAT")]
    pub output_format: Option<OutputFormat>,

    /// ZMDESNR ONLY: which results tab to select (e.g. 2, 7). Overrides
    /// `[tcode.ZMDESNR].tab_number`. When neither this flag nor config sets a
    /// value, the in-code default is 2. The tab is selected only AFTER the
    /// variant is applied because SAP GUI requires plant (WERKS) to be valid
    /// before tab switching works.
    #[arg(long, value_name = "N")]
    pub tab_number: Option<i32>,

    /// ZMDESNR ONLY: storage bin filter (e.g. `64EP*`). Sets LGPLA-LOW and
    /// skips delivery paste. Overrides `[tcode.ZMDESNR].bin_filter`. Quote the
    /// value in PowerShell so `*` is not expanded (`--bin-filter="64EP*"`).
    #[arg(long, value_name = "BIN")]
    pub bin_filter: Option<String>,

    /// LT03 ONLY (`--tcode lt03`): shipment numbers to create transfer orders for, comma separated.
    /// Per shipment: VL06O -> ZMDESNR by material -> LT03 per delivery. See also
    /// `--shipments-file` and `--shipments-clipboard`; without any of them the shipment_number
    /// column of the newest VT11 export is used.
    #[arg(long, value_name = "N1,N2", value_delimiter = ',', num_args = 1..)]
    pub shipments: Vec<String>,

    /// LT03 ONLY: file with the shipment numbers (`.txt` one per line, `.tsv`/`.xlsx` with a
    /// `shipment_number` column). `-` reads standard input, e.g.
    /// `Get-Clipboard | sap_automation --tcode lt03 --shipments-file -`.
    #[arg(long, value_name = "PATH|-")]
    pub shipments_file: Option<String>,

    /// LT03 ONLY: read the shipment numbers from the Windows clipboard once at start.
    #[arg(long)]
    pub shipments_clipboard: bool,

    /// LT03 ONLY: drive SAP up to the stock screen of every material and show what would be
    /// picked, but enter no quantity and create no transfer order.
    #[arg(long)]
    pub dry_run: bool,

    /// LT03 ONLY: bin pick strategy `fifo`, `lifo`, `load_balance` or `sequential` (default).
    /// Overrides `[tcode.LT03].bin_pick_strategy`.
    #[arg(long, value_name = "STRATEGY")]
    pub bin_pick_strategy: Option<String>,

    /// LT03 ONLY: maximum goods receipt age in days of a bin (fifo/lifo only; 0 = off).
    #[arg(long, value_name = "DAYS")]
    pub age_cutoff: Option<u32>,

    /// LT03 ONLY: allow bins of other ship-tos when the ship-to bins cannot cover the quantity.
    #[arg(
        long,
        value_name = "BOOL",
        num_args = 0..=1,
        default_missing_value = "true",
        value_parser = clap::builder::BoolishValueParser::new()
    )]
    pub allow_relabel: Option<bool>,

    /// LT03 ONLY: apply the blocked-stock (blacklist) rules from the stock DB.
    #[arg(
        long,
        value_name = "BOOL",
        num_args = 0..=1,
        default_missing_value = "true",
        value_parser = clap::builder::BoolishValueParser::new()
    )]
    pub skip_blacklist: Option<bool>,

    /// LT03 ONLY: `skip_if_any` (default: a material with blocked stock is skipped) or
    /// `allow_material_skip_bins` (only the blocked bins are skipped).
    #[arg(long, value_name = "POLICY")]
    pub blacklist_material_policy: Option<String>,

    /// LT03 ONLY: open the table of the last `--dry-run` again (scrollable viewer, then the plain
    /// table). Reads `dryrun_picks.tsv` of the newest run; does not touch SAP.
    #[arg(long = "show-last")]
    pub show_last: bool,

    /// LT03 ONLY: write the HTML summary (results, picks, log and the source tables in one file)
    /// of a run that is already on disk; does not touch SAP. `--summarize` looks at today's
    /// `MANUAL_TO` folder, `--summarize=YYYY-MM-DD` at that day's. With several runs of the day
    /// the list is shown (summarized / not yet summarized) and you pick one; without a terminal
    /// every run that has no summary yet is summarized. Every new run writes its summary itself.
    #[arg(
        long,
        value_name = "YYYY-MM-DD",
        num_args = 0..=1,
        require_equals = true,
        default_missing_value = "today"
    )]
    pub summarize: Option<String>,

    /// LT03 ONLY: ship-to of a delivery with several ship-tos: `first` (default) or `majority`.
    /// Overrides `[abc.manual_to].shipto_strategy`.
    #[arg(long, value_name = "STRATEGY")]
    pub shipto_strategy: Option<String>,

    /// LT03 ONLY: one VL06O per shipment (every delivery then knows its shipment) instead of one
    /// VL06O with all shipments. Overrides `[abc.manual_to].vl06o_per_shipment`.
    #[arg(
        long,
        value_name = "BOOL",
        num_args = 0..=1,
        default_missing_value = "true",
        value_parser = clap::builder::BoolishValueParser::new()
    )]
    pub vl06o_per_shipment: Option<bool>,

    /// LT03 ONLY: fifo/lifo with bins that have no goods receipt date: continue sequentially
    /// (default, never asks). Overrides `[abc.manual_to].proceed_without_gr`.
    #[arg(
        long,
        value_name = "BOOL",
        num_args = 0..=1,
        default_missing_value = "true",
        value_parser = clap::builder::BoolishValueParser::new()
    )]
    pub proceed_without_gr: Option<bool>,

    /// LT03 ONLY: safer pick entry. The stock table is read once and the picks planned; then the
    /// picks are entered in row order (no scrolling back and forth), every row is checked first
    /// (bin, available and selected quantity as read, typed value read back), and the table is
    /// re-read to verify before the material is kept. Any mismatch cancels that material only
    /// (logged `Pick Pass Aborted` / `Pick Verification Failed`). Default off. Overrides
    /// `[abc.manual_to].two_pass`.
    #[arg(
        long = "lt03-two-pass",
        value_name = "BOOL",
        num_args = 0..=1,
        default_missing_value = "true",
        value_parser = clap::builder::BoolishValueParser::new()
    )]
    pub lt03_two_pass: Option<bool>,

    /// LT03 ONLY: how SAP shows dates, e.g. `mm/dd/yyyy` (the GR date column). A date that starts
    /// with a four-digit year is always read as year-month-day. Overrides
    /// `[abc.manual_to].sap_date_format` (default: `[global] date_format`).
    #[arg(long = "lt03-sap-date-format", value_name = "FORMAT")]
    pub lt03_sap_date_format: Option<String>,

    /// LT03 ONLY: SAP variant of the final VT11 step (`--lt03-show-vt11`). Overrides
    /// `[abc.manual_to].vt11_variant`. Without a variant the step is not run.
    #[arg(long = "lt03-vt11-variant", value_name = "NAME")]
    pub lt03_vt11_variant: Option<String>,

    /// LT03 ONLY: after a real run, open VT11 with the variant of `--lt03-vt11-variant`, paste the
    /// run's shipments (via the clipboard), execute and tick all shipment checkmarks. Default off
    /// (nothing changes). Overrides `[abc.manual_to].show_vt11`.
    #[arg(
        long = "lt03-show-vt11",
        value_name = "BOOL",
        num_args = 0..=1,
        default_missing_value = "true",
        value_parser = clap::builder::BoolishValueParser::new()
    )]
    pub lt03_show_vt11: Option<bool>,

    /// LT03 ONLY: show-shipments-only mode for a calling program. Skips VL06O, ZMDESNR and LT03:
    /// opens VT11 with `--lt03-vt11-variant`, pastes the given shipments (`--shipments`,
    /// `--shipments-file` (txt/csv/xlsx/json), `--shipments-clipboard` (plain or JSON text)),
    /// executes and ticks all shipment checkmarks, leaving SAP on that list. Needs a VT11 variant.
    /// With `--json` the last line is `{"kind":"show_shipments","ok":...}`.
    #[arg(long = "lt03-show-shipments-only")]
    pub lt03_show_shipments_only: bool,

    /// LT03 ONLY: warehouse number of LT03 (LTAK-LGNUM). Overrides `[abc.manual_to].warehouse`.
    #[arg(long = "lt03-warehouse", value_name = "WH")]
    pub lt03_warehouse: Option<String>,

    /// LT03 ONLY: SAP variant / layout of the VL06O step. Override `[abc.manual_to].vl06o_*`.
    #[arg(long = "lt03-vl06o-variant", value_name = "NAME")]
    pub lt03_vl06o_variant: Option<String>,
    #[arg(long = "lt03-vl06o-layout", value_name = "NAME")]
    pub lt03_vl06o_layout: Option<String>,

    /// LT03 ONLY: SAP variant / layout of the ZMDESNR (by material) step. Override
    /// `[abc.manual_to].zmdesnr_*`.
    #[arg(long = "lt03-zmdesnr-variant", value_name = "NAME")]
    pub lt03_zmdesnr_variant: Option<String>,
    #[arg(long = "lt03-zmdesnr-layout", value_name = "NAME")]
    pub lt03_zmdesnr_layout: Option<String>,

    /// LT03 ONLY: machine-readable outcome. The LAST line printed to stdout is one JSON object
    /// (`{"schema":1,"tcode":"LT03","ok":...}`): the run summary with the run folder, the
    /// effective settings and the files written; on an error `{"ok":false,"error":"..."}`.
    /// Everything before it is the normal human-readable output. Exit code is unchanged
    /// (0 = ok, non-zero = failure).
    #[arg(long = "json")]
    pub json: bool,

    /// LT03 ONLY: resume: deliveries with a green result today are not run again.
    #[arg(long = "lt03-resume")]
    pub lt03_resume: bool,

    /// Days added before the start and after the end of the run date range of every tcode that
    /// sets one (VT11, ZMDETPC). When omitted: 3 for ZMDETPC on a week run (`WK<n>`), else 0.
    /// Overrides `[abc.<report>] date_range_buffer`.
    #[arg(long, value_name = "DAYS", value_parser = clap::value_parser!(u32).range(0..=366))]
    pub date_range_buffer: Option<u32>,
}

#[derive(Subcommand)]
pub enum Commands {
    /// Run the loop configuration unattended
    #[command(name = "run-loop")]
    RunLoop {
        /// Skip SAP connection check (for testing)
        #[arg(long, default_value = "false")]
        skip_sap_check: bool,
        /// Keep the system awake during execution
        #[arg(long, default_value = "false")]
        keep_awake: bool,
    },

    /// Run the sequence configuration unattended
    #[command(name = "run-sequence")]
    RunSequence {
        /// Skip SAP connection check (for testing)
        #[arg(long, default_value = "false")]
        skip_sap_check: bool,
        /// Keep the system awake during execution
        #[arg(long, default_value = "false")]
        keep_awake: bool,
    },
}

impl Cli {
    pub fn parse() -> Self {
        <Cli as clap::Parser>::parse()
    }

    /// Project the parsed CLI into a [`CliOverrides`] suitable for the
    /// process-wide override slot. Surfaces parse errors for ISO dates so the
    /// user gets a clear message instead of silent fallback.
    pub fn to_overrides(&self) -> Result<CliOverrides> {
        let date_start = parse_iso_date_opt("--date-start", self.date_start.as_deref())?;
        let date_end = parse_iso_date_opt("--date-end", self.date_end.as_deref())?;
        let by_date = self.by_date;
        let vt11_closed_date = parse_run_date_opt("--vt11-closed-date", &self.vt11_closed_date)?;
        let vt11_created_date = parse_run_date_opt("--vt11-created-date", &self.vt11_created_date)?;

        let output_date = parse_iso_date_opt("--output-date", self.output_date.as_deref())?;

        // The process-wide override keeps the first report; main reads the whole list from
        // `Cli::rnames`. Every name is checked here, before anything runs.
        let names = self.rnames();
        let parallel = self.multi_conn == Some(true) || self.conn_count.is_some();
        if names.len() > 1 && parallel && self.iterate_loop {
            return Err(anyhow!(
                "several --rname can't be combined with --loop and parallel sessions (parallel \
                 days run one report: drop --multi-conn / --conn-count to run them in order)"
            ));
        }
        if !self.rname.is_empty() && names.is_empty() {
            return Err(anyhow!("--rname needs a report name"));
        }
        let (rname, run_date) =
            parse_rname_opts(names.first().map(String::as_str), self.run_date.as_deref())?;
        for name in names.iter().skip(1) {
            crate::abc::dispatch::check_report(name)
                .map_err(|e| anyhow!("Invalid --rname value: {e}"))?;
        }
        let out_suffix = parse_out_suffix(self.out_suffix.as_deref())?;
        let out_folder = match self.out_folder.as_deref().map(str::trim) {
            None => None,
            Some(f) => {
                crate::abc::registry::check_folder_name(f)
                    .map_err(|e| anyhow!("--out-folder: {e}"))?;
                Some(f.to_string())
            }
        };

        let lt03 = crate::utils::cli_overrides::Lt03Cli {
            shipments: self
                .shipments
                .iter()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect(),
            shipments_file: self.shipments_file.clone(),
            shipments_clipboard: self.shipments_clipboard,
            dry_run: self.dry_run,
            bin_pick_strategy: self.bin_pick_strategy.clone(),
            age_cutoff: self.age_cutoff,
            allow_relabel: self.allow_relabel,
            skip_blacklist: self.skip_blacklist,
            blacklist_material_policy: self.blacklist_material_policy.clone(),
            resume: self.lt03_resume,
            show_last: self.show_last,
            json: self.json,
            shipto_strategy: self.shipto_strategy.clone(),
            vl06o_per_shipment: self.vl06o_per_shipment,
            proceed_without_gr: self.proceed_without_gr,
            two_pass: self.lt03_two_pass,
            vt11_variant: self.lt03_vt11_variant.clone(),
            show_vt11: self.lt03_show_vt11,
            show_shipments_only: self.lt03_show_shipments_only,
            sap_date_format: self.lt03_sap_date_format.clone(),
            warehouse: self.lt03_warehouse.clone(),
            vl06o_variant: self.lt03_vl06o_variant.clone(),
            vl06o_layout: self.lt03_vl06o_layout.clone(),
            zmdesnr_variant: self.lt03_zmdesnr_variant.clone(),
            zmdesnr_layout: self.lt03_zmdesnr_layout.clone(),
            summarize: self.summarize.is_some(),
            summarize_date: match self.summarize.as_deref().map(str::trim) {
                None | Some("") | Some("today") => None,
                Some(d) => parse_iso_date_opt("--summarize", Some(d))?,
            },
        };
        let is_lt03 = self
            .tcode
            .as_deref()
            .is_some_and(|t| t.eq_ignore_ascii_case("lt03"));
        let lt03_flags = lt03.flag_names();
        if !lt03_flags.is_empty() && !is_lt03 {
            return Err(anyhow!(
                "{} only work with --tcode lt03",
                lt03_flags.join(", ")
            ));
        }
        if lt03.show_shipments_only
            && (self.multi_conn == Some(true) || self.conn_count.is_some() || lt03.resume)
        {
            return Err(anyhow!(
                "--lt03-show-shipments-only can't be combined with --multi-conn / --conn-count / --lt03-resume"
            ));
        }
        if let Some(s) = &lt03.shipto_strategy {
            if !["first", "majority"].contains(&s.trim().to_ascii_lowercase().as_str()) {
                return Err(anyhow!(
                    "--shipto-strategy must be `first` or `majority` (got `{s}`)"
                ));
            }
        }
        if let Some(s) = &lt03.bin_pick_strategy {
            crate::lt03_plan::Strategy::parse(s)?;
        }
        if (self.multi_conn == Some(true) || self.conn_count.is_some())
            && self.rname.is_empty()
            && !is_lt03
        {
            return Err(anyhow!(
                "--multi-conn / --conn-count need --rname (reports) or --tcode lt03 (shipments)"
            ));
        }
        if self.conn_count.is_some() && !self.iterate_loop && !is_lt03 {
            return Err(anyhow!(
                "--conn-count needs --loop (days of a range) or --tcode lt03 (shipments)"
            ));
        }

        if self.new_conn_user.is_some()
            && self.new_conn.unwrap_or_default() != crate::utils::cli_overrides::NewConnMode::Logon
        {
            return Err(anyhow!("--new-conn-user needs --new-conn=logon"));
        }
        if self.new_conn.unwrap_or_default() != crate::utils::cli_overrides::NewConnMode::Off {
            if self.use_clipboard == Some(true) {
                return Err(anyhow!(
                    "--new-conn can't be combined with --use-clipboard (one shared Windows clipboard)"
                ));
            }
            if self.create_layout.is_some() {
                return Err(anyhow!(
                    "--new-conn can't be combined with --create-layout (it works on the current screen of an existing session)"
                ));
            }
        }

        // --create-layout: the tcode must have a layout profile (clap enforces the pairing)
        if let Some(name) = &self.create_layout {
            if name.trim().is_empty() {
                return Err(anyhow!("--create-layout needs a layout name"));
            }
            let tcode = self.tcode.as_deref().unwrap_or_default();
            crate::utils::layout_create::profile_for(tcode)
                .map_err(|e| anyhow!("--create-layout: {e}"))?;
        }

        Ok(CliOverrides {
            lt03,
            rname,
            out_suffix,
            out_folder,
            run_date,
            tcode: self.tcode.as_ref().map(|s| s.to_uppercase()),
            layout: self.layout.clone(),
            variant: self.variant.clone(),
            export_type: self.export_type,
            iterations: self.iterations,
            interval_seconds: self.interval_seconds,
            delay_seconds: self.delay_seconds,
            tcode_run_type: self.tcode_run_type.clone(),
            plants: parse_plants_opt(self.plants.as_deref()),
            date_format: self.date_format.clone(),
            timezone: self.timezone.clone(),
            reports_dir: self.reports_dir.clone(),
            by_date,
            by_delivery: self.by_delivery,
            by_shipment: self.by_shipment,
            limiter: self.limiter.clone(),
            date_start,
            date_end,
            delivery_file: self.delivery_file.clone(),
            delivery_col: self.delivery_col.clone(),
            shipment_file: self.shipment_file.clone(),
            shipment_col: self.shipment_col.clone(),
            lx03_file: self.lx03_file.clone(),
            ignore_display_error: self.ignore_display_error,
            vt11_closed_date,
            vt11_created_date,
            rname_dir: self.rname_dir.clone(),
            pre_export_back: self.pre_export_back,
            tab_number: self.tab_number,
            bin_filter: self.bin_filter.clone(),
            date_range_buffer: self.date_range_buffer,
            use_clipboard: self.use_clipboard,
            output_format: self.output_format,
            iterate_loop: self.iterate_loop,
            merge: self.merge,
            no_sap: self.no_sap,
            skip_existing: self.skip_existing,
            with_prereqs: self.with_prereqs,
            new_conn: self.new_conn.unwrap_or_default(),
            new_conn_user: self.new_conn_user.clone(),
            output_date,
            create_layout: self.create_layout.clone(),
            overwrite: self.overwrite,
            create_missing_layout: self.create_missing_layout,
        })
    }
}

impl Cli {
    /// `--new-conn=logon` with no run directive (no report, tcode, loop, sequence, test, layout
    /// creation, run date or parallel flag, no subcommand): only save a login, nothing touches
    /// SAP and the interactive menu is not started.
    pub fn is_save_login_only(&self) -> bool {
        self.new_conn == Some(crate::utils::cli_overrides::NewConnMode::Logon)
            && self.no_run_directive()
    }

    /// `--new-conn=sso` with no run directive: open the SSO connection, leave it open, exit.
    /// (`--new-conn=logon --new-conn-user X` with a saved login X does the same; main decides
    /// that, it needs the saved files.)
    pub fn is_open_only_sso(&self) -> bool {
        self.new_conn == Some(crate::utils::cli_overrides::NewConnMode::Sso)
            && self.no_run_directive()
    }

    /// No report, tcode, loop, sequence, test, layout creation, run date, plan or parallel flag
    /// and no subcommand.
    pub fn no_run_directive(&self) -> bool {
        self.run_plan.is_none()
            && self.command.is_none()
            && !self.run_loop
            && !self.run_sequence
            && !self.test
            && self.rname.is_empty()
            && self.tcode.is_none()
            && self.create_layout.is_none()
            && self.run_date.is_none()
            && !self.iterate_loop
            && self.multi_conn.is_none()
            && self.conn_count.is_none()
    }

    /// The report names of `--rname`: trimmed, without the empty entries that `a, b` leaves
    /// behind and without repeats, in the order given.
    pub fn rnames(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for name in self.rname.iter().map(|n| n.trim()) {
            if !name.is_empty() && !out.iter().any(|n| n.eq_ignore_ascii_case(name)) {
                out.push(name.to_string());
            }
        }
        out
    }

    /// Cross-flag rules of `--rname` that need the parsed overrides (the pairing with
    /// `--run-date` and the conflict with `--run-loop`/`--run-sequence` are enforced by clap).
    pub fn validate_rname(&self, o: &CliOverrides) -> Result<()> {
        if o.rname.is_none() {
            return Ok(());
        }
        if self.command.is_some() {
            return Err(anyhow!(
                "--rname can't be combined with the run-loop / run-sequence subcommands"
            ));
        }
        let bad = o.per_tcode_flag_names();
        if !bad.is_empty() {
            return Err(anyhow!(
                "{} can't be used with --rname; the report flow sets its own variants/layouts \
                 (override them in the [abc.<report>] section of config.toml)",
                bad.join(", ")
            ));
        }
        if o.rname_dir.is_some() {
            return Err(anyhow!(
                "--rname-dir can't be used with --rname (outputs go under the reports dir)"
            ));
        }
        if o.iterate_loop {
            if let Some(d) = &o.run_date {
                if d.days().len() < 2 {
                    return Err(anyhow!(
                        "--loop needs a range or week (--run-date=A..B or WKnn), got a single date"
                    ));
                }
            }
        }
        Ok(())
    }
}

/// `--out-suffix` -> the text appended to the report folder name (`cs` -> `_cs`).
/// clap value parser: a non-blank string, trimmed.
fn parse_nonempty(s: &str) -> std::result::Result<String, String> {
    let t = s.trim();
    if t.is_empty() {
        Err("the value must not be empty".to_string())
    } else {
        Ok(t.to_string())
    }
}

fn parse_out_suffix(raw: Option<&str>) -> Result<Option<String>> {
    let Some(raw) = raw.map(str::trim) else {
        return Ok(None);
    };
    let ok = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
    if raw.is_empty() || !raw.chars().all(ok) {
        return Err(anyhow!(
            "--out-suffix takes letters, digits, `_` and `-` only (got `{raw}`)"
        ));
    }
    Ok(Some(if raw.starts_with(['_', '-']) {
        raw.to_string()
    } else {
        format!("_{raw}")
    }))
}

/// Validate `--rname` against the registry and parse `--run-date` (default year = this year).
fn parse_rname_opts(
    rname: Option<&str>,
    run_date: Option<&str>,
) -> Result<(Option<String>, Option<crate::abc::run::RunDate>)> {
    match (rname, run_date) {
        (None, None) => Ok((None, None)),
        (Some(_), None) => Err(anyhow!("--rname requires --run-date")),
        (None, Some(_)) => Err(anyhow!("--run-date requires --rname")),
        (Some(n), Some(d)) => {
            let name = crate::abc::dispatch::check_report(n)
                .map_err(|e| anyhow!("Invalid --rname value: {e}"))?;
            let rd = crate::abc::run::parse_run_date(d, chrono::Local::now().year())
                .map_err(|e| anyhow!("Invalid --run-date value '{d}': {e}"))?;
            Ok((Some(name.to_string()), Some(rd)))
        }
    }
}

/// Parse `DATE | A..B | WKnn[/year]` into an inclusive `(start, end)` range.
fn parse_run_date_opt(flag: &str, raw: &Option<String>) -> Result<Option<(NaiveDate, NaiveDate)>> {
    match raw {
        Some(s) => {
            let year = chrono::Local::now().year();
            crate::abc::run::parse_run_date(s, year)
                .map(|rd| Some(rd.as_range()))
                .map_err(|e| anyhow!("Invalid {flag} value: {e}"))
        }
        None => Ok(None),
    }
}

fn parse_iso_date_opt(flag: &str, raw: Option<&str>) -> Result<Option<NaiveDate>> {
    match raw {
        Some(s) => NaiveDate::parse_from_str(s, "%Y-%m-%d")
            .map(Some)
            .map_err(|e| anyhow!("Invalid {flag} value '{s}': expected ISO YYYY-MM-DD ({e})")),
        None => Ok(None),
    }
}

/// Parse `--plants=a,b,c` into a trimmed non-empty list. `None` when the flag
/// was not passed; `Some(vec![])` when passed but empty after trimming.
fn parse_plants_opt(raw: Option<&str>) -> Option<Vec<String>> {
    raw.map(|s| {
        s.split(',')
            .map(|p| p.trim().to_string())
            .filter(|p| !p.is_empty())
            .collect()
    })
}

#[cfg(test)]
mod rname_tests {
    use super::*;

    fn parse(args: &[&str]) -> std::result::Result<Cli, clap::Error> {
        let mut v = vec!["sap_automation"];
        v.extend_from_slice(args);
        <Cli as Parser>::try_parse_from(v)
    }

    fn ov(args: &[&str]) -> Result<CliOverrides> {
        let cli = parse(args).map_err(|e| anyhow!("{e}"))?;
        let o = cli.to_overrides()?;
        cli.validate_rname(&o)?;
        Ok(o)
    }

    #[test]
    fn rname_takes_a_list() {
        // PowerShell passes `a, b` as two arguments, cmd.exe as `a,` and `b`
        for list in [
            &["--rname", "xdock,misc,toyota"][..],
            &["--rname", "xdock", "misc", "toyota"],
            &["--rname", "xdock,", "misc,", "toyota"],
            &["--rname=xdock,misc", "--rname=toyota", "--rname=XDOCK"],
        ] {
            let mut args = list.to_vec();
            args.extend(["--run-date=WK49", "--loop", "--merge"]);
            let cli = parse(&args).unwrap();
            assert_eq!(cli.rnames(), ["xdock", "misc", "toyota"], "{list:?}");
            assert_eq!(ov(&args).unwrap().rname.as_deref(), Some("xdock"));
        }
        // a bad name anywhere in the list stops before anything runs
        assert!(ov(&["--rname=xdock,nope", "--run-date=WK49"]).is_err());
        assert!(ov(&["--rname=,", "--run-date=WK49"]).is_err());
    }

    #[test]
    fn run_plan_flags() {
        let cli = parse(&["--run-plan=weekly", "--run-date=WK49", "--plan-dry-run"]).unwrap();
        assert_eq!(cli.run_plan.as_deref(), Some("weekly"));
        assert!(cli.plan_dry_run && cli.rname.is_empty());
        let cli = parse(&["--run-plan=weekly", "--run-date=WK49", "--plan-job=a*,2"]).unwrap();
        assert_eq!(cli.plan_job, ["a*", "2"]);
        // plan-only flags need --run-plan; --run-plan excludes report flags
        assert!(parse(&["--plan-dry-run"]).is_err());
        assert!(parse(&["--plan-job=a"]).is_err());
        assert!(parse(&["--run-plan=w", "--rname=xdock"]).is_err());
        assert!(parse(&["--run-plan=w", "--loop"]).is_err());
        assert!(parse(&["--run-plan=w", "--new-conn=logon"]).is_err());
        // --run-date alone is still refused
        assert!(parse(&["--run-date=WK49"]).is_err());
    }

    #[test]
    fn out_folder() {
        let base = ["--rname=pallets", "--run-date=2026-12-14"];
        let with = |v: &str| {
            let flag = format!("--out-folder={v}");
            ov(&[base[0], base[1], &flag]).map(|o| o.out_folder)
        };
        assert_eq!(ov(&base).unwrap().out_folder, None);
        assert_eq!(with("scorecard").unwrap().as_deref(), Some("scorecard"));
        assert_eq!(with("a-b_1").unwrap().as_deref(), Some("a-b_1"));
        for bad in ["", "a\\b", "..", "a b"] {
            assert!(with(bad).is_err(), "{bad}");
        }
        assert!(parse(&["--out-folder=scorecard"]).is_err());
    }

    #[test]
    fn out_suffix() {
        let base = ["--rname=xdock", "--run-date=WK49"];
        let with = |v: &str| {
            let flag = format!("--out-suffix={v}");
            ov(&[base[0], base[1], &flag]).map(|o| o.out_suffix)
        };
        assert_eq!(ov(&base).unwrap().out_suffix, None);
        assert_eq!(with("cs").unwrap().as_deref(), Some("_cs"));
        assert_eq!(with("_cs").unwrap().as_deref(), Some("_cs"));
        assert_eq!(with("-cs").unwrap().as_deref(), Some("-cs"));
        for bad in ["", "a\\b", "..", "a b"] {
            assert!(with(bad).is_err(), "{bad}");
        }
        assert!(parse(&["--out-suffix=cs"]).is_err());
    }

    #[test]
    fn multi_conn_is_opt_in() {
        // nothing changes without the new flags
        let cli = parse(&["--rname=mustgo", "--run-date=2026-11-05"]).unwrap();
        assert!(cli.multi_conn.is_none() && !cli.test && cli.tcodes.is_none());
        assert_eq!(cli.rname, vec!["mustgo"]);
        // several --rname run in order; --multi-conn makes them parallel
        let args = [
            "--rname",
            "xdock",
            "--rname",
            "k2xx",
            "--run-date=2026-11-05",
        ];
        assert!(ov(&args).is_ok());
        let mut with = args.to_vec();
        with.push("--multi-conn");
        let cli = parse(&with).unwrap();
        assert_eq!(cli.multi_conn, Some(true));
        let o = cli.to_overrides().unwrap();
        assert_eq!(o.rname.as_deref(), Some("xdock"));
        for v in ["true", "1", "yes"] {
            let flag = format!("--multi-conn={v}");
            let mut a = args.to_vec();
            a.push(&flag);
            assert_eq!(parse(&a).unwrap().multi_conn, Some(true));
        }
        // conflicts
        for bad in ["--no-sap", "--skip-existing", "--with-prereqs"] {
            let mut a = with.clone();
            a.push(bad);
            assert!(parse(&a).is_err(), "{bad}");
        }
        // --multi-conn alone is rejected
        assert!(ov(&["--multi-conn"]).is_err());
        // with --loop it parallelises the days of ONE report, several --rname + --loop is an error
        let one = ["--rname=k2xx", "--run-date=WK45", "--loop", "--multi-conn"];
        assert!(ov(&one).is_ok());
        let mut a = one.to_vec();
        a.extend(["--conn-count=3"]);
        assert_eq!(parse(&a).unwrap().conn_count, Some(3));
        let two = [
            "--rname",
            "xdock",
            "--rname",
            "k2xx",
            "--run-date=WK45",
            "--loop",
            "--multi-conn",
        ];
        assert!(ov(&two).is_err());
    }

    #[test]
    fn new_conn_is_opt_in() {
        use crate::utils::cli_overrides::NewConnMode as M;
        let base = ["--rname=xdock", "--run-date=2026-11-05"];
        assert_eq!(ov(&base).unwrap().new_conn, M::Off);
        assert!(parse(&base).unwrap().new_conn.is_none());
        let mode = |flag: &str| {
            let mut a = base.to_vec();
            a.push(flag);
            ov(&a).map(|o| o.new_conn)
        };
        for f in [
            "--new-conn",
            "--new-conn=true",
            "--new-conn=1",
            "--new-conn=yes",
            "--new-conn=window",
        ] {
            assert_eq!(mode(f).unwrap(), M::Window, "{f}");
        }
        assert_eq!(mode("--new-conn=logon").unwrap(), M::Logon);
        assert_eq!(mode("--new-conn=sso").unwrap(), M::Sso);
        for f in ["--new-conn=false", "--new-conn=0", "--new-conn=no"] {
            assert_eq!(mode(f).unwrap(), M::Off, "{f}");
        }
        assert!(mode("--new-conn=bogus").is_err());
        // no alias
        assert!(mode("--new-session").is_err());
        // conflicts, in both modes
        for m in ["--new-conn", "--new-conn=logon", "--new-conn=sso"] {
            for bad in ["--multi-conn", "--conn-count=2", "--use-clipboard"] {
                let mut a = base.to_vec();
                a.extend(["--loop", m, bad]);
                assert!(ov(&a).is_err(), "{m} {bad}");
            }
        }
        // --no-sap is allowed (flag unused), summary line shows it
        let mut a = base.to_vec();
        a.extend(["--new-conn=logon", "--no-sap"]);
        let o = ov(&a).unwrap();
        assert!(o.summary_line().unwrap().contains("--new-conn=logon"));
        // works with the single-shot tcode
        assert_eq!(
            ov(&["--tcode=vt11", "--new-conn"]).unwrap().new_conn,
            M::Window
        );
    }

    #[test]
    fn new_conn_user_needs_logon_mode() {
        let base = ["--rname=xdock", "--run-date=2026-11-05"];
        let with = |extra: &[&str]| {
            let mut a = base.to_vec();
            a.extend(extra);
            ov(&a)
        };
        let o = with(&["--new-conn=logon", "--new-conn-user=Alice"]).unwrap();
        assert_eq!(o.new_conn_user.as_deref(), Some("Alice"));
        assert!(o.summary_line().unwrap().contains("--new-conn-user=Alice"));
        // not without the flag, not in window mode, not empty
        assert!(with(&["--new-conn-user=alice"]).is_err());
        assert!(with(&["--new-conn", "--new-conn-user=alice"]).is_err());
        assert!(with(&["--new-conn=false", "--new-conn-user=alice"]).is_err());
        assert!(with(&["--new-conn=logon", "--new-conn-user="]).is_err());
        assert!(with(&["--new-conn=logon", "--new-conn-user=  "]).is_err());
        assert!(with(&["--new-conn=logon"]).unwrap().new_conn_user.is_none());
    }

    #[test]
    fn new_conn_with_a_space_before_the_mode() {
        let cli = parse(&["--new-conn", "logon", "--new-conn-user", "cs"]).unwrap();
        assert_eq!(
            cli.new_conn,
            Some(crate::utils::cli_overrides::NewConnMode::Logon)
        );
        assert_eq!(cli.new_conn_user.as_deref(), Some("cs"));
        let o = cli.to_overrides().unwrap();
        assert_eq!(o.new_conn_user.as_deref(), Some("cs"));
    }

    #[test]
    fn save_login_only_decision() {
        let only = |a: &[&str]| parse(a).unwrap().is_save_login_only();
        assert!(only(&["--new-conn=logon"]));
        assert!(only(&["--new-conn=logon", "--new-conn-user", "alice"]));
        // window mode / off / no flag keep today's behaviour
        assert!(!only(&["--new-conn"]));
        assert!(!only(&["--new-conn=sso"]));
        let sso = |a: &[&str]| parse(a).unwrap().is_open_only_sso();
        assert!(sso(&["--new-conn=sso"]));
        assert!(!sso(&[
            "--new-conn=sso",
            "--rname=xdock",
            "--run-date=2026-11-05"
        ]));
        assert!(!sso(&["--new-conn=logon"]));
        assert!(!only(&["--new-conn=false"]));
        assert!(!only(&[]));
        // any run directive means a normal run
        for extra in [
            vec!["--rname=xdock", "--run-date=2026-11-05"],
            vec!["--tcode=vt11"],
            vec!["--run-loop"],
            vec!["--run-sequence"],
        ] {
            let mut a = vec!["--new-conn=logon"];
            a.extend(extra.iter());
            assert!(!only(&a), "{extra:?}");
        }
    }

    #[test]
    fn help_text_documents_new_conn() {
        use clap::CommandFactory;
        let help = Cli::command().render_long_help().to_string();
        let flat = help.split_whitespace().collect::<Vec<_>>().join(" ");
        for phrase in [
            "--new-conn",
            "NEW SAP window",
            "SAP Logon window",
            "session is busy",
            "closed again when it ends",
            "`logon`",
            "--new-conn-user",
            "saved login",
            "wildcard pattern",
            "only saves a login",
        ] {
            assert!(flat.contains(phrase), "help lacks: {phrase}");
        }
    }

    #[test]
    fn conn_count_is_opt_in_and_validated() {
        let base = ["--rname=k2xx", "--run-date=WK45", "--loop"];
        let mut a = base.to_vec();
        a.push("--conn-count=3");
        assert_eq!(parse(&a).unwrap().conn_count, Some(3));
        assert!(parse(&base).unwrap().conn_count.is_none());
        for bad in ["--conn-count=1", "--conn-count=7", "--conn-count=x"] {
            let mut a = base.to_vec();
            a.push(bad);
            assert!(parse(&a).is_err(), "{bad}");
        }
        // needs --loop, conflicts with --no-sap
        assert!(ov(&["--rname=k2xx", "--run-date=WK45", "--conn-count=3"]).is_err());
        let mut a = base.to_vec();
        a.extend(["--conn-count=3", "--no-sap"]);
        assert!(parse(&a).is_err());
    }

    #[test]
    fn lt03_flags_are_opt_in_and_tied_to_the_tcode() {
        let o = ov(&[
            "--tcode=lt03",
            "--shipments=111,222",
            "--shipments",
            "333",
            "--dry-run",
            "--bin-pick-strategy=FIFO",
            "--age-cutoff=30",
            "--allow-relabel",
            "--skip-blacklist=false",
            "--blacklist-material-policy=allow_material_skip_bins",
            "--lt03-resume",
        ])
        .unwrap();
        assert_eq!(o.lt03.shipments, ["111", "222", "333"]);
        assert!(o.lt03.dry_run && o.lt03.resume);
        assert_eq!(o.lt03.age_cutoff, Some(30));
        assert_eq!(o.lt03.allow_relabel, Some(true));
        assert_eq!(o.lt03.skip_blacklist, Some(false));
        // without the flags nothing is set
        assert!(ov(&["--tcode=lt03"]).unwrap().lt03.flag_names().is_empty());
        // --summarize: today, or a day given with `=`
        let o = ov(&["--tcode=lt03", "--summarize"]).unwrap();
        assert!(o.lt03.summarize && o.lt03.summarize_date.is_none());
        let o = ov(&["--summarize=2026-11-13", "--tcode", "lt03"]).unwrap();
        assert_eq!(
            o.lt03.summarize_date,
            chrono::NaiveDate::from_ymd_opt(2026, 11, 13)
        );
        assert!(ov(&["--tcode=lt03", "--summarize=13.11.2026"]).is_err());
        assert!(ov(&["--summarize"]).is_err());
        // settings that had no flag before
        let o = ov(&[
            "--tcode=lt03",
            "--shipto-strategy=Majority",
            "--vl06o-per-shipment",
            "--proceed-without-gr=false",
            "--lt03-warehouse=W9",
            "--lt03-sap-date-format=mm/dd/yyyy",
            "--lt03-vl06o-variant=V1",
            "--lt03-vl06o-layout=L1",
            "--lt03-zmdesnr-variant=V2",
            "--lt03-zmdesnr-layout=L2",
        ])
        .unwrap();
        assert_eq!(o.lt03.shipto_strategy.as_deref(), Some("Majority"));
        assert_eq!(o.lt03.vl06o_per_shipment, Some(true));
        assert_eq!(o.lt03.proceed_without_gr, Some(false));
        assert_eq!(o.lt03.warehouse.as_deref(), Some("W9"));
        assert_eq!(o.lt03.sap_date_format.as_deref(), Some("mm/dd/yyyy"));
        assert_eq!(o.lt03.zmdesnr_layout.as_deref(), Some("L2"));
        // the VT11 display step is opt-in and LT03 only
        let o = ov(&["--tcode=lt03"]).unwrap();
        assert_eq!(
            (o.lt03.vt11_variant.clone(), o.lt03.show_vt11),
            (None, None)
        );
        let o = ov(&["--tcode=lt03", "--lt03-vt11-variant=V3", "--lt03-show-vt11"]).unwrap();
        assert_eq!(o.lt03.vt11_variant.as_deref(), Some("V3"));
        assert_eq!(o.lt03.show_vt11, Some(true));
        assert!(ov(&["--tcode=vt11", "--lt03-show-vt11"]).is_err());
        // two-pass entry is opt-in and LT03 only
        assert_eq!(ov(&["--tcode=lt03"]).unwrap().lt03.two_pass, None);
        assert_eq!(
            ov(&["--tcode=lt03", "--lt03-two-pass"])
                .unwrap()
                .lt03
                .two_pass,
            Some(true)
        );
        assert_eq!(
            ov(&["--tcode=lt03", "--lt03-two-pass=false"])
                .unwrap()
                .lt03
                .two_pass,
            Some(false)
        );
        assert!(ov(&["--tcode=vt11", "--lt03-two-pass"]).is_err());
        assert!(ov(&["--tcode=lt03", "--shipto-strategy=most"]).is_err());
        assert!(ov(&["--tcode=vt11", "--lt03-warehouse=W9"]).is_err());
        // --json is LT03 only
        assert!(ov(&["--tcode=lt03", "--json"]).unwrap().lt03.json);
        assert!(ov(&["--tcode=vt11", "--json"]).is_err());
        assert!(!ov(&["--tcode=lt03"]).unwrap().lt03.json);
        assert!(!ov(&["--tcode=lt03"]).unwrap().lt03.summarize);
        // the flags are LT03 only
        assert!(ov(&["--tcode=vt11", "--dry-run"]).is_err());
        assert!(ov(&["--shipments=1"]).is_err());
        // unknown strategy
        assert!(ov(&["--tcode=lt03", "--bin-pick-strategy=random"]).is_err());
    }

    #[test]
    fn lt03_parallel_sessions() {
        let o = ov(&["--tcode=lt03", "--shipments=1,2,3", "--conn-count=2"]).unwrap();
        assert_eq!(o.lt03.shipments.len(), 3);
        assert!(ov(&["--tcode=lt03", "--shipments=1,2", "--multi-conn"]).is_ok());
        assert!(parse(&["--tcode=lt03", "--conn-count=7"]).is_err());
        // other tcodes still can't run in parallel
        assert!(ov(&["--tcode=vt11", "--conn-count=2"]).is_err());
        assert!(ov(&["--tcode=vt11", "--multi-conn"]).is_err());
    }

    #[test]
    fn valid_combinations() {
        let o = ov(&["--rname=mustgo", "--run-date=2026-11-05"]).unwrap();
        assert_eq!(o.rname.as_deref(), Some("mustgo"));
        assert_eq!(o.run_date.unwrap().as_range().0.to_string(), "2026-11-05");
        let o = ov(&["--rname=MustGo", "--run-date=WK45/2026"]).unwrap();
        assert_eq!(o.rname.as_deref(), Some("mustgo"));
        assert_eq!(
            o.run_date.unwrap().as_range(),
            (
                NaiveDate::from_ymd_opt(2026, 11, 1).unwrap(),
                NaiveDate::from_ymd_opt(2026, 11, 7).unwrap()
            )
        );
        assert!(ov(&["--rname=mustgo", "--run-date=2026-11-01..2026-11-07"]).is_ok());
        // global flags are allowed
        assert!(ov(&[
            "--rname=mustgo",
            "--run-date=2026-11-05",
            "--reports-dir=C:/r",
            "--date-format=yyyy-mm-dd",
            "--keep-awake",
            "--skip-sap-check"
        ])
        .is_ok());
        // WK without year uses the current year
        assert!(ov(&["--rname=mustgo", "--run-date=WK45"]).is_ok());
    }

    #[test]
    fn pairing_is_required() {
        assert!(parse(&["--rname=mustgo"]).is_err());
        assert!(parse(&["--run-date=2026-11-05"]).is_err());
    }

    #[test]
    fn invalid_values() {
        let e = ov(&["--rname=nope", "--run-date=2026-11-05"])
            .unwrap_err()
            .to_string();
        assert!(e.contains("unknown report") && e.contains("mustgo"), "{e}");
        let e = ov(&["--rname=mustgo", "--run-date=banana"])
            .unwrap_err()
            .to_string();
        assert!(e.contains("--run-date"), "{e}");
        assert!(ov(&["--rname=mustgo", "--run-date=2026-11-07..2026-11-01"]).is_err());
        assert!(ov(&["--rname=mustgo", "--run-date=WK99/2026"]).is_err());
    }

    #[test]
    fn conflicts() {
        assert!(parse(&["--rname=mustgo", "--run-date=2026-11-05", "--run-loop"]).is_err());
        assert!(parse(&["--rname=mustgo", "--run-date=2026-11-05", "--run-sequence"]).is_err());
        let e = ov(&["--rname=mustgo", "--run-date=2026-11-05", "--tcode=vt11"])
            .unwrap_err()
            .to_string();
        assert!(e.contains("--tcode") && e.contains("--rname"), "{e}");
        assert!(ov(&["--rname=mustgo", "--run-date=2026-11-05", "--layout=x"]).is_err());
        assert!(ov(&["--rname=mustgo", "--run-date=2026-11-05", "--rname-dir=x"]).is_err());
        let cli = parse(&["--rname=mustgo", "--run-date=2026-11-05"]).unwrap();
        let o = cli.to_overrides().unwrap();
        assert!(cli.validate_rname(&o).is_ok());
    }

    #[test]
    fn nc_tsp_accepts_single_range_week_and_loop() {
        for date in ["2026-11-30", "2026-11-24..2026-11-30", "WK48/2026"] {
            let arg = format!("--run-date={date}");
            let o = ov(&["--rname=nc_tsp", &arg]).unwrap();
            assert_eq!(o.rname.as_deref(), Some("nc_tsp"));
        }
        let o = ov(&[
            "--rname=nc_tsp",
            "--run-date=WK48/2026",
            "--loop",
            "--merge",
        ])
        .unwrap();
        assert!(o.iterate_loop && o.merge);
        assert!(crate::abc::dispatch::check_report("nc_tsp").is_ok());
    }

    #[test]
    fn rma_accepts_single_range_week_and_loop() {
        for date in ["2026-11-30", "2026-11-29..2026-12-05", "WK49"] {
            let arg = format!("--run-date={date}");
            let o = ov(&["--rname=rma", &arg]).unwrap();
            assert_eq!(o.rname.as_deref(), Some("rma"));
        }
        assert!(ov(&["--rname=rma", "--run-date=WK49", "--loop", "--merge"]).is_ok());
        assert!(crate::abc::dispatch::check_report("rma").is_ok());
    }

    #[test]
    fn redtag_accepts_single_range_week_and_loop() {
        for date in ["2026-11-30", "2026-11-29..2026-12-05", "WK49"] {
            let arg = format!("--run-date={date}");
            let o = ov(&["--rname=redtag", &arg]).unwrap();
            assert_eq!(o.rname.as_deref(), Some("redtag"));
        }
        assert!(ov(&["--rname=redtag", "--run-date=WK49", "--loop", "--merge"]).is_ok());
        assert!(crate::abc::dispatch::check_report("redtag").is_ok());
    }

    #[test]
    fn nc_masterpack_accepts_single_range_week_and_loop() {
        for date in ["2026-11-30", "2026-11-24..2026-11-30", "WK48/2026"] {
            let arg = format!("--run-date={date}");
            let o = ov(&["--rname=nc_masterpack", &arg]).unwrap();
            assert_eq!(o.rname.as_deref(), Some("nc_masterpack"));
        }
        let o = ov(&[
            "--rname=nc_masterpack",
            "--run-date=WK48/2026",
            "--loop",
            "--merge",
        ])
        .unwrap();
        assert!(o.iterate_loop && o.merge);
        assert!(crate::abc::dispatch::check_report("nc_masterpack").is_ok());
    }

    #[test]
    fn add_del_accepts_single_range_week_and_loop() {
        for date in ["2026-12-01", "2026-11-24..2026-11-30", "WK48/2026"] {
            let arg = format!("--run-date={date}");
            let o = ov(&["--rname=add_del", &arg]).unwrap();
            assert_eq!(o.rname.as_deref(), Some("add_del"));
        }
        let o = ov(&[
            "--rname=add_del",
            "--run-date=WK48/2026",
            "--loop",
            "--merge",
        ])
        .unwrap();
        assert!(o.iterate_loop && o.merge);
        assert!(crate::abc::dispatch::check_report("add_del").is_ok());
    }

    #[test]
    fn inb_tsp_accepts_single_range_week_and_loop() {
        for date in ["2026-12-01", "2026-11-24..2026-11-30", "WK48/2026"] {
            let arg = format!("--run-date={date}");
            let o = ov(&["--rname=inb_tsp", &arg]).unwrap();
            assert_eq!(o.rname.as_deref(), Some("inb_tsp"));
        }
        let o = ov(&[
            "--rname=inb_tsp",
            "--run-date=WK48/2026",
            "--loop",
            "--merge",
        ])
        .unwrap();
        assert!(o.iterate_loop && o.merge);
        assert!(crate::abc::dispatch::check_report("inb_tsp").is_ok());
    }

    #[test]
    fn loop_and_merge_flags() {
        let o = ov(&["--rname=xdock", "--run-date=WK45/2026", "--loop"]).unwrap();
        assert!(o.iterate_loop && !o.merge);
        let o = ov(&["--rname=xdock", "--run-date=WK45/2026", "--loop", "--merge"]).unwrap();
        assert!(o.iterate_loop && o.merge);
        let o = ov(&[
            "--rname=repack",
            "--run-date=2026-11-01..2026-11-03",
            "--loop",
        ])
        .unwrap();
        assert!(o.iterate_loop);
        // without the flags nothing is set
        let o = ov(&["--rname=xdock", "--run-date=WK45/2026"]).unwrap();
        assert!(!o.iterate_loop && !o.merge);
    }

    #[test]
    fn loop_and_merge_rules() {
        // --merge needs --loop; --loop needs --rname; no collision with --run-loop
        assert!(parse(&["--rname=xdock", "--run-date=WK45", "--merge"]).is_err());
        assert!(parse(&["--merge"]).is_err());
        assert!(parse(&["--loop"]).is_err());
        assert!(parse(&["--rname=xdock", "--run-date=WK45", "--loop", "--run-loop"]).is_err());
        assert!(parse(&["--loop", "--run-loop"]).is_err());
        assert!(parse(&["--run-loop"]).unwrap().run_loop);
        let cli = parse(&["--run-loop"]).unwrap();
        assert!(!cli.iterate_loop && !cli.merge);
        // a single date cannot be iterated
        let e = ov(&["--rname=xdock", "--run-date=2026-11-05", "--loop"])
            .unwrap_err()
            .to_string();
        assert!(e.contains("--loop needs a range or week"), "{e}");
        // a one-day range is still a single date
        assert!(ov(&[
            "--rname=xdock",
            "--run-date=2026-11-05..2026-11-05",
            "--loop"
        ])
        .is_err());
    }

    #[test]
    fn offline_resume_and_output_date_flags() {
        let o = ov(&[
            "--rname=xdock",
            "--run-date=WK45/2026",
            "--loop",
            "--merge",
            "--no-sap",
            "--output-date=2026-11-12",
        ])
        .unwrap();
        assert!(o.no_sap && !o.skip_existing && o.merge);
        assert_eq!(
            o.output_date,
            Some(NaiveDate::from_ymd_opt(2026, 11, 12).unwrap())
        );
        let line = o.summary_line().unwrap();
        assert!(line.contains("--no-sap") && line.contains("--output-date=2026-11-12"));
        let o = ov(&["--rname=xdock", "--run-date=WK45/2026", "--skip-existing"]).unwrap();
        assert!(o.skip_existing && !o.no_sap && o.output_date.is_none());
        // single run
        assert!(ov(&["--rname=xdock", "--run-date=2026-11-05", "--no-sap"]).is_ok());
    }

    #[test]
    fn offline_resume_and_output_date_rules() {
        fn with<'a>(extra: &[&'a str]) -> Vec<&'a str> {
            let mut v = vec!["--rname=xdock", "--run-date=WK45"];
            v.extend_from_slice(extra);
            v
        }
        // conflict
        assert!(parse(&with(&["--no-sap", "--skip-existing"])).is_err());
        // bad date formats
        for bad in [
            "--output-date=12.11.2026",
            "--output-date=2026-13-01",
            "--output-date=",
        ] {
            assert!(ov(&with(&[bad])).is_err(), "{bad}");
        }
        let e = ov(&with(&["--output-date=nope"])).unwrap_err().to_string();
        assert!(e.contains("--output-date"), "{e}");
        // all three need --rname
        assert!(parse(&["--no-sap"]).is_err());
        assert!(parse(&["--skip-existing"]).is_err());
        assert!(parse(&["--output-date=2026-11-12"]).is_err());
        assert!(parse(&["--tcode=vt11", "--no-sap"]).is_err());
        // xlsx is regenerated offline from the TSV files
        let o = ov(&with(&["--no-sap", "--output-format=xlsx"])).unwrap();
        assert!(o.no_sap && o.output_format == Some(OutputFormat::Xlsx));
        assert!(ov(&with(&[
            "--no-sap",
            "--output-format=xlsx",
            "--loop",
            "--merge"
        ]))
        .is_ok());
        assert!(ov(&with(&[
            "--no-sap",
            "--output-format=xlsx",
            "--output-date=2026-11-12"
        ]))
        .is_ok());
        assert!(parse(&["--rname=xdock", "--no-sap", "--skip-existing"]).is_err());
        // existing flags unaffected
        let o = ov(&with(&["--loop", "--merge", "--output-format=xlsx"])).unwrap();
        assert!(!o.no_sap && !o.skip_existing && o.output_date.is_none());
        assert!(!parse(&["--run-loop"]).unwrap().no_sap);
    }

    #[test]
    fn with_prereqs_rules() {
        fn with<'a>(extra: &[&'a str]) -> Vec<&'a str> {
            let mut v = vec!["--rname=repack", "--run-date=2026-11-05"];
            v.extend_from_slice(extra);
            v
        }
        // needs --rname
        assert!(parse(&["--with-prereqs"]).is_err());
        assert!(parse(&["--tcode=vt11", "--with-prereqs"]).is_err());
        // conflicts with the config-driven loops (through --rname)
        assert!(parse(&["--run-loop", "--with-prereqs"]).is_err());
        assert!(parse(&["--run-sequence", "--with-prereqs"]).is_err());
        // combines with everything of the family
        let o = ov(&with(&["--with-prereqs"])).unwrap();
        assert!(o.with_prereqs);
        assert!(o.summary_line().unwrap().contains("--with-prereqs"));
        assert!(ov(&with(&["--with-prereqs", "--no-sap"])).is_ok());
        assert!(ov(&with(&["--with-prereqs", "--skip-existing"])).is_ok());
        assert!(ov(&with(&["--with-prereqs", "--output-date=2026-11-12"])).is_ok());
        assert!(ov(&with(&["--with-prereqs", "--output-format=xlsx"])).is_ok());
        let o = ov(&[
            "--rname=repack",
            "--run-date=WK45",
            "--loop",
            "--merge",
            "--with-prereqs",
        ])
        .unwrap();
        assert!(o.with_prereqs && o.iterate_loop && o.merge);
        // default off
        assert!(!ov(&with(&[])).unwrap().with_prereqs);
        // the clap error names the flag
        let e = parse(&["--run-loop", "--with-prereqs"])
            .err()
            .unwrap()
            .to_string();
        assert!(e.contains("--with-prereqs"), "{e}");
    }

    #[test]
    fn help_text_documents_with_prereqs() {
        use clap::CommandFactory;
        let help = Cli::command().render_long_help().to_string();
        // collapse the wrapping so phrases can span lines
        let flat = help.split_whitespace().collect::<Vec<_>>().join(" ");
        for phrase in [
            "--with-prereqs",
            "prerequisite chain",
            "never anything downstream",
            "`--loop` already includes the prerequisites",
            "has no extra effect there",
            "only the incomplete chain members run",
            "EVERY chain member must already be on disk",
            "nothing can be generated without SAP",
            "Needs `--rname`",
            "unrelated to `--run-loop` / `--run-sequence` / `--iterations`",
        ] {
            assert!(flat.contains(phrase), "help lacks: {phrase}");
        }
        // cross references in the help of --no-sap and --skip-existing
        assert!(
            flat.matches("unless `--with-prereqs` is given").count() >= 2,
            "--no-sap and --skip-existing must point to --with-prereqs"
        );
    }

    #[test]
    fn create_layout_flags() {
        // happy path
        let o = ov(&["--tcode=vt11", "--create-layout=EXAMPLE"]).unwrap();
        assert_eq!(o.create_layout.as_deref(), Some("EXAMPLE"));
        assert!(!o.overwrite);
        assert_eq!(o.tcode.as_deref(), Some("VT11"));
        let o = ov(&["--tcode=LX03", "--create-layout", "EXAMPLE", "--overwrite"]).unwrap();
        assert!(o.overwrite);
        let line = o.summary_line().unwrap();
        assert!(
            line.contains("--create-layout=EXAMPLE") && line.contains("--overwrite"),
            "{line}"
        );
        // requires --tcode
        assert!(parse(&["--create-layout=EXAMPLE"]).is_err());
        // --overwrite requires --create-layout
        assert!(parse(&["--tcode=vt11", "--overwrite"]).is_err());
        assert!(parse(&["--overwrite"]).is_err());
        // conflicts
        for bad in [
            "--run-loop",
            "--run-sequence",
            "--layout=x",
            "--rname=mustgo",
        ] {
            assert!(
                parse(&["--tcode=vt11", "--create-layout=EXAMPLE", bad]).is_err(),
                "{bad}"
            );
        }
        // unsupported tcode is a clear error
        let e = ov(&["--tcode=mb52", "--create-layout=EXAMPLE"])
            .unwrap_err()
            .to_string();
        assert!(
            e.contains("--create-layout") && e.contains("cannot be created"),
            "{e}"
        );
        // every tcode of the profile table is accepted
        for t in crate::utils::layout_create::supported_tcodes() {
            assert!(
                ov(&[&format!("--tcode={t}"), "--create-layout=X"]).is_ok(),
                "{t}"
            );
        }
        // without the flags nothing is set
        let o = ov(&["--tcode=vt11"]).unwrap();
        assert!(o.create_layout.is_none() && !o.overwrite && o.create_missing_layout.is_none());
    }

    #[test]
    fn create_missing_layout_flag_is_opt_in_boolish() {
        assert!(parse(&["--tcode=vt11"])
            .unwrap()
            .create_missing_layout
            .is_none());
        assert_eq!(
            parse(&["--tcode=vt11", "--create-missing-layout"])
                .unwrap()
                .create_missing_layout,
            Some(true)
        );
        for (v, want) in [
            ("true", true),
            ("1", true),
            ("yes", true),
            ("false", false),
            ("0", false),
        ] {
            let flag = format!("--create-missing-layout={v}");
            assert_eq!(
                parse(&["--tcode=vt11", &flag])
                    .unwrap()
                    .create_missing_layout,
                Some(want),
                "{v}"
            );
        }
        // works with --rname runs and loops (it is not a per-tcode flag)
        let o = ov(&[
            "--rname=k2xx",
            "--run-date=2026-11-05",
            "--create-missing-layout",
        ])
        .unwrap();
        assert_eq!(o.create_missing_layout, Some(true));
        assert!(ov(&["--run-loop", "--create-missing-layout"]).is_ok());
        assert!(o
            .summary_line()
            .unwrap()
            .contains("--create-missing-layout=true"));
    }

    #[test]
    fn help_text_documents_layout_creation() {
        use clap::CommandFactory;
        let help = Cli::command().render_long_help().to_string();
        let flat = help.split_whitespace().collect::<Vec<_>>().join(" ");
        for phrase in [
            "--create-layout <NAME>",
            "[layouts.<TCODE>.<NAME>]",
            "CURRENT screen",
            "unless `--overwrite` is given",
            "Never prompts",
            "--overwrite",
            "--create-missing-layout",
            "[global] create_missing_layout",
        ] {
            assert!(flat.contains(phrase), "help lacks: {phrase}");
        }
    }

    #[test]
    fn without_rname_nothing_changes() {
        let o = ov(&["--tcode=vt11"]).unwrap();
        assert!(o.rname.is_none() && o.run_date.is_none());
        let line = ov(&["--rname=mustgo", "--run-date=WK45/2026"])
            .unwrap()
            .summary_line()
            .unwrap();
        assert!(
            line.contains("--rname=mustgo") && line.contains("--run-date=WK_45"),
            "{line}"
        );
    }
}
