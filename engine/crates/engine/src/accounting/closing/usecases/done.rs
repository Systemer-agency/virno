//! What the closing commands write and return: `closing.month.close`, `closing.year.close` and
//! `closing.plan.step` keep a receipt (the organization, the month or the year, whether it closed,
//! the closing document, the status and the lock date) and, as [`Messages`], what the database
//! cannot give after the commit: the text of a failure, the messages of the steps of a failed run
//! (the field is the code of the step) and the year-end checks. The response is built from the
//! receipt; the steps of a month with their entries and diagnostics are read with
//! `closing.month.get` (a failed step that wrote inside a rolled-back savepoint no longer has
//! entries: `closing.month.preview` shows them).

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::prelude::*;

use crate::accounting::closing::orchestrator::{MonthReport, MonthStatus, YearReport};
use crate::accounting::format::period_title;
use crate::usecase::{Code, Messages};

/// The code of a value serialized as a string (`CLOSED`, `ERROR`).
pub(crate) fn code_of<T: serde::Serialize>(value: &T) -> Result<Code> {
    let value = serde_json::to_value(value)?;
    let serde_json::Value::String(s) = value else {
        return Err(Error::internal(format!("код «{value}» — не рядок")));
    };
    Code::new(s)
}

/// The value of a code ([`code_of`]).
pub(crate) fn of_code<T: serde::de::DeserializeOwned>(code: &Code) -> Result<T> {
    Ok(serde_json::from_value(serde_json::Value::String(
        code.as_str().to_string(),
    ))?)
}

crate::receipt! {
    /// What `closing.month.close` did (see the module docs): `error` is the text of a failure (one
    /// notice on the field `period`); `notices` are the errors of the steps of a failed run (the
    /// field is the code of the step, `code` the code of the diagnostic).
    pub struct MonthCloseDone {
        pub org: Id,
        pub period: Period,
        pub closed: bool,
        pub doc_id: Option<Id>,
        pub status: Code,
        pub lock_date: Option<NaiveDate>,
        pub error: Messages,
        pub notices: Messages,
    }
}

impl MonthCloseDone {
    /// The receipt of a month closing.
    pub(crate) fn of(r: &MonthReport) -> Result<MonthCloseDone> {
        let notices = if r.closed {
            Vec::new()
        } else {
            r.steps
                .iter()
                .flat_map(|s| {
                    s.diagnostics
                        .iter()
                        .filter(|d| d.severity == Severity::Error)
                        .map(|d| {
                            FieldError::new(s.code.as_str(), d.message.as_str()).with_code(&d.code)
                        })
                })
                .collect()
        };
        Ok(MonthCloseDone {
            org: r.org,
            period: r.period,
            closed: r.closed,
            doc_id: r.doc_id,
            status: code_of(&r.status)?,
            lock_date: r.lock_date,
            error: Messages::new(
                r.error
                    .iter()
                    .map(|e| FieldError::new("period", e.as_str()))
                    .collect(),
            ),
            notices: Messages::new(notices),
        })
    }
}

impl MonthCloseDone {
    /// Builds the receipt from the response of `closing.month.close` when code calls it (a step of
    /// a plan).
    pub(crate) fn of_answer(a: &MonthClosed) -> Result<MonthCloseDone> {
        Ok(MonthCloseDone {
            org: a.org,
            period: a.period,
            closed: a.closed,
            doc_id: a.doc_id,
            status: code_of(&a.status)?,
            lock_date: a.lock_date,
            error: Messages::new(
                a.error
                    .iter()
                    .map(|e| FieldError::new("period", e.as_str()))
                    .collect(),
            ),
            notices: Messages::new(a.notices.clone()),
        })
    }
}

/// The response of `closing.month.close` (and a month in that of `closing.year.close` or
/// `closing.plan.step`): the month after the call. Its steps come from `closing.month.get`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "ClosingMonthClosed")]
pub struct MonthClosed {
    pub org: Id,
    pub period: Period,
    pub label: String,
    /// The month was closed by this call.
    pub closed: bool,
    /// Status of the month after the call.
    pub status: MonthStatus,
    pub doc_id: Option<Id>,
    pub lock_date: Option<NaiveDate>,
    /// Why the closing did not complete.
    pub error: Option<String>,
    /// The errors of the steps of a failed closing: `field` is the code of the step, `code` that of
    /// the diagnostic. Empty when the month closed (its steps come from `closing.month.get`; a
    /// failed closing of a month not closed before keeps its steps there too). These are errors,
    /// not warnings, and belong to a step, not to a value of the request, so the schema is
    /// `ClosingStepError`, with no `pointer` (a warning of a step is in its diagnostics of
    /// `closing.month.get`).
    #[serde(default)]
    #[schemars(with = "Vec<crate::usecase::refs::ClosingStepError>")]
    pub notices: Vec<FieldError>,
}

impl MonthClosed {
    /// Builds the response from a receipt.
    pub(crate) fn of(done: &MonthCloseDone) -> Result<MonthClosed> {
        Ok(MonthClosed {
            org: done.org,
            period: done.period,
            label: period_title(done.period),
            closed: done.closed,
            status: of_code(&done.status)?,
            doc_id: done.doc_id,
            lock_date: done.lock_date,
            error: done.error.iter().next().map(|e| e.message.clone()),
            notices: done.notices.iter().cloned().collect(),
        })
    }
}

crate::receipt! {
    /// What `closing.year.close` did (see the module docs): the months it closed and the year-end
    /// checks. In `checks` the field is the code of the check and `code` its severity; their causes
    /// and fixes follow in the same order (an empty message means none).
    pub struct YearCloseDone {
        pub org: Id,
        pub year: i64,
        pub closed: bool,
        pub months: Vec<MonthCloseDone>,
        pub checks: Messages,
        pub check_causes: Messages,
        pub check_fixes: Messages,
    }
}

impl YearCloseDone {
    /// The receipt of a year closing.
    pub(crate) fn of(r: &YearReport) -> Result<YearCloseDone> {
        let mut checks = Vec::new();
        let mut causes = Vec::new();
        let mut fixes = Vec::new();
        for c in &r.checks {
            checks.push(
                FieldError::new(c.code.as_str(), c.message.as_str())
                    .with_code(code_of(&c.severity)?.as_str()),
            );
            causes.push(FieldError::new(c.code.as_str(), text_or_none(&c.cause)));
            fixes.push(FieldError::new(c.code.as_str(), text_or_none(&c.fix)));
        }
        Ok(YearCloseDone {
            org: r.org,
            year: i64::from(r.year),
            closed: r.closed,
            months: r
                .months
                .iter()
                .map(MonthCloseDone::of)
                .collect::<Result<_>>()?,
            checks: Messages::new(checks),
            check_causes: Messages::new(causes),
            check_fixes: Messages::new(fixes),
        })
    }
}

/// The response of `closing.year.close`: the months it closed (their steps come from
/// `closing.month.get`) and the year-end checks.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "ClosingYearClosed")]
pub struct YearClosed {
    pub org: Id,
    pub year: i32,
    /// All months of the year are closed after the call.
    pub closed: bool,
    /// Months closed by this call, in order (the last one may have failed).
    pub months: Vec<MonthClosed>,
    pub checks: Vec<Diagnostic>,
}

impl YearClosed {
    /// Builds the response from a receipt.
    pub(crate) fn of(done: &YearCloseDone) -> Result<YearClosed> {
        let text = |n: &Messages, i: usize| {
            n.iter()
                .nth(i)
                .map(|e| e.message.clone())
                .filter(|m| !m.is_empty())
        };
        let mut checks = Vec::new();
        for (i, c) in done.checks.iter().enumerate() {
            let severity: Severity = match &c.code {
                Some(code) => of_code(&Code::new(code.as_str())?)?,
                None => Severity::Info,
            };
            checks.push(Diagnostic::restored(
                severity,
                &c.field,
                c.message.clone(),
                text(&done.check_causes, i),
                text(&done.check_fixes, i),
            ));
        }
        Ok(YearClosed {
            org: done.org,
            year: i32::try_from(done.year).map_err(|_| Error::internal("рік поза i32"))?,
            closed: done.closed,
            months: done
                .months
                .iter()
                .map(MonthClosed::of)
                .collect::<Result<_>>()?,
            checks,
        })
    }
}

/// The message of a cause or a fix in the receipt: the text, or an empty message if there is none
/// (the positional encoding of [`YearCloseDone`], read back by `text`).
fn text_or_none(text: &Option<String>) -> &str {
    match text {
        Some(t) => t,
        None => "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accounting::closing::orchestrator::{StepResult, StepStatus};
    use crate::platform::closing::{Diagnostic, Severity, StepScope};

    /// The errors of the steps of a failed closing, as the response serializes them, match the
    /// schema that `MonthClosed.notices` names, `ClosingStepError`: every key it requires (no
    /// `pointer`, which an error of a step does not have) and no key that `FieldWarning` does not
    /// describe; step warnings are not among them.
    #[test]
    fn the_errors_of_the_steps_match_their_schema() {
        let step = StepResult {
            code: "cash.control".into(),
            label: "Контроль каси".into(),
            order: 1,
            scope: StepScope::EveryMonth,
            status: StepStatus::Error,
            movements: 0,
            entries: Vec::new(),
            diagnostics: vec![
                Diagnostic::new(Severity::Error, "cash.test_error", "Помилка кроку")
                    .cause("Причина"),
                Diagnostic::new(Severity::Warning, "cash.test_warning", "Попередження кроку"),
            ],
            skip_reason: None,
            check: false,
            not_applicable: None,
            ran_at: None,
            processors: Vec::new(),
        };
        let report = MonthReport {
            org: Id::new(),
            period: Period::new(2026, 3).unwrap(),
            label: "березень 2026".into(),
            closed: false,
            preview: false,
            status: MonthStatus::Open,
            doc_id: None,
            lock_date: None,
            error: None,
            steps: vec![step],
        };
        let done = MonthCloseDone::of(&report).unwrap();
        let answer = serde_json::to_value(MonthClosed::of(&done).unwrap()).unwrap();

        let item = &schemars::schema_for!(MonthClosed).to_value()["properties"]["notices"]["items"];
        assert_eq!(
            item["$ref"], "#/components/schemas/ClosingStepError",
            "the schema of MonthClosed.notices"
        );
        let shared = crate::platform::api::openrpc::components::shared();
        let schema = &shared["ClosingStepError"];
        assert_eq!(
            schema["allOf"][0]["$ref"], "#/components/schemas/FieldWarning",
            "ClosingStepError is a FieldWarning"
        );
        let described = shared["FieldWarning"]["properties"].as_object().unwrap();
        let notices = answer["notices"].as_array().unwrap();
        assert_eq!(
            notices.len(),
            1,
            "the warning of a step is not an error: {answer}"
        );
        let notice = notices[0].as_object().unwrap();
        for key in schema["required"].as_array().unwrap() {
            let key = key.as_str().unwrap();
            assert!(
                notice.get(key).is_some_and(serde_json::Value::is_string),
                "{key} of {notice:?}"
            );
        }
        for key in notice.keys() {
            assert!(described.contains_key(key), "{key} is not described");
        }
        assert_eq!(notice["field"], "cash.control");
        assert_eq!(notice["code"], "cash.test_error");
    }
}
