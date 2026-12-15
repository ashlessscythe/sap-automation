# n999 fixtures

Anonymised copy of the real raw LX03 export (variant + layout of the error-bin check) of one
`n999` scorecard run and of the macro workbook of the same day. Used by `tests/n999_runner.rs`.

* `real/raw_lx03.txt`: SAP "text with tabs" export, byte-exact in structure (CRLF, tab columns).
  Marked `-text` in `.gitattributes`: do not re-encode or normalise line endings.
* `expected_lx03.tsv`, `expected_pivot.tsv` come from the macro workbook sheets (`999_LX03_ERR_...`
  and `pivot`), never from the code under test, minus the rows the filter drops (see below). `expected_pivot.tsv` has `0` where the macro pivot
  has blank cells and no grand-total row.

## Differences from the macro sheets

* The macro sheet shows `0` in `transfer_order_no` where the export has no TO number (Excel
  conversion); `expected_lx03.tsv` keeps it blank like the export.
* The macro's `storage_bin` filter drops the rows whose bin is text: the two `NOT-IN-BIN` rows of
  this export are not in the expected files (107 rows, no `999` storage-type column in the pivot;
  the macro pivot of the later comparison of 2026-12-15 showed the same). The first macro sheet
  (09:25) still had those two rows, the later run did not; the report follows the later run and
  the macro code. Its `storage_type` sort changes nothing (same order as the export), so no sort.

## Anonymisation

Consistent substitutions of plants, bins (10-digit), materials and TO numbers; `NOT-IN-BIN`, dates,
times and quantities are unchanged.
