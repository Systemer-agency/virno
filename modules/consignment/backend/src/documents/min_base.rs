//! The minimum base of a transfer on commission after the transfer (п. 188.1, 189.4, 192.1 ПКУ):
//! how a return of unsold goods and a report of a sale at another price change the liabilities on
//! the difference that the transfer booked (`consignment.min_base`, the core service
//! `engine::vat::min_base`).
//!
//! * **A return**: the supply of the returned units is cancelled, so no base is left for them,
//!   neither the price of the transfer nor the excess of the purchase price over it. The return
//!   reverses the share of the liabilities on its transfer's difference, `returned / transferred`
//!   of the quantity: Dt 643 Ct 949 and the `vat_events` event `MIN_BASE` with the sign −1 naming
//!   the transfer, the calculation of adjustment of its type 15 tax invoice (reason 103; the
//!   supplier registers it, п. 192.1 ПКУ; ЗІР 101.15 № 37249). 10 transferred at 450,00 and bought
//!   at 600,00: 300,00; 4 returned, 4 / 10 × 300,00 = 120,00, and 180,00 is left.
//! * **A report of a sale below the price of the transfer** (it decreases the tax invoice of the
//!   transfer): the base of the supply becomes the price of the sale, still not lower than the
//!   purchase price (for a product, the ordinary price), so the excess grows and the report books
//!   the growth: Dt 949 Ct 641 and the event `MIN_BASE` of its own tax invoice of type 15. Bought
//!   at 600,00, transferred at 450,00 (excess 150,00 booked), sold at 400,00: the excess is 200,00,
//!   and the report books 50,00 of base.

use std::collections::BTreeMap;

use engine::kinds::Item;
use engine::prelude::*;
use engine::stock::COSTING;
use engine::stock::register::StockRecord;
use engine::typed::Ref;
use engine::vat::VatRate;
use engine::vat::min_base::{
    ByRate, MinBaseLine, add, carried_writedown, comparison_base, line_liability, line_of,
};

use super::codes::ConsignmentTransfer;

/// A part of a return or of a sale taken from one transfer (FIFO of the transfers,
/// `crate::queries::transfers::take`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    pub transfer: Ref<ConsignmentTransfer>,
    pub qty: Qty,
    /// The sale base of the part: the amount without VAT (zero for a return).
    pub sold_net: Amount,
}

/// The minimum base of the lines of a transfer for one item, summed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransferBase {
    /// The quantity of the marked lines.
    pub qty: Qty,
    /// What their base may not go below: the purchase price (the ordinary price of a product).
    pub compare: Amount,
    /// The base difference the transfer booked (the liabilities on the difference).
    pub diff: Amount,
    /// Its VAT.
    pub vat: Amount,
}

/// The minimum base of `item` on the transfer `transfer`: every costing request that the transfer
/// marked with its base (`engine::vat::min_base::mark`) is compared against the purchase price of
/// the units it moved to the agent (the cost written off from `stock` together with the write-down
/// they carried), or against the ordinary price of a product (`comparison_base`), as the calculator
/// `consignment.min_base` booked it. `None` if there is no marked line of the item (a transfer of
/// an organization that was not a VAT payer, a product without an ordinary price).
pub fn transfer_base(
    ctx: &dyn PostingReads,
    transfer: Ref<ConsignmentTransfer>,
    item: Ref<Item>,
) -> Result<Option<TransferBase>> {
    let Some(doc) = ctx.document_opt(&transfer.id())? else {
        return Ok(None);
    };
    let Some(card) = ctx.catalog_item_opt(&item.id())? else {
        return Ok(None);
    };
    let rates = engine::vat::VatRates::on(ctx, doc.date)?;
    let mut cost_by_line: BTreeMap<i64, Amount> = BTreeMap::new();
    for m in ctx.recorder_movements(&transfer.id())? {
        if m.register == StockRecord::CODE && m.sign < 0 && m.source == COSTING {
            *cost_by_line.entry(m.line_no).or_insert(Amount::ZERO) +=
                m.row.amount(StockRecord::F.amount.name())? + carried_writedown(m.attrs.as_ref())?;
        }
    }
    let mut out: Option<TransferBase> = None;
    for r in ctx.recorder_costing_requests(&transfer.id())? {
        if r.request.item != item.id() {
            continue;
        }
        let Some(line) = line_of(&r.request)? else {
            continue;
        };
        let Some(cost) = cost_by_line.get(&r.request.line_no) else {
            continue;
        };
        let Some(compare) = comparison_base(&card, r.request.qty, *cost, doc.date)? else {
            continue;
        };
        let (diff, vat) =
            // saturate: a line without a liability by the minimum base (line_liability gives none) adds none
            line_liability(&rates, &line, compare).unwrap_or((Amount::ZERO, Amount::ZERO));
        let e = out.get_or_insert(TransferBase {
            qty: Qty::ZERO,
            compare: Amount::ZERO,
            diff: Amount::ZERO,
            vat: Amount::ZERO,
        });
        e.qty += r.request.qty;
        e.compare += compare;
        e.diff += diff;
        e.vat += vat;
    }
    Ok(out)
}

/// The liabilities on the difference a return reverses, by transfer and rate: the share
/// `taken / transferred` of the difference each transfer booked for the item.
pub fn returned(
    ctx: &dyn PostingReads,
    item: Ref<Item>,
    rate: Option<VatRate>,
    taken: &[Part],
    out: &mut BTreeMap<Ref<ConsignmentTransfer>, ByRate>,
) -> Result<()> {
    // saturate: a priced line always has a rate (`row_rate`: the row's, the card's, else the
    // basic one); a line without one bears no liabilities on the difference
    let Some(rate) = rate else {
        return Ok(());
    };
    for t in taken {
        let Some(base) = transfer_base(ctx, t.transfer, item)? else {
            continue;
        };
        if !base.diff.is_positive() || !base.qty.is_positive() {
            continue;
        }
        let qty = t.qty.min_of(base.qty);
        let diff = qty.share_of(base.qty, base.diff);
        let vat = qty.share_of(base.qty, base.vat);
        if diff.is_positive() {
            add(out.entry(t.transfer).or_default(), rate, diff, vat);
        }
    }
    Ok(())
}

/// Adds the growth of the excess that a report of a sale books (п. 188.1, 189.4 ПКУ). For every
/// part of a transfer that the sale took, the base of the sale (`sold_net`, the part of the line's
/// amount without VAT) plus the difference that the transfer booked for the part is compared
/// against its purchase price (`line_liability`). The growth is positive when the sale is lower
/// than both the price of the transfer and the purchase price. A sale above the price of the
/// transfer leaves the liabilities of the transfer as they are.
pub fn sold_below(
    ctx: &dyn PostingReads,
    rates: &engine::vat::VatRates,
    item: Ref<Item>,
    rate: Option<VatRate>,
    taken: &[Part],
    by_rate: &mut ByRate,
) -> Result<()> {
    // A line without a rate of the law bears no liabilities on the difference.
    let Some(rate) = rate else {
        return Ok(());
    };
    for t in taken {
        let Some(base) = transfer_base(ctx, t.transfer, item)? else {
            continue;
        };
        if !base.qty.is_positive() {
            continue;
        }
        let qty = t.qty.min_of(base.qty);
        let line = MinBaseLine {
            net: t.sold_net + qty.share_of(base.qty, base.diff),
            rate,
            exempt: String::new(),
        };
        if let Some((diff, vat)) =
            line_liability(rates, &line, qty.share_of(base.qty, base.compare))
        {
            add(by_rate, rate, diff, vat);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_growth_of_the_excess_of_a_sale_below_the_transfer() {
        let a = |s: &str| s.parse::<Amount>().unwrap();
        // Bought 5 × 600,00 = 3 000,00, transferred at 450,00 (excess 750,00 booked), sold at
        // 400,00 = 2 000,00: 3 000,00 − 2 000,00 − 750,00 = 250,00, VAT 50,00.
        let line = MinBaseLine {
            net: a("2000") + a("750"),
            rate: VatRate::Twenty,
            exempt: String::new(),
        };
        assert_eq!(
            line_liability(
                &engine::testing::vat_rates_on(kernel::date!(2026, 1, 1)),
                &line,
                a("3000")
            ),
            Some((a("250"), a("50")))
        );
        // Sold at 500,00 = 2 500,00 after a transfer at the purchase price: 500,00, VAT 100,00.
        let line = MinBaseLine {
            net: a("2500"),
            rate: VatRate::Twenty,
            exempt: String::new(),
        };
        assert_eq!(
            line_liability(
                &engine::testing::vat_rates_on(kernel::date!(2026, 1, 1)),
                &line,
                a("3000")
            ),
            Some((a("500"), a("100")))
        );
        // Sold at 460,00 after a transfer at 450,00 (excess 750,00): the base 2 300 + 750 is above
        // the purchase price, so there is nothing to book.
        let line = MinBaseLine {
            net: a("2300") + a("750"),
            rate: VatRate::Twenty,
            exempt: String::new(),
        };
        assert_eq!(
            line_liability(
                &engine::testing::vat_rates_on(kernel::date!(2026, 1, 1)),
                &line,
                a("3000")
            ),
            None
        );
    }
}
