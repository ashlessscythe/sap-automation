# nc_masterpack fixtures

Anonymised subsets of the three real ZMDESNR user-activity exports of one weekly
`nc_masterpack` run (week 48, 2026-12-03) and of the macro sheets of the same run. Used by
`tests/nc_masterpack_golden.rs`, `nc_masterpack_runner.rs` and `nc_masterpack_iterate.rs`.

## Origin

* `real/raw_tsp.txt`, `real/raw_ash.txt`, `real/raw_pal.txt`: SAP "text with tabs" exports
  (status TSP, ASH, PAL), byte-exact in structure: CRLF, tab columns, blank lines, header,
  `*` totals row, space-padded `Qty`, thousands comma in `Gross Weight`, zero-padded serials and
  numeric bins. The pal export cuts `Delivery` to 7 characters. Marked `-text` in
  `.gitattributes`: do not re-encode or normalise line endings.
* `expected_tsp.tsv`, `expected_pal.tsv`, `expected_ash.tsv`: the macro's sheets (`ash` with
  `stat_1` / `stat_2`) restricted to the subset, canonical header names, LF line ends. They
  were cut from the macro rows, not computed by the code under test.

## Subset

Roughly 60-90 data rows per export (all originals in export order): rows kept by the filters and,
for each drop reason, rows dropped by it (pallet = 1, non-blank parent, weight below the limit,
other warehouse, `KC*` container, and combinations). `ash` rows were chosen to cover the four
`stat_1` / `stat_2` combinations (`TSP`/`PAL`, `TSP`/`-`, `-`/`PAL`, `-`/`-`); every serial an
`ash` row finds in `tsp` / `pal` is in those subsets, so the macro's lookup results stay valid.
The `*` totals row holds the quantity sum of the subset rows.

## Anonymisation

Consistent substitutions over all three exports and the expected files: serials / parents
(order-preserving, same width and zero padding), customer names (`CUSTOMER nnn`, bracket
numbers made up), storage bins (character-class preserving; numeric bins keep their relation to
the delivery), material numbers, part descriptions (`PART DESC nnn`), deliveries (digit-wise,
prefix-preserving, so the cut 7-character pal values stay a prefix of the full ones; not
order-preserving), containers (a `KC` prefix stays, others never start with `KC`), plants
(`PLnn`) and dates (all shifted by the same number of days, still ISO). Warehouse codes,
statuses, quantities and weights are unchanged. The drop reasons of every row were verified to be
the same before and after.

## Edits after anonymising

* One otherwise kept `tsp` row has gross weight exactly `60.000` (dropped, the rule is "strictly
  greater"); it is absent from `expected_tsp.tsv`.
* One kept `tsp` row and one kept `ash` row have a gross weight of `1,0xx.xxx`. The expected files
  carry the macro form (number, no comma). The production loader strips the thousands comma, so
  tables built from the raw files have no comma either.

## Known differences to the macro sheets

* `delivery`: the text export cuts it to 7 characters on the pal export, the macro sheet has the
  full value; the tests compare the raw value as a prefix.
* `gross_weight`: numbers without thousands comma in the macro sheets (the tests are
  comma-insensitive).
* The week's data holds no row of the plant the owner excludes, so the excluded-plant branch is
  tested by excluding a plant that is in the data and deriving the expectation from the expected
  sheets (`an_excluded_plant_drops_its_rows_from_tsp_and_ash`). Other statuses than the file's own
  do not occur in the exports, so the status criterion is covered by the unit tests only.
