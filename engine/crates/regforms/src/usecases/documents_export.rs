//! `regforms.documents.export {org, period, forms?, scope?}`: the forms of a month's documents (tax
//! invoices J1201016 and adjustments J1201216, or F… of an individual) in one ZIP for import into
//! M.E.Doc. Each file is named by наказ № 729 and written into the journal of submissions; a
//! document exported before is not written again ([`crate::batch`]).

use engine::usecase::{Command, WriteEffect};
use engine::{InteractiveReads, Result, WriteCtx};

use crate::batch::{self, Batch, BatchExported, Scope};

engine::input! {
    pub struct DocumentsExportInput {
        org: ["required", "uuid"],
        period: ["trim", "required", "string"],
        forms: {"list_of": ["trim", "to_uc", {"like": "^[JF][0-9]{7}$"}]},
        scope: {"one_of": Scope},
    }
}

/// `regforms.documents.export`.
pub struct RegformsDocumentsExport;

impl Command for RegformsDocumentsExport {
    const NAME: &'static str = "regforms.documents.export";
    /// `EXPORT` of every form of `forms`; without `forms` the method exports only the forms the
    /// caller may export (`Target::Codes`).
    const ACCESS: engine::usecase::Access = engine::usecase::Access::object(
        &crate::access::REGFORM,
        crate::access::EXPORT,
        engine::usecase::Target::Codes("forms"),
    );
    const DESCRIPTION: &'static str = "ПН і РК за місяць одним ZIP для імпорту в M.E.Doc: файли за наказом № 729, запис у журнал подань без повторів";
    /// An unknown form or organization (1004).
    const ERRORS: &'static [engine::usecase::ErrorCode] = &[engine::usecase::ErrorCode::NotFound];
    const WORKFLOW: engine::usecase::Workflow = engine::usecase::Workflow {
        next: &["regforms.submission.list"],
        ..engine::usecase::Workflow::NONE
    };
    const LABELS: &'static [(&'static str, &'static str)] = super::LABELS;
    /// It writes the files of the documents into the journal of submissions.
    const EFFECT: WriteEffect = WriteEffect::Reporting;
    type Input = DocumentsExportInput;
    /// The documents of the run and their packages; the response is [`batch::answer`].
    type Output = Batch;

    fn result_schema() -> Option<serde_json::Value> {
        engine::usecase::result_schema_of::<BatchExported>()
    }

    fn respond(&self, done: &Batch, ctx: &dyn InteractiveReads) -> Result<serde_json::Value> {
        Ok(serde_json::to_value(batch::answer(ctx, done)?)?)
    }

    fn execute(&self, input: DocumentsExportInput, ctx: &mut WriteCtx<'_>) -> Result<Batch> {
        let period = super::period(&input.period)?;
        batch::export(
            ctx,
            &input.org,
            period,
            &input
                .forms
                // saturate: without a list of forms, every form of the package is exported
                .unwrap_or_default()
                .into_iter()
                .flatten()
                .collect::<Vec<String>>(),
            // saturate: no scope means the documents not exported yet, the method's default
            input.scope.map(|s| s.get()).unwrap_or_default(),
        )
    }
}
