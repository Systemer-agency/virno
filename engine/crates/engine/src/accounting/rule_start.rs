//! From what day a changed accounting rule acts in a database made by an earlier release.
//!
//! A release may correct a rule by which the calculators, the closing steps and the returns read
//! the books. A new database follows the corrected rule from its first document. A database of an
//! earlier release already has closed months and filed returns made by the former rule, and the
//! program neither changes them nor refuses new documents because of them (Закон № 996-XIV ст. 9
//! ч. 5: an entry of an earlier period is corrected by the accountant, not by an update). So the
//! first opening of such a database by the new release records, for each organization, the last day
//! that is *fixed*: closed, locked or filed. The former rule keeps acting through that day, the
//! new one from the next.
//!
//! * [`ChangedRule`] names the rule; the module that owns the rule registers a seeder that calls
//!   [`adopt`] (a seeder runs once per database, and a new database has no organization yet, so it
//!   gets no record).
//! * The code of the rule asks [`fixed_through`] and keeps the former behaviour for what is dated
//!   on or before that day.
//! * The record is valid from the first day of the new rule, so the calculators that declare the
//!   register ([`crate::calc::Reads::info`]) replay their open days by the new rule at the end of
//!   the opening ([`crate::App::init`]).

use chrono::NaiveDate;
use kernel::{Id, dates};

use crate::DimFormat;
use crate::ctx::{ReadCtx, WriteCtx};
use crate::error::Result;
use crate::posting::BoundedReads;
use crate::typed::{InfoRecordValue, RegisterRecord};

/// The information register «Початок дії змінених правил програми».
pub const RULE_START: &str = "rule_start";

/// A rule that a release changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChangedRule {
    /// The code in the namespace of the module (`vat.price_decrease_line_15`).
    pub code: &'static str,
}

/// The record of one organization and rule, valid from the first day of the new rule.
#[derive(RegisterRecord, Debug, Clone, PartialEq, Eq)]
#[register(
    code = "rule_start",
    label = "Початок дії змінених правил програми",
    info, overlap = exclusive, class = closing_input,
    org_scoped
)]
pub struct RuleStartRecord {
    #[dim(label = "Правило", ctor = code(DimFormat::Text))]
    pub rule: String,
    /// The last day of the former rule; blank if nothing was fixed at the update, so the new rule
    /// acts for the whole books.
    #[value(label = "Останній день попереднього правила")]
    pub fixed_through: Option<NaiveDate>,
}

/// Registers the register (the core).
pub(crate) fn register(app: &mut crate::app::CoreBuilder<'_>) {
    app.register(RuleStartRecord::info_def());
}

/// The last day on which `org` keeps the former `rule`. `None`: the new rule acts for the whole
/// books (a database made with it, or an update that found nothing closed or filed).
pub fn fixed_through(
    ctx: &dyn BoundedReads,
    org: &Id,
    rule: &ChangedRule,
) -> Result<Option<NaiveDate>> {
    let mut last = None;
    for rec in ctx.info_history(RULE_START, Some(org), &[rule.code])? {
        last = last.max(RuleStartRecord::from_record(&rec)?.fixed_through);
    }
    Ok(last)
}

/// Whether the new `rule` acts for `org` on `date` ([`fixed_through`]).
pub fn acts_on(
    ctx: &dyn BoundedReads,
    org: &Id,
    rule: &ChangedRule,
    date: NaiveDate,
) -> Result<bool> {
    Ok(fixed_through(ctx, org, rule)?.is_none_or(|last| date > last))
}

/// The body of the seeder of `rule`: records its start for every organization that already has
/// books. `filed` names the last day of the returns that the rule changes and that were already
/// given to the tax office (a month may be filed and not closed).
pub fn adopt(
    ctx: &mut WriteCtx<'_>,
    rule: &ChangedRule,
    filed: impl Fn(&ReadCtx<'_>, &Id) -> Result<Option<NaiveDate>>,
) -> Result<()> {
    let orgs: Vec<Id> = ctx.read().organizations()?.iter().map(|o| o.id).collect();
    for org in orgs {
        let read = ctx.read();
        let closed = crate::closing::recorded_closed_months(&read, &org)?
            .into_iter()
            .max()
            .map(kernel::Period::last_day);
        let fixed = closed
            .max(read.stored_lock_date(&org)?)
            .max(filed(&read, &org)?);
        let start = match fixed {
            Some(day) => dates::next_day(day),
            None => match ctx.first_movement_date(&org)? {
                Some(first) => first,
                // No books yet: the new rule from the first document.
                None => continue,
            },
        };
        record(ctx, &org, rule.code, start, fixed)?;
    }
    Ok(())
}

/// Writes the record of `org` and `rule`, valid from `start`.
pub(crate) fn record(
    ctx: &mut WriteCtx<'_>,
    org: &Id,
    rule: &str,
    start: NaiveDate,
    fixed_through: Option<NaiveDate>,
) -> Result<()> {
    let value = RuleStartRecord {
        rule: rule.to_string(),
        fixed_through,
    }
    .value();
    ctx.set_core_info(RULE_START, Some(org), start, &[rule], value)
}
