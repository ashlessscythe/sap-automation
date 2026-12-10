# SAP Automation

A Rust-based utility for automating SAP GUI interactions.

## Description

This project provides tools for automating SAP GUI operations using Rust. It leverages the Windows COM interface to interact with the SAP GUI Scripting API, allowing for programmatic control of SAP sessions.

Key features include:

- Automated SAP login with credential management
- Secure storage of encrypted credentials
- Handling of multiple logon scenarios
- Interaction with SAP GUI controls (buttons, text fields, checkboxes, etc.)
- Management of popups and error messages
- Support for transaction code execution and verification
- Data export capabilities
- Per-tcode configuration management
- **Command-line interface for unattended automation**
- **Loop and sequence execution without user interaction**

## Terminal User Interface (TUI)

This application features a modern terminal user interface built with [ratatui](https://github.com/ratatui-org/ratatui), providing an intuitive and responsive menu system for navigating SAP automation features.

### TUI Features

The TUI provides:

- **Interactive Menu Navigation**: Easy-to-use selection menus for all application features
- **Real-time Status Display**: Shows current selection position and total items
- **Responsive Design**: Adapts to different terminal sizes
- **Keyboard Shortcuts**: Efficient navigation using familiar key combinations

### Menu Example

The application presents a clean, organized menu interface for selecting SAP automation operations:

![TUI Menu Example](docs/tui_example.png)

The menu displays:

- **Title Bar**: Shows the current menu context
- **Selection List**: Available options with highlighted current selection
- **Status Bar**: Current position and total items
- **Navigation Instructions**: Quick reference for available controls

### Navigation Controls

The TUI supports the following navigation controls:

| Action             | Keys                    |
| ------------------ | ----------------------- |
| **Move Up**        | `↑` (Up Arrow) or `k`   |
| **Move Down**      | `↓` (Down Arrow) or `j` |
| **Page Up**        | `PgUp`                  |
| **Page Down**      | `PgDn`                  |
| **Jump to Top**    | `Home`                  |
| **Jump to Bottom** | `End`                   |
| **Select Item**    | `Enter` or `Space`      |
| **Exit/Cancel**    | `q` or `Esc`            |

### TUI Components

The TUI system includes several specialized components:

- **Selection Menus**: Standard list-based selection for choosing operations
- **Grid Menus**: Alternative grid layout for better organization of many options
- **Input Dialogs**: Text input prompts for configuration and data entry

All TUI components maintain consistent navigation patterns and visual styling for a cohesive user experience.

## Command Line Interface (CLI)

The application also supports command-line operation for automation scenarios. This allows you to run SAP automation tasks without any user interaction, making it perfect for:

- **Scheduled tasks and batch processing**
- **CI/CD pipeline integration**
- **Automation scripts**
- **Testing and validation**

### Three Execution Modes

| Mode | Trigger | Description |
| --- | --- | --- |
| **Loop** | `run-loop` subcommand or `--run-loop` flag | Repeats a single TCode auto-flow on a timer (uses `[loop]` config). |
| **Sequence** | `run-sequence` subcommand or `--run-sequence` flag | Runs a list of menu options in order on a timer (uses `[sequence]` config). |
| **Single-shot** | `--tcode=<X>` on its own | Runs the auto-flow for one TCode once and exits. |

### Quick Examples

```bash
# Show help (lists every flag)
./sap_automation.exe --help

# Loop the configured TCode (uses [loop] from config.toml)
./sap_automation.exe run-loop
./sap_automation.exe --run-loop

# Headless report (all SAP steps + TSV outputs); see COMMAND_LINE_USAGE.md
./sap_automation.exe --rname=mustgo --run-date=2026-11-05
./sap_automation.exe --rname=mustgo --run-date=WK45
./sap_automation.exe --rname=xdock --run-date=2026-11-05
./sap_automation.exe --rname=toyota --run-date=2026-11-05
./sap_automation.exe --rname=misc --run-date=2026-11-05
./sap_automation.exe --rname=k2xx --run-date=2026-11-05
./sap_automation.exe --rname=relabel --run-date=2026-11-05   # run k2xx for the same date first
./sap_automation.exe --rname=repack --run-date=2026-11-05    # run k2xx, then relabel for the same date first

# Per-day iteration over a week/range, optionally one merged xlsx per report (see "Per-day iteration" below)
./sap_automation.exe --rname=xdock --run-date=WK40 --loop --merge
./sap_automation.exe --rname=xdock --run-date=WK40 --loop

# Also write an .xlsx workbook next to the TSV files of a single run
./sap_automation.exe --rname=xdock --run-date=2026-11-05 --output-format=xlsx

# Fill multi-selection popups (deliveries, shipments, TOs, ...) from the clipboard instead of Page Down (off by default)
./sap_automation.exe --rname=mustgo --run-date=2026-11-05 --use-clipboard
./sap_automation.exe --tcode mm60 --layout <L> --use-clipboard

# Sequence (uses [sequence] from config.toml)
./sap_automation.exe run-sequence
./sap_automation.exe --run-sequence

# Single-shot run of VT11 with overrides; no config.toml required
./sap_automation.exe --tcode=vt11 --layout=my_layout --variant=my_variant --export-type=1

# Override loop timing + iterations from CLI; flags win over config
./sap_automation.exe --run-loop --tcode=vt11 --iterations=3 --delay-seconds=30

# 149 regular plant-loop (omit run-type / none); or rcv|mat|tsp for sub-flows
./sap_automation.exe --tcode=y_xx_99999999 --plants=PLT1,PLT2
./sap_automation.exe --run-loop --tcode=y_xx_99999999 --tcode-run-type=rcv

# Filter VT11 by an arbitrary delivery list and date range
./sap_automation.exe --tcode=vt11 --by-delivery=true \
  --delivery-file=C:\out\dn.csv --delivery-col="Delivery Number" \
  --by-date=true --date-start=2026-02-01 --date-end=2026-02-15
```

### CLI vs config.toml

CLI flags **always win** over `config.toml`, and they work even when `config.toml` is missing. When at least one override is in play, the runner prints a one-line summary like
`CLI overrides applied (these win over config.toml): --tcode=VT11 --iterations=3` so you can see what's being applied before the SAP work starts.

`--run-sequence` is intentionally config-driven — passing per-tcode flags (`--tcode`, `--layout`, `--by-date`, etc.) with `--run-sequence` is rejected up-front so you don't accidentally apply VT11 settings to a multi-tcode run.

### Key Benefits

- **No User Interaction**: Runs completely automatically
- **Configuration Driven**: Uses your existing `config.toml` settings; CLI flags can override any value
- **Error Handling**: Clear error messages and exit codes; missing required flags fail fast (e.g. missing `--tcode` for loop runs)
- **Logging**: All output goes to console for easy logging
- **Backward Compatible**: Interactive mode remains unchanged

For the full flag reference, validation rules, source-file resolution, and end-to-end examples, see [COMMAND_LINE_USAGE.md](COMMAND_LINE_USAGE.md).

### ABC Headless reports

`--rname=<name> --run-date=<DATE|A..B|WKnn>` runs a whole report unattended (today: `mustgo`, `xdock`, `toyota`, `misc`, `k2xx`, `relabel`, `repack`, `nc_tsp`, `inb_tsp`, `add_del`, `nc_masterpack`, `redtag` and `rma`): the SAP exports are forced to
text with tabs, loaded, post-processed offline and written as TSV under `<reports_dir>\K2XX\<today>\mustgo\` (`mustgo`) or
`<reports_dir>\INV\<today>\xdock\` (`xdock`: VT11, VL06O, ZMDETPC, merged `vl06o` table and plant pivot; `toyota` the same under `...\toyota\` plus a trailers table; `misc`: VT11, VL06O and a pivot of packages by shipping point, no ZMDETPC). `k2xx` writes to `<reports_dir>\K2XX\<today>\k2xx\`
(VT11, VL06O layout `VL06O_K2XX_LAYOUT`, ZVT11 Closed, ZMDETPC; outputs `zvt11`, `vt11`, the merged `vl06o` table and a plant pivot of its `total`); it has run against live SAP and is golden-tested on real exports. `relabel` needs a single run date and the output of `k2xx` for the same date and day (it reads the `VL06O` table `k2xx` wrote); it runs ZMDESNR by deliveries and by serial / History and writes `combined`, `sn_del`, `snr_orig` and a pivot of the label counts to `<reports_dir>\K2XX\<today>\relabel\` (also run against live SAP; golden-tested on real exports). `repack` needs a single run date and the output of `k2xx` **and** `relabel` for the same date and day (the deliveries of the `VL06O` table and the `yellow` rows of `combined`); it runs ZMDESNR by deliveries excluding the yellow serials as parents and by serial / History, and writes `snr_repack`, `repack_sn` and a pivot (count by customer and plant) to `<reports_dir>\K2XX\<today>\repack\` (golden-tested on real exports; has run against live SAP). In the TUI they are
the first entries of the **ABC Headless** submenu (main menu option 30); it asks for the run date and runs the same code. There is
deliberately **no sequence menu id** for them: the sequence runner is config-driven and has no run date. Options live in the
optional `[abc.mustgo]` / `[abc.xdock]` / `[abc.toyota]` / `[abc.misc]` / `[abc.k2xx]` / `[abc.relabel]` / `[abc.repack]` / `[abc.nc_tsp]` / `[abc.inb_tsp]` / `[abc.add_del]` / `[abc.nc_masterpack]` / `[abc.redtag]` / `[abc.rma]` sections ([CONFIG.md](CONFIG.md)); flags, exit codes and file locations are in
[COMMAND_LINE_USAGE.md](COMMAND_LINE_USAGE.md). The SAP steps have not been verified on a live system yet; see the live
verification checklist in `docs/private/abc_headless_plan.md`.

`redtag` (ZMDESNR user-activity report; one SAP run for a date, range or week) writes `zmdesnr` (one row per serial with the configured status,
blank palletized and created by a configured user, sorted by created date) and a `pivot` (`created_on`, `plant`, `count`) to
`<reports_dir>\ABC\<today>\redtag\`. It needs `created_by` in `[abc.redtag]` and `[layouts.ZMDESNR.rtg]`; it has run against live SAP.

`rma` (VT11 -> VL06O -> ZVT11 Closed -> ZMDETPC; one SAP run per step for a date, range or week) writes `zvt11`, `vl06o` (one row per
delivery with the shipment end `date` and the pallet `total`), `vt11` and a `pivot` (`date`, ship-to name, `plant`, `total`) to
`<reports_dir>\ABC\<today>\rma\`. `[abc.rma] date_field` selects VT11 by actual shipment end (default) or creation date. It has not run
against live SAP yet.

#### Several reports, and a suffix for the output folders

`--rname` takes a list, run in order on one SAP session with the same flags. A failed report does not stop the next
one, and the exit code is then non-zero. `--out-suffix cs` writes to `xdock_cs`, `misc_cs`, ... instead of `xdock`,
`misc`, which keeps the runs of a second SAP account apart (file names are unchanged; repeat the flag on reruns).

```bat
sap_automation.exe --run-date wk49 --loop --merge --skip-existing --out-suffix cs --rname xdock,misc
sap_automation.exe --run-date wk49 --loop --merge --skip-existing --rname xdock,misc,toyota,repack
sap_automation.exe --run-date wk49 --rname inb_tsp,nc_tsp,nc_masterpack,add_del
```

### Per-day iteration (`--loop`, `--merge`)

`--rname=<name> --run-date=<A..B|WKnn> --loop` runs the report once **per day** of the range or week (all 7 days of `WKnn`,
Sunday-Saturday) instead of one run over the whole range; a single date with `--loop` is an error. Add `--merge` to combine the
per-day outputs afterwards (`--merge` requires `--loop`; `--loop` alone leaves the individual per-day runs). The TUI **ABC Headless**
submenu asks for both (y/N).

```bash
./sap_automation.exe --rname=xdock --run-date=wk40 --loop --merge
./sap_automation.exe --rname=repack --run-date=wk40 --loop --merge --output-format=xlsx
```

* **Chain:** per day the prerequisites run first: `k2xx`, then `relabel`, then `repack` (`--rname=repack` runs all three each day). The
  other reports have no prerequisites.
* **Merge:** one `<DATE>_<RNAME>_MERGED.xlsx` per report of the chain (e.g. repack yields k2xx, relabel and repack files), next to
  the per-day files in `<reports_dir>\<K2XX|INV>\<today>\<rName>\` (`<DATE>` is `WK_<n>` for a week). Its sheets are **all output
  tables** of the report (including the pivot), the per-day tables concatenated with a leading `run_date` column (ISO
  `yyyy-mm-dd`). The per-day TSV files keep their `MM-DD-YYYY` names; TSV stays the canonical output.
* **`weekly_pivot` sheet:** every merged workbook gets one extra computed sheet **after** the report's own sheets (plain values, not a native
  PivotTable): rows = one per day (`export_date` if the source table has it, else the ISO `run_date`; ascending when ISO, otherwise first-appearance
  order), columns = the plants A-Z (case-insensitive; a blank plant is `(blank)`, last), cells = the same measure as the report's per-day pivot
  (`total` summed over `vl06o` for xdock/toyota/k2xx/rma, `number_of_packages` for misc, `_of_labels` over `combined` for relabel, row count over
  `snr_repack` / `snr_copy` for repack / mustgo; relabel and repack drop the customer dimension here; serial count over `zmdesnr` for redtag), `0` for empty combinations, plus a `Total`
  column and row. If the source table is empty or lacks a column the sheet is skipped with a note and the merge still succeeds.
* **Failures:** a day with no data (`NO DATA`) is logged and skipped (the rest of that day's chain is not run); any other error stops
  the whole iteration, **no merge** is written and the per-day files already written stay. A summary lists the days done, skipped
  and failed. If every day was skipped there is nothing to merge (no merge, no error).
* **Pivot sheets** are wide cross-tabs whose plant columns depend on the day, so they are unioned across days (blank where a plant
  had no data); every other table must have identical headers on all days. If a merge fails the full summary is still printed,
  reports that merged keep their workbooks, and the process exits non-zero ("N merge(s) failed").
* `--output-format=xlsx` (default `tsv`) on a single run also writes `<DATE>_<RNAME>.xlsx` with every output table as a sheet. With xlsx the workbooks stay in the report folder (`<rname>` or `<rname>_<suffix>`) and the TSV files go into its `tsv` subfolder; later runs (`--no-sap`, `--skip-existing`, merge, relabel/repack inputs) look there too, so use the same `--output-format` for a run and its follow-ups.
* In every workbook, a cell that is a date (`yyyy-mm-dd` or `mm/dd/yyyy`, with or without a time) is a real Excel date shown as `yyyy-mm-dd`; the TSV files are unchanged.
* **Not related** to `--run-loop`, `--run-sequence` or `--iterations`, which repeat the config-driven TCode loop/sequence; `--loop`
  and `--merge` only apply together with `--rname` and cannot be combined with those flags.

#### Reusing existing outputs (`--no-sap`, `--skip-existing`, `--output-date`)

Work on the per-day **TSV files** only (nothing is re-processed from raw exports). A day+report is **complete** when ALL of its output
tables exist as files (header-only files count; a partial set is incomplete) - the same rule the merge uses.

* `--output-date=YYYY-MM-DD`: the date folder (`<reports_dir>\<folder>\<DATE>\<rName>\...`) to read and write instead of today's. Applies
  to single runs, `--loop`, `--merge`, `--skip-existing` and `--no-sap`; `relabel` / `repack` re-read the k2xx / relabel TSVs from the same folder.
  Without it the real today is used (unchanged behaviour).
* `--skip-existing` (resume): each complete day+report is logged "exists, skipped" and not run; incomplete ones run in SAP (and overwrite).
  Skipped days still count as done and are merged. Also works for a single run. When everything is already complete SAP is not connected
  at all. A `NO DATA` day writes no files, so it is tried again on every resume.
* `--no-sap`: strict offline, no SAP session is created (SAP GUI may be closed). Needs `--rname`. Every day and every report of the chain
  (prerequisites too) must be complete, else ONE error lists the missing day / report / tables and nothing is merged. With `--loop --merge` it
  re-merges an exported week; with `--loop` alone, or a single date, it only verifies the files. Not with `--skip-existing`; with
  `--output-format=xlsx` it rebuilds the plain per-run workbook `<DATE>_<RNAME>.xlsx` of every verified report from its TSV files
  (one per day with `--loop`, one named by the range label for a range without `--loop`; `--merge` still writes its merged xlsx).
* `--with-prereqs` (single runs): also covers the report's own prerequisite chain for that one date, in order (relabel: k2xx, relabel;
  repack: k2xx, relabel, repack), never anything downstream (relabel does not run repack). Without the flag a single run checks / runs only
  the report itself. No data in a chain member skips the rest of the chain for that date (reported, not an error). Combined with
  `--skip-existing` only the incomplete chain members run (all complete: SAP is not connected). Combined with `--no-sap` EVERY chain member must
  be complete on disk, else ONE error lists each missing report and its tables (nothing can be generated without SAP); if all are present it
  prints "ready". Needs `--rname`. With `--loop` it is accepted but has no extra effect (the loop already includes the prerequisites).
* Unlike `--run-loop` / `--run-sequence` / `--iterations` (config-driven TCode repetition) these flags only reuse or redirect `--rname` outputs.
* Not in the TUI (also not `--with-prereqs`).

```
./sap_automation.exe --rname=xdock --run-date=wk46 --loop --merge --no-sap --output-date=2026-11-12   # re-merge with SAP closed
./sap_automation.exe --rname=xdock --run-date=wk46 --loop --merge --skip-existing --output-date=2026-11-12   # resume after a stop
./sap_automation.exe --rname=repack --run-date=2026-11-05 --with-prereqs                 # k2xx, relabel, repack for one date
./sap_automation.exe --rname=repack --run-date=2026-11-05 --with-prereqs --no-sap --output-date=2026-11-12   # verify all three exist
```

Not verified on a live system yet (including the reuse flags); see `docs/private/abc_iteration_plan.md`.

#### Own SAP window (`--new-conn`)

Opt-in. `--new-conn` makes an unattended run (`--rname`, `--tcode`, `--run-loop`, `--run-sequence`) work in its own SAP window instead of the
current session, so a macro or another process running in the existing session is left alone. What the run opened is closed again when it ends
(success, error or Ctrl-C), and only that. Export files carry a session tag (`-s<N>`, or `-c<N>s<M>` for a new connection), so exports of both
processes cannot collide. Not combinable with `--multi-conn`, `--conn-count`, `--use-clipboard` or `--create-layout`; with `--no-sap` nothing is
opened. The interactive menu is not covered.

* `--new-conn` (bare / `true` / `1` / `window`): a new window (session) on the existing connection. SAP only creates it while the existing session
  is **idle**: when that session is busy running a transaction the run stops after 20 s with "session is busy; try --new-conn=logon".
* `--new-conn=logon`: a brand-new CONNECTION opened through the SAP Logon window (entry from `[new_conn]` in `config.toml`, started with
  Shift+Enter), logged in with a separate SAP user. It works while the other session is busy and never touches the first connection. Several
  logins can be saved (encrypted, `sap_newconn_<connection>__<name>.txt` + key file in `credentials_dir`, never the macro's `sap_auto_*` files);
  pick one unattended with `--new-conn-user <pattern>` (name or SAP user id, case-insensitive, `*` and `?` allowed, e.g. `hj*`; an exact name wins, several matches are an error) (or `user` in `[new_conn]`). Without it: the only saved login is used, several
  give a menu on a terminal (an error listing them otherwise), none saved asks for user and password and offers to save them under a name
  (default = the user id). `sap_automation.exe --new-conn=logon [--new-conn-user NAME]` with no run directive (no `--rname` / `--tcode` / ...) only SAVES a login: it lists the saved ones, asks for user, password and a name (`--new-conn-user NAME`, without wildcards, is the name), asks before overwriting, and never touches SAP. A wrong password is not retried; delete that login's two files to enter new ones.

`sap_automation.exe --run-date wk49 --new-conn=logon --rname xdock`, or with a named saved login `sap_automation.exe --run-date wk49 --new-conn=logon --new-conn-user alice --rname xdock`. Logon mode (saved logins, several users in parallel) and `--new-conn=sso` have been run live; window mode only while the existing session is idle. `--new-conn=sso` starts the entry with plain Enter and SAP logs in through SSO (no saved login). With nothing else to run, `--new-conn=sso` (or `--new-conn=logon --new-conn-user <saved>`) opens the connection, logs in, leaves it open and exits. Ctrl-C closes what the run opened. `--run-plan <NAME>` runs several logins' reports in parallel from a `[plan.<NAME>]` config section (see `COMMAND_LINE_USAGE.md`). See `CONFIG.md` for `[new_conn]`.

#### Parallel SAP sessions (`--multi-conn`, `--conn-count`)

Opt-in; without these flags nothing changes. The tool opens extra windows (sessions) on the first SAP connection, runs work in them at the same
time (one thread and one COM instance per session) and closes them again at the end.

* `--rname=xdock --rname=k2xx --run-date=<date> --multi-conn`: one session per report, all at once.
* `--rname=k2xx --run-date=WK46 --loop --multi-conn`: one session per day of the range (at most 6, fewer if windows are already open).
* `--rname=k2xx --run-date=WK46 --loop --conn-count=3`: exactly 3 sessions share the days from a queue: a session that finishes a day takes the
  next one (sessions are reused, not respawned). With `--merge` the merge runs once at the end, without SAP.
* SAP allows 6 sessions per connection **including your own open windows**. No `--use-clipboard` (one shared clipboard) and no `--no-sap`.
* Export files carry the session number (`20261112162255-s3_VT11.txt`); console lines are prefixed `[s3]` and written asynchronously.
* A day without data is skipped; any other error stops new days, running ones finish, nothing is merged. A summary table lists every job.

* **Status panel (v0.17.0):** on a terminal, a grid stays pinned below the scrolling output: a header (elapsed time, `days done/total`, active sessions) and one row per session with its state (`running` / `done` / `FAILED`), its task (`toyota for 2026-01-09`), a per-row timer and its latest log line. Output redirected to a file or pipe is unchanged; set `SAP_NO_STATUS=1` to switch the panel off.
* **Full-screen shell (v0.24.0, built, not yet verified on every terminal):** at a real terminal both the interactive menu and unattended runs (`--run-loop`, `--run-sequence`, `--tcode`, `--rname`, ...) run inside one persistent full-screen window: a header (title, tcode chip, run state), the command line, the scrolling log (levels coloured, `[sN]` tags for parallel sessions), the parallel session grid when present, and a status bar (SAP connection, mode, elapsed time, line / warning / error counts, follow state, key hints). Keys: `Up`/`Down`, `PgUp`/`PgDn`, `Home`/`End` and the mouse wheel scroll, `f` toggles follow, `q` quits once an unattended run is done (`Ctrl-C` aborts at any time), `?` or `F1` shows the key help. In the menu: `Up`/`Down`, `Enter`, digits jump, `/` filters, `q`/`Esc` goes back; after an action "done / FAILED" waits for a key. Choice menus (including the whole config editor, marked `CONFIG` in the header and footer) stay inside the shell; questions that need the normal console (confirmations, typed values, passwords, the built-in tables) temporarily hand the terminal back and return to the shell afterwards. When the run ends the last log lines are printed to the normal screen. **Plain output (exactly as before)** is used when stdin or stdout is not a terminal (pipes, redirects, CI, scheduled tasks), with `--json`, with `SAP_NO_SHELL=1` or `SAP_NO_STATUS=1`. `SAP_SHELL_AUTOCLOSE=1` closes the window as soon as an unattended run ends instead of waiting for `q`. Mouse capture is on, so select text with Shift held while dragging. See TROUBLESHOOTING.md if the screen looks wrong.
* **LT03 / manual_to (v0.18.0):** `--tcode lt03` creates transfer orders per shipment (VL06O -> ZMDESNR by material -> LT03 per delivery) with a bin planner (fifo/lifo, GR age cutoff, ship-to bins before relabel, full pallets before repacks, whole bins before splitting; pallet = most common bin quantity). Shipments come from `--shipments`, `--shipments-file` (or `-` for stdin), `--shipments-clipboard` or the newest VT11 export; `--conn-count` / `--multi-conn` spread them over parallel sessions. `--dry-run` shows a scrollable table of the planned picks (relabel / repack flagged) and enters nothing; `--show-last` reopens it. Fully scriptable for a GUI: every setting has a flag and `--json` makes the last stdout line a JSON result (see "Driving LT03 from a GUI or script" in `COMMAND_LINE_USAGE.md`). **Status: run live by the owner, both `--dry-run` and real transfer order creation.** See `COMMAND_LINE_USAGE.md` and `[abc.manual_to]` in `config.toml.example`.

Live-verified for two reports (xdock + k2xx) and for days of a range (`--conn-count`); see [COMMAND_LINE_USAGE.md](COMMAND_LINE_USAGE.md).

#### Layout creation (`--create-layout`, v0.19.2)

`sap_automation --tcode <T> --create-layout <NAME> [--overwrite]` creates and saves an ALV layout in SAP from the column list
`[layouts.<T>.<NAME>]` in `config.toml`. Run the report in SAP first: it works on the **current screen** of the attached session.
Supported: VT11, VL06O, LT23, LX03, LX02 (list-style editor), ZMDESNR, ZVT11, Y_DN3_47000149 (grid-style editor). An existing layout is
skipped unless `--overwrite`; a column SAP does not offer is an error and nothing is saved. The main menu has the same as
"Create / save layout >". Opt-in `--create-missing-layout` (or `[global] create_missing_layout = true`) makes export runs create a
missing layout that has such a section. A VL06O section may say `view = "item"` or `"header"` (the two views have different
columns and separate layouts), locked columns such as `Delivery` are left in place, and an empty entry `""` in `columns` picks a
column whose title is blank in SAP (grid-style editor). **Status: run live by the owner (2026-11-16) on VL06O (list-style editor, item view), ZVT11 and ZMDESNR (grid-style editor, including auto-create inside a `--rname` run); VT11, LT23, LX03/LX02, the 149 report and the VL06O header view have not been run live yet.** See
[COMMAND_LINE_USAGE.md](COMMAND_LINE_USAGE.md) and [CONFIG.md](CONFIG.md).

## Sequence Menu Option IDs

These IDs match the current main menu and can be used in the sequence configuration:

- 2: VT11 - Auto Run
- 4: VT11 - ListCheck Auto
- 6: ZEXVT11 - Auto Run
- 8: VL06O - Auto Run
- 11: VL06O - Delivery Packages Auto Run
- 13: ZEXSNR - Auto Run
- 18: 149 Report - Auto Run
- 19: Inbond - Shipment to 149

### Inbond - Shipment to 149

Interactive clerk flow (menu option **Inbond - Shipment to 149**):

1. Prompt for a shipment number
2. Run **VL06O** with variant from `[inbond].vl06o_variant` (default `blank_`)
3. Export the delivery list, parse and **dedupe** delivery numbers
4. Run **y_xx_99999999** with variant/layout `INB_149_NAME` (configurable), paste deliveries into `S_DELIV`
5. Export a timestamped paste-ready `.txt` and open it in Notepad

Clerk then pastes the file into `material.php` `#clipboard`, types the shipment into `#shipmentInput`, and clicks `#splitBtn`.

This path does **not** use `exec_rest` (no browser/GUI upload).

```toml
[inbond]
vl06o_variant = "blank_"
variant_149 = "INB_149_NAME"
layout_149 = "INB_149_NAME"
layout_columns = [
  "Plant",
  "Delivery Number",
  "Material",
  "Quantity",
  "UOM",
  "Logistics Reference Number"
]
export_type = 1
open_notepad = true
```

If `layout_149` is missing in SAP (or empty), the flow sets up `layout_columns` via Change Layout and asks whether to save under that name (default `INB_149_NAME`). When you confirm and SAP save succeeds, `[inbond].layout_149` is written/updated in `config.toml` so the next run uses the confirmed name.

## Dependencies

This project relies on the following key dependencies:

- `sap-scripting` - A Rust library for interacting with SAP GUI Scripting API, created by Lily Hopkins (https://github.com/lilopkins/sap-scripting-rs)
- `windows` - For Windows COM interface integration
- `aes-gcm` and `base64` - For secure credential encryption
- `dialoguer` and `crossterm` - For terminal UI components
- `toml` and `serde` - For configuration file parsing and serialization

## Configuration

### Setting Up Your Configuration

The application uses a `config.toml` file for configuration. To get started:

1. Copy the example configuration file:

   ```
   copy config.toml.example config.toml
   ```

2. Edit the `config.toml` file to match your environment and requirements

### Configuration System

The configuration system has been redesigned to support:

- Global settings that apply to all operations
- Per-tcode settings that apply only to specific transaction codes
- Loop operation settings for automated repetitive tasks

For detailed information about the configuration system, see [CONFIG.md](CONFIG.md).

### Configuration Sections

The configuration file is divided into several sections:

#### [build] Section

- `target` - Specifies the build target architecture (e.g., `i686-pc-windows-msvc` for 32-bit Windows)

#### [global] Section

- `instance_id` - SAP instance identifier (default: "rs")
- `reports_dir` - Directory where reports will be saved (default: User's Documents\Reports folder)
- `default_tcode` - Default transaction code to execute (e.g., "VL06O")

#### [tcode.XXX] Sections

Each transaction code can have its own configuration section:

```toml
[tcode.VT11]
variant = "testing_7"
layout = "my_layout"
date_range_start = "01/01/2023"
date_range_end = "12/31/2023"
```

#### [loop] Section

Configuration for loop operations:

```toml
[loop]
tcode = "VT11"
iterations = "4"
delay_seconds = "15"
```

### Migration from Legacy Format

If you're upgrading from a previous version, you can use the migration tool to convert your configuration file to the new format:

```
cargo run --bin migrate_config
```

## Usage

The main binary provides a simple interface for logging into SAP:

```
cargo run --bin sap_login
```

This will present a menu with options to log in to SAP, with support for saving encrypted credentials for future use.

The application looks for credentials in the user's Documents folder under `SAP/cryptauth_*.txt`. The instance ID can be configured via the `SAP_INSTANCE_ID` environment variable or in the configuration file.

## Line Endings

This project uses Git's line ending normalization to ensure consistent behavior across different operating systems. The `.gitattributes` file configures:

- Automatic line ending normalization for most text files
- LF (Unix-style) line endings for shell scripts (\*.sh)
- CRLF (Windows-style) line endings for batch files (\*.bat)

If you encounter line ending issues when committing changes, make sure you have the `.gitattributes` file in your repository.
