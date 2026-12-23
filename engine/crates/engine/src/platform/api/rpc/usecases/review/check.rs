//! `review.check {org, from, to, checks?, includeMarked?, cursor?, limit?}` — the light review of a
//! period: a summary by check and the remarks in pages. It works on a database snapshot without the
//! write lock (`query_only`), so others can write while it counts. It runs only the checks that
//! need no dry run, and only those the caller may see; the summary is counted after filtering by
//! permissions.

use chrono::NaiveDate;
use kernel::Id;
use serde::Serialize;

use crate::ctx::ReadCtx;
use crate::error::{Error, Result};
use crate::platform::review::run::{Caller, CheckSummary, Weight, run_checks};
use crate::platform::review::{Remark, ReviewScope};
use crate::usecase::{ErrorCode, Query};

crate::input! {
    #[derive(Debug)]
    pub struct ReviewCheckInput {
        org: ["required", "uuid"],
        from: ["required", "date"],
        to: ["required", "date"],
        checks: {"list_of": ["required", "string"]},
        includeMarked: "boolean",
        // The bounds of `limit` and the form of `cursor` are checked in `execute` together with the
        // period and the checks, so all field errors come at once, before the review.
        cursor: "string",
        limit: "integer",
    }
}

/// The maximum and default number of remarks on a page.
pub(crate) const MAX_LIMIT: i64 = 500;
pub(crate) const DEFAULT_LIMIT: i64 = 100;

#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "ReviewCheckResult")]
pub struct ReviewCheckOutput {
    pub org: Id,
    pub from: NaiveDate,
    pub to: NaiveDate,
    /// When the review ran (UTC).
    pub checked_at: String,
    /// The `seq` of the change feed at the time of the run: a newer row in `changes.since` means
    /// the data changed after the review.
    pub seq: i64,
    pub summary: Vec<CheckSummary>,
    pub remarks: Vec<Remark>,
    /// The cursor of the next page; absent on the last page.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next: Option<String>,
}

/// The offset a cursor names.
pub(crate) fn offset_of(cursor: Option<&str>) -> Result<usize> {
    match cursor {
        None => Ok(0),
        Some(c) => c
            .parse::<usize>()
            .map_err(|_| Error::field("cursor", "Курсор — значення next попередньої сторінки")),
    }
}

/// The page of `limit` items from `offset` and the cursor of the next one.
pub(crate) fn page(
    remarks: Vec<Remark>,
    offset: usize,
    limit: Option<i64>,
) -> Result<(Vec<Remark>, Option<String>)> {
    let limit = match limit {
        None => DEFAULT_LIMIT,
        Some(l) if (1..=MAX_LIMIT).contains(&l) => l,
        Some(_) => {
            return Err(Error::field(
                "limit",
                format!("Від 1 до {MAX_LIMIT} зауважень на сторінку"),
            ));
        }
    };
    let limit = usize::try_from(limit).map_err(|e| Error::internal(e.to_string()))?;
    let total = remarks.len();
    let end = offset.saturating_add(limit);
    let next = (end < total).then(|| end.to_string());
    let page = remarks.into_iter().skip(offset).take(limit).collect();
    Ok((page, next))
}

pub struct ReviewCheck;

impl Query for ReviewCheck {
    const NAME: &'static str = "review.check";
    /// Runs the book rules over the database: a computation for the read connections.
    type Speed = crate::usecase::SlowOnLargeData;
    /// Program metadata: every remark is filtered by the right needed to see it.
    const ACCESS: crate::usecase::Access = crate::usecase::Access::Public;
    const DESCRIPTION: &'static str = "Перевірка за період";
    const DETAILS: &'static str = "Легкий огляд без блокування запису бази: зведення за перевірками й зауваження сторінками (що не так, чому, як виправити, куди перейти, важливість, строк). Без переліку перевірок — типовий набір; перевірки з перерахунком — окремим методом «Перевірка з перерахунком».";
    const SINCE: &'static str = crate::usecase::API_NEXT;
    const LABELS: &'static [(&'static str, &'static str)] = &[
        ("from", "Початок періоду"),
        ("to", "Кінець періоду"),
        ("checks", "Перевірки"),
        ("includeMarked", "Показати позначені"),
        ("cursor", "Курсор"),
        ("limit", "Зауважень на сторінку"),
    ];
    const PAGING: Option<crate::usecase::Paging> = Some(crate::usecase::Paging::Cursor {
        param: "cursor",
        next: "next",
        limit_max: Some(500),
    });
    const ERRORS: &'static [ErrorCode] = &[ErrorCode::Validation, ErrorCode::NotFound];
    type Input = ReviewCheckInput;
    type Output = ReviewCheckOutput;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, input: ReviewCheckInput, ctx: &ReadCtx<'_>) -> Result<ReviewCheckOutput> {
        let (org, from, to) = (*input.org, *input.from, *input.to);
        // Reports all field errors at once, before the review is counted (the limit and the cursor
        // also by their LIVR rules).
        let mut errors = super::period_errors(from, to);
        let checks = super::selected(ctx, input.checks.as_deref(), false, &mut errors);
        let offset = match offset_of(input.cursor.as_deref()) {
            Ok(o) => o,
            Err(Error::Validation { messages: mut e }) => {
                errors.append(&mut e);
                0
            }
            Err(e) => return Err(e),
        };
        if let Err(Error::Validation { messages: mut e }) = page(Vec::new(), 0, input.limit) {
            errors.append(&mut e);
        }
        super::check_fields(ctx, &org, errors)?;
        // Remark marks: nothing is marked yet, so `includeMarked` changes nothing.
        let _ = input.include_marked;
        let caller = Caller {
            view: ctx.access(),
            today: ctx.today(),
        };
        let scope = ReviewScope {
            org,
            from,
            to,
            today: caller.today,
        };
        let ran = run_checks(
            ctx,
            &caller,
            &scope,
            Weight::Light,
            &|m| checks.contains(&m.code),
            None,
        )?;
        let (remarks, next) = page(ran.remarks, offset, input.limit)?;
        Ok(ReviewCheckOutput {
            org,
            from,
            to,
            checked_at: crate::ctx::now_ts(),
            seq: ctx.feed_head()?,
            summary: ran.summary,
            remarks,
            next,
        })
    }
}
