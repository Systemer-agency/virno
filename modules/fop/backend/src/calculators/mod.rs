//! Calculators of the module: `fop.income` keeps the income book, `fop.commission_income` tells it
//! the income from a commission agent that no movement of money shows.

pub mod commission_income;
pub mod fop_income;

use engine::extension::RegisterKey;
use engine::prelude::*;

use crate::registers::fop_expense::ExpenseRecord;
use crate::registers::fop_income::IncomeRecord;
use crate::registers::fop_income_src::IncomeSrcRecord;

/// Registers the calculators and the registers they write on behalf of the documents of other
/// modules. The income book and the paid expenses are on every document that moves money, that is,
/// the recorders of the core register `money_nature`, which the calculator follows (money
/// documents, a Z-report, a manual operation, a salary payout …).
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.calculator(commission_income::CommissionIncomeCalculator);
    m.calculator(fop_income::IncomeCalculator);
    m.moves_with(
        RegisterKey::of::<engine::cash::NatureRecord>(),
        &[
            RegisterKey::of::<IncomeRecord>(),
            RegisterKey::of::<ExpenseRecord>(),
        ],
    );
    // The income from a commission agent — on the documents that settle its debt.
    m.moves_with(
        RegisterKey::of::<engine::settlements::SettlementRecord>(),
        &[
            RegisterKey::of::<IncomeSrcRecord>(),
            RegisterKey::of::<IncomeRecord>(),
        ],
    );
}
