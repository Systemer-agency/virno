//! `statements.income_statement` — «Звіт про фінансові результати (Звіт про сукупний дохід)», form 2 /
//! 2-м / 2-мс, with its print form `statements.income_2m`.

pub mod print {
    pub mod income_2m;
}

use chrono::{Datelike, NaiveDate};
use engine::accounting::reports::PeriodParams;
use engine::app::{ItemRef, Menu};
use engine::prelude::*;
use engine::report::period_subtitle;
use engine::typed::{FieldSet, ReportParams};
use serde::Serialize;

use crate::model::edition::FormKind;
use crate::model::forms::is;
use crate::queries::run::{Builder, StatementPeriod};

use super::common::*;

/// The options of «Форма» of the income statement.
const INCOME_FORMS: &[(&str, &str)] = &[
    ("", "За складом звітності організації"),
    ("2-м", "2-м (мале підприємство)"),
    ("2-мс", "2-мс (мікропідприємство)"),
    ("2", "Форма № 2 (повна)"),
];

/// The parameters of a call of `statements.income_statement`.
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub struct IncomeStatementInput {
    #[field(flatten)]
    pub period: PeriodParams,
    #[field(label = "Форма", ctor = enumeration(INCOME_FORMS))]
    pub form: Option<String>,
    #[field(flatten)]
    pub edition: EditionParam,
    #[field(flatten)]
    pub view: ViewParam,
}

/// Parameters of `statements.income_statement`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IncomeStatementParams {
    pub org: Id,
    pub from: NaiveDate,
    pub to: NaiveDate,
    pub form: &'static str,
    pub edition: Option<String>,
    pub view: ViewMode,
}

/// Parses the parameters of `statements.income_statement` (`org`, `from`, `to`, `form?`,
/// `edition?`, `view?`); without `form`, the form of the reporting framework of the organization is
/// used.
pub fn income_statement_params(ctx: &ReadCtx<'_>, params: &Value) -> Result<IncomeStatementParams> {
    let p: IncomeStatementInput = read_params(params)?;
    let org = p.period.org();
    let (from, to) = p.period.range()?;
    Ok(IncomeStatementParams {
        org,
        from,
        to,
        form: form_param(
            ctx,
            IncomeStatementInput::F.form,
            p.form.as_deref(),
            &org,
            to.year(),
            FormKind::Income,
        )?,
        edition: p.edition.edition(),
        view: p.view.mode()?,
    })
}

/// The totals of `statements.income_statement`: line 2350 of the period and of the previous year.
#[derive(Serialize, Debug, Clone, PartialEq)]
struct IncomeTotals {
    current: Amount,
    previous: Amount,
}

/// Report code.
pub const CODE: &str = "statements.income_statement";

/// The income statement of `org` for the period (the form of its reporting framework).
pub fn drill(org: &Id, from: NaiveDate, to: NaiveDate) -> Drill {
    Drill::report(
        CODE,
        params_value(&IncomeStatementInput {
            period: PeriodParams {
                org: engine::typed::Ref::new(*org),
                from,
                to,
            },
            form: None,
            edition: EditionParam::default(),
            view: ViewParam::default(),
        }),
    )
}

pub struct IncomeStatementReport;

impl Report for IncomeStatementReport {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of(CODE, "Звіт про фінансові результати, форми № 2, 2-м, 2-мс")
            .params(IncomeStatementInput::field_metas())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p = income_statement_params(ctx, params)?;
        let mut b = Builder::new(ctx, &p.org)?;
        let run = b.form_for(
            p.form,
            StatementPeriod {
                from: p.from,
                to: p.to,
            },
            p.edition.as_deref(),
        )?;
        let ed = run.edition;
        let mut r = ReportResult::new(
            format!("{}, форма № {} (видання {})", ed.title, ed.form, ed.edition),
            format!(
                "{} за {}{}",
                organization_name(ctx, &p.org)?,
                period_subtitle(p.from, p.to),
                if p.view == ViewMode::Presented {
                    format!(", {}", ed.unit)
                } else {
                    String::new()
                }
            ),
            columns_of(&run, p.view),
        );
        let org = p.org;
        let chart = ctx.chart()?;
        let drill = |a: &str, _key: &str, from: NaiveDate, to: NaiveDate| {
            Ok(super::drill::account_analysis(
                &org,
                from,
                to,
                &engine::typed::Account::parse(a, &chart)?,
            ))
        };
        r.rows = line_rows(ctx, &run, p.view, &drill)?;
        // Control X2: line 2350 = change of 44 (when applicable).
        for d in crate::closing::statement_checks::statement_checks(ctx, &p.org, p.from, p.to)? {
            if !d.code().starts_with("statements.line2350") {
                continue;
            }
            let mut row = ReportRow::new(0).put(&LABEL, &format!("Контроль: {}", d.message));
            if let Some(Link::Report { code, params }) = &d.link {
                row = row.drill("current", Drill::report(code, params.clone()));
            }
            r.rows.push(row);
        }
        r.rows.extend(diagnostics_rows(&run));
        put_totals(
            &mut r,
            &IncomeTotals {
                current: run.line("current", &is::NET_RESULT),
                previous: run.line("previous", &is::NET_RESULT),
            },
        )?;
        put_common_totals(&mut r, &run)?;
        Ok(r)
    }
}

/// Registers the report and its print form.
pub fn register(m: &mut ModuleBuilder<'_>) {
    m.report(IncomeStatementReport)
        .print(print::income_2m::Income2m);
    m.menu(Menu::place(ItemRef::report(CODE), placement(80, false)));
}
