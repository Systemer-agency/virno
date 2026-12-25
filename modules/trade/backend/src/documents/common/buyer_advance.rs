//! The VAT of the buyer's advance that a supply closes: a sale (`trade.sales_invoice`) and an
//! increase of the price of goods or services already supplied (`trade.sales_adjustment`) follow
//! one rule. The liability on the advance arose on the date of the payment (п. 187.1 «а» ПКУ), so
//! the supply that takes the advance closes its VAT on 643 (Дт 70х Кт 643, Інструкція № 291,
//! субрахунок 643) and books on 641 only the VAT of the rest. An increase that booked the whole VAT
//! on 641 would charge the VAT of a payment received before it twice.

use engine::prelude::*;
use engine::typed::Kind;
use kernel::{CurAmount, Moment, MomentBound};

use super::{Deal, DocumentValuation, Side, advance_offset_in};

/// What a supply closes on 643 «ПДВ авансу» ([`close_buyer_advance`]).
pub(crate) struct BuyerAdvance {
    /// The VAT of every line of the supply closed on 643; the rest of the line's VAT is the
    /// liability of the supply (641).
    pub covered: Vec<Amount>,
    /// The analytics of 643 for the advance of the contract.
    pub subs: [String; 3],
}

/// The VAT of the buyer's advance closed by the supply `doc`, whose `lines` are `(rate code, amount
/// with VAT in hryvnias, VAT)` valued by `v`. Adds to `set` the entries that go with it: the VAT of
/// an advance at another rate moved to «Зменшення, що чекає реєстрації РК», and the kopecks of
/// rounding. The entries of the lines themselves are the caller's (`engine::vat::liability::supply`
/// with [`BuyerAdvance::covered`]).
pub(crate) fn close_buyer_advance(
    ctx: &PostingCtx<'_>,
    doc: &Document,
    deal: &Deal,
    (vat_rates, v): (&engine::vat::VatRates, &DocumentValuation),
    lines: &[(&str, Amount, Amount)],
    payer: bool,
    set: &mut MovementSet,
) -> Result<BuyerAdvance> {
    // The part closed on 643 is «ПДВ авансу».
    let subs = engine::vat::balance_kind::subs(
        deal.counterparty,
        deal.contract,
        &engine::vat::balance_kind::kind_id(ctx, engine::vat::Kind643::Advance)?,
    );
    // Money paid for returned goods and not credited as an advance is the seller's debt, which the
    // settlements show as an advance (681) without a liability on 643. A shipment settled with it
    // is the first event of its whole amount (п. 187.1 «б», 192.1 ПКУ); only an advance that was a
    // first event closes VAT on 643 (`engine::vat::cover`).
    // The offset through 681 is limited by the balance of 681, while the VAT of the advance follows
    // the money received (the register): an overpayment on the credit of 361 that bore VAT is
    // closed on 643 as well.
    // A sale on the basis of an invoice for payment takes the invoice's advance.
    let invoice =
        engine::settlements::invoice_key(ctx, doc, engine::typed::Ref::new(deal.counterparty))?;
    let (vat_offset, advance_vat) = first_event_cover(
        ctx,
        (&doc.org, &doc.id),
        (&deal.counterparty, &deal.contract, invoice),
        deal.foreign(),
        (doc.moment(), doc.date),
        v.total,
    )?;
    // The sale closes on 643 the whole VAT of the advance if it takes the whole advance, otherwise
    // its share. The kopecks from rounding the tax invoices of the advances and of the rest go to
    // other expenses / income. A supply offset against an advance follows one rule: the covered VAT
    // of the advance, and the rest at the hryvnias of the valuation `v`. (a provisional decision)
    // When the sale takes an advance at another rate than its goods (20 % paid, 7 % shipped), the
    // VAT of the advance above the VAT of the goods waits on 643 «Зменшення, що чекає реєстрації
    // РК» for the adjustment with the code 104. A contract in a foreign currency (п. 187.1, 188.1
    // ПКУ; П(С)БО 21 п. 6): the lots of the advance are in the hryvnias of its payments
    // (`vat_events`), so the covered part is taken in the hryvnias of the advance the sale offsets,
    // not in the currency.
    let covered = if deal.foreign() {
        covered_in_uah(v.offset, vat_offset)
    } else {
        vat_offset
    };
    let rate_change = if !vat_offset.is_positive() {
        Amount::ZERO
    } else {
        let mut lots = engine::vat::advance_lots::replay(
            ctx,
            &doc.org,
            engine::vat::OUT,
            (&deal.counterparty, &deal.contract, invoice),
            MomentBound::Before(doc.moment()),
            vat_rates,
        )?;
        let by_rate = engine::vat::advance_lots::supply_lines(
            lines.iter().map(|(rate, gross, _)| (*rate, *gross)),
        )?;
        engine::vat::advance_lots::rate_change_vat(
            vat_rates,
            &lots.take_for_supply(&by_rate, covered)?,
        )?
    };
    let closing = engine::vat::liability::AdvanceVat::close_from(
        &advance_vat,
        vat_rates,
        lines,
        v,
        kernel::CurAmount::new(vat_offset, v.total.currency()),
        rate_change,
    )?;
    if payer
        && let Some(e) = engine::vat::balance_kind::transition(
            ctx,
            [
                Some(deal.counterparty.to_string()),
                Some(deal.contract.to_string()),
            ],
            engine::vat::Kind643::Advance,
            engine::vat::Kind643::PendingAdjustment,
            closing.rate_change,
            format!(
                "ПДВ авансу за іншою ставкою, ніж відвантажений товар, — до реєстрації розрахунку коригування з кодом 104, {}",
                doc.number
            ),
        )?
    {
        set.entry(e);
    }
    if payer && (!closing.excess.is_zero() || !closing.rounding.is_zero()) {
        let other_expense = ctx.require_catalog_by_code(
            engine::kinds::ExpenseItem::CODE,
            engine::kinds::ExpenseItem::OTHER.code(),
        )?;
        let other_income = ctx.require_catalog_by_code(
            engine::core_catalogs::IncomeItem::CODE,
            engine::core_catalogs::IncomeItem::OTHER.code(),
        )?;
        let tax = engine::vat::liability::vat_tax_id(ctx)?;
        for e in closing.kopeck_entries(
            &subs,
            tax.as_deref(),
            &other_expense.id.to_string(),
            &other_income.id.to_string(),
            &format!(
                "Різниця округлення ПДВ авансів і ПН на решту відвантаження, {}",
                doc.number
            ),
        ) {
            set.entry(e);
        }
    }
    Ok(BuyerAdvance {
        covered: closing.covered,
        subs,
    })
}

/// The hryvnias of the part `covered` (in the contract currency) of the advance `offset` that a
/// sale under a foreign-currency contract offsets: the advance's hryvnias at its rate (П(С)БО 21
/// п. 6: an advance is a non-monetary item), or their share if the first event covers less than the
/// offset.
fn covered_in_uah(offset: kernel::Valued, covered: Amount) -> Amount {
    let cur = offset.cur().amount();
    if covered >= cur {
        offset.uah()
    } else {
        engine::vat::liability::share(offset.uah(), covered, cur)
    }
}

/// The part of a sale's total (in its contract's currency) whose first event was an earlier payment
/// of the buyer under the contract (п. 187.1 ПКУ): the advance the sale offsets, from the register
/// just before the sale. Money paid for returned goods and not credited as an advance is the
/// seller's debt, which the settlements show as an advance (681) without a liability on 643. A
/// shipment settled with it is the first event of its whole amount (п. 187.1 «б», 192.1 ПКУ), so
/// the part is limited by the VAT of the advance on 643 (`engine::vat::cover`). The offset through
/// 681 is limited by the balance of 681, while the VAT of the advance follows the money received
/// (the register). A contract in a foreign currency takes the offset of the settlements with their
/// parts in the ledger.
///
/// The posting (the VAT of the advance closed on 643) and the check of the VIN codes and IMEI
/// (`unit_codes`: a sale covered in full is no first event, so it has no tax invoice on its date)
/// share this rule.
pub(crate) fn first_event_cover(
    ctx: &dyn engine::BoundedReads,
    (org, sale): (&Id, &Id),
    (counterparty, contract, invoice): (&Id, &Id, engine::settlements::DealKey),
    foreign: bool,
    (moment, date): (Moment, Date),
    total: CurAmount,
) -> Result<(Amount, engine::vat::liability::AdvanceVatBalance)> {
    let bound = MomentBound::Before(moment);
    // The contract's balances by its deals (`engine::settlements::invoice`). A sale of an invoice
    // takes the invoice's advance, then the money paid without an invoice; a sale that does not
    // name its deal takes the advances of every deal, which on 681 are kept apart from the debts of
    // the other deals. The sale's own movements before its moment are not counted. The counterparty
    // is the first dimension of the register, so this reads one key (bounded).
    let keyed = engine::settlements::KeyedBalances::read(
        ctx,
        org,
        (
            engine::typed::Ref::new(*counterparty),
            engine::typed::Ref::new(*contract),
            Side::Customer,
        ),
        bound,
        Some(engine::typed::AnyDocRef(*sale)),
    )?;
    let register = keyed.contract_view();
    if foreign {
        let full = engine::settlements::with_ledger(
            ctx,
            org,
            date,
            Side::Customer,
            engine::typed::Ref::new(*counterparty),
            engine::typed::Ref::new(*contract),
            register,
            bound,
        )?;
        return Ok((
            advance_offset_in(full, total)?.cur().amount(),
            engine::vat::liability::AdvanceVatBalance::unknown(),
        ));
    }
    let view = match keyed.view(invoice) {
        Some(v) => v,
        None => register,
    };
    let first_event = advance_offset_in(view, total)?.cur().amount();
    let (advance_uah, advance_vat) = keyed.reached_advance(invoice);
    // The VAT of the first-event advance that the register holds (643 «ПДВ авансу»): a sale that
    // takes the whole advance closes all of it («закриває залишком»).
    Ok(
        match engine::vat::liability::vat_advance(
            ctx,
            org,
            (counterparty, contract, invoice),
            bound,
        )? {
            // Money paid for returned goods is not a first-event advance: only the share of the
            // advance's VAT is known.
            Some(advance) => (
                first_event.min_of(advance),
                engine::vat::liability::AdvanceVatBalance::unknown(),
            ),
            None => (
                first_event,
                engine::vat::liability::AdvanceVatBalance::new(advance_vat, advance_uah),
            ),
        },
    )
}
