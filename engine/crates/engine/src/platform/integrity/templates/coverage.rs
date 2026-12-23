//! Т6 `CoverageByDeadline`: every event is covered by its deadline: the first event of a supply by
//! a registered tax invoice, a Z-report by its daily invoice, an advance to an accountable person
//! by the report, the values accepted for safekeeping by their return at the end of the term.
//! Declared as data: the events of an organization in the area of a check (the owner's function:
//! what happened, when, how much), what covers an event (the owner's function: how much of it is
//! covered by its deadline), the deadline ([`Deadline`]: days after the event, a day of the next
//! month, a parameter of a regime, the deadline the event carries, the owner's function), the shift
//! of a deadline that falls on a day off (**only where a norm says so**: ПКУ п. 201.10 does not
//! move the deadline of the registration) and when an uncovered event is reported ([`ReportFrom`]).
//!
//! A finding of an event reported before its deadline carries the deadline (`Finding::until`): the
//! closing shows it as a warning until the deadline and as an error after it (`Diagnostic::until`).
//! The key of the finding is the key of the event; its figures are the amount, the covered part and
//! the deadline.
//!
//! The declaration: `template.custody_returned_by_term` of the module template (`mod-template`: the
//! values accepted for safekeeping for a term are given back by its end).

use chrono::{Datelike, Duration, NaiveDate};
use kernel::{Decimal, Exact, Id};
use serde_json::{Value, json};

use super::super::meta::RuleMeta;
use super::super::{Area, CheckCtx, Finding, Invariant, InvariantKind};
use crate::ctx::ReadCtx;
use crate::error::Result;
use crate::platform::closing::Link;

/// An event to cover.
#[derive(Debug, Clone, PartialEq)]
pub struct Event {
    /// The key of the event, used by the differential check and the table of findings.
    pub key: Value,
    pub date: NaiveDate,
    pub document: Option<Id>,
    /// How much has to be covered (an amount or a quantity; 1 for the event as a whole).
    pub amount: Exact,
    /// Words of the texts («Прийняття на зберігання ВЗ-000001 від 05.03.2026: Пшениця»).
    pub label: String,
    /// The event's own deadline ([`Deadline::Own`]: a term of a contract).
    pub deadline: Option<NaiveDate>,
}

/// When an event has to be covered.
#[derive(Clone, Copy)]
pub enum Deadline {
    /// This many days after the event.
    Days(i64),
    /// This day of the month after the month of the event (the last day of a shorter month).
    NextMonthDay(u32),
    /// A norm of the legislation (days after the event) enacted on the date of the event.
    NormDays(&'static str),
    /// The deadline of the event ([`Event::deadline`]); an event without it has none.
    Own,
    /// The owner's deadline (`None` if there is none).
    Custom(fn(&ReadCtx<'_>, &Event) -> Result<Option<NaiveDate>>),
}

impl Deadline {
    /// The deadline of an event before any shift; `None` if the event has none (then it is not
    /// judged).
    pub fn of(&self, ctx: &ReadCtx<'_>, e: &Event) -> Result<Option<NaiveDate>> {
        Ok(match self {
            Deadline::Days(n) => Some(e.date + Duration::days(*n)),
            Deadline::NextMonthDay(day) => next_month_day(e.date, *day),
            Deadline::NormDays(code) => ctx
                .norm_version(code, e.date)?
                .map(|p| super::norm_number::<i64>(&p))
                .transpose()?
                .map(|n| e.date + Duration::days(n)),
            Deadline::Own => e.deadline,
            Deadline::Custom(f) => f(ctx, e)?,
        })
    }
}

/// The day `day` of the month after the month of `date` (its last day when the month is
/// shorter).
fn next_month_day(date: NaiveDate, day: u32) -> Option<NaiveDate> {
    let first = NaiveDate::from_ymd_opt(date.year(), date.month(), 1)?
        .checked_add_months(chrono::Months::new(1))?;
    let last = first
        .checked_add_months(chrono::Months::new(1))
        .and_then(|d| d.pred_opt())
        // saturate: the first day of a month always has a day before it; the default is never taken
        .unwrap_or(first);
    Some(
        NaiveDate::from_ymd_opt(first.year(), first.month(), day)
            // saturate: documented: a day the month has not is its last day
            .unwrap_or(last)
            .min(last),
    )
}

/// When an uncovered event is a finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReportFrom {
    /// From the event on: before the deadline the finding carries the deadline (a warning until
    /// then).
    Always,
    /// Only after the deadline has passed (on the end of the area or today).
    AfterDeadline,
}

/// What covers an event by its deadline: how much of [`Event::amount`] is covered.
pub type Covered = fn(&CheckCtx<'_>, &Id, &Event, NaiveDate) -> Result<Decimal>;

/// The events of an organization in the area of a check.
pub type Events = fn(&CheckCtx<'_>, &Id, &Area) -> Result<Vec<Event>>;

/// What the finding's message is about.
#[derive(Debug, Clone)]
pub struct Uncovered<'a> {
    pub event: &'a Event,
    pub deadline: NaiveDate,
    pub covered: Exact,
    /// `amount − covered` (> 0).
    pub missing: Exact,
    /// Whether the deadline has passed on the day of the check.
    pub overdue: bool,
}

/// The declaration of a coverage rule (a constant). See the module documentation.
#[derive(Clone, Copy)]
pub struct CoverageByDeadline {
    pub code: &'static str,
    pub label: &'static str,
    pub norm: &'static str,
    pub events: Events,
    pub covered: Covered,
    pub deadline: Deadline,
    /// Moves a deadline that falls on a day off to the next working day, by the calendar of the
    /// owner (`engine::calendar::NormCalendar::is_working_day`). Only where the norm says so.
    pub working_day: Option<fn(NaiveDate) -> bool>,
    pub report: ReportFrom,
    pub message: fn(&Uncovered<'_>) -> String,
    pub cause: &'static str,
    pub fix: &'static str,
    pub link: Option<fn(&Id, &Uncovered<'_>) -> Link>,
    pub finish: Option<fn(Finding, &Uncovered<'_>) -> Finding>,
    pub meta: fn(RuleMeta) -> RuleMeta,
}

fn no_meta(m: RuleMeta) -> RuleMeta {
    m
}

fn default_message(u: &Uncovered<'_>) -> String {
    format!(
        "{}: не покрито {} до {}",
        u.event.label,
        u.missing.decimal().normalize(),
        kernel::format_date_ua(u.deadline)
    )
}

impl CoverageByDeadline {
    pub const fn new(
        code: &'static str,
        label: &'static str,
        norm: &'static str,
        events: Events,
        covered: Covered,
        deadline: Deadline,
    ) -> Self {
        CoverageByDeadline {
            code,
            label,
            norm,
            events,
            covered,
            deadline,
            working_day: None,
            report: ReportFrom::Always,
            message: default_message,
            cause: "",
            fix: "",
            link: None,
            finish: None,
            meta: no_meta,
        }
    }

    /// See [`CoverageByDeadline::working_day`].
    pub const fn shift_to_working_day(self, working_day: fn(NaiveDate) -> bool) -> Self {
        CoverageByDeadline {
            working_day: Some(working_day),
            ..self
        }
    }

    pub const fn report(self, report: ReportFrom) -> Self {
        CoverageByDeadline { report, ..self }
    }

    pub const fn message(self, message: fn(&Uncovered<'_>) -> String) -> Self {
        CoverageByDeadline { message, ..self }
    }

    pub const fn cause(self, cause: &'static str) -> Self {
        CoverageByDeadline { cause, ..self }
    }

    pub const fn fix(self, fix: &'static str) -> Self {
        CoverageByDeadline { fix, ..self }
    }

    pub const fn link(self, link: fn(&Id, &Uncovered<'_>) -> Link) -> Self {
        CoverageByDeadline {
            link: Some(link),
            ..self
        }
    }

    pub const fn finish(self, finish: fn(Finding, &Uncovered<'_>) -> Finding) -> Self {
        CoverageByDeadline {
            finish: Some(finish),
            ..self
        }
    }

    pub const fn meta(self, meta: fn(RuleMeta) -> RuleMeta) -> Self {
        CoverageByDeadline { meta, ..self }
    }

    /// The deadline of an event after the shift (at most 31 days forward).
    pub fn deadline_of(&self, ctx: &ReadCtx<'_>, e: &Event) -> Result<Option<NaiveDate>> {
        let Some(mut d) = self.deadline.of(ctx, e)? else {
            return Ok(None);
        };
        if let Some(working) = self.working_day {
            for _ in 0..31 {
                if working(d) {
                    break;
                }
                d += Duration::days(1);
            }
        }
        Ok(Some(d))
    }
}

impl Invariant for CoverageByDeadline {
    fn code(&self) -> &str {
        self.code
    }

    fn label(&self) -> &str {
        self.label
    }

    fn norm(&self) -> &str {
        self.norm
    }

    fn declared_names(&self) -> super::super::DeclaredNames {
        let names = super::super::DeclaredNames::new();
        match self.deadline {
            Deadline::NormDays(code) => names.norms(&[code]),
            Deadline::Days(_) | Deadline::NextMonthDay(_) | Deadline::Own | Deadline::Custom(_) => {
                names
            }
        }
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    fn meta(&self) -> RuleMeta {
        (self.meta)(RuleMeta::of(self))
    }

    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        let today = area.to.unwrap_or_else(|| ctx.read.today());
        for e in (self.events)(ctx, org, area)? {
            let Some(deadline) = self.deadline_of(&ctx.read, &e)? else {
                continue;
            };
            let overdue = today > deadline;
            if self.report == ReportFrom::AfterDeadline && !overdue {
                continue;
            }
            let covered = (self.covered)(ctx, org, &e, deadline)?;
            let missing = e.amount.decimal() - covered;
            if missing <= Decimal::ZERO {
                continue;
            }
            let u = Uncovered {
                event: &e,
                deadline,
                covered: Exact::new(covered),
                missing: Exact::new(missing),
                overdue,
            };
            let mut f = Finding::new((self.message)(&u))
                .key(e.key.clone())
                .magnitude(missing)
                .at(e.date)
                .details(json!({
                    "key": e.key,
                    "date": e.date,
                    "amount": e.amount,
                    "covered": covered,
                    "missing": missing,
                    "deadline": deadline,
                }));
            if !overdue {
                f = f.until(deadline);
            }
            if let Some(d) = e.document {
                f = f.document(d).link(Link::Document { id: d });
            }
            if !self.cause.is_empty() {
                f = f.cause(self.cause);
            }
            if !self.fix.is_empty() {
                f = f.fix(self.fix);
            }
            if let Some(link) = self.link {
                f = f.link(link(org, &u));
            }
            out.push(match self.finish {
                Some(finish) => finish(f, &u),
                None => f,
            });
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    #[test]
    fn a_day_of_the_next_month_is_its_last_day_when_the_month_is_shorter() {
        assert_eq!(next_month_day(day(2026, 1, 31), 15), Some(day(2026, 2, 15)));
        assert_eq!(next_month_day(day(2026, 1, 31), 31), Some(day(2026, 2, 28)));
        assert_eq!(next_month_day(day(2026, 12, 5), 15), Some(day(2027, 1, 15)));
    }
}
