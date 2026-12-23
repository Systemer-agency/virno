//! The minimum VAT base when a price decrease goes below the purchase price (п. 188.1 ПКУ).
//!
//! **Basis.** Under п. 188.1 ПКУ абз. 2 the base of a supply «не може бути нижче ціни придбання
//! таких товарів/послуг». A price decrease after the supply recalculates the consideration of that
//! supply (п. 192.1 ПКУ), so its base after the decrease is compared with the purchase price, as at
//! the sale: the excess of the purchase price over the new base is a liability of a tax invoice of
//! type 15 (Порядок № 1307 п. 8: «складена на суму перевищення бази оподаткування … над фактичною
//! ціною постачання»). A warning alone would not do: the decreasing «Коригування реалізації» itself
//! would lower the liabilities below the minimum base.
//!
//! The growth of the excess is booked the way the sale's own minimum base is (the core service
//! `engine::vat::min_base::book`: Дт 949 Кт 641 and the `vat_events` event `MIN_BASE`, from which
//! «Сформувати ПН» draws up the tax invoice of type 15 on the date of the adjustment): the
//! liability of the line at the new price less the one at the old price, both against the purchase
//! price written off by the sale (with the write-down to NRV it carried) or the ordinary price of a
//! self-made product. Only the goods rows are covered; the exemptions of п. 188.1 абз. 2 claimed in
//! the sale's row stay.

use std::collections::BTreeMap;

use engine::prelude::*;
use engine::stock::COSTING;
use engine::stock::register::{STOCK, StockRecord};
use engine::vat::min_base::{
    ByRate, MinBaseLine, add, carried_writedown, comparison_base, line_liability,
    line_of as sale_line,
};

use super::lines::{doc_changes, item_at, qty_at};
use super::model::AdjustmentGoodsRow;
use kernel::{CurAmount, FxRate};

use crate::documents::common::{GOODS, VatMode, effective_rate};

pub(super) use engine::vat::min_base::book;

/// The purchase price (or the ordinary price) of the goods of a sale by item: `(qty, price,
/// exemption of the line)`.
fn sale_prices(ctx: &dyn PostingReads, sale: &Id) -> Result<BTreeMap<Id, (Qty, Amount, String)>> {
    let mut out: BTreeMap<Id, (Qty, Amount, String)> = BTreeMap::new();
    let Some(sale_doc) = ctx.document_opt(sale)? else {
        return Ok(out);
    };
    let mut cost_by_line: BTreeMap<i64, Amount> = BTreeMap::new();
    for m in ctx.recorder_movements(sale)? {
        if m.register == STOCK && m.sign < 0 && m.source == COSTING {
            *cost_by_line.entry(m.line_no).or_insert(Amount::ZERO) +=
                m.row.amount(StockRecord::F.amount.name())? + carried_writedown(m.attrs.as_ref())?;
        }
    }
    for r in ctx.recorder_costing_requests(sale)? {
        let Some(line) = sale_line(&r.request)? else {
            continue;
        };
        let Some(cost) = cost_by_line.get(&r.request.line_no) else {
            continue;
        };
        let item = r.request.item;
        let Some(card) = ctx.catalog_item_opt(&item)? else {
            continue;
        };
        let Some(price) = comparison_base(&card, r.request.qty, *cost, sale_doc.date)? else {
            continue;
        };
        let e = out
            .entry(item)
            .or_insert((Qty::ZERO, Amount::ZERO, line.exempt.clone()));
        e.0 += r.request.qty;
        e.1 += price;
    }
    Ok(out)
}

/// The minimum-base liabilities that a price decrease adds, by rate: for each goods row, the line's
/// liability at the new price less that at the old price (positive amounts only).
pub(super) fn added_min_base(
    ctx: &dyn PostingReads,
    doc: &Document,
    sale: &Id,
    mode: VatMode,
    rate_of_date: &FxRate,
) -> Result<ByRate> {
    let mut by_rate = ByRate::new();
    if doc.rows(GOODS).is_empty() {
        return Ok(by_rate);
    }
    let prices = sale_prices(ctx, sale)?;
    let rates = engine::vat::VatRates::on(ctx, doc.date)?;
    let changes = doc_changes(&rates, doc, mode)?;
    for (i, row) in doc.rows(GOODS).iter().enumerate() {
        let Some(item) = item_at(row)? else {
            continue;
        };
        let Some((qty, price, exempt)) = prices.get(&item) else {
            continue;
        };
        if !qty.is_positive() {
            continue;
        }
        let Some((before, after, _)) = changes.get(&(GOODS, i)).copied() else {
            continue;
        };
        let rate = effective_rate(row, mode)?;
        // The effective rate is a code of the law; another text bears no liabilities on the
        // difference.
        let Some(vat_rate) = engine::vat::VatRate::parse(&rate) else {
            continue;
        };
        // The net amounts of the row are in the contract currency.
        let liability = |net: Amount, units: Qty| -> Result<(Amount, Amount)> {
            let line = MinBaseLine {
                net: FxRate::convert(*rate_of_date, CurAmount::new(net, rate_of_date.currency()))?,
                rate: vat_rate,
                exempt: exempt.clone(),
            };
            // saturate: the units have no minimum-base liability (`line_liability` returns none
            // above the base), so the value is zero
            Ok(line_liability(&rates, &line, units.share_of(*qty, *price)).unwrap_or_default())
        };
        let f = AdjustmentGoodsRow::F;
        let (b0, v0) = liability(before.net(), qty_at(row, f.qty_before)?)?;
        let (b1, v1) = liability(after.net(), qty_at(row, f.qty)?)?;
        if b1 > b0 {
            add(&mut by_rate, vat_rate, b1 - b0, v1 - v0);
        }
    }
    Ok(by_rate)
}
