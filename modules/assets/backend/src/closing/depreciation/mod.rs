//! Closing step `assets.depreciation` (order 20): monthly accounting depreciation (Dt expense account
//! Ct 131/132/133) and tax depreciation (register `assets.tax_depreciation`) of all assets in use.

pub mod accrual;
pub mod period;

use engine::acc;
use engine::prelude::*;

use engine::{Gate, RuleScope};
use period::compute_period;

/// Code of the closing step (and the source of its movements).
pub const STEP_CODE: &str = "assets.depreciation";

/// The closing step.
pub struct DepreciationStep;

impl ClosingStep for DepreciationStep {
    fn version(&self) -> u32 {
        1
    }
    fn code(&self) -> &str {
        STEP_CODE
    }

    fn label(&self) -> &str {
        "Нарахування амортизації"
    }

    fn order(&self) -> u32 {
        20
    }

    fn posts_to(&self) -> &[&str] {
        // Dt expense account of the card (groups::EXPENSE_ACCOUNTS) Ct 131/132/133
        const {
            &[
                acc::DEPRECIATION.code(),
                acc::PRODUCTION.code(),
                acc::OVERHEADS.code(),
                acc::ADMINISTRATIVE_EXPENSES.code(),
                acc::SELLING_EXPENSES.code(),
                acc::OTHER_OPERATING_EXPENSE_ITEMS.code(),
            ]
        }
    }

    /// The tax depreciation of the month (ПКУ п. 138.3).
    fn registers(&self) -> &[&str] {
        &[crate::registers::REG_TAX]
    }

    /// The closing screen opens the preview of the step's accrual («Розрахунок за активами»: the
    /// amounts by the plans of the cards).
    fn processors(&self) -> &[&str] {
        &[crate::sections::DEPRECIATION_PREVIEW]
    }

    fn scope(&self) -> StepScope {
        StepScope::EveryMonth
    }

    fn run(&self, cx: &mut StepCtx<'_, '_>, org: &Id, period: Period) -> Result<StepOutcome> {
        let read = cx.read();
        let calc = compute_period(&read, org, period)?;
        let movements = calc.movements(&read, period)?;
        let mut diagnostics = calc.diagnostics;
        // The rules of the registry check the asset accounts against the state of the asset and the
        // capital investments (in one check).
        diagnostics.extend(cx.check_rules(
            org,
            period,
            &RuleScope::rules(&[
                crate::rules::CARD_REGISTER_LEDGER_AGREE,
                crate::rules::CAPITAL_INVESTMENT_CLEARED,
            ]),
            Gate::Close,
        )?);
        let skipped = movements.is_empty() && diagnostics.is_empty();
        Ok(StepOutcome {
            movements,
            diagnostics,
            skipped,
        })
    }
}
