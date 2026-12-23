//! Report `payroll.diia_city_limit` «Дія Сіті: річний ліміт доходу спеціалістів для ПДФО 5 %»:
//! specialists' preferential income for a year against the limit of 240 000 € (пп. 170.14¹.3 ПКУ).
//! The limit applies to the PDFO only: for a resident that complies, the ESV on wages and the gig
//! fee is the minimum contribution whatever the amount (ч. 14¹ ст. 8 Закону № 2464-VI).

use crate::payroll::model::norms as keys;
use chrono::{Datelike, NaiveDate};
use engine::kinds::Organization;
use engine::prelude::*;
use engine::typed::{FieldSet, Ref, ReportParams, ReportRow, ReportRowValues, TypedRow};

use crate::domain::text::fmt_amount;
use crate::payroll::queries::diia::group;
use crate::payroll::queries::diia::limit::{OWN_INCOME_ONLY, before_start_notice, limit_control};
use crate::payroll::reports::common::read_params;
use crate::payroll::rules::notices::PayrollReportNotice;
use engine::notice::Notice;

/// Code of the report «Річний ліміт доходу спеціалістів для ПДФО 5 %».
pub const LIMIT_REPORT: &str = "payroll.diia_city_limit";

/// Report `payroll.diia_city_limit`: each specialist's preferential income for the year up to a
/// date against the annual limit (ПКУ пп. 170.14¹.3).
pub struct LimitReport;

/// The parameters of the report.
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub struct LimitParams {
    #[field(label = "Організація")]
    pub org: Ref<Organization>,
    #[field(label = "На дату")]
    pub date: NaiveDate,
}

/// A specialist against the limit.
#[derive(ReportRow, Debug, Clone, PartialEq)]
pub struct LimitRow {
    #[column(label = "Спеціаліст")]
    pub name: String,
    #[column(label = "Пільговий дохід з початку року, грн")]
    pub income: Amount,
    #[column(label = "З них до початку обліку, грн")]
    pub before_start: Option<Amount>,
    #[column(label = "Річний ліміт, грн")]
    pub limit: Amount,
    #[column(label = "Перевищення, грн")]
    pub excess: Amount,
}

impl Report for LimitReport {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of(
            LIMIT_REPORT,
            "Дія Сіті: річний ліміт доходу спеціалістів для ПДФО 5 %",
        )
        .params(LimitParams::field_metas())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let LimitParams { org, date } = read_params(params)?;
        let org = org.id();
        // Before 01.01.2022 there is no regime of Дія Сіті: the norm is not in force.
        let limit_eur = keys::DIIA_PDFO_LIMIT_EUR
            .on(
                ctx,
                // saturate: calendar arithmetic on a date the program accepts
                // (kernel::MIN_YEAR…MAX_YEAR) cannot fail; the fallback is never taken
                NaiveDate::from_ymd_opt(date.year(), 1, 1).unwrap_or(date),
            )?
            .ok_or_else(|| Error::business(keys::DIIA_BEFORE_2022))?;
        let mut result = ReportResult::new(
            format!("Дія Сіті: ліміт {} € для ПДФО 5 %", group(limit_eur)),
            format!(
                "дохід спеціалістів за {} рік на {} (ПКУ пп. 170.14¹.3; ЄСВ ліміт не обмежує — мінімальний внесок, ч. 14¹ ст. 8 Закону № 2464-VI)",
                date.year(),
                kernel::format_date_ua(date)
            ),
            LimitRow::columns(),
        );
        let Some(c) = limit_control(ctx, &org, date, None, &[])? else {
            result.notice(Notice::new(
                PayrollReportNotice::DiiaLimitRateMissing,
                format!(
                    "Курс євро НБУ на 01.01.{} не встановлено: ліміт {} € не перераховано в гривні. Введіть курс EUR у довіднику «Курси валют».",
                    date.year(),
                    group(limit_eur)
                ),
            ));
            return Ok(result);
        };
        let mut excess_total = Amount::ZERO;
        for l in &c.lines {
            excess_total += l.excess;
            result.rows.push(ReportRow::of(
                0,
                &LimitRow {
                    name: l.name.clone(),
                    income: l.income,
                    // Not entered means an empty cell (the notice names the person); an entered 0
                    // is an answer and shows 0,00.
                    before_start: l.before_start,
                    limit: c.limit,
                    excess: l.excess,
                },
            ));
        }
        result.totals.write(LimitRow::F.excess, excess_total);
        if let Some(b) = &c.before_start {
            if let Some(n) = before_start_notice(b) {
                result.notice(n);
            }
            if let Some(number) = &b.opening {
                result.notice(Notice::new(
                    PayrollReportNotice::DiiaLimitOpeningUsed,
                    format!(
                        "Дохід до {} — з документа «Дохід спеціалістів Дія Сіті до початку обліку» {number} (графа «З них до початку обліку»).",
                        kernel::format_date_ua(b.start)
                    ),
                ));
            }
        }
        result.notice(Notice::new(
            PayrollReportNotice::ReportMethodNote,
            OWN_INCOME_ONLY,
        ));
        result.notice(Notice::new(
            PayrollReportNotice::ReportMethodNote,
            format!(
                "Ліміт {} € × курс НБУ {} на 01.01.{} = {} грн. Агент утримує ПДФО 5 % і з доходу понад ліміт — перевищення особа декларує й сплачує сама (пп. 170.14¹.3 ПКУ).",
                group(c.limit_eur),
                engine::format::rate(c.rate.rate()),
                date.year(),
                fmt_amount(c.limit)
            ),
        ));
        Ok(result)
    }
}
