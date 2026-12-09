# SAP Automation Configuration Guide

This document describes the configuration system for the SAP Automation tool.

## Configuration File Structure

The configuration file (`config.toml`) uses the TOML format and is organized into several sections:

### Build Section

Contains build-related configuration:

```toml
[build]
target = "i686-pc-windows-msvc"
```

### Global Section

Contains global configuration settings:

```toml
[global]
instance_id = "AB2"
reports_dir = "C:\\temp\\reports"
default_tcode = "VT11"
```

- `instance_id`: The SAP instance ID to connect to
- `reports_dir`: Directory where reports will be saved
- `default_tcode`: Default transaction code to use
- `create_missing_layout` (optional, bool, default `false`): when an export run does not find its layout in SAP and a `[layouts.<TCODE>.<NAME>]` section exists, create and save it and carry on. `--create-missing-layout` overrides it.

### TCode Sections

Contains configuration for specific transaction codes:

```toml
[tcode.VT11]
variant = "testing_7"
layout = "my_layout"
date_range_start = "01/01/2023"
date_range_end = "12/31/2023"
by_date = "true"

[tcode.VL06O]
variant = "delivery_layout"
layout = "delivery_view"
column_name = "Shipment Number"

[tcode.ZEXSNR]
variant = "serial_variant"
layout = "serial_layout"
tab_number = "2"
serial_number = "SN12345"
```

Each TCode section can have the following parameters:

- `variant`: SAP variant to use
- `layout`: Layout to apply
- `column_name`: Column name for data extraction
- `date_range_start`: Start date for date range
- `date_range_end`: End date for date range
- `by_date`: Whether to filter by date
- `serial_number`: Serial number for ZEXSNR
- `tab_number`: Tab number for ZEXSNR
- Additional custom parameters as needed

### Loop Section

Contains configuration for loop operations:

```toml
[loop]
tcode = "VT11"
iterations = "4"
delay_seconds = "15"
param_list_header = "Shipment Number"
param_set_field = "date"
param_set_value = ""
```

- `tcode`: Transaction code to use in the loop
- `iterations`: Number of iterations to run
- `delay_seconds`: Delay between iterations
- Additional parameters with `param_` prefix

### ABC Headless Section (`[abc.mustgo]`)

Optional. Used only by `--rname=mustgo` (and the ABC Headless > mustgo menu entry). Every key is optional; a missing,
empty or wrongly typed key falls back to the default. Precedence: CLI flag > `[abc.mustgo]` > `[global]` > default
(`--reports-dir` / `--date-format` / `--ignore-display-error` are the CLI side).

```toml
[abc.mustgo]
vt11_variant = "VT11_XDOCK_VARIANT"   # VT11 variant (carries the shipment selection)
zmdesnr_variant = "ZMDESNR_MUSTGO_VARIANT"     # ZMDESNR variant (carries the date)
zmdesnr_layout = "ZMDESNR_MUSTGO_LAYOUT"      # ZMDESNR layout (19 columns)
lt23_layout = "LT23_MUSTGO_LAYOUT"           # LT23 layout
lt23_create_layout = false      # true: create the LT23 layout from the built-in column list when it is missing
warehouse = "WH01"               # LT23 warehouse
delete_exports = true           # delete each temporary export after it was loaded
ignore_display_error = true     # treat "no display authorization" as harmless (VT11)
```

`[abc.toyota]` (used by `--rname=toyota`) takes the same keys with the same defaults except `vt11_variant`, which defaults to
`VT11_TOYOTA_VARIANT`:

```toml
[abc.toyota]
vt11_variant = "VT11_TOYOTA_VARIANT"
```

`[abc.misc]` (used by `--rname=misc`) takes `vt11_variant` (default `VT11_MISC_VARIANT`), `vt11_layout` (`VT11_LAYOUT`), `vl06o_layout`
(default `VL06O_INV_LAYOUT`), `ship_point_marker`, `delete_exports` and `ignore_display_error`; `misc` does not call ZMDETPC, so
`zmdetpc_variant` is ignored. A shipping point that contains `ship_point_marker` is replaced by the first parenthesised part of the
ship-to name (default marker `PLACEHOLDER_SP`: set the real text of your site).

```toml
[abc.misc]
vt11_variant = "VT11_MISC_VARIANT"
vl06o_layout = "VL06O_INV_LAYOUT"
ship_point_marker = "PLACEHOLDER_SP"
```

| Key | Default |
| --- | --- |
| `vt11_variant` | `VT11_XDOCK_VARIANT` |
| `zmdesnr_variant` | `ZMDESNR_MUSTGO_VARIANT` |
| `zmdesnr_layout` | `ZMDESNR_MUSTGO_LAYOUT` |
| `lt23_layout` | `LT23_MUSTGO_LAYOUT` |
| `lt23_create_layout` | `false` (a missing layout fails the run; the creation path has not been run live) |
| `warehouse` | `WH01` |
| `delete_exports` | `true` |
| `ignore_display_error` | `true` |

`reports_dir` and `date_format` are not part of the section: they come from `--reports-dir` / `--date-format`, else
`[global]`. **`[global].date_format` must match the date format of the SAP user**: the same text is typed into VT11
(`K_DATEN`), and it is also the format used to read dates from the exports (ISO dates, as seen in the real exports, are
accepted whichever name is set). The built-in default is `mm/dd/yyyy`.

### ABC Headless Section (`[abc.xdock]`, `[abc.toyota]`, `[abc.misc]`)

Optional, same rules as `[abc.mustgo]` (CLI flag > `[abc.xdock]` > `[global]` > default; wrong or empty values fall back).
Used only by `--rname=xdock` (and the ABC Headless > xdock menu entry). `reports_dir` and `date_format` come from the CLI /
`[global]` as above.

```toml
[abc.xdock]
vt11_variant = "VT11_XDOCK_VARIANT"   # VT11 variant
vt11_layout = "VT11_LAYOUT"       # VT11 layout (13 columns incl. shipment_number)
vl06o_layout = "VL06O_XDOCK_LAYOUT"          # VL06O layout (delivery, ship-to, name, external id, GM, plant, no. of packages)
zmdetpc_variant = "ZMDETPC_VARIANT"   # ZMDETPC variant (taken from the toyota row of the spec; check it exists)
delete_exports = true           # delete each temporary export after it was loaded
ignore_display_error = true     # treat "no display authorization" as harmless (VT11)
# date_range_buffer = 3         # optional, any [abc.<report>]: days added each side of the run date range
                                # of every tcode that sets one (VT11, ZMDETPC). Unset: ZMDETPC gets 3 on a
                                # week run (WKnn), everything else 0. `--date-range-buffer` wins.
```

### ABC Headless Section (`[abc.k2xx]`)

Optional, same rules as the other `[abc.<report>]` sections (CLI flag > `[abc.k2xx]` > `[global]` > default; wrong or empty
values fall back). Used only by `--rname=k2xx` (and the ABC Headless > k2xx menu entry). Verified on live SAP (2026-11-11); the
names below are the ones of the macro. The run also writes
a pivot (`plant`, sum of `total`), so the `vl06o_layout` must contain the plant column (the `pallets` layout does); there is no
key to switch the pivot off.

```toml
[abc.k2xx]
vt11_variant = "VT11_K2XX_VARIANT" # VT11 variant
vt11_layout = "VT11_LAYOUT"       # VT11 layout (13 columns incl. shipment_number)
monday_include_sunday = true    # a Monday run date makes VT11 start on the Sunday before (Sunday..Monday)
vl06o_layout = "pallets"        # VL06O layout (delivery, ship-to, name, deliv. date, GM, plant, external id, no. of packages)
zvt11_variant = "k2xx_"         # ZVT11 Closed variant
zvt11_layout = "ZVT11_K2XX_LAYOUT"        # ZVT11 layout (date, trailer, shipment, delivery, plant, ship to/from name, shipment end date)
zvt11_days = 100                # ZVT11 Closed date window: run date minus/plus this many days (the delivery list is the filter)
zmdetpc_variant = "ZMDETPC_VARIANT"   # ZMDETPC variant
delete_exports = true           # delete each temporary export after it was loaded
ignore_display_error = true     # treat "no display authorization" as harmless
# date_range_buffer = 3         # as in [abc.xdock]: VT11 and ZMDETPC only; it is not added to the ZVT11 window
```

### ABC Headless Section (`[abc.relabel]`)

Optional, same rules as the other `[abc.<report>]` sections (CLI flag > `[abc.relabel]` > `[global]` > default; wrong or empty
values fall back). Used only by `--rname=relabel` (and the ABC Headless > relabel menu entry). Verified on live SAP (2026-11-11);
the names are the ones of the macro. `relabel` reads the `VL06O` table written by `k2xx` for the same run date and day from
`<reports_dir>\K2XX\<today>\k2xx\`, so `reports_dir` must be the same as for the `k2xx` run. The History call (ZMDESNR by serial)
uses the same variant and layout as the call by deliveries.

```toml
[abc.relabel]
zmdesnr_variant = "ZMDESNR_RELABEL_VARIANT" # ZMDESNR variant of both calls
zmdesnr_layout = "ZMDESNR_RELABEL_LAYOUT"  # ZMDESNR layout of both calls (20 columns, see the live verification checklist)
delete_exports = true            # delete each temporary export after it was loaded
ignore_display_error = true      # treat "no display authorization" as harmless
label_plant = "PL55"             # plant of the label rows (blocks B4-B6)
alias_plant = "AL55"             # label_plant rows of an alias customer count as this plant while the blocks are built
alias_customers = ["ALIAS_A*", "ALIAS_B*", "ALIAS_C*"]   # customer patterns (case-insensitive, `*` and `?` wildcards)

# 4-label rules (see below): without any block every row gets 2 labels
# [[abc.relabel.four_label_rules]]
# customer  = "ALIAS_A*"
# plant     = "PL55"
# container = "C0017*"
```

**4-label rules (`[[abc.relabel.four_label_rules]]`, relabel only).** Every row of `combined` gets `_of_labels = 2`
unless it matches a rule, then it gets 4. One `[[...]]` block is one rule; add as many as you need.

- Inside a block **all** keys you set must match (AND); keys you leave out are ignored. Keys: `customer`, `plant`, `container`.
- Between blocks it is OR: a row only has to match one block.
- Patterns are case-insensitive, `*` and `?` are wildcards, and the whole value must match. `plant` is the row's real plant, not the alias plant.
- A block with no key is an error (it would match every row). No blocks at all = everyone gets 2.
- Yellow rows (history hits) are not special: yellow only feeds repack's exclusion list.

```toml
# every row of one customer
[[abc.relabel.four_label_rules]]
customer = "ALIAS_A*"

# a customer, only from one plant
[[abc.relabel.four_label_rules]]
customer = "CUSTOMER 034*"
plant    = "PL55"

# a container family, any customer, any plant
[[abc.relabel.four_label_rules]]
container = "C0017*"

# all three keys at once
[[abc.relabel.four_label_rules]]
customer  = "CUSTOMER 201*"
plant     = "PL50"
container = "C00152??"
```

### ABC Headless Section (`[abc.repack]`)

Optional, same rules as the other `[abc.<report>]` sections. Used only by `--rname=repack` (and the ABC Headless > repack menu
entry). `repack` reads the `VL06O` table written by `k2xx` and the `combined` table written by `relabel` for the same run date and
day from `<reports_dir>\K2XX\<today>\k2xx\` and `...\relabel\`, so `reports_dir` must be the same as for those runs. The History
call (ZMDESNR by serial) uses the same variant and layout as the call by deliveries. The plant keys are the same as in
`[abc.relabel]` (the alias rule is the same), `history_warehouse` is the warehouse number of the History rows that are kept
(status `UNP`). It has run against live SAP.

```toml
[abc.repack]
zmdesnr_variant = "ZMDESNR_REPACK_VARIANT" # ZMDESNR variant of both calls
zmdesnr_layout = "ZMDESNR_REPACK_LAYOUT"   # ZMDESNR layout of both calls (see the live verification checklist)
delete_exports = true            # delete each temporary export after it was loaded
ignore_display_error = true      # treat "no display authorization" as harmless
label_plant = "PL55"             # plant of the rows of block R4
alias_plant = "AL55"             # label_plant rows of an alias customer count as this plant while the blocks are built
alias_customers = ["ALIAS_A*", "ALIAS_B*", "ALIAS_C*"]   # customer patterns (case-insensitive, `*` and `?` wildcards)
history_warehouse = "WH01"       # keep History rows of this warehouse number (and status UNP)
```

**All site-specific names (variants, layouts, warehouse, plant codes, customer patterns) come from `config.toml`.** The built-in
defaults are neutral placeholders (`VT11_XDOCK_VARIANT`, `PL55`, ...), so a run without the matching keys will fail in SAP or
treat no row as special. `config.toml.example` lists every key; keep your real values in the git-ignored `config.toml`.

### ABC Headless Section (`[abc.nc_tsp]`)

Optional, same rules as the other `[abc.<report>]` sections (CLI flag > `[abc.nc_tsp]` > `[global]` > default). Used only by `--rname=nc_tsp`
(and the ABC Headless > nc_tsp menu entry). `variant` is the ZMDESNR variant of the user-activity report (tab 7), `status` and `warehouse` are
the required status and warehouse number of the kept rows, `excluded_containers` are container patterns (`*` and `?`, case-insensitive) that the
first filter drops. The ZMDESNR column list comes from `[layouts.ZMDESNR.nc_mp]` (below): it is applied to the displayed list on the fly and
**never saved**; the section is required, an empty column list or a blank title is an error. Run live by the owner (2026-12-01); the output matched the macro.

```toml
[abc.nc_tsp]
variant = "ZMDESNR_NC_TSP_VARIANT"
status = "TSP"
warehouse = "E01"
excluded_containers = ["KC*"]    # default: only KC*

[layouts.ZMDESNR.nc_mp]
columns = ["Serial #", "Pallet", "Parent serial number", "Storage Location", "Status", "Customer Name", "Storage Bin", "Material Number", "Qty", "Part Description", "Created on", "Delivery", "Plant", "Warehouse Number", "Gross Weight", "Container"]
```

### ABC Headless Section (`[abc.redtag]`)

Same rules as the other `[abc.<report>]` sections (CLI flag > `[abc.redtag]` > `[global]` > default). Used only by `--rname=redtag` (and the ABC Headless >
redtag menu entry). `variant` is the ZMDESNR variant of the user-activity report (tab 7), `status` the required status of the kept rows (default `ASH`).
`created_by` is the list of user ids whose rows are kept: it has **no default**, a missing or empty list is an error before any SAP step. The column list comes
from `[layouts.ZMDESNR.rtg]`: applied on the fly, **never saved**; required, a blank title is an error. It has run against live SAP.

```toml
[abc.redtag]
variant = "ZMDESNR_REDTAG_VARIANT"
status = "ASH"
created_by = ["USER01", "USER02"]

[layouts.ZMDESNR.rtg]
columns = ["Serial #", "Pallet", "Parent serial number", "Storage Location", "Status", "Customer Name", "Storage Bin", "Material Number", "Qty", "Part Description", "Created on", "Time", "Delivery", "Plant", "Warehouse Number", "Created by", "Palletized", "Shipment Number"]
```

### ABC Headless Section (`[abc.rma]`)

Optional, same rules as the other `[abc.<report>]` sections (CLI flag > `[abc.rma]` > `[global]` > default). Used only by `--rname=rma`
(and the ABC Headless > rma menu entry). `date_field` chooses the VT11 date the run date is typed into: `"actual_end"` (default, actual
shipment end) or `"created"` (creation date; the actual shipment end fields are blanked so a variant cannot add a second date limit).
Any other value is an error before any SAP step. `vt11_variant` (shipment list, no layout), `vl06o_variant` (optional, empty = none) /
`vl06o_layout`, `zvt11_variant` / `zvt11_layout` / `zvt11_days` (ZVT11 Closed for the deliveries, run date +- days, default 100),
`zmdetpc_variant`. `[layouts.VL06O.<name>]` / `[layouts.ZVT11.<name>]` are only needed for `--create-missing-layout`. Not run against
live SAP yet.

```toml
[abc.rma]
date_field = "actual_end"          # or "created"
vt11_variant = "VT11_RMA_VARIANT"
vl06o_variant = ""
vl06o_layout = "VL06O_RMA_LAYOUT"
zvt11_variant = "ZVT11_RMA_VARIANT"
zvt11_layout = "ZVT11_RMA_LAYOUT"
zvt11_days = 100
zmdetpc_variant = "ZMDETPC_VARIANT"
```

### ABC Headless Section (`[abc.nc_masterpack]`)

Optional, same rules as the other `[abc.<report>]` sections (CLI flag > `[abc.nc_masterpack]` > `[global]` > default). Used only by `--rname=nc_masterpack`
(and the ABC Headless > nc_masterpack menu entry). `tsp_variant`, `ash_variant` and `pal_variant` are the three ZMDESNR user-activity variants (tab 7, one SAP
run each), `warehouse` the warehouse number of the kept rows, `excluded_plants` and `excluded_containers` patterns (`*` and `?`, case-insensitive) that are
dropped, `min_gross_weight` the number the gross weight must exceed. The column list comes from `[layouts.ZMDESNR.nc_mp]` (the same section as `nc_tsp`, see
above): applied on the fly, **never saved**; required. It has run against live SAP.

```toml
[abc.nc_masterpack]
tsp_variant = "ZMDESNR_NC_MP_TSP_VARIANT"
ash_variant = "ZMDESNR_NC_MP_ASH_VARIANT"
pal_variant = "ZMDESNR_NC_MP_PAL_VARIANT"
warehouse = "E01"
excluded_plants = ["PL90"]
excluded_containers = ["KC*"]
min_gross_weight = 60
```

### ABC Headless Section (`[abc.add_del]`)

Optional, same rules as the other `[abc.<report>]` sections (CLI flag > `[abc.add_del]` > `[global]` > default). Used only by `--rname=add_del`
(and the ABC Headless > add_del menu entry). Keys: `vt11_variant` / `vt11_layout` (shipment list), `vl06o_variant` (optional) / `vl06o_layout`
(item view, kept as exported), `zvt11_variant` / `zvt11_layout` / `zvt11_days` (ZVT11 Closed for the deliveries, run date +- days, default 100),
`vt22_variant` / `vt22_layout` (VT22 change documents; no dates are typed, the variant carries the selection window; the layout must exist in SAP,
an unknown name is an error), `zmdetpc_variant`. No `[layouts.*]` section is needed. It has run against live SAP.

```toml
[abc.add_del]
vt11_variant = "VT11_ADD_DEL_VARIANT"
vt11_layout = "VT11_ADD_DEL_LAYOUT"
vl06o_layout = "VL06O_ADD_DEL_LAYOUT"
zvt11_variant = "ZVT11_ADD_DEL_VARIANT"
zvt11_layout = "ZVT11_ADD_DEL_LAYOUT"
zvt11_days = 100
vt22_variant = "VT22_ADD_DEL_VARIANT"
vt22_layout = "VT22_ADD_DEL_LAYOUT"
zmdetpc_variant = "ZMDETPC_VARIANT"
```

### ABC Headless Section (`[abc.inb_tsp]`)

Optional, same rules as the other `[abc.<report>]` sections (CLI flag > `[abc.inb_tsp]` > `[global]` > default). Used only by `--rname=inb_tsp`
(and the ABC Headless > inb_tsp menu entry). `variant` is the ZMDESNR variant of the user-activity report (tab 7, information radial);
`exclude_plants` are plant codes removed from the result (case-insensitive); `ignore_bins` are bin **prefixes** (case-insensitive) that are never
de-duplicated (this replaces the substring match of the old `inb_rs.exe`); `storage_locations` are the storage locations kept (only this list, there is
no bin-prefix fallback); `dedup_seconds` is the window for the same `created_on` / `created_by` / `storage_bin`; `drop_nonblank_parent` keeps only
rows with a blank parent serial. The column list comes from `[layouts.ZMDESNR.u_activity]` (14 titles: the 8th is `""` for the blank-titled
customer column, and `"Storage Bin"` is listed TWICE because SAP offers two columns with that title; only the one exported as `StorageBin` is used, the
other (`Bin`) is dropped, and an export with `Bin` but no `StorageBin` is an error): applied on the fly, **never saved**, required unless `layout` is set.
`layout = "NAME"` (optional) selects a layout that already exists in SAP by name instead (after execute: layout button, then the same chooser as the other
ZMDESNR flows); the column list is then not built and `[layouts.ZMDESNR.u_activity]` is not needed (a blank value counts as not set, a non-string value is an
error). A name SAP does not know is an error, never an export with other columns (the opt-in `--create-missing-layout` / `create_missing_layout` can create it
from a `[layouts.ZMDESNR.<name>]` section). There is no CLI flag for it. The export columns must still be the 14 of the list (export headers `LM Serial` ... `Time Stamp`).
It has run against live SAP.

```toml
[abc.inb_tsp]
variant = "ZMDESNR_INB_TSP_VARIANT"
# layout = "SAVED_LAYOUT"         # optional: saved SAP layout by name (then no [layouts.ZMDESNR.u_activity] needed)
exclude_plants = ["PL90"]         # default: none
ignore_bins = ["XA-", "XB-"]      # prefixes, default: none
storage_locations = [4, 11]
dedup_seconds = 60
drop_nonblank_parent = true

[layouts.ZMDESNR.u_activity]
columns = ["LM Serial Number", "Status", "Parent serial number", "Plant", "Warehouse Number", "Storage Location", "Delivery", "", "Created By", "Created On", "Time", "Storage Bin", "Storage Bin", "Time Stamp"]
```

### New connection (`[new_conn]`)

Used by `--new-conn=logon` only (a brand-new SAP connection opened through the SAP Logon window).

```toml
[new_conn]
connection_name = "01. XXX - ERP Example"   # REQUIRED: entry name in the SAP Logon list (no default)
logon_window = "SAP Logon 800"              # title (part) of the SAP Logon window
credentials_dir = "%USERPROFILE%\\Documents\\SAP"   # folder of sap_newconn_<name>.txt / _key.bin; %VAR% expanded
user = "example_login"                       # optional: saved login to use, a wildcard pattern (* ?) on name or SAP user id; --new-conn-user wins
client = "100"                              # optional; when absent SAP's prefilled client stays
language = "EN"                             # optional; same
connect_timeout_secs = 60                   # wait for the new connection after Shift+Enter
login_timeout_secs = 30                     # wait for the logon / main screen
```

A missing `connection_name` is an error before SAP is touched. The section is kept when the config is saved.

### Layouts Section (`[layouts.<TCODE>.<NAME>]`)

Column lists of ALV layouts that the program can create and save in SAP (status: run live by the owner (2026-11-16) on VL06O (list-style editor, item view), ZVT11 and ZMDESNR (grid-style editor, including auto-create inside a `--rname` run); VT11, LT23, LX03/LX02, the 149 report and the VL06O header view have not been run live yet). One sub-table per tcode and layout name:

```toml
[layouts.VT11.VT11_EXAMPLE_LAYOUT]
columns = ["Shipment Number", "Delivery", "Planned shipment end"]
description = "optional, defaults to the layout name"
```

- `TCODE`: `VT11`, `VL06O`, `LT23`, `LX03`, `LX02` (list-style editor) or `ZMDESNR`, `ZVT11`, `Y_DN3_47000149` (grid-style editor); any other
  tcode is an error. Tcode and layout name are matched case-insensitively.
- `columns` (required): the column titles as SAP shows them, in layout order (the order is the order of the layout). A title listed
  twice asks for two columns with that title (SAP can list two, e.g. `Storage Bin`; the second one is an error "not found" if SAP has only one);
  an empty list is an error. An empty entry `""` stands for a column whose title is blank
  in SAP's column list (for example the customer column of ZMDESNR): put `""` at the position where that column belongs, one `""` per
  blank-titled column. Grid-style editor only (`ZMDESNR`, `ZVT11`, `Y_DN3_47000149`); with several blank-titled columns they are taken
  in the order SAP lists them. A column that SAP does not offer is an error and
  **nothing is saved**.
- `description` (optional): saved with the layout; default = the layout name.
- `view` (optional, `VL06O` only): `"item"` or `"header"`. The item view and the header view of VL06O have different columns and
  separate layouts. When set, the program checks which view the list shows (from the view toggle button of the toolbar) and stops
  with an error on a mismatch; when it cannot tell, it prints a warning and carries on. The export flows of this program use the
  item view. Without the key the layout is created for whatever view is on screen.
- Locked columns (for example `Delivery` in the VL06O item view) cannot be removed from a layout: they are left in place and may be
  listed in `columns` (they count as present).
- LX03 / LX02 layout names are limited to 12 characters.
- Used by `--tcode <T> --create-layout <NAME> [--overwrite]`, the main-menu item "Create / save layout" and, opt-in, by export runs that do not
  find their layout (`--create-missing-layout`, or `[global] create_missing_layout = true`; CLI wins over config, default off).
  An existing layout is never overwritten unless `--overwrite` is given.
- The section survives the program writing `config.toml` back (tested).

## Migration from Legacy Format

If you're upgrading from a previous version, you can use the migration tool to convert your configuration file to the new format:

```
cargo run --bin migrate_config
```

This will:

1. Create a backup of your existing config.toml as config.toml.bak
2. Convert your configuration to the new format
3. Save the new configuration to config.toml

## Configuration Management

The SAP Automation tool provides several ways to manage your configuration:

1. **Edit the config.toml file directly** - For advanced users who are comfortable with the TOML format
2. **Use the configuration menu in the application** - Navigate to "Configure SAP Parameters" in the main menu
3. **Use the configuration handlers in your code** - For programmatic configuration management

## Examples

### Basic Configuration

```toml
[build]
target = "i686-pc-windows-msvc"

[global]
instance_id = "JL2"
reports_dir = "C:\\temp\\reports"
default_tcode = "VT11"

[tcode.VT11]
variant = "testing_7"
layout = "my_layout"
```

### Multiple TCode Configuration

```toml
[global]
instance_id = "KM9"
reports_dir = "C:\\temp\\reports"

[tcode.VT11]
variant = "testing_7"
layout = "my_layout"

[tcode.VL06O]
variant = "delivery_layout"
layout = "delivery_view"

[tcode.ZEXSNR]
variant = "serial_variant"
layout = "serial_layout"
```

### Inbond Configuration

Used by menu **Inbond - Shipment to 149** (VL06O by shipment → 149 by delivery → paste-ready txt + Notepad):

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

Defaults match the values above when `[inbond]` is omitted. If `layout_149` is empty or not found in SAP, columns from `layout_columns` are set up via Change Layout and you are prompted to save under that name. This flow does not use `exec_rest`.

### Loop Configuration

```toml
[global]
instance_id = "SX4"
reports_dir = "C:\\temp\\reports"

[tcode.VT11]
variant = "testing_7"
layout = "my_layout"

[loop]
tcode = "VT11"
iterations = "4"
delay_seconds = "15"
param_list_header = "Shipment Number"
```
