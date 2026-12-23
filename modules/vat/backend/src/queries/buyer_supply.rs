//! A return to the supplier of goods whose tax invoice is older than 1095 days is the buyer's own
//! supply (a provisional decision; the policy option `vat.returnPastAdjustmentTerm` =
//! [`ReturnPastTerm::Supply`], the default).
//!
//! **Basis.** «Розрахунок коригування до податкової накладної не може бути зареєстрований в Єдиному
//! реєстрі податкових накладних пізніше 1095 календарних днів з дати складання податкової
//! накладної» (п. 192.1 абз. 2 ПКУ): the recalculation of ст. 192 can no longer be made, and
//! passing the goods back to the supplier is «будь-яка передача права на розпоряджання товарами як
//! власник» (пп. 14.1.191, п. 185.1 «а» ПКУ), that is, a supply by the buyer with his tax invoice
//! on the supplier (п. 201.10) dated with its first event (п. 187.1), at a base not below the
//! purchase price (п. 188.1 абз. 2). The law can also be read as line 15 (пп. «б» пп. 192.1.1 has
//! no term). The ДПС unanimously holds that it is a supply (ЗІР 101.15 № 44888 of November 2026,
//! № 40043); this is an auxiliary source, not a norm, and the question is open.
//!
//! **What the program does** with the part of a return that falls on such tax invoices
//! ([`past_term_part`]; the invoices are taken in the order of the adjustments,
//! [`crate::invoices::documents::generator::decrease_order`]): the return books Дт 631 Кт 641
//! instead of Дт 631 Кт 644 and writes the supply event `OUT` `SHIPMENT` (with [`ATTR`]) on the
//! purchase contract instead of `IN` `RETURN`. The first event of the purchases and the credit are
//! not corrected, line 15 and table 2.2 of Д1 are not filled, and the generator's tax invoice gives
//! line 1.1. A return price below the purchase price gives a second tax invoice of type 15
//! (`MIN_BASE`). Money the supplier paid back before the goods went back is the first event of the
//! supply (п. 187.1 «а»): the calculator [`crate::calculators::vat_buyer_supply`] moves it to the
//! day of the money. A refund of a prepayment is not a supply and stays in line 15.

use engine::prelude::*;

use crate::domain::rules::DeadlineRules;
use crate::invoices::documents::incoming_tax_adjustment::returned_purchases;
use crate::invoices::documents::incoming_tax_invoice::{
    drawn_on, registrations_of, registrations_of_contract, unadjusted,
};
use crate::invoices::queries::first_event::ContractKey;
use crate::model::policy::{ReturnPastTerm, VatPolicy};

/// Attribute of the `vat_events` movement `OUT` of a return to the supplier that is the buyer's
/// own supply.
pub const ATTR: &str = "buyerSupply";

/// Whether the organization's option on `date` makes a return past the term the buyer's supply.
pub fn is_supply(ctx: &dyn engine::BoundedReads, org: &Id, date: Date) -> Result<bool> {
    Ok(VatPolicy::load(ctx, org, date)?.return_past_term == ReturnPastTerm::Supply)
}

/// The last day an adjustment to the supplier's tax invoice of a registration can be registered
/// (п. 192.1 абз. 2 ПКУ; the parameter on the date of the invoice).
pub fn last_adjustment_day(
    ctx: &dyn engine::BoundedReads,
    registration: &Document,
) -> Result<Date> {
    let drawn = drawn_on(registration)?;
    Ok(DeadlineRules::load(ctx, drawn)?.final_registration_day(drawn))
}

/// For the return `ret` of `gross` under the contract `key`: the gross (with VAT) that falls on the
/// supplier's tax invoices whose adjustment can no longer be registered on the day of the return.
/// The return takes the tax invoices the way its adjustment would (`decrease_order`): those of the
/// returned purchases first, then the others of the contract, the latest first, each within what
/// the registered adjustments left of it. What no invoice takes is not past the term (unverified:
/// earlier returns made as the buyer's supply do not reduce an old invoice, because no adjustment
/// is made to it).
pub fn past_term_part(
    ctx: &dyn PostingReads,
    ret: &Document,
    key: ContractKey,
    gross: Amount,
) -> Result<Amount> {
    if !gross.is_positive() {
        return Ok(Amount::ZERO);
    }
    let on = ret.date;
    // (registration, related to the returned purchase, drawn on, its moment, last day, left)
    let mut cands: Vec<(Id, bool, Date, Moment, Date, Amount)> = Vec::new();
    let mut add = |ctx: &dyn PostingReads, d: Document, related: bool| -> Result<()> {
        if d.date > on {
            return Ok(());
        }
        if let Some(c) = cands.iter_mut().find(|c| c.0 == d.id) {
            c.1 |= related;
            return Ok(());
        }
        let left = unadjusted(ctx, &d, on)?.gross;
        cands.push((
            d.id,
            related,
            drawn_on(&d)?,
            d.moment(),
            last_adjustment_day(ctx, &d)?,
            left,
        ));
        Ok(())
    };
    for purchase in returned_purchases(ret)? {
        if let Some(p) = ctx.document_opt(&purchase)? {
            for d in registrations_of(ctx, &p)? {
                add(ctx, d, true)?;
            }
        }
    }
    for d in registrations_of_contract(ctx, &ret.org, key, on)? {
        add(ctx, d, false)?;
    }
    crate::invoices::documents::generator::decrease_order(&mut cands, |c| c.1, |c| (c.2, c.3));
    let mut left = gross;
    let mut late = Amount::ZERO;
    for (_, _, _, _, last_day, room) in cands {
        if !left.is_positive() {
            break;
        }
        let take = left.min_of(room.max_of(Amount::ZERO));
        if last_day < on {
            late += take;
        }
        left -= take;
    }
    Ok(late)
}

/// The part of a return to the supplier that is the buyer's own supply under the option
/// ([`is_supply`], [`past_term_part`]): `(gross, VAT)` in hryvnias, the VAT by the share of the
/// gross; `None` if there is none.
pub fn supply_part(
    ctx: &dyn PostingReads,
    ret: &Document,
    key: ContractKey,
    gross: Amount,
    vat: Amount,
) -> Result<Option<(Amount, Amount)>> {
    if !is_supply(ctx, &ret.org, ret.date)? {
        return Ok(None);
    }
    let late = past_term_part(ctx, ret, key, gross)?;
    if !late.is_positive() {
        return Ok(None);
    }
    let late_vat = if late == gross {
        vat
    } else {
        Amount::new(vat.decimal() * late.decimal() / gross.decimal())
    };
    Ok(Some((late, late_vat)))
}
