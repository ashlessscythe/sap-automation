# dispatches fixtures

Anonymised copy of the real raw VT11 export (variant + layout `button`, column widths optimised so
`Seal Number 2` is complete) of one `dispatches` scorecard run and of the macro workbook of the same
day. Used by `tests/dispatches_runner.rs`.

* `real/raw_vt11.txt`: SAP "text with tabs" export, byte-exact in structure (CRLF, tab columns).
  Marked `-text` in `.gitattributes`: do not re-encode or normalise line endings.
* `expected_dispatches.tsv` comes from the macro sheet `VT11_DISPATCHES` (33 rows), never from the
  code under test. `expected_counts.tsv` holds the three numbers the macro appended under the
  `seal_number_2` column (dispatches 33, expedites 3, charters 0).

## Differences between the raw export and the macro run

* The raw export was taken after the macro run: the three shipments that appeared in between were
  removed (the `Entries:` count in the header was adjusted).
* The macro sheet shows a `Description` that is only a date (`12/14/2026`) as an Excel date; the
  expected file has the text as in the export.

## Rules

The test rules are the macro's `dispatch_filter_1` (expedites) and `dispatch_filter_2` (charters)
with the site-specific codes replaced by the neutral ones used in the anonymisation: the carrier
code `ALFA` (service agent and seal prefix), the seal marker `XA#`, planning point `TP99`. The
shipping types, tracking prefixes (`ESC*`, `XPO*`, `TRIP*`, `*CHARTER*`) and the other seal words
are kept as generic words. In the sample the expedite groups select three rows and no charter group
matches (the charter rules are exercised by unit tests in `src/abc/dispatches.rs`).

## Anonymisation

Consistent, order- and shape-preserving substitutions of shipment numbers, seals, service agents,
trailers, tracking ids, seal numbers and planning points; dates and times are unchanged.
