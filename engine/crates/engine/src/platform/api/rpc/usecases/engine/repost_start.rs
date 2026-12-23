//! `integrity.repost.start {org, from, to}` — checks that posting is pure (like ERPNext's repost).
//! The posted documents of the period are reposted in their order inside a dry run, with the
//! calculators, and the canonical digests of the rows (`platform::ledger::digest`) of every
//! recorder the repost wrote are compared with those before it. A document whose posting depends on
//! anything but its data and the state before it (the day of the call, a counter, a stale derived
//! row) produces other rows and is listed with the sources that differ. Nothing is kept; a locked
//! period is opened for the dry run only (`PeriodOperation::Verification`). Закон № 996-XIV ст. 9
//! ч. 7.
//!
//! It is a computation in parts (`crate::usecase::Computation`). A part is a month of the period,
//! reposted on the stored books: the state before its documents is the stored state, which is what
//! the purity of posting is about. The parts collect the differences, the rejections, the count and
//! the recorders. Differences are kept by document, so a recorder whose derived rows were
//! recalculated by the repost of an earlier month is listed once, with every source that differed.

use chrono::NaiveDate;
use kernel::Id;
use schemars::JsonSchema;
use std::collections::{BTreeMap, BTreeSet};

use kernel::Period;
use serde::{Deserialize, Serialize};

use crate::ctx::ReadCtx;
use crate::ctx::WriteCtx;
use crate::error::{Error, Result};
use crate::platform::integrity::PeriodKey;
use crate::usecase::{Computation, ErrorCode, Next, Plan};

crate::input! {
    #[derive(Debug)]
    pub struct RepostCheckInput {
        org: ["required", "uuid"],
        from: ["required", "date"],
        to: ["required", "date"],
    }
}

/// A recorder whose rows differ after the repost.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "IntegrityRepostDifference")]
pub struct RepostDifference {
    pub document: Id,
    /// «Реалізація товарів і послуг РН-000012 від 15.03.2026».
    #[serde(rename = "document$")]
    pub document_title: String,
    pub date: Option<NaiveDate>,
    /// The sources of the rows that differ (`primary`, a calculator, a closing step).
    pub sources: Vec<String>,
}

/// A document the repost refused (a closed period, a shortage, a validation error).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "IntegrityRepostError")]
pub struct RepostRefusal {
    pub document: Id,
    pub message: String,
}

/// Result of `integrity.repost.start`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "IntegrityRepostCheck")]
pub struct RepostCheckOutput {
    /// No differences and no refusals.
    pub ok: bool,
    /// How many documents were reposted.
    pub reposted: i64,
    /// How many recorders the repost wrote (the documents and those whose derived rows it
    /// recalculated).
    pub recorders: usize,
    pub differences: Vec<RepostDifference>,
    pub errors: Vec<RepostRefusal>,
}

/// Where the next part of the check begins and what the parts so far found.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RepostCursor {
    /// The month of the next part.
    month: Period,
    /// The months checked.
    done: u64,
    reposted: i64,
    recorders: BTreeSet<Id>,
    differences: BTreeMap<Id, RepostDifference>,
    errors: Vec<RepostRefusal>,
}

pub struct IntegrityRepostStart;

/// The months of the period `from..=to`.
fn months(from: NaiveDate, to: NaiveDate) -> u64 {
    // saturate: `to` is not before `from` (refused by the plan), so the count is positive
    u64::try_from(Period::of(from).months_until(Period::of(to)) + 1).unwrap_or(1)
}

impl Computation for IntegrityRepostStart {
    const NAME: &'static str = "integrity.repost.start";
    /// A trial repost of the documents in a range needs the special permission `audit`.
    const ACCESS: crate::usecase::Access =
        crate::usecase::Access::special(&crate::platform::access::AUDIT);
    const DESCRIPTION: &'static str =
        "Пробне перепроведення документів періоду з порівнянням рухів";
    const DETAILS: &'static str = "Перевірка йде у фоні за місяцями: кожен місяць перепроводиться пробно на збережених даних обліку і нічого не зберігає. Хід і результат — job.get, скасувати — job.cancel. Поки триває місяць, записи колег мають перевагу: місяць повторюється, коли база вільна.";
    const TITLE: Option<&'static str> = Some("Перевірка перепроведення[ {from}][ — {to}]");
    const LABELS: &'static [(&'static str, &'static str)] =
        &[("from", "Початок періоду"), ("to", "Кінець періоду")];
    /// No such organization (1004); a posted document of the period has a type the build does
    /// not register (1006 `UNREGISTERED_DOCUMENT_TYPES`, as `doc.repost`).
    const ERRORS: &'static [ErrorCode] = &[
        ErrorCode::NotFound,
        ErrorCode::Refused("UNREGISTERED_DOCUMENT_TYPES"),
    ];
    type Input = RepostCheckInput;
    type Cursor = RepostCursor;
    type Output = RepostCheckOutput;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn plan(&self, input: &RepostCheckInput, ctx: &ReadCtx<'_>) -> Result<Plan<RepostCursor>> {
        let org: Id = *input.org;
        let (from, to) = (*input.from, *input.to);
        ctx.catalog_item_of("organization", &org)?;
        if from > to {
            return Err(Error::field(
                "to",
                "Кінець періоду не може бути раніше за початок",
            ));
        }
        // A document of a type the build does not register rejects the whole check immediately.
        ctx.repost_count(&org, from, to)?;
        Ok(Plan {
            total: months(from, to),
            start: RepostCursor {
                month: Period::of(from),
                done: 0,
                reposted: 0,
                recorders: BTreeSet::new(),
                differences: BTreeMap::new(),
                errors: Vec::new(),
            },
        })
    }

    fn part(
        &self,
        input: &RepostCheckInput,
        mut at: RepostCursor,
        ctx: &mut WriteCtx<'_>,
    ) -> Result<Next<RepostCursor, RepostCheckOutput>> {
        let org: Id = *input.org;
        let (from, to) = (*input.from, *input.to);
        let month = at.month;
        let found = check_in(
            ctx,
            org,
            from.max(month.first_day()),
            to.min(month.last_day()),
        )?;
        at.reposted += found.reposted;
        at.recorders.extend(found.recorders);
        for d in found.differences {
            match at.differences.get_mut(&d.document) {
                Some(seen) => {
                    seen.sources.extend(d.sources);
                    seen.sources.sort();
                    seen.sources.dedup();
                }
                None => {
                    at.differences.insert(d.document, d);
                }
            }
        }
        at.errors.extend(found.errors);
        at.done += 1;
        if month.last_day() >= to {
            let mut differences: Vec<RepostDifference> = at.differences.into_values().collect();
            differences.sort_by_key(|d| (d.date, d.document));
            return Ok(Next::Done(RepostCheckOutput {
                ok: differences.is_empty() && at.errors.is_empty(),
                reposted: at.reposted,
                recorders: at.recorders.len(),
                differences,
                errors: at.errors,
            }));
        }
        at.month = month.next();
        Ok(Next::More(at))
    }

    fn progress(&self, at: &RepostCursor) -> Option<u64> {
        Some(at.done)
    }
}

/// What the repost of a range found: the parts of [`RepostCheckOutput`] with the recorders it
/// wrote by id.
struct Found {
    reposted: i64,
    recorders: Vec<Id>,
    differences: Vec<RepostDifference>,
    errors: Vec<RepostRefusal>,
}

/// Reposts the documents of `org` dated `from..=to` in the dry run `tx` and returns what differs
/// (see the module docs).
fn check_in(tx: &mut WriteCtx<'_>, org: Id, from: NaiveDate, to: NaiveDate) -> Result<Found> {
    let (result, before) = tx.with_period_key(PeriodKey::verification(org, from), |tx| {
        tx.capturing(|tx| tx.repost_range(&org, from, to))
    })?;
    let mut differences = Vec::new();
    for (recorder, was) in &before {
        let now = tx.recorder_digests(recorder)?;
        let mut sources: Vec<String> = was
            .keys()
            .chain(now.keys())
            .filter(|s| was.get(*s) != now.get(*s))
            .cloned()
            .collect();
        sources.sort();
        sources.dedup();
        if sources.is_empty() {
            continue;
        }
        let date: Option<NaiveDate> = tx.read().document_opt(recorder)?.map(|d| d.date);
        differences.push(RepostDifference {
            document: *recorder,
            document_title: tx
                .read()
                .document_title(recorder)?
                .unwrap_or_else(|| recorder.to_string()),
            date,
            sources,
        });
    }
    differences.sort_by_key(|d| (d.date, d.document));
    Ok(Found {
        reposted: result.reposted,
        recorders: before.keys().copied().collect(),
        differences,
        errors: result
            .errors
            .into_iter()
            .map(|e| RepostRefusal {
                document: e.id,
                message: e.message,
            })
            .collect(),
    })
}

/// Checks posting purity for the documents of `org` dated `from..=to` in one dry run. It serves the
/// adapter `engine.repost` of «Перевірка обліку»: one month of the heavy review, which runs in
/// parts itself.
pub(crate) fn repost_check(
    ctx: &ReadCtx<'_>,
    org: Id,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<RepostCheckOutput> {
    ctx.trial_write(|tx| {
        let found = check_in(tx, org, from, to)?;
        Ok(RepostCheckOutput {
            ok: found.differences.is_empty() && found.errors.is_empty(),
            reposted: found.reposted,
            recorders: found.recorders.len(),
            differences: found.differences,
            errors: found.errors,
        })
    })
}
