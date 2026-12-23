//! «Видатковий касовий ордер» as a structure, like the bank documents
//! ([`crate::documents::bank_payment::model`]): the header [`CashExpenseHeader`] and the operation
//! [`CashExpenseOp`] with the fields of each operation. The operations are those of [`super::OPS`],
//! in the same order, with the codes and labels of the shared [`Op`].

use engine::cash::HolderKind;
use engine::kinds::{CashDesk, Contract, Counterparty, Employee};
use engine::prelude::*;
use engine::typed::{Account, DocFields, DocOperation, Ref, SubcontoValue};
use engine::vat::PaymentVatRate;
use kernel::CurAmount;

use super::CASH_EXPENSE;
use crate::documents::money_common::model::{MoneyTail, MoneyTotals};
use crate::documents::money_common::{contract_choices, corr_account_choices};
use crate::model::ops::Op;

engine::document_kind!(
    /// «Видатковий касовий ордер».
    pub CashExpense = "cash.expense"
);
engine::typed_document!(CashExpense => header = CashExpenseHeader, totals = MoneyTotals);

/// The header of «Видатковий касовий ордер».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct CashExpenseHeader {
    #[field(label = HolderKind::Cash.label())]
    pub cash_desk: Ref<CashDesk>,
    #[field(
        key,
        label = "Вид операції",
        op,
        fields_after = amount,
        default_value(json!(CashExpenseOpKind::SupplierPayment.code()))
    )]
    pub operation: CashExpenseOp,
    #[field(
        label = "Сума",
        hint = "У валюті рахунку (каси)",
        facet = "Сума",
        currency_of = Self::F.cash_desk
    )]
    pub amount: CurAmount,
    #[field(flatten)]
    pub tail: MoneyTail,
    #[field(flatten)]
    pub requisites: CashExpenseRequisites,
}

/// The details of a ВКО other than the amount (КО-2, Положення НБУ № 148 розд. III п. 25).
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct CashExpenseRequisites {
    #[field(label = "Видати", derived("cash.issuedTo", &["operation", "counterparty"]))]
    pub issued_to: Option<String>,
    #[field(label = "Підстава", facet = "Підстава")]
    pub basis: Option<String>,
    #[field(label = "Додаток", facet = "Підстава")]
    pub attachment: Option<String>,
    #[field(label = "За документом (посвідчення особи)", facet = "Підстава")]
    pub id_document: Option<String>,
}

/// The operation of «Видатковий касовий ордер» with its fields.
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
        corr_account,
        corr_sub1,
        corr_sub2,
        corr_sub3
    ),
    keys(employee)
)]
pub enum CashExpenseOp {
    #[op(code = Op::SupplierPayment.code(), label = Op::SupplierPayment.label())]
    SupplierPayment {
        /// The counterparty (the deal party), with its role set by the operation
        /// (`Op::counterparty_role`); filled from the contract while blank.
        #[field(
            label = "Контрагент",
            ctor = engine::core_catalogs::counterparty_ref("contract"),
            party(role = SUPPLIER, settles)
        )]
        counterparty: Ref<Counterparty>,
        /// A contract of the counterparty, of the operation's kind, in the currency of the cash
        /// desk.
        #[field(label = "Договір", meta = |f| contract_choices(f, &CASH_EXPENSE))]
        contract: Ref<Contract>,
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
    #[op(code = Op::AccountableIssue.code(), label = Op::AccountableIssue.label())]
    AccountableIssue {
        /// Whether the employee works on the date is not filtered here: the predicate
        /// `@employedOn` belongs to the payroll module, which this module does not require.
        #[field(label = "Працівник", party(role = ACCOUNTABLE_PERSON))]
        employee: Ref<Employee>,
    },
    #[op(code = Op::SalaryPayment.code(), label = Op::SalaryPayment.label())]
    SalaryPayment {
        #[field(party(role = EMPLOYEE))]
        employee: Ref<Employee>,
    },
    #[op(code = Op::BankDeposit.code(), label = Op::BankDeposit.label())]
    BankDeposit,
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
        #[field(
            label = "Кореспондуючий рахунок",
            hint = "Для операцій «Інше» і кредитів (порожньо — 601/602)",
            meta = corr_account_choices,
            facet = "Облік"
        )]
        corr_account: Option<Account>,
        #[field(label = "Аналітика 1", ctor = subconto(Self::F.corr_account, 1), facet = "Облік")]
        corr_sub1: Option<SubcontoValue>,
        #[field(label = "Аналітика 2", ctor = subconto(Self::F.corr_account, 2), facet = "Облік")]
        corr_sub2: Option<SubcontoValue>,
        #[field(label = "Аналітика 3", ctor = subconto(Self::F.corr_account, 3), facet = "Облік")]
        corr_sub3: Option<SubcontoValue>,
    },
}

impl crate::documents::money_common::MoneyOpKind for CashExpenseOpKind {
    const FIELD: engine::typed::FieldId<Self> = CashExpenseHeader::F.operation.any();
    fn op(self) -> Op {
        CashExpenseOpKind::op(self)
    }
}

impl CashExpenseOpKind {
    /// The shared operation of the money documents (their posting is by [`Op`]).
    pub fn op(self) -> Op {
        match self {
            CashExpenseOpKind::SupplierPayment => Op::SupplierPayment,
            CashExpenseOpKind::CustomerRefund => Op::CustomerRefund,
            CashExpenseOpKind::AccountableIssue => Op::AccountableIssue,
            CashExpenseOpKind::SalaryPayment => Op::SalaryPayment,
            CashExpenseOpKind::BankDeposit => Op::BankDeposit,
            CashExpenseOpKind::DividendPayment => Op::DividendPayment,
            CashExpenseOpKind::OtherExpense => Op::OtherExpense,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_operations_are_the_operations_of_the_type() {
        let ops: Vec<Op> = CashExpenseOpKind::ALL.iter().map(|k| k.op()).collect();
        assert_eq!(ops, super::super::OPS);
        for k in CashExpenseOpKind::ALL {
            assert_eq!(k.code(), k.op().code());
        }
    }
}
