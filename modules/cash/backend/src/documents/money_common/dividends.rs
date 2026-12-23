//! «Виплата дивідендів» (`DIVIDEND_PAYMENT`): the dividends still due to a participant, paid from a
//! bank account or a cash desk (Дт 671 Кт 311 / 301).
//!
//! The amount still due is read from the books, not from the documents of another module: the
//! decision of the participants (a document with `Cap::DividendsAccrual`) credits 671 by
//! participant with the dividends and debits it with the ПДФО and the military levy withheld at
//! accrual (ПКУ пп. 170.5.4: «остаточно оподатковуються податковим агентом під час їх
//! нарахування»), and every payment debits it. So the credit balance of 671 by participant on the
//! date of the payment is the sum still due (Інструкція № 291, субрах. 671 «Розрахунки за
//! нарахованими дивідендами», аналітика за учасниками).
//!
//! A payment above it is rejected: dividends are paid by the decision of the participants in
//! proportion to their shares (Закон № 2275-VIII ст. 26 ч. 1), so money above the accrued amount is
//! not a dividend (it would leave a debit balance of 671 with the participant).

use engine::kinds::{Counterparty, Tax};
use engine::prelude::*;
use engine::typed::Ref;

/// The account of accrued dividends (Інструкція № 291).
pub const DIVIDENDS_ACCOUNT: &str = engine::acc::DIVIDENDS_PAYABLE.code();

/// The dividends left to pay to `participant` at `at`: the credit balance of 671 by the
/// participant (0 when there is none).
pub fn due(
    reads: &dyn engine::BoundedReads,
    org: &Id,
    participant: Ref<Counterparty>,
    at: MomentBound,
) -> Result<Amount> {
    // The participant is the first subconto of 671: one object of the account.
    let key = SubcontoKey::new(DIVIDENDS_ACCOUNT, participant);
    Ok(-reads.account_net_of(org, &key, at)?)
}

/// The error of a payment of `amount` to `participant` when `due` is left to pay: no balance at
/// all, or less than the amount.
pub fn excess_message(
    reads: &dyn engine::BoundedReads,
    participant: Ref<Counterparty>,
    amount: Amount,
    due: Amount,
) -> Result<Option<String>> {
    if amount <= due {
        return Ok(None);
    }
    let name = reads.repr(&participant.to_string())?;
    Ok(Some(if !due.is_positive() {
        format!(
            "Учаснику {name} дивідендів до виплати немає: на дату документа за ним немає кредитового сальдо {DIVIDENDS_ACCOUNT} — спершу проведіть документ «Нарахування дивідендів» (ст. 26 Закону № 2275-VIII: дивіденди виплачуються за рішенням учасників)"
        )
    } else {
        format!(
            "Сума {} більша за залишок дивідендів до виплати учаснику {name} — {} (кредитове сальдо {DIVIDENDS_ACCOUNT} на дату документа)",
            kernel::format_amount_ua(amount),
            kernel::format_amount_ua(due)
        )
    }))
}

/// The first participant of the decision `decision` (in the order of its Кт 671 entries) to whom it
/// still owes dividends, with the sum left to pay. That remainder is what the decision credited to
/// 671 for the participant (less what it withheld, Дт 671) minus what the posted payments entered
/// on the decision paid (Дт 671), of **any** date, excluding the draft (`taken`, built by the
/// core). Computed on the date of the new payment, it would miss a payment dated after it and offer
/// a participant who is already paid.
pub fn first_due(
    reads: &dyn engine::BoundedReads,
    decision: &Document,
    taken: &engine::typed::Taken,
) -> Result<engine::typed::Remainder<Option<(Id, Amount)>>> {
    let participant =
        |sub: &Option<String>| engine::stored_id(sub.as_deref(), "аналітика «Учасник» проводки");
    let entries = reads.recorder_entries(&decision.id)?;
    let mut order: Vec<Id> = Vec::new();
    let mut left: std::collections::HashMap<Id, Amount> = std::collections::HashMap::new();
    for e in &entries {
        if e.entry.cr == DIVIDENDS_ACCOUNT
            && let Some(cp) = participant(&e.entry.cr_sub[0])?
        {
            if !order.contains(&cp) {
                order.push(cp);
            }
            *left.entry(cp).or_default() += e.entry.amount;
        }
        if e.entry.dr == DIVIDENDS_ACCOUNT
            && let Some(cp) = participant(&e.entry.dr_sub[0])?
        {
            *left.entry(cp).or_default() -= e.entry.amount;
        }
    }
    taken.rest(|payments| {
        for pay in payments {
            for e in reads.recorder_entries(&pay.id)? {
                if e.entry.dr == DIVIDENDS_ACCOUNT
                    && let Some(cp) = participant(&e.entry.dr_sub[0])?
                {
                    *left.entry(cp).or_default() -= e.entry.amount;
                }
            }
        }
        Ok(order
            .iter()
            .find_map(|cp| left.get(cp).filter(|a| a.is_positive()).map(|a| (*cp, *a))))
    })
}

/// Whether dividends were paid on `date` (Дт 671 Кт 30, 31) to a participant from whose dividends
/// the tax `tax` was withheld on or before that date (Дт 671 Кт 64 with the tax in the subconto,
/// ПКУ пп. 170.5.4). A payment of the tax that day is then the tax on these dividends (пп. 168.1.2:
/// the tax is paid when the income is paid), and its purpose names their month
/// (`bank_payment::tax_payee::tax_period`). Dividends of a legal entity, from which nothing is
/// withheld, do not count.
pub fn paid_with_tax_withheld(
    reads: &dyn engine::BoundedReads,
    org: &Id,
    date: Date,
    tax: Ref<Tax>,
) -> Result<bool> {
    // Reads the day's entries of 671 by the index of account and date.
    let paid = reads.account_entries(org, DIVIDENDS_ACCOUNT, date, date, None)?;
    // The participants paid in money that day (the cash desk 30, the bank 31).
    let mut participants: Vec<&str> = paid
        .iter()
        .filter(|e| e.entry.dr.starts_with(DIVIDENDS_ACCOUNT))
        .filter(|e| {
            e.entry.cr.starts_with(engine::acc::CASH.code())
                || e.entry.cr.starts_with(engine::acc::BANK_ACCOUNTS.code())
        })
        .filter_map(|e| e.entry.dr_sub[0].as_deref())
        .collect();
    participants.dedup();
    let tax = tax.to_string();
    // Looks for the tax withheld from each of them on or before the date: the participant's entries
    // on 671 (the first subconto), one object of the account.
    for p in participants {
        let withheld = reads.key_entries(
            org,
            &SubcontoKey::new(DIVIDENDS_ACCOUNT, p),
            None,
            Some(date),
        )?;
        if withheld.iter().any(|e| {
            e.entry.dr.starts_with(DIVIDENDS_ACCOUNT)
                && e.entry.cr.starts_with(engine::acc::TAX_SETTLEMENTS.code())
                && e.entry.cr_sub[0].as_deref() == Some(tax.as_str())
                && e.entry.dr_sub[0].as_deref() == Some(p)
        }) {
            return Ok(true);
        }
    }
    Ok(false)
}
