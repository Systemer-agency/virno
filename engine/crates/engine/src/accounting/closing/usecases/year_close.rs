//! `closing.year.close {org, year, lock?=true}`: closes the months of a year that are still open
//! and runs the control checks of the year. It is a long write ([`crate::platform::steps`]): a
//! month per step, each in its own [`Hold::Long`] transaction (`MonthClosing`: a month is one
//! accounting operation), then a step for the checks of the year. The months of the year are
//! reserved while it runs; before every step the program checks again that the month is the next to
//! close (the same order the plan of `closing.plan.step` follows: after the last closed month, none
//! of the closed months «потребує перезакриття»). If stopped halfway, the closed months stay
//! closed: each is in a correct state.

use serde::{Deserialize, Serialize};

use crate::prelude::*;
use crate::usecase::Consent;

use super::done::{YearCloseDone, YearClosed};
use crate::accounting::closing::orchestrator::{
    MonthReport, PreviousMonth, close_month_with, year_report, year_start,
};
use crate::usecase::{Budget, Hold, Job, LongHold, Next, Plan, Scope, StopReason, WriteEffect};

crate::input! {
    #[derive(Debug)]
    pub struct CloseYearInput {
        org: ["required", "uuid"],
        year: ["required", "integer"],
        lock: [{"default": true}, "boolean"],
    }
}

pub struct ClosingYearClose;

/// The progress of a year closing: the month to close next (`None`: the year checks) and the
/// results of the months so far.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct YearCursor {
    next: Option<Period>,
    /// The month before `next` was found current by the plan (the first month only).
    previous_checked: bool,
    /// No month failed so far.
    ok: bool,
    accounting: Option<Period>,
    /// The months closed so far: read back only by the core (their steps hold diagnostics).
    #[serde(deserialize_with = "crate::accounting::closing::orchestrator::kept_months")]
    months: Vec<MonthReport>,
}

impl Job for ClosingYearClose {
    const NAME: &'static str = "closing.year.close";
    /// `RUN` of «Закриття місяця і року»: only the brick `period_closing` grants it
    /// (`restricted_run`).
    const ACCESS: crate::usecase::Access = crate::usecase::Access::processor(
        crate::accounting::closing::sections::MONTH_PROCESSOR,
        crate::platform::access::ProcAction::Run,
    );
    const DESCRIPTION: &'static str = "Закриття року: незакриті місяці й контрольні перевірки";
    const DETAILS: &'static str = "Довга операція: місяць за кроком, кожен — окрема транзакція, потім перевірки року. Поки вона йде, місяці року зарезервовано: закрити чи відкрити їх або змінити дату заборони іншим не можна; проведення документів не блокується. Перед кожним кроком програма наново перевіряє права й порядок місяців: якщо його порушено (документ заднім числом, відкритий місяць), задача зупиняється з причиною, а вже закриті місяці лишаються закритими. Стан — job.get.";
    const EFFECT: WriteEffect = WriteEffect::Ledger;
    const AUDIT_KIND: Option<crate::audit::AuditKind> = Some(crate::audit::AuditKind::Closing);
    const STEP_HOLD: Hold = Hold::Long(LongHold::MONTH_CLOSING);
    /// An unknown organization; the months close one after another.
    const ERRORS: &'static [crate::usecase::ErrorCode] = &[
        crate::usecase::ErrorCode::NotFound,
        crate::usecase::ErrorCode::PeriodLocked,
        crate::usecase::ErrorCode::Business,
    ];
    const TITLE: Option<&'static str> = Some("Закриття року[ {year}]");
    const WORKFLOW: crate::usecase::Workflow = crate::usecase::Workflow {
        requires: &["closing.month.list"],
        next: &["closing.month.list"],
        ..crate::usecase::Workflow::NONE
    };
    const CONSENT: Consent = Consent::Ask(
        "Закрити рік: списання сальдо рахунку 79 на рахунок 44 і дата заборони змін на кінець року",
    );
    type Input = CloseYearInput;
    type Cursor = YearCursor;
    type Output = YearCloseDone;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<YearClosed>()
    }

    /// The months the call closed and the year-end checks; a month's steps come from
    /// `closing.month.get`.
    fn respond(
        &self,
        done: &YearCloseDone,
        _ctx: &dyn crate::InteractiveReads,
    ) -> Result<serde_json::Value> {
        Ok(serde_json::to_value(YearClosed::of(done)?)?)
    }

    fn scope(&self, input: &CloseYearInput) -> Scope {
        let months = super::check_year(input.year)
            .map(|y| y.first_period().through(y.last_period()).collect())
            // saturate: a year that the input rejects reserves nothing (the plan rejects it before
            // the start)
            .unwrap_or_default();
        Scope {
            org: Some(*input.org),
            months,
        }
    }

    fn plan(&self, input: &CloseYearInput, ctx: &ReadCtx<'_>) -> Result<Plan<YearCursor>> {
        let year = super::check_year(input.year)?;
        let (start, accounting) = year_start(ctx, &input.org, year)?;
        let december = year.last_period();
        let months = if start <= december {
            start.through(december).count()
        } else {
            0
        };
        Ok(Plan {
            // saturate: the months of a year are twelve at most
            total: u64::try_from(months).unwrap_or(u64::MAX) + 1,
            start: YearCursor {
                next: (start <= december).then_some(start),
                previous_checked: true,
                ok: true,
                accounting,
                months: Vec::new(),
            },
        })
    }

    fn precheck(
        &self,
        input: &CloseYearInput,
        at: &YearCursor,
        ctx: &ReadCtx<'_>,
    ) -> Result<std::result::Result<(), StopReason>> {
        let year = super::check_year(input.year)?;
        let now = match year_start(ctx, &input.org, year) {
            Ok((start, _)) => start,
            // The year cannot be closed now (a month «потребує перезакриття» after a backdated
            // document, …): returns the reason for the rejection.
            Err(e) if !e.is_fatal() => return Ok(Err(StopReason(e.to_string()))),
            Err(e) => return Err(e),
        };
        let december = year.last_period();
        let expected = match at.next {
            Some(p) => p,
            // The year checks after a failed month need nothing to be closed.
            None if !at.ok => return Ok(Ok(())),
            None => december.next(),
        };
        if now == expected || (at.next.is_none() && now > december) {
            return Ok(Ok(()));
        }
        Ok(Err(StopReason(format!(
            "порядок місяців змінився, поки йшло закриття року: наступним треба закривати {}, а не {}. Перегляньте стан місяців і запустіть закриття року ще раз",
            now.label_ua(),
            expected.label_ua()
        ))))
    }

    fn step(
        &self,
        input: &CloseYearInput,
        mut at: YearCursor,
        ctx: &mut WriteCtx<'_>,
        _budget: &Budget,
    ) -> Result<Next<YearCursor, YearCloseDone>> {
        let year = super::check_year(input.year)?;
        let december = year.last_period();
        if let Some(period) = at.next {
            let previous = if at.previous_checked {
                PreviousMonth::Checked
            } else {
                PreviousMonth::Unchecked
            };
            let report = close_month_with(ctx, &input.org, period, input.lock, previous)?;
            if report.closed {
                super::period_entry(
                    ctx,
                    "CLOSE_MONTH",
                    &report.org,
                    report.period,
                    report.doc_id.map(crate::typed::Ref::new),
                    &report.steps,
                )?;
            }
            at.previous_checked = false;
            at.next = if !report.closed {
                at.ok = false;
                None
            } else if period < december {
                Some(period.next())
            } else {
                None
            };
            at.months.push(report);
            return Ok(Next::More(at));
        }
        let report = year_report(ctx, &input.org, year, at.accounting, at.months, at.ok)?;
        if report.closed {
            let org_name = ctx
                .catalog_item_opt(&input.org)?
                .map(|o| o.name)
                // saturate: a year without a message has none
                .unwrap_or_default();
            let checks: Vec<YearCheckEntry<'_>> = report
                .checks
                .iter()
                .map(|c| YearCheckEntry {
                    code: &c.code,
                    severity: c.severity,
                })
                .collect();
            ctx.audit_entry(crate::AuditEntry {
                action: "CLOSE_YEAR",
                entity: crate::audit::AuditEntity::Period.into(),
                entity_id: format!("{}:{year}", input.org),
                object_type: "year".into(),
                label: format!("{year} рік ({org_name})"),
                org: Some(*input.org),
                version: None,
                details: crate::accounting::invariants::links::value(&YearDetails {
                    org: &input.org,
                    year: year.get(),
                    checks,
                }),
            })?;
        }
        Ok(Next::Done(YearCloseDone::of(&report)?))
    }

    fn step_title(&self, input: &CloseYearInput, at: &YearCursor) -> Option<String> {
        Some(match at.next {
            Some(p) => format!("Закриття року {}: {}", input.year, p.label_ua()),
            None => format!("Закриття року {}: перевірки року", input.year),
        })
    }
}

/// A year check in the record of the year closing.
#[derive(serde::Serialize)]
struct YearCheckEntry<'a> {
    code: &'a str,
    severity: Severity,
}

/// The details of a year closing record.
#[derive(serde::Serialize)]
struct YearDetails<'a> {
    org: &'a Id,
    year: i32,
    checks: Vec<YearCheckEntry<'a>>,
}
