//! `integrity.start {org?, from?, to?}` — the full check of the book rules: the document rules for
//! every document in the area and the state rules for every organization in it. Закон № 996-XIV
//! ст. 9 ч. 3–4, ч. 7; Закон № 851-IV ст. 12, ст. 13 ч. 1; Положення № 88 п. 6.4.
//!
//! It is a computation in parts (`crate::usecase::Computation`): each part is one month of an
//! organization's documents (organizations in book order, each from the month of its first document
//! in the area to the month of its last); the final part covers the state rules and what the writes
//! recorded. The parts collect violations and findings in the order of a single run
//! ([`invariants::check_area_full`]).

use chrono::NaiveDate;
use kernel::{Id, Period};
use serde::{Deserialize, Serialize};

use crate::ctx::{ReadCtx, WriteCtx};
use crate::error::{Error, Result};
use crate::platform::integrity::{self as invariants, Area, FindingRow, Violation};
use crate::usecase::{Computation, Next, Plan};

crate::input! {
    #[derive(Debug)]
    pub struct CheckIntegrityInput {
        org: "uuid",
        from: "date",
        to: "date",
    }
}

/// `{ok, violations, findings?}`: `ok` means no violations; `findings` holds what the rules report
/// without blocking (`Warn`/`Info`, a newer rule in a closed period) and is present only when there
/// is something.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct CheckIntegrityOutput {
    pub ok: bool,
    #[schemars(with = "Vec<crate::usecase::refs::Violation>")]
    pub violations: Vec<Violation>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub findings: Vec<FindingRow>,
}

/// The months of an organization's documents that the check walks.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Span {
    org: Id,
    first: Period,
    last: Period,
}

/// Where the next part begins and what the parts so far found.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IntegrityCursor {
    spans: Vec<Span>,
    /// The span of the next part; `spans.len()` means the last part (the state rules).
    span: usize,
    /// The month of the next part in its span.
    month: Option<Period>,
    /// The parts done.
    done: u64,
    violations: Vec<Violation>,
    /// The non-blocking findings of the documents.
    findings: Vec<FindingRow>,
}

pub struct IntegrityStart;

/// The area of the input.
fn area_of(input: &CheckIntegrityInput) -> Area {
    Area {
        org: input.org.map(|o| *o),
        from: input.from.map(|d| *d),
        to: input.to.map(|d| *d),
    }
}

/// The months of a span.
fn months(span: &Span) -> u64 {
    // saturate: a span runs forward (first <= last), the count is at least 1
    u64::try_from(span.first.months_until(span.last) + 1).unwrap_or(1)
}

impl Computation for IntegrityStart {
    const NAME: &'static str = "integrity.start";
    /// The integrity rules of the books (special permission `audit`).
    const ACCESS: crate::usecase::Access =
        crate::usecase::Access::special(&crate::platform::access::AUDIT);
    const DESCRIPTION: &'static str =
        "Перевірка цілісності обліку: регістри й проводки, сальдо після закриття";
    const DETAILS: &'static str = "Перевірка цілісності обліку: регістри відповідають проводкам, сальдо після закриття; повторне закриття — без періоду останнього закритого місяця, з періодом кожного закритого місяця періоду. Перевірка йде у фоні частинами: документи — по місяцю кожної організації, останньою частиною — правила стану організацій. Хід і результат — job.get, скасувати — job.cancel. Поки триває частина, записи колег мають перевагу: частина повторюється, коли база вільна.";
    const TITLE: Option<&'static str> = Some("Перевірка цілісності обліку[ {from}][ — {to}]");
    const LABELS: &'static [(&'static str, &'static str)] =
        &[("from", "Початок періоду"), ("to", "Кінець періоду")];
    type Input = CheckIntegrityInput;
    type Cursor = IntegrityCursor;
    type Output = CheckIntegrityOutput;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn plan(
        &self,
        input: &CheckIntegrityInput,
        ctx: &ReadCtx<'_>,
    ) -> Result<Plan<IntegrityCursor>> {
        if let Some(org) = &input.org {
            ctx.catalog_item_of("organization", org)?;
        }
        let area = area_of(input);
        if let (Some(from), Some(to)) = (area.from, area.to)
            && from > to
        {
            return Err(Error::field(
                "to",
                "Кінець періоду не може бути раніше за початок",
            ));
        }
        let spans: Vec<Span> = invariants::area_document_spans(ctx, &area)?
            .into_iter()
            .map(|(org, first, last): (Id, NaiveDate, NaiveDate)| Span {
                org,
                first: Period::of(first),
                last: Period::of(last),
            })
            .collect();
        Ok(Plan {
            total: spans.iter().map(months).sum::<u64>() + 1,
            start: IntegrityCursor {
                month: spans.first().map(|s| s.first),
                spans,
                span: 0,
                done: 0,
                violations: Vec::new(),
                findings: Vec::new(),
            },
        })
    }

    fn part(
        &self,
        input: &CheckIntegrityInput,
        mut at: IntegrityCursor,
        ctx: &mut WriteCtx<'_>,
    ) -> Result<Next<IntegrityCursor, CheckIntegrityOutput>> {
        let read = ctx.read();
        let ctx = &read;
        let area = area_of(input);
        at.done += 1;
        if let (Some(span), Some(month)) = (at.spans.get(at.span), at.month) {
            // One month of an organization's documents.
            let part = Area {
                org: Some(span.org),
                // The month narrowed by the bounds of the area it has.
                from: Some(
                    area.from
                        .into_iter()
                        .fold(month.first_day(), NaiveDate::max),
                ),
                to: Some(area.to.into_iter().fold(month.last_day(), NaiveDate::min)),
            };
            let mut found = invariants::check_area_documents(ctx, &part)?;
            at.violations.append(&mut found.violations);
            at.findings.append(&mut found.findings);
            if month < span.last {
                at.month = Some(month.next());
            } else {
                at.span += 1;
                at.month = at.spans.get(at.span).map(|s| s.first);
            }
            return Ok(Next::More(at));
        }
        // The last part: the state rules and what the writes recorded.
        let state = invariants::check_area_state(ctx, &area)?;
        at.violations.extend(state.violations);
        let mut findings = state.recorded;
        findings.append(&mut at.findings);
        findings.extend(state.findings);
        Ok(Next::Done(CheckIntegrityOutput {
            ok: at.violations.is_empty(),
            violations: at.violations,
            findings,
        }))
    }

    fn progress(&self, at: &IntegrityCursor) -> Option<u64> {
        Some(at.done)
    }
}
