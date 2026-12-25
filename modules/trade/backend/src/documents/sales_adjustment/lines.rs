//! The rows of a sale after its posted adjustments and returns: the quantity and price of each row
//! at a given moment (the «before» of a new adjustment, the price of a return from the buyer), the
//! amounts of a row change and the reason for the change in the tax adjustment.

use std::collections::BTreeMap;

use engine::prelude::*;
use engine::typed::{FieldId, TypedRow};

use super::model::AdjustmentGoodsRow;
use super::{SALE, TABLES};
use crate::documents::codes::{CUSTOMER_RETURN, SALES_ADJUSTMENT, SALES_INVOICE};
use crate::documents::common::{
    GOODS, LineAmounts, SERVICES, VatMode, compute_lines, effective_rate,
};
use crate::documents::model::{GoodsRow, LineFields};

/// A number in a row of a sale, return or adjustment: zero if missing or empty, as `Fields` reads
/// numbers (`engine::meta::fields::value`); the typed read follows the same rule.
pub(crate) fn qty_at(row: &Row, field: FieldId<Qty, impl Sized>) -> Result<Qty> {
    // saturate: a missing or empty number of a saved row is zero (the lenient reading)
    Ok(row.read(field)?.unwrap_or(Qty::ZERO))
}

/// [`qty_at`] of a price.
pub(crate) fn price_at(row: &Row, field: FieldId<Price, impl Sized>) -> Result<Price> {
    // saturate: a missing or empty price of a saved row is zero (the lenient reading)
    Ok(row.read(field)?.unwrap_or(Price::ZERO))
}

/// The item of a sale, return or adjustment row (`None` if blank).
pub(crate) fn item_at(row: &Row) -> Result<Option<Id>> {
    Ok(row.read(GoodsRow::F.item)?.map(|r| r.id()))
}

/// Quantity and price of a row of a sale at some moment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LineState {
    pub qty: Qty,
    pub price: Price,
}

/// Row of a sale: `(table, index in the table)`.
pub type LineKey = (&'static str, usize);

/// The posted adjustments and returns of a sale that count for a state: those before the document
/// `id` dated `date` with the sequence `seq` (0 means not saved yet: every document of the date).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cutoff {
    pub id: Option<Id>,
    pub date: Date,
    pub seq: i64,
}

impl Cutoff {
    /// Cutoff just before a document.
    pub fn before(doc: &Document) -> Self {
        Cutoff {
            id: Some(doc.id),
            date: doc.date,
            seq: doc.seq,
        }
    }

    pub(super) fn includes(&self, d: &Document) -> bool {
        if Some(d.id) == self.id {
            return false;
        }
        d.date < self.date || (d.date == self.date && (self.seq == 0 || d.seq < self.seq))
    }
}

/// The posted documents of type `doc_type` of the sale's organization that name the sale in their
/// field `sale` (adjustments, returns from the buyer), in book order. This is a bounded read of the
/// link index by sale. A posted document is never marked for deletion, because marking unposts it.
fn posted_of_sale(
    ctx: &dyn engine::BoundedReads,
    sale: &Document,
    doc_type: &str,
) -> Result<Vec<Document>> {
    let mut docs = ctx.documents_referring(&sale.id, doc_type, SALE)?;
    docs.retain(|d| d.status == DocStatus::Posted && d.org == sale.org);
    Ok(docs)
}

/// Posted adjustments of a sale, in the order of the timeline.
pub fn adjustments_of(ctx: &dyn engine::BoundedReads, sale: &Document) -> Result<Vec<Document>> {
    posted_of_sale(ctx, sale, SALES_ADJUSTMENT)
}

/// The 0-based sale row of an adjustment row (`saleLine`; a damaged number is the error of the
/// field).
pub(super) fn sale_line(row: &Row) -> Result<Option<usize>> {
    Ok(line_index(row.read(AdjustmentGoodsRow::F.sale_line)?))
}

/// The 0-based row index for a sale line number (`saleLine`, from 1); none if blank, zero or
/// negative.
pub(super) fn line_index(line: Option<i64>) -> Option<usize> {
    line.filter(|n| *n >= 1)
        // saturate: the line number is at least 1 (filtered above), so the index fits usize
        .and_then(|n| usize::try_from(n - 1).ok())
}

/// Quantity and price of every row of a sale after the posted adjustments and returns within
/// `cutoff`. Goods keep the shipped quantity less the returned one (returns are spread over the
/// sale rows of the item in row order); services take the quantity of the latest adjustment. The
/// price comes from the latest adjustment of the row, or else from the sale.
pub fn line_states(
    ctx: &dyn engine::BoundedReads,
    sale: &Document,
    cutoff: Cutoff,
) -> Result<BTreeMap<LineKey, LineState>> {
    let mut out: BTreeMap<LineKey, LineState> = BTreeMap::new();
    for table in TABLES {
        for (i, row) in sale.rows(table).iter().enumerate() {
            out.insert(
                (table, i),
                LineState {
                    qty: qty_at(row, LineFields::F.qty)?,
                    price: price_at(row, LineFields::F.price)?,
                },
            );
        }
    }
    for adj in adjustments_of(ctx, sale)? {
        if !cutoff.includes(&adj) {
            continue;
        }
        for table in TABLES {
            for row in adj.rows(table) {
                let Some(i) = sale_line(row)? else { continue };
                if let Some(state) = out.get_mut(&(table, i)) {
                    state.price = price_at(row, AdjustmentGoodsRow::F.price)?;
                    if table == SERVICES {
                        state.qty = qty_at(row, AdjustmentGoodsRow::F.qty)?;
                    }
                }
            }
        }
    }
    let mut returned: BTreeMap<Id, Qty> = BTreeMap::new();
    for ret in posted_of_sale(ctx, sale, CUSTOMER_RETURN)? {
        if !cutoff.includes(&ret) {
            continue;
        }
        for row in ret.rows(GOODS) {
            if let Some(item) = item_at(row)? {
                *returned.entry(item).or_insert(Qty::ZERO) += qty_at(row, LineFields::F.qty)?;
            }
        }
    }
    for (i, row) in sale.rows(GOODS).iter().enumerate() {
        let Some(item) = item_at(row)? else {
            continue;
        };
        let Some(left) = returned.get_mut(&item) else {
            continue;
        };
        if let Some(state) = out.get_mut(&(GOODS, i)) {
            let take = state.qty.min_of(*left);
            state.qty -= take;
            *left -= take;
        }
    }
    Ok(out)
}

/// Amounts of a row before and after the adjustment and the decrease (before − after).
pub type RowChange = (LineAmounts, LineAmounts, LineAmounts);

/// The amounts of an adjustment's rows before and after it, and their decrease (before − after), by
/// `(table, row index)` ([`changes`]).
pub fn doc_changes(
    rates: &engine::vat::VatRates,
    doc: &Document,
    mode: VatMode,
) -> Result<BTreeMap<LineKey, RowChange>> {
    let mut keys = Vec::new();
    let mut rows = Vec::new();
    for table in TABLES {
        for (i, row) in doc.rows(table).iter().enumerate() {
            keys.push((table, i));
            rows.push(row);
        }
    }
    Ok(keys
        .into_iter()
        .zip(row_changes(rates, &rows, mode)?)
        .collect())
}

/// [`doc_changes`] for rows passed directly, in their order.
pub fn row_changes(
    rates: &engine::vat::VatRates,
    rows: &[&Row],
    mode: VatMode,
) -> Result<Vec<RowChange>> {
    let f = AdjustmentGoodsRow::F;
    let mut before = Vec::with_capacity(rows.len());
    let mut after = Vec::with_capacity(rows.len());
    let mut codes = Vec::with_capacity(rows.len());
    for row in rows {
        codes.push(effective_rate(row, mode)?);
        before.push((qty_at(row, f.qty_before)?, price_at(row, f.price_before)?));
        after.push((qty_at(row, f.qty)?, price_at(row, f.price)?));
    }
    Ok(changes(rates, &codes, &before, &after, mode))
}

/// The amounts before and after, and the decrease, of rows given by their rate codes and their
/// `(qty, price)` before and after.
///
/// «Before» is the sale as one document: the rows of both tables, with the VAT of every rate
/// computed on its total volume at that rate and distributed over the rows
/// ([`crate::documents::common::compute_lines`]). The VAT of the change of a rate is the VAT of the
/// sale before less the VAT of the sale after (each of the total volume at the rate), so a sale
/// adjusted in all its rows keeps the rule: three rows of 10,03 without VAT (6,02) brought to 10,00
/// decrease the VAT by 6,02 − 6,00 = 0,02, not 3 × 0,01. That change is distributed over the rows
/// whose amount changes, by the largest remainder of their change × rate
/// ([`engine::vat::math::distribute`]). A row that does not change keeps its VAT, so no row of the
/// adjustment (or of its tax adjustment) has a VAT without a volume. «After» is «before» less the
/// change. Whether the VAT of a tax adjustment should rather be its change of the volume × rate
/// (ЗІР 101.16 № 38229 for графа 14) is open (**(unverified)**).
pub fn changes(
    rates: &engine::vat::VatRates,
    codes: &[String],
    before: &[(Qty, Price)],
    after: &[(Qty, Price)],
    mode: VatMode,
) -> Vec<RowChange> {
    let lines = |state: &[(Qty, Price)]| {
        let rows: Vec<(Qty, Price, &str)> = state
            .iter()
            .zip(codes)
            .map(|((q, p), c)| (*q, *p, c.as_str()))
            .collect();
        compute_lines(rates, &rows, mode)
    };
    let (b, a) = (lines(before), lines(after));
    // Computes the change of every row's amount and of every rate's VAT.
    let delta: Vec<Amount> = b.iter().zip(&a).map(|(b, a)| b.amount - a.amount).collect();
    let mut by_rate: BTreeMap<&str, (Amount, Vec<usize>)> = BTreeMap::new();
    for (i, code) in codes.iter().enumerate() {
        let e = by_rate
            .entry(code.as_str())
            .or_insert((Amount::ZERO, Vec::new()));
        e.0 += b[i].vat - a[i].vat;
        if !delta[i].is_zero() {
            e.1.push(i);
        }
    }
    let base = match mode {
        VatMode::Included => engine::vat::math::LinesBase::Gross,
        VatMode::Excluded | VatMode::None => engine::vat::math::LinesBase::Net,
    };
    let mut vat = vec![Amount::ZERO; codes.len()];
    for (code, (change, idx)) in by_rate {
        let amounts: Vec<Amount> = idx.iter().map(|&i| delta[i]).collect();
        let shares = engine::vat::math::distribute(rates, base, code, &amounts, change);
        for (i, v) in idx.into_iter().zip(shares) {
            vat[i] = v;
        }
    }
    b.into_iter()
        .zip(delta)
        .zip(vat)
        .map(|((before, amount), vat)| {
            let decrease = LineAmounts {
                amount,
                vat,
                total: match mode {
                    VatMode::Excluded => amount + vat,
                    VatMode::Included | VatMode::None => amount,
                },
            };
            let after = LineAmounts {
                amount: before.amount - decrease.amount,
                vat: before.vat - decrease.vat,
                total: before.total - decrease.total,
            };
            (before, after, decrease)
        })
        .collect()
}

/// [`row_changes`] of one row (a document of that row alone).
#[cfg(test)]
fn row_change(rates: &engine::vat::VatRates, row: &Row, mode: VatMode) -> Result<RowChange> {
    row_changes(rates, &[row], mode)?
        .pop()
        .ok_or_else(|| Error::internal("no row"))
}

/// The sale of an adjustment, when the header refers to a sales invoice.
pub(super) fn sale_of(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<Option<Document>> {
    let Some(id) = doc.header.get_id(SALE)? else {
        return Ok(None);
    };
    Ok(ctx
        .document_opt(&id)?
        .filter(|d| d.doc_type == SALES_INVOICE))
}

/// The reason code of the change, for the tax adjustment: `qty` if a quantity changes, else `price`
/// (Порядок № 1307, коди причин 101 і 102).
pub fn adjustment_reason(doc: &Document) -> Result<engine::vat::attrs::AdjustmentReason> {
    for table in TABLES {
        for row in doc.rows(table) {
            let f = AdjustmentGoodsRow::F;
            if qty_at(row, f.qty)? != qty_at(row, f.qty_before)? {
                return Ok(engine::vat::attrs::AdjustmentReason::Qty);
            }
        }
    }
    Ok(engine::vat::attrs::AdjustmentReason::Price)
}

/// Prices of the goods rows of a sale after the posted adjustments within `cutoff`, by row:
/// the default price of a return from the buyer (the buyer returns goods at the price it owes).
pub fn adjusted_goods_prices(
    ctx: &dyn engine::BoundedReads,
    sale: &Document,
    cutoff: Cutoff,
) -> Result<BTreeMap<usize, Price>> {
    Ok(line_states(ctx, sale, cutoff)?
        .into_iter()
        .filter(|((t, _), _)| *t == GOODS)
        .map(|((_, i), s)| (i, s.price))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    fn row(qb: &str, pb: &str, q: &str, p: &str, rate: &str) -> Row {
        let f = AdjustmentGoodsRow::F;
        let mut r = Row::new();
        r.write(f.qty_before, qb.parse::<Qty>().unwrap());
        r.write(f.price_before, pb.parse::<Price>().unwrap());
        r.write(f.qty, q.parse::<Qty>().unwrap());
        r.write(f.price, p.parse::<Price>().unwrap());
        // A code that is not a rate (`exempt` under the mode «без ПДВ») is no rate.
        r.write_opt(
            super::super::model::ChangeFields::F.vat_rate,
            engine::vat::VatRate::parse(rate),
        );
        r
    }

    fn a(s: &str) -> Amount {
        s.parse().unwrap()
    }

    #[test]
    fn decrease_of_a_price_with_vat_included() {
        // 10 × 300,00 = 3 000,00 (ПДВ 500,00) → 10 × 276,00 = 2 760,00 (ПДВ 460,00):
        // decrease 240,00, VAT 40,00
        let (b, af, d) = row_change(
            &engine::testing::vat_rates_on(kernel::date!(2026, 1, 1)),
            &row("10", "300", "10", "276", "20"),
            VatMode::Included,
        )
        .unwrap();
        assert_eq!((b.total, b.vat), (a("3000"), a("500")));
        assert_eq!((af.total, af.vat), (a("2760"), a("460")));
        assert_eq!((d.amount, d.vat, d.total), (a("240"), a("40"), a("240")));
    }

    #[test]
    fn decrease_keeps_the_vat_of_both_documents() {
        // 3 × 33,33 = 99,99 incl. VAT: 16,665 → 16,67; 3 × 33,00 = 99,00: 16,50.
        // The decrease is 0,99 with VAT 0,17 — the difference of the rounded VAT of the sale and
        // of the new amount, not 0,99 / 6 = 0,165 → 0,17 computed separately.
        let (_, _, d) = row_change(
            &engine::testing::vat_rates_on(kernel::date!(2026, 1, 1)),
            &row("3", "33.33", "3", "33", "20"),
            VatMode::Included,
        )
        .unwrap();
        assert_eq!((d.total, d.vat), (a("0.99"), a("0.17")));
        // VAT on top: 2 × 100,00 → 2 × 90,00: net decrease 20,00, VAT 4,00, total 24,00
        let (_, _, d) = row_change(
            &engine::testing::vat_rates_on(kernel::date!(2026, 1, 1)),
            &row("2", "100", "2", "90", "20"),
            VatMode::Excluded,
        )
        .unwrap();
        assert_eq!((d.amount, d.vat, d.total), (a("20"), a("4"), a("24")));
        // Services volume 10 → 8 at 50,00 without VAT: 100,00.
        let (_, _, d) = row_change(
            &engine::testing::vat_rates_on(kernel::date!(2026, 1, 1)),
            &row("10", "50", "8", "50", "exempt"),
            VatMode::None,
        )
        .unwrap();
        assert_eq!((d.vat, d.total), (Amount::ZERO, a("100")));
    }

    #[test]
    fn cutoff_orders_by_date_and_sequence() {
        let org = Id::new();
        let mut d = Document::new(SALES_ADJUSTMENT, org, "2026-10-20".parse().unwrap());
        d.seq = 5;
        let mut other = d.clone();
        other.id = Id::new();
        let c = Cutoff::before(&d);
        assert!(!c.includes(&d));
        other.seq = 4;
        assert!(c.includes(&other));
        other.seq = 6;
        assert!(!c.includes(&other));
        other.date = "2026-10-19".parse().unwrap();
        assert!(c.includes(&other));
        // A new document (seq 0) sees every document of its date.
        let mut new = d.clone();
        new.id = Id::new();
        new.seq = 0;
        other.date = new.date;
        assert!(Cutoff::before(&new).includes(&other));
    }
}
