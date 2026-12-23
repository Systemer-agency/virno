//! `migration.preview {org, date?, files, sheets?, accounts?, options?}` makes the same run as
//! `migration.import` inside a dry run and returns what would be created, matched and updated, the
//! conflicts, errors and warnings, the account map, the balances of our accounts and the hash of
//! the plan. Nothing is kept, so the call is not an operation in the change journal
//! (`AUDIT = Skip`).

use engine::access::ProcAction;
use engine::prelude::*;
use engine::usecase::{Access, Trial};

use super::MigrationInput;
use crate::access::PROCESSOR;
use crate::report::MigrationReport;

pub struct Preview;

impl Trial for Preview {
    /// A whole file of an import: a computation (`x-holdsWriter`).
    const CLASS: engine::usecase::TrialClass = engine::usecase::TrialClass::Computation;
    const NAME: &'static str = "migration.preview";
    const DESCRIPTION: &'static str = "Попередній перегляд перенесення без збереження";
    /// A read by the processor's screen (a dry run keeps nothing) takes its `VIEW`.
    const ACCESS: Access = Access::processor(PROCESSOR, ProcAction::View);
    /// An unknown organization or reference.
    const ERRORS: &'static [engine::usecase::ErrorCode] = &[engine::usecase::ErrorCode::NotFound];
    const WORKFLOW: engine::usecase::Workflow = engine::usecase::Workflow {
        requires: &["migration.analyze"],
        next: &["migration.import"],
        ..engine::usecase::Workflow::NONE
    };
    const LABELS: &'static [(&'static str, &'static str)] = super::LABELS;
    type Input = crate::request::Files<MigrationInput>;
    type Output = MigrationReport;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        crate::request::Files(input): crate::request::Files<MigrationInput>,
        ctx: &mut WriteCtx<'_>,
    ) -> Result<MigrationReport> {
        let req = super::request(&ctx.read(), input, true)?;
        // A dry run: nothing of the run is kept.
        crate::run::run(ctx, &req).map(|o| o.json)
    }
}
