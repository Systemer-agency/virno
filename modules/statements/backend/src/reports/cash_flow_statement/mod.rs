//! `statements.cash_flow_statement` — «Звіт про рух грошових коштів», form 3 (direct) or 3-н (indirect) by
//! the policy or `form`, with its print form `statements.fs_cash_flow`.

pub mod print {
    pub mod fs_cash_flow;
}

use chrono::NaiveDate;
use engine::app::{ItemRef, Menu};
use engine::prelude::*;
use engine::report::period_subtitle;
use engine::typed::ReportParams;
use serde::Serialize;

use crate::model::edition::FormKind;
use crate::model::forms::cf;
use crate::queries::run::Builder;

use super::common::*;

/// The options of the «Метод» parameter of the cash flow statement.
const CASH_FLOW_FORMS: &[(&str, &str)] = &[
    ("", "За обліковою політикою"),
    ("3", "Прямий метод (форма № 3)"),
    ("3-н", "Непрямий метод (форма № 3-н)"),
];

/// The parameters of `statements.cash_flow_statement`.
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub struct CashFlowParams {
    #[field(flatten)]
    pub annual: AnnualParams,
    #[field(label = "Метод", ctor = enumeration(CASH_FLOW_FORMS))]
    pub form: Option<String>,
    #[field(flatten)]
    pub view: ViewParam,
}

/// The totals of `statements.cash_flow_statement`.
#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
struct CashFlowTotals {
    cash_begin: Amount,
    cash_end: Amount,
    operating: Amount,
}

pub struct CashFlowReport;

impl Report for CashFlowReport {
    fn meta(&self) -> ReportMeta {
        annual_meta::<CashFlowParams>(
            "statements.cash_flow_statement",
            "Звіт про рух грошових коштів, форми № 3, 3-н",
        )
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let fp = annual_params(ctx, params, FormKind::CashFlow)?;
        let mut b = Builder::new(ctx, &fp.org)?;
        let run = b.form(fp.form, fp.period.to, fp.edition.as_deref())?;
        let ed = run.edition;
        let mut r = ReportResult::new(
            format!("{}, форма № {}", ed.title, ed.form),
            format!(
                "{} за {}",
                organization_name(ctx, &fp.org)?,
                period_subtitle(fp.period.from, fp.period.to)
            ),
            columns_of(&run, fp.view),
        );
        let org = fp.org;
        let chart = ctx.chart()?;
        let drill = |a: &str, _key: &str, from: NaiveDate, to: NaiveDate| {
            Ok(super::drill::account_analysis(
                &org,
                from,
                to,
                &engine::typed::Account::parse(a, &chart)?,
            ))
        };
        r.rows = line_rows(ctx, &run, fp.view, &drill)?;
        r.rows.extend(diagnostics_rows(&run));
        put_totals(
            &mut r,
            &CashFlowTotals {
                cash_begin: run.line("current", &cf::CASH_BEGIN),
                cash_end: run.line("current", &cf::CASH_END),
                operating: run.line("current", &cf::OPERATING),
            },
        )?;
        put_common_totals(&mut r, &run)?;
        Ok(r)
    }
}

/// Registers the report and its print form.
pub fn register(m: &mut ModuleBuilder<'_>) {
    m.report(CashFlowReport)
        .print(print::fs_cash_flow::CashFlowPrint);
    m.menu(Menu::place(
        ItemRef::report("statements.cash_flow_statement"),
        placement(82, true),
    ));
}
