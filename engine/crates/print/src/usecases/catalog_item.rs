//! `print.catalogItem {type, id, form?}`: prints a catalog item to PDF with a form of its type (the
//! default form if `form` is omitted) → `{fileName, contentType, pages, base64}`. No catalog in
//! this build has a print form for its items (the personal card of an employee is the report
//! `hr.personal_card`); the method stays for modules that register one, and its description says
//! so.

use engine::access::CatAction;
use engine::usecase::{Access, ExportFormat, Query, Receipt, Target};
use engine::{ReadCtx, Result};
use serde_json::Value;

engine::input! {
    #[derive(Debug)]
    pub struct PrintCatalogItemInput {
        "type": ["required", "string", {"max_length": 64}],
        id: ["required", "uuid"],
        form: ["trim", "string"],
    }
}

pub struct PrintCatalogItem;

impl Query for PrintCatalogItem {
    const NAME: &'static str = "print.catalogItem";
    /// Needs `PRINT` on the type of the stored item: the id takes precedence over the `type` the
    /// caller names.
    const ACCESS: Access = Access::catalog(CatAction::Print, Target::Id("id"));
    const DESCRIPTION: &'static str = "Друк елемента довідника в PDF";
    /// The file of personal data (a module that declares it) is recorded in the journal of
    /// changes.
    const RECEIPT: Receipt =
        Receipt::File(engine::usecase::Export::catalog_item(ExportFormat::Pdf));
    const DETAILS: &'static str = "Друк елемента довідника формою його типу (типова — без form). У цій збірці жоден довідник не має друкованої форми елемента: метод відповідає 1004, а форми, що друкують дані довідника, — звіти (особова картка П-2 — print.report {code: \"hr.personal_card\"}). Форми довідника — print.form.list {catalogType}.";
    const TITLE: Option<&'static str> = Some("Формування друкованої форми");
    const LABELS: &'static [(&'static str, &'static str)] = &[("type", "Тип довідника")];
    type Speed = engine::usecase::SlowOnLargeData;
    type Input = PrintCatalogItemInput;
    type Output = crate::PrintFile;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute<'c>(
        &self,
        input: PrintCatalogItemInput,
        ctx: &'c ReadCtx<'c>,
    ) -> Result<crate::PrintFile> {
        let printed =
            crate::print_catalog_item(ctx, &input.r#type, &input.id, input.form.as_deref())?;
        Ok(printed.to_file())
    }
}
