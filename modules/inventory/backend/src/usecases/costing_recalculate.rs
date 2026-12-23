//! `inventory.costing.recalculate {org, from?}` fully recalculates the cost of goods of an
//! organization from a date (by default, from the first open day). A date in the locked period
//! returns error 1002.

use engine::access::ProcAction;
use engine::prelude::*;
use engine::usecase::Access;
use engine::usecase::{DryRun, ErrorCode};

use super::RECALCULATE;
use crate::calculators::costing::{self, RecalcSummary};
use engine::stock::store;

engine::input! {
    #[derive(Debug)]
    pub struct RecalculateInput {
        org: ["required", "uuid"],
        from: "date",
    }
}

/// The moment to recalculate from: the requested date (which must be after the lock date), else the
/// day after the lock date, else the first movement of the organization.
fn start(ctx: &ReadCtx<'_>, org: &Id, from: Option<Date>) -> Result<Option<Moment>> {
    match (from, ctx.lock_date(org)?) {
        (Some(d), Some(lock)) if d <= lock => Err(Error::PeriodLocked {
            date: d,
            lock_date: lock,
            by: None,
            hint: None,
        }),
        (Some(d), _) => Ok(Some(Moment::start_of(d))),
        (None, Some(lock)) => Ok(lock.succ_opt().map(Moment::start_of)),
        (None, None) => store::earliest_moment(ctx, &store::Layouts::of(ctx.app())?, org),
    }
}

pub struct CostingRecalculate;

impl Command for CostingRecalculate {
    const NAME: &'static str = RECALCULATE;
    /// The method of the processor «Повний перерахунок собівартості»: it rewrites the costing, so
    /// `RUN`.
    const ACCESS: Access = Access::processor("inventory.costing.recalculate", ProcAction::Run);
    const DESCRIPTION: &'static str =
        "Повний перерахунок собівартості організації з дати (типово — з першого відкритого дня)";
    const WORKFLOW: engine::usecase::Workflow = engine::usecase::Workflow {
        requires: &["inventory.costing.check"],
        ..engine::usecase::Workflow::NONE
    };
    /// No such organization (1004); `from` in the locked period (1002).
    const ERRORS: &'static [ErrorCode] = &[ErrorCode::NotFound, ErrorCode::PeriodLocked];
    /// It rewrites the derived movements of `stock` and the entries of the cost.
    const EFFECT: WriteEffect = WriteEffect::Ledger;
    const DRY_RUN: DryRun = DryRun::Person;
    type Input = RecalculateInput;
    type Output = RecalcSummary;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, input: RecalculateInput, ctx: &mut WriteCtx<'_>) -> Result<RecalcSummary> {
        let org = *input.org;
        ctx.catalog_item_of(
            <engine::kinds::Organization as engine::typed::Kind>::CODE,
            &org,
        )?;
        let Some(from) = start(&ctx.read(), &org, input.from.map(Valid::into_inner))? else {
            return Ok(RecalcSummary::default());
        };
        // The derived rows of `inventory.costing` through the scope of the calculator.
        let summary = ctx.derived(engine::stock::COSTING, &org, |d| {
            costing::recalculate(d, &org, from)
        })?;
        if summary.changed_entries > 0 {
            ctx.notify(crate::InventoryEntity::Costing, org, "RECALCULATED");
        }
        Ok(summary)
    }
}
