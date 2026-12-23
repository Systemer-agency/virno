//! «Примітки до річної фінансової звітності» (form 5) — the default print form of the report
//! `statements.statement_notes`: every section built from the ledger.

use engine::prelude::*;

use crate::model::edition::FormKind;

use crate::print::common::*;

/// Code of the form.
pub const NOTES_PRINT: &str = "statements.fs_notes";

/// «Примітки до річної фінансової звітності» (form 5) — the default form of `statements.statement_notes`:
/// every section built from the ledger.
pub struct NotesPrint;

impl PrintForm for NotesPrint {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(
            NOTES_PRINT,
            "Примітки до річної фінансової звітності (форма № 5)",
        )
        .report("statements.statement_notes")
        .default_form()
        .landscape()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let params = report_params(&input, "Примітки до річної фінансової звітності")?;
        let fp = crate::reports::common::annual_print_params(ctx, params, FormKind::Notes)?;
        let mut b = crate::queries::run::Builder::new(ctx, &fp.org)?;
        let run = b.form("5", fp.period.to, fp.edition.as_deref())?;
        table_form_source(ctx, &run, None)
    }
}
