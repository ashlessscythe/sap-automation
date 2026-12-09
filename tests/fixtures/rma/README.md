# rma fixtures

Anonymised copy of the real raw exports of one weekly `rma` run (week 49) and of the macro
workbook of the same run. Used by `tests/rma_golden.rs`, `tests/rma_runner.rs` and
`tests/rma_iterate.rs`.

## Origin

* `real/raw_vt11.txt` (VT11, variant, default list), `real/raw_vl06o.txt` (VL06O item view),
  `real/raw_zvt11.txt` (ZVT11 Closed), `real/raw_zmdetpc.txt` (ZMDETPC summarised): SAP
  "text with tabs" exports, byte-exact in structure (CRLF, tab columns, title blocks). Marked
  `-text` in `.gitattributes`: do not re-encode or normalise line endings.
* `expected_zvt11.tsv`, `expected_vl06o.tsv`, `expected_vt11.tsv` come from the sheets of the
  macro workbook, never from the code under test.

## Deliberate differences from the macro sheets (applied to the expected files)

* `expected_zvt11.tsv`: one row per delivery (the macro kept identical duplicate rows).
* `expected_vl06o.tsv`: a first column `date` looked up from `zvt11` (absent from the macro
  sheet).

## Known difference of the raw export

The text-with-tabs VT11 list cuts `Seal Number 2` to the list column width; the macro sheet holds
the full text, so the raw seal is a prefix of the expected one.

## Anonymisation

Consistent, order- and shape-preserving substitutions of shipment, delivery and ship-to numbers,
plants, ship-to names, planning point, service agents, trailers, seals, user and company name.
Dates and quantities are unchanged.
