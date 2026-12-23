//! «Списання з банківського рахунку» (`cash.bank_payment`): money paid from a bank account of the
//! organization (Дт … Кт 311/312/313). What it shares with the other money documents is in
//! [`crate::documents::money_common`]. This module holds its operations, its own fields (the tax
//! and the local budget of a tax payment, the expense item of a bank fee, the target account of a
//! transfer), the purpose of the payment instruction ([`purpose`]), the payee of a tax payment
//! ([`tax_payee`]), the payee of «Інше списання» from its analytics ([`analytics_payee`]) and its
//! print form, «Платіжна інструкція» (`cash.payment_instruction`).

pub(crate) mod analytics_payee;
mod invariants;
pub mod model;
pub mod purpose;
pub mod tax_payee;

pub mod print {
    pub mod payment_instruction;
}

use engine::cash::{BankAccountData, BankAccountKind, HolderKind};
use engine::meta::Condition;
use engine::prelude::*;
use engine::typed::FieldSet;

use crate::documents::money_common::shared::BankAmount;
use crate::documents::money_common::{MONEY_MOVES, MoneyDocSpec, OP_KEY, OpAccess};
use crate::model::ops::Op;

/// Operations of «Списання з банківського рахунку».
pub const OPS: &[Op] = &[
    Op::SupplierPayment,
    Op::CustomerRefund,
    Op::TaxPayment,
    Op::SalaryPayment,
    Op::BankFee,
    Op::VatAccountTopup,
    Op::OwnTransfer,
    Op::AccountableIssue,
    Op::LoanRepayment,
    Op::CashWithdrawal,
    Op::LoanFee,
    Op::LoanIssue,
    Op::LeasePayment,
    Op::DepositPlacement,
    Op::DividendPayment,
    Op::OtherExpense,
];

/// «Списання з банківського рахунку».
pub const BANK_PAYMENT: MoneyDocSpec = MoneyDocSpec {
    code: "cash.bank_payment",
    label: "Списання з банківського рахунку",
    plural: "Списання з банківського рахунку",
    prefix: "СР-",
    holder: HolderKind::Bank,
    ops: OPS,
    based_on: &["cash.bank_receipt", "cash.advance_report"],
    moves: MONEY_MOVES,
    header: header_fields,
    op: OpAccess::of::<model::BankPaymentOpKind>(),
    kved: false,
    recalc: Some(purpose::recalc),
    // The invariants of the structure (`invariants`) check the purpose of the payment instruction.
    check: None,
    // «Вивантажено в клієнт-банк» in the journal and the form
    state: Some(exported_state),
};

/// The header fields of the structure ([`model::BankPaymentHeader`]), with the purpose of the
/// payment instruction required once an operation is chosen. The form marks it before posting, and
/// posting without it is an error of the invariant (`invariants`, «без нього банк не прийме
/// платіжну інструкцію», Інструкція НБУ № 163, розд. II п. 37), which keeps its own text. The
/// purpose of «Надходження на банківський рахунок» is not required; this is an open question.
fn header_fields() -> Vec<FieldMeta> {
    let purpose = crate::documents::money_common::model::BankRequisites::F
        .purpose
        .name();
    let operation = model::BankPaymentHeader::F.operation.name();
    let mut fields = <model::BankPaymentHeader as FieldSet>::field_metas();
    for f in fields.iter_mut().filter(|f| f.name == purpose) {
        f.required_when = Some(engine::meta::Condition::field_not_in(operation, &[""]));
    }
    fields
}

/// The state «Вивантажено в клієнт-банк» of a payment instruction exported to the client-bank
/// (the register `cash.bank_payment_export`): the day and the format of the last
/// export.
fn exported_state(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<Option<BusinessState>> {
    let Some((day, format)) = crate::registers::bank_payment_export::last_export(
        ctx,
        &doc.org,
        engine::typed::AnyDocRef(doc.id),
    )?
    else {
        return Ok(None);
    };
    let how = match format {
        Some(f) => format!(", {}", f.label()),
        None => String::new(),
    };
    Ok(Some(BusinessState {
        code: "EXPORTED".to_string(),
        label: "Вивантажено в клієнт-банк".to_string(),
        outcome: engine::meta::ValueOutcome::Done,
        hint: Some(format!("{}{how}", kernel::format_date_ua(day))),
    }))
}

/// The choice links of the target account: not the account paid from, the VAT account (СЕА) for
/// a top-up, the currency of the account paid from.
pub(crate) fn target_account_choices(f: FieldMeta) -> FieldMeta {
    let transfers = [Op::VatAccountTopup.code(), Op::OwnTransfer.code()];
    f.choice(
            ChoiceParam::field("$id", BankAmount::F.bank_account)
                .negate()
                .when(Condition::field_in(OP_KEY, &transfers))
                .message("Рахунок зарахування збігається з рахунком списання"),
        )
        .choice(
            ChoiceParam::values(BankAccountData::F.kind.name(), &[BankAccountKind::Vat.code()])
                .when(Condition::field_in(OP_KEY, &[Op::VatAccountTopup.code()]))
                .message("Рахунок «{value}» не є електронним рахунком у СЕА ПДВ; оберіть рахунок виду «Електронний рахунок у СЕА ПДВ»"),
        )
        .choice(
            ChoiceParam::attr("$currencyCode", BankAmount::F.bank_account, "$currencyCode")
                .when(Condition::field_in(OP_KEY, &transfers))
                .message("Валюта рахунку зарахування ({actual}) відрізняється від валюти рахунку списання ({expected}); для обміну валют використайте документ «Купівля валюти»"),
        )
}
