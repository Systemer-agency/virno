//! The data of a resident's compliance report on the requirements (Закон № 1667-IX ст. 13,
//! zakon.rada.gov.ua/laws/show/1667-20, checked against the source; the form is the додаток до
//! Порядку, затвердженого постановою КМУ від 30.12.2022 № 1492 у ред. постанови № 973 від
//! 23.08.2024; its fields were not read from the source, unverified):
//!
//! * ч. 3: the annual report is due «не пізніше 1 червня року, наступного за звітним», with an
//!   independent auditor's opinion (outside the program); the first annual report covers the period
//!   from the first day of the month after the status was acquired to 31 December;
//! * ч. 2: the initial report covers the first three full calendar months of the status and is due
//!   «не пізніш як в останній день шостого календарного місяця» after the month the status was
//!   acquired (unverified: the end of the sentence was not read);
//! * ч. 4: the statements of the report: the average monthly pay of employees and gig specialists
//!   **for every calendar month** (п. 2), their average number **for every month** (п. 3) and the
//!   share of qualified income for the period (п. 4).
//!
//! For every month of the period the program gives both averages, by the month's payments (п. 12
//! ч. 1 ст. 1) and by the accruals (the letter of Мінцифри of 20.02.2023), in hryvnias and in euro
//! at the НБУ rate on the first day of the month (п. 2 ч. 1 ст. 5). It also gives the average
//! number of specialists (Інструкція № 286: a sick employee counts) and the requirement flags as
//! the closing step computes them ([`super::compliance::month_compliance`]; a manual record for the
//! month wins). The share comes from [`super::qualified::qualified_share`].

use chrono::{Datelike, NaiveDate};
use engine::prelude::*;

use engine::notice::Notice;

use crate::payroll::model::norms as keys;
use crate::payroll::queries::diia::compliance::{
    MonthCompliance, compliance_mark, manual_compliance, month_compliance,
};
use crate::payroll::queries::diia::qualified::{QualifiedShare, qualified_share};
use crate::payroll::queries::diia::{DiiaMonth, month_regime};
use crate::payroll::rules::notices::PayrollReportNotice;

/// The kind of a ст. 13 report.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReportKind {
    /// The annual report (ч. 3 ст. 13).
    Annual,
    /// The initial report for the first three full months of the status (ч. 2 ст. 13).
    Initial,
}

/// The report kinds of the parameter `kind`.
pub const REPORT_KINDS: &[(&str, &str)] = &[
    ("ANNUAL", "Річний (ч. 3 ст. 13)"),
    (
        "INITIAL",
        "Початковий: три перші повні місяці (ч. 2 ст. 13)",
    ),
];

impl ReportKind {
    pub fn parse(code: &str) -> Self {
        if code == "INITIAL" {
            ReportKind::Initial
        } else {
            ReportKind::Annual
        }
    }
}

/// The state of a month for the report.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MonthState {
    /// No preferential accruals and no payments in the month.
    NoData,
    /// No rate on the 1st, or accruals without payments below the threshold.
    Unchecked,
    Met,
    /// Met but the 9 specialists in the transition period.
    Transition,
    Failed,
    ManualMet,
    ManualFailed,
}

impl MonthState {
    pub fn label(self) -> &'static str {
        match self {
            MonthState::NoData => "немає пільгових нарахувань і виплат",
            MonthState::Unchecked => "не перевірено",
            MonthState::Met => "виконано",
            MonthState::Transition => "виконано (перехідний період)",
            MonthState::Failed => "не виконано",
            MonthState::ManualMet => "вручну: виконано",
            MonthState::ManualFailed => "вручну: не виконано",
        }
    }
}

/// One month of the report.
#[derive(Debug, Clone)]
pub struct ReportMonth {
    pub period: Period,
    pub regime: DiiaMonth,
    pub c: MonthCompliance,
    /// The 1 200 € requirement (a manual record wins); `None` if it is not known.
    pub avg_ok: Option<bool>,
    /// The requirement of 9 specialists (a manual record wins).
    pub headcount_ok: bool,
    pub state: MonthState,
}

impl ReportMonth {
    /// The mark of the 1 200 € requirement: «так (за виплатами)», «так (за нарахуваннями)», «ні» or
    /// «».
    pub fn avg_mark(&self) -> &'static str {
        let by_accruals = crate::payroll::domain::diia_decisions::AVG_PAY_RULE
            == crate::payroll::domain::diia_decisions::AvgPayRule::Accruals;
        match self.avg_ok {
            _ if self.state == MonthState::NoData => "",
            // The accruals decide; the payments are for reference.
            Some(true) if by_accruals && self.c.reached.paid == Some(false) => {
                "так (за виплатами — ні)"
            }
            Some(false) if by_accruals && self.c.reached.paid == Some(true) => {
                "ні (за виплатами — так)"
            }
            Some(_) if by_accruals => {
                if self.avg_ok == Some(true) {
                    "так"
                } else {
                    "ні"
                }
            }
            Some(true) if self.c.reached.paid == Some(true) => "так (за виплатами)",
            Some(true) if self.c.reached.accrued == Some(true) => "так (за нарахуваннями)",
            Some(true) => "так",
            Some(false) => "ні",
            None => "",
        }
    }
}

/// The data of the report.
#[derive(Debug, Clone)]
pub struct ComplianceReport {
    pub kind: ReportKind,
    pub from: NaiveDate,
    pub to: NaiveDate,
    pub deadline: NaiveDate,
    pub status_date: NaiveDate,
    pub months: Vec<ReportMonth>,
    pub share: QualifiedShare,
}

/// The deadline of the annual compliance report for the year ending on `year_end` (ч. 3 ст. 13
/// Закону № 1667-IX; the norm `payroll.diia_annual_report_deadline`, `ММ-ДД` of the next year);
/// `None` if the norm is not in force on that date.
fn annual_deadline(ctx: &dyn PostingReads, year_end: NaiveDate) -> Result<Option<NaiveDate>> {
    let key = keys::DIIA_ANNUAL_REPORT_DEADLINE;
    let Some(mmdd) = key.on(ctx, year_end)? else {
        return Ok(None);
    };
    let bad = || {
        Error::business(format!(
            "Норма «{}» має значення «{mmdd}», а не дату у вигляді ММ-ДД",
            key.code()
        ))
    };
    let (m, d) = mmdd.trim().split_once('-').ok_or_else(bad)?;
    let (m, d) = (
        m.parse::<u32>().map_err(|_| bad())?,
        d.parse::<u32>().map_err(|_| bad())?,
    );
    let next = kernel::dates::next_day(year_end);
    NaiveDate::from_ymd_opt(next.year(), m, d)
        .map(Some)
        .ok_or_else(bad)
}

/// The last day of month `p` + `n` months.
fn last_day_after(p: Period, n: u32) -> NaiveDate {
    let mut m = p;
    for _ in 0..n {
        m = m.next();
    }
    m.last_day()
}

/// The data of the report of `kind`: for `year` (the annual report) or for the first three full
/// months of the status (the initial one). The inner `Err` says why there is no report: the
/// organization is not a resident in that year, or no month of the period has the preferential
/// regime.
pub fn compliance_report(
    ctx: &ReadCtx<'_>,
    org: &Id,
    kind: ReportKind,
    year: i32,
) -> Result<std::result::Result<ComplianceReport, Notice>> {
    let year_end =
        kernel::dates::year_last_day(year).ok_or_else(|| Error::field("year", "Вкажіть рік"))?;
    let year_start =
        NaiveDate::from_ymd_opt(year, 1, 1).ok_or_else(|| Error::field("year", "Вкажіть рік"))?;
    let status = match ctx.tax_regime(org, year_end)?.diia_city {
        Some(s) => Some(s),
        // If the status was lost during the year, the resident's entry date is read from the regime
        // on 1 January.
        None => ctx.tax_regime(org, year_start)?.diia_city,
    };
    let Some(status_date) = status.map(|s| s.since) else {
        return Ok(Err(Notice::new(
            PayrollReportNotice::DiiaReportUnavailable,
            format!(
                "Організація не є резидентом Дія Сіті у {year} році: звіту про відповідність немає (ст. 13 Закону № 1667-IX)"
            ),
        )));
    };
    let status_month = Period::of(status_date);
    let (first, last, deadline) = match kind {
        ReportKind::Annual => {
            // The first annual report starts with the month after the month the status was
            // acquired.
            let first = if status_date.year() == year {
                status_month.next()
            } else {
                Period::new(year, 1).map_err(|_| Error::field("year", "Вкажіть рік"))?
            };
            // ч. 3 ст. 13 Закону № 1667-IX: «не пізніше 1 червня року, наступного за звітним». The
            // norm in force at the end of the reported year applies.
            let Some(deadline) = annual_deadline(ctx, year_end)? else {
                return Ok(Err(Notice::new(
                    PayrollReportNotice::DiiaReportUnavailable,
                    format!(
                        "Строку звіту про відповідність за {year} рік немає: норма «{}» на {} не діє (ст. 13 Закону № 1667-IX)",
                        keys::DIIA_ANNUAL_REPORT_DEADLINE.code(),
                        kernel::format_date_ua(year_end)
                    ),
                )));
            };
            (
                first,
                Period::new(year, 12).map_err(|_| Error::field("year", "Вкажіть рік"))?,
                deadline,
            )
        }
        ReportKind::Initial => {
            // ч. 2 ст. 13 Закону № 1667-IX: «за підсумками трьох повних календарних місяців,
            // наступних за місяцем, у якому набуто статус», «не пізніш як в останній день шостого
            // календарного місяця, наступного за … місяцем». The norms in force on the day the
            // status was acquired apply.
            let (Some(period_months), Some(deadline_months)) = (
                keys::DIIA_INITIAL_REPORT_PERIOD_MONTHS.on(ctx, status_date)?,
                keys::DIIA_INITIAL_REPORT_DEADLINE_MONTHS.on(ctx, status_date)?,
            ) else {
                return Ok(Err(Notice::new(
                    PayrollReportNotice::DiiaReportUnavailable,
                    format!(
                        "Початкового звіту про відповідність немає: норма «{}» на {} не діє (ч. 2 ст. 13 Закону № 1667-IX)",
                        keys::DIIA_INITIAL_REPORT_PERIOD_MONTHS.code(),
                        kernel::format_date_ua(status_date)
                    ),
                )));
            };
            let first = status_month.next();
            (
                first,
                Period::of(last_day_after(status_month, period_months)),
                last_day_after(status_month, deadline_months),
            )
        }
    };
    let mut months = Vec::new();
    let mut p = first;
    let mut to = first.first_day();
    while p <= last {
        if let Some(regime) = month_regime(ctx, org, p)?.filter(|r| r.preferential) {
            months.push(month_of(ctx, org, p, regime)?);
            to = p.last_day();
        }
        p = p.next();
    }
    if months.is_empty() {
        return Ok(Err(Notice::new(
            PayrollReportNotice::DiiaReportUnavailable,
            format!(
                "У {year} році немає місяців з пільговим режимом Дія Сіті: звіту про відповідність немає (ст. 13 Закону № 1667-IX)"
            ),
        )));
    }
    let from = first.first_day();
    let share = qualified_share(ctx, org, from, to)?;
    Ok(Ok(ComplianceReport {
        kind,
        from,
        to,
        deadline,
        status_date,
        months,
        share,
    }))
}

fn month_of(ctx: &ReadCtx<'_>, org: &Id, p: Period, regime: DiiaMonth) -> Result<ReportMonth> {
    let c = month_compliance(ctx, org, p)?;
    let manual = manual_compliance(ctx, org, p)?;
    let flag = |k: &str| match &manual {
        Some(v) => compliance_mark(v, k),
        None => Ok(None),
    };
    let avg_ok = flag("avgPayOk")?.or(c.avg_pay_ok);
    // saturate: a requirement not marked by hand takes the value the check computed
    let headcount_ok = flag("headcountOk")?.unwrap_or(c.headcount_ok);
    let met = |avg: bool| avg && (headcount_ok || regime.transition.within());
    let state = match (&manual, avg_ok) {
        (Some(_), a) => {
            if met(a.is_none_or(|b| b)) {
                MonthState::ManualMet
            } else {
                MonthState::ManualFailed
            }
        }
        _ if c.persons.is_empty() && c.paid.is_empty() => MonthState::NoData,
        (None, None) => MonthState::Unchecked,
        (None, Some(a)) if met(a) && !headcount_ok => MonthState::Transition,
        (None, Some(a)) if met(a) => MonthState::Met,
        (None, Some(_)) => MonthState::Failed,
    };
    Ok(ReportMonth {
        period: p,
        regime,
        c,
        avg_ok,
        headcount_ok,
        state,
    })
}
