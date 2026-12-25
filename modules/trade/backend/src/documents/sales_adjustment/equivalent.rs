//! The difference of a price fixed in the equivalent of a foreign currency: the contract with a
//! resident is in hryvnias (ЦКУ ст. 524, 533 — the obligation is a hryvnia one, the currency only
//! measures it), the buyer pays at the rate of the day of the payment. The debt is a hryvnia
//! receivable — not a monetary item in a foreign currency, no revaluation at the balance date; the
//! difference between the shipment and the payment is other operating income (719) or expense (949)
//! on the payment date, not revenue of the sale. Its VAT is the change of the compensation of the
//! supply (п. 192.1 ПКУ; ЗІР 101.15 № 43949 — the calculation of adjustment is dated by the
//! payment).
//!
//! «Коригування реалізації» with the mark «Різниця курсу еквівалента ціни» is that document: the
//! prices after are the prices before × the rate of the payment / the rate of the shipment. A part
//! of the debt paid as `paid` hryvnias closes `paid / rate of the payment` of the currency, so its
//! difference is `paid × (1 − rate of the shipment / rate of the payment)`.

use engine::accounting::catalogs::IncomeItem;
use engine::kinds::{Contract, ExpenseItem};
use engine::prelude::*;
use engine::typed::{FieldId, FieldSet, Kind, TypedRow};
use kernel::{Currency, Exact};

use super::lines::{Cutoff, LineState, adjustments_of, line_states};
use super::model::SalesAdjustmentHeader;
use super::{GOODS, SERVICES};
use crate::documents::common::{TradeHeader, compute_lines, doc_vat_mode, effective_rate};
use crate::setup::seed::{EQUIVALENT_GAIN_ITEM, EQUIVALENT_LOSS_ITEM};

/// Whether the adjustment is the difference of the equivalent of the price.
pub(super) fn is_difference(header: &Row) -> Result<bool> {
    header.read_or_default(SalesAdjustmentHeader::F.equivalent_difference)
}

/// The currency of the equivalent of the price in the contract of the sale («Валюта еквівалента
/// ціни»; `None`: the price of the contract is no equivalent).
fn currency_of(ctx: &dyn engine::BoundedReads, sale: &Document) -> Result<Option<Currency>> {
    let Some(contract) = sale.header.read(TradeHeader::F.contract)? else {
        return Ok(None);
    };
    let Some(card) = ctx.catalog_item_opt(&contract.id())? else {
        return Ok(None);
    };
    if card.catalog_type != <Contract as Kind>::CODE {
        return Ok(None);
    }
    let field = <engine::core_catalogs::ContractData as FieldSet>::F.price_currency;
    card.data
        .read(field)?
        .map(|currency| engine::fx::currency(ctx, Some(currency.id())))
        .transpose()
}

/// The rates the price is recalculated by: of the shipment and of the payment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Rates {
    shipment: Rate,
    payment: Rate,
}

impl Rates {
    /// The rate of the payment is higher: the buyer pays more than was shipped for.
    pub(super) fn raises(self) -> bool {
        self.payment > self.shipment
    }

    /// The price after / the price before: of the whole debt, or of a debt of `total` hryvnias
    /// `paid` of which are paid.
    fn factor(self, paid: Option<Amount>, total: Amount) -> Option<Exact> {
        let (shipment, payment) = (
            Exact::new(self.shipment.decimal()),
            Exact::new(self.payment.decimal()),
        );
        let Some(paid) = paid else {
            return payment.checked_div(shipment);
        };
        // What was paid less what the same currency was shipped for.
        let (paid, total) = (Exact::from(paid), Exact::from(total));
        let difference = paid - paid * shipment.checked_div(payment)?;
        (total + difference).checked_div(total)
    }
}

/// The rates of the difference: those of the header, else the rates of the NBU on the dates of the
/// sale and of the adjustment. An error names the field that lacks a rate.
pub(super) fn rates(
    ctx: &dyn engine::BoundedReads,
    header: &Row,
    sale: &Document,
    date: Date,
) -> Result<std::result::Result<Rates, FieldError>> {
    let h = SalesAdjustmentHeader::F;
    let Some(currency) = currency_of(ctx, sale)? else {
        return Ok(Err(h.equivalent_difference.error(
            "У договорі реалізації не вказано «Валюта еквівалента ціни»: різницю курсу визначають лише за договором у гривні з ціною в еквіваленті валюти",
        )));
    };
    let rate_of = |field: FieldId<Rate, SalesAdjustmentHeader>, on: Date| -> Result<_> {
        if let Some(rate) = header.read(field)? {
            return Ok(if rate.is_positive() {
                Ok(rate)
            } else {
                Err(field.error("Курс має бути більший за нуль"))
            });
        }
        Ok(engine::fx::rate_on(ctx, currency.as_str(), on)?
            .map(|r| r.rate)
            .ok_or_else(|| {
                field.error(format!(
                    "Немає курсу НБУ {} на {}: завантажте курси або вкажіть курс за договором",
                    currency.as_str(),
                    engine::format::date(on)
                ))
            }))
    };
    let shipment = match rate_of(h.equivalent_rate_shipment, sale.date)? {
        Ok(rate) => rate,
        Err(e) => return Ok(Err(e)),
    };
    Ok(rate_of(h.equivalent_rate_payment, date)?.map(|payment| Rates { shipment, payment }))
}

/// The price after of a row whose state before is `state` (`None` — the rates are not known yet:
/// the price stays, the posting names the field).
pub(super) fn price_after(
    ctx: &dyn engine::BoundedReads,
    header: &Row,
    sale: &Document,
    view: &Document,
    state: LineState,
) -> Result<Option<Price>> {
    let Ok(rates) = rates(ctx, header, sale, view.date)? else {
        return Ok(None);
    };
    let paid = header.read(SalesAdjustmentHeader::F.equivalent_paid)?;
    let total = match paid {
        Some(_) => debt_before(ctx, sale, view)?,
        None => Amount::ZERO,
    };
    if paid.is_some() && !total.is_positive() {
        return Ok(None);
    }
    Ok(rates
        .factor(paid, total)
        .map(|k| (Exact::from(state.price) * k).to_price()))
}

/// The amount of the sale with VAT before the adjustment `view`.
fn debt_before(ctx: &dyn engine::BoundedReads, sale: &Document, view: &Document) -> Result<Amount> {
    let mode = doc_vat_mode(ctx, sale)?;
    let states = line_states(ctx, sale, Cutoff::before(view))?;
    let mut rows = Vec::new();
    for table in [GOODS, SERVICES] {
        for (i, row) in sale.rows(table).iter().enumerate() {
            if let Some(state) = states.get(&(table, i)) {
                rows.push((state.qty, state.price, effective_rate(row, mode)?));
            }
        }
    }
    let lines: Vec<(Qty, Price, &str)> =
        rows.iter().map(|(q, p, r)| (*q, *p, r.as_str())).collect();
    let vat_rates = engine::vat::VatRates::on(ctx, view.date)?;
    Ok(compute_lines(&vat_rates, &lines, mode)
        .iter()
        .map(|l| l.total)
        .sum())
}

/// The checks of the header of a difference: the currency of the equivalent in the contract, the
/// rates, the paid amount (positive; named when an earlier payment was recalculated already — the
/// rates of the whole debt would count it twice).
pub(super) fn check(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    sale: &Document,
    errors: &mut Vec<FieldError>,
) -> Result<()> {
    if !is_difference(&doc.header)? {
        return Ok(());
    }
    let h = SalesAdjustmentHeader::F;
    if let Err(e) = rates(ctx, &doc.header, sale, doc.date)? {
        errors.push(e);
    }
    match doc.header.read(h.equivalent_paid)? {
        Some(paid) if !paid.is_positive() => {
            errors.push(
                h.equivalent_paid
                    .error("Сума оплати має бути більша за нуль"),
            );
        }
        Some(_) => {}
        None => {
            let cutoff = Cutoff::before(doc);
            for earlier in adjustments_of(ctx, sale)? {
                if cutoff.includes(&earlier) && is_difference(&earlier.header)? {
                    errors.push(h.equivalent_paid.error(format!(
                        "Різницю за частиною оплати вже враховано ({} від {}): вкажіть суму цієї оплати",
                        earlier.number,
                        engine::format::date(earlier.date)
                    )));
                    break;
                }
            }
        }
    }
    Ok(())
}

/// The account of the difference and its subconto: 719 of a gain, 949 of a loss.
pub(super) fn gain(ctx: &PostingCtx<'_>) -> Result<(engine::typed::Account, (&'static str, Id))> {
    let item = ctx.require_catalog_by_code(IncomeItem::CODE, EQUIVALENT_GAIN_ITEM)?;
    Ok((
        engine::acc::OTHER_OPERATING_INCOME_ITEMS.account(),
        (IncomeItem::CODE, item.id),
    ))
}

/// See [`gain`].
pub(super) fn loss(ctx: &PostingCtx<'_>) -> Result<(engine::typed::Account, (&'static str, Id))> {
    let item = ctx.require_catalog_by_code(ExpenseItem::CODE, EQUIVALENT_LOSS_ITEM)?;
    Ok((
        engine::acc::OTHER_OPERATING_EXPENSE_ITEMS.account(),
        (ExpenseItem::CODE, item.id),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    fn rates(shipment: Rate, payment: Rate) -> Rates {
        Rates { shipment, payment }
    }

    #[test]
    fn the_whole_debt_follows_the_rate() {
        // 1 200 USD: 42,00 → 44,00; a price of 5 040,00 becomes 5 280,00
        let k = rates(Rate::new(dec!(42)), Rate::new(dec!(44)))
            .factor(None, Amount::ZERO)
            .unwrap();
        let price = (Exact::from(Price::new(dec!(5040))) * k).to_price();
        assert_eq!(price, Price::new(dec!(5280)));
    }

    #[test]
    fn a_part_follows_what_was_paid() {
        // 26 400,00 paid at 44,00 is 600 USD, shipped for 25 200,00: the difference is 1 200,00 of
        // the debt of 50 400,00, so 10 × 5 040,00 becomes 10 × 5 160,00
        let k = rates(Rate::new(dec!(42)), Rate::new(dec!(44)))
            .factor(Some(Amount::new(dec!(26400))), Amount::new(dec!(50400)))
            .unwrap();
        let price = (Exact::from(Price::new(dec!(5040))) * k).to_price();
        assert_eq!(price, Price::new(dec!(5160)));
        // The rate fell: 24 000,00 at 40,00 is 600 USD, 1 200,00 less.
        let k = rates(Rate::new(dec!(42)), Rate::new(dec!(40)))
            .factor(Some(Amount::new(dec!(24000))), Amount::new(dec!(50400)))
            .unwrap();
        let price = (Exact::from(Price::new(dec!(5040))) * k).to_price();
        assert_eq!(price, Price::new(dec!(4920)));
    }
}
