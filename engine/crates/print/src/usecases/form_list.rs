//! `print.form.list {document} | {report} | {catalogType}`: lists the print forms of a document
//! (those that apply to it), of a report or of the items of a catalog type, in menu order, with one
//! default.

use engine::usecase::{Access, Query};
use engine::{Error, PrintFormRef, Result};

engine::input! {
    #[derive(Debug)]
    pub struct PrintFormsInput {
        document: "uuid",
        report: ["trim", "string"],
        catalogType: ["trim", "string", {"max_length": 64}],
    }
}

pub struct PrintFormList;

impl Query for PrintFormList {
    const NAME: &'static str = "print.form.list";
    /// Open to any logged-in user: the forms of an object are part of the program's schema, not its
    /// data; printing itself checks the right on the object.
    const ACCESS: Access = Access::Public;
    const DESCRIPTION: &'static str = "Друковані форми документа, звіту або елемента довідника";
    const LABELS: &'static [(&'static str, &'static str)] = &[
        ("document", "Документ"),
        ("report", "Код звіту"),
        ("catalogType", "Тип довідника"),
    ];
    type Speed = engine::usecase::Fast;
    type Input = PrintFormsInput;
    type Output = Vec<PrintFormRef>;

    fn result_schema() -> Option<serde_json::Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute<'c>(
        &self,
        input: PrintFormsInput,
        ctx: &'c (dyn engine::InteractiveReads + 'c),
    ) -> Result<Vec<PrintFormRef>> {
        let catalog = input.catalog_type.filter(|t| !t.is_empty());
        match (input.document, input.report, catalog) {
            (Some(id), None, None) => ctx.print_forms_of_document(&id),
            (None, Some(code), None) => {
                ctx.app().report(&code)?;
                Ok(ctx.app().report_print_forms(&code))
            }
            (None, None, Some(t)) => ctx.print_forms_of_catalog(&t),
            _ => Err(Error::InvalidParams(
                "потрібен один з параметрів: «document» (документ), «report» (код звіту) або «catalogType» (тип довідника)".into(),
            )),
        }
    }
}
