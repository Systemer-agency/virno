//! The right to the goods for an advance we paid a supplier, assigned to a new buyer
//! ([`super::AssignmentRole::AdvanceAssignor`]): the compensating liabilities of пп. «а» п. 198.5
//! ПКУ on the tax credit of that advance.
//!
//! **Basis.** The original buyer keeps the tax credit of the supplier's tax invoice on the advance
//! (no adjustment, as none of the grounds of п. 192.1 ПКУ applies). But the credit loses its link
//! to a use of the goods in the buyer's own business: the purchase paid for is used in an
//! assignment of a claim, which is not an object of VAT (пп. 196.1.5). So the liabilities of
//! пп. «а» п. 198.5 ПКУ compensate the credit: Дт 644 «постачальник» Кт 641, the event
//! `NOT_OBJECT_USE` of `vat_events` and the consolidated tax invoice of type 08, code 1, on the
//! last day of the month, which «Сформувати ПН» of `mod-vat` draws up (Порядок № 1307 п. 8, 11).
//! The position of the tax service agrees (ЗІР 101.13 № 44055, 101.15 № 41571; not a norm).
//!
//! **The condition: the right to the credit** (п. 198.5 ПКУ compensates the credit). Only the VAT
//! of the advance that is in the tax credit is compensated: the credit balance of 644 of the
//! supplier's contract (Дт 641 Кт 644 of its registered tax invoice on the advance, п. 198.6 ПКУ).
//! Without a registered tax invoice there is nothing to compensate. A tax invoice registered after
//! the assignment gives the credit in its own period, and the liabilities follow it there (as with
//! the goods of a conditional supply, `engine::vat::conditional`): once reposted after the
//! registration, the document reads the credits of the contract dated after it and books their
//! share at the end of their day ([`waiting_warning`] says so). An assigned part of the advance
//! takes the same part of its purchase price as the base, with the VAT it bears ([`assigned`]; if
//! the credit is for only a part of the advance, that credit × `amount / advance`).
//!
//! **Base** (п. 189.1 ПКУ: the purchase price): the VAT of the advance at its rate, with the rates
//! of the advance as its first event knows them (`engine::vat::payment::advance_lines`). For a part
//! fully in the credit the base is its gross less its VAT (5 000,00 of 6 000,00), otherwise its VAT
//! over the rate.

use engine::acc;
use engine::gl::EntryQuery;
use engine::prelude::*;
use engine::settlements::{Deal, Side};
use engine::vat::conditional::Use;
use engine::vat::payment::{PaymentQuery, RatePart, advance_lines, vat_by_rates};
use engine::vat::{self, VatEvent, VatRates};

use crate::documents::codes::CLAIM_ASSIGNMENT;

/// The tax credit on the advance to `supplier` held just before the document: the credit balance of
/// 644 of the supplier's contract, not below zero.
pub(super) fn credit_held(ctx: &PostingCtx<'_>, supplier: &Deal) -> Result<Amount> {
    let held = ctx.account_net(
        &AccountQuery::new(acc::TAX_CREDIT.code())
            .sub(0, supplier.counterparty)
            .sub(1, supplier.contract),
    )?;
    Ok((-held).max_of(Amount::ZERO))
}

/// The tax credit on the advance to `supplier` that arises after the document `doc` (a tax invoice
/// registered later, п. 198.6 ПКУ). Per date, it is the net of the entries 641 ↔ 644 of the
/// contract dated after the document and made by the documents that recognize a credit on it (Дт
/// 641 Кт 644: the incoming tax invoices, counted with their own reversals to a later first event).
/// Only the dates where the credit grows above what the earlier dates gave are returned.
pub(super) fn credit_later(
    ctx: &PostingCtx<'_>,
    doc: &Document,
    supplier: &Deal,
) -> Result<Vec<(Date, Amount)>> {
    let entries = ctx.gl_entries(&EntryQuery {
        org: Some(doc.org),
        from: Some(doc.date),
        account: Some(acc::TAX_CREDIT.code().to_string()),
        sub_filter: [
            Some(supplier.counterparty.to_string()),
            Some(supplier.contract.to_string()),
            None,
        ],
        ..Default::default()
    })?;
    let after = |e: &engine::gl::StoredGlEntry| e.moment > doc.moment() && e.recorder_id != doc.id;
    let credit = acc::TAX_CREDIT.code();
    let taxes = acc::TAXES.code();
    // Takes only the tax invoices on the advance itself, drawn up by the supplier no later than the
    // assignment (its first event, п. 201.10 ПКУ), not those of a later purchase or a new advance
    // of the same contract.
    let port = ctx.port::<dyn engine::ports::PurchaseTaxInvoices>();
    // A registration that charged the liabilities of this assignment itself (the assignment was in
    // the locked period then) has already compensated its credit.
    let charged: Vec<Id> = charged_by_registrations(ctx, doc)?
        .into_iter()
        .map(|(id, _)| id)
        .collect();
    let mut recognizing: Vec<Id> = Vec::new();
    for e in entries
        .iter()
        .filter(|e| after(e) && e.entry.dr == taxes && e.entry.cr == credit)
    {
        if recognizing.contains(&e.recorder_id) || charged.contains(&e.recorder_id) {
            continue;
        }
        let on_advance = match port {
            Some(p) => p
                .supplier_date(ctx, &e.recorder_id)?
                .is_some_and(|d| d <= doc.date),
            None => false,
        };
        if on_advance {
            recognizing.push(e.recorder_id);
        }
    }
    let mut by_date: Vec<(Date, Amount)> = Vec::new();
    for e in entries
        .iter()
        .filter(|e| after(e) && recognizing.contains(&e.recorder_id))
    {
        let signed = if e.entry.dr == taxes && e.entry.cr == credit {
            e.entry.amount
        } else if e.entry.dr == credit && e.entry.cr == taxes {
            -e.entry.amount
        } else {
            continue;
        };
        match by_date.iter_mut().find(|(d, _)| *d == e.moment.date) {
            Some((_, sum)) => *sum += signed,
            None => by_date.push((e.moment.date, signed)),
        }
    }
    by_date.sort_by_key(|(d, _)| *d);
    Ok(grown(&by_date))
}

/// The registrations (incoming tax invoices) that charged the liabilities of the assignment `doc`
/// themselves, with the VAT each charged: the events `NOT_OBJECT_USE` naming it
/// ([`engine::ports::ASSIGNMENT_ATTR`]).
pub(super) fn charged_by_registrations(
    ctx: &dyn PostingReads,
    doc: &Document,
) -> Result<Vec<(Id, Amount)>> {
    let mut out: Vec<(Id, Amount)> = Vec::new();
    for m in ctx.movements(
        &MovementQuery::new(vat::VAT_EVENTS, doc.org)
            .filter(
                DimFilter::new()
                    .eq("direction", vat::OUT)
                    .eq("event", Use::NotObject.event().code()),
            )
            .after(MomentBound::start_of_day(doc.date)),
    )? {
        let names = m
            .attrs_as::<engine::vat::attrs::VatEventAttrs>()?
            .assignment
            == Some(doc.id);
        if !names || m.recorder_id == doc.id {
            continue;
        }
        let vat = m.row.amount(
            engine::accounting::registers::vat_events::VatEventRecord::F
                .vat_amount
                .name(),
        )?;
        let vat = if m.sign < 0 { -vat } else { vat };
        match out.iter_mut().find(|(r, _)| *r == m.recorder_id) {
            Some((_, v)) => *v += vat,
            None => out.push((m.recorder_id, vat)),
        }
    }
    Ok(out)
}

/// What the posted assignment `doc` of the advance to `supplier` owes on `credit`, the later credit
/// of a registration ([`engine::ports::AssignedAdvances`]). It is the assignment's share of that
/// credit (`credit × amount / advance`, as on a repost), but no more than the VAT of the part
/// assigned less what the assignment and the other registrations charged. The result is split by
/// rate, using the rates on the registration date. It is nothing if the assignment itself already
/// charged the credit of that date (it was reposted after the registration).
pub(super) fn owed(
    ctx: &dyn PostingReads,
    doc: &Document,
    supplier: &Deal,
    amount: Amount,
    credit: &engine::ports::AdvanceCredit,
) -> Result<Vec<(String, Amount, Amount)>> {
    let own: Vec<engine::gl::StoredGlEntry> = ctx.gl_entries(&EntryQuery {
        org: Some(doc.org),
        recorder: Some(doc.id),
        dr: Some(acc::TAX_CREDIT.code().to_string()),
        cr: Some(acc::TAXES.code().to_string()),
        ..Default::default()
    })?;
    if own
        .iter()
        .any(|e| e.moment.date == credit.registered && e.moment > doc.moment())
    {
        return Ok(Vec::new());
    }
    let by_others: Amount = charged_by_registrations(ctx, doc)?
        .iter()
        .filter(|(r, _)| *r != credit.invoice)
        .map(|(_, v)| *v)
        .sum();
    let charged: Amount = own.iter().map(|e| e.entry.amount).sum::<Amount>() + by_others;
    let left = (part_vat(ctx, doc, supplier, amount)? - charged).max_of(Amount::ZERO);
    let balance = ctx.balance_total_excluding(
        engine::settlements::REGISTER,
        &doc.org,
        MomentBound::Before(doc.moment()),
        &engine::settlements::filter(
            supplier.counterparty,
            supplier.contract,
            engine::settlements::Side::Supplier,
        ),
        &Exclude::recorder(doc.id),
    )?;
    let r = engine::settlements::SettlementRecord::F;
    // The advance in hryvnias (a negative balance of the register).
    let advance = (-balance.amount(r.amount.name())?).max_of(Amount::ZERO);
    let vat = share(credit.credit, amount, advance).min_of(left);
    if !vat.is_positive() {
        return Ok(Vec::new());
    }
    let rates = VatRates::on(ctx, credit.registered)?;
    let parts = rate_parts(ctx, &rates, doc, supplier, amount)?;
    by_rate(&rates, &parts, vat)
}

/// The growth of a running total of `(date, change)`: per date, how much the total rose above its
/// highest earlier value, so that a credit reversed and given again is compensated only once.
fn grown(changes: &[(Date, Amount)]) -> Vec<(Date, Amount)> {
    let (mut total, mut highest) = (Amount::ZERO, Amount::ZERO);
    let mut out = Vec::new();
    for (date, change) in changes {
        total += *change;
        if total > highest {
            out.push((*date, total - highest));
            highest = total;
        }
    }
    out
}

/// The share of the credit `credit` on the advance `advance` that the assigned part `amount` takes:
/// `credit × amount / advance`, or all of it for the whole advance.
pub(super) fn share(credit: Amount, amount: Amount, advance: Amount) -> Amount {
    if !advance.is_positive() || amount >= advance {
        return credit;
    }
    (credit.mul_dec(amount.decimal()))
        .div_dec(advance.decimal())
        // saturate: the advance is positive (checked above), so the division is always defined
        .unwrap_or(Amount::ZERO)
}

/// Splits `amount` of the advance to `supplier` before `doc` by rate, using the rates of the
/// advance as its first event knows them. An advance that the first event never saw (an opening
/// balance) takes the basic rate (пп. «а» п. 193.1 ПКУ).
fn rate_parts(
    ctx: &dyn PostingReads,
    rates: &VatRates,
    doc: &Document,
    supplier: &Deal,
    amount: Amount,
) -> Result<Vec<RatePart>> {
    let rate = rates.standard()?.code().to_string();
    // The open advance of the supplier's contract before the assignment (the tax credit side,
    // `vat_events` of the direction IN); the rate of a payment is not read by the advance lines.
    let lines = advance_lines(
        ctx,
        rates,
        &PaymentQuery {
            payment: doc,
            side: Side::Supplier,
            counterparty: supplier.counterparty,
            contract: Some(supplier.contract),
            refund: false,
            before: MomentBound::Before(doc.moment()),
            rate: &rate,
            foreign_holder: false,
        },
        &supplier.contract,
    )?;
    if lines.is_empty() {
        let vat = vat::in_gross(rates, amount, &rate);
        return Ok(vec![RatePart {
            rate,
            gross: amount,
            vat,
        }]);
    }
    Ok(vat_by_rates(rates, &lines, amount))
}

/// The liabilities for the assigned part `amount` of the advance `advance`, where `credit` is the
/// credit of the advance in the tax credit (п. 189.1 ПКУ: the base is the purchase price of what is
/// used). For the whole advance it is the whole credit. If the credit covers all the VAT of the
/// advance, it is the VAT that the part itself bears (500,00 of 1 000,00 at 20 %: base 416,67, VAT
/// 83,33, not half of the credit 166,67 rounded on its own). If the credit is for only a part of
/// the advance, it is that credit in proportion ([`share`]).
pub(super) fn assigned(
    ctx: &dyn PostingReads,
    doc: &Document,
    supplier: &Deal,
    (credit, amount, advance): (Amount, Amount, Amount),
) -> Result<Amount> {
    if !advance.is_positive() || amount >= advance {
        return Ok(credit);
    }
    let rates = VatRates::on(ctx, doc.date)?;
    let whole: Amount = rate_parts(ctx, &rates, doc, supplier, advance)?
        .iter()
        .map(|p| p.vat)
        .sum();
    if credit >= whole {
        return Ok(rate_parts(ctx, &rates, doc, supplier, amount)?
            .iter()
            .map(|p| p.vat)
            .sum());
    }
    Ok(share(credit, amount, advance))
}

/// The VAT that the part `amount` of the advance to `supplier` bears at its rates: the upper limit
/// of the liabilities of its assignment, now and later together (п. 189.1 ПКУ).
pub(super) fn part_vat(
    ctx: &dyn PostingReads,
    doc: &Document,
    supplier: &Deal,
    amount: Amount,
) -> Result<Amount> {
    let rates = VatRates::on(ctx, doc.date)?;
    Ok(rate_parts(ctx, &rates, doc, supplier, amount)?
        .iter()
        .map(|p| p.vat)
        .sum())
}

/// Splits the VAT `vat` of the liabilities by the rates of the parts `parts` of the advance, giving
/// `(rate, base, VAT)` per rate. The VAT is allocated in proportion to the VAT of the parts; the
/// base of a part fully in the credit is its gross less its VAT, otherwise its VAT over the rate.
fn by_rate(
    rates: &VatRates,
    parts: &[RatePart],
    vat: Amount,
) -> Result<Vec<(String, Amount, Amount)>> {
    let weights: Vec<kernel::CurAmount> = parts
        .iter()
        .map(|p| kernel::CurAmount::uah(p.vat))
        .collect();
    let shares = Amount::allocate_by(vat, &weights)?;
    parts
        .iter()
        .zip(shares)
        .filter(|(_, v)| v.is_positive())
        .map(|(p, v)| {
            let base = if v == p.vat {
                p.gross - p.vat
            } else {
                // A part with VAT has a taxed rate: without its base, the liability event would be
                // left out of the return.
                rates
                    .fraction(&p.rate)
                    .and_then(|share| v.div_dec(share))
                    .ok_or_else(|| {
                        Error::internal(format!(
                            "ПДВ авансу за ставкою «{}»: базу не визначено",
                            p.rate
                        ))
                    })?
            };
            Ok((p.rate.clone(), base, v))
        })
        .collect()
}

/// Books the liabilities `vat` for the assigned part `amount` of the advance to `supplier` on `at`
/// (`None`: the date of the document): Дт 644 «постачальник» Кт 641 and, per rate, the event
/// `NOT_OBJECT_USE` without a counterparty.
pub(super) fn post(
    ctx: &PostingCtx<'_>,
    doc: &Document,
    supplier: &Deal,
    (amount, vat): (Amount, Amount),
    at: Option<Date>,
    set: &mut MovementSet,
) -> Result<()> {
    if !vat.is_positive() {
        return Ok(());
    }
    // The liabilities are dated by the registration of a later tax invoice, otherwise by the
    // document.
    let on = match at {
        Some(d) => d,
        None => doc.date,
    };
    let rates = VatRates::on(ctx, on)?;
    let parts = rate_parts(ctx, &rates, doc, supplier, amount)?;
    let tax = vat::liability::vat_tax_id(ctx)?;
    let norm = Use::NotObject.norm();
    let content = match at {
        Some(d) => format!(
            "Податкові зобов'язання з ПДВ за {norm}: право на товар за авансом відступлено, {} — у періоді податкового кредиту за ПН постачальника {}",
            doc.number,
            kernel::format_date_ua(d)
        ),
        None => format!(
            "Податкові зобов'язання з ПДВ за {norm}: право на товар за авансом відступлено, {}",
            doc.number
        ),
    };
    let entry = GlEntry::between(
        acc::TAX_CREDIT.account(),
        acc::TAX_LIABILITIES.account(),
        vat,
    )
    .dr_subs(supplier.parties())
    .content(content);
    let entry = match at {
        Some(d) => entry.at(Moment::end_of(d)),
        None => entry,
    };
    set.entry(vat::liability::direct(entry, tax.as_deref()));
    for (rate, base, v) in by_rate(&rates, &parts, vat)? {
        let attrs = engine::vat::attrs::VatEventAttrs {
            vat_rate: engine::vat::attrs::VatEventAttrs::rate_of(&rate)?,
            doc_type: Some(CLAIM_ASSIGNMENT.to_string()),
            base: Some(base),
            ..Default::default()
        };
        let m = VatEvent::out(Use::NotObject.event().code())
            .amounts(base + v, v)
            .rate(&rates, &rate)
            .attrs(attrs)
            .movement();
        set.movement(match at {
            Some(d) => m.at(Moment::end_of(d)),
            None => m,
        });
    }
    Ok(())
}

/// The warning for the posted assignment `doc` ([`waiting_warning`]): compares the VAT inside the
/// advance it wrote off (its `settlements` movement) with the liabilities it booked (Дт 644 Кт 641,
/// on any date). There is none for an organization that is not a VAT payer on the date.
pub(super) fn waiting(ctx: &dyn PostingReads, doc: &Document) -> Result<Option<String>> {
    if !ctx.is_vat_payer(&doc.org, doc.date)? {
        return Ok(None);
    }
    let mut vat = Amount::ZERO;
    for m in ctx.recorder_movements(&doc.id)? {
        if m.register == engine::settlements::REGISTER {
            vat += m
                .row
                .amount(engine::settlements::SettlementRecord::F.vat_amount.name())?;
        }
    }
    let charged: Amount = ctx
        .gl_entries(&EntryQuery {
            org: Some(doc.org),
            recorder: Some(doc.id),
            dr: Some(acc::TAX_CREDIT.code().to_string()),
            cr: Some(acc::TAXES.code().to_string()),
            ..Default::default()
        })?
        .iter()
        .map(|e| e.entry.amount)
        .sum();
    Ok(waiting_warning(vat, charged))
}

/// The warning for a posted assignment of an advance when the tax credit does not hold all its VAT
/// (`vat` is the VAT inside the advance assigned, `charged` the liabilities booked). The supplier's
/// tax invoice on the advance is not registered (or not for the whole advance), so there is nothing
/// more to compensate now. If it is registered later, its liabilities belong to the period of the
/// registration, and reposting the document books them. `None` if all of it is compensated.
pub(super) fn waiting_warning(vat: Amount, charged: Amount) -> Option<String> {
    if !vat.is_positive() || charged >= vat {
        return None;
    }
    let lead = if charged.is_zero() {
        format!(
            "Зареєстрованої ПН постачальника на цей аванс немає: податкового кредиту з його ПДВ ({}) немає, тож ПЗ за пп. «а» п. 198.5 ПКУ не нараховано — компенсувати нічого",
            kernel::format_amount_ua(vat)
        )
    } else {
        format!(
            "ПН постачальника на цей аванс зареєстровано не на всю суму: ПЗ за пп. «а» п. 198.5 ПКУ нараховано лише з ПДВ, що є в податковому кредиті, — {} з {}",
            kernel::format_amount_ua(charged),
            kernel::format_amount_ua(vat)
        )
    };
    Some(format!(
        "{lead}. Якщо ПН зареєструють пізніше, ПЗ належать періоду, у якому взято податковий кредит за нею: коли її внесено — перепроведіть цей документ, і ПЗ буде нараховано датою кредиту"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(s: &str) -> Amount {
        s.parse().unwrap()
    }

    fn d(s: &str) -> Date {
        s.parse().unwrap()
    }

    #[test]
    fn the_part_assigned_takes_its_share_of_the_credit() {
        assert_eq!(share(a("1000"), a("6000"), a("6000")), a("1000"));
        // 600 × 1 800 / 3 600 = 300,00
        assert_eq!(share(a("600"), a("1800"), a("3600")), a("300"));
        // 1 000 × 1 000 / 3 000 = 333,33
        assert_eq!(share(a("1000"), a("1000"), a("3000")), a("333.33"));
    }

    #[test]
    fn a_part_whose_base_is_unknown_is_an_error_not_a_missing_event() {
        let rates = engine::testing::vat_rates_on(d("2026-11-15"));
        let parts = [RatePart {
            rate: "невідома".into(),
            gross: a("6000"),
            vat: a("1000"),
        }];
        // A part of the VAT: its base is the VAT divided by the rate, and there is no such rate.
        let err = by_rate(&rates, &parts, a("300")).unwrap_err();
        assert!(err.to_string().contains("«невідома»"), "{err}");
    }

    #[test]
    fn a_credit_moved_back_and_given_again_is_counted_once() {
        let changes = [
            (d("2026-12-03"), a("1000")),
            (d("2026-12-04"), a("-600")),
            (d("2026-12-10"), a("600")),
            (d("2026-12-20"), a("200")),
        ];
        assert_eq!(
            grown(&changes),
            vec![(d("2026-12-03"), a("1000")), (d("2026-12-20"), a("200"))]
        );
    }

    #[test]
    fn the_base_of_a_part_in_the_credit_is_its_gross_less_its_vat() {
        let rates = engine::testing::vat_rates_on(d("2026-11-15"));
        let parts = [RatePart {
            rate: "20".into(),
            gross: a("6000"),
            vat: a("1000"),
        }];
        assert_eq!(
            by_rate(&rates, &parts, a("1000")).unwrap(),
            vec![("20".to_string(), a("5000"), a("1000"))]
        );
        // With a part of the credit, the base is its VAT over the rate: 300 / 0,2 = 1 500,00.
        assert_eq!(
            by_rate(&rates, &parts, a("300")).unwrap(),
            vec![("20".to_string(), a("1500"), a("300"))]
        );
    }

    #[test]
    fn no_shortfall_no_warning() {
        assert_eq!(waiting_warning(a("1000"), a("1000")), None);
        assert_eq!(waiting_warning(Amount::ZERO, Amount::ZERO), None);
        assert!(
            waiting_warning(a("400"), Amount::ZERO)
                .is_some_and(|w| w.contains("перепроведіть цей документ"))
        );
    }
}
