//! `inventory.costing.check {org, reverseKeyOrder?}` compares the stored incremental cost with a
//! full recalculation (nothing is changed: the recalculation runs in a dry run). `reverseKeyOrder`
//! runs the recalculation with the keys of one moment in reverse order; the cost must not depend on
//! it.

use engine::access::ProcAction;
use engine::prelude::*;
use engine::usecase::ErrorCode;
use engine::usecase::{Access, Trial};

use super::VERIFY_COSTING;
use crate::calculators::costing::{self, VerifyReport};

engine::input! {
    #[derive(Debug)]
    pub struct VerifyCostingInput {
        org: ["required", "uuid"],
        reverseKeyOrder: [{"default": false}, "boolean"],
    }
}

pub struct InventoryCostingCheck;

impl Trial for InventoryCostingCheck {
    /// A full recalculation of the costing: a computation (`x-holdsWriter`).
    const CLASS: engine::usecase::TrialClass = engine::usecase::TrialClass::Computation;
    const NAME: &'static str = VERIFY_COSTING;
    /// Access to the method of the processor «Перевірити собівартість»: it stores nothing, so
    /// `VIEW`.
    const ACCESS: Access = Access::processor("inventory.costing.check", ProcAction::View);
    const DESCRIPTION: &'static str =
        "Перевірка: собівартість, розрахована під час проведення, проти повного перерахунку";
    const WORKFLOW: engine::usecase::Workflow = engine::usecase::Workflow {
        next: &["inventory.costing.recalculate"],
        ..engine::usecase::Workflow::NONE
    };
    const LABELS: &'static [(&'static str, &'static str)] = &[(
        "reverseKeyOrder",
        "Перерахувати у зворотному порядку ключів (контроль незалежності від порядку)",
    )];
    /// No such organization (1004).
    const ERRORS: &'static [ErrorCode] = &[ErrorCode::NotFound];
    type Input = VerifyCostingInput;
    type Output = VerifyReport;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, input: VerifyCostingInput, ctx: &mut WriteCtx<'_>) -> Result<VerifyReport> {
        ctx.catalog_item_of(
            <engine::kinds::Organization as engine::typed::Kind>::CODE,
            &input.org,
        )?;
        let org = *input.org;
        let order = if input.reverse_key_order {
            costing::KeyOrder::Reversed
        } else {
            costing::KeyOrder::Natural
        };
        // The business date before the scope of the calculator, which forbids reading it.
        let today = ctx.today();
        // The full recalculation in a dry run through the scope of the calculator.
        ctx.derived(engine::stock::COSTING, &org, |d| {
            costing::verify_in(d, &org, today, order)
        })
    }
}
