//! What the program knows about the months of a base period: accrued, without earnings, not accrued
//! yet, or unknown before the start of accounting. These are the months an average names as missing
//! ([`super::Missing`]) and those its document waits for.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

use chrono::NaiveDate;
use engine::prelude::*;
use engine::typed::{AnyDocRef, Ref};

use super::{AverageInputs, Base, BaseView};
use crate::payroll::model::catalogs::accrual_kind::BonusPeriod;
use crate::payroll::registers::payroll_accruals::AccrualFact;

/// What the program knows about the earnings of a month of a base period. A month in the program
/// whose payroll is posted with no accrual for the employee has no earnings (п. 28 Порядку № 1266:
/// the salary applies); one not accrued yet waits for its payroll; one before the start of
/// accounting without the initial data is unknown, never zero.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum MonthEarnings {
    /// The employee did not work in the part of the month the base takes.
    NotEmployed,
    /// Accruals of the month or the initial data.
    Accrued,
    /// The payroll of the month is posted and nothing was accrued to the employee.
    NoEarnings,
    /// On or after the start of accounting, the payroll of the month not posted yet.
    NotYetAccrued,
    /// Before the start of accounting, neither accruals nor initial data.
    Unknown,
}

impl AverageInputs<'_> {
    /// Months of the base period before the start of accounting in which the employee was employed
    /// and for which the program has no accrual of any kind (initial data included): their earnings
    /// are unknown, not zero.
    pub(super) fn missing_months(&self, base: &Base) -> Vec<Period> {
        base.months
            .iter()
            .copied()
            .filter(|m| {
                self.month_earnings(*m, m.first_day().max(base.from), m.last_day())
                    == MonthEarnings::Unknown
            })
            .collect()
    }

    /// What the program knows of the earnings of the month `m` of a base period
    /// ([`BaseView::month_earnings`]).
    pub fn month_earnings(&self, m: Period, from: NaiveDate, to: NaiveDate) -> MonthEarnings {
        self.view().month_earnings(m, from, to)
    }

    /// The fingerprint ([`BasePrint`]) of the base period of `avg` on the data of these inputs, as
    /// the stamp of a calculation keeps it: the base the average was computed from. `None` if the
    /// average was not computed here.
    pub fn base_print(&self, avg: &super::Average) -> Result<Option<serde_json::Value>> {
        let Some((from, last)) = avg.parts.base else {
            return Ok(None);
        };
        let print = BasePrint::of(&self.view(), from, last);
        Ok(Some(
            serde_json::to_value(print).map_err(|e| Error::internal(e.to_string()))?,
        ))
    }

    /// Whether the fingerprints `prints` ([`Self::base_print`], kept by the stamp of a calculation)
    /// still match the current data of `employee` of `org` visible at `bound`, without the document
    /// `exclude` ([`BaseData`]): the same earnings of the same months.
    pub fn stands(
        ctx: &dyn PostingReads,
        org: &Id,
        employee: Ref<engine::kinds::Employee>,
        bound: MomentBound,
        exclude: Option<AnyDocRef>,
        prints: &[serde_json::Value],
    ) -> Result<bool> {
        let Some(data) = super::BaseData::load(ctx, org, employee, bound, exclude)? else {
            return Ok(false);
        };
        let view = data.view();
        let stands = prints.iter().all(|p| {
            serde_json::from_value::<BasePrint>(p.clone()).is_ok_and(|p| {
                if p.version != super::print::PRINT_VERSION {
                    tracing::info!(
                        document = ?exclude.map(|d| d.id()),
                        version = p.version,
                        "the stamp of the average was made by an older version of the program \
                         (fingerprint version {} of {}): the document is computed in full; its \
                         next fill stamps it anew",
                        p.version,
                        super::print::PRINT_VERSION
                    );
                    return false;
                }
                BasePrint::of(&view, p.from, p.last) == p
            })
        });
        data.finish()?;
        Ok(stands)
    }

    /// What the program knows about the months of the employee's base periods ([`BaseView`]): the
    /// part of the inputs that the fingerprint of a base reads ([`BasePrint`]).
    pub(super) fn view(&self) -> BaseView<'_> {
        BaseView {
            employee: self.employee,
            timeline: self.timeline,
            absences: self.absences,
            facts: self.facts,
            history_from: self.history_from,
            payroll_months: self.payroll_months,
        }
    }

    /// Months of the Порядок № 1266 base period worked on or after the start of accounting and not
    /// accrued yet («не раніший за початок обліку»). Without a known start the program cannot tell
    /// its own months from those of the previous program; as with the unknown months
    /// ([`Self::missing_months`]), nothing is reported.
    pub(super) fn not_accrued_1266(&self, base: &Base) -> Vec<Period> {
        if self.history_from.is_none() {
            return Vec::new();
        }
        self.unaccrued_months(base.from, base.last)
    }

    /// The months of `first..=last` the employee worked in without any accrual yet: the document is
    /// issued before the payroll of that month (a business trip ordered on 30.01 for February; a
    /// vacation posted on 25.05 for June). A month before the start of accounting is not one of
    /// them: its earnings are missing ([`AverageParts::unknown`]), not «not accrued yet». Порядок
    /// № 100, п. 7 абз. 1 (12 months: the earnings over «відповідну кількість календарних днів»)
    /// and п. 8 абз. 1 (2 months: the earnings «за фактично відпрацьовані … робочі дні» over the
    /// number of those days) say the earnings and the days are of the same months. So such a month
    /// is left out of both (never counted in the days with zero earnings), and the average is
    /// preliminary until it is accrued (п. 3 абз. 2: what is accrued for the month later belongs to
    /// it). One rule for the business trip and Порядок № 100, 12 months.
    pub(super) fn unaccrued_months(&self, first: NaiveDate, last: NaiveDate) -> Vec<Period> {
        if first > last {
            return Vec::new();
        }
        Period::of(first)
            .through(Period::of(last))
            .filter(|m| {
                self.month_earnings(*m, m.first_day(), m.last_day()) == MonthEarnings::NotYetAccrued
            })
            .collect()
    }

    /// The months of `org` whose monthly payroll is posted within `bound`, read for the months the
    /// averages ask about ([`PayrollMonths`]).
    pub fn payroll_months<'r>(
        ctx: &'r dyn engine::BoundedReads,
        org: Id,
        bound: MomentBound,
    ) -> PayrollMonths<'r> {
        PayrollMonths::new(ctx, org, bound)
    }

    /// Порядок № 1266 п. 27: the employee had been employed less than a calendar month before the
    /// insured event on `at` (hired after the same day of the month before, like 01.12 or 20.11 for
    /// the 14.12, but not on the day of the event), so the base period is the calendar days worked
    /// before it (not the salary of п. 28, which is for no earnings or the first day of work).
    /// Returns the day of the hire, or `None` if this is not such a case. The program does not
    /// compute that base yet, so the benefit is not assigned: the sick leave posts with zero sums
    /// and keeps the days, and the maternity leave is rejected.
    pub fn under_a_month(&self, at: NaiveDate) -> Option<NaiveDate> {
        let hired = self.timeline.employment_start(at)?;
        let month_before = at.checked_sub_months(chrono::Months::new(1))?;
        (hired > month_before && hired < at).then_some(hired)
    }
}

impl BaseView<'_> {
    /// What the program knows about the earnings of the month `m` of a base period, for the part
    /// `from..=to` that the base takes: unknown is not zero (Порядок № 1266 п. 27, 28; Порядок
    /// № 100 п. 2).
    pub fn month_earnings(&self, m: Period, from: NaiveDate, to: NaiveDate) -> MonthEarnings {
        if from > to || self.timeline.clip(from, to).is_empty() {
            return MonthEarnings::NotEmployed;
        }
        let own = |f: &&AccrualFact| f.employee == self.employee.id && f.action == m;
        let before_start = self.history_from.is_some_and(|s| m < Period::of(s));
        if before_start {
            return if self.facts.iter().any(|f| own(&f)) {
                MonthEarnings::Accrued
            } else {
                MonthEarnings::Unknown
            };
        }
        if !self.accrued(m) {
            return MonthEarnings::NotYetAccrued;
        }
        if self.facts.iter().any(|f| own(&f)) {
            MonthEarnings::Accrued
        } else {
            MonthEarnings::NoEarnings
        }
    }

    /// Whether the earnings of the month `m` are complete: its monthly payroll is posted
    /// ([`AverageInputs::payroll_months`]) or its earnings are the initial data. Without the
    /// payroll months, any accrual of the month counts.
    fn accrued(&self, m: Period) -> bool {
        let own = |f: &&AccrualFact| f.employee == self.employee.id && f.action == m;
        if self.facts.iter().filter(own).any(|f| f.initial) {
            return true;
        }
        match self.payroll_months {
            Some(posted) => posted.posted(m),
            None => self.facts.iter().any(|f| own(&f)),
        }
    }
}

/// A month of the window of a base period in its fingerprint ([`BasePrint`]): what the program
/// knows about its earnings (months of the base only), and the sum, the number and the days of the
/// employee's accruals for it (initial data included).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MonthPrint {
    pub month: Period,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub earnings: Option<MonthEarnings>,
    pub sum: Amount,
    pub count: usize,
    pub days: i64,
}

/// The fingerprint of the base period of an average: what the average read of the months it was
/// computed from. It holds the base `from..=last`; every month with accruals of the employee and
/// every month of the base ([`MonthPrint`]), over the window of the facts the average takes (period
/// bonuses reach up to a year before the base, as [`AverageInputs::counted`] takes them); and a
/// digest ([`crate::domain::digest::Digest`]) of the employment terms and the absences of the
/// employee in the window. The average builds it on its base ([`AverageInputs::average`]), and the
/// document that paid by it builds it again on the current data. Equal fingerprints mean the same
/// earnings of the same months, so the calculation the document stored still stands; different ones
/// mean the document is computed again. What it leaves out (the norms such as the minimum wage and
/// the caps, the production calendar, the settings of the accrual kinds and the accounting policy)
/// is reference data that the closing check `payroll.average_up_to_date` reads in full.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BasePrint {
    /// The version of the fingerprint ([`super::print::PRINT_VERSION`]); `0` is a stamp stored
    /// without a version (the `Debug` of the terms), which never matches.
    #[serde(default)]
    pub version: u32,
    pub from: NaiveDate,
    pub last: NaiveDate,
    pub months: Vec<MonthPrint>,
    pub context: crate::domain::digest::Digest,
}

impl BasePrint {
    /// The fingerprint of the base `from..=last` on the data of `view`.
    pub fn of(view: &BaseView<'_>, from: NaiveDate, last: NaiveDate) -> BasePrint {
        let first = Period::of(from).add_months(1 - BonusPeriod::Year.months());
        let end = Period::of(last);
        let window_from = first.first_day();
        let in_base = |m: Period| from <= last && m >= Period::of(from) && m <= end;
        let mut months = Vec::new();
        if first <= end {
            for m in first.through(end) {
                let own: Vec<&AccrualFact> = view
                    .facts
                    .iter()
                    .filter(|f| f.employee == view.employee.id && f.action == m)
                    .collect();
                let earnings = in_base(m)
                    .then(|| view.month_earnings(m, m.first_day().max(from), m.last_day()));
                if own.is_empty() && earnings.is_none() {
                    continue;
                }
                months.push(MonthPrint {
                    month: m,
                    earnings,
                    sum: own.iter().map(|f| f.amount).sum(),
                    count: own.len(),
                    days: own
                        .iter()
                        .map(|f| f.days + f.excluded_days.get() + f.unpaid_days.get())
                        .sum(),
                });
            }
        }
        // Takes the employment and its terms through the month of the event (for a hire less than a
        // month before it), and the employee's absences in the window (the document's own absence
        // starts on its event, after the base).
        let event_end = end.next().last_day();
        let context = super::print::context_text(
            &view.timeline.clip(window_from, event_end),
            view.absences
                .of(&view.employee.id)
                .filter(|a| a.from <= last && a.to >= window_from),
        );
        BasePrint {
            version: super::print::PRINT_VERSION,
            from,
            last,
            months,
            context: crate::domain::digest::Digest::of(&context),
        }
    }
}

/// The months whose monthly payroll («Нарахування зарплати») of `org` is posted within `bound`,
/// read for the months an average asks about. The first question about a month not known yet reads
/// the payrolls of the window of months that a base period and its bonuses can take around it
/// ([`Self::WINDOW`]): one read of the headers whose month is one of them, not the payrolls of
/// every month. A failed read is kept and returned by [`Self::finish`] at the end of the
/// calculation, never taken as «not accrued».
pub struct PayrollMonths<'r> {
    ctx: &'r dyn engine::BoundedReads,
    org: Id,
    bound: MomentBound,
    known: RefCell<BTreeMap<Period, bool>>,
    failed: RefCell<Option<Error>>,
}

impl<'r> PayrollMonths<'r> {
    /// How many months before the one asked about a read takes with it: a base period of 12 months
    /// and the year of its bonuses (Порядок № 100, п. 3 абз. 3).
    const WINDOW: i32 = 23;

    pub fn new(ctx: &'r dyn engine::BoundedReads, org: Id, bound: MomentBound) -> Self {
        PayrollMonths {
            ctx,
            org,
            bound,
            known: RefCell::new(BTreeMap::new()),
            failed: RefCell::new(None),
        }
    }

    /// Whether the monthly payroll of `m` is posted within the bound.
    pub fn posted(&self, m: Period) -> bool {
        if let Some(p) = self.known.borrow().get(&m) {
            return *p;
        }
        if let Err(e) = self.read(m.add_months(-Self::WINDOW), m.next()) {
            self.failed.borrow_mut().get_or_insert(e);
        }
        self.known.borrow().get(&m) == Some(&true)
    }

    /// The months `first..=last` not known yet, in one read.
    fn read(&self, first: Period, last: Period) -> Result<()> {
        let months: Vec<Period> = first
            .through(last)
            .filter(|m| !self.known.borrow().contains_key(m))
            .collect();
        if months.is_empty() {
            return Ok(());
        }
        // The posted payrolls of the months, by the index of the accounting months of the core (a
        // bounded read: the organization × the window).
        let docs = self.ctx.posted_document_heads_of_period(
            &self.org,
            &[crate::payroll::calc::ACCRUAL_DOC],
            first,
            last,
        )?;
        let mut posted: BTreeSet<Period> = BTreeSet::new();
        for d in docs.iter().filter(|d| self.bound.includes(d.moment())) {
            if let Some(p) = crate::payroll::calc::doc_period(d)? {
                posted.insert(p);
            }
        }
        let mut known = self.known.borrow_mut();
        for m in months {
            known.insert(m, posted.contains(&m));
        }
        Ok(())
    }

    /// The failure of a read during the calculation, if any.
    pub fn finish(&self) -> Result<()> {
        match self.failed.borrow_mut().take() {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }
}
