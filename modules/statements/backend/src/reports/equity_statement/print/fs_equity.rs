//! «Звіт про власний капітал» (form 4) — the default print form of the report `statements.equity_statement`.

use engine::prelude::*;

use crate::model::edition::FormKind;

use crate::print::common::*;

/// Code of the form.
pub const EQUITY_PRINT: &str = "statements.fs_equity";

/// «Звіт про власний капітал» (form 4) — the default form of `statements.equity_statement`.
pub struct EquityPrint;

impl PrintForm for EquityPrint {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(EQUITY_PRINT, "Звіт про власний капітал (форма № 4)")
            .report("statements.equity_statement")
            .default_form()
            .landscape()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let params = report_params(&input, "Звіт про власний капітал")?;
        let fp = crate::reports::common::annual_print_params(ctx, params, FormKind::Equity)?;
        let mut b = crate::queries::run::Builder::new(ctx, &fp.org)?;
        let run = b.form("4", fp.period.to, fp.edition.as_deref())?;
        table_form_source(ctx, &run, None)
    }
}
