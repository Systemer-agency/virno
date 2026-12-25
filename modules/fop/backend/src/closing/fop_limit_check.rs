//! Step 16 `fop.limit_check` «Єдиний податок: ліміт доходу»: the use of the
//! income limit (п. 291.4, 293.4, 293.5, пп. 298.2.3 ПКУ); warnings, the closing is not blocked.

use engine::prelude::*;
use engine::{Gate, RuleScope};

use super::single_in;
use crate::model::status::Timeline;
use crate::queries::limit::platform_income_notice;
use crate::registers::fop_income::INCOME_LIMIT;

pub struct LimitCheck;

impl ClosingStep for LimitCheck {
    fn version(&self) -> u32 {
        1
    }
    fn code(&self) -> &str {
        "fop.limit_check"
    }
    fn label(&self) -> &str {
        "Єдиний податок: ліміт доходу"
    }
    fn order(&self) -> u32 {
        16
    }
    fn scope(&self) -> StepScope {
        StepScope::EveryMonth
    }

    fn run(&self, cx: &mut StepCtx<'_, '_>, org: &Id, period: Period) -> Result<StepOutcome> {
        let t = Timeline::load(&cx.read(), org)?;
        if !single_in(&t, period) {
            return Ok(StepOutcome::skipped());
        }
        // п. 291.4, 293.4 (ФОП), 293.5 (юрособа), пп. 298.2.3 ПКУ; не блокує закриття:
        // the rule of the registry `fop.income_limit` (one check)
        let mut diagnostics =
            cx.check_rules(org, period, &RuleScope::rules(&[INCOME_LIMIT]), Gate::Close)?;
        // What the limit leaves out from 01.01.2027 (п. 292.17 ПКУ).
        diagnostics.extend(
            platform_income_notice(&cx.read(), org, period.last_day())?.map(Diagnostic::from),
        );
        Ok(StepOutcome {
            diagnostics,
            ..Default::default()
        })
    }
}
