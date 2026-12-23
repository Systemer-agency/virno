//! `review.*` — «Перевірка обліку»: the catalog of checks, the light review of a period, the heavy
//! review of a month, a single remark, the «Потребує уваги» panel and the signals of a section's
//! panel (the section's workplace). Every method is public (`Access::Public`) and filters its
//! results by the caller's permissions: a check by its `subjects`, a remark by its `requires`.

mod attention_list;
mod check;
mod check_list;
mod recalculation_start;
mod remark_get;
mod signal_list;

pub use attention_list::{AttentionInput, AttentionItem, AttentionOutput, ReviewAttentionList};
pub use check::{ReviewCheck, ReviewCheckInput, ReviewCheckOutput};
pub use check_list::{
    ReviewCheckInfo, ReviewCheckList, ReviewCheckListInput, ReviewCheckListOutput,
};
pub use recalculation_start::{
    RecalculationCursor, RecalculationInput, RecalculationOutput, ReviewRecalculationStart,
};
pub use remark_get::{RemarkGetInput, RemarkGetOutput, ReviewRemarkGet};
pub use signal_list::{ReviewSignalList, SignalListInput, SignalListOutput};

use chrono::{Datelike, NaiveDate};
use kernel::Id;

use crate::app::CoreBuilder;
use crate::ctx::ReadCtx;
use crate::error::{Error, FieldError, Result};
use crate::platform::review::{ReviewMeta, ReviewRegistry};

pub(crate) fn register(app: &mut CoreBuilder<'_>) {
    app.usecase(ReviewCheckList);
    app.usecase(ReviewCheck);
    app.computation(ReviewRecalculationStart);
    app.usecase(ReviewRemarkGet);
    app.usecase(ReviewAttentionList);
    app.usecase(ReviewSignalList);
}

/// The longest period of one review, months.
pub(crate) const MAX_MONTHS: i32 = 12;

/// Period errors: `from ≤ to`, at most 12 months.
pub(crate) fn period_errors(from: NaiveDate, to: NaiveDate) -> Vec<FieldError> {
    if from > to {
        return vec![FieldError::new(
            "to",
            "Кінець періоду не може бути раніше за початок",
        )];
    }
    let index = |d: NaiveDate| i64::from(d.year()) * 12 + i64::from(d.month0());
    if index(to) - index(from) >= i64::from(MAX_MONTHS) {
        return vec![FieldError::new(
            "to",
            "Перевірка обліку — не більше ніж за 12 місяців: оберіть коротший період",
        )];
    }
    Vec::new()
}

/// Reports all field errors at once (1001) before anything is counted, then checks the organization
/// (1004).
pub(crate) fn check_fields(ctx: &ReadCtx<'_>, org: &Id, errors: Vec<FieldError>) -> Result<()> {
    Error::check(errors)?;
    ctx.catalog_item_of("organization", org)?;
    Ok(())
}

/// The checks named by `checks` (each must be a registered check of the method), or the default set
/// when none are named. An unknown check, or one of the other method, is a field error (added to
/// `errors`).
pub(crate) fn selected(
    ctx: &ReadCtx<'_>,
    checks: Option<&[String]>,
    heavy: bool,
    errors: &mut Vec<FieldError>,
) -> Vec<String> {
    let registry = ReviewRegistry::of(ctx.app());
    let of_method = |m: &ReviewMeta| m.is_recalculation() == heavy;
    let Some(named) = checks else {
        return registry
            .reviews
            .iter()
            .filter(|e| of_method(&e.meta) && (heavy || e.meta.default_on))
            .map(|e| e.meta.code.clone())
            .collect();
    };
    for (i, code) in named.iter().enumerate() {
        match registry.get(code) {
            Some(e) if of_method(&e.meta) => {}
            Some(_) if heavy => errors.push(crate::error::FieldError::new(
                format!("checks[{i}]"),
                format!("«{code}» рахує перевірка обліку без перерахунку (review.check)"),
            )),
            Some(_) => errors.push(crate::error::FieldError::new(
                format!("checks[{i}]"),
                format!(
                    "«{code}» рахує лише перевірка з перерахунком (review.recalculation.start)"
                ),
            )),
            None => errors.push(crate::error::FieldError::new(
                format!("checks[{i}]"),
                format!("Перевірки обліку «{code}» немає: перелік — review.check.list"),
            )),
        }
    }
    named.to_vec()
}
