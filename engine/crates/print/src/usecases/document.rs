//! `print.document {id, form?, language?}`: prints a document to PDF with a form (the default form
//! if `form` is omitted) in a language (`UK`, `EN`, `UK_EN`; if omitted, the form's default for the
//! document) → `{fileName, contentType, pages, base64}`.

use engine::access::DocAction;
use engine::usecase::{Access, ExportFormat, Query, Receipt, Target};
use engine::{ReadCtx, Result};
use serde_json::Value;

use engine::PrintLanguage;

engine::input! {
    #[derive(Debug)]
    pub struct PrintDocumentInput {
        id: ["required", "uuid"],
        form: ["trim", "string"],
        language: {"one_of": PrintLanguage},
    }
}

pub struct PrintDocument;

impl Query for PrintDocument {
    const NAME: &'static str = "print.document";
    /// Needs `PRINT` on the type of the stored document. Without it the call fails with 1007, and
    /// the error does not give away the document's number and date.
    const ACCESS: Access = Access::document(DocAction::Print, Target::Id("id"));
    const DESCRIPTION: &'static str = "Друк документа в PDF";
    /// The file of personal data (a module that declares it) is recorded in the journal of
    /// changes.
    const RECEIPT: Receipt = Receipt::File(engine::usecase::Export::document(ExportFormat::Pdf));
    /// An unknown document or form, a form that does not apply to it.
    const ERRORS: &'static [engine::usecase::ErrorCode] = &[engine::usecase::ErrorCode::NotFound];
    const LABELS: &'static [(&'static str, &'static str)] =
        &[("id", "Документ"), ("language", "Мова друку")];
    const TITLE: Option<&'static str> = Some("Формування друкованої форми");
    type Speed = engine::usecase::SlowOnLargeData;
    type Input = PrintDocumentInput;
    type Output = crate::PrintFile;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute<'c>(
        &self,
        input: PrintDocumentInput,
        ctx: &'c ReadCtx<'c>,
    ) -> Result<crate::PrintFile> {
        let printed = crate::print_document_in(
            ctx,
            &input.id,
            input.form.as_deref(),
            input.language.map(|l| l.get()),
        )?;
        Ok(printed.to_file())
    }
}
