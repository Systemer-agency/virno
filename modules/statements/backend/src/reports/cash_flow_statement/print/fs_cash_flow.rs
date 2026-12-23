//! «Звіт про рух грошових коштів» (forms 3, 3-н) — the default print form of the report
//! `statements.cash_flow_statement`.

use engine::prelude::*;

use crate::model::edition::FormKind;

use crate::print::common::*;

/// Code of the form.
pub const CASH_FLOW_PRINT: &str = "statements.fs_cash_flow";

/// «Звіт про рух грошових коштів» (forms 3, 3-н) — the default form of `statements.cash_flow_statement`.
pub struct CashFlowPrint;

impl PrintForm for CashFlowPrint {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(
            CASH_FLOW_PRINT,
            "Звіт про рух грошових коштів (форми № 3, 3-н)",
        )
        .report("statements.cash_flow_statement")
        .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let params = report_params(&input, "Звіт про рух грошових коштів")?;
        let fp = crate::reports::common::annual_print_params(ctx, params, FormKind::CashFlow)?;
        let mut b = crate::queries::run::Builder::new(ctx, &fp.org)?;
        let run = b.form(fp.form, fp.period.to, fp.edition.as_deref())?;
        line_form_source(ctx, &run, None)
    }
}
