//! `print.report {code, params, form?, language?}`: runs a report and prints it to PDF →
//! `{fileName, contentType, pages, base64}`. The report validates the params (as in `report.run`);
//! `language` (`UK`, `EN`, `UK_EN`) is the language of a multilingual form.

use engine::usecase::{Access, ExportFormat, Query, Receipt, Target};
use engine::{ReadCtx, Result};
use serde_json::Value;

use engine::PrintLanguage;

engine::input! {
    #[derive(Debug)]
    pub struct PrintReportInput {
        code: ["required", "string"],
        params: "object",
        form: ["trim", "string"],
        language: {"one_of": PrintLanguage},
    }
    by_metadata { params: engine::usecase::refs::ReportParams }
}

pub struct PrintReport;

impl Query for PrintReport {
    const NAME: &'static str = "print.report";
    /// Needs `RUN` on the report `code`, as `report.run` does (a drill-down report needs the access
    /// it declares, `RepDecl::drill_access`).
    const ACCESS: Access = Access::report(Target::Param("code"));
    const DESCRIPTION: &'static str = "Друк звіту в PDF";
    /// The file of personal data (a module that declares it) is recorded in the journal of
    /// changes.
    const RECEIPT: Receipt = Receipt::File(engine::usecase::Export::report(ExportFormat::Pdf));
    /// A report refused on its params: e.g. the order on the accounting policy on a date before
    /// the first edition of the policy.
    const ERRORS: &'static [engine::usecase::ErrorCode] = &[engine::usecase::ErrorCode::Business];
    const TITLE: Option<&'static str> = Some("Формування звіту[ {code:report}]");
    const LABELS: &'static [(&'static str, &'static str)] = &[
        ("code", "Код звіту"),
        ("params", "Параметри звіту"),
        ("language", "Мова друку"),
    ];
    type Speed = engine::usecase::SlowOnLargeData;
    type Input = PrintReportInput;
    type Output = crate::PrintFile;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute<'c>(
        &self,
        input: PrintReportInput,
        ctx: &'c ReadCtx<'c>,
    ) -> Result<crate::PrintFile> {
        // saturate: a request without params is a request with an empty object of params, and the required ones are then reported as missing
        let params = Value::Object(input.params.unwrap_or_default());
        let printed = crate::print_report_in(
            ctx,
            &input.code,
            &params,
            input.form.as_deref(),
            input.language.map(|l| l.get()),
        )?;
        Ok(printed.to_file())
    }
}
