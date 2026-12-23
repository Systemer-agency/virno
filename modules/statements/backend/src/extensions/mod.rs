//! Extensions of objects the module does not own:
//!
//! * [`statistics`]: the section «Статистика» of the cards `item`, `contract`, `employee`,
//!   `expense_item`, `fixed_asset` (the attributes of the form № 1-підприємництво);
//! * [`organization`]: the warning on the organization card when its set of statements is simpler
//!   than the category of the enterprise (X12);
//! * [`loan_use`]: the use of the borrowed money on the card `contract`, which sets the line of the
//!   interest paid in the cash flow statement.

pub mod loan_use;
pub mod organization;
pub mod statistics;

use engine::ModuleBuilder;

/// Registers the extensions in a fixed order for each target.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.extend::<crate::queries::survey::attrs::ItemStat>()
        .extend::<crate::queries::survey::attrs::ContractStat>()
        .extend::<crate::queries::survey::attrs::EmployeeStat>()
        .extend::<crate::queries::survey::attrs::ExpenseItemStat>()
        .extend::<crate::queries::survey::attrs::FixedAssetStat>()
        .extend::<organization::StatementsOfOrganization>()
        .extend::<loan_use::ContractLoanUse>();
}
