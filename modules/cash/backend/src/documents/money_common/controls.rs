//! The checks of a money document that the accounting policy applies as warnings (the default), as
//! errors or not at all ([`CashPolicy`], `cash.*Control`): the daily cash settlement limit (п. 6
//! розд. II Положення НБУ № 148, [`crate::domain::limits`]), an advance to an accountable person
//! who has not reported for the previous one (Положення НБУ № 148, розд. II) and a foreign currency
//! settlement with a resident (Закон № 2473-VIII, ст. 5 ч. 2).

use engine::cash::{Holder, HolderKind};
use engine::core_catalogs::{CounterpartyData, CounterpartyKind};
use engine::prelude::*;

use engine::accountable::AccountableRecord;
use engine::kinds::{Contract, Counterparty, Employee};
use engine::typed::{AnyDocRef, Kind, Ref, TypedRow};

use super::MoneyDocSpec;
use super::shared::{AMOUNT, MoneyShared, id_at};
use crate::documents::common::{balance_excluding, preview_bound};
use crate::model::ops::Op;
use crate::model::policy::{CashPolicy, Control};
use crate::rules::notices::CashNotice;
use engine::notice::Notice;

/// Runs the policy checks that are in mode `mode`: their notices go to `out` with their fields and
/// the code of that mode (a warning, or an error that rejects posting).
pub(super) fn apply(
    ctx: &dyn PostingReads,
    spec: &MoneyDocSpec,
    doc: &Document,
    op: Op,
    policy: &CashPolicy,
    mode: Control,
    out: &mut Vec<Notice>,
) -> Result<()> {
    if policy.cash_limit_control == mode {
        // The kind of the catalogue follows the mode of the policy: a warning, or a refusal.
        let code = match mode {
            Control::Error => CashNotice::CashLimitExceededBlocked,
            Control::Warning | Control::Off => CashNotice::CashLimitExceeded,
        };
        for e in crate::queries::limits::document_excesses(ctx, doc)? {
            out.push(Notice::new(code, e.message()).at(AMOUNT));
        }
    }
    if policy.accountable_control == mode
        && let Some(text) = accountable_not_reported(ctx, spec, doc, op)?
    {
        // The kind of the catalogue follows the mode of the policy: a warning, or a refusal.
        let code = match mode {
            Control::Error => CashNotice::AccountableNotReportedBlocked,
            Control::Warning | Control::Off => CashNotice::AccountableNotReported,
        };
        out.push(Notice::new(code, text).at(MoneyShared::F.employee.name()));
    }
    if policy.resident_fx_control == mode
        && let Some(text) = resident_fx_settlement(ctx, doc, spec, op)?
    {
        let code = match mode {
            Control::Error => CashNotice::ResidentFxSettlementBlocked,
            Control::Warning | Control::Off => CashNotice::ResidentFxSettlement,
        };
        out.push(Notice::new(code, text).at(MoneyShared::F.counterparty.name()));
    }
    Ok(())
}

/// The controls of Положення НБУ № 148 in the «warning» mode of the policy (default):
/// the cash settlement limit per day and the advance without a report on the
/// previous one.
pub(super) fn warnings(
    ctx: &dyn PostingReads,
    spec: &MoneyDocSpec,
    doc: &Document,
) -> Result<Vec<Notice>> {
    let mut out = Vec::new();
    if doc.deletion_mark {
        return Ok(out);
    }
    let Some(op) = spec.op_of(doc)? else {
        return Ok(out);
    };
    let Some(policy) = engine::unless_refused(CashPolicy::for_org(ctx, &doc.org, doc.date))? else {
        return Ok(out);
    };
    apply(ctx, spec, doc, op, &policy, Control::Warning, &mut out)?;
    if let Some((field, text)) = blank_contract(ctx, doc, op)? {
        out.push(Notice::new(CashNotice::ContractBlank, text).at(field));
    }
    out.extend(currency_refund_vat_warning(ctx, doc, op)?);
    out.extend(vat_account_other_warning(ctx, spec, doc, op)?);
    // The budget account and the purpose of a tax payment follow its tax.
    if op == Op::TaxPayment && spec.code == crate::documents::bank_payment::BANK_PAYMENT.code {
        out.extend(crate::documents::bank_payment::tax_payee::warnings(
            ctx, doc,
        )?);
    }
    Ok(out)
}

/// «Інше надходження» or «Інше списання» on a VAT account (СЕА ПДВ) that the law does not know. It
/// is a warning and not a refusal, because the accountant enters the bank statement. П. 200¹.7 ПКУ:
/// the money of the account goes only where п. 200¹.5 names (the VAT due to the budget, the payer's
/// own account) and to the VAT debt. П. 200¹.4: it comes from the payer's own accounts, from the
/// budget (VAT overpaid, п. 43.4¹) or seized for the VAT debt (п. 95.5).
fn vat_account_other_warning(
    ctx: &dyn PostingReads,
    spec: &MoneyDocSpec,
    doc: &Document,
    op: Op,
) -> Result<Option<Notice>> {
    let text = if op == Op::OtherIncome {
        "На електронний рахунок у СЕА ПДВ кошти надходять з власного рахунку платника, з бюджету (повернення надміру сплаченого ПДВ, п. 43.4¹ ПКУ) або стягнуті в рахунок боргу з ПДВ (п. 200¹.4 ПКУ)"
    } else if op == Op::OtherExpense {
        "З електронного рахунку в СЕА ПДВ кошти перераховуються лише до бюджету в рахунок ПДВ і на власний рахунок платника (п. 200¹.5, 200¹.7 ПКУ)"
    } else {
        return Ok(None);
    };
    let f = MoneyShared::F;
    let (Some(holder), Some(corr)) = (spec.holder_of(doc)?, doc.header.read(f.corr_account)?)
    else {
        return Ok(None);
    };
    let holder = Holder::load(
        ctx,
        spec.holder,
        &doc.org,
        engine::cash::HolderRef::new(holder),
    );
    let Some(holder) = engine::unless_refused(holder)? else {
        return Ok(None);
    };
    if !holder.is_vat_account() {
        return Ok(None);
    }
    let chart = ctx.chart()?;
    let lawful = [
        engine::acc::BANK_ACCOUNTS.code(),
        engine::acc::CASH_IN_TRANSIT_UAH.code(),
        engine::acc::TAXES.code(),
    ]
    .iter()
    .any(|a| chart.is_under(corr.code(), a));
    if lawful {
        return Ok(None);
    }
    Ok(Some(
        Notice::new(
            CashNotice::VatAccountOtherMovement,
            format!(
                "{text}. Кореспондуючий рахунок {} — перевірте операцію за випискою",
                corr.code()
            ),
        )
        .at(f.corr_account.name()),
    ))
}

/// A refund to a buyer of a foreign currency advance that was a first event (temporary): the
/// liabilities of the advance decrease by the hryvnias it had on the date the money came in (the
/// share of the tax invoice), not by the currency at the refund rate. The tax authority instead
/// recalculates them at the rate on the adjustment date (ЗІР 101.15 № 44305, an auxiliary source,
/// not a norm), and the warning tells the accountant so.
fn currency_refund_vat_warning(
    ctx: &dyn PostingReads,
    doc: &Document,
    op: Op,
) -> Result<Option<Notice>> {
    if op != Op::CustomerRefund {
        return Ok(None);
    }
    let f = MoneyShared::F;
    let (Some(cp), Some(contract)) = (
        doc.header.read(f.counterparty)?,
        doc.header.read(f.contract)?,
    ) else {
        return Ok(None);
    };
    let (cp, contract) = (cp.id(), contract.id());
    if !engine::fx::contract_currency_strict(ctx, engine::typed::Ref::new(contract))?.is_foreign()
        || engine::vat::payment::payment_direction(
            ctx,
            &doc.org,
            doc.date,
            engine::settlements::Side::Customer,
            engine::typed::Ref::new(cp),
            engine::typed::Ref::new(contract),
        )?
        .is_none()
    {
        return Ok(None);
    }
    Ok(Some(
        Notice::new(
            CashNotice::CurrencyRefundVat,
            "Податкові зобов'язання з повернутого авансу зменшено за курсом дати його одержання (гривнева вартість першої події), а не за курсом дня повернення. ДПС (ЗІР 101.15 № 44305) перераховує зобов'язання за курсом НБУ на дату складання розрахунку коригування",
        )
        .at(f.vat_amount.name()),
    ))
}

/// Warnings for a supplier's refund of a prepayment (`SUPPLIER_REFUND`) that reduces the credit of
/// an advance tax invoice older than 1095 days: «Розрахунок коригування до податкової накладної не
/// може бути зареєстрований … пізніше 1095 календарних днів з дати складання податкової накладної»
/// (п. 192.1 абз. 2 ПКУ). The program reduces the credit through line 15 (Порядок № 21, розд. V
/// п. 4 пп. 4, тимчасово (а)); the tax authority advises charging liabilities by the mechanism of
/// п. 198.5 ПКУ (ЗІР 101.15 № 41571, an auxiliary source). The term and the texts belong to the VAT
/// module (`engine::ports::PurchaseTaxInvoices`), as notices of its catalog
/// (`vat.supplier_invoice_adjustment_term`); without the module there are none.
pub(super) fn refund_term_warnings(
    ctx: &dyn PostingReads,
    doc: &Document,
    spec: &MoneyDocSpec,
) -> Result<Vec<engine::notice::Notice>> {
    if doc.deletion_mark {
        return Ok(Vec::new());
    }
    let Some(op) = spec.op_of(doc)? else {
        return Ok(Vec::new());
    };
    if op != Op::SupplierRefund {
        return Ok(Vec::new());
    }
    let Some(invoices) = ctx.port::<dyn engine::ports::PurchaseTaxInvoices>() else {
        return Ok(Vec::new());
    };
    let f = MoneyShared::F;
    let Some(supplier) = doc.header.read(f.counterparty)? else {
        return Ok(Vec::new());
    };
    let contract = doc.header.read(f.contract)?;
    invoices.refund_warnings(ctx, &doc.org, &supplier, contract.as_ref(), doc.date)
}

/// «Інша операція» on an account kept by counterparty and contract (377, 685…) with the
/// counterparty chosen and the contract blank: the counterparty has several contracts or none, so
/// none was filled in automatically (`fill_only_contract`). The entry is valid, but the balance of
/// the account by contract splits between this entry and the documents with the contract (377: the
/// customs declarations), and the balance sheet shows it both as an asset and as a liability. The
/// analytics of the account are the counterparty and the contract (Інструкція № 291, рах. 37, 68:
/// «аналітичний облік … ведеться за кожним … договором» (unverified)).
fn blank_contract(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    op: Op,
) -> Result<Option<(String, String)>> {
    if !matches!(op, Op::OtherIncome | Op::OtherExpense) {
        return Ok(None);
    }
    let f = MoneyShared::F;
    let Some(code) = doc.header.read(f.corr_account)? else {
        return Ok(None);
    };
    let code = code.code();
    let Some(acc) = ctx.chart()?.get(code).cloned() else {
        return Ok(None);
    };
    let (Some(cp), Some(c)) = (
        acc.subconto_index(Counterparty::CODE),
        acc.subconto_index(Contract::CODE),
    ) else {
        return Ok(None);
    };
    let subs = super::corr_subs(doc)?;
    let filled = |i: usize| subs.get(i).is_some_and(|s| !s.trim().is_empty());
    if !filled(cp) || filled(c) {
        return Ok(None);
    }
    let Some(field) = [f.corr_sub1, f.corr_sub2, f.corr_sub3].get(c).copied() else {
        return Ok(None);
    };
    Ok(Some((
        field.name().to_string(),
        format!(
            "Договір не вказано: рахунок {code} веде облік за контрагентами й договорами, і без договору сальдо рахунку розгорнеться між цим записом і документами з договором (у балансі — і в активі, і в пасиві). Оберіть договір контрагента"
        ),
    )))
}

/// A foreign currency settlement (through a currency bank account or cash desk) with a resident
/// counterparty. Закон № 2473-VIII «Про валюту і валютні операції», ст. 5 ч. 2: «усі розрахунки на
/// території України проводяться виключно у гривні», except the operations of п. 1–6 of that part.
/// The program does not know the basis of the payment, so it warns (or rejects, by the policy
/// option `cash.residentFxControl`).
fn resident_fx_settlement(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    spec: &MoneyDocSpec,
    op: Op,
) -> Result<Option<String>> {
    if op.side().is_none() {
        return Ok(None);
    }
    let (Some(holder_id), Some(cp)) = (
        spec.holder_of(doc)?,
        id_at(&doc.header, MoneyShared::F.counterparty)?,
    ) else {
        return Ok(None);
    };
    let kind: HolderKind = spec.holder;
    let holder = Holder::load(ctx, kind, &doc.org, engine::cash::HolderRef::new(holder_id));
    let Some(holder) = engine::unless_refused(holder)? else {
        return Ok(None);
    };
    if !holder.is_foreign() {
        return Ok(None);
    }
    let Some(item) = ctx.catalog_item_opt(&cp)? else {
        return Ok(None);
    };
    if item.data.read(CounterpartyData::F.kind)? == Some(CounterpartyKind::Nonresident) {
        return Ok(None);
    }
    Ok(Some(format!(
        "{} — резидент, а розрахунок у валюті {}: розрахунки на території України проводяться виключно у гривні (ст. 5 ч. 2 Закону № 2473-VIII), крім операцій, визначених п. 1–6 цієї частини. Перевірте підставу оплати",
        item.name, holder.currency
    )))
}

/// A cash advance to an accountable person who still owes the previous one. Положення НБУ № 148,
/// розд. II п. 19: cash is advanced on condition that the accountable person has reported for the
/// amount received before; the remainder not returned in time is excess spent funds, the
/// accountable person's income (пп. 164.2.11, 170.9.1, 170.9.3 ПКУ). Cash only
/// ([`crate::rules::accountable_report_before_next::issues_cash`], the same answer as the rule in
/// the registry): an advance to a card from a bank account is not an issue of cash, and no separate
/// limit for it is known (unverified).
fn accountable_not_reported(
    ctx: &dyn PostingReads,
    spec: &MoneyDocSpec,
    doc: &Document,
    op: Op,
) -> Result<Option<String>> {
    if op != Op::AccountableIssue
        || !crate::rules::accountable_report_before_next::issues_cash(spec.code)
    {
        return Ok(None);
    }
    let Some(employee) = doc.header.read(MoneyShared::F.employee)? else {
        return Ok(None);
    };
    let r = AccountableRecord::F;
    let f = DimFilter::new().dim(r.employee, &employee);
    let open = balance_excluding(
        ctx,
        engine::accountable::REGISTER,
        &doc.org,
        preview_bound(doc),
        &f,
        AnyDocRef(doc.id),
    )?
    .amount(r.amount.name())?;
    let employee: Ref<Employee> = employee;
    let employee = employee.id();
    if !open.is_positive() {
        return Ok(None);
    }
    let who = ctx
        .catalog_item_opt(&employee)?
        .map(|e| e.name)
        // saturate: an employee without a name is shown as blank
        .unwrap_or_default();
    Ok(Some(format!(
        "{who} не відзвітував за раніше видані під звіт кошти: не повернено {} грн. Видача готівки під звіт — за умови звітування за попередній аванс (розд. II Положення НБУ № 148); спершу оформіть авансовий звіт або повернення залишку",
        kernel::format_amount_ua(open)
    )))
}
