//! `vat.taxInvoice.generate {org, period, post?}`: generates a month's tax invoices and adjustments
//! by the first event (п. 187.1 ПКУ), as drafts unless `post` is set.

use engine::access::ProcAction;
use engine::prelude::*;
use engine::usecase::Access;
use engine::usecase::{DryRun, ErrorCode};

use crate::invoices::documents::generator::{self, GenerateResult, Generated};

engine::input! {
    #[derive(Debug)]
    pub struct GenerateTaxInvoicesInput {
        org: ["required", "uuid"],
        period: ["required", "period"],
        post: [{"default": false}, "boolean"],
    }
}

pub struct TaxInvoiceGenerate;

impl Command for TaxInvoiceGenerate {
    const NAME: &'static str = "vat.taxInvoice.generate";
    /// The method of the processor «Сформувати ПН за період» that writes the tax invoices: `RUN`.
    const ACCESS: Access = Access::processor("vat.generate", ProcAction::Run);
    const DESCRIPTION: &'static str = "Сформувати податкові накладні та РК за першою подією";
    const WORKFLOW: engine::usecase::Workflow = engine::usecase::Workflow {
        next: &["vat.erpn.submit"],
        ..engine::usecase::Workflow::NONE
    };
    /// The command writes documents, so it is journaled in the «Документи» group of the change
    /// journal.
    const AUDIT_KIND: Option<engine::audit::AuditKind> = Some(engine::audit::AuditKind::Document);
    /// No such organization (1004); a document dated in a closed period (1002).
    const ERRORS: &'static [ErrorCode] = &[ErrorCode::NotFound, ErrorCode::PeriodLocked];
    /// It saves (and with `post` posts) the tax invoices and adjustments.
    const EFFECT: WriteEffect = WriteEffect::Ledger;
    const DRY_RUN: DryRun = DryRun::Person;
    type Input = GenerateTaxInvoicesInput;
    /// The saved documents, the skipped sources and the warnings; [`generator::answer`] builds the
    /// response.
    type Output = Generated;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<GenerateResult>()
    }

    fn respond(&self, done: &Generated, ctx: &dyn InteractiveReads) -> Result<Value> {
        Ok(serde_json::to_value(generator::answer(ctx, done)?)?)
    }

    fn execute(
        &self,
        input: GenerateTaxInvoicesInput,
        ctx: &mut WriteCtx<'_>,
    ) -> Result<Generated> {
        generator::generate(ctx, &input.org, *input.period, input.post)
    }
}
