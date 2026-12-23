//! `engine.closing`: in the light review, the diagnostics of the closing steps stored with the
//! closed months of the period. They are what the closing reported when it closed the month
//! (`pri_core_closing_periods.steps`, the same diagnostics as `closing.month.get`). The diagnostics
//! of an open month exist only in a dry run of its closing, in the heavy adapter
//! `engine.closing_preview`.
//!
//! The key is `{step, period, link}`. A step may give several diagnostics with the same
//! `(code, link)`, either without a link (`staff_over`) or with the same link that names no subject
//! (`loan_overdue`: the register of the contracts for every overdue contract). Their key is then
//! `{step, period, link, ordinal}` and they are not markable: with no subject, a mark of contract A
//! would hide B.

use std::collections::HashMap;

use chrono::Datelike;
use kernel::Period;
use serde_json::{Value, json};

use crate::accounting::closing::orchestrator::{MonthStatus, StepResult, status_of};
use crate::accounting::closing::sections::MONTH_PROCESSOR;
use crate::error::Result;
use crate::platform::access::ProcAction;
use crate::platform::api::target::Target;
use crate::platform::closing::{Diagnostic, Severity};
use crate::platform::integrity::Gate;
use crate::platform::review::{
    Identity, MarkRule, Remark, Review, ReviewCtx, ReviewMeta, ReviewScope, SINCE, Source,
    canonical_json,
};

/// Adapter code.
pub(crate) const CODE: &str = "engine.closing";

/// Turns a step's diagnostic into a remark: an `ERROR` of a step blocks the closing, the step and
/// the month go to the details and the key, and the target is the closing of the month.
pub(crate) fn remark_of(
    step: (&str, &str),
    period: Period,
    d: &Diagnostic,
    ordinal: Option<usize>,
) -> Remark {
    let Diagnostic {
        severity,
        code,
        message,
        cause,
        fix,
        link,
        deadline,
        table,
    } = d;
    let (step_code, step_label) = step;
    let mut key = json!({"step": step_code, "period": period.to_string(), "link": link});
    if let (Some(n), Value::Object(m)) = (ordinal, &mut key) {
        m.insert("ordinal".to_string(), json!(n));
    }
    Remark::of(*severity, code, message.clone())
        .label_as(step_label.to_string())
        .key(key)
        .maybe_why(cause.clone())
        .maybe_fix(fix.clone())
        .maybe_link(link.clone())
        .maybe_deadline(*deadline)
        .maybe_table(table.clone())
        .at(period.last_day())
        .details(json!({"step": {"code": step_code, "label": step_label}}))
        .essence(json!({"message": message, "table": table, "link": link}))
        .blocking((*severity == Severity::Error).then_some(Gate::Close))
        .target_of(Target::Closing {
            period: Some(period),
            year: None,
        })
}

/// Whether a diagnostic reports a problem: a warning or an error. A step's `INFO` reports what the
/// step did («Рахунки доходів і витрат закрито», «Закриття фінансового результату (79 → 44)»); like
/// a control's `ok: true`, it is not a remark.
pub(crate) fn says_something(d: &Diagnostic) -> bool {
    match d.severity {
        Severity::Error | Severity::Warning => true,
        Severity::Info => false,
    }
}

/// Adds the remarks for the diagnostics of a month's steps (with their ordinals).
pub(crate) fn remarks_of_steps(period: Period, steps: &[StepResult], out: &mut Vec<Remark>) {
    for s in steps {
        let key = |d: &Diagnostic| (d.code.clone(), canonical_json(&json!(d.link)));
        let diagnostics: Vec<&Diagnostic> =
            s.diagnostics.iter().filter(|d| says_something(d)).collect();
        let mut counts: HashMap<(String, String), usize> = HashMap::new();
        for d in &diagnostics {
            *counts.entry(key(d)).or_default() += 1;
        }
        let mut seen: HashMap<(String, String), usize> = HashMap::new();
        for d in diagnostics {
            let k = key(d);
            let ordinal = if counts.get(&k).is_some_and(|n| *n > 1) {
                let n = seen.entry(k).or_default();
                *n += 1;
                Some(*n)
            } else {
                None
            };
            out.push(remark_of((&s.code, &s.label), period, d, ordinal));
        }
    }
}

/// The code of the remark «закритий місяць змінено після закриття».
pub(crate) const NEEDS_RECLOSE: &str = "engine.closed_month_changed";

/// Builds the remark for a closed month that needs reclosing: its figures (the reports and the
/// declarations made from it) no longer match the books. It is an error that closing the month
/// again fixes.
pub(crate) fn needs_reclose(period: Period) -> Remark {
    Remark::of(
        Severity::Error,
        NEEDS_RECLOSE,
        format!(
            "{} закрито, але дані місяця змінились після закриття",
            crate::platform::report::month_label(period.last_day())
        ),
    )
    .label_as("Закритий місяць змінено".to_string())
    .key(json!({"step": "reclose", "period": period.to_string()}))
    .why("Після закриття місяця в ньому змінено документи чи дані, які читало закриття: результати й звітність місяця вже не відповідають обліку")
    .fix("Перезакрийте місяць: «Закриття місяця» → закрити ще раз")
    .at(period.last_day())
    .details(json!({"status": "NEEDS_RECLOSE"}))
    .target_of(Target::Closing {
        period: Some(period),
        year: None,
    })
}

/// The months of `from..=to`.
pub(crate) fn months(from: chrono::NaiveDate, to: chrono::NaiveDate) -> Vec<Period> {
    let mut out = Vec::new();
    let mut p = Period::of(from);
    while p.first_day() <= to {
        out.push(p);
        p = p.next();
    }
    out
}

/// The adapter `engine.closing` (light).
pub(crate) struct Closing;

impl Review for Closing {
    fn meta(&self) -> ReviewMeta {
        ReviewMeta::new(
            CODE,
            "Діагностики закриття місяця",
            "Попередження й помилки кроків закриття, збережені із закритими місяцями періоду",
            Identity::PerPeriod,
            MarkRule::Same,
            // The source is `closing.month.get` (`processor:closing.month:VIEW`).
            Source::processor(MONTH_PROCESSOR, ProcAction::View),
        )
        .area("Закриття періоду")
        .norm(crate::platform::integrity::Basis::new(
            "НП(С)БО 1",
            "розд. III",
        ))
        .since(SINCE)
        .default_on(true)
    }

    fn run(&self, ctx: &ReviewCtx<'_>, scope: &ReviewScope, out: &mut Vec<Remark>) -> Result<()> {
        let read = ctx.read();
        let wanted = months(scope.from, scope.to);
        for year in scope.from.year()..=scope.to.year() {
            let y = crate::accounting::closing::usecases::check_year(i64::from(year))?;
            for m in status_of(&read, &scope.org, y, true)?.months {
                let closed = matches!(m.status, MonthStatus::Closed | MonthStatus::NeedsReclose);
                if !closed || !wanted.contains(&m.period) {
                    continue;
                }
                // Reports a closed month whose data changed after its closing. The closing already
                // tracks this status, so it costs no extra database work (the heavy review computes
                // the rule `engine.closed_month_is_current`).
                if m.status == MonthStatus::NeedsReclose && ctx.wants(NEEDS_RECLOSE) {
                    out.push(needs_reclose(m.period));
                }
                if let Some(steps) = &m.steps {
                    remarks_of_steps(m.period, steps, out);
                }
            }
        }
        Ok(())
    }
}
