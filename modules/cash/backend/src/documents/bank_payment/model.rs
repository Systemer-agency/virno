//! «Списання з банківського рахунку» as a structure: the header [`BankPaymentHeader`] and the
//! operation [`BankPaymentOp`], whose variants hold the fields only that operation has. The
//! metadata of the form is generated from them (the same as the hand-written one,
//! `money_common::meta::tests`). The type gives a tax payment its tax and a salary payment its
//! employee.
//!
//! The operations are those of [`super::OPS`], in its order, with the codes and labels of the
//! shared [`Op`] (the four money documents are posted by `Op`): [`BankPaymentOpKind::op`].

use engine::cash::HolderKind;
use engine::kinds::{BankAccount, Contract, Counterparty, Employee, ExpenseItem, Tax};
use engine::meta::Condition;
use engine::prelude::*;
use engine::typed::{Account, DocFields, DocOperation, FieldEnum, Ref, SubcontoValue};
use engine::vat::PaymentVatRate;
use kernel::CurAmount;

use super::BANK_PAYMENT;
use crate::documents::money_common::model::{BankRequisites, MoneyTail, MoneyTotals};
use crate::documents::money_common::{contract_choices, corr_account_choices};
use crate::model::ops::Op;

engine::document_kind!(
    /// «Списання з банківського рахунку».
    pub BankPayment = "cash.bank_payment"
);
engine::typed_document!(BankPayment => header = BankPaymentHeader, totals = MoneyTotals);

/// The header of «Списання з банківського рахунку».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct BankPaymentHeader {
    #[field(key, label = HolderKind::Bank.label())]
    pub bank_account: Ref<BankAccount>,
    #[field(
        key,
        label = "Вид операції",
        op,
        fields_after = amount,
        default_value(json!(BankPaymentOpKind::SupplierPayment.code()))
    )]
    pub operation: BankPaymentOp,
    #[field(
        label = "Сума",
        hint = "У валюті рахунку (каси)",
        facet = "Сума",
        currency_of = Self::F.bank_account
    )]
    pub amount: CurAmount,
    #[field(flatten)]
    pub tail: MoneyTail,
    #[field(flatten)]
    pub requisites: BankRequisites,
    /// Who pays the charges of the payment providers for a payment in a foreign currency (Положення
    /// НБУ № 216, п. 14 пп. 9). The payer chooses, and the norm has no default, so a blank value is
    /// marked on the form by hand. Shown only for an account in a foreign currency.
    #[field(
        label = "Комісії",
        hint = "Платіж у валюті: хто сплачує комісії банків (Положення НБУ № 216, п. 14 пп. 9). Порожньо — позначають на бланку вручну",
        visible_when(Condition::field_in(MoneyTail::F.foreign_holder, &["true"])),
        facet = "Платіжна інструкція"
    )]
    pub charges: Option<PaymentCharges>,
}

/// How the charges of a payment instruction in a foreign currency are paid (Положення НБУ № 216,
/// п. 14 пп. 9: «за рахунок платника (DEBT) або отримувача (CRED) або платника та отримувача
/// (SHAR)»).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaymentCharges {
    #[value(code = "DEBT", label = "DEBT — за рахунок платника")]
    Debt,
    #[value(code = "CRED", label = "CRED — за рахунок отримувача")]
    Cred,
    #[value(code = "SHAR", label = "SHAR — платника та отримувача")]
    Shar,
}

/// The operation of «Списання з банківського рахунку» with its fields.
#[derive(DocOperation, Debug, Clone, PartialEq)]
#[op_fields(
    order(
        counterparty,
        contract,
        vat_rate,
        advance_vat_rate,
        vat_amount,
        employee,
        dividends_due,
        tax,
        expense_item,
        target_bank_account,
        interest_amount,
        principal_amount,
        corr_account,
        corr_sub1,
        corr_sub2,
        corr_sub3
    ),
    keys(employee, target_bank_account)
)]
pub enum BankPaymentOp {
    #[op(code = Op::SupplierPayment.code(), label = Op::SupplierPayment.label())]
    SupplierPayment {
        /// The counterparty, filled from the contract while blank. It is the party of the deal, and
        /// its role depends on the operation (`Op::counterparty_role`).
        #[field(
            label = "Контрагент",
            ctor = engine::core_catalogs::counterparty_ref("contract"),
            party(role = SUPPLIER, settles)
        )]
        counterparty: Ref<Counterparty>,
        /// A contract with this counterparty, of the operation's kind, in the account's currency.
        #[field(label = "Договір", meta = |f| contract_choices(f, &BANK_PAYMENT))]
        contract: Ref<Contract>,
        /// The VAT is singled out only in settlements with counterparties.
        #[field(
            label = "Ставка ПДВ",
            derived("cash.paymentVatRate", &["operation", "counterparty", "contract", "corrAccount"]),
            hint = "Заповнює програма: продавець не платник ПДВ на дату — «Без ПДВ»; договір без ПДВ — «Звільнено»; експорт — 0 %; інакше 20 %",
            facet = "Податки"
        )]
        vat_rate: Option<PaymentVatRate>,
        /// The rate of the part above the debt of the contract (an advance): shown by
        /// `fieldStates` only while the payment settles a debt and exceeds it.
        #[field(
            label = "Ставка ПДВ авансу",
            hint = "Ставка суми понад борг за договором (аванс); ставка боргу на аванс не переходить",
            facet = "Податки"
        )]
        advance_vat_rate: Option<PaymentVatRate>,
        #[field(
            label = "У т. ч. ПДВ, грн",
            read_only,
            hint = "Рахується із суми в гривні за ставкою ПДВ",
            facet = "Податки"
        )]
        vat_amount: Option<Amount>,
    },
    #[op(code = Op::CustomerRefund.code(), label = Op::CustomerRefund.label())]
    CustomerRefund {
        #[field(party(role = BUYER, settles))]
        counterparty: Ref<Counterparty>,
        contract: Ref<Contract>,
        vat_rate: Option<PaymentVatRate>,
        vat_amount: Option<Amount>,
    },
    /// The payee of the payment instruction is the counterparty chosen here (the Treasury body, the
    /// ДПС with its IBAN) or the details of the tax (`tax_payee::check_payee`), so the field is
    /// shown but not required.
    #[op(code = Op::TaxPayment.code(), label = Op::TaxPayment.label())]
    TaxPayment {
        #[field(party(role = TREASURY, settles))]
        counterparty: Option<Ref<Counterparty>>,
        // The budget of a local tax («Громада») is a field of `mod-localtax`, added after `tax` by
        // capability (`document_extension_fields`).
        #[field(label = "Податок")]
        tax: Ref<Tax>,
    },
    #[op(code = Op::SalaryPayment.code(), label = Op::SalaryPayment.label())]
    SalaryPayment {
        /// Whether the employee works on the date is not filtered here: the predicate
        /// `@employedOn` belongs to the payroll module, which this module does not require.
        #[field(label = "Працівник", party(role = EMPLOYEE))]
        employee: Ref<Employee>,
    },
    #[op(code = Op::BankFee.code(), label = Op::BankFee.label())]
    BankFee {
        #[field(
            label = "Стаття витрат",
            hint = "Для банківської комісії; порожньо — «Банківські послуги»",
            facet = "Облік"
        )]
        expense_item: Option<Ref<ExpenseItem>>,
    },
    #[op(code = Op::VatAccountTopup.code(), label = Op::VatAccountTopup.label())]
    VatAccountTopup {
        /// The error texts are those of `money_common::validate::check_transfer`.
        #[field(
            label = "Рахунок зарахування",
            hint = "Для поповнення СЕА ПДВ і переказів між власними рахунками",
            meta = super::target_account_choices
        )]
        target_bank_account: Ref<BankAccount>,
    },
    #[op(code = Op::OwnTransfer.code(), label = Op::OwnTransfer.label())]
    OwnTransfer {
        target_bank_account: Ref<BankAccount>,
    },
    #[op(code = Op::AccountableIssue.code(), label = Op::AccountableIssue.label())]
    AccountableIssue {
        #[field(party(role = ACCOUNTABLE_PERSON))]
        employee: Ref<Employee>,
    },
    #[op(code = Op::LoanRepayment.code(), label = Op::LoanRepayment.label())]
    LoanRepayment {
        #[field(party(role = LENDER, settles))]
        counterparty: Ref<Counterparty>,
        /// Not required for a loan under an ordinary contract.
        contract: Option<Ref<Contract>>,
        /// The interest and the principal of a payment under a contract with financial terms.
        #[field(
            label = "У т. ч. відсотки",
            read_only,
            hint = "Рахується за договором з фінансовими умовами: платіж спершу погашає нараховані відсотки (ЦКУ ст. 534)",
            facet = "Сума"
        )]
        interest_amount: Option<Amount>,
        #[field(
            label = "У т. ч. основна сума",
            read_only,
            hint = "Рахується: сума платежу мінус відсотки",
            facet = "Сума"
        )]
        principal_amount: Option<Amount>,
        /// The loan account (601/602 if blank); its subconto are the counterparty and the contract
        /// of the form.
        #[field(
            label = "Кореспондуючий рахунок",
            hint = "Для операцій «Інше» і кредитів (порожньо — 601/602)",
            meta = corr_account_choices,
            facet = "Облік"
        )]
        corr_account: Option<Account>,
    },
    #[op(code = Op::CashWithdrawal.code(), label = Op::CashWithdrawal.label())]
    CashWithdrawal,
    #[op(code = Op::LoanFee.code(), label = Op::LoanFee.label())]
    LoanFee {
        #[field(party(role = LENDER, settles))]
        counterparty: Ref<Counterparty>,
        contract: Ref<Contract>,
    },
    #[op(code = Op::LoanIssue.code(), label = Op::LoanIssue.label())]
    LoanIssue {
        #[field(party(role = BORROWER, settles))]
        counterparty: Ref<Counterparty>,
        contract: Ref<Contract>,
    },
    #[op(code = Op::LeasePayment.code(), label = Op::LeasePayment.label())]
    LeasePayment {
        #[field(party(role = LESSOR, settles))]
        counterparty: Ref<Counterparty>,
        contract: Ref<Contract>,
        interest_amount: Option<Amount>,
        principal_amount: Option<Amount>,
    },
    #[op(code = Op::DepositPlacement.code(), label = Op::DepositPlacement.label())]
    DepositPlacement {
        #[field(party(role = BANK, settles))]
        counterparty: Ref<Counterparty>,
        contract: Ref<Contract>,
    },
    /// The participant the dividends are paid to, without a contract (the subconto of 671).
    #[op(code = Op::DividendPayment.code(), label = Op::DividendPayment.label())]
    DividendPayment {
        #[field(party(role = PARTICIPANT, settles))]
        counterparty: Ref<Counterparty>,
        /// The dividends left to pay to the participant before the document
        /// ([`crate::documents::money_common::dividends::due`]); the full text is in the help:
        /// the budget of `rpc.discover`.
        #[field(
            label = "Залишок до виплати",
            read_only,
            hint = "Кредитове сальдо 671 за учасником",
            facet = "Сума"
        )]
        dividends_due: Option<Amount>,
    },
    #[op(code = Op::OtherExpense.code(), label = Op::OtherExpense.label())]
    OtherExpense {
        corr_account: Option<Account>,
        #[field(label = "Аналітика 1", ctor = subconto(Self::F.corr_account, 1), facet = "Облік")]
        corr_sub1: Option<SubcontoValue>,
        #[field(label = "Аналітика 2", ctor = subconto(Self::F.corr_account, 2), facet = "Облік")]
        corr_sub2: Option<SubcontoValue>,
        #[field(label = "Аналітика 3", ctor = subconto(Self::F.corr_account, 3), facet = "Облік")]
        corr_sub3: Option<SubcontoValue>,
    },
}

impl crate::documents::money_common::MoneyOpKind for BankPaymentOpKind {
    const FIELD: engine::typed::FieldId<Self> = BankPaymentHeader::F.operation.any();
    fn op(self) -> Op {
        BankPaymentOpKind::op(self)
    }
}

impl BankPaymentOpKind {
    /// The shared operation of the money documents (their posting is by [`Op`]).
    pub fn op(self) -> Op {
        match self {
            BankPaymentOpKind::SupplierPayment => Op::SupplierPayment,
            BankPaymentOpKind::CustomerRefund => Op::CustomerRefund,
            BankPaymentOpKind::TaxPayment => Op::TaxPayment,
            BankPaymentOpKind::SalaryPayment => Op::SalaryPayment,
            BankPaymentOpKind::BankFee => Op::BankFee,
            BankPaymentOpKind::VatAccountTopup => Op::VatAccountTopup,
            BankPaymentOpKind::OwnTransfer => Op::OwnTransfer,
            BankPaymentOpKind::AccountableIssue => Op::AccountableIssue,
            BankPaymentOpKind::LoanRepayment => Op::LoanRepayment,
            BankPaymentOpKind::CashWithdrawal => Op::CashWithdrawal,
            BankPaymentOpKind::LoanFee => Op::LoanFee,
            BankPaymentOpKind::LoanIssue => Op::LoanIssue,
            BankPaymentOpKind::LeasePayment => Op::LeasePayment,
            BankPaymentOpKind::DepositPlacement => Op::DepositPlacement,
            BankPaymentOpKind::DividendPayment => Op::DividendPayment,
            BankPaymentOpKind::OtherExpense => Op::OtherExpense,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The operations of the structure are those of [`super::super::OPS`], in its order.
    #[test]
    fn the_operations_are_the_operations_of_the_type() {
        let ops: Vec<Op> = BankPaymentOpKind::ALL.iter().map(|k| k.op()).collect();
        assert_eq!(ops, super::super::OPS);
        for k in BankPaymentOpKind::ALL {
            assert_eq!(k.code(), k.op().code());
        }
    }
}
