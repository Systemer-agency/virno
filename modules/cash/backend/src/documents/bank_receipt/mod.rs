//! «Надходження на банківський рахунок» (`cash.bank_receipt`): money received on a bank account of the
//! organization (Дт 311/312/313 Кт …). The posting, the checks and the fields it shares with the
//! other money documents are in [`crate::documents::money_common`]; the type has no print form
//! (the bank's statement is the primary document).

mod invariants;
pub mod model;

use engine::cash::HolderKind;
use engine::typed::FieldSet;

use crate::documents::money_common::{MONEY_MOVES, MoneyDocSpec, OpAccess};
use crate::model::ops::Op;

/// Operations of «Надходження на банківський рахунок».
///
/// «Повернення підзвітної суми»: the unspent remainder of an advance issued to a card may be
/// returned to the current account (ПКУ пп. 170.9.3, before 01.04.2023 пп. 170.9.2: the remainder
/// is returned within the deadline of the advance report); the advance report form looks for the
/// settling document here as well.
pub const OPS: &[Op] = &[
    Op::CustomerPayment,
    Op::SupplierRefund,
    Op::Loan,
    Op::CashDeposit,
    Op::AccountableReturn,
    Op::AcquiringSettlement,
    Op::LoanCollection,
    Op::InterestReceived,
    Op::LeaseReceipt,
    Op::DepositReturn,
    Op::OtherIncome,
];

/// «Надходження на банківський рахунок».
pub const BANK_RECEIPT: MoneyDocSpec = MoneyDocSpec {
    code: "cash.bank_receipt",
    label: "Надходження на банківський рахунок",
    plural: "Надходження на банківський рахунок",
    prefix: "НР-",
    holder: HolderKind::Bank,
    ops: OPS,
    based_on: &["cash.advance_report"],
    moves: MONEY_MOVES,
    header: <model::BankReceiptHeader as FieldSet>::field_metas,
    op: OpAccess::of::<model::BankReceiptOpKind>(),
    kved: true,
    recalc: Some(crate::documents::bank_payment::purpose::fill_iban),
    check: None,
    state: None,
};
