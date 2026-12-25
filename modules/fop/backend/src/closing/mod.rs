//! Closing steps of the module.
//!
//! | order | code | what |
//! |---:|---|---|
//! | 15 | `fop.income_check` | classification of receipts, non-monetary settlements, consistency |
//! | 16 | `fop.limit_check` | use of the income limit (п. 291.4, 293.4 ПКУ) |
//! | 17 | `fop.staff_check` | employees of groups 1–2, services of the 2nd group |
//! | after 17 | `fop.lease_depreciation` | the depreciation of a leased object in the expenses of a ФОП on the general system |
//! | 64 | `fop.single_tax` | Дт 949 (98) Кт 641 — ЄП |
//! | 65 | `fop.military_levy` | Дт 949 Кт 642 — ВЗ ФОП і юрособи 3 групи |
//! | 66 | `fop.esv_self` | Дт 949 Кт 651 — ЄСВ за себе |
//! | 67 | `fop.general_pdfo` | Дт 949 Кт 641 / 642 — ПДФО і ВЗ ФОП на загальній системі |
//!
//! Accruals go to 949 before step 70 closes it to 79. The scope of every step is a month;
//! the quarter of the 3rd group is checked inside the step.

mod fop_esv_self;
mod fop_general_pdfo;
mod fop_income_check;
mod fop_lease_depreciation;
mod fop_limit_check;
mod fop_military_levy;
mod fop_single_tax;
mod fop_staff_check;

pub use fop_esv_self::EsvSelfStep;
pub use fop_general_pdfo::GeneralPdfoStep;
pub use fop_income_check::IncomeCheck;
pub use fop_lease_depreciation::LeaseDepreciationStep;
pub use fop_limit_check::LimitCheck;
pub use fop_military_levy::MilitaryLevyStep;
pub use fop_single_tax::SingleTaxStep;
pub use fop_staff_check::StaffCheck;

use crate::model::taxes::{FopExpense, FopTax};
use engine::prelude::*;

// Whether the organization has a status (a single tax payer status) in a month.
use crate::registers::fop_income::{active_in as active, single_in};

/// Registers the closing steps in the order of the closing.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.closing_step(IncomeCheck)
        .closing_step(LimitCheck)
        .closing_step(StaffCheck)
        .closing_step(LeaseDepreciationStep)
        .closing_step(SingleTaxStep)
        .closing_step(MilitaryLevyStep)
        .closing_step(EsvSelfStep)
        .closing_step(GeneralPdfoStep);
}

fn date(d: Date) -> String {
    d.format("%d.%m.%Y").to_string()
}

/// The tax with the account of its settlements (its card in «Податки та збори») and
/// the expense item of its accrual.
fn ids(
    r: &ReadCtx<'_>,
    tax: FopTax,
    item: FopExpense,
) -> Result<(engine::core_catalogs::TaxSettlement, Id)> {
    Ok((
        engine::core_catalogs::require_tax_settlement(r, tax.code())?,
        item.item(r)?.id,
    ))
}

/// Дт `dr` Кт the settlement account of `tax` (from its card).
fn accrual(
    out: &mut StepOutcome,
    dr: &str,
    expense_item: Option<Id>,
    tax: &engine::core_catalogs::TaxSettlement,
    amount: Amount,
    content: String,
) {
    let mut e = tax.credit(dr, amount).content(content);
    if let Some(i) = expense_item {
        e = e.dr_subs([i]);
    }
    out.movements.entry(e);
}
