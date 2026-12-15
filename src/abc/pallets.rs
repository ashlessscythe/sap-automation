//! Pure stages of the `pallets` scorecard report (macro rows 15-22 of the scorecard workbook,
//! checked against the real run of 2026-12-14, `tests/fixtures/pallets/`).
//!
//! The report is the `k2xx` flow (VT11 -> VL06O -> ZVT11 Closed -> ZMDETPC) with three
//! differences, all taken from the macro's output:
//! * `vl06o` has one row per delivery (first kept) and its `date` column is looked up in the
//!   RAW `zvt11` list by delivery (`shipment_end_date`, `-` when the delivery is not in the list),
//!   as the LAST column before the ZMDETPC merge (`k2xx` writes the run date there);
//! * `zvt11` is written as exported (no `date` = `shipment_end_date` rule);
//! * the macro's `total_gds_mvt_stat` = C filter (row 17) removes nothing in the observed output
//!   (156 `C` and 2 `A` rows stay), owner decision 2026-12-15: it is not applied.
//!
//! The merge and the plant pivot are the `k2xx` ones ([`super::k2xx::merge_zmdetpc`],
//! [`super::k2xx::pivot_plant_total`]).
#![allow(dead_code)]

use super::ops::{self, LookupSpec};
use super::table::{ColPos, Table};
use anyhow::Result;

/// `date` of a `vl06o` row whose delivery is not in `zvt11`.
pub const NOT_FOUND_DATE: &str = "-";

/// One row per delivery (first kept), then `date` = `shipment_end_date` of the raw `zvt11` row of
/// that delivery as the last column.
pub fn prepare_vl06o(vl06o: &mut Table, zvt11: &Table) -> Result<()> {
    vl06o.reset_selection();
    ops::dedup(vl06o, &["delivery"], false)?;
    ops::lookup(
        vl06o,
        zvt11,
        &LookupSpec {
            src_key: "delivery",
            src_val: "shipment_end_date",
            dst_col: "delivery",
            new_col: "date",
            pos: ColPos::Last,
            not_found: NOT_FOUND_DATE,
            found_value: None,
            skip_hidden: false,
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::abc::k2xx;

    fn t(name: &str, headers: &[&str], rows: &[&[&str]]) -> Table {
        Table::new(
            name,
            headers.iter().map(|s| s.to_string()).collect(),
            rows.iter()
                .map(|r| r.iter().map(|s| s.to_string()).collect())
                .collect(),
        )
    }

    #[test]
    fn date_comes_from_zvt11_and_is_last_before_the_merge() {
        let mut v = t(
            "vl06o",
            &["delivery", "plant", "number_of_packages"],
            &[
                &["85650002", "PL55", "4"],
                &["85650002", "PL55", "4"],
                &["85650001", "PL33", "0"],
                &["85650009", "PL33", "2"],
            ],
        );
        let z = t(
            "zvt11",
            &["date", "delivery", "shipment_end_date"],
            &[
                &["2026-12-10", "85650001", "2026-12-14"],
                &["2026-12-14", "85650002", "2026-12-14"],
            ],
        );
        prepare_vl06o(&mut v, &z).unwrap();
        assert_eq!(
            v.headers,
            ["delivery", "plant", "number_of_packages", "date"]
        );
        assert_eq!(v.nrows(), 3);
        assert_eq!(v.rows[0][3], "2026-12-14");
        assert_eq!(v.rows[2][3], NOT_FOUND_DATE);
        let p = t(
            "zmdetpc",
            &["delivery", "pallet", "child"],
            &[&["0085650001", "0", "1"], &["0085650002", "2", "0"]],
        );
        let m = k2xx::merge_zmdetpc(&v, &p).unwrap();
        assert_eq!(
            m.headers,
            [
                "delivery",
                "plant",
                "number_of_packages",
                "date",
                "delivery_",
                "pallet",
                "child",
                "total"
            ]
        );
        let pv = k2xx::pivot_plant_total(&m).unwrap();
        assert_eq!(pv.rows, vec![vec!["PL33", "1"], vec!["PL55", "2"]]);
    }

    #[test]
    fn empty_zvt11_gives_dashes() {
        let mut v = t("vl06o", &["delivery", "plant"], &[&["1", "PL1"]]);
        prepare_vl06o(&mut v, &k2xx::empty_zvt11()).unwrap();
        assert_eq!(v.rows[0], ["1", "PL1", "-"]);
    }
}
