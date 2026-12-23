//! «Надходження на банківський рахунок» as a structure, like
//! [`crate::documents::bank_payment::model`]: the header [`BankReceiptHeader`] and the operation
//! [`BankReceiptOp`] with the fields of each operation. The operations are those of [`super::OPS`],
//! in the same order, with the codes and labels of the shared [`Op`].

use crate::documents::money_common::shared::MoneyShared;
use engine::cash::HolderKind;
use engine::cash::PaidDealView;
use engine::kinds::{
    BankAccount, Contract, Counterparty, Employee, ExpenseItem, InvoiceForPayment, Kved,
};
use engine::links::Pays;
use engine::prelude::*;
use engine::typed::{Account, ByCap, DocFields, DocOperation, Link, Ref, SubcontoValue};
use engine::vat::PaymentVatRate;
use kernel::CurAmount;

use super::BANK_RECEIPT;
use crate::documents::money_common::model::{BankRequisites, MoneyTail, MoneyTotals};
use crate::documents::money_common::{INVOICE_FIELD, contract_choices, corr_account_choices};
use crate::model::ops::Op;

engine::document_kind!(
    /// «Надходження на банківський рахунок».
    pub BankReceipt = "cash.bank_receipt"
);
engine::typed_document!(BankReceipt => header = BankReceiptHeader, totals = MoneyTotals);

/// The header of «Надходження на банківський рахунок».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct BankReceiptHeader {
    #[field(key, label = HolderKind::Bank.label())]
    pub bank_account: Ref<BankAccount>,
    #[field(
        key,
        label = "Вид операції",
        op,
        fields_after = amount,
        default_value(json!(BankReceiptOpKind::CustomerPayment.code()))
    )]
    pub operation: BankReceiptOp,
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
}

/// The operation of «Надходження на банківський рахунок» with its fields.
#[derive(DocOperation, Debug, Clone, PartialEq)]
#[op_fields(
    order(
        counterparty,
        contract,
        invoice,
        gross_amount,
        fee,
        period_from,
        period_to,
        vat_rate,
        advance_vat_rate,
        vat_amount,
        employee,
        fee_expense_item,
        kved,
        interest_amount,
        principal_amount,
        corr_account,
        corr_sub1,
        corr_sub2,
        corr_sub3
    ),
    keys(employee)
)]
pub enum BankReceiptOp {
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
        #[field(label = "Договір", meta = |f| contract_choices(f, &BANK_RECEIPT))]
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
        /// The activity that a single tax payer's income belongs to
        /// ([`crate::documents::money_common::kved_field`]).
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
    #[op(code = Op::Loan.code(), label = Op::Loan.label())]
    Loan {
        #[field(party(role = LENDER, settles))]
        counterparty: Ref<Counterparty>,
        contract: Option<Ref<Contract>>,
        #[field(
            label = "Кореспондуючий рахунок",
            hint = "Для операцій «Інше» і кредитів (порожньо — 601/602)",
            meta = corr_account_choices,
            facet = "Облік"
        )]
        corr_account: Option<Account>,
    },
    #[op(code = Op::CashDeposit.code(), label = Op::CashDeposit.label())]
    CashDeposit,
    #[op(code = Op::AccountableReturn.code(), label = Op::AccountableReturn.label())]
    AccountableReturn {
        #[field(label = "Працівник", party(role = ACCOUNTABLE_PERSON))]
        employee: Ref<Employee>,
    },
    /// The bank reimburses card sales kept on 333 less its commission.
    #[op(code = Op::AcquiringSettlement.code(), label = Op::AcquiringSettlement.label())]
    AcquiringSettlement {
        #[field(
            label = "Сума операцій за картками",
            hint = "Відшкодування за еквайрингом: продажі мінус повернення на картки за період",
            facet = "Еквайринг"
        )]
        gross_amount: Option<Amount>,
        #[field(
            label = "Комісія банку (еквайринг)",
            hint = "Сума на рахунок = сума операцій − комісія",
            facet = "Еквайринг"
        )]
        fee: Option<Amount>,
        #[field(label = "Операції з", facet = "Еквайринг")]
        period_from: Option<Date>,
        #[field(label = "Операції по", facet = "Еквайринг")]
        period_to: Option<Date>,
        #[field(
            label = "Стаття витрат (комісія)",
            hint = "Для відшкодування за еквайрингом; порожньо — «Комісія за еквайринг»",
            facet = "Еквайринг"
        )]
        fee_expense_item: Option<Ref<ExpenseItem>>,
        kved: Option<Ref<Kved>>,
    },
    #[op(code = Op::LoanCollection.code(), label = Op::LoanCollection.label())]
    LoanCollection {
        #[field(party(role = BORROWER, settles))]
        counterparty: Ref<Counterparty>,
        contract: Ref<Contract>,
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
    },
    #[op(code = Op::InterestReceived.code(), label = Op::InterestReceived.label())]
    /// The interest is paid by a borrower or by the bank of a deposit, by the contract: the
    /// counterparty has no role here (`Op::counterparty_role`).
    InterestReceived {
        counterparty: Ref<Counterparty>,
        contract: Ref<Contract>,
        interest_amount: Option<Amount>,
        principal_amount: Option<Amount>,
    },
    #[op(code = Op::LeaseReceipt.code(), label = Op::LeaseReceipt.label())]
    LeaseReceipt {
        #[field(party(role = LESSEE, settles))]
        counterparty: Ref<Counterparty>,
        contract: Ref<Contract>,
        kved: Option<Ref<Kved>>,
    },
    #[op(code = Op::DepositReturn.code(), label = Op::DepositReturn.label())]
    DepositReturn {
        #[field(party(role = BANK, settles))]
        counterparty: Ref<Counterparty>,
        contract: Ref<Contract>,
    },
    #[op(code = Op::OtherIncome.code(), label = Op::OtherIncome.label())]
    OtherIncome {
        kved: Option<Ref<Kved>>,
        corr_account: Option<Account>,
        #[field(label = "Аналітика 1", ctor = subconto(Self::F.corr_account, 1), facet = "Облік")]
        corr_sub1: Option<SubcontoValue>,
        #[field(label = "Аналітика 2", ctor = subconto(Self::F.corr_account, 2), facet = "Облік")]
        corr_sub2: Option<SubcontoValue>,
        #[field(label = "Аналітика 3", ctor = subconto(Self::F.corr_account, 3), facet = "Облік")]
        corr_sub3: Option<SubcontoValue>,
    },
}

/// Choice links for the paid invoice of a customer receipt (this type and the ПКО): filtered by the
/// payment's counterparty and, softly, by its contract.
pub(crate) fn invoice_choices(f: FieldMeta) -> FieldMeta {
    f.choice(
        ChoiceParam::field(
            PaidDealView::F.counterparty.name(),
            MoneyShared::F.counterparty,
        )
        .message("Рахунок {value} виставлено іншому контрагенту"),
    )
    .choice(
        ChoiceParam::field(PaidDealView::F.contract.name(), MoneyShared::F.contract)
            .soft()
            .message("Рахунок {value} виставлено за іншим договором"),
    )
}

impl crate::documents::money_common::MoneyOpKind for BankReceiptOpKind {
    const FIELD: engine::typed::FieldId<Self> = BankReceiptHeader::F.operation.any();
    fn op(self) -> Op {
        BankReceiptOpKind::op(self)
    }
}

impl BankReceiptOpKind {
    /// The shared operation of the money documents (their posting is by [`Op`]).
    pub fn op(self) -> Op {
        match self {
            BankReceiptOpKind::CustomerPayment => Op::CustomerPayment,
            BankReceiptOpKind::SupplierRefund => Op::SupplierRefund,
            BankReceiptOpKind::Loan => Op::Loan,
            BankReceiptOpKind::CashDeposit => Op::CashDeposit,
            BankReceiptOpKind::AccountableReturn => Op::AccountableReturn,
            BankReceiptOpKind::AcquiringSettlement => Op::AcquiringSettlement,
            BankReceiptOpKind::LoanCollection => Op::LoanCollection,
            BankReceiptOpKind::InterestReceived => Op::InterestReceived,
            BankReceiptOpKind::LeaseReceipt => Op::LeaseReceipt,
            BankReceiptOpKind::DepositReturn => Op::DepositReturn,
            BankReceiptOpKind::OtherIncome => Op::OtherIncome,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_operations_are_the_operations_of_the_type() {
        let ops: Vec<Op> = BankReceiptOpKind::ALL.iter().map(|k| k.op()).collect();
        assert_eq!(ops, super::super::OPS);
        for k in BankReceiptOpKind::ALL {
            assert_eq!(k.code(), k.op().code());
        }
    }
}
