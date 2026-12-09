//! Pure stages of the `rma` report (spec 5.14, macro rows 114-120).
//!
//! Same rules as `k2xx.rs` / `add_del.rs`: tables with canonical headers in, tables out, columns
//! matched by name, no SAP access, no clock, no console.
//!
//! What the report does to its tables:
//! * `zvt11` (row 117): the `add_del` formatting ([`add_del::format_zvt11`]): sort by `delivery`,
//!   **one row per delivery** (first kept; the macro's output kept identical duplicates, which is
//!   deliberately not reproduced), `date` := `shipment_end_date`, `shipment_end_date` dropped, an
//!   empty `pallets` column. No ZMDETPC merge and no `pallets` rule here.
//! * `vl06o` (rows 118-119): one row per delivery (first kept), a new FIRST column `date` looked up
//!   in `zvt11` by delivery ([`NOT_FOUND_DATE`] when missing; absent from the macro's output, added
//!   deliberately), then the plain ZMDETPC merge of spec 4.12 (`delivery_`, `pallet`, `child`,
//!   `total`; ascending by delivery).
//! * `vt11` is written as exported.
//! * `pivot` (row 120 defines it, the macro never writes it): long form `date`,
//!   `name_of_the_shipto_party`, `plant`, sum of `total`.
#![allow(dead_code)]

use super::add_del;
use super::inv;
use super::ops::{self, LookupSpec};
use super::table::{ColPos, Table};
use anyhow::Result;
use std::collections::BTreeMap;

/// `date` of a `vl06o` row whose delivery is not in `zvt11`.
pub const NOT_FOUND_DATE: &str = "x";

/// Headers of the final `zvt11` table.
pub const ZVT11_HEADERS: [&str; 7] = [
    "date",
    "trailer_number",
    "shipment_number",
    "delivery",
    "plant",
    "ship_tofrom_name",
    "pallets",
];

/// Headers of the `pivot` table.
pub const PIVOT_HEADERS: [&str; 4] = ["date", "name_of_the_shipto_party", "plant", "total"];

/// Header-only `zvt11` (an empty ZVT11 list does not stop the report).
pub fn empty_zvt11() -> Table {
    Table::new(
        "zvt11",
        ZVT11_HEADERS.iter().map(|s| s.to_string()).collect(),
        Vec::new(),
    )
}

/// Row 117: the `add_del` formatting of the raw ZVT11 list; an empty list gives [`empty_zvt11`].
pub fn format_zvt11(raw: &Table) -> Result<Table> {
    if raw.nrows() == 0 {
        return Ok(empty_zvt11());
    }
    add_del::format_zvt11(raw)
}

/// Row 118: one row per delivery (first kept), then `date` as the new first column, taken from
/// the formatted `zvt11` by delivery.
pub fn prepare_vl06o(vl06o: &mut Table, zvt11: &Table) -> Result<()> {
    vl06o.reset_selection();
    ops::dedup(vl06o, &["delivery"], false)?;
    ops::lookup(
        vl06o,
        zvt11,
        &LookupSpec {
            src_key: "delivery",
            src_val: "date",
            dst_col: "delivery",
            new_col: "date",
            pos: ColPos::First,
            not_found: NOT_FOUND_DATE,
            found_value: None,
            skip_hidden: false,
        },
    )
}

/// Long pivot over the merged `vl06o`: `date`, `name_of_the_shipto_party`, `plant`, sum of the
/// numeric `total` cells (a blank `total` adds nothing). Ascending (text columns
/// case-insensitive), a blank value is labelled `(blank)` and sorts last in its column; no
/// grand-total row.
pub fn pivot(vl06o: &Table) -> Result<Table> {
    let keys = [
        vl06o.col("date")?,
        vl06o.col("name_of_the_shipto_party")?,
        vl06o.col("plant")?,
    ];
    let s = vl06o.col("total")?;
    type Key = Vec<(bool, String)>;
    let mut groups: BTreeMap<Key, (Vec<String>, f64)> = BTreeMap::new();
    for r in &vl06o.rows {
        let key: Key = keys
            .iter()
            .map(|&c| (r[c].trim().is_empty(), r[c].trim().to_lowercase()))
            .collect();
        let e = groups.entry(key).or_insert_with(|| {
            let labels = keys
                .iter()
                .map(|&c| match r[c].trim() {
                    "" => inv::BLANK_LABEL.to_string(),
                    v => v.to_string(),
                })
                .collect();
            (labels, 0.0)
        });
        e.1 += inv::parse_num(&r[s]).unwrap_or(0.0);
    }
    let rows = groups
        .into_values()
        .map(|(mut row, n)| {
            row.push(inv::fmt_num(n));
            row
        })
        .collect();
    Ok(Table::new(
        "pivot",
        PIVOT_HEADERS.iter().map(|s| s.to_string()).collect(),
        rows,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(headers: &[&str], rows: &[&[&str]]) -> Table {
        Table::new(
            "t",
            headers.iter().map(|s| s.to_string()).collect(),
            rows.iter()
                .map(|r| r.iter().map(|s| s.to_string()).collect())
                .collect(),
        )
    }

    fn cells(t: &Table) -> Vec<Vec<&str>> {
        t.rows
            .iter()
            .map(|r| r.iter().map(String::as_str).collect())
            .collect()
    }

    #[test]
    fn zvt11_one_row_per_delivery_and_empty_list() {
        let raw = t(
            &add_del_raw_headers(),
            &[
                &["", "T2", "2", "20", "P", "B", "2026-12-04"],
                &["", "T1", "1", "9", "P", "A", "2026-12-03"],
                &["", "T2", "2", "20", "P", "B", "2026-12-04"],
            ],
        );
        let z = format_zvt11(&raw).unwrap();
        assert_eq!(z.headers, ZVT11_HEADERS);
        assert_eq!(
            cells(&z),
            [
                ["2026-12-03", "T1", "1", "9", "P", "A", ""],
                ["2026-12-04", "T2", "2", "20", "P", "B", ""],
            ]
        );
        let e = format_zvt11(&t(&add_del_raw_headers(), &[])).unwrap();
        assert_eq!((e.headers, e.rows.len()), (z.headers, 0));
    }

    fn add_del_raw_headers() -> [&'static str; 7] {
        super::super::k2xx::ZVT11_HEADERS
    }

    #[test]
    fn vl06o_gets_date_first_and_x_when_missing() {
        let z = t(&["date", "delivery"], &[&["2026-12-04", "20"]]);
        let mut v = t(
            &["delivery", "plant"],
            &[&["20", "P1"], &["20", "P1"], &["30", "P2"]],
        );
        prepare_vl06o(&mut v, &z).unwrap();
        assert_eq!(v.headers, ["date", "delivery", "plant"]);
        assert_eq!(
            cells(&v),
            [["2026-12-04", "20", "P1"], ["x", "30", "P2"]],
            "deduped"
        );
        // header-only zvt11: every date is `x`
        let mut v = t(&["delivery"], &[&["20"]]);
        prepare_vl06o(&mut v, &empty_zvt11()).unwrap();
        assert_eq!(cells(&v), [["x", "20"]]);
    }

    #[test]
    fn pivot_sums_orders_and_labels_blanks() {
        let v = t(
            &PIVOT_HEADERS,
            &[
                &["x", "b", "P1", "1"],
                &["2026-12-04", "b", "", ""],
                &["2026-12-04", "A", "P1", "2"],
                &["2026-12-04", "a", "p1", "3"],
            ],
        );
        let p = pivot(&v).unwrap();
        assert_eq!(p.headers, PIVOT_HEADERS);
        assert_eq!(
            cells(&p),
            [
                ["2026-12-04", "A", "P1", "5"],
                ["2026-12-04", "b", "(blank)", "0"],
                ["x", "b", "P1", "1"],
            ]
        );
        assert!(pivot(&t(&["date"], &[])).is_err());
    }
}
