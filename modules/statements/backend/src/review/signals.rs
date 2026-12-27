//! The signal «Фінансова звітність не затверджена» of «Звітність»: the financial statements of a
//! legal entity for a period whose deadline is within the horizon of the panel or has passed, while
//! the set is not approved (there is no `APPROVED` / `FILED` snapshot, or the approved one is
//! `STALE` because the ledger of the period changed or a month was reopened after the approval),
//! according to the status of `statements.approval.list`.
//!
//! The periods checked are the annual statements of the year before today and the interim ones (I
//! квартал, півріччя, 9 місяців) of the last quarter of this year that has ended: a newer quarter
//! replaces the older one, and the annual statements stay until approved. A period before the start
//! of accounting is not ours.
//!
//! The deadline is that of the form the organization files the statements in (by its set — micro,
//! small, full — and its tax system: the forms of Держстат «S…» of a single tax payer), taken from
//! the package of the form ([`regforms::FormPackage::deadline_for`]), the same date that the screen
//! of the forms and the journal of submissions show. Filed on their own, the interim statements go
//! to the body of statistics by the day of the month after the quarter (Порядок № 419 п. 5 абз. 5),
//! and the annual ones by the day of п. 5 абз. 1, moved off a day off (п. 10); a micro enterprise
//! files no interim statements (п. 2 абз. 16: no deadline, no signal). With a quarterly or annual
//! profit tax return the statements follow the deadline of the return (п. 46.2 ПКУ), which is not
//! earlier, so the tone stays a warning even after the date.

use chrono::Datelike;
use engine::Severity;
use engine::access::{Perm, ProcAction};
use engine::platform::api::target::Target;
use engine::prelude::*;
use engine::review::{ReviewCtx, SignalMeta, SignalScope, SignalSource, SignalValue};
use engine::sections::Section;
use kernel::TaxPeriod;
use regforms::ReportPeriod;

use crate::model::edition::Framework;
use crate::queries::package::{RunState, effective_status};
use crate::queries::run::{framework_of, tax_period_of};
use crate::queries::store;
use crate::sections::PACKAGE_SCREEN;

/// The code of the signal.
pub const NOT_APPROVED: &str = "statements.not_approved";

/// Who sees it: the screen «Фінансова звітність: комплект і затвердження».
const SUBJECTS: &[Perm] = &[Perm::processor(PACKAGE_SCREEN, ProcAction::View)];

/// The state of the statements of a period.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    /// No approved set.
    NotApproved,
    /// The approved set no longer matches the ledger.
    Stale,
}

/// A statement period waiting for approval.
struct Waiting {
    period: TaxPeriod,
    state: State,
    deadline: Date,
}

impl Waiting {
    /// «9 місяців 2026: не затверджено, строк подання — 30.10.2026».
    fn text(&self, today: Date) -> String {
        let state = match self.state {
            State::NotApproved => "не затверджено",
            State::Stale => "змінено після затвердження",
        };
        let date = self.deadline.format("%d.%m.%Y");
        let term = if self.deadline < today {
            format!("строк подання минув {date}")
        } else {
            format!("строк подання — {date}")
        };
        format!("{}: {state}, {term}", self.period.label_ua())
    }
}

/// The form in which a legal entity files its statements for a period ending `to` (by its set; for
/// a single tax payer, the form of Держстат).
fn form_of(ctx: &ReadCtx<'_>, org: &Id, to: Date) -> Result<&'static str> {
    let j = match framework_of(ctx, org, to.year())? {
        Framework::Micro => "J0901205",
        Framework::Small => "J0901107",
        Framework::Full => "J0900108",
    };
    let general = ctx.tax_profile(org, to)?.tax_system.is_general();
    Ok(match crate::regforms::s01::s_form_of(j) {
        Some(s) if !general => s,
        _ => j,
    })
}

/// The ends of the periods looked at on `today`: the annual statements of the year before, and the
/// interim ones of the last ended quarter of this year.
fn period_ends(today: Date) -> Vec<Date> {
    let this = Period::of(today);
    let mut out = vec![this.year_start().prev().last_day()];
    let quarter_end = this.prev_quarter().quarter_end();
    if quarter_end.year() == today.year() {
        out.push(quarter_end.last_day());
    }
    out
}

/// The state of the statements of `period`; `None` if they are approved (or filed) and current.
fn state_of(ctx: &ReadCtx<'_>, org: &Id, period: TaxPeriod) -> Result<Option<State>> {
    let kind = period.kind().code();
    let (month, year) = (period.end().month(), period.end().year());
    // The newest snapshot of the period that was not replaced by another (newest first).
    let run = store::runs(ctx, org, Some(year))?.into_iter().find(|r| {
        r.period_type == kind
            && r.period_month == month
            && r.period_year == year
            && r.status != store::RunStatus::Superseded
    });
    let Some(run) = run else {
        return Ok(Some(State::NotApproved));
    };
    Ok(match effective_status(ctx, org, &run)? {
        RunState::Approved | RunState::Filed => None,
        RunState::Stale => Some(State::Stale),
        RunState::Superseded => Some(State::NotApproved),
    })
}

/// «Фінансова звітність не затверджена» (Зв-3).
struct NotApproved;

impl SignalSource for NotApproved {
    fn meta(&self) -> SignalMeta {
        SignalMeta::new(
            NOT_APPROVED,
            "Фінансова звітність не затверджена",
            "Річна фінансова звітність за минулий рік і проміжна — за останній завершений \
             квартал цього року, які не затверджено або змінено після затвердження, коли строк \
             подання настане в горизонті панелі чи вже минув. Строк — подання окремо від \
             декларації з податку на прибуток (органу статистики, Порядок № 419 п. 5); разом із \
             декларацією звітність подають у строк декларації. Мікропідприємство проміжної \
             звітності не подає",
            SUBJECTS,
        )
        .task("Затвердити фінансову звітність")
        .place(Section::Reporting, 50)
        .visible(Visibility::legal_entity())
        .today()
        .heavy()
    }

    fn count(&self, ctx: &ReviewCtx<'_>, scope: &SignalScope) -> Result<SignalValue> {
        let read = ctx.read();
        let start = engine::closing::accounting_start(&read, &scope.org)?;
        let cal = engine::calendar::NormCalendar::load(&read)?;
        let horizon = scope.today + chrono::Duration::days(scope.horizon_days);
        let mut waiting: Vec<Waiting> = Vec::new();
        for to in period_ends(scope.today) {
            if start.is_some_and(|s| to < s) {
                continue;
            }
            let period = tax_period_of(to);
            let Some(report) = ReportPeriod::from_codes(
                period.kind().code(),
                period.end().month(),
                period.end().year(),
            ) else {
                continue;
            };
            let form = regforms::registry::require(&read, form_of(&read, &scope.org, to)?)?;
            let Some(deadline) = form.package.deadline_for(&read, &cal, &report)? else {
                continue;
            };
            if deadline > horizon {
                continue;
            }
            if let Some(state) = state_of(&read, &scope.org, period)? {
                waiting.push(Waiting {
                    period,
                    state,
                    deadline,
                });
            }
        }
        waiting.sort_by_key(|w| w.deadline);
        let count = u32::try_from(waiting.len()).map_err(Error::internal)?;
        let text = waiting
            .iter()
            .map(|w| w.text(scope.today))
            .collect::<Vec<_>>()
            .join("; ");
        let text = upper_first(&text);
        let target = Target::Processor {
            code: PACKAGE_SCREEN.to_string(),
            period: None,
        };
        let mut v = SignalValue::new(count, text, Severity::Warning, target);
        if let Some(w) = waiting.first() {
            v = v.date(w.deadline);
        }
        Ok(v)
    }
}

/// `text` with its first letter capital («Півріччя 2026: …»).
fn upper_first(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.signals(NotApproved);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, day: u32) -> Date {
        Date::from_ymd_opt(y, m, day).unwrap()
    }

    /// Always the annual statements of the year before, and the interim ones of the last ended
    /// quarter of this year; there are none in the first quarter (the last ended quarter belongs to
    /// the year before).
    #[test]
    fn the_periods_looked_at() {
        assert_eq!(period_ends(d(2027, 2, 15)), vec![d(2026, 12, 31)]);
        assert_eq!(
            period_ends(d(2026, 4, 1)),
            vec![d(2025, 12, 31), d(2026, 3, 31)]
        );
        assert_eq!(
            period_ends(d(2026, 10, 20)),
            vec![d(2025, 12, 31), d(2026, 9, 30)]
        );
        assert_eq!(
            period_ends(d(2026, 12, 31)),
            vec![d(2025, 12, 31), d(2026, 9, 30)]
        );
    }
}
