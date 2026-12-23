//! `print.reportXlsx {code, params, rowOrder?}`: runs any report and exports it to XLSX with row
//! grouping, the two-tier header and number formats → `{fileName, contentType, base64, rows}`. The
//! report validates the params (as in `report.run`). `rowOrder` gives the index paths of the rows
//! in the on-screen order of a sorted report: the workbook follows it, as the client's CSV and
//! print do ([`crate::xlsx::apply_row_order`]). Without it the workbook keeps the server's order.

use engine::usecase::{Access, ExportFormat, Query, Receipt, Target};
use engine::{Error, PrintCtx, ReadCtx, Result};
use serde_json::Value;

use crate::xlsx::{CONTENT_TYPE, apply_row_order, file_name, report_to_xlsx, requisites};

engine::input! {
    #[derive(Debug)]
    pub struct PrintReportXlsxInput {
        code: ["required", "string"],
        params: "object",
        rowOrder: {"list_of": ["required", "string"]},
    }
    by_metadata { params: engine::usecase::refs::ReportParams }
}

pub struct PrintReportXlsx;

impl Query for PrintReportXlsx {
    const NAME: &'static str = "print.reportXlsx";
    /// `RUN` of the report `code`, as `report.run` and `print.report`.
    const ACCESS: Access = Access::report(Target::Param("code"));
    const DESCRIPTION: &'static str = "Вивантаження звіту в XLSX";
    /// The file of personal data (a module that declares it) is recorded in the journal of
    /// changes.
    const RECEIPT: Receipt = Receipt::File(engine::usecase::Export::report(ExportFormat::Xlsx));
    const TITLE: Option<&'static str> = Some("Формування звіту[ {code:report}]");
    const LABELS: &'static [(&'static str, &'static str)] = &[
        ("code", "Код звіту"),
        ("params", "Параметри звіту"),
        ("rowOrder", "Порядок рядків на екрані"),
    ];
    type Speed = engine::usecase::SlowOnLargeData;
    type Input = PrintReportXlsxInput;
    type Output = crate::PrintFile;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute<'c>(
        &self,
        input: PrintReportXlsxInput,
        ctx: &'c ReadCtx<'c>,
    ) -> Result<crate::PrintFile> {
        use base64::Engine as _;
        let report = ctx.app().report(&input.code)?;
        // saturate: a request without params is a request with an empty object of params, and the required ones are then reported as missing
        let params = Value::Object(input.params.unwrap_or_default());
        let mut errors = Vec::new();
        engine::choice::validate_report_params(ctx, &input.code, &params, &mut errors)?;
        Error::check(errors)?;
        let mut result = report.run(ctx, &params)?;
        if let Some(order) = input.row_order.as_deref() {
            apply_row_order(&mut result.rows, order);
        }
        let req = requisites(&PrintCtx::new(*ctx), &input.code, &params)?;
        let bytes = report_to_xlsx(&result, &req)?;
        // A run of a saved variant of the report (`{variant}`) is named by the name of the variant,
        // other runs by the report code.
        let variant = match params
            .get("variant")
            .and_then(Value::as_str)
            // saturate(input): the params of this call: a variant that is no id names no variant,
            // the file is named by the report code
            .and_then(|id| kernel::Id::parse(id.trim()).ok())
        {
            Some(id) => engine::report::variants::get_opt(ctx, &id)?,
            None => None,
        };
        let name = match variant {
            Some(v) if v.report == input.code => v.name,
            Some(_) | None => input.code.clone(),
        };
        let date = params
            .get("to")
            .or_else(|| params.get("date"))
            .and_then(Value::as_str);
        Ok(crate::PrintFile {
            file_name: file_name(&name, date),
            content_type: CONTENT_TYPE.to_string(),
            pages: None,
            base64: base64::engine::general_purpose::STANDARD.encode(&bytes),
            rows: Some(result.all_rows().len()),
        })
    }
}
