//! `report.run {code, params, drill?}` — runs a report. The report itself validates the params (its
//! errors: 1001 for values, -32602 for the shape). Before that, a parameter that breaks a strict
//! choice condition of its field (a contract of another counterparty) is a 1001 error on
//! `params.<name>`. `drill: false` leaves out the cells' links to their breakdowns
//! ([`ReportResult::without_drill`]). The same rows and totals take a fraction of the size, which
//! suits a caller that reads the numbers but does not open the breakdowns (a month's trial balance
//! is 10 KB instead of 70).

use serde_json::Value;

use crate::ctx::ReadCtx;
use crate::error::{Error, Result};
use crate::platform::report::ReportResult;
use crate::usecase::Query;

crate::input! {
    #[derive(Debug)]
    pub struct ReportRunInput {
        code: ["required", "string"],
        params: "object",
        drill: [{"default": true}, "boolean"],
    }
    by_metadata { params: crate::usecase::refs::ReportParams }
}

pub struct ReportRun;

impl Query for ReportRun {
    const NAME: &'static str = "report.run";
    /// A report over a period: a computation for the read connections.
    type Speed = crate::usecase::SlowOnLargeData;
    /// Running the report `code`; a drill-down report instead needs the access it declares
    /// (`drill_access`: a document's movements need `READ` of the document).
    const ACCESS: crate::usecase::Access =
        crate::usecase::Access::report(crate::usecase::Target::Param("code"));
    const DESCRIPTION: &'static str = "Формування звіту";
    const TITLE: Option<&'static str> = Some("Формування звіту[ {code:report}]");
    const LABELS: &'static [(&'static str, &'static str)] = &[
        ("code", "Код звіту"),
        ("params", "Параметри звіту"),
        ("drill", "З посиланнями розшифровки"),
    ];
    const HINTS: &'static [(&'static str, &'static str)] = &[(
        "drill",
        "false — стисла відповідь: ті самі рядки й підсумки без посилань клітинок на звіти-розшифровки й документи (drill)",
    )];
    const ERRORS: &'static [crate::usecase::ErrorCode] = &[
        crate::usecase::ErrorCode::NotFound,
        crate::usecase::ErrorCode::Business,
    ];
    type Input = ReportRunInput;
    type Output = ReportResult;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, input: ReportRunInput, ctx: &ReadCtx<'_>) -> Result<ReportResult> {
        // A saved variant of a report of a module of another build (the report builder of the
        // Enterprise edition opened in the open one): say so instead of «Невідомий звіт».
        if let Some(message) =
            crate::platform::modules_seen::report_of_lacking_module(ctx, &input.code)?
        {
            return Err(Error::not_found("report", &input.code, message));
        }
        crate::usecase::codes::check(
            ctx.app(),
            crate::usecase::codes::CodeKind::Report,
            "code",
            &input.code,
        )?;
        let report = ctx.app().report(&input.code)?;
        // saturate: an optional parameter: null when there are no params
        let params = input.params.map_or(Value::Null, Value::Object);
        let mut errors = Vec::new();
        crate::choice::validate_report_params(ctx, &input.code, &params, &mut errors)?;
        Error::check(errors)?;
        let mut result = report.run(ctx, &params)?;
        // The cells name their explanations only in a build that presents them.
        if !crate::platform::explain::presented(ctx.app()) {
            result = result.without_explanations();
        }
        Ok(if input.drill {
            result
        } else {
            result.without_drill()
        })
    }
}
