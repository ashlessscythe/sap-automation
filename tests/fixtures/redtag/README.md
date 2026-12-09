# redtag fixtures

Anonymised subset of one real weekly `redtag` ZMDESNR user-activity export (week 49) and of the
macro sheet of the same run. Used by `tests/redtag_golden.rs`, `redtag_runner.rs` and
`redtag_iterate.rs`.

## Origin

* `real/raw_zmdesnr.txt`: SAP "text with tabs" export, byte-exact in structure: CRLF, tab columns,
  blank lines, header, `*` totals row, space-padded `Qty`, zero-padded serials, rows with
  trailing blank fields cut. Marked `-text` in `.gitattributes`: do not re-encode or normalise
  line endings.
* `expected_zmdesnr.tsv`: the macro's sheet `ZMDESNR_` (all rows, same order), canonical headers,
  date and time cells as ISO text, LF line ends. Cut from the macro rows, not computed by the code
  under test.
* `expected_pivot.tsv`: `created_on` x `plant` counts of those rows (long form).

## Subset

All rows of every serial that one of the four configured users touched (this keeps every row of
the macro sheet and the duplicate / palletized rows that must drop out), plus every 40th other
serial with all its rows. Export order is kept. The `*` totals row holds the quantity sum of the
subset rows.

## Anonymisation

Consistent substitutions over the export and the expected files: serials (order-preserving, same
width and zero padding), customer names (`CUSTOMER nnn`), material numbers, part descriptions
(`PART DESC nn`), deliveries, shipments, plants (`PLnn`, order-preserving), user ids (the four
configured ones are `USER01`..`USER04`, others `OTHRnn` / `RFUSERnnn`) and dates (all shifted by
the same number of days, still ISO). Statuses, storage locations, quantities and times are
unchanged.

## Not in the data

Every row of the export has status `ASH`, so the status criterion is covered by the unit tests and
by a changed configured status only.
