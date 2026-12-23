//! The module's registers: the income book and the paid expenses written by the calculator
//! `fop.income`, the primary registers it watches, and the periodic information registers of the
//! status, the tax holidays and the chosen ЄСВ base. The integrity rules of the book and of the
//! conditions of the single tax sit with their registers (`fop.income_book_matches_receipts`,
//! `fop.non_cash_settlement`, `fop.income_limit` — [`fop.income`]; `fop.group_staff_limits` —
//! [`fop.tax_status`]).
//!
//! One file per register: its code and its description.

pub mod fop_esv_base;
pub mod fop_expense;
pub mod fop_holiday;
pub mod fop_income;
pub mod fop_income_src;
pub mod fop_status_marks;
pub mod fop_tax_status;

pub use fop_esv_base::ESV_BASE_REGISTER;
pub use fop_expense::EXPENSE;
pub use fop_holiday::HOLIDAY_REGISTER;
pub use fop_income::INCOME;
pub use fop_income_src::INCOME_SRC;
pub use fop_status_marks::STATUS_MARKS;
pub use fop_tax_status::STATUS_REGISTER;

use engine::prelude::*;
use engine::typed::InfoRecordValue;

/// A write of a record into an information register of the module on `period`.
pub(crate) fn info_write<R: InfoRecordValue>(record: &R, org: Id, period: Date) -> InfoWrite {
    InfoWrite {
        register: R::CODE.to_string(),
        org: Some(org),
        period,
        dims: record.dims().into_iter().flatten().collect(),
        value: record.value(),
    }
}

/// Registers the accumulation and information registers of the module.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.register(fop_income::def());
    m.register(fop_income_src::def());
    m.register(fop_status_marks::def());
    m.register(fop_expense::def());
    m.register(fop_tax_status::def());
    m.register(fop_holiday::def());
    m.register(fop_esv_base::def());
    // The integrity rules of the book and of the conditions of the single tax (the closing steps
    // call them).
    m.rule(fop_income::IncomeBookMatchesReceipts);
    m.rule(fop_income::NonCashSettlement);
    m.rule(fop_income::IncomeNotInternalTransfer);
    m.rule(fop_income::IncomeLimit);
    m.rule(fop_tax_status::GroupStaffLimits);
}
