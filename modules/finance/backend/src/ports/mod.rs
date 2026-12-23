//! The ports the module provides. Payments under financial contracts and the current part of
//! long-term liabilities (`engine::ports::DebtSettlement`) let the cash module's money documents
//! and the closing post them without depending on this crate. Participants' dividends
//! (`PersonIncome`, `DividendPayments`, [`person_income`]) feed the payroll 4ДФ and the closing's
//! tax on withdrawn capital.

pub mod debt_settlement;
pub mod person_income;

use engine::prelude::*;

pub use debt_settlement::FinanceService;
pub use person_income::DividendsService;

/// Provides the module's ports. Bank documents that post through them move the debt and interest
/// registers through extensions of those document types ([`crate::extensions::debt_on_bank`]).
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.contribute::<dyn engine::ports::DebtSettlement>(FinanceService);
    m.contribute::<dyn engine::ports::PersonIncome>(DividendsService);
    m.contribute::<dyn engine::ports::DividendPayments>(DividendsService);
}
