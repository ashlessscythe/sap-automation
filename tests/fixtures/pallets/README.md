# pallets fixtures

Anonymised copy of the real raw exports of one `pallets` scorecard run (single day) and of the
macro workbook of the same day. Used by `tests/pallets_runner.rs`.

## Origin

* `real/raw_vt11.txt` (VT11, variant + layout), `real/raw_vl06o.txt` (VL06O item view),
  `real/raw_zvt11.txt` (ZVT11 Closed), `real/raw_zmdetpc.txt` (ZMDETPC summarised): SAP "text with
  tabs" exports, byte-exact in structure (CRLF, tab columns, title blocks). Marked `-text` in
  `.gitattributes`: do not re-encode or normalise line endings.
* `expected_vl06o.tsv`, `expected_zvt11.tsv`, `expected_pivot.tsv`, `expected_vt11_shipments.tsv`
  come from the sheets of the macro workbook (`PALLETS_VL06O`, `PALLETS_ZVT11`, `pivot`,
  `VT11_...`), never from the code under test. `expected_pivot.tsv` is the long form of the macro
  pivot (no grand-total row).

## Differences between the raw exports and the macro run

The raw exports were taken about 50 minutes after the macro run. To make them comparable:

* the three shipments that appeared in between (and their deliveries) were removed from all four
  raw files (the `Entries:` count in the VT11 header was not adjusted);
* in `raw_zmdetpc.txt` one delivery had one more pallet in the macro run: its `Pallet` cell was set
  to the macro value.

## What the macro does that this report deliberately does not

* The macro's `total_gds_mvt_stat` = C filter removes nothing in the observed output (owner
  decision 2026-12-15: not applied).
* `zvt11` is written as exported (the macro sheet has the same rows).

## Anonymisation

Consistent, order- and shape-preserving substitutions of shipment, delivery and ship-to numbers,
plants, names, service agents, trailers, seals, tracking ids, user and company name.
