//! Table 2.2 of Д1 and line 15. The module handles the part of a registered adjustment that line 15
//! already took ([`rest_after_line15`]), and changes of the nomenclature of advances to suppliers
//! that have no registered adjustment from the supplier
//! (`vat_return::queries::declaration::nomenclature`). For such a change, графа 3.1 is the month of
//! the tax invoice on the advance and графа 3.4 the month of the receipt; the VAT goes with «−»
//! into the column of that invoice's rate, and графа 4 stays empty (the compensation did not
//! change).

use std::collections::BTreeMap;

use engine::prelude::*;

use super::j0200126::{AdjustmentRow, Split, ipn_of, year_month};
use crate::vat_return::queries::declaration::line15::ReturnCredit;

/// Adds to the rows `other` of table 2.2 the rows for the nomenclature changes of the months in
/// `returns` (the line 15 of each month, with the month's last day).
pub(super) fn add(
    ctx: &ReadCtx<'_>,
    returns: &[(Date, ReturnCredit)],
    other: &mut BTreeMap<AdjustmentRow, Split>,
) -> Result<()> {
    for (last_day, r) in returns {
        if r.nomenclature.is_empty() {
            continue;
        }
        let ipn = ipn_of(ctx, r.key.counterparty)?;
        for d in &r.nomenclature {
            let on = year_month(d.date.min(*last_day));
            let invoice = Some((d.invoice.year(), d.invoice.month()));
            let e = other.entry((ipn.clone(), invoice, false, on)).or_default();
            // Picks the column by the rate of the tax invoice on the advance. A decrease is always
            // at a rate with VAT; 20 % goes to графа 5, and so do the other rates, for which the
            // form has no column.
            use engine::vat::VatRate as R;
            match d.rate {
                R::Seven => e.2 -= d.vat,
                R::Fourteen => e.3 -= d.vat,
                R::Twenty
                | R::ZeroExport
                | R::ZeroDomestic
                | R::Exempt
                | R::NonPayer
                | R::NotObject => e.1 -= d.vat,
            }
        }
    }
    Ok(())
}

/// Returns the part of a registered incoming adjustment `(base, vat 20, vat 7, vat 14)` that goes
/// to line 14 when line 15 of an earlier month already took `(base, vat)` of it: `None` if line 15
/// took all of it, otherwise the remaining share. It compares absolute values, because a
/// nomenclature change stores its rows signed (+607,48 / −607,48) and its exclusion is negated.
pub(super) fn rest_after_line15(
    (b, v20, v7, v14): Split,
    (eb, ev): (Amount, Amount),
) -> Option<Split> {
    let vat = v20 + v7 + v14;
    if ev.abs() >= vat.abs() && eb.abs() >= b.abs() {
        return None;
    }
    let keep = |a: Amount| {
        if vat.is_zero() {
            a
        } else {
            Amount::new(a.decimal() * (vat.abs() - ev.abs()).decimal() / vat.abs().decimal())
        }
    };
    let base = if eb.is_negative() == b.is_negative() {
        b - eb
    } else {
        keep(b)
    };
    Some((base, keep(v20), keep(v7), keep(v14)))
}
