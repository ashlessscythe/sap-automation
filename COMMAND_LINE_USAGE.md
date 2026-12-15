# SAP Automation - Command Line Usage

## Overview

The SAP Automation tool supports both interactive and command-line modes:

- Run with **no arguments** → interactive TUI menu.
- Run with **subcommand or flags** → unattended mode (no prompts).

CLI flags always win over `config.toml`, and they work whether or not `config.toml` exists. When any override is in play, the runner prints a one-line summary right under the banner so you can see exactly what's applied before the SAP work starts:

```
CLI overrides applied (these win over config.toml): --tcode=VT11 --iterations=3
```

## Three Execution Modes

| Mode | Trigger | Notes |
| --- | --- | --- |
| **Loop** | `run-loop` subcommand or `--run-loop` flag | Repeats one TCode on a timer. Uses `[loop]` from `config.toml`; CLI flags override. |
| **Sequence** | `run-sequence` subcommand or `--run-sequence` flag | Runs a list of menu options in order. Always config-driven; per-tcode flags are rejected. |
| **Single-shot** | `--tcode=<X>` (no `--run-loop`/`--run-sequence`) | Runs the auto-flow for that TCode once and exits. |
| **Report** | `--rname=<name> --run-date=<date>` | Runs a headless report (all SAP steps, post-processing, TSV outputs) once and exits. See [Headless report](#headless-report---rname---run-date). |

```bash
./sap_automation.exe --help                   # full flag list
./sap_automation.exe run-loop                 # subcommand form
./sap_automation.exe --run-loop               # equivalent flag form
./sap_automation.exe --tcode=vt11             # single-shot
```

## Flag Reference

### Mode + connection

| Flag | Purpose |
| --- | --- |
| `--run-loop` | Equivalent to the `run-loop` subcommand. |
| `--run-sequence` | Equivalent to the `run-sequence` subcommand. |
| `--skip-sap-check` | Skip the "logged into SAP" check (useful for unit-style testing). |
| `--keep-awake` | Prevent the system from sleeping while the run is in progress. |

`--run-loop` and `--run-sequence` are mutually exclusive.

### Identity (which TCode runs)

| Flag | Required? | Notes |
| --- | --- | --- |
| `--tcode=<NAME>` | Required for loop / single-shot if `[loop].tcode` is unset | Case-insensitive (`vt11` → `VT11`). Supported in single-shot: `VT11`, `ZEXVT11`, `VL06O`, `ZEXSNR`, `Y_XX_99999999`. |
| `--tcode-run-type=<rcv\|mat\|tsp\|none>` | Optional for 149 | Selects the 149 sub-flow. Omit or `none` = regular plant-loop 149. |

If `--tcode` (and `[loop].tcode`) are both missing for a loop run:

```
Missing flag for tcode, enter with --tcode (or set [loop].tcode in config.toml)
```

### Per-TCode overrides

| Flag | Targets | Notes |
| --- | --- | --- |
| `--layout=<NAME>` | The TCode under `--tcode` | Overrides `[tcode.X].layout`. |
| `--variant=<NAME>` | The TCode under `--tcode` | Overrides `[tcode.X].variant`. |
| `--export-type=<0..4>` | The TCode under `--tcode` | 0=unconverted, 1=text-tabs, 2=rich-text, 3=HTML, 4=clipboard. For ZMDESNR/LX03, omit (and no config/global default) → Excel `.xlsx` menu export. |
| `--plants=<LIST>` | Regular 149 only | Comma-separated plants (e.g. `PLT1,PLT2`). Overrides `[tcode.y_xx_99999999].plants`. Empty list / omitted flag falls back to config; empty after both → one `ALL` export. |

### Layout creation (`--create-layout`, `--create-missing-layout`)

Status: run live by the owner (2026-11-16) on VL06O (list-style editor, item view), ZVT11 and ZMDESNR (grid-style editor, including auto-create inside a `--rname` run); VT11, LT23, LX03/LX02, the 149 report and the VL06O header view have not been run live yet. The column lists live in `[layouts.<TCODE>.<NAME>]` of
`config.toml` (see CONFIG.md).

| Flag | Notes |
| --- | --- |
| `--tcode <T> --create-layout <NAME>` | Create and save the ALV layout `[layouts.<T>.<NAME>]` in SAP. Works on the **current screen** of the attached session: run the report in SAP so its result list is displayed, then run the command. Checks that the session shows transaction `<T>`. Tcodes: VT11, VL06O, LT23, LX03, LX02, ZMDESNR, ZVT11, Y_DN3_47000149 (anything else is an error). Unattended, never prompts. Exit code 0 for created / overwritten / "exists, skipped; pass --overwrite to replace it", non-zero for errors (missing `[layouts...]` section, a column SAP does not have, editor not opened, ...). |
| `--overwrite` | Needs `--create-layout`. Replace a layout that already exists in SAP. Without it an existing layout is left unchanged. |
| `--create-missing-layout[=BOOL]` | Opt-in for export runs (single-shot, loop, sequence, `--rname`): when the layout of the run is not found and `[layouts.<TCODE>.<NAME>]` exists, create and save it and continue; otherwise the old behaviour (prompt / error). Overrides `[global] create_missing_layout`; default off. |

`--create-layout` conflicts with `--run-loop`, `--run-sequence`, `--rname` and `--layout`.

```powershell
# run the VT11 report in SAP first, then (use a throwaway name for the first live test)
sap_automation --tcode vt11 --create-layout VT11_EXAMPLE_LAYOUT
sap_automation --tcode vt11 --create-layout VT11_EXAMPLE_LAYOUT --overwrite

# export run that creates its layout when it is missing
sap_automation --tcode vl06o --layout VL06O_EXAMPLE_LAYOUT --create-missing-layout
```

### Loop / sequence timing

| Flag | Applies to | Notes |
| --- | --- | --- |
| `--iterations=<N>` | Loop, sequence | `0` = infinite (Ctrl+C to stop). |
| `--delay-seconds=<N>` | Loop, sequence | Seconds between iterations. |
| `--interval-seconds=<N>` | Sequence only | Seconds between steps within a single iteration. |

### Filter toggles (per-tcode)

All booleans are explicit — pass `=true` or `=false`. CLI value wins, so you can disable a `config.toml` filter from the command line.

| Flag | TCode scope | Notes |
| --- | --- | --- |
| `--by-date=<bool>` | VT11, ZEXVT11, VL06O | Filter the report by date range. |
| `--vt11-closed-date=<SPEC>` | VT11 (`K_DATEN`, actual shipment end) | `YYYY-MM-DD`, `YYYY-MM-DD..YYYY-MM-DD`, or a week `WK45` / `WK45/2026` (Sunday..Saturday, Excel WEEKNUM; `WK45` in 2026 = 2026-11-01..2026-11-07). Independent of `--by-date`. |
| `--vt11-created-date=<SPEC>` | VT11 (`K_ERDAT`, creation date) | Same formats as `--vt11-closed-date`. Both may be given together. |
| `--ignore-display-error[=<bool>]` | VT11 **only** | Treat a "no display authorization" status-bar message as harmless. Overrides `[tcode.VT11].ignore_display_error`. Rejected with `--tcode!=VT11`. |
| `--rname-dir=<dir>` | all exports | Export subfolder. Relative (`./mustgo`, `mustgo`) goes under the reports dir: `{reports_dir}\mustgo\{tcode}`. Absolute paths are used as is: `<dir>\{tcode}`. Only changes where files are written. |
| `--by-delivery=<bool>` | VT11, ZEXVT11, VL06O | Filter the report by delivery numbers. |
| `--by-shipment=<bool>` | VL06O **only** | Filter the report by shipment numbers. |
| `--limiter=<TYPE>` | VT11, ZEXVT11 | Currently only `date_range` is wired in code; other values are accepted but no-op. |

Two hard rules enforced before any SAP connection is attempted:

- `--by-delivery=true` and `--by-shipment=true` cannot both be set.
- `--by-shipment=true` requires `--tcode=VL06O`.

`--by-date` stacks with `--by-delivery` (or `--by-shipment` for VL06O); the SAP flow applies both filters.

### TCode-specific behavior toggles

| Flag | TCode scope | Notes |
| --- | --- | --- |
| `--pre-export-back=<bool>` | ZEXSNR **only** | Send vkey 3 (back) after export but before layout selection. Overrides `[tcode.ZEXSNR].pre_export_back`. Pass `=false` to disable a config-on value from the CLI. Rejected with `--tcode!=ZEXSNR`. |
| `--use-clipboard[=<bool>]` | all tcodes | Fill multi-selection popups (deliveries, shipments, TOs, materials, ...) from the Windows clipboard (Shift+F12, "upload from clipboard") instead of entering rows with Page Down. Bare flag, `true`, `1`, `yes` or `on` enables; default off. The paste is verified (first and last entry, row count) and falls back to row-by-row entry if it did not take. TO numbers are reduced to digits. |
| `--tab-number=<N>` | ZEXSNR **only** | Which results tab to select. Resolution order: **CLI override → `[tcode.ZEXSNR].tab_number` → in-code default `2`** (so a brand-new install with no config still works). Rejected with `--tcode!=ZEXSNR`. **Note:** SAP GUI requires plant (`WERKS`) to be valid before tab switching, so the report flow always selects the variant first (which fills `WERKS`) and only then switches to this tab. |
| `--bin-filter=<BIN>` | ZMDESNR **only** | Storage bin filter (e.g. `64EP*`). Sets `LGPLA-LOW` and **skips delivery paste**. Overrides `[tcode.ZMDESNR].bin_filter`. Rejected with `--tcode!=ZMDESNR`. In PowerShell, quote wildcards: `--bin-filter="64EP*"`. |

### Date range

| Flag | Format | Notes |
| --- | --- | --- |
| `--date-start=<YYYY-MM-DD>` | ISO date | Overrides `[tcode.X].date_range_start`. Validated up-front; bad input fails fast. |
| `--date-end=<YYYY-MM-DD>` | ISO date | Overrides `[tcode.X].date_range_end`. |

### Delivery / shipment source overrides

By default `--by-delivery=true` reads numbers from a hardcoded merge of:

- the newest ZEXSNR export under `<reports_dir>\zexsnr\`, plus
- the newest unused VT11 ListCheck CSV under `<reports_dir>\vt11_listcheck\` (skipping files marked with the `_.csv` "consumed" suffix).

The CLI lets you override that source per run:

| Flag | Default | Resolution |
| --- | --- | --- |
| `--delivery-file=<value>` | unset → legacy merge | See "Source resolution rules" below. |
| `--delivery-col=<HEADER>` | `Delivery` | Header column to read; only used when the source has headers. |
| `--shipment-file=<value>` | unset → `<reports_dir>\vt11\` newest `.xlsx` | VL06O only. |
| `--shipment-col=<HEADER>` | `Shipment Number` | VL06O only. |

When `--delivery-file` is set, the legacy ZEXSNR + ListCheck merge is **replaced** (and the `_.csv` rename of consumed ListCheck files is skipped — we didn't consume them). When unset, behavior is unchanged.

### Source resolution rules

`--delivery-file` and `--shipment-file` accept either:

- A **slug** (no `\` `/` `.`) → resolved to `<reports_dir>\<slug-lowercased>\`, picks the newest file in that directory. Files ending in `_.csv` (the "consumed" sentinel) are skipped.
- A **literal path** (contains `\` `/` `.`) → used as-is; checked for existence.

The file extension drives the parser:

| Ext | Parser |
| --- | --- |
| `.csv` | Comma-CSV; header on row 1. |
| `.tsv` `.txt` `.rtf` `.html` | Existing tab-delimited reader (lossy UTF-8 tolerant). |
| `.xlsx` `.xls` | Existing Excel reader (`Sheet1`). |

### Global overrides

| Flag | Overrides | Notes |
| --- | --- | --- |
| `--reports-dir=<PATH>` | `[global].reports_dir` | |
| `--date-format=<FMT>` | `[global].date_format` | e.g. `yyyy-mm-dd`, `mm/dd/yyyy`, `dd-mm-yy`. |
| `--timezone=<TZ>` | `[global].timezone` | e.g. `UTC`, `MDT`, `America/Denver`. |

### Headless report (`--rname`, `--run-date`)

| Flag | Meaning |
| --- | --- |
| `--rname=<name>` | Report to run. `mustgo`, `xdock`, `toyota`, `misc`, `k2xx`, `relabel`, `repack`, `nc_tsp`, `inb_tsp`, `add_del`, `nc_masterpack`, `redtag`, `rma` and the scorecard reports `pallets`, `dispatches`, `n999`, `util` have a runner today (case-insensitive). Several names: see `--rname=<a>,<b>,...` below. Unknown names fail with the list of known reports. |
| `--run-date=<DATE\|A..B\|WKnn>` | `YYYY-MM-DD`, `YYYY-MM-DD..YYYY-MM-DD`, or a week `WK45` / `WK45/2026` (Sunday..Saturday, Excel WEEKNUM; the year defaults to the current year). A range or week is **one run**: VT11 gets the whole range and `export_date` becomes `WK_<n>` (a single date gives `yyyy-mm-dd`). |

| `--date-range-buffer=<DAYS>` | Days added before the start and after the end of the run date range of every tcode that sets one (VT11, ZMDETPC). **Omitted**: ZMDETPC gets **3** days each side when the run is a week (`WKnn`, or the exact Sunday..Saturday range), everything else gets **0**, so a single date or other range is not widened. An explicit value (also `0`) applies to every such tcode and to single dates too. Overrides `[abc.<report>] date_range_buffer`. |

| `--loop` | With `--rname`: one run **per day** of the `--run-date` range or week (7 days for `WKnn`) instead of one run over the range. Per day the prerequisite reports run first (`k2xx` -> `relabel` -> `repack`). A day with no data is skipped; any other error stops the iteration with no merge. Needs a range or week. Not `--run-loop`. |
| `--merge` | With `--loop` (required): after the per-day runs write one `<DATE>_<RNAME>_MERGED.xlsx` per report of the chain, with every output table as a sheet and a leading `run_date` column (ISO `yyyy-mm-dd`). Not `--iterations`. |
| `--no-sap` | With `--rname`: strict offline, SAP is never touched (no session; SAP GUI may be closed). Every day and report of the chain (prerequisites too) must have ALL its output TSVs, else an error lists the missing day/report/tables and nothing is merged. With `--loop --merge` re-merges an exported week; with `--loop` alone or a single date only verifies (a single run checks only the report itself unless `--with-prereqs`). Conflicts with `--skip-existing`. With `--output-format=xlsx` it rebuilds the plain per-run workbook `<DATE>_<RNAME>.xlsx` (one sheet per output table) of every verified report from the TSV files (one per day with `--loop`, one named by the range label `WK_<n>` for a range without `--loop`; an existing workbook is replaced; combines with `--merge` and `--output-date`). |
| `--skip-existing` | With `--rname`: resume. A day+report whose output tables are all present is logged "exists, skipped" and not run; the rest runs in SAP. Skipped days count as done and are merged. Works with `--loop` and for a single run (which considers only the report itself unless `--with-prereqs`). Conflicts with `--no-sap`. |
| `--with-prereqs` | With `--rname`, single (non-loop) runs: also cover the report's prerequisite chain for that one date, in order (relabel: k2xx, relabel; repack: k2xx, relabel, repack), never anything downstream. No data in a member skips the rest of the chain (not an error). With `--skip-existing` only incomplete members run (all complete: no SAP connection). With `--no-sap` EVERY chain member must be complete on disk, else an error lists each missing report and its tables; if all are present it prints "ready". Accepted with `--loop` but no extra effect (the loop already includes prerequisites). Conflicts with `--run-loop` / `--run-sequence`; not in the TUI. |
| `--output-date=<YYYY-MM-DD>` | With `--rname`: the output date folder to read/write instead of today (runs, `--loop`, `--merge`, `--skip-existing`, `--no-sap`; relabel/repack read the k2xx/relabel TSVs of that folder). |
| `--out-suffix=<text>` | With `--rname`: report folders are named `<rname>_<text>` (`--out-suffix cs` gives `xdock_cs`) for writing and reading; file names are unchanged. Letters, digits, `_`, `-`. Repeat it with `--skip-existing` / `--no-sap`. |
| `--rname=<a>,<b>,...` | Several reports with the same flags, one after another on one SAP session (also `--rname a, b` or a repeated `--rname`). Works with `--loop`, `--merge`, `--skip-existing`, `--with-prereqs`. A failed report does not stop the next; the exit code is non-zero. |
| `--out-folder=<name>` | With `--rname`: the top-level output folder instead of the report's own (`ABC`, `INV`, `scorecard`, ...): `<reports_dir>\<name>\<date>\<rname>\`, for writing and reading. Letters, digits, `_`, `-`. Repeat it with `--skip-existing` / `--no-sap`. The scorecard reports already default to `scorecard`; use it to put `inb_tsp` there too (the `scorecard` plan does). |
| `--open-output` | When the run ends, opens every `.xlsx` it wrote (single, merged, rebuilt with `--no-sap`) with the default program. Needs `--output-format=xlsx`. With `--run-plan` it is passed to every step, which opens its own workbooks. |
| `--open-config` | Opens `config.toml` of the working directory in the default editor and exits; nothing else runs. |
| `--output-format=<tsv\|xlsx>` | Output of a report run. `tsv` (default); `xlsx` additionally writes `<DATE>_<RNAME>.xlsx` (every output table a sheet) in the report folder (honours `--out-suffix`) and moves the TSV files into its `tsv` subfolder; follow-up runs (`--no-sap`, `--skip-existing`, `--merge`, relabel/repack) must use the same format to find them. |

**Parallel SAP sessions (opt-in).** Several windows of the same connection work at the same time. Nothing changes unless one of these flags is given.

| Flag | Effect |
|---|---|
| `--rname=<a>,<b> --multi-conn` | 2 to 6 reports (e.g. `xdock,k2xx`) with ONE `--run-date`: each report runs its single-run flow in its own NEW session at the same time. Without `--multi-conn` they run one after another. |
| `--multi-conn` with `--loop` | One session per day of the range or week (at most 6, fewer when windows are already open); a session that finishes a day takes the next one. |
| `--conn-count=<2..6>` | With `--loop`: exactly N sessions instead of one per day (never more than there are days). Also switches parallel mode on by itself. |
| `--multi-conn` accepts bare / `true` / `1` / `yes` | |
| `--new-conn[=window\|logon]` | Unattended runs (`--rname`, `--tcode`, `--run-loop`, `--run-sequence`) work in their own SAP window instead of the current session, so a macro or other process in that session is undisturbed. Only what the run opened is closed at the end (also on error / Ctrl-C). Export names get a session tag (`-s<N>`; `-c<N>s<M>` for logon). Not with `--multi-conn`, `--conn-count`, `--use-clipboard`, `--create-layout`; with `--no-sap` nothing is opened; not for the interactive menu. Not run live yet. |
| `--new-conn` / `=true` / `=1` / `=window` | A new window (session) on the existing connection. Needs the existing session to be **idle**: if SAP does not create the window within 20 s (the session is busy running a transaction) the run fails with "session is busy; try --new-conn=logon". |
| `--new-conn=logon` | A brand-new CONNECTION through the SAP Logon window: the entry `[new_conn] connection_name` is selected (UI Automation) and started with Shift+Enter, then user/password are entered (client and language stay as SAP prefilled them unless `[new_conn] client` / `language` are set; the multiple-logon popup is answered "continue without ending other logons"). Works while the first session is busy; connection 0 is never touched. The connection is closed at the end. |
| `--new-conn-user=<ID>` | With `--new-conn=logon` only (empty value rejected): the saved login to use: a case-insensitive wildcard pattern (`*`, `?`, e.g. `hj*`) matched against the login name and the SAP user id stored in it. An exact (case-insensitive) name wins over pattern matches; exactly one match is used; several matches are an error that lists them (a menu of just the matches on a terminal); no match = the unknown-name case below, but a value with `*` / `?` is never offered as a new name. Also `user` in `[new_conn]` (the flag wins). Without either: exactly one saved login = used (name and user are printed, never the password); several = a menu on a terminal, otherwise an error that lists the names; none = asks for user and password. An unknown name = an error listing the saved names (on a terminal it offers to create it under that name). |
| `--new-conn=logon` alone (save a login) | With no run directive (no `--rname`, `--tcode`, `--run-loop`, `--run-sequence`, `--run-date`, `--create-layout`, ...) it does NOT start the menu and does not touch SAP (no COM, no SAP Logon window): it lists the saved logins (name and SAP user, never passwords), asks for user and password (empty = cancel, exit non-zero, nothing written), then for the name (default = the user id; `--new-conn-user NAME` is used as the name without asking, a wildcard there is an error), asks before overwriting an existing name, saves encrypted and prints the file. Needs a terminal. Example: `sap_automation.exe --new-conn=logon [--new-conn-user NAME]`. Bare `--new-conn` (window mode) keeps today's behaviour. |
| `--new-conn=logon` saved logins | Each login is its own file pair `sap_newconn_<sanitised connection name>__<name>.txt` + `_key.bin` in `credentials_dir`. When saving, "Name for this login [<user id>]:" (Enter = the user id; letters, digits, `_ - .`; case-insensitive); an existing name is only replaced after asking, never unattended. The single file of the previous build (`sap_newconn_<connection>.txt`) is still read, as the login `default`. List them by looking for `sap_newconn_*` in the folder. |
| `--new-conn=logon` credentials | The SAP user is a different one than the macro's. Without a saved file the run asks for user and password (needs a terminal, else it fails with a clear error) and then "Save credentials for next time? (y/n)"; saved encrypted (AES-GCM + key file) as `sap_newconn_<sanitised connection name>.txt` / `_key.bin` in `credentials_dir` (default `%USERPROFILE%\Documents\SAP`); the macro's `sap_auto_*` files are never read or written. A wrong password is never retried (lockout risk): delete the two files to enter new credentials. |
| `[new_conn]` keys (config.toml) | `connection_name` (REQUIRED, entry name in the SAP Logon list), `logon_window` (default `SAP Logon 800`, window title), `credentials_dir`, `user` (saved login to use), `client`, `language` (optional), `connect_timeout_secs` (60), `login_timeout_secs` (30). See `CONFIG.md`. |

Sessions are created on the first connection and closed again when the run ends; SAP allows 6 per connection **including the windows you already have open**
(the run stops with a clear message otherwise). They stay open for the whole run and are **reused** day after day (not respawned). Same policy as the
sequential `--loop`: a day without data is skipped, any other error stops new days (running ones finish) and nothing is merged; with `--merge` the merge runs
once at the end, without SAP. Several `--rname` with a parallel flag can't be combined with `--loop`; `--no-sap` can't be combined with the parallel flags, `--skip-existing` and
`--with-prereqs` not with `--multi-conn` over several `--rname`, and `--use-clipboard` not at all (the Windows clipboard is shared by all sessions).
On a terminal a parallel run also pins a status grid below the scrolling output (elapsed time, days done/total, and per session: state, task such as `toyota for 2026-01-09`, timer, latest log line). It is only drawn when stdout is a terminal; `SAP_NO_STATUS=1` turns it off.
Export files written in a parallel run carry the session number, `20261112162255-s3_VT11.txt`, so two sessions running the same tcode never collide, and the
export folder is sent to SAP as a clean absolute `C:\a\b` path (no confirmation prompt). Console output is asynchronous (queued and written by one thread)
and every line is prefixed with its session, `[s3] ...`. A table at the end shows each job, session, start and end time.

`--loop` / `--merge` are unrelated to `--run-loop`, `--run-sequence` and `--iterations` (the config-driven TCode loop/sequence) and conflict with
`--run-loop` / `--run-sequence`. `--no-sap` / `--skip-existing` / `--output-date` only reuse or redirect the `--rname` TSV outputs; they are
likewise unrelated to those (config-driven) loops and are not in the TUI.

Combinations of `--with-prereqs` for a single run (`--rname=repack --run-date=<date>`):

| Flags | Effect |
|---|---|
| (none) | repack only (unchanged) |
| `--with-prereqs` | k2xx, relabel, repack for that date; no data stops the rest of the chain |
| `--with-prereqs --skip-existing` | only the chain members whose TSV set is incomplete; "exists, skipped" for the rest; no SAP if all exist |
| `--with-prereqs --no-sap` | SAP never touched; k2xx, relabel and repack must all be complete, else an error lists every missing report + tables; else "ready" |
| `--no-sap` (no `--with-prereqs`) | checks only repack |
| `--loop --with-prereqs` | same as `--loop` (the loop already runs the prerequisites) |

`--rname` and `--run-date` require each other. Allowed with them: `--skip-sap-check`, `--keep-awake`, `--reports-dir`,
`--date-format`, `--timezone`, `--ignore-display-error`, `--date-range-buffer`, `--use-clipboard`, `--output-format`, `--loop`, `--merge`, `--no-sap`, `--skip-existing`, `--with-prereqs`, `--output-date`, `--out-suffix`, `--out-folder`, `--multi-conn`, `--conn-count`. Defaults for variants, layouts, warehouse and clean-up come from the
optional `[abc.mustgo]` / `[abc.xdock]` / `[abc.toyota]` / `[abc.misc]` / `[abc.k2xx]` / `[abc.relabel]` / `[abc.repack]` / `[abc.nc_tsp]` / `[abc.inb_tsp]` / `[abc.add_del]` / `[abc.nc_masterpack]` / `[abc.redtag]` / `[abc.rma]` section (see [CONFIG.md](CONFIG.md)); there are no per-tcode flags for a report.

```bash
./sap_automation.exe --rname=mustgo --run-date=2026-11-05
./sap_automation.exe --rname=mustgo --run-date=WK45 --keep-awake
./sap_automation.exe --rname=mustgo --run-date=2026-11-01..2026-11-07 --reports-dir=D:\reports
./sap_automation.exe --rname=xdock --run-date=2026-11-05
./sap_automation.exe --rname=toyota --run-date=2026-11-05
./sap_automation.exe --rname=misc --run-date=2026-11-05
./sap_automation.exe --rname=k2xx --run-date=2026-11-05
./sap_automation.exe --rname=relabel --run-date=2026-11-05                     # after k2xx for the same date, same day
./sap_automation.exe --rname=repack --run-date=2026-11-05                      # after k2xx and relabel for the same date, same day
./sap_automation.exe --rname=nc_tsp --run-date=2026-11-30                      # one SAP run; a range or WKnn is ONE SAP run too (without --loop)
./sap_automation.exe --rname=nc_masterpack --run-date=2026-11-30                # three SAP runs (variants tsp / ash / pal); a range or WKnn = one run per variant
./sap_automation.exe --rname=redtag --run-date=WK49                             # one SAP run for the whole week
./sap_automation.exe --rname=rma --run-date=WK49                                # one SAP run per step for the whole week
./sap_automation.exe --rname=inb_tsp --run-date=2026-12-01                      # one SAP run (ZMDESNR information radial); a range or WKnn is ONE SAP run too
./sap_automation.exe --rname=toyota --run-date=WK45                          # ZMDETPC 2026-10-29..2026-11-10
./sap_automation.exe --rname=toyota --run-date=WK45 --date-range-buffer=0    # ZMDETPC 2026-11-01..2026-11-07
./sap_automation.exe --rname=xdock --run-date=2026-11-05 --output-format=xlsx   # TSV files + one workbook
./sap_automation.exe --rname=xdock --run-date=2026-11-05 --no-sap --output-format=xlsx   # rebuild the workbook from the TSV files, no SAP
./sap_automation.exe --rname=xdock --run-date=wk40 --loop                        # 7 separate per-day runs
./sap_automation.exe --rname=xdock --run-date=wk40 --loop --merge                # ... plus WK_40_XDOCK_MERGED.xlsx
./sap_automation.exe --rname=repack --run-date=wk40 --loop --merge               # per day k2xx, relabel, repack; 3 merged files
./sap_automation.exe --rname=xdock --run-date=wk46 --loop --merge --no-sap --output-date=2026-11-12        # re-merge, SAP closed
./sap_automation.exe --rname=xdock --run-date=wk46 --loop --merge --skip-existing --output-date=2026-11-12 # resume after a stop
./sap_automation.exe --rname xdock,misc --run-date=wk49 --loop --merge --out-suffix cs   # in order, into xdock_cs / misc_cs
sap_automation.exe --run-date wk49 --new-conn --rname xdock                          # own SAP window, closed at the end
sap_automation.exe --run-date wk49 --new-conn=logon --rname xdock                    # own SAP connection (works while the macro is busy)
sap_automation.exe --new-conn=logon --new-conn-user alice                                 # only save / update the saved login "alice", no SAP
sap_automation.exe --run-date wk49 --new-conn=logon --new-conn-user alice --rname xdock   # unattended: the saved login named alice
./sap_automation.exe --rname=xdock --rname=k2xx --run-date=2026-11-05 --multi-conn   # two reports, two sessions, same time
./sap_automation.exe --rname=k2xx --run-date=wk46 --loop --merge --multi-conn        # one session per day (max 6)
./sap_automation.exe --rname=k2xx --run-date=wk46 --loop --merge --conn-count=3      # 3 sessions share the 7 days
```

**Per-day iteration (`--loop`, `--merge`).** Each day is a single-date run of the whole chain (`k2xx` -> `relabel` -> `repack` for repack; a
report without prerequisites runs alone), so `relabel`/`repack` find the k2xx output of the same day. A `NO DATA` day is logged and skipped,
every other error stops the iteration (no merge; per-day files stay). The merge covers the days that ran or were skipped (a skipped day
may still have output); if no day finished there is no merge and no error. Merged workbook: `<reports_dir>\<folder>\<today>\<rName>\<DATE>_<RNAME>_MERGED.xlsx`
(`WK_<n>` for a week), sheets = all output tables, columns matched by header name, a `run_date` column first (ISO `yyyy-mm-dd`). Per-day
file names keep `MM-DD-YYYY`. The summary lists days done / skipped / failed.

**`weekly_pivot` sheet.** Every merged workbook gets one more computed sheet after the report's own sheets (plain values, not a native
PivotTable; the other sheets stay as they are). Rows = one per day (`export_date` if the source table has it, else the ISO `run_date`; ascending
when ISO, otherwise first-appearance order), columns = plants A-Z (case-insensitive, a blank plant is `(blank)` and last), no customer
dimension, plus a `Total` column and a `Total` row. Empty combinations are `0`. The measure is the one the report's own pivot uses:

| rName | Source table | Plant column | Measure |
|---|---|---|---|
| xdock, toyota, k2xx | `vl06o` | `plant` | sum of `total` |
| misc | `vl06o` | `shipping_pointreceiving_pt` | sum of `number_of_packages` |
| relabel | `combined` | `plant` | sum of `_of_labels` |
| repack | `snr_repack` | `plant` | count of non-blank `lm_serial_number` |
| mustgo | `snr_copy` | `plant` | count of non-blank `lm_serial_number` |
| rma | `vl06o` | `plant` | sum of `total` |
| redtag | `zmdesnr` | `plant` | count of non-blank `serial_` |

If the source table is missing a column or has no rows the sheet is skipped with a note in the summary; the merge itself still succeeds. The
wide `pivot` sheets (customer x plant for relabel/repack) are unioned across days: a plant with no data on a day is blank.

The run needs a logged-in SAP GUI session (checked unless `--skip-sap-check`), asks nothing, and prints the step row counts
and the output paths. The flow of `mustgo` is VT11 -> VL06O -> ZMDESNR (by deliveries) -> LT23 -> ZMDESNR (by deliveries +
TOs); the flow of `xdock` is VT11 (variant `VT11_XDOCK_VARIANT`, layout `VT11_LAYOUT`) -> VL06O for all shipments (layout `VL06O_XDOCK_LAYOUT`, one
row per delivery) -> ZMDETPC summarised for the deliveries -> merge (`total` = pallet + child, or the number of packages for a
delivery without a ZMDETPC row) -> pivot of `total` by plant. `toyota` is the same flow with VT11 variant `VT11_TOYOTA_VARIANT`
plus a trailers table (`ROUND(total / 14.5)` per pivot row). `misc` is VT11 (variant `VT11_MISC_VARIANT`) -> VL06O (layout `VL06O_INV_LAYOUT`,
one row per delivery) -> a shipping point containing the configured `ship_point_marker` is replaced by the first parenthesised part of the ship-to name -> pivot of
`number_of_packages` by shipping point; it has no ZMDETPC step. `k2xx` is VT11 (variant `VT11_K2XX_VARIANT`, layout `VT11_LAYOUT`;
a Monday run date starts on the Sunday before) -> VL06O for all shipments (layout `VL06O_K2XX_LAYOUT`, one row per delivery) -> ZVT11
Closed for the deliveries (variant `ZVT11_K2XX_VARIANT`, layout `ZVT11_K2XX_LAYOUT`, run date -/+ 100 days) -> ZMDETPC summarised for the deliveries
-> merge (`total` = pallet + child; **blank** for a delivery without a ZMDETPC row, unlike xdock/toyota) -> pivot of `total`
by plant (the macro has no pivot for k2xx; it was added on the owner's request). The
first empty result or error stops the run and **nothing is written**.

`relabel` takes the delivery list from the `VL06O` table that `k2xx` wrote for the **same run date on the same calendar day**
(`<reports_dir>\K2XX\<today>\k2xx\<date>_K2XX_VL06O.tsv`); without that file (or with an empty one) it stops with "Run k2xx first" and
SAP is not touched. It needs a **single date** (`--run-date=YYYY-MM-DD`; a range or `WKnn` is rejected). Flow: ZMDESNR by deliveries (variant
`ZMDESNR_RELABEL_VARIANT`, layout `ZMDESNR_RELABEL_LAYOUT`) -> rows of plant `PL55` for the customers the configured alias customer patterns count as plant `AL55` while
the blocks are built -> blocks of rows (non-PL55 rows with 2 scan copies or a blank verification dated the run date or the next day,
the first pallet row per parent serial, the PL55 pallet rows, PL55 rows without pallet and parent, rows with a kanban and a parent) ->
ZMDESNR by serial / History for the PL55 pallet-1 serials (rows at storage location 11 with status `PRI` are flagged `yellow`) ->
`_of_labels` (2 for every row, 4 for rows matching a `[[abc.relabel.four_label_rules]]` block of `config.toml` (keys `customer`, `plant`, `container`, see CONFIG.md); no blocks = all 2) ->
`export_date` -> pivot of `_of_labels` by customer and plant. Both `k2xx` and `relabel` have run against live SAP and are golden-tested on the owner's real exports.

`repack` takes the delivery list from the `VL06O` table of `k2xx` **and** the exclusion list from the `yellow` rows of the `combined` table of
`relabel`, both of the **same run date on the same calendar day** (`...\K2XX\<today>\k2xx\<date>_K2XX_VL06O.tsv`,
`...\relabel\<date>_RELABEL_COMBINED.tsv`); without one of them (or with an empty one) it stops with "Run k2xx first" / "Run relabel first" and SAP
is not touched. It needs a **single date**. Flow: ZMDESNR by deliveries excluding the yellow serials as parents (variant `ZMDESNR_REPACK_VARIANT`,
layout `ZMDESNR_REPACK_LAYOUT`; with fewer than two yellow rows the export runs without exclusion) -> rows of plant `PL55` for the customers the
configured alias customer patterns count as plant `AL55` while the blocks are built -> blocks of rows in this order: non-PL55 rows without parent and
under 50 (R1), the History rows (ZMDESNR by serial / History for the non-PL55 rows without parent and over 50; only warehouse `WH01` and status `UNP` are kept),
non-PL55 pallet rows with status `PAL` (R3), with every row of container `KC*` or `SC*` deleted from those three, then PL55 rows without pallet and
not container `KC*` (R4) -> `export_date` -> pivot (count of `lm_serial_number`) by customer and plant. Nothing is sorted (the macro does not either).
It has been verified offline against the owner's real exports and the macro output (280 rows); it has run against live SAP.

`nc_tsp` has no prerequisites and takes a single date, a range (`A..B`) or a week (`WKnn`); without `--loop` a range goes to SAP in **one** run
(ZMDESNR tab 7 "user activity" report, `Created on` from the first to the last day). Flow: variant `ZMDESNR_NC_TSP_VARIANT` (key `variant`) and the 16
column titles of `[layouts.ZMDESNR.nc_mp]` applied on the fly (never saved; a missing or blank-titled section is an error before SAP is touched) ->
`orig` (status `TSP`, warehouse number `E01`, containers not matching `excluded_containers`, default `KC*`) -> `tsp` (no parent serial, pallet not 1) ->
`main` (stable, case-insensitive sort by `storage_bin`, the first row of every distinct bin removed) -> `pivot` in long form (`created_on`, `plant`,
`count` of `serial_`; one row per date and plant). An export without data rows stops the run with `NO DATA`; an empty `tsp` / `main` after
filtering is valid (header-only files). With `--loop --merge` the merged workbook holds `orig`, `tsp`, `main`, `pivot` (days concatenated, `run_date`
first) and the computed `weekly_pivot` (count of `storage_bin` of `main` by plant). Run live by the owner (2026-12-01); the output matched the macro.

`add_del` has no prerequisites and takes a single date, a range (`A..B`) or a week (`WKnn`); a range goes to SAP in one run per step (`--loop`/`--merge` work as for the other reports).
Flow: VT11 (shipments) -> VL06O item view by shipments (`vl06o`, kept as exported) -> ZVT11 Closed for the distinct deliveries (run date +- `zvt11_days`) ->
VT22 change documents for the ZVT11 shipments -> ZMDETPC summarised for the ZVT11 deliveries. `zvt11` = sorted by delivery, first row per delivery,
`date` = shipment end date, empty `pallets` (becomes `1`), merged with ZMDETPC (`delivery_`, `pallet`, `child`, `total`; blank when ZMDETPC has no row).
`vt22` = one row per change record (`shipment_number`, `date`, `time`, `datetime`, `old_value`, `new_value`, `changes`): `changes` is `YES` when a shipment
went from status 7 to a lower one and back to 7 after more than 24 h, `NO` within 24 h, else blank. `pivot` = `date`, `plant`, sum of `total` (the ZMDETPC pallet + child; an addition to the
macro, which writes none). An empty ZVT11 list or a VT22 without changes does not stop the run (header-only tables, WARNING); no data in VT11, VL06O or ZMDETPC stops it and writes nothing.
Weekly pivot on merge = `zvt11` by plant, sum of `total`. It has run against live SAP.

`nc_masterpack` has no prerequisites and takes a single date, a range (`A..B`) or a week (`WKnn`); without `--loop` a range goes to SAP in one run per variant
(three runs per report run; `--loop`/`--merge`/`--skip-existing`/`--no-sap` work as for the other reports). Flow: the ZMDESNR user-activity report (tab 7, radial Report) three times
with the variants `tsp_variant`, `ash_variant` and `pal_variant` and the column titles of `[layouts.ZMDESNR.nc_mp]` applied on the fly (never saved; shared with `nc_tsp`).
`tsp` and `ash` keep rows with pallet other than 1, plant not in `excluded_plants`, blank parent serial number, the required status, gross weight greater than
`min_gross_weight`, the warehouse and a container not matching `excluded_containers`; `pal` keeps status `PAL` in the warehouse. `ash` gets two lookup columns, `stat_1`
(from `tsp`) and `stat_2` (from `pal`), `-` when there is no match. A long `pivot` (`created_on`, `plant`, `count` of `serial_`) is written over the `ash` rows whose `stat_2` is `PAL` (added on the owner's request, the macro has none); there is no weekly pivot sheet. No data, an empty export, a missing
column or an error in any of the three exports stops the run and writes nothing. The text export truncates `Delivery` in the `pal` list (7 characters), so `delivery` is not reliable there.
It has run against live SAP.

`inb_tsp` (replaces the macro's `inb_rs.exe` step) has no prerequisites and takes a single date, a range (`A..B`) or a week (`WKnn`); without `--loop`
a range goes to SAP in **one** run (ZMDESNR tab 7, information radial `radP_USER`, `Created on` / `S_DATE` from the first to the last day, no Back).
Flow: variant `ZMDESNR_INB_TSP_VARIANT` (key `variant`) and the 14 column titles of `[layouts.ZMDESNR.u_activity]` (one is blank: the customer column; `Storage Bin` is listed twice because SAP has two columns with that title, the export header `StorageBin` is the one used, `Bin` is dropped)
applied on the fly, never saved (a missing section is an error before SAP is touched; with `layout = "NAME"` in `[abc.inb_tsp]` a saved SAP layout is selected by name instead and the section is not needed; a layout SAP does not know is an error) -> `orig` (the export as loaded) -> `filtered` (rows with a
blank parent serial, plants in `exclude_plants` removed, `storage_location` in `storage_locations` (default 4 and 11; no bin-prefix fallback), sorted by
`created_on`, `created_by`, `storage_bin`, time; entries of the same `created_on` / `created_by` / `storage_bin` within `dedup_seconds` (default 60,
window anchored on the last kept row) collapse to one, except bins starting with an `ignore_bins` entry) -> `pivot` (wide: one row per `created_on`,
one column per plant, count of rows). **`ignore_bins` is a prefix match** (case-insensitive): a deliberate fix of `inb_rs`, which matched anywhere in
the bin name, so counts can differ slightly from the old exe. An export without data rows stops the run with `NO DATA`; an empty `filtered` is valid
(header-only files). With `--loop --merge` the merged workbook holds `orig`, `filtered`, `pivot` and the computed `weekly_pivot` (count of
`lm_serial_number` of `filtered` by plant). It has run against live SAP.

`redtag` has no prerequisites and takes a single date, a range (`A..B`) or a week (`WKnn`); without `--loop` a range goes to SAP in **one** run
(`--loop`/`--merge`/`--skip-existing`/`--no-sap` work as for the other reports). Flow: the ZMDESNR user-activity report (tab 7, radial Report) with the variant
`variant` and the column titles of `[layouts.ZMDESNR.rtg]` applied on the fly (never saved) -> `zmdesnr`: first row of every `serial_`, THEN status =
`status` (default `ASH`), blank `palletized` and `created_by` in the configured list, THEN a stable sort by `created_on` -> `pivot` (long: `created_on`,
`plant`, `count` of `serial_`). A missing or empty `created_by` or a missing layout section is an error before any SAP step. No data, an export without
data rows, a missing column or an error writes nothing; rows exported but none kept gives header-only files. It has run against live SAP.

`rma` has no prerequisites and takes a single date, a range (`A..B`) or a week (`WKnn`); a range goes to SAP in one run per step
(`--loop`/`--merge`/`--skip-existing`/`--no-sap` work as for the other reports). Flow: VT11 (variant, no layout; the dates go into the
actual shipment end, or into the creation date with `date_field = "created"`, which also blanks the actual shipment end) -> VL06O item
view by shipments -> ZVT11 Closed for the distinct deliveries (run date +- `zvt11_days`) -> `zvt11` (sorted by delivery, one row per
delivery, `date` = shipment end date, empty `pallets`) -> `vl06o`: one row per delivery, first column `date` looked up from `zvt11`
(`x` when missing), merged with ZMDETPC (`delivery_`, `pallet`, `child`, `total`; blank when ZMDETPC has no row) -> `vt11` as exported ->
`pivot` (long: `date`, `name_of_the_shipto_party`, `plant`, sum of `total`). An empty ZVT11 list does not stop the run (header-only
`zvt11`, dates `x`, WARNING); no data, an error or a missing column in VT11, VL06O or ZMDETPC stops it and writes nothing. Differences
from the macro workbook: no duplicate `zvt11` rows, `vl06o` has the `date` column, and the `pivot` sheet is new. It has run against live SAP.

**Exit codes:** `0` success; non-zero for every failure. The message tells them apart:
`NO DATA at step '<step>': <reason>` (SAP returned nothing, or a stage had nothing left, e.g. no TPDC shipments or no delivery
with two or more TOs) or `ERROR: <details>` (SAP step failed, missing column, unreadable export, ...). Invalid flags exit
non-zero before SAP is touched (clap errors exit with 2).

**Where files go**
* Outputs `mustgo`: `<reports_dir>\K2XX\<today yyyy-mm-dd>\mustgo\<date>_MUSTGO_LT23.tsv`, `..._SNR_COPY.tsv`, `..._PIVOT.tsv`
  (`<date>` is `MM-DD-YYYY`, or `WK_<n>` for a range).
* Outputs `xdock`: `<reports_dir>\INV\<today yyyy-mm-dd>\xdock\<date>_XDOCK_VT11.tsv`, `..._VL06O.tsv` (merged table, last
  columns `delivery_`, `pallet`, `child`, `total`), `..._PIVOT.tsv` (`plant`, `total`, a blank plant is `(blank)` and last, no
  grand-total row).
* Outputs `toyota`: `<reports_dir>\INV\<today yyyy-mm-dd>\toyota\<date>_TOYOTA_VT11.tsv`, `..._VL06O.tsv`, `..._PIVOT.tsv`
  and `..._TRAILERS.tsv` (`plant`, `trailers`; one row per pivot row, so a `(blank)` plant has one too).
* Outputs `misc`: `<reports_dir>\INV\<today yyyy-mm-dd>\misc\<date>_MISC_VT11.tsv`, `..._VL06O.tsv`, `..._PIVOT.tsv`
  (`shipping_pointreceiving_pt`, `number_of_packages`; same shape rules as the xdock pivot).
* Outputs `k2xx`: `<reports_dir>\K2XX\<today yyyy-mm-dd>\k2xx\<date>_K2XX_ZVT11.tsv` (as exported), `..._VT11.tsv`,
  `..._VL06O.tsv` (merged table, sorted by delivery, last columns `date`, `delivery_`, `pallet`, `child`, `total`),
  `..._PIVOT.tsv` (`plant`, `total` = sum of `total` of the `VL06O` table; same shape rules as the xdock pivot; a delivery
  with a blank `total` adds nothing).
* Outputs `relabel`: `<reports_dir>\K2XX\<today yyyy-mm-dd>\relabel\<date>_RELABEL_COMBINED.tsv` (the columns of the ZMDESNR export, then
  `_of_labels`, `export_date`, `yellow` (`1` = history hit)), `..._SN_DEL.tsv` and `..._SNR_ORIG.tsv` (the delivery export as loaded, identical;
  no temporary `AL55` marks), `..._PIVOT.tsv` (`customer`, `plant`, sum of `_of_labels`; `(blank)` last, no grand-total row). The `full_label`
  sheet of the macro is not written.
* Outputs `repack`: `<reports_dir>\K2XX\<today yyyy-mm-dd>\repack\<date>_REPACK_SNR_REPACK.tsv` (the columns of the ZMDESNR export, then
  `export_date`), `..._REPACK_SN.tsv` (the by-deliveries export as loaded; no temporary `AL55` marks and no extra row), `..._PIVOT.tsv` (`customer`,
  one column per plant, `Grand Total`; count of `lm_serial_number`; `(blank)` last).
* Outputs `nc_tsp`: `<reports_dir>\ABC\<today yyyy-mm-dd>\nc_tsp\<date>_NC_TSP_ORIG.tsv`, `..._TSP.tsv`, `..._MAIN.tsv`, `..._PIVOT.tsv`
  (`created_on`, `plant`, `count`; long form, blank plant `(blank)` last). `<date>` is `MM-DD-YYYY` or `WK_<n>` for a range.
* Outputs `nc_masterpack`: `<reports_dir>\ABC\<today yyyy-mm-dd>\nc_masterpack\<date>_NC_MASTERPACK_TSP.tsv`, `..._PAL.tsv`, `..._ASH.tsv`, `..._PIVOT.tsv`.
* Outputs `redtag`: `<reports_dir>\ABC\<today yyyy-mm-dd>\redtag\<date>_REDTAG_ZMDESNR.tsv`, `..._PIVOT.tsv`.
* Outputs `rma`: `<reports_dir>\ABC\<today yyyy-mm-dd>\rma\<date>_RMA_ZVT11.tsv`, `..._VL06O.tsv`, `..._VT11.tsv`, `..._PIVOT.tsv`.
* Outputs `inb_tsp`: `<reports_dir>\ABC\<today yyyy-mm-dd>\inb_tsp\<date>_INB_TSP_ORIG.tsv`, `..._FILTERED.tsv`, `..._PIVOT.tsv`
  (`created_on`, then one column per plant; wide).
* Temporary SAP exports (text with tabs, forced): `<reports_dir>\<TCODE>\<yyyymmddhhmmss>_<TCODE>.txt`; deleted after a
  successful load unless `[abc.<report>] delete_exports = false`. A file that failed to load is kept.

**Rejected before SAP connect**

| Condition | Error |
| --- | --- |
| `--rname` without `--run-date` (or the reverse) | clap: required arguments not provided |
| `--rname` unknown or without a runner | `Invalid --rname value: unknown report '...'. Known reports: mustgo, xdock, toyota, misc, k2xx, relabel, repack, nc_tsp, inb_tsp, add_del, nc_masterpack, redtag, rma` |
| `--run-date` not a date / range / week, or end before start, week outside 1-53 | `Invalid --run-date value '...': ...` |
| `--rname` with `--run-loop`, `--run-sequence` or the run-loop / run-sequence subcommands | clap conflict / `--rname can't be combined ...` |
| `--rname` with any per-tcode flag (`--tcode --layout --variant --export-type ... --bin-filter`) | `<flags> can't be used with --rname; ...` |
| `--rname` with `--rname-dir` | `--rname-dir can't be used with --rname ...` |

## Full-screen shell and plain output

On a terminal every unattended run (`--run-loop`, `--run-sequence`, `--tcode`, `--rname`, parallel runs) is shown in a persistent full-screen window (header, command line, scrolling log, session grid, status bar; `?` / F1 lists the keys). The process exit code is unchanged: a failed run still exits non-zero after the window is closed, and the last log lines are printed to the normal screen.

The shell is NOT used (output and exit codes exactly as before, nothing extra is printed) when stdin or stdout is not a terminal, with `--json` (the last stdout line stays the single JSON object), or when one of these environment variables is set:

| Variable | Effect |
|---|---|
| `SAP_NO_SHELL=1` | Never use the full-screen shell (the parallel status grid of v0.17.0 is still drawn). |
| `SAP_NO_STATUS=1` | Disables the shell AND the parallel status grid: plain scrolling output. |
| `SAP_SHELL_AUTOCLOSE=1` | Close the window when an unattended run ends instead of waiting for `q`. |

Scripts and wrappers need no change: they normally run without a terminal. A terminal-attached script that parses the output should set `SAP_NO_SHELL=1`.

### Driving from another program (headless)

Checklist for a calling program (GUI, scheduler, script). Covered by `tests/headless_contract.rs`.

1. **Never the shell.** Spawn the process with stdin and stdout NOT attached to a terminal (pipes / null / files), and, to be explicit, set `SAP_NO_SHELL=1` (plus `SAP_NO_STATUS=1` to also turn off the parallel status grid). `--json` also keeps the shell and the grid off, even on a terminal. In all these cases no alternate screen, cursor or colour escape sequences are written: stdout is plain lines.
2. **Always pick a headless mode.** `--tcode`, `--run-loop`, `--run-sequence` or `--rname` (with `--run-date`). Starting with no mode argument means the interactive menu; without a terminal that now fails immediately ("interactive mode needs a terminal ...", non-zero exit) instead of waiting or painting a menu.
3. **No prompt ever blocks.** Without a terminal on stdin AND stdout, or with `--json`, every prompt (menu, text input, confirmation, password) returns an error instead of reading stdin; unattended flows already take their values from flags / `config.toml` and fail with a message when one is missing. Pass everything as flags or config. Stdin is never needed (the exception you choose yourself is `--shipments-file -`).
4. **Exit codes.** `0` = success, non-zero = failure (validation error, SAP error, failed report/merge; "no data" cases documented per mode are not failures). A usage error from the argument parser (unknown flag) exits `2` with the text on stderr; other errors exit `1`. Diagnostics go to stderr, progress lines to stdout.
5. **`--json` (LT03).** The LAST stdout line is exactly one JSON object (`schema` 1). On success it is the result object; on failure, including validation errors raised before anything started, it is `{"schema":1,"tcode":"LT03","ok":false,"error":"..."}` and the exit code is non-zero. Read the exit code AND parse the last line; ignore earlier lines. Argument-parser errors (exit `2`) print usage text only, no JSON. Other tcodes have no `--json`; read their files and the exit code.
6. **Output files** are the data contract (report folders, `summary.json` for LT03); do not scrape the log text.

Minimal wrapper: `set SAP_NO_SHELL=1 & sap_automation.exe --tcode=lt03 --json --shipments=... < NUL > out.txt` then check `%ERRORLEVEL%` and the last line of `out.txt`.

## Validation Rules (fail-fast, before SAP connect)

| Condition | Error |
| --- | --- |
| `--by-delivery=true` and `--by-shipment=true` together | `--by-delivery=true and --by-shipment=true cannot both be set ...` |
| `--by-shipment=true` with `--tcode!=VL06O` | `--by-shipment is only supported for VL06O ...` |
| `--pre-export-back` with `--tcode!=ZEXSNR` | `--pre-export-back is only supported for ZEXSNR ...` |
| `--tab-number` with `--tcode!=ZEXSNR` | `--tab-number is only supported for ZEXSNR ...` |
| `--date-start` / `--date-end` not ISO | `Invalid --date-start value '...': expected ISO YYYY-MM-DD ...` |
| Loop run, no `--tcode` and no `[loop].tcode` | `Missing flag for tcode, enter with --tcode ...` |
| 149 single-shot with unknown `--tcode-run-type` | `Unknown --tcode-run-type='...'. Use rcv \| mat \| tsp \| none ...` |
| `--run-sequence` with any per-tcode flag | `<flag> can't be used with --run-sequence; sequence uses config.toml ...` |

The full list of per-tcode flags rejected by `--run-sequence`:

```
--tcode --layout --variant --export-type --tcode-run-type --plants
--by-date --by-delivery --by-shipment --limiter
--date-start --date-end
--delivery-file --delivery-col --shipment-file --shipment-col
--pre-export-back --tab-number --create-layout --overwrite
```

## Configuration Requirements

CLI flags can fully replace `config.toml` for **loop** and **single-shot** modes. **Sequence** mode still requires a `[sequence].options` list in config.

### Loop section

```toml
[loop]
tcode = "Y_XX_99999999"
iterations = "2"
delay_seconds = "30"
param_tcode_run_type = "mat"
```

CLI equivalent (no config needed):

```bash
./sap_automation.exe --run-loop --tcode=y_xx_99999999 \
  --tcode-run-type=mat --iterations=2 --delay-seconds=30
```

### Sequence section

```toml
[sequence]
options = ["9", "7"]
iterations = "1"
delay_seconds = "60"
interval_seconds = "10"
```

CLI may override the timing only:

```bash
./sap_automation.exe --run-sequence --iterations=3 --delay-seconds=120 --interval-seconds=15
```

If `[sequence].options` is unset and you try to run sequence:

```
No sequence options configured. Sequence uses config.toml — create and set up
[sequence].options (run interactively and pick `Configure Sequence`, or hand-edit config.toml).
```

## End-to-End Examples

### VT11 single-shot with explicit deliveries

```bash
./sap_automation.exe --tcode=vt11 --layout=my_layout --variant=my_variant \
  --export-type=1 --by-delivery=true \
  --delivery-file=C:\out\dn.csv --delivery-col="Delivery Number"
```

### VL06O shipment branch using a slug subdir

`--shipment-file=vt11` resolves to `<reports_dir>\vt11\` (newest file).

```bash
./sap_automation.exe --tcode=vl06o --by-shipment=true --shipment-file=vt11
```

### VT11 loop, ISO date range, 3 iterations

```bash
./sap_automation.exe --run-loop --tcode=vt11 \
  --by-date=true --date-start=2026-02-01 --date-end=2026-02-15 \
  --iterations=3 --delay-seconds=30
```

### ZEXSNR with deliveries from another tcode's output dir

Disables the post-export back-send (which `[tcode.ZEXSNR].pre_export_back = "true"` would otherwise do) and selects the inventory-view tab (2) instead of the configured one:

```bash
./sap_automation.exe --tcode=zexsnr --variant=ZEXSNR_VARIANT --layout=ZMDESNR_MUSTGO_LAYOUT \
  --by-delivery=true --delivery-file=zvt11 \
  --pre-export-back=false --tab-number=2
```

### ZMDESNR bin filter (tab-delimited export)

Sets Storage Bin (`LGPLA-LOW`) and skips delivery paste. `--export-type=1` is text with tabs; omit `--export-type` (and no config default) for Excel `.xlsx`. Quote `*` in PowerShell.

```bash
./sap_automation.exe --tcode=zmdesnr --variant=ZEXSNR_VARIANT --layout=my_layout \
  --bin-filter="64EP*" --export-type=1 --reports-dir=C:\reports
```

### LX03 variant + layout (tab-delimited export)

```bash
./sap_automation.exe --tcode=lx03 --variant=my_lx03_variant --layout=my_layout \
  --export-type=1 --reports-dir=C:\reports
```

### MM60 from the newest LX03 export

MM60 is standalone: it pastes the `Material` column of the newest LX03 export (`.txt` or
`.xlsx`; default dir = the LX03 export dir, honours `--rname-dir`) into the material
selection, clears the plant selection, runs, and exports. `--layout`, `--variant` and
`--export-type` apply to MM60 only (omit export type for an Excel `.xlsx` export). Rows are
de-duplicated by (material, plant) only. `--lx03-file=<slug|path>` pins the source.

```bash
./sap_automation.exe --tcode=lx03 --variant=my_lx03_variant --layout=missing --export-type=1
./sap_automation.exe --tcode=mm60 --layout=value --export-type=1
./sap_automation.exe --tcode=mm60 --layout=value --lx03-file=C:\reports\LX03\x.txt
```

### LT03: transfer orders for shipments (manual_to)

Per shipment: VL06O -> ZMDESNR by material (stock DB) -> LT03 per delivery. Settings are in
`[abc.manual_to]` (see `config.toml.example`); the flags below win over config. Never prompts.

> **Status:** run live by the owner: `--dry-run` and real transfer order creation (without `--dry-run`).
> For a new site or setup, still try one delivery first.

Defaults: `fifo`, `--age-cutoff` 30 days, `--allow-relabel` on, `--skip-blacklist` on, blacklist policy
`allow_material_skip_bins`. They are printed at the start of every run and written to the first line of `log.tsv`.

```
# shipments: list, file (txt one per line, or tsv/xlsx with a shipment_number column), stdin, clipboard
sap_automation --tcode lt03 --shipments=24483092,24483094 --bin-pick-strategy=fifo --age-cutoff=30
sap_automation --tcode lt03 --shipments-file shipments.txt
Get-Clipboard | sap_automation --tcode lt03 --shipments-file -
sap_automation --tcode lt03 --shipments-clipboard
# no shipment flag: the shipment_number column of the newest VT11 export

# show what would be picked, enter nothing, create no TO: scrollable table (sticky header, Up/Down,
# PgUp/PgDn, Home/End, q to close; yellow = relabel, magenta = repack, red = skipped), then the plain
# table; writes dryrun_*.tsv
sap_automation --tcode lt03 --shipments=24483092 --dry-run

# open the table of the last dry run again (no SAP)
sap_automation --tcode lt03 --show-last

# parallel sessions: shipments are taken from a queue (3 shipments on --conn-count=2: the first
# session that finishes takes the third); --multi-conn = one session per shipment (max 6 in all)
sap_automation --tcode lt03 --shipments=1,2,3 --conn-count=2
sap_automation --tcode lt03 --shipments=1,2,3 --multi-conn

# resume: skip deliveries that already have a created TO in any of today's runs
sap_automation --tcode lt03 --shipments-file shipments.txt --lt03-resume

# HTML summary of a run that is already on disk (no SAP): today's runs, or the runs of a given day
sap_automation --tcode lt03 --summarize
sap_automation --tcode lt03 --summarize=2026-11-13
```

Every run has its own folder `<reports_dir>\MANUAL_TO\<yyyy-mm-dd>\run_HHMMSS\` (v0.20.0; before that the
files were written to the day folder and a second run of the day replaced the first; such runs are still
found). It holds: `log.tsv` (what was planned/entered/skipped),
`result.tsv` (one row per delivery: created, no_items, in_process, nothing_picked, failed),
`summary.json` (machine-readable), the VL06O and stock (`to_sn`) tables of the run, and, for `--dry-run`,
`dryrun_picks.tsv` (every file gets a `dryrun_` prefix). The exit code is non-zero when a delivery or shipment
failed (no data / nothing to pick is not a failure).

**Summary page.** Every run also writes `summary.html` (`dryrun_summary.html` for a dry run) into its folder:
one self-contained file with the totals, the run settings, the deliveries with their status and SAP message
(transfer order number), every pick (relabel / repack / skipped marked), the full log and the source tables
(VL06O, `to_sn`) as collapsible sections; every table can be filtered and sorted by clicking a column, and the
page prints cleanly. After a real run at a terminal it is opened in the browser (set `SAP_NO_OPEN=1` to stop
that). `--summarize` builds the same page later from the files on disk: with one run of the day it is written
right away; with several the runs are listed as `summarized` / `not yet summarized` and you pick one (or
"all not yet summarized"). Without a terminal (scheduled task, pipe) every run that has no summary yet is
summarized, and when all have one the newest is rebuilt. `--summarize=YYYY-MM-DD` does the same for another
day. A run counts as summarized when its `summary.html` exists; delete the file to list it as open again.

#### Driving LT03 from a GUI or script (API)

LT03 is meant to be driven by another program (the GUI wraps this executable; there is no separate API
process). The contract:

* **Start it** with piped stdin/stdout/stderr (no console window needed): `sap_automation.exe --tcode lt03
  --json <flags>`. With no terminal attached nothing ever prompts, no viewer opens and no browser is launched
  (`SAP_NO_OPEN=1` also stops the browser when it *is* a terminal; `SAP_NO_STATUS=1` turns off the parallel status panel).
  Shipments: `--shipments=a,b`, `--shipments-file <path>`, or `--shipments-file -` and write them to stdin (then close it).
* **Every setting has a flag** (CLI > `[abc.manual_to]` > default), so the GUI never has to edit `config.toml`:
  `--bin-pick-strategy`, `--age-cutoff`, `--allow-relabel[=bool]`, `--skip-blacklist[=bool]`,
  `--blacklist-material-policy`, `--shipto-strategy=first|majority`, `--proceed-without-gr[=bool]`,
  `--vl06o-per-shipment[=bool]`, `--lt03-warehouse`, `--lt03-sap-date-format`, `--lt03-vl06o-variant`, `--lt03-vl06o-layout`,
  `--lt03-zmdesnr-variant`, `--lt03-zmdesnr-layout`, plus `--dry-run`, `--lt03-resume`, `--conn-count=N` /
  `--multi-conn`, `--output-date`. (Only the ZMDESNR column header names `material_col`, `bin_col`, ... stay config-only.)
  The SAP date format (GR date) resolves `--lt03-sap-date-format` > `[abc.manual_to].sap_date_format` > global `--date-format` >
  `[global].date_format` > `yyyy-mm-dd`; a date that starts with a four-digit year is always read as year-month-day.
* **`--lt03-two-pass[=bool]`** (default off, `[abc.manual_to].two_pass`): safer, faster pick entry. Pass 1 reads the whole stock
  table and plans; pass 2 enters the picks in row order (one walk down the table instead of back to the top for every pick),
  checking each row first (same bin, available and selected quantity as read; the typed value must read back unchanged);
  pass 3 re-reads the table and requires every picked row to show exactly the planned quantity and every other row to be
  unchanged. Any mismatch cancels that material only (log `Pick Pass Aborted` / `Pick Verification Failed`, red) and the
  delivery goes on with the other materials. Nothing is logged as `Bin Selection` for a cancelled material. No search for a
  "nearby" row is ever done in this mode. `two_pass` is part of the `--json` settings. `--dry-run` ignores the flag (nothing is
  entered). New in 0.22.0: try it on a single delivery first and check `log.tsv` for `Pick Verified`.
* **`--lt03-show-vt11[=bool]`** + **`--lt03-vt11-variant=NAME`** (default off; `[abc.manual_to].show_vt11` / `vt11_variant`):
  optional last step of a **real** run. SAP is left on VT11: the variant is applied, the run's shipments are pasted into the
  shipment field from the Windows clipboard (Shift+F12; falls back to row-by-row), the list is executed and all shipment
  checkmarks are ticked (`tbar[1]/btn[30]`, from the `manual_to` macro). It runs before the summary, so the `--json` line stays
  last, and never changes the exit code (a failure is printed and logged as `VT11 Display`). Without the flag, or with the flag
  but no variant (a note is printed), the run is exactly as before. Also runs after a `--dry-run` (nothing is created); ignored by parallel runs
  (`--conn-count` / `--multi-conn`). The control ids are from the macro: **not yet run live**, try one shipment first.
  The effective values are echoed in the result (`settings`). Flags that are not LT03's are rejected with a message.
* **`--lt03-show-shipments-only`** (needs `--lt03-vt11-variant` / `vt11_variant`; built, **not yet run live**): for a calling
  program. No VL06O / ZMDESNR / LT03: only VT11 with the variant, the given shipments pasted, executed, all checkmarks ticked,
  SAP left on that list. Shipments come from `--shipments`, `--shipments-file` (txt/csv/xlsx/**json**, `-` = stdin) and
  `--shipments-clipboard`; JSON is accepted in the file, stdin and clipboard: `["1","2"]`, `[1,2]`, `{"shipments":[...]}`,
  or objects with `shipment_number` / `shipment` / `tknum`. With `--json` the last line is
  `{"schema":1,"tcode":"LT03","kind":"show_shipments","ok":...,"shipments":[...],"ticked":n,"error":...}`; a failed step exits non-zero.
  Not combinable with `--multi-conn` / `--conn-count` / `--lt03-resume`.
* **Result.** With `--json` the **last line on stdout** is one JSON object (`schema` 1). Everything above it is the
  human-readable log and may be shown to the user live; take the last line that starts with `{`. Exit code: `0` = ok,
  `1` = a delivery/shipment failed or an error stopped the run ("no data" / "nothing to pick" are not failures).

  Run (real or `--dry-run`):
  ```json
  {"schema":1,"tcode":"LT03","version":"0.21.0","date":"2026-11-17","dry_run":false,"ok":true,"failures":0,
   "run_id":"run_093012","run_dir":"C:\\reports\\MANUAL_TO\\2026-11-17\\run_093012",
   "settings":{"bin_pick_strategy":"fifo","age_cutoff_days":30,"allow_relabel":true,"skip_blacklist":true,
               "blacklist_material_policy":"allow_material_skip_bins","shipto_strategy":"first","proceed_without_gr":true,
               "warehouse":"WH01","dry_run":false,"resume":false,"vl06o_per_shipment":false,"vl06o_variant":"...",
               "vl06o_layout":"...","zmdesnr_variant":"...","zmdesnr_layout":"...","reports_dir":"..."},
   "files":["...\\log.tsv","...\\result.tsv","...\\summary.json","...\\summary.html"],
   "units":[{"unit":"all","shipments":["24483092"],"status":"done","message":"",
     "deliveries":[{"delivery":"D1","shipment":"24483092","ship_to":"S1","status":"created","detail":"TO 123",
       "materials":[{"material":"M1","open_qty":150.0,"skipped":null,
         "picks":[{"bin":"B1","qty":100.0,"reason":"whole bin","relabel":false,"repack":false,"gr_date":"2026-11-01"}]}]}]}]}
  ```
  `status` of a unit: `done` | `no_data` | `failed`; of a delivery: `created`, `planned` (dry run), `no_items`,
  `in_process`, `nothing_picked`, `failed`. The same object (without `files` of the HTML, which is written afterwards) is
  `summary.json` in the run folder, so a GUI can also read finished runs from disk (`<reports_dir>\MANUAL_TO\<date>\run_*\`).
  `--show-last --json` gives `{"kind":"show_last","ok":true,"picks_file":...,"run_dir":...,"shipments":[...],"picks":[[...]]}`
  and `--summarize[=date] --json` gives `{"kind":"summarize","ok":true,"day":...,"written":[...html files]}`; neither
  touches SAP.
  **Errors** (bad flag, no shipments, SAP not reachable, ...) end in `{"schema":1,"tcode":"LT03","ok":false,"error":"..."}`
  and exit code 1; clap's own usage errors (unknown flag) go to stderr before any JSON.
* **Progress.** Parse the log lines on stdout for live progress (they are plain text, one event per line); with
  `--conn-count` / `--multi-conn` each line carries the `[sN]` session tag.
* **One thing at a time per SAP session:** the GUI should not start two LT03 processes against the same SAP session
  (use `--conn-count` instead; it opens its own sessions and closes them).

A pick is flagged `relabel` when its bin is not on the delivery's ship-to whitelist and `repack` when its quantity
is not a multiple of the pallet size (the most common bin quantity of the material). The shipment column of the
files is filled when the VL06O layout has a `Shipment Number` column; set `vl06o_per_shipment = true` to run
VL06O once per shipment instead.

### Sequence (config-driven) with a faster cadence

```bash
./sap_automation.exe --run-sequence --iterations=5 --interval-seconds=10
```

### Regular 149 plant loop (omit run-type or use `none`)

Config plants under `[tcode.y_xx_99999999]`:

```toml
[tcode.y_xx_99999999]
variant = "my_variant"
layout = "ZMDESNR_MUSTGO_LAYOUT"
export_type = 1
plants = ["PLT1", "PLT2"]
```

CLI override (wins over config):

```bash
./sap_automation.exe --tcode=Y_XX_99999999 --plants=PLT1,PLT2
# equivalent:
./sap_automation.exe --tcode=Y_XX_99999999 --tcode-run-type=none --plants=PLT1,PLT2
```

Each plant exports as `{timestamp}_y_149-{plant}.txt` under `<reports_dir>\y_149\`.

### Smoke test without SAP

```bash
./sap_automation.exe --run-loop --skip-sap-check
```

## How It Works

### Interactive Mode (Default)

When you run `./sap_automation.exe` with no arguments:

- Shows the TUI menu system
- Requires user input for navigation
- Provides full access to all features

### Unattended Mode

Triggered by any subcommand (`run-loop`, `run-sequence`) or any of the top-level flags described above:

- No user interaction required
- Uses `config.toml` (when present) plus any CLI overrides
- Prints a "CLI overrides applied" summary line when overrides are in play
- Exits automatically when complete; non-zero exit code on failure

## Wrapper Script Examples

### Windows Batch File

```batch
@echo off
echo Starting SAP Automation Loop
sap_automation.exe --run-loop --tcode=vt11 --iterations=3
if %ERRORLEVEL% EQU 0 (
    echo Loop completed successfully
) else (
    echo Loop failed with error code %ERRORLEVEL%
)
pause
```

### PowerShell Script

```powershell
Write-Host "Starting SAP Automation Sequence"
& ".\sap_automation.exe" --run-sequence --iterations=5
if ($LASTEXITCODE -eq 0) {
    Write-Host "Sequence completed successfully" -ForegroundColor Green
} else {
    Write-Host "Sequence failed with error code $LASTEXITCODE" -ForegroundColor Red
}
```

### Linux/Mac Shell Script

```bash
#!/bin/bash
echo "Starting SAP Automation Loop"
if ./sap_automation.exe --run-loop --tcode=vt11; then
    echo "Loop completed successfully"
else
    echo "Loop failed with error code $?"
    exit 1
fi
```

## Notes

- `--skip-sap-check` is for testing without a live SAP session.
- Validation runs **before** any SAP connection is attempted, so bad flag combos error out instantly.
- Ctrl+C still interrupts execution at any time.
- The "consumed" `_.csv` rename of VT11 ListCheck files only happens when the legacy merge is in use; passing `--delivery-file` skips that step.

## Meta run: `--run-plan`

`sap_automation --run-plan=<NAME> --run-date=<DATE|A..B|WKnn> [--plan-job=<login|N>[,..]] [--plan-dry-run] [--output-format=<tsv|xlsx>]`
runs the `[plan.<NAME>]` section of config.toml (see `config.toml.example`). A plan is a list of **jobs**; a job is one saved
`--new-conn=logon` login with an ordered list of **steps**; a step is `rname` (name, `"a,b"` or a list), `loop`, `merge` and optional
`out_suffix`, `output_format`, `skip_existing`. Jobs run in parallel, the steps of one job one after another, and every step is a child
process of this exe (`--rname ... --new-conn=logon --new-conn-user <login>`), so each step logs on, runs and closes its own SAP
connection. The jobs may start together: logons take turns through a machine-wide lock. Options are inherited step > job > plan >
`--output-format` on the `--run-plan` command. A step with `loop = true` needs a range or week; a step without it runs the range as one
SAP run (week reports such as `add_del`, `nc_tsp`, `inb_tsp`). A failed step does not stop its job unless `stop_on_error = true`; the
exit code is non-zero if any step failed. Child output is shown with a `[login step/steps]` prefix (children have no terminal, so the logins must
be saved: `--new-conn=logon` alone saves one). `--plan-dry-run` prints every command and starts nothing; `--plan-job` runs only some jobs.

**Ctrl-C:** with `--new-conn` in a plain console (no full-screen shell) Ctrl-C, Ctrl-Break or closing the window closes the SAP window / connection that run opened, then exits with 130 (in the shell, Ctrl-C does the same as before). In `--run-plan` Ctrl-C reaches every step (same console), each closes its own connection, no further step starts, and a step that has not ended 45 s after Ctrl-C is killed; exit code is non-zero. A hard kill (Task Manager) cannot clean up.

**`--new-conn=sso`:** like `--new-conn=logon` (a new connection through the SAP Logon window, `[new_conn] connection_name`, same logon lock and Ctrl-C cleanup) but the entry is started with plain Enter and SAP logs in through SSO: no credentials are read, typed or saved, and `--new-conn-user` is not allowed. A notice popup after logon (for example about earlier failed attempts) is confirmed with Enter; if the logon screen stays after `login_timeout_secs` the run stops with an error. In a plan, a job `{ sso = true, steps = [...] }` (no `user`) runs its steps this way.

**Open a connection and stop:** with no run directive (no `--rname`, `--tcode`, loop, sequence, plan...), `--new-conn=sso` opens the SSO connection, logs in, **leaves it open** and exits; `--new-conn=logon --new-conn-user <name>` does the same with that saved login (a wildcard works) when it exists. If the named login is not saved, or no `--new-conn-user` is given, `--new-conn=logon` still only saves a login (asks user and password, never touches SAP). Ctrl-C during the logon closes the half-open connection; once it is logged in nothing is closed.

## Scorecard reports (`pallets`, `dispatches`, `n999`, `util`)

Port of the checked rows of the scorecard macro. Each is a normal `--rname` report for ONE day
(`--run-date=2026-12-14`; `--loop` / `--merge` / `--output-format=xlsx` work as for the others) and writes
`<reports_dir>\scorecard\<today>\<rname>\<MM-DD-YYYY>_<RNAME>_<TABLE>.tsv`:

| rname | Flow | Tables | Config |
|---|---|---|---|
| `pallets` | VT11 -> VL06O -> ZVT11 Closed -> ZMDETPC (the `k2xx` flow; `date` = ZVT11 shipment end date, `-` if missing) | `vl06o`, `pivot` (plant x sum of `total`), `vt11`, `zvt11` | `[abc.pallets]` (the `[abc.k2xx]` keys) |
| `dispatches` | VT11 (column widths optimised so `Seal Number 2` is complete) -> expedite / charter split | `dispatches`, `counts` | `[abc.dispatches]`: `vt11_variant`, `vt11_layout`, `exclude_trailer`, `exclude_seal`, and the rule groups `[[abc.dispatches.expedite_rules]]` / `[[abc.dispatches.charter_rules]]` (required; one block = AND, blocks = OR; whole-cell wildcard patterns) |
| `n999` | LX03 error-bin list, rows with a text bin (`NOT-IN-BIN`) dropped like the macro's filter -> pivot plant x storage type (no data = no error bins: header-only tables) | `lx03`, `pivot` | `[abc.n999]`: `lx03_variant`, `lx03_layout`, `drop_text_bins` (default `true`; `false` keeps the text-bin rows) |
| `util` | LX04 capacity overview read off the screen, one summary row per variant | `summary` (`variant`, `occupied`, `empty`, `usage`, `load`) | `[abc.util]`: `variants` (list), `storage_type` (the row kept) |

`inb_tsp` is part of the scorecard too. A plan runs them all under one folder:

```toml
[plan.scorecard]
out_folder = "scorecard"        # also --out-folder; inb_tsp then writes to scorecard\<date>\inb_tsp
jobs = [ { user = "login1", steps = [ { rname = "pallets,dispatches,n999,util,inb_tsp" } ] } ]
```

`sap_automation --run-plan scorecard --run-date 2026-12-14`. Not part of this tool (the macro's unchecked rows): `yard`
and `missing_mat`, which warehouse-util handles. Live status: run live by the owner 2026-12-15, works (the LX03 headless export, the VT11 optimise-widths menu and the LX04 label reading). Golden-tested offline against the real exports and macro sheets of 2026-12-14/15 (`tests/fixtures/{pallets,n999,dispatches,util}`). `util` reads the six labels of a row in column order (their columns shift with the number width); a variant whose storage type row is missing or incomplete stops the run.
