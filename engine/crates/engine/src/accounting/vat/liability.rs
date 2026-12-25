//! Decides which accounts carry the VAT liability of a supply. All modules share this scheme, so
//! changing the method means changing only this file.
//!
//! **The scheme ([`Scheme::FirstEvent`]).** Within one contract:
//!
//! | operation | entries |
//! |---|---|
//! | advance received 6 000,00 | Дт 311 Кт 681 6 000,00; Дт 643 Кт 641 (ПДВ) 1 000,00 |
//! | shipment 18 000,00 | Дт 361 Кт 702 18 000,00; Дт 681 Кт 361 6 000,00 |
//! | VAT of the advance closed | Дт 702 Кт 643 1 000,00 |
//! | VAT of the rest of the sale | Дт 702 Кт 641 (ПДВ) 2 000,00 |
//!
//! * the liabilities arise on the date of the first event (ПКУ п. 187.1), so the document of the
//!   first event itself books them on 641 «Розрахунки за податками» (subconto ПДВ): a shipment not
//!   covered by an advance, a minimum base (п. 188.1), compensating liabilities (п. 198.5, ст. 199)
//!   or a conditional supply (п. 198.5) books Дт <revenue / 949 / …> Кт 641;
//! * 643 «Податкові зобов'язання» holds only the VAT of liabilities booked ahead of the revenue, on
//!   its debit (it is an active account). That is the VAT of an advance received (Інструкція до
//!   Плану рахунків № 291, субрах. 643; [`advance`]), of goods handed over to a commission agent,
//!   and of a decrease waiting for the buyer to register its adjustment. Under the last paragraph
//!   of пп. 192.1.1 ПКУ the supplier decreases the liabilities only after the adjustment is
//!   registered: a return books Дт 643 Кт 704, and the registered adjustment closes it with Дт 641
//!   Кт 643. An adjustment that can no longer be registered, 1095 days after the tax invoice, is
//!   written off Дт 949 Кт 643 by a manual operation;
//! * a shipment closes the VAT of the advance it offsets against 702 (Дт 702 Кт 643, in proportion
//!   to the share of the offset advance, Дт 681 Кт 361, in the amount of the shipment,
//!   [`covered_by_advance`]); the rest goes straight to 641 ([`supply`]);
//! * a tax invoice and an increasing adjustment book nothing, whether created from a document or
//!   keyed in by hand. The liability is already on 641 from the document of the event (or from a
//!   manual operation that the accountant writes: Дт 643 for an advance, Дт 70х for a shipment, Дт
//!   949 for a liability without revenue). The tax invoice is the document of the register
//!   «Податкові накладні» that the return is built from ([`invoice_books_liability`]). **A tax
//!   invoice not yet registered in ЄРПН** changes nothing in the ledger: the liability belongs to
//!   the period of the first event regardless of the registration date (п. 187.1, 201.10 ПКУ; a
//!   late registration incurs a fine under ст. 120-1 and does not move the liability). If a tax
//!   invoice keyed in by hand booked Дт 643 Кт 641, it would double the liability of a shipment
//!   already booked on 641;
//! * the liability of a tax invoice of type 14 (services of a nonresident, п. 208.2 ПКУ) is booked
//!   Дт 644 Кт 641 on its date. The credit it gives waits for the registration on the debit of 644
//!   (п. 198.6), not on 643 ([`reverse_charge_on_644`]).
//!
//! The alternative is [`Scheme::TaxInvoice`], the scheme of the earlier versions: the shipment
//! books Дт 702 Кт 643 for its whole VAT and the tax invoice books Дт 643 Кт 641 on its date, so
//! 643 has a credit balance until the tax invoice is drawn up. Both are kept behind one switch
//! ([`SCHEME`]), because a reading of Інструкція № 291 субрах. 643 **(unverified)** may still
//! change the choice.
//!
//! When an earlier document of the contract changes, the settlement split
//! ([`crate::accounting::settlements`]) rebuilds the advance entries of a document, and with them
//! the VAT entries of this file ([`is_liability_entry`]). So a back-dated advance moves the VAT of
//! a later shipment from 641 to 643 the same way it moves the debt from 361 to 681.

use kernel::{Amount, CurAmount, Rounding};

use crate::accounting::chart::acc;
use crate::error::Result;
use crate::gl::GlEntry;

/// 643 «Податкові зобов'язання»: the VAT of liabilities booked ahead of the revenue (advances).
pub const ADVANCE_VAT: &str = acc::TAX_LIABILITIES.code();
/// 641 «Розрахунки за податками», subconto «Податок» = ПДВ: the liabilities of the period.
pub const TAXES: &str = acc::TAXES.code();
/// The code of the seeded tax «ПДВ» (the subconto of 641).
pub const VAT_TAX: &str = "vat";

/// The method of booking the VAT liabilities.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scheme {
    /// The document of the first event books the liability on 641; 643 holds the VAT of advances.
    FirstEvent,
    /// «Через податкову накладну»: the supply books Дт 70х Кт 643, and the tax invoice books Дт 643
    /// Кт 641. This is the scheme of the earlier versions, kept as a switch of the methodology; the
    /// documents of one database never mix the two.
    TaxInvoice,
}

/// The scheme in force (one place to revise, see the module documentation).
pub const SCHEME: Scheme = Scheme::FirstEvent;

/// Returns the id of the seeded tax «ПДВ», the subconto of 641 (`None` if the database does not
/// have it).
pub fn vat_tax_id(ctx: &dyn crate::posting::BoundedReads) -> Result<Option<String>> {
    Ok(ctx
        .catalog_by_code(<acc::Tax as crate::typed::Kind>::CODE, VAT_TAX)?
        .map(|t| t.id.to_string()))
}

/// Moves `entry` (Дт <revenue> Кт 643 for the whole VAT of a supply) to 641: the same debit, Кт 641
/// (ПДВ).
fn on_taxes(mut entry: GlEntry, tax: Option<&str>) -> GlEntry {
    entry.cr = acc::TAXES.account();
    entry.cr_sub = [tax.map(str::to_string), None, None];
    entry.cr_cur = None;
    entry
}

/// Returns the VAT entries of a supply line. `entry` is the entry of its whole VAT as the module
/// builds it (Дт <revenue> Кт 643 [counterparty, contract]), and `covered` is the part of the VAT
/// offset against the VAT of an advance ([`covered_by_advance`]). The result is Дт <revenue> Кт 643
/// for the covered part and Дт <revenue> Кт 641 (ПДВ) for the rest (zero parts are left out).
pub fn supply(entry: GlEntry, covered: Amount, tax: Option<&str>) -> Vec<GlEntry> {
    if SCHEME == Scheme::TaxInvoice {
        return vec![entry];
    }
    let total = entry.amount;
    let covered = covered
        .max_of(Amount::ZERO)
        .min_of(total.max_of(Amount::ZERO));
    let rest = total - covered;
    let mut out = Vec::new();
    if !covered.is_zero() {
        let mut e = entry.clone();
        e.amount = covered;
        out.push(e);
    }
    if !rest.is_zero() || out.is_empty() {
        let mut e = on_taxes(entry, tax);
        e.amount = rest;
        out.push(e);
    }
    out
}

/// Moves to 641 the liability `entry` (Дт <949 / revenue> Кт 643) of an event that is never offset
/// against an advance: the minimum base (п. 188.1 ПКУ), compensating liabilities (п. 198.5,
/// ст. 199), a conditional supply, a shortage, a retail sale.
pub fn direct(entry: GlEntry, tax: Option<&str>) -> GlEntry {
    match SCHEME {
        Scheme::FirstEvent => on_taxes(entry, tax),
        Scheme::TaxInvoice => entry,
    }
}

/// Returns the liability entry of an advance received (or of goods handed over to a commission
/// agent: a first event ahead of the revenue): Дт 643 [counterparty, contract] Кт 641 (ПДВ).
/// Returns `None` for a zero VAT, or under [`Scheme::TaxInvoice`], where the tax invoice books it.
pub fn advance<I, S>(parties: I, vat: Amount, tax: Option<&str>, content: String) -> Option<GlEntry>
where
    I: IntoIterator<Item = S>,
    S: ToString,
{
    if SCHEME == Scheme::TaxInvoice || vat.is_zero() {
        return None;
    }
    Some(
        GlEntry::between(
            crate::acc::TAX_LIABILITIES.account(),
            crate::acc::TAXES.account(),
            vat,
        )
        .dr_subs(parties)
        // saturate: an entry without a tax has a blank subconto.
        .cr_subs([tax.unwrap_or_default()])
        .content(content),
    )
}

/// Returns the VAT of the part `part` of an amount `total` that carries the VAT `vat` (the advance
/// part of a payment, the advance offset of a shipment): `vat × part / total`, to the kopeck.
pub fn share(vat: Amount, part: Amount, total: Amount) -> Amount {
    if !total.is_positive() || !part.is_positive() || vat.is_zero() {
        return Amount::ZERO;
    }
    if part >= total {
        return vat;
    }
    // Multiplies before dividing, so that an exact half kopeck stays exact and rounds as a half.
    (vat.exact() * part.exact())
        .checked_div(total.exact())
        // saturate: no amount to round: zero
        .map_or(Amount::ZERO, |x| x.round(Rounding::Kopeck))
}

/// Returns the VAT of the advance part `part` of a payment `total` with the VAT `vat` at the rate
/// `rate`. If the whole payment is an advance, it is the whole VAT; otherwise it is the VAT taken
/// from the part by the rate. The tax invoice on the advance uses the same arithmetic (`mod-vat`,
/// the first event by rate), so the liability on 641 and the tax invoice agree to the kopeck.
pub fn advance_part_vat(
    rates: &super::VatRates,
    vat: Amount,
    part: Amount,
    total: Amount,
    rate: &str,
) -> Amount {
    if !part.is_positive() || vat.is_zero() {
        return Amount::ZERO;
    }
    if part >= total {
        return vat;
    }
    super::math::in_gross(rates, part, rate).min_of(vat)
}

/// Returns the part of a supply `gross` (with VAT) under a contract that is a new first event
/// (п. 187.1 ПКУ): how much it raises the contract cover ([`super::cover`]) built from the
/// `vat_events` OUT events before `before`. A supply ahead of its revenue (a transfer on
/// commission) books the liability only on this part, because an advance received has already
/// booked the rest (Дт 643 Кт 641 of the payment).
pub fn first_event_part(
    ctx: &dyn crate::PostingReads,
    org: &kernel::Id,
    (counterparty, contract, invoice): (
        &kernel::Id,
        &kernel::Id,
        crate::accounting::settlements::DealKey,
    ),
    before: kernel::MomentBound,
    gross: Amount,
) -> Result<Amount> {
    let mut cover = super::cover::replay(
        ctx,
        org,
        super::OUT,
        crate::typed::Ref::new(*counterparty),
        crate::typed::Ref::new(*contract),
        before,
    )?;
    let before_cover = cover.value();
    cover.ship(invoice, gross);
    Ok((cover.value() - before_cover)
        .max_of(Amount::ZERO)
        .min_of(gross.max_of(Amount::ZERO)))
}

/// Returns the part of a payment `gross` (with VAT) of the buyer that is a new first event (п. 187.1
/// ПКУ), under a contract whose supply is ahead of its revenue: how much the payment raises the
/// contract cover ([`super::cover::Cover::pay`]). `None` when 643 holds no VAT of such a supply:
/// the advance of the settlements is then the advance of the first event.
///
/// Goods handed over on commission are not on the debt account until the report of the agent, so
/// the settlements show the whole payment before the report as an advance. The transfer has already
/// booked the liability on them, and only the money above the transferred goods is a new one.
pub fn first_event_of_payment(
    ctx: &dyn crate::posting::BoundedReads,
    org: &kernel::Id,
    (counterparty, contract, invoice): (
        &kernel::Id,
        &kernel::Id,
        crate::accounting::settlements::DealKey,
    ),
    before: kernel::MomentBound,
    gross: Amount,
) -> Result<Option<Amount>> {
    let ahead = super::balance_kind::kind_balance(
        ctx,
        org,
        &counterparty.to_string(),
        &contract.to_string(),
        super::Kind643::Consignment,
        before,
    )?;
    if !ahead.is_positive() {
        return Ok(None);
    }
    let mut cover = super::cover::replay(
        ctx,
        org,
        super::OUT,
        crate::typed::Ref::new(*counterparty),
        crate::typed::Ref::new(*contract),
        before,
    )?;
    let was = cover.value();
    cover.pay(invoice, gross);
    Ok(Some((cover.value() - was).max_of(Amount::ZERO)))
}

/// Returns the advance of a contract before `before`: the payments ahead of the supplies
/// ([`super::cover::Cover::advance`]), whose VAT is already on 641. An increase of the price of a
/// supply takes it before it is a new first event (п. 187.1, 192.1 ПКУ).
pub fn first_event_advance(
    ctx: &dyn crate::posting::BoundedReads,
    org: &kernel::Id,
    (counterparty, contract, invoice): (
        &kernel::Id,
        &kernel::Id,
        crate::accounting::settlements::DealKey,
    ),
    before: kernel::MomentBound,
) -> Result<Amount> {
    Ok(super::cover::replay(
        ctx,
        org,
        super::OUT,
        crate::typed::Ref::new(*counterparty),
        crate::typed::Ref::new(*contract),
        before,
    )?
    .advance_of(invoice))
}

/// Returns the part of the buyer's money `gross` (with VAT), credited to the seller's account by a
/// payment agent, that is a new first event (п. 187.1 «а» ПКУ): how much the contract cover, built
/// from the `vat_events` OUT events before `before`, grows when the money the agent held is
/// credited ([`super::cover::Cover::credit`]). A shipment that came first has already settled its
/// goods with the held money, so that part is no new first event. The rest is an advance whose VAT
/// is the liability Дт 643 Кт 641 ([`advance`]) on the date of the crediting.
pub fn first_event_of_credit(
    ctx: &dyn crate::PostingReads,
    org: &kernel::Id,
    (counterparty, contract, invoice): (
        &kernel::Id,
        &kernel::Id,
        crate::accounting::settlements::DealKey,
    ),
    before: kernel::MomentBound,
    gross: Amount,
) -> Result<Amount> {
    let mut cover = super::cover::replay(
        ctx,
        org,
        super::OUT,
        crate::typed::Ref::new(*counterparty),
        crate::typed::Ref::new(*contract),
        before,
    )?;
    let before_cover = cover.value();
    cover.credit(invoice, gross);
    Ok((cover.value() - before_cover)
        .max_of(Amount::ZERO)
        .min_of(gross.max_of(Amount::ZERO)))
}

/// Returns the advance of a contract whose VAT is on the debit of 643 before `before`, for the
/// cases where it may be smaller than the advance of the settlements. It is `Some(advance)` while
/// the money paid for returned goods is the seller's debt and not an advance ([`super::cover`],
/// п. 192.1 ПКУ), or while a payment agent of the seller holds money of the buyer that it has not
/// credited yet ([`super::cover::Cover::hold`]). The settlements show such money as an advance
/// received (681), but no liability was booked on it, so a shipment settled with it books its whole
/// VAT on 641. `None` means there is no such money, and the advance of the settlements is the
/// advance of the first event.
pub fn vat_advance(
    ctx: &dyn crate::posting::BoundedReads,
    org: &kernel::Id,
    (counterparty, contract, invoice): (
        &kernel::Id,
        &kernel::Id,
        crate::accounting::settlements::DealKey,
    ),
    before: kernel::MomentBound,
) -> Result<Option<Amount>> {
    let cover = super::cover::replay(
        ctx,
        org,
        super::OUT,
        crate::typed::Ref::new(*counterparty),
        crate::typed::Ref::new(*contract),
        before,
    )?;
    Ok(cover.reach(invoice))
}

/// Returns the part of a return of goods of `gross` (with VAT) that frees money paid for them (the
/// part of the payments above the remaining shipments, [`super::cover::Cover::give_back`]). If the
/// return is marked [`super::cover::CREDIT_AS_ADVANCE`], this is the advance whose VAT is the new
/// liability Дт 643 Кт 641 on the date of the return (п. 187.1 «а» ПКУ).
pub fn freed_by_return(
    ctx: &dyn crate::PostingReads,
    org: &kernel::Id,
    (counterparty, contract, invoice): (
        &kernel::Id,
        &kernel::Id,
        crate::accounting::settlements::DealKey,
    ),
    before: kernel::MomentBound,
    gross: Amount,
    date: kernel::Date,
) -> Result<Amount> {
    let mut cover = super::cover::replay(
        ctx,
        org,
        super::OUT,
        crate::typed::Ref::new(*counterparty),
        crate::typed::Ref::new(*contract),
        before,
    )?;
    let card = ctx.catalog_item_opt(counterparty)?;
    let refund_first = super::cover::refund_first(card.as_ref().map(|c| &c.data), date)?;
    Ok(cover.give_back(invoice, gross, refund_first))
}

/// Returns the part of a return of goods of `gross` (with VAT) that decreases the first event of
/// the contract (п. 192.1 ПКУ): how much the return lowers the cover
/// ([`super::cover::Cover::value`]). That is the whole return unless the payments stay (a buyer who
/// is not a VAT payer, п. 192.2 ПКУ: the cover drops only with the refund). The VAT of this part
/// waits for the adjustment («зменшення»), and the VAT of the rest is the VAT of an advance again.
pub fn return_decrease(
    ctx: &dyn crate::PostingReads,
    org: &kernel::Id,
    (counterparty, contract, invoice): (
        &kernel::Id,
        &kernel::Id,
        crate::accounting::settlements::DealKey,
    ),
    before: kernel::MomentBound,
    gross: Amount,
    date: kernel::Date,
) -> Result<Amount> {
    let mut cover = super::cover::replay(
        ctx,
        org,
        super::OUT,
        crate::typed::Ref::new(*counterparty),
        crate::typed::Ref::new(*contract),
        before,
    )?;
    let card = ctx.catalog_item_opt(counterparty)?;
    let refund_first = super::cover::refund_first(card.as_ref().map(|c| &c.data), date)?;
    let was = cover.value();
    let _freed = cover.give_back(invoice, gross, refund_first);
    Ok((was - cover.value())
        .max_of(Amount::ZERO)
        .min_of(gross.abs()))
}

/// Returns the part of a refund of `gross` to a buyer that decreases the first event of the
/// contract (п. 192.1 ПКУ), that is, how much the refund lowers the cover
/// ([`super::cover::Cover::pay`]), and whether it takes the whole advance of the cover (for the
/// transition of the VAT of a refunded advance). The money for returned goods, a debt of the
/// seller, goes back first and decreases nothing, because its VAT became «зменшення» with the
/// return.
pub fn refund_decrease(
    ctx: &dyn crate::posting::BoundedReads,
    org: &kernel::Id,
    (counterparty, contract, invoice): (
        &kernel::Id,
        &kernel::Id,
        crate::accounting::settlements::DealKey,
    ),
    before: kernel::MomentBound,
    gross: Amount,
) -> Result<(Amount, bool)> {
    let mut cover = super::cover::replay(
        ctx,
        org,
        super::OUT,
        crate::typed::Ref::new(*counterparty),
        crate::typed::Ref::new(*contract),
        before,
    )?;
    let (was, advance) = (cover.value(), cover.advance_of(invoice));
    cover.pay(invoice, -gross.abs());
    let decrease = (was - cover.value())
        .max_of(Amount::ZERO)
        .min_of(gross.abs());
    Ok((decrease, advance.is_positive() && decrease >= advance))
}

/// Returns the covered VAT of every line of a supply whose amount `total` (contract currency) is
/// offset against an advance by `offset`. The share of the whole VAT ([`share`]) is split over the
/// lines in proportion to their VAT, and the rounding difference goes to the line with the largest
/// VAT.
pub fn covered_by_advance(vats: &[Amount], offset: Amount, total: Amount) -> Vec<Amount> {
    let whole: Amount = vats.iter().copied().sum();
    let covered = share(whole, offset, total);
    let mut out: Vec<Amount> = vats.iter().map(|v| share(covered, *v, whole)).collect();
    let diff = covered - out.iter().copied().sum::<Amount>();
    if !diff.is_zero()
        && let Some((i, _)) = vats.iter().enumerate().max_by_key(|(_, v)| **v)
    {
        out[i] += diff;
    }
    out
}

/// Returns the covered VAT of every line `(rate code, amount with VAT, VAT)` of a supply in
/// hryvnias whose amount `total_cur` (contract currency) is offset against an advance by
/// `offset_cur`. The uncovered rest of the supply is split over the rates in proportion to their
/// amounts, and the VAT of each share is taken by its rate. The tax invoice on the uncovered part
/// of the first event uses the same arithmetic (`mod-vat`, the first event by rate), so the
/// liability on 641 and the tax invoice agree to the kopeck. The rest of the VAT of a rate is
/// covered (Кт 643) and split over the lines of that rate in proportion to their VAT. The offset
/// and the total must be in the same currency, otherwise it is an error.
pub fn covered_by_advance_lines(
    vat_rates: &super::VatRates,
    lines: &[(&str, Amount, Amount)],
    offset_cur: CurAmount,
    total_cur: CurAmount,
) -> Result<Vec<Amount>> {
    let all = offset_cur.checked_cmp(total_cur)?.is_ge();
    if !offset_cur.is_positive() || !total_cur.is_positive() {
        return Ok(vec![Amount::ZERO; lines.len()]);
    }
    if all {
        return Ok(lines.iter().map(|l| l.2).collect());
    }
    let gross: Amount = lines.iter().map(|l| l.1).sum();
    // Computes the uncovered part in hryvnias (the same as in the contract currency for a hryvnia
    // contract).
    let uncovered = share(
        gross,
        total_cur.checked_sub(offset_cur)?.amount(),
        total_cur.amount(),
    );
    Ok(covered_by_advance_rest(vat_rates, lines, uncovered))
}

/// Returns the covered VAT of every line `(rate code, amount with VAT, VAT)` of a supply valued by
/// `valuation` ([`crate::accounting::fx::document_valuation`]), of which an advance of the first
/// event covers the part `offset_cur` (in the currency of the contract). Every supply offset
/// against an advance follows this one rule (a sale of goods and services, a sale of a fixed
/// asset). The covered part closes the VAT of the advance on 643, and the rest is the liability of
/// the supply on 641 at the hryvnias of the valuation: in a hryvnia contract the rest itself, and
/// in a currency the rest of the currency at the rate of the date (the advanced part keeps the
/// hryvnias of the advance; [`covered_by_advance_rest`]).
pub fn covered_by_advance_valued(
    vat_rates: &super::VatRates,
    lines: &[(&str, Amount, Amount)],
    valuation: &crate::accounting::fx::DocumentValuation,
    offset_cur: CurAmount,
) -> Result<Vec<Amount>> {
    let total_cur = valuation.total;
    let all = offset_cur.checked_cmp(total_cur)?.is_ge();
    if !offset_cur.is_positive() || !total_cur.is_positive() {
        return Ok(vec![Amount::ZERO; lines.len()]);
    }
    if all {
        return Ok(lines.iter().map(|l| l.2).collect());
    }
    let rest = total_cur.checked_sub(offset_cur)?;
    let uncovered = match rest.as_uah() {
        Some(uah) => uah,
        None => kernel::FxRate::convert(valuation.rate, rest)?,
    };
    Ok(covered_by_advance_rest(vat_rates, lines, uncovered))
}

/// Like [`covered_by_advance_lines`], but with the uncovered rest of the supply given in hryvnias.
/// Under a foreign-currency contract the advanced part keeps the hryvnias of the advance and the
/// rest is at the rate of the date (П(С)БО 21 п. 5, 7), so the rest is not a share of the hryvnias
/// of the whole document. For example, 600 USD with an advance of 300 USD at 40,00, shipped at
/// 41,00, is 24 300,00 in all. The rest is 300 × 41,00 = 12 300,00: its VAT of 2 050,00 goes on
/// 641, and the VAT of the advance, 2 000,00, is closed on 643. Taking 24 300 × ½ = 12 150,00
/// instead would give 2 025,00 / 2 025,00: 25,00 left on 643 and 25,00 short of the tax invoice of
/// the first event. `uncovered` is at most the gross of the lines.
pub fn covered_by_advance_rest(
    vat_rates: &super::VatRates,
    lines: &[(&str, Amount, Amount)],
    uncovered: Amount,
) -> Vec<Amount> {
    let gross: Amount = lines.iter().map(|l| l.1).sum();
    let uncovered = uncovered.max_of(Amount::ZERO).min_of(gross);
    let mut rates: std::collections::BTreeMap<&str, (Amount, Amount)> = Default::default();
    for (rate, g, v) in lines {
        let e = rates.entry(*rate).or_default();
        e.0 += *g;
        e.1 += *v;
    }
    let weights: Vec<kernel::Decimal> = rates.values().map(|(g, _)| g.decimal()).collect();
    let shares = Amount::allocate(uncovered, &weights).unwrap_or_else(|_| vec![uncovered]);
    let mut covered_by_rate: std::collections::BTreeMap<&str, Amount> = Default::default();
    for ((rate, (_, vat)), part) in rates.iter().zip(shares) {
        let rest = super::math::in_gross(vat_rates, part, rate).min_of(*vat);
        covered_by_rate.insert(*rate, (*vat - rest).max_of(Amount::ZERO));
    }
    let mut out = vec![Amount::ZERO; lines.len()];
    for (rate, covered) in covered_by_rate {
        let idx: Vec<usize> = (0..lines.len()).filter(|i| lines[*i].0 == rate).collect();
        let vats: Vec<Amount> = idx.iter().map(|i| lines[*i].2).collect();
        let whole: Amount = vats.iter().copied().sum();
        let mut parts: Vec<Amount> = vats.iter().map(|v| share(covered, *v, whole)).collect();
        let diff = covered - parts.iter().copied().sum::<Amount>();
        if !diff.is_zero()
            && let Some((j, _)) = vats.iter().enumerate().max_by_key(|(_, v)| **v)
        {
            parts[j] += diff;
        }
        for (k, i) in idx.into_iter().enumerate() {
            out[i] = parts[k];
        }
    }
    out
}

/// Returns the VAT of the rest of a supply above the advance it offsets, as the tax invoice on that
/// rest states it: the uncovered amount is split over the rates in proportion to their amounts, and
/// the VAT of each share is taken by its rate ([`covered_by_advance_lines`] covers the rest of the
/// VAT).
pub fn invoice_rest_vat(
    vat_rates: &super::VatRates,
    lines: &[(&str, Amount, Amount)],
    offset_cur: CurAmount,
    total_cur: CurAmount,
) -> Result<Amount> {
    if !total_cur.is_positive() || offset_cur.checked_cmp(total_cur)?.is_ge() {
        return Ok(Amount::ZERO);
    }
    let whole: Amount = lines.iter().map(|l| l.2).sum();
    let covered: Amount = covered_by_advance_lines(vat_rates, lines, offset_cur, total_cur)?
        .into_iter()
        .sum();
    Ok(whole - covered)
}

/// Returns the most by which the VAT of a contract's advances may differ from the share of a supply
/// that takes them whole and still count as the rounding of their tax invoices: a kopeck per rate
/// among the supply lines ([`AdvanceVat::close_from`]). A larger difference is not rounding.
fn rounding_kopecks(lines: &[(&str, Amount, Amount)]) -> Amount {
    let mut rates: Vec<&str> = lines.iter().map(|l| l.0).collect();
    rates.sort_unstable();
    rates.dedup();
    rates.iter().map(|_| Amount::from_scaled(1)).sum()
}

/// Returns whether the VAT of the advance is that of the single rate shared by all the lines of the
/// supply: the taxed rate nearest to it, however many tax invoices of the advances have added their
/// rounding kopecks to it (four advances of 6 000,03 have a VAT of 4 × 1 000,01 = 4 000,04, while
/// the share of the supply is 24 000,12 / 6 = 4 000,02). The advance taken whole then leaves
/// nothing on 643 (Інструкція № 291, субрахунок 643; «аванс = 0 ⇒ 643 = 0»). An advance at another
/// rate (20 % paid, 7 % shipped) waits on 643 for the calculation of adjustment of the tax invoice
/// of the advance.
fn advance_at_the_rate_of(
    vat_rates: &super::VatRates,
    balance: &AdvanceVatBalance,
    lines: &[(&str, Amount, Amount)],
) -> bool {
    use super::VatRate;
    let Some(rate) = lines
        .first()
        .and_then(|l| VatRate::parse(l.0))
        .filter(|r| r.is_taxed() && lines.iter().all(|l| l.0 == r.code()))
    else {
        return false;
    };
    let gross = kernel::GrossAmount::from_amount(balance.advance);
    let off = |r: VatRate| (vat_rates.in_gross(r, gross).vat() - balance.vat).abs();
    let own = off(rate);
    [VatRate::Twenty, VatRate::Fourteen, VatRate::Seven]
        .into_iter()
        .filter(|r| *r != rate)
        .all(|r| own < off(r))
}

/// The VAT of a contract's advance as the settlements hold it just before a supply, and the advance
/// itself in the currency of the contract. The VAT is what lies on 643 «ПДВ авансу» for the
/// advance: the VAT of the advances received less what earlier supplies closed
/// (`settlements.vatAmount` of the advance). Built only from the contract's settlement balance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AdvanceVatBalance {
    vat: Amount,
    advance: Amount,
}

impl AdvanceVatBalance {
    /// Takes the advance `advance` and its VAT `vat` (positive) that a supply takes (from the
    /// first-event keys it reaches, `settlements::KeyedBalances::reached_advance`).
    pub fn new(vat: Amount, advance: Amount) -> Self {
        AdvanceVatBalance { vat, advance }
    }
}

impl AdvanceVatBalance {
    /// Takes the VAT of the advance from the balance of the settlements of a contract (a customer's
    /// advance is a negative balance with a negative VAT).
    pub fn of(balance: &crate::accounting::settlements::Balance) -> Self {
        AdvanceVatBalance {
            vat: (-balance.vat).max_of(Amount::ZERO),
            advance: balance.advance(),
        }
    }

    /// The VAT of the advance is unknown, so a supply closes its share
    /// ([`covered_by_advance_lines`]). This is the case for a foreign-currency contract, whose
    /// advance in the register is in hryvnias at the rates of the advances.
    pub fn unknown() -> Self {
        AdvanceVatBalance {
            vat: Amount::ZERO,
            advance: Amount::ZERO,
        }
    }

    pub fn vat(self) -> Amount {
        self.vat
    }
}

/// The VAT that a supply closes on 643 against its revenue («закриває залишком»). `covered` is
/// closed by its lines. `excess` is the VAT of the advance above the VAT of the supply: a supply
/// that takes the whole advance closes all of 643, and the excess goes to other expenses.
/// `rounding` is the VAT of the tax invoice on the rest of the supply less the VAT of the supply
/// booked on 641. These are the rounding kopecks of the tax invoices of the advances and of the
/// rest, since the liabilities are those of the tax invoices (п. 201.10 ПКУ).
///
/// `rate_change` is the VAT of the advance at a rate other than that of the goods the supply takes
/// it with ([`super::advance_lots::rate_change_vat`]). A positive value (20 % paid, 7 % shipped)
/// moves from «ПДВ авансу» to «Зменшення, що чекає реєстрації РК» (Дт 643 Кт 643) until the buyer
/// registers the calculation of adjustment with the code 104 (a provisional decision). A negative
/// value (7 % paid, 20 % shipped) is VAT of the supply above the advance: `covered` leaves it to
/// 641 (Дт 70х Кт 641), and the adjustment that the seller registers books nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdvanceVat {
    pub covered: Vec<Amount>,
    pub excess: Amount,
    pub rounding: Amount,
    pub rate_change: Amount,
}

impl AdvanceVat {
    /// Returns the VAT that a supply of `lines` (`(rate code, amount with VAT in hryvnias, VAT)`),
    /// valued by `valuation`, closes when it offsets `offset_cur` of the advance whose VAT is
    /// `balance`. If it takes the whole advance, it closes the whole VAT of the advance, that is,
    /// what lies on 643, never a share of the supply's own VAT (Інструкція № 291, субрахунок 643:
    /// the VAT «виходячи із суми одержаних авансів»; after the advance is offset in full nothing
    /// stays there). Otherwise it closes the share of the advance. Every supply offset against an
    /// advance follows this one rule ([`covered_by_advance_valued`]: in a currency the rest is at
    /// the rate of the date).
    ///
    /// For example, advances of 15 000,04 and 15 000,04 (ПДВ 2 500,01 and 2 500,01) and a shipment
    /// of 60 000,00 / 10 000,00 give Дт 703 Кт 643 5 000,02 (all the VAT of the advances) and Дт
    /// 703 Кт 641 4 999,98. The tax invoice on the rest, 29 999,92, has a VAT of 4 999,99 on its
    /// base of 24 999,93, so `rounding` is 0,01 (Дт 949 Кт 641).
    pub fn close_from(
        balance: &AdvanceVatBalance,
        vat_rates: &super::VatRates,
        lines: &[(&str, Amount, Amount)],
        valuation: &crate::accounting::fx::DocumentValuation,
        offset_cur: CurAmount,
        rate_change: Amount,
    ) -> Result<AdvanceVat> {
        let total_cur = valuation.total;
        let mut partial = AdvanceVat {
            covered: covered_by_advance_valued(vat_rates, lines, valuation, offset_cur)?,
            excess: Amount::ZERO,
            rounding: Amount::ZERO,
            rate_change: Amount::ZERO,
        };
        // For an advance at another rate, the lines close the VAT of their own rates. Extra VAT of
        // the advance waits for the adjustment; if there is less, the rest of the lines goes to
        // 641.
        if !rate_change.is_zero() {
            if rate_change.is_negative() {
                let short = (-rate_change).min_of(partial.covered.iter().copied().sum());
                let whole: Amount = partial.covered.iter().copied().sum();
                let cut: Vec<Amount> = partial
                    .covered
                    .iter()
                    .map(|c| share(short, *c, whole))
                    .collect();
                let diff = short - cut.iter().copied().sum::<Amount>();
                for (c, x) in partial.covered.iter_mut().zip(&cut) {
                    *c -= *x;
                }
                if !diff.is_zero()
                    && let Some(i) = (0..partial.covered.len()).max_by_key(|i| partial.covered[*i])
                {
                    partial.covered[i] -= diff;
                }
            }
            partial.rate_change = rate_change.max_of(Amount::ZERO);
            return Ok(partial);
        }
        // The advance of the balance is known only for a hryvnia contract (`AdvanceVatBalance`).
        let full = offset_cur.is_positive()
            && balance.vat.is_positive()
            && offset_cur.amount() >= balance.advance;
        // Here the remainder differs from the share only by the rounding kopecks of the tax
        // invoices of the advances. A larger difference is not rounding: the goods shipped bear a
        // rate other than that of the advance (20 % paid, 7 % shipped), so it waits on 643 for the
        // calculation of adjustment of the tax invoice of the advance and never goes to other
        // expenses.
        let shared: Amount = partial.covered.iter().copied().sum();
        if !full
            || ((balance.vat - shared).abs() > rounding_kopecks(lines)
                && !advance_at_the_rate_of(vat_rates, balance, lines))
        {
            return Ok(partial);
        }
        let vats: Vec<Amount> = lines.iter().map(|l| l.2).collect();
        let whole: Amount = vats.iter().copied().sum();
        let covered_total = balance.vat.min_of(whole);
        let mut covered: Vec<Amount> = vats
            .iter()
            .map(|v| share(covered_total, *v, whole))
            .collect();
        let diff = covered_total - covered.iter().copied().sum::<Amount>();
        if !diff.is_zero()
            && let Some((i, _)) = vats.iter().enumerate().max_by_key(|(_, v)| **v)
        {
            covered[i] += diff;
        }
        let booked_rest = whole - covered_total;
        let invoice_rest = invoice_rest_vat(vat_rates, lines, offset_cur, total_cur)?;
        Ok(AdvanceVat {
            covered,
            excess: balance.vat - covered_total,
            rounding: invoice_rest - booked_rest,
            rate_change: Amount::ZERO,
        })
    }

    /// Returns the entries for the kopecks: the VAT of the advance above the VAT of the supply (Дт
    /// 949 Кт 643), and the VAT of the tax invoice on the rest above the VAT booked (Дт 949 Кт 641)
    /// or below it (Дт 641 Кт 719). `advance_subs` is the analytics of 643 for the contract;
    /// `expense` and `income` are the items «Інші витрати» and «Інші доходи».
    pub fn kopeck_entries(
        &self,
        advance_subs: &[String],
        tax: Option<&str>,
        expense: &str,
        income: &str,
        content: &str,
    ) -> Vec<GlEntry> {
        let other_expenses = acc::OTHER_OPERATING_EXPENSE_ITEMS.code();
        let other_income = acc::OTHER_OPERATING_INCOME_ITEMS.code();
        let mut out = Vec::new();
        if self.excess.is_positive() {
            out.push(
                GlEntry::between(
                    crate::typed::Account::stored(other_expenses),
                    crate::acc::TAX_LIABILITIES.account(),
                    self.excess,
                )
                .dr_subs([expense])
                .cr_subs(advance_subs.iter())
                .content(content.to_string()),
            );
        }
        if self.rounding.is_positive() {
            // Дт 949 Кт 641 (ПДВ): the account of the liabilities with the tax as its subconto
            out.push(on_taxes(
                GlEntry::between(
                    crate::typed::Account::stored(other_expenses),
                    crate::acc::TAX_LIABILITIES.account(),
                    self.rounding,
                )
                .dr_subs([expense])
                .content(content.to_string()),
                tax,
            ));
        } else if self.rounding.is_negative() {
            let mut e = GlEntry::between(
                crate::acc::TAXES.account(),
                crate::typed::Account::stored(other_income),
                -self.rounding,
            )
            .cr_subs([income])
            .content(content.to_string());
            e.dr_sub = [tax.map(str::to_string), None, None];
            out.push(e);
        }
        out
    }
}

/// Returns whether a tax document (a tax invoice, an increasing adjustment) books the liability
/// itself, which is the case only under [`Scheme::TaxInvoice`]. Under [`Scheme::FirstEvent`]
/// neither a document created from the document of the event nor one keyed in by hand books
/// anything. Otherwise a tax invoice keyed in by hand that equals a shipment would double the
/// liability on 641 (350,00 in the return against 550,00 in the ledger). A liability without a
/// document of the event is the accountant's manual operation.
pub fn invoice_books_liability(_has_event_document: bool) -> bool {
    SCHEME == Scheme::TaxInvoice
}

/// Returns whether the liability that a recipient charges on the services of a nonresident (a tax
/// invoice of type 14, п. 208.2 ПКУ) is booked Дт 644 Кт 641 on the date of the invoice. The tax
/// credit it gives is unconfirmed until the registration (п. 198.6 ПКУ: the debit of 644, two-sided
/// per contract), and the registration books Дт 641 Кт 644 (п. 198.2). The scheme «через податкову
/// накладну» passes it through 643 (Дт 643 Кт 641, then Дт 644 Кт 643 and Дт 641 Кт 644 on the
/// registration).
pub fn reverse_charge_on_644() -> bool {
    SCHEME == Scheme::FirstEvent
}

/// Whether liabilities waiting for their tax invoice sit on the credit of 643 (the compensating
/// liabilities before the consolidated tax invoice of type 08): only under
/// [`Scheme::TaxInvoice`].
pub fn pending_on_643() -> bool {
    SCHEME == Scheme::TaxInvoice
}

/// Returns whether an entry of a document is one of the VAT entries of this file (Кт 643, Дт 643 Кт
/// 641, Кт 641 against a revenue, the kopecks of [`AdvanceVat::kopeck_entries`] Дт 949 Кт 641 and
/// Дт 641 Кт 719). The settlement split rebuilds them together with the advance entries of the
/// document. The kopecks follow the advance that the supply offsets, as its VAT on 643 does, so an
/// advance entered after the supply with an earlier date gives the entries of a repost by dates
/// (scenario `vat/advance-vat-kopeck-backdated-advance-rebuilds-shipment`). Payments of the tax (Дт
/// 641 Кт 311) and the tax credit (Дт 641 Кт 644) are not among them. A Дт 949 Кт 641 written by a
/// calculator (п. 198.5 ПКУ) has the source of the calculator, not of the document, and the split
/// keeps it as it is. The document's own Дт 949 Кт 641 of the same shape that is not a kopeck (the
/// minimum base of a sale of a non-current asset, п. 188.1 ПКУ, `mod-assets` `min_base`) is rebuilt
/// with the rest from the new posting, which gives it unchanged, as a repost does.
pub fn is_liability_entry(e: &GlEntry) -> bool {
    let under = |acc: &str, group: &str| acc == group || acc.starts_with(group);
    under(&e.cr, ADVANCE_VAT)
        || (under(&e.dr, ADVANCE_VAT) && under(&e.cr, TAXES))
        || (under(&e.cr, TAXES)
            && (under(&e.dr, crate::acc::SALES_REVENUE.code())
                || under(&e.dr, crate::acc::OTHER_OPERATING_INCOME.code())))
        || is_kopeck_entry(e)
}

/// Returns whether an entry has the shape of a kopeck of rounding that
/// [`AdvanceVat::kopeck_entries`] books on 641: Дт 949 Кт 641 or Дт 641 Кт 719 (its Дт 949 Кт 643
/// is a credit of 643). It checks the shape, not the origin: the minimum base of
/// [`is_liability_entry`] has it too.
fn is_kopeck_entry(e: &GlEntry) -> bool {
    let (expense, income) = (
        acc::OTHER_OPERATING_EXPENSE_ITEMS.code(),
        acc::OTHER_OPERATING_INCOME_ITEMS.code(),
    );
    (e.dr == expense && e.cr == TAXES) || (e.dr == TAXES && e.cr == income)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(s: &str) -> Amount {
        s.parse().unwrap()
    }

    fn rates() -> super::super::VatRates {
        crate::accounting::testing::vat_rates_on(kernel::date!(2026, 1, 1))
    }

    /// The example: advance 6 000,00, shipment 18 000,00 at 20 %.
    #[test]
    fn the_worked_example() {
        // The VAT of the advance: 6 000 × 20 / 120 = 1 000,00.
        assert_eq!(share(a("3000"), a("6000"), a("18000")), a("1000"));
        let shipment = GlEntry::new(
            acc::REVENUE_GOODS.code(),
            acc::TAX_LIABILITIES.code(),
            a("3000"),
        )
        .cr_subs(["cp", "contract"]);
        let entries = supply(shipment, a("1000"), Some("vat"));
        assert_eq!(entries.len(), 2);
        assert_eq!(
            (
                entries[0].dr.as_str(),
                entries[0].cr.as_str(),
                entries[0].amount
            ),
            ("702", "643", a("1000"))
        );
        assert_eq!(
            (
                entries[1].dr.as_str(),
                entries[1].cr.as_str(),
                entries[1].amount
            ),
            ("702", "641", a("2000"))
        );
        assert_eq!(entries[1].cr_sub[0].as_deref(), Some("vat"));
        let adv = advance(["cp", "contract"], a("1000"), Some("vat"), "Аванс".into()).unwrap();
        assert_eq!((adv.dr.as_str(), adv.cr.as_str()), ("643", "641"));
        assert!(is_liability_entry(&adv) && is_liability_entry(&entries[0]));
        assert!(is_liability_entry(&entries[1]));
        assert!(!is_liability_entry(&GlEntry::new(
            acc::TAXES.code(),
            acc::BANK_UAH.code(),
            a("1")
        )));
        assert!(!is_liability_entry(&GlEntry::new(
            acc::TAXES.code(),
            acc::TAX_CREDIT.code(),
            a("1")
        )));
    }

    #[test]
    fn covered_vat_by_rates_follows_the_tax_invoice() {
        // The example: 18 000 at 20 % with an advance of 6 000 leaves 12 000 uncovered, with a VAT
        // of 12 000 × 20 / 120 = 2 000,00, so 3 000 − 2 000 = 1 000,00 is covered.
        let out = covered_by_advance_lines(
            &rates(),
            &[("20", a("18000"), a("3000"))],
            CurAmount::uah(a("6000")),
            CurAmount::uah(a("18000")),
        )
        .unwrap();
        assert_eq!(out, vec![a("1000")]);
        // A shrunk case from proptest: a payment of 241,43 and a sale of 4 × 47,05 + 116,49 =
        // 304,69 at 20 %. The VAT of the lines is 31,37 + 19,42 = 50,79. The uncovered part is
        // 304,69 − 241,43 = 63,26, with a VAT of 63,26 × 20 / 120 = 10,54 (the tax invoice on the
        // shipment), so 50,79 − 10,54 is covered.
        let out = covered_by_advance_lines(
            &rates(),
            &[
                ("20", a("188.20"), a("31.37")),
                ("20", a("116.49"), a("19.42")),
            ],
            CurAmount::uah(a("241.43")),
            CurAmount::uah(a("304.69")),
        )
        .unwrap();
        assert_eq!(out.iter().copied().sum::<Amount>(), a("40.25"));
        // Two rates: 1 200 at 20 % (VAT 200) and 1 070 at 7 % (VAT 70), with an advance of 1 135.
        // The uncovered 1 135 is split 1 200 / 2 270 into 600,00 at 20 % (VAT 100,00) and 535,00 at
        // 7 % (35,00).
        let out = covered_by_advance_lines(
            &rates(),
            &[("20", a("1200"), a("200")), ("7", a("1070"), a("70"))],
            CurAmount::uah(a("1135")),
            CurAmount::uah(a("2270")),
        )
        .unwrap();
        assert_eq!(out, vec![a("100"), a("35")]);
        // The advance part of a payment: of 1 927,09 with VAT 321,18, 1 251,03 is an advance. Its
        // VAT is 1 251,03 × 20 / 120 = 208,505, rounded to 208,51 (the tax invoice on the advance),
        // not 321,18 × 1 251,03 / 1 927,09 = 208,50.
        assert_eq!(
            advance_part_vat(&rates(), a("321.18"), a("1251.03"), a("1927.09"), "20"),
            a("208.51")
        );
        assert_eq!(
            advance_part_vat(&rates(), a("200"), a("1200"), a("1200"), "20"),
            a("200")
        );
    }

    #[test]
    fn covered_vat_by_lines() {
        // 1 000,00 of 3 000,00 covered: lines 2 000 and 1 000 → 666,67 and 333,33
        let out = covered_by_advance(&[a("2000"), a("1000")], a("6000"), a("18000"));
        assert_eq!(out, vec![a("666.67"), a("333.33")]);
        assert_eq!(
            covered_by_advance(&[a("100")], a("0"), a("600")),
            vec![a("0")]
        );
        assert_eq!(
            covered_by_advance(&[a("100")], a("900"), a("600")),
            vec![a("100")]
        );
        // A shipment fully covered: only Кт 643.
        let e = supply(
            GlEntry::new(
                acc::REVENUE_GOODS.code(),
                acc::TAX_LIABILITIES.code(),
                a("100"),
            ),
            a("100"),
            Some("vat"),
        );
        assert_eq!(e.len(), 1);
        assert_eq!(e[0].cr, "643");
        // A zero VAT keeps one entry (the caller decides whether to write it).
        assert_eq!(
            supply(
                GlEntry::new(
                    acc::REVENUE_GOODS.code(),
                    acc::TAX_LIABILITIES.code(),
                    a("0")
                ),
                a("0"),
                None
            )
            .len(),
            1
        );
    }

    /// A supply in hryvnias valued without an advance taken into account.
    fn uah(total: Amount) -> crate::accounting::fx::DocumentValuation {
        crate::accounting::fx::DocumentValuation::at_rate(
            kernel::CurAmount::uah(total),
            &kernel::FxRate::uah(),
        )
        .unwrap()
    }

    #[test]
    fn many_advances_of_the_rate_of_the_supply_leave_nothing_on_643() {
        // Four advances of 6 000,03 (ПДВ 1 000,005 → 1 000,01 each) give 4 000,04 against a share
        // of 24 000,12 / 6 = 4 000,02. That is more than a kopeck per rate, but it is rounding, not
        // another rate.
        let balance = AdvanceVatBalance {
            vat: a("4000.04"),
            advance: a("24000.12"),
        };
        let lines = [("20", a("30000"), a("5000"))];
        let c = AdvanceVat::close_from(
            &balance,
            &rates(),
            &lines,
            &uah(a("30000")),
            CurAmount::uah(a("24000.12")),
            Amount::ZERO,
        )
        .unwrap();
        assert_eq!(c.covered, vec![a("4000.04")]);
        assert_eq!(c.excess, Amount::ZERO);
        // ПН на решту 5 999,88 / 999,98; у 641 від реалізації 5 000,00 − 4 000,04 = 999,96
        assert_eq!(c.rounding, a("0.02"));
    }

    proptest::proptest! {
        /// «Аванс = 0 ⇒ 643 = 0»: a supply at the rate of its advances that takes them whole must
        /// close the whole VAT of the advances, however many there are and however they were
        /// rounded.
        #[test]
        fn a_supply_taking_the_advances_of_its_rate_closes_643(
            advances in proptest::collection::vec(1i64..5_000_000, 1..30),
            extra in 0i64..5_000_000,
            rate in proptest::sample::select(vec!["20", "7", "14"]),
        ) {
            let rates = rates();
            let r = super::super::VatRate::parse(rate).unwrap();
            let vat_of = |kop: i64| {
                rates
                    .in_gross(r, kernel::GrossAmount::from_amount(Amount::from_scaled(kop)))
                    .vat()
            };
            let advance: i64 = advances.iter().sum();
            let balance = AdvanceVatBalance {
                vat: advances.iter().map(|k| vat_of(*k)).sum(),
                advance: Amount::from_scaled(advance),
            };
            let total = Amount::from_scaled(advance + extra);
            let lines = [(rate, total, vat_of(advance + extra))];
            let c = AdvanceVat::close_from(&balance, &rates, &lines, &uah(total), CurAmount::uah(balance.advance), Amount::ZERO).unwrap();
            let closed: Amount = c.covered.iter().copied().sum::<Amount>() + c.excess;
            proptest::prop_assert_eq!(closed, balance.vat);
        }
    }

    #[test]
    fn a_supply_that_takes_the_whole_advance_closes_it_by_the_remainder() {
        // Аванси 15 000,04 × 2 (ПДВ 2 500,01 × 2), реалізація 60 000,00 / 10 000,00
        let balance = AdvanceVatBalance {
            vat: a("5000.02"),
            advance: a("30000.08"),
        };
        let lines = [("20", a("60000"), a("10000"))];
        let c = AdvanceVat::close_from(
            &balance,
            &rates(),
            &lines,
            &uah(a("60000")),
            CurAmount::uah(a("30000.08")),
            Amount::ZERO,
        )
        .unwrap();
        assert_eq!(c.covered, vec![a("5000.02")]);
        assert_eq!(c.excess, Amount::ZERO);
        // The tax invoice on the rest, 29 999,92, has a VAT of 4 999,99; 641 gets 10 000,00 −
        // 5 000,02 = 4 999,98.
        assert_eq!(c.rounding, a("0.01"));
        // A part of the advance closes its share, with no kopecks.
        let part = AdvanceVat::close_from(
            &balance,
            &rates(),
            &lines,
            &uah(a("60000")),
            CurAmount::uah(a("20000")),
            Amount::ZERO,
        )
        .unwrap();
        assert_eq!((part.excess, part.rounding), (Amount::ZERO, Amount::ZERO));
        // An advance at 20 % and goods at 7 %: the difference 1 000,00 − 420,00 is not rounding and
        // stays on 643.
        let other = AdvanceVatBalance {
            vat: a("1000"),
            advance: a("6000"),
        };
        let seven = [("7", a("6420"), a("420"))];
        let c = AdvanceVat::close_from(
            &other,
            &rates(),
            &seven,
            &uah(a("6420")),
            CurAmount::uah(a("6000")),
            Amount::ZERO,
        )
        .unwrap();
        assert_eq!((c.excess, c.rounding), (Amount::ZERO, Amount::ZERO));
    }
}
