//! «Вимога про повернення переплати» (`trade.refund_demand`) and its print form of the same name,
//! for a buyer's overpayment under a foreign-currency contract that the parties agreed to return in
//! money rather than settle by a later supply.
//!
//! Until the date of the document by which the parties determined that it is returned in money, the
//! overpayment is an advance: a non-monetary item at its historical rate (НП(С)БО 21 п. 6, 7). From
//! that date it is a monetary item, an obligation to pay a fixed sum of the currency (п. 4, 7),
//! revalued at the balance date and on the date of the refund (п. 8). One party's document is
//! enough: the buyer's demand, our letter or an agreement. As with a discount on a paid supply,
//! only a document changes the status of an overpayment.
//!
//! On the document date it posts Дт 681 Кт 685 at the book value of the returned part of the
//! advance (its historical hryvnias, `advance × part / advance in the currency`), with the currency
//! amount on 685. 685 is a currency account that `fx_revaluation` revalues as a monetary item; the
//! transfer changes no amount, so there is no exchange difference on the document date itself. The
//! advance leaves the register `settlements` (685 is outside it), so the next sale under the
//! contract does not offset it. The refund («Повернення коштів покупцю», «Інше списання» on 685)
//! settles 685 with the difference on the settled part (`mod-cash`). A demand dated after the
//! balance date does not change the items at that date (НП(С)БО 6 п. 17: an event after the balance
//! date that does not confirm conditions existing on it).

pub mod model;

pub mod print {
    pub mod refund_demand;
}

use engine::document::Phase;
use engine::format;
use engine::prelude::*;
use engine::typed::{Account, Currencies, FieldSet, TypedRow};
use kernel::{CurAmount, Currency, Valued};

use super::codes::REFUND_DEMAND;
use super::common::party_change::positive;
use super::common::{Deal, SettlementMove, Side, load_deal, settlement_balance};
use crate::model::accounts::TradeAccounts;
pub use model::{RefundDemand, RefundDemandHeader, RefundDemandTotals};

/// The fields of the header.
const F: <RefundDemandHeader as engine::typed::FieldSet>::Ids = RefundDemandHeader::F;

/// Registers the document type.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.document(RefundDemandType)
        .legal_paths(engine::settlements::register::RULES)
        .typed::<RefundDemand>();
}

pub struct RefundDemandType;

/// The buyer and its contract, which must be in a foreign currency: a hryvnia overpayment has no
/// exchange differences, it is refunded by the money document alone.
fn deal(ctx: &dyn PostingReads, doc: &Document) -> Result<(Deal, Currency)> {
    let deal = load_deal(
        ctx,
        doc,
        Side::Customer,
        F.counterparty.name(),
        F.contract.name(),
    )?;
    if !deal.foreign() {
        return Err(Error::Validation {
            messages: vec![F.contract.error(
                "Договір у гривнях: переплата не має курсових різниць, її повертають документом «Списання з банківського рахунку» без вимоги",
            )],
        });
    }
    let currency = Currency::parse(deal.currency.trim())
        .map_err(|e| Error::validation(format!("валюта договору: {e}")))?;
    Ok((deal, currency))
}

impl DocumentType for RefundDemandType {
    /// The withdrawal rule reads the later refunds on 685 for the contract (the entries keyed by
    /// counterparty and contract) by the reference key.
    fn withdrawal_reads_referrers(&self) -> bool {
        true
    }

    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(
            REFUND_DEMAND,
            "Вимога про повернення переплати",
            "Вимоги про повернення переплати",
        )
        .total_labels(&[engine::meta::total_labels::TOTAL])
        .moves(&["settlements"])
        .number_prefix("ВПП-")
        .printable()
        .header_of::<RefundDemandHeader>()
        .totals_of::<RefundDemandTotals>()
    }

    fn fill(&self, ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        // saturate(input): `fill` reads a form, a card or a draft before it is saved; the generic
        // check on save reports a malformed field
        let draft = RefundDemandHeader::read_draft_in(&doc.header, &Currencies::of(ctx)).value;
        // saturate: a draft without the amount (or without the contract of its currency yet) has
        // a zero total, as the form shows it
        let amount = draft.cur_amount.map_or(Amount::ZERO, |a| a.amount());
        doc.totals.write(RefundDemandTotals::F.total, amount);
        Ok(())
    }

    /// The amount and the foreign-currency contract are checked on posting, with all errors
    /// reported together (1001); the posting itself checks the overpayment on the date.
    fn check(
        &self,
        ctx: &dyn engine::BoundedReads,
        doc: &Document,
        phase: Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        match phase {
            Phase::Commit => {}
            Phase::Edit | Phase::Withdraw => return Ok(()),
        }
        let h = RefundDemandHeader::read_draft_in(&doc.header, &Currencies::of(ctx)).strict()?;
        let errors: Vec<FieldError> = positive(
            h.cur_amount.map(|a| a.amount()),
            F.cur_amount.name(),
            "Сума у валюті договору",
        )
        .into_iter()
        .collect();
        // The posting itself checks the contract (a customer's foreign-currency contract with an
        // overpayment), with the same texts (`deal`), because the reads of a check are bounded.
        out.errors(errors);
        Ok(())
    }

    /// [`Phase::Withdraw`] refuses while a later refund settles on 685 the overpayment that this
    /// demand moved there ([`owed_refusal`] without the demand).
    fn check_books(
        &self,
        ctx: &dyn PostingReads,
        doc: &Document,
        phase: Phase,
        _out: &mut DocChecks,
    ) -> Result<()> {
        match phase {
            Phase::Withdraw => {
                let (deal, currency) = deal(ctx, doc)?;
                owed_refusal(ctx, doc, &deal, currency, Amount::ZERO)
            }
            Phase::Commit | Phase::Edit => Ok(()),
        }
    }

    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        let (deal, currency) = deal(ctx, doc)?;
        let demanded = RefundDemandHeader::read_in(&doc.header, &Currencies::of(ctx))?.cur_amount;
        if demanded.currency() != currency {
            return Err(Error::internal(format!(
                "сума вимоги в {}, а валюта договору — {}",
                demanded.currency().as_str(),
                currency.as_str()
            )));
        }
        let amount = demanded.amount();
        // Reads the contract's advance just before the document, as the ledger keeps it: 681 at the
        // historical rates of the advances; its currency comes from the register.
        let balance = settlement_balance(
            ctx,
            engine::typed::Ref::new(deal.counterparty),
            engine::typed::Ref::new(deal.contract),
            Side::Customer,
        )?;
        // In the currency of the contract (one with `amount`).
        let advance_cur = balance.ledger_split_cur().1.amount();
        let (_, advance_uah) = balance.ledger_split_uah();
        if amount > advance_cur {
            return Err(Error::Validation {
                messages: vec![F.cur_amount.error(format!(
                    "Сума {} {cur} більша за переплату покупця за договором на дату документа ({} {cur})",
                    format::amount(amount),
                    format::amount(advance_cur.max_of(Amount::ZERO)),
                    cur = currency.as_str(),
                ))],
            });
        }
        later_refusal(ctx, doc, &deal, balance.cur, amount)?;
        owed_refusal(ctx, doc, &deal, currency, amount)?;
        let book = engine::settlements::fx::advance_refund_book(
            advance_uah,
            CurAmount::new(advance_cur, currency),
            CurAmount::new(amount, currency),
        )?
        .ok_or_else(|| {
                Error::Validation {
                    messages: vec![F.cur_amount.error(
                        "За договором на дату документа немає переплати покупця: вимогу оформлюють, коли гроші вже надійшли",
                    )],
                }
            })?;
        let moved = Valued::new(demanded, book)
            .ok_or_else(|| Error::internal("переплата у валюті без гривневої оцінки"))?;
        let acc = TradeAccounts::from_policy(&ctx.policy()?)?;
        // НП(С)БО 21 п. 4, 7: from this date the overpayment is a monetary item, an obligation to
        // pay a fixed sum of the currency (685, a currency account). It is recorded at book value,
        // with no exchange difference on the document date.
        let entry = GlEntry::between(
            Account::parse(acc.settlements.advance(Side::Customer), &ctx.chart()?)?,
            engine::acc::OTHER_CREDITORS.account(),
            book,
        )
        .dr_subs(deal.parties())
        .cr_subs(deal.parties())
        .cr_cur(moved.cur())
        .content(format!(
            "Переплата покупця, яку повертають грошима, {}",
            doc.number
        ));
        let mut set = MovementSet::new();
        // The advance leaves the contract's settlements together with its VAT (there is none for an
        // export, since a nonresident's advance is no first event); the demand itself is not a VAT
        // event.
        SettlementMove::of(&deal, Side::Customer)
            .sign(1)
            .valued(moved)
            .vat(balance.advance_vat_share(book))
            .entry(entry)
            .post(&mut set);
        // The overpayment moves to 685 at its book value: the refunds that settle it there follow a
        // demand changed back-dated (the calculator `fx_settlement`).
        for m in &mut set.regs {
            if m.register == engine::settlements::REGISTER {
                *m = engine::fx::debt::DebtValue::Book.stamp(m.clone());
            }
        }
        Ok(set)
    }
}

/// Returns a document's title for a message: its own title (type, number, date), or its number.
fn title_of(ctx: &dyn PostingReads, id: &Id) -> Result<String> {
    match ctx.document_title(id)? {
        Some(title) => Ok(title),
        None => ctx.repr(&id.to_string()),
    }
}

/// Rejects a demand back-dated before documents of the contract that already took the overpayment
/// it names (a refund of the advance, or a sale that offset it), because a back-dated document
/// leaves no postings stale. Their postings chose the advance on 681 from a ledger without the
/// demand. The demand would move the same overpayment to 685, and the refund would stay a refund of
/// an advance that is no longer there (a debt of the buyer on 362 and our debt on 685 for money
/// already returned). Only a document changes the status of the overpayment. The refund is that
/// document's own record (Закон № 996-XIV ст. 9), so it is posted again after the demand, not
/// rewritten behind it.
///
/// The contract's register `settlements` in the currency (customer side: negative means an
/// advance), from `before` just before the demand through every later document except the demand
/// itself, must keep an advance of at least `amount`.
fn later_refusal(
    ctx: &dyn PostingReads,
    doc: &Document,
    deal: &Deal,
    before: CurAmount,
    amount: Amount,
) -> Result<()> {
    let currency = before.currency();
    let cur = engine::settlements::SettlementRecord::F.cur_amount;
    let mut later: Vec<StoredMovement> = ctx
        .key_movements(
            engine::settlements::REGISTER,
            &doc.org,
            &engine::settlements::queries::key(deal.counterparty, deal.contract, Side::Customer),
            Some(MomentBound::Through(doc.moment())),
            None,
        )?
        .into_iter()
        .filter(|m| m.recorder_id != doc.id)
        .collect();
    later.sort_by_key(|m| (m.moment, m.recorder_id, m.line_no));
    let mut balance = before.amount();
    for (i, m) in later.iter().enumerate() {
        let value = m.row.amount(cur.name())?;
        balance += if m.sign < 0 { -value } else { value };
        let last_of_document = later
            .get(i + 1)
            .is_none_or(|n| (n.moment, n.recorder_id) != (m.moment, m.recorder_id));
        if last_of_document && -balance < amount {
            return Err(Error::business(format!(
                "Після дати вимоги переплату за договором уже повернуто або зараховано: {} (лишилося {} {cur}, а вимога — на {} {cur}). Проведений документ не перепроводиться сам: змініть дату вимоги або скасуйте проведення цього документа, проведіть вимогу і проведіть його знову — тоді він поверне переплату з рахунку 685",
                title_of(ctx, &m.recorder_id)?,
                format::amount((-balance).max_of(Amount::ZERO)),
                format::amount(amount),
                cur = currency.as_str(),
            )));
        }
    }
    Ok(())
}

/// Refunds that settled on 685 the contract's overpayment after the demand (`mod-cash`) must stay
/// covered. The currency credit of 685 by counterparty and contract (the balance before the demand,
/// plus `amount` that the demand moves there, through every later entry of other documents) never
/// turns into a debit (money returned that nobody demanded). So once a refund has taken a demand,
/// it can be neither withdrawn (`amount` zero) nor reposted with a smaller amount or a later date.
fn owed_refusal(
    ctx: &dyn PostingReads,
    doc: &Document,
    deal: &Deal,
    currency: Currency,
    amount: Amount,
) -> Result<()> {
    let account = engine::acc::OTHER_CREDITORS.code();
    let (cp, contract) = (deal.counterparty.to_string(), deal.contract.to_string());
    let ours = |subs: &[Option<String>; 3]| {
        subs[0].as_deref() == Some(cp.as_str()) && subs[1].as_deref() == Some(contract.as_str())
    };
    // An entry in another currency or without one (an exchange difference) moves no currency of
    // this overpayment.
    let in_currency = |c: &Option<CurAmount>| match c {
        Some(c) if c.currency() == currency => c.amount(),
        Some(_) | None => Amount::ZERO,
    };
    let before = match engine::settlements::fx::demanded_overpayment(
        ctx,
        &doc.org,
        engine::typed::Ref::new(deal.counterparty),
        engine::typed::Ref::new(deal.contract),
        currency,
        MomentBound::Before(doc.moment()),
    )? {
        Some(owed) => owed.cur().amount(),
        // Nothing was demanded back before the demand.
        None => Amount::ZERO,
    };
    let mut later: Vec<StoredGlEntry> = ctx
        .key_entries(
            &doc.org,
            &SubcontoKey::new(account, &cp).sub2(&contract),
            Some(doc.date),
            None,
        )?
        .into_iter()
        .filter(|e| e.recorder_id != doc.id && e.moment > doc.moment())
        .collect();
    later.sort_by_key(|m| (m.moment, m.recorder_id, m.line_no));
    let mut owed = before + amount;
    // What the document at hand paid out of 685.
    let mut refunded = Amount::ZERO;
    for (i, e) in later.iter().enumerate() {
        if engine::acc::OTHER_CREDITORS.covers(&e.entry.cr) && ours(&e.entry.cr_sub) {
            owed += in_currency(&e.entry.cr_cur);
        }
        if engine::acc::OTHER_CREDITORS.covers(&e.entry.dr) && ours(&e.entry.dr_sub) {
            owed -= in_currency(&e.entry.dr_cur);
            refunded += in_currency(&e.entry.dr_cur);
        }
        let last_of_document = later
            .get(i + 1)
            .is_none_or(|n| (n.moment, n.recorder_id) != (e.moment, e.recorder_id));
        if !last_of_document {
            continue;
        }
        if owed.is_negative() {
            return Err(Error::business(format!(
                "Переплату за цією вимогою вже повернуто: {} ({} {cur} з рахунку 685 за договором). Без вимоги або з меншою сумою це повернення лишилося б без переплати — спершу скасуйте його проведення",
                title_of(ctx, &e.recorder_id)?,
                format::amount(refunded),
                cur = currency.as_str(),
            )));
        }
        refunded = Amount::ZERO;
    }
    Ok(())
}
