//! What a purchase document says about the input VAT of the goods of one item: the single source
//! for the compensating liabilities of п. 198.5 ПКУ ([`super::compensated`], [`super::non_credit`])
//! and for column 8 of table 2 of Д4 (`mod-vat`).
//!
//! **Basis.** п. 198.5 ПКУ, абз. 1: the liabilities are charged «за товарами/послугами,
//! необоротними активами, придбаними (виготовленими) з податком на додану вартість». The goods of a
//! row without VAT were not bought so, whatever the other rows of the same document say. Порядок
//! № 21, розд. V-1 п. 3: column 8 takes the purchases «які звільнені від оподаткування та/або
//! оподатковуються за ставкою 0 відсотків», and not those from sellers who are not VAT payers.
//!
//! **How.** The seller, the buyer and a document wholly without VAT decide for the whole document.
//! A document with VAT is read by the item rows. When the same item stands in rows with VAT and in
//! rows without it, the receipt holds both kinds of goods and the books do not say which unit is
//! which, so its quantity is split in proportion to the quantities of the rows, and its cost in
//! proportion to their amounts without VAT (п. 189.1 ПКУ: the base is the purchase cost).

use kernel::{Amount, Exact, Id, Qty, Rounding};

use super::VatRate;
use crate::accounting::caps::Cap;
use crate::accounting::registers::vat_events::VatEventRecord;
use crate::accounting::settlements::Side;
use crate::accounting::tax_profile::TaxProfileReadExt;
use crate::error::Result;
use crate::platform::document::Document;
use crate::posting::PostingReads;
use crate::typed::{DocFields, FieldSet};

/// The VAT of bought goods is read by the rows of the item. Formerly a purchase with VAT in any of
/// its rows counted wholly as bought with VAT.
pub const GOODS_VAT_BY_ROWS: crate::rule_start::ChangedRule = crate::rule_start::ChangedRule {
    code: "engine.goods_vat_by_rows",
};

/// The goods of the rows of one kind: their quantity and their amount without VAT.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Rows {
    qty: Qty,
    net: Amount,
}

impl Rows {
    fn add(&mut self, qty: Qty, net: Amount) {
        self.qty += qty;
        self.net += net;
    }
}

/// The goods of an item in a receipt, by the VAT they were bought with ([`goods_vat`]). It keeps the
/// proportion of the kinds, which [`GoodsVat::split`] applies to a quantity and a cost of the
/// receipt.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct GoodsVat {
    /// Bought with VAT.
    with_vat: Rows,
    /// Bought without VAT (the seller is not a VAT payer, an exempt supply, the zero rate, not an
    /// object of VAT), those of `exempt_from_payer` included.
    without_vat: Rows,
    /// Bought from a VAT payer exempt or at the zero rate.
    exempt_from_payer: Rows,
}

/// One whole of a kind: the proportion of a receipt with goods of that kind only.
fn whole() -> Rows {
    Rows {
        qty: Qty::from_int(1),
        net: Amount::ZERO,
    }
}

impl GoodsVat {
    /// All the goods were bought with VAT, or the document is not a purchase (the rate of the item
    /// card decides).
    pub fn all_with_vat() -> GoodsVat {
        GoodsVat {
            with_vat: whole(),
            ..GoodsVat::default()
        }
    }

    /// All the goods were bought without VAT, not from a VAT payer exempt or at the zero rate.
    pub fn all_without_vat() -> GoodsVat {
        GoodsVat {
            without_vat: whole(),
            ..GoodsVat::default()
        }
    }

    /// All the goods were bought from a VAT payer exempt or at the zero rate.
    pub fn all_exempt_from_payer() -> GoodsVat {
        GoodsVat {
            without_vat: whole(),
            exempt_from_payer: whole(),
            ..GoodsVat::default()
        }
    }

    /// Whether none of the goods was bought with VAT.
    pub fn is_without_vat(&self) -> bool {
        !self.with_vat.qty.is_positive()
    }

    /// Whether some of the goods were bought with VAT and some without it.
    pub fn is_of_both_kinds(&self) -> bool {
        self.with_vat.qty.is_positive() && self.without_vat.qty.is_positive()
    }

    /// The parts of `qty` units of the receipt bought with VAT and without it.
    pub fn split(&self, qty: Qty) -> (Qty, Qty) {
        portions(qty, self.with_vat.qty, self.without_vat.qty)
    }

    /// The parts of `cost`, the purchase price of units of the receipt, that the goods bought with
    /// VAT and without it make up, by the amounts of their rows (by their quantities when the rows
    /// have no amounts).
    pub fn split_cost(&self, cost: Amount) -> (Amount, Amount) {
        let (with, without) = (self.with_vat.net, self.without_vat.net);
        if !(with + without).is_positive() {
            return self.split_even(cost);
        }
        divided(cost, Exact::from(with), Exact::from(without))
    }

    /// The parts of `amount`, which lies evenly on the units of the receipt (a delivery added to its
    /// cost, a provisional cost of its units), on the units bought with VAT and without it.
    pub fn split_even(&self, amount: Amount) -> (Amount, Amount) {
        divided(
            amount,
            Exact::from(self.with_vat.qty),
            Exact::from(self.without_vat.qty),
        )
    }

    /// The part of `qty` units of the receipt bought from a VAT payer exempt or at the zero rate.
    pub fn exempt_from_payer(&self, qty: Qty) -> Qty {
        let all = self.with_vat.qty + self.without_vat.qty;
        portion(
            qty,
            self.exempt_from_payer.qty,
            all - self.exempt_from_payer.qty,
        )
    }
}

/// `qty` divided in the proportion `part : rest`, the second part taking the remainder.
pub(super) fn portions(qty: Qty, part: Qty, rest: Qty) -> (Qty, Qty) {
    let first = portion(qty, part, rest);
    (first, qty - first)
}

/// `qty × part / (part + rest)`, rounded to the thousandth.
fn portion(qty: Qty, part: Qty, rest: Qty) -> Qty {
    if !part.is_positive() {
        return Qty::ZERO;
    }
    if !rest.is_positive() {
        return qty;
    }
    let (q, p, all) = (
        i128::from(qty.to_scaled()),
        i128::from(part.to_scaled()),
        i128::from((part + rest).to_scaled()),
    );
    // Half up of a non-negative quotient; a receipt has no negative quantity.
    let scaled = (q * p * 2 + all) / (all * 2);
    // saturate: the part is not above `qty`, an i64
    Qty::from_scaled(i64::try_from(scaled).unwrap_or(i64::MAX))
}

/// `amount` divided in the proportion `part : rest`, rounded to the kopeck, the second part taking
/// the remainder.
fn divided(amount: Amount, part: Exact, rest: Exact) -> (Amount, Amount) {
    if rest.is_zero() {
        return (amount, Amount::ZERO);
    }
    if part.is_zero() {
        return (Amount::ZERO, amount);
    }
    let with = match (Exact::from(amount) * part).checked_div(part + rest) {
        Some(v) => v.round(Rounding::Kopeck),
        None => amount,
    };
    (with, amount - with)
}

/// A row of a purchase with an item of the catalog «Номенклатура», as every document of a purchase
/// names its fields.
#[derive(DocFields, Debug, Clone, PartialEq)]
struct PurchaseRow {
    #[field(label = "Номенклатура")]
    pub item: Option<crate::typed::Ref<crate::kinds::Item>>,
    #[field(label = "Кількість", default)]
    pub qty: Qty,
    /// The amount with VAT.
    #[field(label = "Сума з ПДВ", default)]
    pub total: Amount,
    #[field(label = "ПДВ", default)]
    pub vat: Amount,
    #[field(label = "Ставка ПДВ")]
    pub vat_rate: Option<VatRate>,
}

/// What the document as a whole says about its input VAT.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DocVat {
    /// Not a purchase (`Cap::Supply(Side::Supplier)`), or a purchase without a VAT event by a buyer
    /// that is a VAT payer: the goods count as bought with VAT.
    With,
    /// The seller is not a VAT payer on its date, the buyer was not one on that date, or no VAT
    /// event has VAT.
    Without,
    /// Like `Without`, and every VAT event has an exempt or a zero rate and the seller is a VAT
    /// payer.
    ExemptFromPayer,
    /// Some VAT event has VAT: the rows of the item decide.
    ByRows,
}

fn doc_vat(ctx: &dyn PostingReads, doc: &Document) -> Result<DocVat> {
    if !ctx
        .app()
        .document_has(&doc.doc_type, Cap::Supply(Side::Supplier))
    {
        return Ok(DocVat::With);
    }
    // The seller is not a VAT payer on the date: «Без ПДВ — продавець не є платником ПДВ».
    let seller = super::seller_vat_payer(ctx, doc, Side::Supplier)?;
    if seller == Some(false) {
        return Ok(DocVat::Without);
    }
    // Goods bought before the organization registered as a VAT payer gave no right to the credit,
    // so there is nothing to compensate. The letter of абз. 1 п. 198.5 ПКУ names no credit
    // condition for a purchase after 01.07.2015, which an audit may argue from; the sale warns
    // about it ([`super::compensated::before_registration_warning`]).
    if !ctx.is_vat_payer(&doc.org, doc.date)? {
        return Ok(DocVat::Without);
    }
    let (mut events, mut exempt) = (0, 0);
    for m in ctx.recorder_movements(&doc.id)? {
        if m.register != VatEventRecord::CODE {
            continue;
        }
        events += 1;
        if !m.row.amount(VatEventRecord::F.vat_amount.name())?.is_zero() {
            return Ok(DocVat::ByRows);
        }
        if is_exempt(m.attrs_as::<super::attrs::VatEventAttrs>()?.vat_rate) {
            exempt += 1;
        }
    }
    Ok(match events {
        // No event at all and the buyer a VAT payer: a purchase with VAT.
        0 => DocVat::With,
        n if n == exempt && seller == Some(true) => DocVat::ExemptFromPayer,
        _ => DocVat::Without,
    })
}

/// An exempt supply or one at the zero rate (column 8 of table 2 of Д4).
fn is_exempt(rate: Option<VatRate>) -> bool {
    matches!(
        rate,
        Some(VatRate::Exempt | VatRate::ZeroExport | VatRate::ZeroDomestic)
    )
}

/// Returns whether the document `id` is a purchase wholly without VAT: the seller is not a VAT payer
/// on its date, the buyer was not one on that date, or every VAT event it recorded is without VAT.
/// This is the verdict for a cost added to goods without units («Додаткові витрати»), which names no
/// item of the goods; the goods themselves take [`goods_vat`].
pub(super) fn purchase_without_vat(ctx: &dyn PostingReads, id: &Id) -> Result<bool> {
    let Some(doc) = ctx.document_opt(id)? else {
        return Ok(false);
    };
    Ok(match doc_vat(ctx, &doc)? {
        DocVat::Without | DocVat::ExemptFromPayer => true,
        DocVat::With | DocVat::ByRows => false,
    })
}

/// Returns what the document `id` says about the VAT of the goods of `item` it received (see the
/// module docs). A document that is not a purchase, or an unknown one, gives
/// [`GoodsVat::all_with_vat`]: the rate of the item card decides.
pub fn goods_vat(
    ctx: &dyn PostingReads,
    id: &Id,
    item: crate::typed::Ref<crate::kinds::Item>,
) -> Result<GoodsVat> {
    let Some(doc) = ctx.document_opt(id)? else {
        return Ok(GoodsVat::all_with_vat());
    };
    match doc_vat(ctx, &doc)? {
        DocVat::With => return Ok(GoodsVat::all_with_vat()),
        DocVat::Without => return Ok(GoodsVat::all_without_vat()),
        DocVat::ExemptFromPayer => return Ok(GoodsVat::all_exempt_from_payer()),
        DocVat::ByRows => {}
    }
    let payer = super::seller_vat_payer(ctx, &doc, Side::Supplier)? == Some(true);
    let mut out = GoodsVat::default();
    for rows in doc.tables.values() {
        for r in rows {
            let row = PurchaseRow::read(r)?;
            if row.item != Some(item) || !row.qty.is_positive() {
                continue;
            }
            // The rate of a row is derived and stored with it ([`super::lines`]). A row without one
            // counts as bought with VAT: the document has VAT, so the rate of the card decides at
            // the use. The card itself is not read here, because the calculator of the conditional
            // supply does not follow the item cards.
            let rate = row.vat_rate;
            let net = row.total - row.vat;
            if !row.vat.is_zero() || rate.is_none_or(VatRate::is_taxed) {
                out.with_vat.add(row.qty, net);
                continue;
            }
            out.without_vat.add(row.qty, net);
            if payer && is_exempt(rate) {
                out.exempt_from_payer.add(row.qty, net);
            }
        }
    }
    // A receipt whose rows do not name the item: the document has VAT, so the card decides.
    if !(out.with_vat.qty + out.without_vat.qty).is_positive() {
        return Ok(GoodsVat::all_with_vat());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn q(n: i64) -> Qty {
        Qty::from_int(n)
    }

    fn a(n: i64) -> Amount {
        Amount::from_int(n)
    }

    fn rows(qty: i64, net: i64) -> Rows {
        Rows {
            qty: q(qty),
            net: a(net),
        }
    }

    #[test]
    fn a_receipt_of_one_kind_is_whole() {
        assert_eq!(GoodsVat::all_with_vat().split(q(7)), (q(7), q(0)));
        assert_eq!(GoodsVat::all_without_vat().split(q(7)), (q(0), q(7)));
        assert_eq!(GoodsVat::all_with_vat().split_cost(a(7)), (a(7), a(0)));
        assert_eq!(GoodsVat::all_without_vat().split_cost(a(7)), (a(0), a(7)));
        assert!(!GoodsVat::all_with_vat().is_without_vat());
        assert_eq!(
            GoodsVat::all_exempt_from_payer().exempt_from_payer(q(7)),
            q(7)
        );
        assert_eq!(GoodsVat::all_without_vat().exempt_from_payer(q(7)), q(0));
    }

    #[test]
    fn rows_of_both_kinds_split_the_units_and_the_cost() {
        // 100 × 30,00 with VAT and 100 × 36,00 exempt: 200 units for 6 600,00.
        let goods = GoodsVat {
            with_vat: rows(100, 3000),
            without_vat: rows(100, 3600),
            exempt_from_payer: rows(100, 3600),
        };
        assert_eq!(goods.split(q(200)), (q(100), q(100)));
        assert_eq!(goods.split_cost(a(6600)), (a(3000), a(3600)));
        // A delivery of 400,00 lies evenly on the units.
        assert_eq!(goods.split_even(a(400)), (a(200), a(200)));
        assert_eq!(goods.exempt_from_payer(q(60)), q(30));
        // 1 : 2 of 10 units: 3,333 and 6,667 — nothing is lost.
        let goods = GoodsVat {
            with_vat: rows(1, 1),
            without_vat: rows(2, 2),
            exempt_from_payer: Rows::default(),
        };
        let (with, without) = goods.split(q(10));
        assert_eq!(with.to_string(), "3.333");
        assert_eq!(with + without, q(10));
    }
}
