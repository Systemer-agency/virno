//! The checks of a money document (`validate`): the amount, the money holder and its rate, the
//! operation and what it needs (the counterparty, the contract of the right kind and currency,
//! the employee, the tax, the target account, the corresponding account, the acquiring
//! figures), the operations a VAT account (СЕА ПДВ) allows, then the controls of the policy in
//! the «error» mode ([`super::controls`]) and the checks of the type.

use engine::cash::{Holder, HolderKind};
use engine::core_catalogs::{ContractData, TaxData};
use engine::fx::currency_code;
use engine::kinds::{Contract, Tax};
use engine::prelude::*;
use engine::register_side::{Place, RegisterAccounts, SideFields, side_problems};
use engine::settlements::Side;
use engine::typed::{Kind, Ref, TypedRow};

use super::shared::{AMOUNT, BankAmount, MoneyShared, amount_of, id_at};
use super::{
    CORR_SUB_PREFIX, MoneyDocSpec, OP_KEY, VAT_TAX, controls, corr_subs, dividends, holder_rate,
    row_subs_of,
};
use engine::vat::PaymentVatRate;

use crate::documents::bank_payment::tax_payee;
use crate::documents::common::preview_bound;
use crate::model::ops::Op;
use crate::model::policy::{CashPolicy, Control};
use crate::ports::debt_settlement::{finance_settlement, is_financial_contract};

/// Checks a money document and reports every error at once.
pub(super) fn check(
    ctx: &dyn PostingReads,
    spec: &MoneyDocSpec,
    doc: &Document,
    errors: &mut Vec<FieldError>,
) -> Result<()> {
    let f = MoneyShared::F;
    let amount_field = spec.amount_field();
    // saturate: a blank field of a draft is zero here; the check reports the blank field itself
    let amount = amount_of(ctx, spec, doc)?.map_or(Amount::ZERO, |a| a.amount());
    if !amount.is_positive() {
        errors.push(FieldError::new(
            amount_field.name(),
            "Сума має бути більшою за нуль",
        ));
    }
    let holder = match spec.holder_of(doc)? {
        None => None,
        Some(id) => {
            match Holder::load(ctx, spec.holder, &doc.org, engine::cash::HolderRef::new(id)) {
                Ok(h) => Some(h),
                Err(Error::Validation { messages }) => {
                    errors.extend(messages);
                    None
                }
                Err(e) => return Err(e),
            }
        }
    };
    if let Some(msg) = holder.as_ref().and_then(|h| h.inactive_on(doc.date)) {
        errors.push(FieldError::new(spec.holder.field(), msg));
    }
    // «Без ПДВ» is no rate of an advance: the field does not offer it, a value written past it is
    // refused here, not replaced (`recalc::keep_advance_rate`)
    if doc.header.read(f.advance_vat_rate)? == Some(PaymentVatRate::NonPayer) {
        errors.push(FieldError::new(
            f.advance_vat_rate.name(),
            super::recalc::ADVANCE_NON_PAYER,
        ));
    }
    let Some(op) = spec.op_of(doc)? else {
        let op_code = spec.op_text(doc)?;
        errors.push(FieldError::new(
            spec.op_key(),
            format!(
                "Вид операції «{op_code}» недоступний для документа «{}»",
                spec.label
            ),
        ));
        return Ok(());
    };
    if let Some(h) = &holder
        && h.is_foreign()
        && holder_rate(ctx, h, doc.date)?.is_none()
    {
        errors.push(FieldError::new(
            "date",
            format!(
                "Курс {} на {} не встановлено; задайте курс НБУ в розділі «Курси валют»",
                h.currency,
                kernel::format_date_ua(doc.date)
            ),
        ));
    }
    if op.needs_counterparty() && doc.header.blank_at(f.counterparty) {
        errors.push(FieldError::new(
            f.counterparty.name(),
            format!("Для операції «{}» вкажіть контрагента", op.label()),
        ));
    }
    if op.names_participant() {
        check_dividends(ctx, doc, amount, holder.as_ref(), errors)?;
    }
    if op.needs_employee() && doc.header.blank_at(f.employee) {
        errors.push(FieldError::new(
            f.employee.name(),
            format!("Для операції «{}» вкажіть працівника", op.label()),
        ));
    }
    if let Some(side) = op.side() {
        check_contract(ctx, doc, op, side, holder.as_ref(), errors)?;
        if side == Side::Supplier {
            check_customs(ctx, doc, op, errors)?;
        }
    }
    let financial = op.uses_finance() && is_financial_contract(ctx, doc)?;
    if op.is_financial() && doc.header.blank_at(f.contract) {
        errors.push(FieldError::new(
            f.contract.name(),
            format!(
                "Для операції «{}» вкажіть договір з фінансовими умовами",
                op.label()
            ),
        ));
    }
    if (financial || op.is_financial())
        && amount.is_positive()
        && let Some(h) = &holder
    {
        let rate = if h.is_foreign() {
            holder_rate(ctx, h, doc.date)?
        } else {
            Some(Rate::from_int(1))
        };
        if let Some(rate) = rate {
            match finance_settlement(ctx, doc, op, amount, h, rate, Some(preview_bound(doc))) {
                Ok(_) => {}
                Err(Error::Validation { messages }) => errors.extend(messages),
                Err(e) => return Err(e),
            }
        }
    }
    if let Some(h) = &holder
        && h.is_vat_account()
    {
        check_vat_account_op(ctx, doc, op, errors)?;
    }
    match op {
        Op::TaxPayment if doc.header.blank_at(f.tax) => {
            errors.push(FieldError::new(
                f.tax.name(),
                "Вкажіть податок, що сплачується",
            ));
        }
        Op::TaxPayment => {
            let tax = ctx.catalog_item_of(Tax::CODE, &doc.header.read_req(f.tax)?.id())?;
            // saturate: a tax card without its account is refused by the check below, as a blank one
            let account = tax.data.read(TaxData::F.account)?.map(|a| a.code().to_string()).unwrap_or_default();
            if !ctx.chart()?.is_leaf(&account) || account.is_empty() {
                errors.push(FieldError::new(
                    f.tax.name(),
                    format!(
                        "У довіднику податків для «{}» не вказано субрахунок розрахунків",
                        tax.name
                    ),
                ));
            }
            if spec.holder == HolderKind::Bank {
                tax_payee::check_payee(ctx, doc, &tax, errors)?;
            }
        }
        Op::VatAccountTopup | Op::OwnTransfer => {
            check_transfer(ctx, doc, op, holder.as_ref(), errors)?;
        }
        Op::OtherIncome | Op::OtherExpense => {
            check_corr_account(ctx, doc, holder.as_ref(), errors)?;
        }
        Op::Loan | Op::LoanRepayment if !financial => {
            if let Some(acc) = doc.header.read(f.corr_account)? {
                let acc = acc.code();
                let chart = ctx.chart()?;
                if !(chart.is_under(acc, engine::acc::LONG_TERM_LOANS.code()) || chart.is_under(acc, engine::acc::SHORT_TERM_LOANS.code())) {
                    errors.push(FieldError::new(
                        f.corr_account.name(),
                        format!("Для кредиту (позики) оберіть рахунок класу 50 або 60, а не {acc}"),
                    ));
                } else if !chart.is_leaf(acc) {
                    errors.push(FieldError::new(
                        f.corr_account.name(),
                        format!("Рахунок {acc} має субрахунки; оберіть субрахунок"),
                    ));
                }
            }
        }
        Op::CustomerPayment
        | Op::SupplierRefund
        | Op::Loan
        | Op::CashDeposit
        | Op::BankWithdrawal
        | Op::AccountableReturn
        | Op::LoanCollection
        | Op::InterestReceived
        | Op::LeaseReceipt
        | Op::DepositReturn
        | Op::SupplierPayment
        | Op::CustomerRefund
        | Op::SalaryPayment
        | Op::BankFee
        | Op::AccountableIssue
        | Op::LoanRepayment
        | Op::CashWithdrawal
        | Op::BankDeposit
        | Op::LoanFee
        | Op::LoanIssue
        | Op::LeasePayment
        | Op::DepositPlacement
        | Op::DividendPayment
        // «Відшкодування за еквайрингом» is checked by the invariants of «Надходження на
        // банківський рахунок» (`cash.bank_receipt::invariants`)
        | Op::AcquiringSettlement => {}
    }
    // Controls of Положення НБУ № 148 in the «error» mode of the policy.
    let policy = CashPolicy::for_org(ctx, &doc.org, doc.date)?;
    let mut refused = Vec::new();
    controls::apply(ctx, spec, doc, op, &policy, Control::Error, &mut refused)?;
    errors.extend(
        refused
            .into_iter()
            .map(engine::notice::Notice::into_field_error),
    );
    // The checks of the type; the checks of the structure of a bank document are its invariants
    // (`cash.bank_payment::invariants`, `cash.bank_receipt::invariants`), run by the pipeline after
    // these.
    if let Some(check) = spec.check {
        check(doc, errors);
    }
    Ok(())
}

/// «Виплата дивідендів»: the participant, the hryvnia holder (the dividends are accrued in
/// hryvnias, the document «Нарахування дивідендів»), not more than is left to pay
/// ([`dividends::excess_message`]).
fn check_dividends(
    ctx: &dyn PostingReads,
    doc: &Document,
    amount: Amount,
    holder: Option<&Holder>,
    errors: &mut Vec<FieldError>,
) -> Result<()> {
    let f = MoneyShared::F;
    let Some(participant) = id_at(&doc.header, f.counterparty)? else {
        errors.push(FieldError::new(
            f.counterparty.name(),
            format!(
                "Для операції «{}» вкажіть контрагента",
                Op::DividendPayment.label()
            ),
        ));
        return Ok(());
    };
    if let Some(h) = holder
        && h.is_foreign()
    {
        errors.push(FieldError::new(
            h.kind.field(),
            format!(
                "Дивіденди нараховано в гривні: виплачуйте їх з гривневого {} (зараз {})",
                match h.kind {
                    HolderKind::Bank => "рахунку",
                    HolderKind::Cash => "каси",
                },
                h.currency
            ),
        ));
        return Ok(());
    }
    if !amount.is_positive() {
        return Ok(());
    }
    let participant = Ref::new(participant);
    let left = dividends::due(ctx, &doc.org, participant, preview_bound(doc))?;
    if let Some(text) = dividends::excess_message(ctx, participant, amount, left)? {
        errors.push(FieldError::new(AMOUNT, text));
    }
    Ok(())
}

fn check_contract(
    ctx: &dyn PostingReads,
    doc: &Document,
    op: Op,
    side: Side,
    holder: Option<&Holder>,
    errors: &mut Vec<FieldError>,
) -> Result<()> {
    let f = MoneyShared::F;
    let Some(contract_id) = id_at(&doc.header, f.contract)? else {
        // Saving did not fill in the «Основний договір». The rule of the field itself says why
        // before this text (a debt or an advance under another contract, a nonresident, no right to
        // create contracts; `SaveBlankFn`, the posting). This message remains for the cases the
        // rule has no reason for (a currency account: the main contract is in hryvnias).
        let text = format!(
            "Для операції «{}» вкажіть договір: за ним визначається борг і аванс",
            op.label()
        );
        errors.push(FieldError::new(f.contract.name(), text));
        return Ok(());
    };
    let contract = ctx.catalog_item_of(Contract::CODE, &contract_id)?;
    if contract.org.as_ref() != Some(&doc.org) {
        errors.push(FieldError::new(
            f.contract.name(),
            format!("Договір «{}» укладено іншою організацією", contract.name),
        ));
    }
    if let Some(cp) = id_at(&doc.header, f.counterparty)?
        && contract
            .data
            .read(ContractData::F.counterparty)?
            .map(|r| r.id())
            != Some(cp)
    {
        errors.push(FieldError::new(
            f.contract.name(),
            engine::choice::fill_placeholder(
                "Договір «{value}» укладено з іншим контрагентом",
                "value",
                &contract.name,
            ),
        ));
    }
    let kind = contract
        .data
        .read(ContractData::F.kind)?
        // saturate: a contract without its kind fits no side: the check below refuses it
        .unwrap_or_default();
    if !ctx.settlements().kind_fits(&kind, side) {
        let what = match side {
            Side::Customer => "з покупцем",
            Side::Supplier => "з постачальником",
        };
        errors.push(FieldError::new(
            f.contract.name(),
            format!(
                "Операція «{}» потребує договору {what}, а «{}» має інший вид",
                op.label(),
                contract.name
            ),
        ));
    }
    if let Some(h) = holder {
        let currency = currency_code(
            ctx,
            contract
                .data
                .read(ContractData::F.currency)?
                .map(|r| r.id()),
        )?;
        if currency != h.currency {
            errors.push(FieldError::new(
                f.contract.name(),
                format!(
                    "Валюта договору «{}» ({currency}) не збігається з валютою {} «{}» ({})",
                    contract.name,
                    match h.kind {
                        HolderKind::Bank => "рахунку",
                        HolderKind::Cash => "каси",
                    },
                    h.name,
                    h.currency
                ),
            ));
        }
    }
    Ok(())
}

/// A payment to the customs (or a refund from it) is not a settlement with a supplier. The customs
/// payments of a customs declaration (duty, excise, import VAT) are settled on 377 «Розрахунки з
/// іншими дебіторами». 371 «Розрахунки за виданими авансами» holds the advances paid to other
/// enterprises for a supply, so on it the customs would remain a «supplier with an advance» beside
/// its 377 (Інструкція № 291, субрах. 371, 377). The customs is the counterparty that a customs
/// declaration of the organization names (`Cap::CustomsImport`, its field referencing a
/// counterparty).
fn check_customs(
    ctx: &dyn PostingReads,
    doc: &Document,
    op: Op,
    errors: &mut Vec<FieldError>,
) -> Result<()> {
    let Some(cp) = id_at(&doc.header, MoneyShared::F.counterparty)? else {
        return Ok(());
    };
    let app = ctx.app();
    for ty in app.documents_with(Cap::CustomsImport) {
        let Some(meta) = app.document_meta(&ty) else {
            continue;
        };
        for field in meta
            .fields
            .iter()
            .filter(|f| f.ref_type.as_deref() == Some("counterparty"))
        {
            let mut filter = DocFilter {
                org: Some(doc.org),
                types: Some(vec![ty.clone()]),
                include_deleted: Some(false),
                ascending: true,
                limit: Some(1),
                ..Default::default()
            };
            // A counterparty field of a customs declaration: a key of search of its type.
            filter.where_.push(engine::typed::KeyFilter::named(
                field.name.clone(),
                engine::typed::KeyCond::Eq(json!(cp)),
            ));
            let Some(declaration) = ctx.first_document(&filter)? else {
                continue;
            };
            let name = ctx
                .catalog_item_opt(&cp)?
                .map(|c| c.name)
                // saturate: a counterparty without a name shows blank
                .unwrap_or_default();
            let other = match op.direction() {
                crate::model::ops::Direction::Out => Op::OtherExpense,
                crate::model::ops::Direction::In => Op::OtherIncome,
            };
            errors.push(FieldError::new(
                OP_KEY,
                format!(
                    "«{name}» — митниця ({} {} від {}): розрахунки з митницею ведуться на 377 «Розрахунки з іншими дебіторами», а вид «{}» провів би платіж як розрахунки з постачальником на 631 / 371 (Інструкція № 291, субрахунки 371, 377). Оберіть вид «{}» і рахунок 377 з митницею й договором в аналітиці",
                    meta.label,
                    declaration.number,
                    kernel::format_date_ua(declaration.date),
                    op.label(),
                    other.label()
                ),
            ));
            return Ok(());
        }
    }
    Ok(())
}

fn check_transfer(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    op: Op,
    holder: Option<&Holder>,
    errors: &mut Vec<FieldError>,
) -> Result<()> {
    let target_field = MoneyShared::F.target_bank_account;
    let target_key = target_field.name();
    let Some(target_id) = id_at(&doc.header, target_field)? else {
        errors.push(FieldError::new(
            target_key,
            "Вкажіть рахунок зарахування коштів",
        ));
        return Ok(());
    };
    let target = match Holder::load(
        ctx,
        HolderKind::Bank,
        &doc.org,
        engine::cash::HolderRef::new(target_id),
    ) {
        Ok(t) => t,
        Err(Error::Validation { messages }) => {
            errors.extend(
                messages
                    .into_iter()
                    .map(|m| FieldError::new(target_key, m.message)),
            );
            return Ok(());
        }
        Err(e) => return Err(e),
    };
    if let Some(msg) = target.inactive_on(doc.date) {
        errors.push(FieldError::new(target_key, msg));
    }
    let Some(h) = holder else { return Ok(()) };
    if target.id == h.id {
        errors.push(FieldError::new(
            target_key,
            "Рахунок зарахування збігається з рахунком списання",
        ));
    }
    if target.currency != h.currency {
        errors.push(FieldError::new(
            target_key,
            format!(
                "Валюта рахунку зарахування ({}) відрізняється від валюти рахунку списання ({}); для обміну валют використайте документ «Купівля валюти»",
                target.currency, h.currency
            ),
        ));
    }
    if op == Op::VatAccountTopup {
        if !target.is_vat_account() {
            errors.push(FieldError::new(
                target_key,
                format!(
                    "Рахунок «{}» не є електронним рахунком у СЕА ПДВ; оберіть рахунок виду «Електронний рахунок у СЕА ПДВ»",
                    target.name
                ),
            ));
        }
        if h.is_vat_account() {
            errors.push(FieldError::new(
                BankAmount::F.bank_account.name(),
                "Поповнення СЕА ПДВ здійснюється з поточного рахунку",
            ));
        }
    }
    Ok(())
}

/// Checks the operation of a payment from the VAT electronic administration account (СЕА ПДВ): it
/// allows VAT payments to the budget, transfers to own accounts (п. 200¹.5 ПКУ) and the other income
/// and expense (`Op::OtherIncome`, `Op::OtherExpense`), and rejects the rest. The other income has
/// lawful sources without an operation of their own (п. 200¹.4 ПКУ: the settlement of the tariff
/// difference, the VAT overpaid that the budget returns, the money seized for the VAT debt). An
/// account the law does not know there gives a warning (`controls::vat_account_other_warning`).
fn check_vat_account_op(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    op: Op,
    errors: &mut Vec<FieldError>,
) -> Result<()> {
    match op {
        Op::TaxPayment => {
            let f = MoneyShared::F;
            if let Some(tax) = id_at(&doc.header, f.tax)? {
                let tax = ctx.catalog_item_of(Tax::CODE, &tax)?;
                if tax.code != VAT_TAX {
                    errors.push(FieldError::new(
                        f.tax.name(),
                        format!(
                            "З електронного рахунку ПДВ можна сплатити лише ПДВ, а не «{}»",
                            tax.name
                        ),
                    ));
                }
            }
        }
        Op::OwnTransfer | Op::OtherIncome | Op::OtherExpense => {}
        Op::CustomerPayment
        | Op::SupplierRefund
        | Op::Loan
        | Op::CashDeposit
        | Op::BankWithdrawal
        | Op::AccountableReturn
        | Op::AcquiringSettlement
        | Op::LoanCollection
        | Op::InterestReceived
        | Op::LeaseReceipt
        | Op::DepositReturn
        | Op::SupplierPayment
        | Op::CustomerRefund
        | Op::SalaryPayment
        | Op::BankFee
        | Op::VatAccountTopup
        | Op::AccountableIssue
        | Op::LoanRepayment
        | Op::CashWithdrawal
        | Op::BankDeposit
        | Op::LoanFee
        | Op::LoanIssue
        | Op::LeasePayment
        | Op::DepositPlacement
        | Op::DividendPayment => errors.push(FieldError::new(
            OP_KEY,
            format!(
                "Операція «{}» недоступна для електронного рахунку в СЕА ПДВ",
                op.label()
            ),
        )),
    }
    Ok(())
}

fn check_corr_account(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    holder: Option<&Holder>,
    errors: &mut Vec<FieldError>,
) -> Result<()> {
    let f = MoneyShared::F;
    let corr = f.corr_account.name();
    let Some(code) = doc.header.read(f.corr_account)? else {
        errors.push(FieldError::new(
            corr,
            "Для операції «Інше» вкажіть кореспондуючий рахунок",
        ));
        return Ok(());
    };
    let code = code.code().to_string();
    let chart = ctx.chart()?;
    let Some(acc) = chart.get(&code) else {
        return Ok(()); // reported by the generic validation
    };
    if !chart.is_leaf(&code) {
        errors.push(FieldError::new(
            corr,
            format!("Рахунок {code} має субрахунки; оберіть субрахунок"),
        ));
    }
    if acc.off_balance || code == engine::acc::OPENING_BALANCES.code() {
        errors.push(FieldError::new(
            corr,
            format!("Рахунок {code} не може кореспондувати з рахунком грошових коштів"),
        ));
    }
    let used = corr_subs(doc)?
        .iter()
        .rposition(|s| !s.is_empty())
        .map(|i| i + 1)
        // saturate: no subconto entered, so none is used
        .unwrap_or(0);
    if used > acc.subconto.len() {
        errors.push(FieldError::new(
            f.corr_sub1.name(),
            format!(
                "Рахунок {code} має {} вид(и) аналітики, заповнено {used}",
                acc.subconto.len()
            ),
        ));
    }
    // A corresponding account kept in a shared register follows the same rules as a manual entry
    // (the subconto of the register, a contract with the counterparty; no stock accounts).
    let registers = RegisterAccounts::load(ctx, &doc.org, doc.date)?;
    let subs = row_subs_of(doc)?;
    let side = engine::register_side::Side {
        account: &code,
        subs: &subs,
        // «Інша операція» has no row field of a mirror (a local tax is not paid by it)
        row: None,
        net: Amount::ZERO,
        qty: None,
        cur: engine::register_side::SideCur::Unknown,
    };
    let fields = SideFields {
        account: corr,
        prefix: CORR_SUB_PREFIX,
        label: "",
    };
    for p in side_problems(ctx, &registers, Place::MoneyDoc, fields, side, None, None)? {
        if !p.warning {
            errors.push(FieldError::new(p.field, p.message));
        }
    }
    if let Some(h) = holder {
        check_corr_contract_currency(ctx, acc, &subs, h, errors)?;
    }
    Ok(())
}

/// The contract in the subconto of the corresponding account of «Інша операція» must be in the
/// currency of the money holder, like the contract of a payment ([`check_contract`]): the amount of
/// the document is in the currency of the holder, and the settlements under the contract are kept
/// in the contract's currency (П(С)БО 21 п. 4, 5). Otherwise 1 000 USD on Кт 362 under a contract
/// in EUR would reduce the debt by 1 000 EUR.
fn check_corr_contract_currency(
    ctx: &dyn engine::BoundedReads,
    acc: &engine::accounts::Account,
    subs: &[Option<String>; 3],
    holder: &Holder,
    errors: &mut Vec<FieldError>,
) -> Result<()> {
    let f = MoneyShared::F;
    let Some(i) = acc.subconto_index(Contract::CODE) else {
        return Ok(());
    };
    let Some(id) = subs
        .get(i)
        .cloned()
        .flatten()
        // saturate(input): the subconto of the corresponding account of the document being saved:
        // the generic check of the save names a malformed one (1001)
        .and_then(|s| Id::parse(&s).ok())
    else {
        return Ok(());
    };
    // The subconto of the kind «contract» of the account.
    let Some(contract) = ctx.catalog_item_opt(&id)? else {
        return Ok(());
    };
    let currency = engine::fx::currency_of(ctx, &contract)?;
    if currency != holder.currency {
        errors.push(FieldError::new(
            [f.corr_sub1, f.corr_sub2, f.corr_sub3][i].name(),
            format!(
                "Валюта договору «{}» ({currency}) не збігається з валютою {} «{}» ({})",
                contract.name,
                match holder.kind {
                    HolderKind::Bank => "рахунку",
                    HolderKind::Cash => "каси",
                },
                holder.name,
                holder.currency
            ),
        ));
    }
    Ok(())
}
