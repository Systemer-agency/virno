//! Calculators of the module: `fop.income` keeps the income book.

pub mod fop_income;

use engine::extension::RegisterKey;
use engine::prelude::*;

use crate::registers::fop_expense::ExpenseRecord;
use crate::registers::fop_income::IncomeRecord;

/// Registers the calculators and the registers they write on behalf of the documents of other
/// modules. The income book and the paid expenses are on every document that moves money, that is,
/// the recorders of the core register `money_nature`, which the calculator follows (money
/// documents, a Z-report, a manual operation, a salary payout …).
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.calculator(fop_income::IncomeCalculator);
    m.moves_with(
        RegisterKey::of::<engine::cash::NatureRecord>(),
        &[
            RegisterKey::of::<IncomeRecord>(),
            RegisterKey::of::<ExpenseRecord>(),
        ],
    );
}
