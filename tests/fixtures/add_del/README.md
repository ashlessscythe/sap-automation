# add_del fixtures

Anonymised subset of the real raw exports of one weekly `add_del` run (week 48, 2026-12-03) and
of the macro workbook of the same run. Used by `tests/add_del_golden.rs`.

## Origin

* `real/raw_vt11.txt` (VT11, layout `btn_5_7`), `real/raw_vl06o.txt` (VL06O item view, layout
  `pallets`), `real/raw_zvt11.txt` (ZVT11 Closed, layout `add_del`), `real/raw_zmdetpc.txt`
  (ZMDETPC summarised), `real/raw_vt22.txt` (VT22, change documents of the shipment header,
  field overall transportation status): SAP "text with tabs" exports, byte-exact in structure
  (CRLF, tab columns, title blocks; the last VT22 line has no line end, as in the original).
  Marked `-text` in `.gitattributes`: do not re-encode or normalise line endings.
* `expected_zvt11.tsv` (11 columns), `expected_vt22.tsv` (7 columns), `expected_vl06o.tsv`
  (VL06O sheet) come from the sheets of the macro workbook of the same run; `expected_vt11.tsv`
  from the macro's raw VT11 workbook (canonical header names). Dates are `yyyy-mm-dd`, times
  `hh:mm:ss`, empty cells are empty.

## Subset

18 of the 296 shipments (all their rows in the original order): shipments with 1 to 3
deliveries, with duplicated ZVT11 rows per delivery, with a blank trailer and a trailer `NA`, with
deliveries without a ZMDETPC row (blank merge cells in the expected `zvt11`), and VT22 histories
with `YES`, `NO` and blank `changes` (one shipment with two tracking cycles, `NO` then `YES`; one
with two `NO`). The VL06O rows and ZMDETPC rows are those of the subset's deliveries; the
VT11 title line `Entries:` was set to the subset count (18). The macro sheets were restricted to
the same shipments / deliveries, never recomputed by the code under test.

## Anonymisation

Consistent substitutions over the whole original data set, then the subset was cut:
shipment, delivery and ship-to numbers are replaced order-preserving (sort order and numeric
shape are kept; ZMDETPC and VT22 keep their zero padding), plants become `PL01`.., ship-to
names `CUSTOMER nnn` (with a made-up number in brackets where the original had one),
service agents `AGTn`, planning points `TPnn`, users `USRnnn`, document numbers are made up,
trailer and seal numbers are random strings of the same shape (a trailer `NA` and blank ones
stay; no leading zeros, because the loader strips them). Company name and user in the title
blocks are replaced. Dates and times are unchanged.

## Edits after anonymising

* In `raw_zvt11.txt` the SECOND row of one duplicated delivery (shipment with three
  deliveries) has a different plant, so that "first row of a delivery is kept" is tested. The
  expected `zvt11` has the first row's plant, as the macro sheet.
* `expected_vt11.tsv`: the macro's raw VT11 workbook holds the full `Seal Number 2` text, the
  text-with-tabs list export cuts that column to about 14-15 characters (list column width). In
  the fixture the raw seal is the prefix of the expected one (same anonymised string, cut at the
  position of the original raw value); the test compares every other column cell by cell and the
  seal as a prefix. Every other column is the macro value as is.
