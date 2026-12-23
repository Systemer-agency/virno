//! The closing module's JSON-RPC methods (`closing.*`) as use cases: the profit tax, the tax
//! losses, the tax on withdrawn capital and the declaration. The orchestrator methods
//! (`closing.month.list`, `closing.month.preview`, `closing.month.close`, `closing.month.reopen`,
//! `closing.year.close`, `closing.impact.start`) belong to the core closing
//! (`engine::closing::usecases`).

mod capital_withdrawal_fill;
mod capital_withdrawal_kind_list;
mod capital_withdrawal_tax_get;
mod declaration_get;
mod doubtful_debt_assessment_fill;
mod prior_year_income_set;
mod regime_get;
mod tax_loss_get;
mod tax_loss_set;

pub use capital_withdrawal_fill::CapitalWithdrawalFill;
pub use capital_withdrawal_kind_list::CapitalWithdrawalKindList;
pub use capital_withdrawal_tax_get::CapitalWithdrawalTaxGet;
pub use declaration_get::{ProfitTaxDeclarationGet, ProfitTaxDeclarationInput};
pub use doubtful_debt_assessment_fill::DoubtfulDebtAssessmentFill;
pub use prior_year_income_set::{PriorYearIncomeSet, SetPriorYearIncomeInput};
pub use regime_get::ProfitTaxRegimeGet;
pub use tax_loss_get::TaxLossGet;
pub use tax_loss_set::{SetTaxLossInput, TaxLossSet};

/// `{org, year}` of the year methods and the year range 2000–2100 (shared with the core).
pub use engine::closing::usecases::{OrgYearInput, check_year};

use engine::prelude::*;

/// 1004 unless `org` is an organization.
pub(crate) fn require_org(ctx: &ReadCtx<'_>, org: &Id) -> Result<()> {
    if ctx
        .catalog_item_opt(org)?
        .is_none_or(|i| i.catalog_type != "organization")
    {
        return Err(Error::not_found(
            "organization",
            org,
            "Організацію не знайдено",
        ));
    }
    Ok(())
}

pub fn register(m: &mut ModuleBuilder<'_>) {
    m.usecase(TaxLossGet)
        .usecase(TaxLossSet)
        .usecase(ProfitTaxDeclarationGet)
        .usecase(ProfitTaxRegimeGet)
        .usecase(PriorYearIncomeSet)
        .usecase(CapitalWithdrawalTaxGet)
        .usecase(CapitalWithdrawalKindList)
        .usecase(DoubtfulDebtAssessmentFill)
        .usecase(CapitalWithdrawalFill);
}
