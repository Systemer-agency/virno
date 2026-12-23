//! «Видатковий касовий ордер» (`cash.expense`, ВКО): money paid out of a cash desk of the
//! organization (Дт … Кт 301/302). What it shares with the other money documents is in
//! [`crate::documents::money_common`]. Its number comes from the core's sequence of cash orders
//! (`engine::cash::orders`), shared with other modules; its print form is КО-2
//! (`cash.payment_order`).

pub mod model;

pub mod print {
    pub mod cash_payment_order;
}

use engine::cash::HolderKind;
use engine::typed::FieldSet;

use crate::documents::money_common::{MONEY_MOVES, MoneyDocSpec, OpAccess};
use crate::model::ops::Op;

/// Operations of «Видатковий касовий ордер».
pub const OPS: &[Op] = &[
    Op::SupplierPayment,
    Op::CustomerRefund,
    Op::AccountableIssue,
    Op::SalaryPayment,
    Op::BankDeposit,
    Op::DividendPayment,
    Op::OtherExpense,
];

/// «Видатковий касовий ордер».
pub const CASH_EXPENSE: MoneyDocSpec = MoneyDocSpec {
    code: "cash.expense",
    label: "Видатковий касовий ордер",
    plural: "Видаткові касові ордери",
    prefix: "ВКО-",
    holder: HolderKind::Cash,
    ops: OPS,
    based_on: &["cash.advance_report"],
    moves: MONEY_MOVES,
    header: <model::CashExpenseHeader as FieldSet>::field_metas,
    op: OpAccess::of::<model::CashExpenseOpKind>(),
    kved: false,
    recalc: None,
    check: None,
    state: None,
};
