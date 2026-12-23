//! `engine.year_checks`: the checks of the closing of a year, that is, what the contributions to
//! `YearCloseChecks` find (the balance of the statements and the line 2350, from the module of the
//! statements). They are computed when the period of the review ends on December 31. Nothing is
//! stored: the closing of the year computes them when it runs, and so does the review. An `ERROR`
//! blocks the closing of the year.

use chrono::{Datelike, NaiveDate};
use serde_json::json;

use crate::accounting::closing::hooks::ClosingHooks;
use crate::accounting::closing::sections::MONTH_PROCESSOR;
use crate::error::Result;
use crate::platform::access::ProcAction;
use crate::platform::api::target::Target;
use crate::platform::closing::{Diagnostic, Severity};
use crate::platform::integrity::Gate;
use crate::platform::review::{
    Identity, MarkRule, Remark, Review, ReviewCtx, ReviewMeta, ReviewScope, SINCE, Source,
};

/// Adapter code.
pub(crate) const CODE: &str = "engine.year_checks";

/// A diagnostic of a check of the year as a remark: the key `{step, period, link}` with
/// the step `closing.year` and the year as the period.
pub(crate) fn remark_of(end: NaiveDate, d: &Diagnostic, ordinal: Option<usize>) -> Remark {
    let year = end.year();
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
    let mut key = json!({"step": "closing.year", "period": year.to_string(), "link": link});
    if let (Some(n), serde_json::Value::Object(m)) = (ordinal, &mut key) {
        m.insert("ordinal".to_string(), json!(n));
    }
    Remark::of(*severity, code, message.clone())
        .label_as("Перевірка закриття року")
        .key(key)
        .maybe_why(cause.clone())
        .maybe_fix(fix.clone())
        .maybe_link(link.clone())
        .maybe_deadline(*deadline)
        .maybe_table(table.clone())
        .details(json!({"step": {"code": "closing.year", "label": "Закриття року"}, "year": year}))
        .essence(json!({"message": message, "table": table, "link": link}))
        .blocking((*severity == Severity::Error).then_some(Gate::Close))
        .target_of(Target::Closing {
            period: None,
            year: Some(year),
        })
        .at(end)
}

/// The adapter `engine.year_checks` (light).
pub(crate) struct YearChecks;

impl Review for YearChecks {
    fn meta(&self) -> ReviewMeta {
        ReviewMeta::new(
            CODE,
            "Перевірка закриття року",
            "Невідповідності, які знаходить закриття року: баланс фінансової звітності, рядок 2350 звіту про фінансові результати",
            Identity::PerPeriod,
            MarkRule::Same,
            // The source is `closing.year.close`, which runs these checks
            // (`processor:closing.month:RUN`). A viewer of the closing is denied it, because the
            // figures of the balance are not for them.
            Source::processor(MONTH_PROCESSOR, ProcAction::Run),
        )
        .area("Закриття періоду")
        .norm(crate::platform::integrity::Basis::new("НП(С)БО 1", "розд. III"))
        .since(SINCE)
        .default_on(true)
        // A period that does not end with the year (November) has none; a year with an unbalanced
        // balance has a warning.
    }

    fn run(&self, ctx: &ReviewCtx<'_>, scope: &ReviewScope, out: &mut Vec<Remark>) -> Result<()> {
        let first = kernel::dates::first_day_of_year(scope.to);
        let last = kernel::dates::last_day_of_year(scope.to);
        // Runs the checks of a year only when the period ends with the year.
        if scope.to != last {
            return Ok(());
        }
        let read = ctx.read();
        let mut found: Vec<Diagnostic> = Vec::new();
        for hook in ClosingHooks::year_checks(read.app()) {
            found.extend(
                hook.item()
                    .check(&read, &scope.org, first, last)?
                    .into_iter()
                    .filter(super::closing::says_something),
            );
        }
        let mut counts: std::collections::HashMap<(String, String), usize> =
            std::collections::HashMap::new();
        let key = |d: &Diagnostic| {
            (
                d.code.clone(),
                crate::platform::review::canonical_json(&json!(d.link)),
            )
        };
        for d in &found {
            *counts.entry(key(d)).or_default() += 1;
        }
        let mut seen: std::collections::HashMap<(String, String), usize> =
            std::collections::HashMap::new();
        for d in &found {
            let k = key(d);
            let ordinal = if counts.get(&k).is_some_and(|n| *n > 1) {
                let n = seen.entry(k).or_default();
                *n += 1;
                Some(*n)
            } else {
                None
            };
            out.push(remark_of(last, d, ordinal));
        }
        Ok(())
    }
}
