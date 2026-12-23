//! `statements.equity_statement` — «Звіт про власний капітал», form 4, with its print form `statements.fs_equity`.

pub mod print {
    pub mod fs_equity;
}

use chrono::Datelike;
use engine::app::{ItemRef, Menu};
use engine::prelude::*;
use engine::typed::ReportParams;
use serde::Serialize;

use crate::model::edition::FormKind;
use crate::model::forms::eq;
use crate::queries::run::Builder;

use super::common::*;

/// The parameters of `statements.equity_statement`; `form` is not on the form (the report is form 4).
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub struct EquityParams {
    #[field(flatten)]
    pub annual: AnnualParams,
    #[field(label = "Форма", no_meta)]
    pub form: Option<String>,
    #[field(flatten)]
    pub view: ViewParam,
}

/// The totals of `statements.equity_statement`: column 10 of the rows 4000 and 4300.
#[derive(Serialize, Debug, Clone, PartialEq)]
struct EquityTotals {
    begin: Amount,
    end: Amount,
}

pub struct EquityReport;

impl Report for EquityReport {
    fn meta(&self) -> ReportMeta {
        annual_meta::<EquityParams>(
            "statements.equity_statement",
            "Звіт про власний капітал, форма № 4",
        )
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let fp = annual_params(ctx, params, FormKind::Equity)?;
        let mut b = Builder::new(ctx, &fp.org)?;
        let run = b.form("4", fp.period.to, fp.edition.as_deref())?;
        let (cols, rows) = table_rows(&run, "4", fp.view);
        let mut r = ReportResult::new(
            format!("{}, форма № 4", run.edition.title),
            format!(
                "{} за {} рік",
                organization_name(ctx, &fp.org)?,
                fp.period.to.year()
            ),
            cols,
        );
        r.rows = rows;
        r.rows.extend(diagnostics_rows(&run));
        if let Some(t) = run.table("4") {
            put_totals(
                &mut r,
                &EquityTotals {
                    begin: t.exact.line(&eq::BEGIN, "10"),
                    end: t.exact.line(&eq::END, "10"),
                },
            )?;
        }
        put_common_totals(&mut r, &run)?;
        Ok(r)
    }
}

/// Registers the report and its print form.
pub fn register(m: &mut ModuleBuilder<'_>) {
    m.report(EquityReport).print(print::fs_equity::EquityPrint);
    m.menu(Menu::place(
        ItemRef::report("statements.equity_statement"),
        placement(84, true),
    ));
}
