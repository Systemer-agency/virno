//! The ports the module provides: the payments under financial contracts and the current part of
//! long-term liabilities (`engine::ports::DebtSettlement`), so that the money documents of the cash
//! module and the closing post them without depending on this crate; the dividends of the
//! participants (`PersonIncome`, `DividendPayments`, [`person_income`]) for the 4ДФ of the payroll
//! and the tax on withdrawn capital of the closing; the objects of the finance leases
//! ([`leased_assets`]) for the depreciation of an entrepreneur.

pub mod debt_settlement;
pub mod leased_assets;
pub mod person_income;

use engine::prelude::*;

pub use debt_settlement::FinanceService;
pub use leased_assets::LeasedObjects;
pub use person_income::DividendsService;

/// Provides the module's ports. Bank documents that post through them move the debt and interest
/// registers through extensions of those document types ([`crate::extensions::debt_on_bank`]).
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.contribute::<dyn engine::ports::DebtSettlement>(FinanceService);
    m.contribute::<dyn engine::ports::PersonIncome>(DividendsService);
    m.contribute::<dyn engine::ports::DividendPayments>(DividendsService);
    m.contribute::<dyn engine::ports::LeasedAssets>(LeasedObjects);
}
