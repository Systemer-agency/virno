//! «Прибутковий касовий ордер» as a structure, like the bank documents
//! ([`crate::documents::bank_receipt::model`]): the header [`CashReceiptHeader`] and the operation
//! [`CashReceiptOp`] with the fields of each operation. The operations are those of [`super::OPS`],
//! in the same order, with the codes and labels of the shared [`Op`].

use engine::cash::HolderKind;
use engine::kinds::{CashDesk, Contract, Counterparty, Employee, InvoiceForPayment, Kved};
use engine::links::Pays;
use engine::prelude::*;
use engine::typed::{Account, ByCap, DocFields, DocOperation, FieldEnum, Link, Ref, SubcontoValue};
use engine::vat::PaymentVatRate;
use kernel::CurAmount;

use super::CASH_RECEIPT;
use crate::documents::bank_receipt::model::invoice_choices;
use crate::documents::money_common::model::{MoneyTail, MoneyTotals};
use crate::documents::money_common::{INVOICE_FIELD, contract_choices, corr_account_choices};
use crate::model::ops::Op;

engine::document_kind!(
    /// «Прибутковий касовий ордер».
    pub CashReceipt = "cash.receipt"
);
engine::typed_document!(CashReceipt => header = CashReceiptHeader, totals = MoneyTotals);

/// What the cash received from the bank is for (п. 18 розд. II Положення НБУ № 148). Cash received
/// for the payments of п. 18 may stay above the cash desk limit for five working days, including
/// the day of receipt, less what has been paid out and returned.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum CashPurpose {
    #[value(
        code = "PAYROLL",
        label = "Оплата праці, пенсії, стипендії, дивіденди — зберігається понад ліміт 5 робочих днів"
    )]
    Payroll,
    #[value(code = "OTHER", label = "Інші виплати — видаються того самого дня")]
    Other,
}

/// The header of «Прибутковий касовий ордер».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct CashReceiptHeader {
    #[field(label = HolderKind::Cash.label())]
    pub cash_desk: Ref<CashDesk>,
    #[field(
        key,
        label = "Вид операції",
        op,
        fields_after = amount,
        default_value(json!(CashReceiptOpKind::CustomerPayment.code()))
    )]
    pub operation: CashReceiptOp,
    /// In the currency of the cash desk. A currency cash desk holds its money in that currency, and
    /// its orders are made «за зразком» (Положення НБУ № 148 розд. I п. 1).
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
    pub requisites: CashReceiptRequisites,
}

/// The details of a ПКО other than the amount (КО-1, Положення НБУ № 148 розд. III п. 25).
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct CashReceiptRequisites {
    #[field(label = "Прийнято від")]
    pub received_from: Option<String>,
    #[field(label = "Підстава", facet = "Підстава")]
    pub basis: Option<String>,
    #[field(label = "Додаток", facet = "Підстава")]
    pub attachment: Option<String>,
}

/// The operation of «Прибутковий касовий ордер» with its fields.
#[derive(DocOperation, Debug, Clone, PartialEq)]
#[op_fields(
    order(
        counterparty,
        contract,
        invoice,
        vat_rate,
        advance_vat_rate,
        vat_amount,
        employee,
        cash_purpose,
        kved,
        corr_account,
        corr_sub1,
        corr_sub2,
        corr_sub3
    ),
    keys(employee)
)]
pub enum CashReceiptOp {
    #[op(code = Op::CustomerPayment.code(), label = Op::CustomerPayment.label())]
    CustomerPayment {
        /// The deal party, with its role set by the operation (`Op::counterparty_role`); filled
        /// from the contract and from the paid invoice while blank.
        #[field(
            label = "Контрагент",
            ctor = engine::core_catalogs::counterparty_ref("contract"),
            meta = |f: FieldMeta| f.fill_from(INVOICE_FIELD, "counterparty"),
            party(role = BUYER, settles)
        )]
        counterparty: Ref<Counterparty>,
        #[field(label = "Договір", meta = |f| contract_choices(f, &CASH_RECEIPT))]
        contract: Ref<Contract>,
        /// The invoice for payment of the customer (a document of another module, by its
        /// capability).
        #[field(
            label = "Рахунок на оплату",
            hint = "Рахунок покупцю, який оплачується",
            meta = invoice_choices
        )]
        invoice: Option<Link<Pays, ByCap<InvoiceForPayment>>>,
        #[field(
            label = "Ставка ПДВ",
            derived("cash.paymentVatRate", &["operation", "counterparty", "contract", "invoice", "corrAccount"]),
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
        /// The activity that a single tax payer's income belongs to (row 10 of the single tax
        /// return). Shown only for a single tax payer (`MoneyDoc::field_states`).
        #[field(
            label = "Вид діяльності (КВЕД)",
            hint = "Рядок 10 декларації ЄП; порожньо — основний вид діяльності"
        )]
        kved: Option<Ref<Kved>>,
    },
    #[op(code = Op::SupplierRefund.code(), label = Op::SupplierRefund.label())]
    SupplierRefund {
        #[field(party(role = SUPPLIER, settles))]
        counterparty: Ref<Counterparty>,
        contract: Ref<Contract>,
        vat_rate: Option<PaymentVatRate>,
        vat_amount: Option<Amount>,
    },
    #[op(code = Op::AccountableReturn.code(), label = Op::AccountableReturn.label())]
    AccountableReturn {
        #[field(label = "Працівник", party(role = ACCOUNTABLE_PERSON))]
        employee: Ref<Employee>,
    },
    /// Cash received from the bank, with its purpose.
    #[op(code = Op::BankWithdrawal.code(), label = Op::BankWithdrawal.label())]
    BankWithdrawal {
        #[field(
            label = "Призначення готівки",
            hint = "п. 18 розд. II Положення НБУ № 148: на оплату праці — залишок не рахується в ліміті 5 робочих днів"
        )]
        cash_purpose: Option<CashPurpose>,
    },
    #[op(code = Op::OtherIncome.code(), label = Op::OtherIncome.label())]
    OtherIncome {
        kved: Option<Ref<Kved>>,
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

impl crate::documents::money_common::MoneyOpKind for CashReceiptOpKind {
    const FIELD: engine::typed::FieldId<Self> = CashReceiptHeader::F.operation.any();
    fn op(self) -> Op {
        CashReceiptOpKind::op(self)
    }
}

impl CashReceiptOpKind {
    /// The shared operation of the money documents (their posting is by [`Op`]).
    pub fn op(self) -> Op {
        match self {
            CashReceiptOpKind::CustomerPayment => Op::CustomerPayment,
            CashReceiptOpKind::SupplierRefund => Op::SupplierRefund,
            CashReceiptOpKind::AccountableReturn => Op::AccountableReturn,
            CashReceiptOpKind::BankWithdrawal => Op::BankWithdrawal,
            CashReceiptOpKind::OtherIncome => Op::OtherIncome,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_operations_are_the_operations_of_the_type() {
        let ops: Vec<Op> = CashReceiptOpKind::ALL.iter().map(|k| k.op()).collect();
        assert_eq!(ops, super::super::OPS);
        for k in CashReceiptOpKind::ALL {
            assert_eq!(k.code(), k.op().code());
        }
    }
}
