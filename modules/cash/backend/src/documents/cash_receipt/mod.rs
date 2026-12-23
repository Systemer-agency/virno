//! «Прибутковий касовий ордер» (`cash.receipt`, ПКО): money received into a cash desk of the
//! organization (Дт 301/302 Кт …). What it shares with the other money documents is in
//! [`crate::documents::money_common`]. Its number comes from the core's sequence of cash orders
//! (`engine::cash::orders`), shared with other modules; its print form is КО-1 with the receipt
//! (`cash.receipt_order`).

pub mod model;

pub mod print {
    pub mod cash_receipt_order;
}

use engine::cash::HolderKind;
use engine::typed::FieldSet;

use crate::documents::money_common::{MONEY_MOVES, MoneyDocSpec, OpAccess};
use crate::model::ops::Op;

/// Operations of «Прибутковий касовий ордер».
pub const OPS: &[Op] = &[
    Op::CustomerPayment,
    Op::SupplierRefund,
    Op::AccountableReturn,
    Op::BankWithdrawal,
    Op::OtherIncome,
];

/// «Прибутковий касовий ордер».
pub const CASH_RECEIPT: MoneyDocSpec = MoneyDocSpec {
    code: "cash.receipt",
    label: "Прибутковий касовий ордер",
    plural: "Прибуткові касові ордери",
    prefix: "ПКО-",
    holder: HolderKind::Cash,
    ops: OPS,
    based_on: &["cash.advance_report"],
    moves: MONEY_MOVES,
    header: <model::CashReceiptHeader as FieldSet>::field_metas,
    op: OpAccess::of::<model::CashReceiptOpKind>(),
    kved: true,
    recalc: None,
    check: None,
    state: None,
};
