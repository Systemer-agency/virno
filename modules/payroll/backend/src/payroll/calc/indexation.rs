//! Automatic wage indexation: Закон «Про індексацію грошових доходів населення» № 1282-XII, Порядок
//! проведення індексації (постанова КМУ від 17.07.2003 № 1078), ст. 33 Закону «Про оплату праці».
//!
//! * An employee's base month comes from the card field `indexationBaseMonth`, the document
//!   `payroll.indexation_base` («Встановлення базового місяця індексації») or a salary raise by a
//!   transfer order (п. 5). The base month set by the budget law (`payroll.indexation_reset_month`)
//!   is the earliest one allowed from its date. An employee without an own base month gets the
//!   month of the budget law in force or, if newly hired, the later month of the position's last
//!   new salary according to the staffing tables (п. 10-2). Indexation is not accrued only when no
//!   such law month is in force (a `payroll.check` warning).
//! * Coefficient: the CPI (`payroll.cpi_monthly`) is multiplied from the month after the base
//!   month. When the rounded product exceeds the threshold (`payroll.indexation_threshold`, 103 %),
//!   the increment applies from the month after the publication and the count restarts
//!   ([`crate::payroll::domain::rules::cpi_count`]). The increments in force are combined by
//!   multiplying the indices (Порядок № 1078, додаток 1: «3,6 відсотка = 1,021 х 1,015 х 100 -
//!   100»; [`crate::payroll::domain::rules::indexation_growth`]): 4.2 % and 3.3 % give 7.6 %.
//! * Indexed income: the month's accruals of the kinds «входить у дохід, що індексується», not more
//!   than the subsistence minimum for able-bodied persons (`subsistence_min_able`). For an
//!   incomplete month it is either the minimum in proportion to the worked time (policy
//!   `indexationPartialMonth = PROPORTIONAL`, the default) or the actual income (`ACTUAL`).
//! * A salary raise within the month (п. 5): if the raise is not less than that month's indexation,
//!   no indexation is accrued and the month becomes the base month; otherwise the difference is a
//!   fixed amount accrued every month until the next increment. By law, a salary raise on the same
//!   position is such a raise; a transfer to another position is one only when the order is marked
//!   `indexationRaise`.
//! * A back-dated order (a raise from a month already paid) recalculates the indexation of past
//!   months: the difference is accrued with the period of action in the past
//!   ([`retro_indexation_rows_t`]).
//!
//! The calculation builder computes the amount ([`kernel::trace::Calc`], rule `payroll.indexation`,
//! [`crate::payroll::explain::indexation`]). The same arithmetic gives the row's number and, while
//! a save records, its trace: the base month and why it is that one, the CPI of the months with the
//! thresholds exceeded (table `cpi`), the subsistence minimum, the fixed amount and the proportion
//! of a part-time job.

use crate::hr::WorkRate;
use kernel::Exact;
use kernel::Percent;
use std::collections::BTreeMap;

use chrono::NaiveDate;
use engine::explain::{Explain, Subject};
use engine::prelude::*;
use engine::typed::{Ref, TypedRow};
use kernel::OnDate;
use kernel::trace::{Calc, DocRef, Reason, Source, Trace, Val, Value};
use rust_decimal_macros::dec;

use crate::hr::HrTermsRecord;
use crate::hr::Timeline;
use crate::hr::{Employee, EmploymentType};
use crate::hr::{HR_REGISTER, TermsEvent};
use crate::model::policy::IndexationPartialMonth;
use crate::payroll::calc::salary::salary_calc;
use crate::payroll::calc::{AccrualRow, Env, PayrollDocs, T_ACCRUALS, fill};
use crate::payroll::documents::indexation_base::{self as base_doc, INDEXATION_DOC};
use crate::payroll::documents::payroll_accrual::model::AccrualLine;
use crate::payroll::domain::rules;
use crate::payroll::domain::rules::indexation::index_reasons as r;
use crate::payroll::domain::rules::taxes::non_negative_t;
use crate::payroll::explain::indexation as rule;
use crate::payroll::model::catalogs::accrual_kind::{Method, kind_codes};
use crate::payroll::model::norms as payroll_norms;
use crate::payroll::registers::payroll_accruals::{ACCRUALS, AccrualFact};
use engine::norms::keys as norms;

mod diia;
mod law;
mod new_hire;
mod suspension;
use diia::indexation_status;
pub use diia::{DIIA_INDEXATION_NORM, diia_city_indexed};
use law::{lag_months, reset_month};
use suspension::carried_steps;
pub use suspension::suspended;

pub use new_hire::{
    POSITION_SALARY_MONTH, assumed_base, assumed_new_hire_base, assumed_new_position_base,
    external_without_certificate, new_position_month, position_on,
};
use new_hire::{hire_date, new_hire_base};

pub const CPI_NORM: &str = payroll_norms::CPI_MONTHLY.code();
/// The parameter for the cumulative CPI threshold (ч. 1 ст. 4 Закону № 1282-XII).
pub const THRESHOLD_NORM: &str = payroll_norms::INDEXATION_THRESHOLD.code();
/// The parameter for the base month set by the law on the State Budget.
pub const RESET_MONTH_NORM: &str = payroll_norms::INDEXATION_RESET_MONTH.code();
/// The parameter for the subsistence minimum for able-bodied persons.
pub const SUBSISTENCE_NORM: &str = norms::SUBSISTENCE_MIN_ABLE.code();

/// Where a base month set for an employee came from.
#[derive(Debug, Clone, PartialEq)]
enum SetBy {
    /// The employee's card (`indexationBaseMonth`).
    Card,
    /// A row of a posted document `payroll.indexation_base`.
    Document { doc: DocRef, row: usize },
}

/// A change of an employee's base month.
#[derive(Debug, Clone, PartialEq)]
enum Reset {
    /// Set by the card or a document, with an optional fixed amount.
    Set {
        month: Period,
        fixed: Amount,
        by: SetBy,
    },
    /// A salary raise: the monthly income increased by `raise` (п. 5 Порядку № 1078).
    Raise {
        month: Period,
        raise: Amount,
        new_income: Amount,
    },
}

impl Reset {
    fn month(&self) -> Period {
        match self {
            Reset::Set { month, .. } | Reset::Raise { month, .. } => *month,
        }
    }
}

fn resets(ctx: &dyn engine::BoundedReads, org: &Id, emp: &Employee) -> Result<Vec<Reset>> {
    let mut out = Vec::new();
    if let Some(m) = emp.indexation_base_month {
        out.push(Reset::Set {
            month: m,
            fixed: Amount::ZERO,
            by: SetBy::Card,
        });
    }
    if ctx.app().document_meta(INDEXATION_DOC).is_some() {
        // Reads the employee's documents through the index of parties.
        let docs = crate::queries::page::posted_of_parties(
            ctx,
            org,
            &[INDEXATION_DOC],
            &[emp.id],
            None,
            None,
        )?;
        for d in docs {
            for (i, r) in d.table(base_doc::ROWS)?.into_iter().enumerate() {
                if r.employee.id() == emp.id {
                    out.push(Reset::Set {
                        month: r.base_month,
                        fixed: r.fixed_amount,
                        by: SetBy::Document {
                            doc: DocRef::new(d.id, INDEXATION_DOC, d.number.clone(), d.date)
                                .version(d.version),
                            row: i,
                        },
                    });
                }
            }
        }
    }
    // Salary raises by transfer orders marked as a raise of the salary.
    let records = ctx.info_history(HR_REGISTER, Some(org), &[&emp.id.to_string()])?;
    // The terms before a raise also come from the card of an employee taken over without a hire
    // order (the card hire is not a record of the register).
    let timeline = Timeline::load(ctx, org, emp)?;
    let mut prev: Option<Amount> = None;
    let mut sorted: Vec<_> = records.iter().collect();
    sorted.sort_by_key(|r| r.period);
    for r in sorted {
        // saturate: a record of the terms register is an object the program wrote; a value that is not one reads as a record without fields (no event)
        let v = r.value.as_object().cloned().unwrap_or_default();
        let event = TermsEvent::parse(&v.text_at(HrTermsRecord::F.event)?);
        if !matches!(event, Some(TermsEvent::Hire | TermsEvent::Transfer)) {
            continue;
        }
        let salary = v.get_amount("salary")?;
        let income = Amount::new(
            // saturate: a row or a record without its own work rate is at the full rate (1)
            salary.decimal() * v.opt_decimal("workRate")?.unwrap_or(dec!(1)),
        );
        let before_terms = r
            .period
            .pred_opt()
            .and_then(|d| timeline.terms_on(d).map(OnDate::into_value));
        let before = before_terms
            .map(|t| Amount::new(t.salary.decimal() * t.rate.value()))
            .or(prev);
        // п. 5 Порядку № 1078: by law, a raise of the salary (оклад) on the same position makes the
        // month of the raise the base month, whether or not the order is marked. A transfer to
        // another position counts only when marked (`indexationRaise`): the employer decides the
        // base month of the new position (unverified: the position of Мінсоцполітики on a transfer
        // to a position with a higher salary).
        let new_position = v.get_id("position")?;
        let same_position_raise = before_terms.is_some_and(|t| {
            (new_position.is_none() || new_position == t.position) && salary > t.salary
        });
        if event == Some(TermsEvent::Transfer)
            && (v.flag_at(HrTermsRecord::F.indexation_raise)? || same_position_raise)
            && let Some(old) = before
            && income > old
        {
            out.push(Reset::Raise {
                month: Period::of(r.period),
                raise: income - old,
                new_income: income,
            });
        }
        prev = Some(income);
    }
    out.sort_by_key(|r| r.month());
    Ok(out)
}

/// Indexation of month `m` for an employee: the amount and an explanation. `None` if nothing is due
/// (no base month, no increment).
pub struct Due {
    pub amount: Amount,
    pub base_month: Period,
    /// CPI growth for the indexation, per cent ([`rules::indexation_growth`]).
    pub increments: Percent,
    pub indexed_income: Amount,
    pub fixed: Amount,
    pub missing_cpi: Option<Period>,
}

/// [`Due`] with calculation builder values: the amount, the part of it that comes from the month's
/// CPI (without the fixed amount) and the indexed income. They are trace nodes while the builder
/// records.
pub(crate) struct DueT {
    pub amount: Val,
    /// `round2(indexed × growth / 100)`, without the fixed amount.
    pub variable: Val,
    /// `indexed × growth / 100`, not rounded: the amount for full working time, of which a
    /// part-time employee is paid a proportion (п. 4 абз. 6 Порядку № 1078). It is rounded once,
    /// after the proportion (a provisional decision: the final money amount is rounded).
    pub variable_exact: Val,
    /// The indexed income, not rounded when it is a part of the minimum or the income brought
    /// to the full time.
    pub indexed: Val,
    pub fixed: Fixed,
    pub base_month: Period,
    pub increments: Percent,
    pub missing_cpi: Option<Period>,
}

impl DueT {
    fn plain(&self) -> Due {
        Due {
            amount: self.amount.amount(),
            base_month: self.base_month,
            increments: self.increments,
            indexed_income: Amount::new(self.indexed.decimal()),
            fixed: self.fixed.amount,
            missing_cpi: self.missing_cpi,
        }
    }
}

/// The fixed amount of the indexation (п. 5 Порядку № 1078) and where it came from.
#[derive(Debug, Clone)]
pub(crate) struct Fixed {
    pub amount: Amount,
    from: FixedFrom,
}

#[derive(Debug, Clone)]
enum FixedFrom {
    None,
    /// The field `fixedAmount` of a row of a document `payroll.indexation_base`.
    Document {
        doc: DocRef,
        row: usize,
    },
    /// A salary raise smaller than the indexation: a separate calculation.
    Raise(Option<Trace>),
}

impl Fixed {
    fn zero() -> Self {
        Fixed {
            amount: Amount::ZERO,
            from: FixedFrom::None,
        }
    }

    /// The fixed amount as a value of `c`: an operand read from the document or the nested
    /// trace of the raise.
    fn val(&self, c: &mut Calc) -> Val {
        match &self.from {
            FixedFrom::None => c.amount("fixed", self.amount, Source::Input),
            FixedFrom::Document { doc, row } => c.amount("fixed", self.amount, || {
                Source::document_field(doc.clone(), format!("rows/{row}/fixedAmount"))
            }),
            FixedFrom::Raise(trace) => c.child("fixed", trace.clone(), self.amount),
        }
    }

    /// `fixed + v`; `v` itself when there is no fixed amount.
    fn plus(&self, c: &mut Calc, v: &Val) -> Val {
        if self.amount.is_zero() {
            v.clone()
        } else {
            let f = self.val(c);
            c.add(&f, v)
        }
    }
}

/// Where the base month of a calculation came from; it is the reason in the trace.
#[derive(Debug, Clone, PartialEq)]
enum BaseFrom {
    Law,
    Position,
    /// The salary month from the position card (`salaryMonth`).
    PositionCard,
    /// A position that nobody has held in this database, with no staffing table: the month of the
    /// hire (the rule for recognizing a new position is a provisional decision).
    NewPosition,
    Card,
    Document(DocRef),
    Raise(Amount),
    LawSupersedes,
}

impl BaseFrom {
    fn of_set(by: &SetBy) -> Self {
        match by {
            SetBy::Card => BaseFrom::Card,
            SetBy::Document { doc, .. } => BaseFrom::Document(doc.clone()),
        }
    }

    fn reason(&self, month: Period) -> Reason {
        let code = match self {
            BaseFrom::Law => r::INDEX_BASE_BUDGET_LAW,
            BaseFrom::Position => r::INDEX_BASE_POSITION,
            BaseFrom::PositionCard => r::INDEX_BASE_POSITION_CARD,
            BaseFrom::NewPosition => r::INDEX_BASE_NEW_POSITION,
            BaseFrom::Card => r::INDEX_BASE_CARD,
            BaseFrom::Document(_) => r::INDEX_BASE_DOCUMENT,
            BaseFrom::Raise(_) => r::INDEX_BASE_RAISE,
            BaseFrom::LawSupersedes => r::INDEX_BASE_LAW_SUPERSEDES,
        };
        let reason = Reason::new(code).param("baseMonth", month);
        match self {
            BaseFrom::Document(d) => reason
                .param("document", Value::text(d.number.clone()))
                .param("documentDate", d.date),
            BaseFrom::Raise(raise) => reason.param("raise", *raise),
            BaseFrom::Law
            | BaseFrom::Position
            | BaseFrom::PositionCard
            | BaseFrom::NewPosition
            | BaseFrom::Card
            | BaseFrom::LawSupersedes => reason,
        }
    }
}

/// The source of a parameter on a date, for a trace; [`Source::Input`] if it cannot be read (the
/// number itself comes from the same reading of the calculation).
fn norm_source<T>(
    ctx: &dyn engine::BoundedReads,
    key: engine::norms::Norm<T>,
    date: NaiveDate,
) -> Source {
    payroll_norms::source(ctx, key, date)
}

/// The CPI count from base month `base` for month `m`, and the threshold in force on that month.
fn cpi_count(
    ctx: &dyn engine::BoundedReads,
    base: Period,
    m: Period,
) -> Result<(rules::CpiCount, Decimal)> {
    // ч. 1 ст. 4 Закону № 1282-XII sets the threshold in force on the month (101 % before 2016, 103
    // % from 01.01.2016); ч. 4 ст. 4 sets the lag of the index publication.
    let threshold = payroll_norms::INDEXATION_THRESHOLD
        .on(ctx, m.first_day())?
        .value();
    let lag = lag_months(ctx, m.first_day())?;
    // Reads the CPI of the months that can matter before the pure calculation.
    let mut cpi: BTreeMap<Period, Decimal> = BTreeMap::new();
    let mut x = base.next();
    while x <= m.add_months(-lag) {
        if let Some(v) = payroll_norms::CPI_MONTHLY.month(ctx, x)? {
            cpi.insert(x, v.value());
        }
        x = x.next();
    }
    let rule = rules::indexation::CpiRule {
        threshold: Percent::new(threshold),
        lag,
    };
    Ok((
        rules::cpi_count(base, m, rule, |x| cpi.get(&x).copied()),
        threshold,
    ))
}

/// The CPI growth for the indexation of month `m` ([`rules::indexation_growth_t`]), with the
/// count's table `cpi` and a reason for each increment in force. `carried` holds the increments
/// formed before a suspension that the policy continues ([`carried_steps`]); they come first.
fn growth_t(
    c: &mut Calc,
    count: &rules::CpiCount,
    m: Period,
    threshold: Decimal,
    carried: &[rules::IndexationStep],
) -> Val {
    let steps: Vec<&rules::IndexationStep> = carried.iter().chain(count.in_force(m)).collect();
    if c.is_on() {
        if !count.months.is_empty() {
            c.table(|| count.table());
        }
        for s in &steps {
            c.note(rules::threshold_reason(s, threshold));
        }
    }
    let code = if steps.len() == 1 {
        "growth"
    } else {
        "increment"
    };
    let increments: Vec<Val> = steps
        .iter()
        .map(|s| c.percent(code, s.delta.value(), || Source::table("cpi", "increment")))
        .collect();
    rules::indexation_growth_t(c, &increments)
}

/// The subsistence minimum within which the income of month `m` is indexed (п. 4 Порядку № 1078).
/// For an internal combined job it is reduced by the wages of the main place, not below zero
/// (п. 7).
fn subsistence_t(
    c: &mut Calc,
    ctx: &dyn engine::BoundedReads,
    m: Period,
    main_income: &Val,
) -> Result<Val> {
    let pm = norms::SUBSISTENCE_MIN_ABLE.on(ctx, m.first_day())?;
    let pm = c.amount("subsistenceMin", pm, || {
        norm_source(ctx, norms::SUBSISTENCE_MIN_ABLE, m.first_day())
    });
    if main_income.is_zero() {
        return Ok(pm);
    }
    let left = c.sub(&pm, main_income);
    let left = c.because(left, || {
        Reason::new(r::INDEX_COMBO_MAIN_INCOME).param("mainIncome", main_income.amount())
    });
    Ok(non_negative_t(c, &left))
}

/// The indexed income (п. 4 Порядку № 1078): the actual income, not more than the subsistence
/// minimum or, under the policy `indexationPartialMonth = PROPORTIONAL` (the default), not more
/// than the minimum in proportion to the worked time.
fn indexed_t(
    c: &mut Calc,
    income: &Val,
    time_share: &Val,
    pm: &Val,
    partial: IndexationPartialMonth,
) -> Val {
    let limit = match partial {
        IndexationPartialMonth::Actual => pm.clone(),
        IndexationPartialMonth::Proportional => {
            if time_share.decimal() >= Decimal::ONE {
                pm.clone()
            } else {
                // An intermediate value: not rounded (the final amount is rounded).
                let part = c.mul(pm, time_share);
                c.because(part, || {
                    Reason::new(r::INDEX_PARTIAL_PROPORTIONAL)
                        .param("timeShare", Value::coef(time_share.decimal()))
                })
            }
        }
    };
    if limit.decimal() < income.decimal() {
        let v = c.min(income, &limit);
        c.because(v, || {
            Reason::new(r::INDEX_INCOME_CAPPED)
                .param("income", income.value())
                .param("limit", limit.value())
        })
    } else {
        income.clone()
    }
}

/// The base month for the indexation of month `m` for an employee. `None` if none is known (no own
/// base month and no month of the budget law in force).
pub fn base_month(
    ctx: &dyn PostingReads,
    org: &Id,
    emp: &Employee,
    m: Period,
) -> Result<Option<Period>> {
    Ok(due(
        ctx,
        org,
        emp,
        m,
        Amount::ZERO,
        Decimal::ONE,
        IndexationPartialMonth::Actual,
        Amount::ZERO,
    )?
    .map(|d| d.base_month))
}

/// Average work rate of the salary rows of a month (weighted by the share of the month each row
/// covers); `1` without salary rows.
pub fn work_rate_of<'a>(rows: impl IntoIterator<Item = &'a AccrualRow>) -> Decimal {
    let (mut share, mut days) = (Decimal::ZERO, Decimal::ZERO);
    for r in rows {
        if let Some(n) = r.norm_days.filter(|n| *n > 0) {
            let (worked, n) = (r.days.max(0), i64::from(n));
            share += rules::time_share(
                // saturate: a row or a record without its own work rate is at the full rate (1)
                r.work_rate.unwrap_or(WorkRate::FULL).value(),
                worked,
                n,
            );
            days += rules::time_share(Decimal::ONE, worked, n);
        }
    }
    if days.is_zero() || share.is_zero() {
        Decimal::ONE
    } else {
        share / days
    }
}

/// The indexation due for month `m` to an employee working `rate` of the full time. Under part-time
/// work the amount is determined for the full working time and paid in proportion to the worked
/// time (п. 4 абз. 6 Порядку № 1078 у ред. постанов КМУ № 278 і № 1141 від 2021 р.), so the income
/// is brought to the full time and the amount is multiplied by the rate. For an incomplete month
/// the `proportional` policy already takes the rate into account through `time_share`.
#[expect(
    clippy::too_many_arguments,
    reason = "the separate inputs of one step, grouping them is a separate refactor"
)]
pub fn due_at_rate(
    ctx: &dyn PostingReads,
    org: &Id,
    emp: &Employee,
    m: Period,
    income: Amount,
    time_share: Decimal,
    rate: Decimal,
    partial: IndexationPartialMonth,
    main_income: Amount,
) -> Result<Option<Due>> {
    let mut c = Calc::off();
    let income = c.amount("income", income, Source::Input);
    let share = c.coef("timeShare", time_share, Source::Input);
    let rate = c.coef("workRate", rate, Source::Input);
    let main = c.amount("mainIncome", main_income, Source::Input);
    Ok(due_at_rate_t(
        &mut c, ctx, org, emp, m, &income, &share, &rate, partial, &main,
    )?
    .map(|d| d.plain()))
}

/// [`due_at_rate`] on the calculation builder, which gives the trace values of
/// `payroll.indexation`.
#[expect(
    clippy::too_many_arguments,
    reason = "the separate inputs of one step, grouping them is a separate refactor"
)]
pub(crate) fn due_at_rate_t(
    c: &mut Calc,
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    emp: &Employee,
    m: Period,
    income: &Val,
    time_share: &Val,
    rate: &Val,
    partial: IndexationPartialMonth,
    main_income: &Val,
) -> Result<Option<DueT>> {
    let r = rate.decimal();
    // A full month of a part-time job is exactly the case of п. 4 абз. 6 (the amount for full time,
    // paid in proportion to the rate) under either value of the policy. For an incomplete month
    // under `PROPORTIONAL`, `time_share` already includes the rate.
    let part_time = r > Decimal::ZERO && r < Decimal::ONE;
    let full_month = time_share.decimal() >= r;
    if !part_time || (partial == IndexationPartialMonth::Proportional && !full_month) {
        let d = due_t(
            c,
            ctx,
            org,
            emp,
            m,
            income,
            time_share,
            partial,
            main_income,
        )?;
        if d.as_ref().is_some_and(|d| !d.variable.is_zero())
            && partial == IndexationPartialMonth::Actual
            && time_share.is_positive()
            && time_share.decimal() < r.min(Decimal::ONE)
        {
            // The option ACTUAL: an incomplete month indexes the actual income within the minimum.
            c.note(|| {
                Reason::new(r::INDEX_PARTIAL_ACTUAL)
                    .param("timeShare", Value::coef(time_share.decimal()))
            });
        }
        return Ok(d);
    }
    // The income brought to the full time is an intermediate value: not rounded the rate of a
    // part-time job is positive (`part_time` above).
    let full = c.div(income, rate).ok_or_else(|| {
        Error::internal(format!(
            "індексація: дохід {} не ділиться на ставку {r}",
            income.decimal()
        ))
    })?;
    // The month is full or the policy is `ACTUAL`: the income brought to the full time is capped by
    // the whole minimum.
    let Some(mut d) = due_t(
        c,
        ctx,
        org,
        emp,
        m,
        &full,
        time_share,
        IndexationPartialMonth::Actual,
        main_income,
    )?
    else {
        return Ok(None);
    };
    if d.variable.is_zero() {
        // Only the fixed amount, so nothing is paid in proportion (fixed + 0 × rate).
        return Ok(Some(d));
    }
    if time_share.is_positive() && time_share.decimal() < r {
        c.note(|| {
            Reason::new(r::INDEX_PARTIAL_ACTUAL)
                .param("timeShare", Value::coef(time_share.decimal()))
        });
    }
    // TEMPORARY (а): the amount for the full time × the rate, rounded once
    let v = c.mul(&d.variable_exact, rate);
    let v = c.money(&v);
    let v = c.because(v, || {
        Reason::new(r::INDEX_PART_TIME).param("workRate", Value::coef(r))
    });
    d.amount = d.fixed.plus(c, &v);
    d.variable = v;
    Ok(Some(d))
}

/// Indexation due for month `m`, given the month's indexed income `income` and the share of worked
/// time. For an internal combined job, `main_income` is the wages of the same person for the month
/// at the main place of work. п. 7 Порядку № 1078 indexes the income of the combined job «у межах
/// суми, що не перевищує прожиткового мінімуму …, з урахуванням отриманої заробітної плати за
/// основним місцем роботи», so the subsistence minimum left for it is `ПМ − main_income`, not below
/// zero.
#[expect(
    clippy::too_many_arguments,
    reason = "the separate inputs of one step, grouping them is a separate refactor"
)]
pub fn due(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    emp: &Employee,
    m: Period,
    income: Amount,
    time_share: Decimal,
    partial: IndexationPartialMonth,
    main_income: Amount,
) -> Result<Option<Due>> {
    let mut c = Calc::off();
    let income = c.amount("income", income, Source::Input);
    let share = c.coef("timeShare", time_share, Source::Input);
    let main = c.amount("mainIncome", main_income, Source::Input);
    Ok(due_t(&mut c, ctx, org, emp, m, &income, &share, partial, &main)?.map(|d| d.plain()))
}

/// [`due`] with the calculation builder.
#[expect(
    clippy::too_many_arguments,
    reason = "the separate inputs of one step, grouping them is a separate refactor"
)]
pub(crate) fn due_t(
    c: &mut Calc,
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    emp: &Employee,
    m: Period,
    income: &Val,
    time_share: &Val,
    partial: IndexationPartialMonth,
    main_income: &Val,
) -> Result<Option<DueT>> {
    // A provisional decision: a Дія Сіті resident indexes only as the parameter says.
    let diia = indexation_status(ctx, org, m)?;
    if let Some(s) = &diia {
        if !s.indexed() {
            return Ok(None);
        }
        c.note(|| s.reason());
    }
    // An external combined job is indexed only on the certificate from the main place of work,
    // within the subsistence minimum less the income indexed there (п. 7 Порядку № 1078: «На
    // підставі цієї довідки провадиться індексація доходів від роботи за сумісництвом у межах суми,
    // що не перевищує прожиткового мінімуму … з урахуванням отриманої заробітної плати за основним
    // місцем роботи»). Without the certificate there is no indexation.
    let certified;
    let main_income = if emp.employment == EmploymentType::ExternalCombo {
        let Some(main) = emp.main_job_indexed_income else {
            return Ok(None);
        };
        certified = c.amount("mainIncome", main, || {
            Source::catalog(crate::hr::EMPLOYEE, emp.id, "mainJobIndexedIncome")
        });
        &certified
    } else {
        main_income
    };
    let list = resets(ctx, org, emp)?;
    // If the employee has no own base month (card, document `payroll.indexation_base`), it is the
    // one set by the budget law in force on the month (Закон про Держбюджет-2026: січень 2026; ч. 1
    // ст. 4 Закону № 1282-XII, п. 1-1 Порядку № 1078; ст. 41 Закону № 4695-IX). A newly hired
    // employee keeps it unless the position got a new salary later: п. 10-2 Порядку № 1078 counts
    // the CPI of a new employee from the month after the raise of the position's salary, not from
    // the hire ([`position_month`]; the hire month only for a position created in it).
    let explicit = list.iter().any(|r| matches!(r, Reset::Set { .. }));
    let law = reset_month(ctx, m.first_day())?;
    let implicit = match (explicit, law) {
        (false, Some(law)) => Some(match hire_date(ctx, org, emp, m)? {
            Some(h) if Period::of(h) > law => new_hire_base(ctx, org, emp, h, law)?,
            _ => (law, BaseFrom::Law),
        }),
        _ => None,
    };
    let (mut base, mut base_from) = match (&implicit, list.first()) {
        (Some((b, from)), _) => (*b, from.clone()),
        (None, Some(Reset::Set { month, by, .. })) => (*month, BaseFrom::of_set(by)),
        (None, Some(Reset::Raise { month, raise, .. })) => (*month, BaseFrom::Raise(*raise)),
        (None, None) => return Ok(None),
    };
    // Walk the resets up to the month.
    let mut fixed = Fixed::zero();
    let mut missing = None;
    // Raises before the implicit base month are superseded by it.
    let start = base;
    for reset in list
        .iter()
        .filter(|r| r.month() <= m && (implicit.is_none() || r.month() > start))
    {
        match reset {
            Reset::Set {
                month,
                fixed: f,
                by,
            } => {
                base = *month;
                base_from = BaseFrom::of_set(by);
                fixed = Fixed {
                    amount: *f,
                    from: match by {
                        SetBy::Document { doc, row } if !f.is_zero() => FixedFrom::Document {
                            doc: doc.clone(),
                            row: *row,
                        },
                        SetBy::Document { .. } | SetBy::Card => FixedFrom::None,
                    },
                };
            }
            Reset::Raise {
                month,
                raise,
                new_income,
            } => {
                // The base month of the budget law in force in the month of the raise supersedes an
                // earlier base month before the raise counts its CPI (ст. 39 Закону № 3460-IX,
                // ст. 34 Закону № 4059-IX, ст. 41 Закону № 4695-IX: the CPI is counted from January
                // of the year). The resets set by the laws are applied in order with the raises,
                // not only the one for month `m` after them.
                if let Some(law_then) = reset_month(ctx, month.first_day())?
                    && law_then > base
                    && law_then <= *month
                {
                    base = law_then;
                    fixed = Fixed::zero();
                    missing = None;
                }
                let (count, threshold) = cpi_count(ctx, base, *month)?;
                missing = missing.or(count.missing);
                fixed = raise_fixed(
                    c,
                    ctx,
                    m,
                    &count,
                    threshold,
                    *month,
                    &fixed,
                    *raise,
                    *new_income,
                    main_income,
                )?;
                base = *month;
                base_from = BaseFrom::Raise(*raise);
            }
        }
    }
    let mut carried = Vec::new();
    if let Some(reset) = law
        && reset > base
        && reset <= m
    {
        // The policy may continue the sum formed before a suspension (2024).
        carried = carried_steps(ctx, org, base, reset, m)?;
        base = reset;
        base_from = BaseFrom::LawSupersedes;
        if carried.is_empty() {
            fixed = Fixed::zero();
        }
        // The base month of the budget law supersedes the earlier raises, and with them the CPI
        // they needed: the indexation of February 2026 does not stop at «немає ІСЦ за березень
        // 2025», because ст. 41 Закону № 4695-IX counts the CPI from January 2026.
        missing = None;
    }
    c.note(|| base_from.reason(base));
    suspension::note_carried(c, &carried);
    let (count, threshold) = cpi_count(ctx, base, m)?;
    let missing = missing.or(count.missing);
    if let Some(x) = missing {
        c.note(|| Reason::new(r::INDEX_CPI_MISSING).param("month", x));
    }
    let growth = growth_t(c, &count, m, threshold, &carried);
    // Without a growth the indexed income is not a part of the amount: its branches (the minimum of
    // a combined job, the cap) are computed without being recorded.
    let mut quiet = Calc::off();
    let cc = if growth.is_zero() {
        &mut quiet
    } else {
        &mut *c
    };
    let pm = subsistence_t(cc, ctx, m, main_income)?;
    let indexed = indexed_t(cc, income, time_share, &pm, partial);
    let (variable, variable_exact) = if growth.is_zero() {
        let z = c.amount("zero", Amount::ZERO, Source::Constant);
        (z.clone(), z)
    } else {
        let exact = rules::indexation_amount_exact_t(c, &indexed, &growth);
        (c.money(&exact), exact)
    };
    let amount = if variable.is_zero() && !fixed.amount.is_zero() {
        fixed.val(c)
    } else {
        fixed.plus(c, &variable)
    };
    Ok(Some(DueT {
        amount,
        variable,
        variable_exact,
        indexed,
        increments: Percent::new(growth.decimal()),
        fixed,
        base_month: base,
        missing_cpi: missing,
    }))
}

/// The fixed amount after a salary raise in `month` (п. 5 Порядку № 1078): that month's indexation
/// (the previous fixed amount plus the new income within the subsistence minimum of month `m` times
/// the CPI growth from the base month) minus the raise, or zero if the raise is not smaller. It is
/// a separate calculation, the child `fixed` of the trace.
#[expect(
    clippy::too_many_arguments,
    reason = "the separate inputs of one step, grouping them is a separate refactor"
)]
fn raise_fixed(
    c: &mut Calc,
    ctx: &dyn engine::BoundedReads,
    m: Period,
    count: &rules::CpiCount,
    threshold: Decimal,
    month: Period,
    before: &Fixed,
    raise: Amount,
    new_income: Amount,
    main_income: &Val,
) -> Result<Fixed> {
    let mut n = c.nested();
    // The subsistence minimum of the month being indexed, as the indexed income of `m` has.
    let main = n.amount("mainIncome", main_income.amount(), Source::Input);
    let pm = subsistence_t(&mut n, ctx, m, &main)?;
    let growth = growth_t(&mut n, count, month, threshold, &[]);
    let income = n.amount("newIncome", new_income, || {
        Source::register(HR_REGISTER).filter("period", month)
    });
    let indexed = if pm.decimal() < income.decimal() {
        let v = n.min(&income, &pm);
        n.because(v, || {
            Reason::new(r::INDEX_INCOME_CAPPED)
                .param("income", new_income)
                .param("limit", pm.amount())
        })
    } else {
        income
    };
    let ia = rules::indexation_amount_t(&mut n, &indexed, &growth);
    let would = before.plus(&mut n, &ia);
    let raise_v = n.amount("raise", raise, || {
        Source::register(HR_REGISTER).filter("period", month)
    });
    let left = n.sub(&would, &raise_v);
    let v = if left.is_positive() {
        n.because(left, || {
            Reason::new(r::INDEX_FIXED_AMOUNT)
                .param("raise", raise)
                .param("indexation", would.amount())
                .param("month", month)
        })
    } else {
        n.note(|| {
            Reason::new(r::INDEX_RAISE_COVERS)
                .param("raise", raise)
                .param("indexation", would.amount())
                .param("month", month)
        });
        non_negative_t(&mut n, &left)
    };
    let amount = v.amount();
    Ok(Fixed {
        amount,
        from: FixedFrom::Raise(n.finish(rule::INDEXATION, &v)),
    })
}

/// The traces of the indexation rows [`rebuild`] wrote: put at the rows' final places once the
/// recalculation has inserted the other rows ([`Indexed::put`]).
#[derive(Debug, Default)]
pub struct Indexed {
    kind: Option<Id>,
    period: Option<Period>,
    traces: Vec<(Id, Trace)>,
}

impl Indexed {
    /// Puts the trace of each indexation row of the month on its row (`accruals/<i>/amount`): the
    /// employee's row with the indexation kind and the document's month of action, one per
    /// employee. Does nothing while recording is off.
    pub fn put(self, ex: Explain<'_>, doc: &Document) -> Result<()> {
        let (Some(kind), Some(p)) = (self.kind, self.period) else {
            return Ok(());
        };
        if !ex.is_on() {
            return Ok(());
        }
        let f = AccrualLine::F;
        for (emp, trace) in self.traces {
            let mut at = None;
            for (i, r) in doc.rows(T_ACCRUALS).iter().enumerate() {
                if r.read(f.employee)?.map(|e| e.id()) == Some(emp)
                    && r.read(f.kind)?.map(|k| k.id()) == Some(kind)
                    // saturate: a row without its own action period acts in the month of the
                    // document `p`
                    && r.read(f.action_period)?.unwrap_or(p) == p
                {
                    at = Some(i);
                    break;
                }
            }
            if let Some(i) = at {
                ex.put(|| Subject::cell(T_ACCRUALS, i, "amount"), Some(trace));
            }
        }
        Ok(())
    }
}

/// Rebuilds the indexation rows of month `p` in the payroll document, before the minimum wage
/// top-up because the indexation is compared with the minimum wage. Returns the traces of the rows,
/// to be put in place once the table is final ([`Indexed::put`]).
pub fn rebuild(env: &Env<'_>, doc: &mut Document, p: Period) -> Result<Indexed> {
    let kind = env.kinds.by_code(kind_codes::INDEXATION)?.id;
    let policy = env.policy(p)?;
    let kinds = &env.kinds;
    let ex = env.ctx.explain();
    let rows = doc.rows_mut(T_ACCRUALS);
    // The indexation rows of the month made by the previous recalculation are updated in place
    // below, so the table rows keep their places. Otherwise a row typed after them would take the
    // place of the indexation row moved after it, with its percent and explanation.
    let is_indexation = |r: &Row| fill::is_derived_of(kinds, r, Method::Indexation, p);
    let mut typed: Vec<(usize, AccrualRow)> = Vec::new();
    for (i, r) in rows.iter().enumerate() {
        if !is_indexation(r)?
            && let Some(a) = AccrualRow::from_row(r, p)?
        {
            typed.push((i, a));
        }
    }
    let mut employees: Vec<Id> = Vec::new();
    for (_, r) in &typed {
        if !employees.contains(&r.employee) {
            employees.push(r.employee);
        }
    }
    let trip_kind = kinds
        .by_code(kind_codes::BUSINESS_TRIP_CONTRACT)
        // saturate: the accrual kind «Відрядження» may be missing from the catalog of the database;
        // then no row is a business trip
        .ok()
        .map(|k| k.id);
    let mut months = Vec::new();
    for emp_id in employees {
        let mut month = EmployeeMonth::of(emp_id);
        let mut salary_rows = Vec::new();
        let mut trip_rows = Vec::new();
        for (_, r) in typed.iter().filter(|(_, r)| r.employee == emp_id) {
            let Some(k) = kinds.get(&r.kind) else {
                continue;
            };
            if r.action != p {
                continue;
            }
            if in_indexed_income(k) {
                month.income += r.amount;
                month.income_rows += 1;
            }
            // Idle time does not count as worked: only the salary rows and the business trip days
            // paid under the contract do ([`trip_contract_share`]).
            if k.method == Method::Salary
                && let Some(n) = r.norm_days.filter(|n| *n > 0)
            {
                month.share +=
                    // saturate: a row or a record without its own work rate is at the full rate (1)
                    rules::time_share(r.work_rate.unwrap_or(WorkRate::FULL).value(), r.days.max(0), i64::from(n));
                salary_rows.push(r);
            } else if Some(k.id) == trip_kind {
                trip_rows.push(r);
            }
        }
        if !trip_rows.is_empty() {
            let emp = Employee::load(env.ctx, &emp_id)?;
            let tl = Timeline::load(env.ctx, &env.org, &emp)?;
            let (share, days) = trip_contract_share(env, &emp, &tl, p, trip_rows.iter().copied())?;
            month.share += share;
            month.trip_days = days;
            month.trip_rows = trip_rows.len();
        }
        month.salary_rows = salary_rows.len();
        month.rate = work_rate_of(salary_rows.iter().copied());
        months.push(month);
    }
    // п. 7 Порядку № 1078: the income of the main place of work of an internal combined job
    let income_of: BTreeMap<Id, (Amount, usize)> = months
        .iter()
        .map(|m| (m.employee, (m.income, m.income_rows)))
        .collect();
    let mut out = Indexed {
        kind: Some(kind),
        period: Some(p),
        traces: Vec::new(),
    };
    // A law on the State Budget suspended the indexation of the month (2023): no row.
    if suspended(env.ctx, p)? {
        return Ok(out);
    }
    let mut inserts = Vec::new();
    for month in months {
        if !month.income.is_positive() {
            continue;
        }
        let emp_id = month.employee;
        let emp = Employee::load(env.ctx, &emp_id)?;
        let (main_id, (main_income, main_rows)) = match (emp.employment, emp.main_record) {
            (EmploymentType::InternalCombo, Some(main)) => (
                Some(main),
                // saturate: a main record without income rows in the month has an income of 0 in 0 rows
                income_of.get(&main).copied().unwrap_or((Amount::ZERO, 0)),
            ),
            _ => (None, (Amount::ZERO, 0)),
        };
        let rows_of = |who: Id, count: usize| {
            move || {
                Source::rows(T_ACCRUALS, count)
                    .filter("employee", who)
                    .filter("actionPeriod", p)
            }
        };
        let mut c = ex.calc();
        let income = c.amount("income", month.income, rows_of(emp_id, month.income_rows));
        let share = c.coef(
            "timeShare",
            month.share,
            rows_of(emp_id, month.salary_rows + month.trip_rows),
        );
        let share = trip_worked_t(&mut c, share, month.trip_days);
        let rate = c.coef("workRate", month.rate, rows_of(emp_id, month.salary_rows));
        let main = c.amount(
            "mainIncome",
            main_income,
            // saturate: in the trace source of the main income, without a main record the rows are
            // the employee's own
            rows_of(main_id.unwrap_or(emp_id), main_rows),
        );
        let Some(d) = due_at_rate_t(
            &mut c,
            env.ctx,
            &env.org,
            &emp,
            p,
            &income,
            &share,
            &rate,
            policy.indexation_partial_month,
            &main,
        )?
        else {
            continue;
        };
        if !d.amount.is_positive() {
            continue;
        }
        let mut row = AccrualRow::new(Ref::new(emp_id), Ref::new(kind), p, d.amount.amount());
        // The base shown on the row is the indexed income to the kopeck (the calculation uses it
        // unrounded).
        row.base = Some(Amount::new(d.indexed.decimal()));
        row.percent = Some(d.increments);
        row.note = rule::row_note(&d.plain(), main_income);
        if let Some(t) = c.finish(rule::INDEXATION, &d.amount) {
            out.traces.push((emp_id, t));
        }
        inserts.push((emp_id, row));
    }
    fill::place_derived(rows, &is_indexation, inserts, INDEXATION_RULE)?;
    Ok(out)
}

/// The rule of the indexation rows (their origin: derived by the recalculation).
const INDEXATION_RULE: &str = "payroll.indexation";

// Days of idle time not caused by the employee (code «П» of the timesheet, paid by ч. 1 ст. 113
// КЗпП «з розрахунку не нижче від двох третин тарифної ставки … (окладу)») do not count as worked
// time in the month's share for indexation. Indexation is paid in proportion to the time actually
// worked (п. 4 абз. 6 Порядку № 1078), idle time is «зупинення роботи» (ст. 34 КЗпП), and the time
// paid by this guarantee is not worked (Інструкція № 5 пп. 2.2.12: «оплата за невідпрацьований час:
// … оплата простоїв не з вини працівника»). So only the salary rows count in the share: 3 328 × 18
// / 21 × 7,6 % = 216,80 in scenario `hr/time/idle-time-two-thirds` (counting the idle time would
// give 252,93). An enterprise that keeps the full indexation chooses
// `payroll.indexationPartialMonth = ACTUAL`. Whether the days of a business trip count depends on
// how they are paid ([`trip_contract_share`]).

/// Business trip days paid under the terms of the employment contract (the kind
/// `business_trip_contract`: the salary for those days is higher than the average) count as worked
/// time in the month's share. ч. 5 ст. 121 КЗпП: «оплата праці за виконану роботу здійснюється
/// відповідно до умов, визначених трудовим або колективним договором». Порядок № 1078 п. 2 абз. 4
/// indexes «оплату праці за виконану роботу згідно з … посадовими окладами». The exception of п. 3
/// абз. 3 («виплати, які обчислюються із середньої заробітної плати») does not cover pay based on
/// the salary, and п. 4 абз. 6 reduces the indexation only «пропорційно відпрацьованому … часу» (so
/// says the letter of Мінсоцполітики of 27.12.2012 № 518/10/136-12: «за повний робочий час»). Days
/// paid at the average (`business_trip_avg`) still do not count as worked: 3 328 × 18 / 21 × 7,6 %
/// = 216,80 against 252,93 when paid under the contract (scenarios
/// `hr/business-trip-contract-pay-indexation-full` and
/// `hr/business-trip-average-pay-indexation-proportional`). Returns the share and the working days
/// of the rows `trips` of month `p`.
fn trip_contract_share<'a>(
    env: &Env<'_>,
    emp: &Employee,
    tl: &Timeline,
    p: Period,
    trips: impl IntoIterator<Item = &'a AccrualRow>,
) -> Result<(Decimal, i64)> {
    let (mut share, mut days) = (Decimal::ZERO, 0i64);
    for r in trips {
        let (Some(from), Some(to)) = (r.from, r.to) else {
            continue;
        };
        if r.action != p {
            continue;
        }
        share += crate::payroll::calc::salary::contract_share(env, emp, tl, p, from, to)?;
        days += r.days.max(0);
    }
    Ok((share, days))
}

/// Adds to the worked-time share the reason that it includes business trip days paid under the
/// contract ([`trip_contract_share`]), if there are any.
fn trip_worked_t(c: &mut Calc, share: Val, trip_days: i64) -> Val {
    if trip_days <= 0 {
        return share;
    }
    c.because(share, || {
        Reason::new(r::INDEX_TRIP_CONTRACT_WORKED).param("tripDays", Value::days(trip_days))
    })
}

/// Whether the rows of kind `k` are part of the month's indexed income: the kinds in the indexation
/// base, but never the offset of the first-half salary. The offset only cancels the first-half
/// salary that the monthly payroll accrues again as part of the whole month. It does not reduce the
/// income accrued for the month (п. 4 абз. 1, 2, 5 Порядку № 1078: the month's income within the
/// subsistence minimum), so the salary in the monthly payroll is the salary of the month.
fn in_indexed_income(k: &crate::payroll::model::catalogs::accrual_kind::AccrualKind) -> bool {
    k.indexation_base && k.method != Method::AdvanceOffset
}

/// What [`rebuild`] gathers for an employee from the rows of the month.
#[derive(Debug)]
struct EmployeeMonth {
    employee: Id,
    /// The indexed income: the rows of the kinds in the indexation base.
    income: Amount,
    income_rows: usize,
    /// The share of full working time from the salary rows and from the business trip days paid
    /// under the contract ([`trip_contract_share`]).
    share: Decimal,
    salary_rows: usize,
    /// The rows and the working days of a business trip paid by the contract in the share.
    trip_rows: usize,
    trip_days: i64,
    /// The average work rate of the salary rows ([`work_rate_of`]).
    rate: Decimal,
}

impl EmployeeMonth {
    fn of(employee: Id) -> Self {
        EmployeeMonth {
            employee,
            income: Amount::ZERO,
            income_rows: 0,
            share: Decimal::ZERO,
            salary_rows: 0,
            trip_rows: 0,
            trip_days: 0,
            rate: Decimal::ONE,
        }
    }
}

/// Whether the organization indexes wages in month `m` at all. The calculation, the warnings about
/// a missing CPI and the closing (a base month not set) share this answer: a Дія Сіті resident
/// indexes only as the parameter says ([`diia_city_indexed`]), and a law on the State Budget may
/// suspend the month's indexation (2023, [`suspended`]).
pub fn indexation_applies(ctx: &dyn engine::BoundedReads, org: &Id, m: Period) -> Result<bool> {
    Ok(diia_city_indexed(ctx, org, m)? && !suspended(ctx, m)?)
}

/// The months up to `p` for which the CPI needed for the organization's indexation is missing. Only
/// the staff is indexed, because the indexed income is wages (ст. 2 Закону № 1282-XII «Про
/// індексацію грошових доходів населення»), so a civil-law contractor or a gig specialist (also a
/// civil-law contract, Закон № 1667-IX п. 1 ч. 1 ст. 1) gets no warning.
pub fn missing_cpi(env: &Env<'_>, p: Period) -> Result<Vec<(Employee, Period)>> {
    let mut out = Vec::new();
    if !indexation_applies(env.ctx, &env.org, p)? {
        return Ok(out);
    }
    for emp in Employee::list(env.ctx, &env.org)? {
        if emp.employment.is_contractor() {
            continue;
        }
        let tl = Timeline::load(env.ctx, &env.org, &emp)?;
        if !tl.employed_any(p.first_day(), p.last_day()) {
            continue;
        }
        if let Some(d) = due(
            env.ctx,
            &env.org,
            &emp,
            p,
            Amount::from_int(1),
            Decimal::ONE,
            IndexationPartialMonth::Actual,
            Amount::ZERO,
        )? && let Some(m) = d.missing_cpi
        {
            out.push((emp, m));
        }
    }
    Ok(out)
}

/// A row of the indexation recalculation with the traces of its fields.
pub(crate) type FilledRow = (AccrualRow, Vec<(&'static str, Trace)>);

/// Recalculates the indexation of past months. A back-dated order can change the base month of a
/// month already paid: a salary raise makes its month the base month (п. 5 Порядку № 1078), so the
/// indexation accrued for that month and the next ones is no longer due. For every month within the
/// retro depth that has a posted payroll, the indexation due under the current personnel data (that
/// month's salary under the current terms plus its other indexed accruals) is compared with the
/// indexation accrued for it. The difference is accrued now with the period of action in the past.
///
/// When `on`, the rows also get traces (the explanation of the filled values, origin `FILL`). Each
/// row's field `amount`, under rule `payroll.indexation`, is `due − accrued`: the indexation due
/// for the past month is the nested trace `due` (its base month, the CPI, the subsistence minimum),
/// and the accrued amount comes from the register `payroll.accruals`.
#[expect(
    clippy::too_many_arguments,
    reason = "the separate inputs of one step, grouping them is a separate refactor"
)]
pub(crate) fn retro_indexation_rows_t(
    env: &Env<'_>,
    emp: &Employee,
    tl: &Timeline,
    p: Period,
    facts: &crate::payroll::calc::History,
    docs: &PayrollDocs,
    bound: MomentBound,
    exclude: Option<engine::typed::AnyDocRef>,
    on: bool,
) -> Result<Vec<FilledRow>> {
    let kind = env.kinds.by_code(kind_codes::INDEXATION)?;
    let salary_kind = env.kinds.by_code(kind_codes::SALARY)?;
    let trip_kind = env
        .kinds
        .by_code(kind_codes::BUSINESS_TRIP_CONTRACT)
        // saturate: the accrual kind «Відрядження» may be missing from the catalog of the database;
        // then no row is a business trip
        .ok()
        .map(|k| k.id);
    let depth = env.policy(p)?.retro_months()?;
    // п. 7 Порядку № 1078: an internal combined job is indexed within the subsistence minimum left
    // after the wages of the main place of work. The rule is the same as for the month itself
    // ([`crate::payroll::calc::indexation::rebuild`]), recalculated with the current personnel
    // data.
    let main = match (emp.employment, emp.main_record) {
        (crate::hr::EmploymentType::InternalCombo, Some(id)) => {
            let m = Employee::load(env.ctx, &id)?;
            let mtl = Timeline::load(env.ctx, &env.org, &m)?;
            // Only the months of the recalculation, which `indexed_facts` reads.
            let months: Vec<Period> = p.add_months(-depth).through(p.prev()).collect();
            let all_kinds = env.kinds.ids_where(|_| true);
            let mfacts = crate::payroll::registers::payroll_accruals::employee_months_facts(
                env.ctx,
                &env.org,
                Ref::new(id),
                &months,
                &all_kinds,
                bound,
                exclude,
            )?;
            Some((m, mtl, mfacts))
        }
        _ => None,
    };
    let mut out = Vec::new();
    for a in p.add_months(-depth).through(p.prev()) {
        // A month in which indexation is suspended has nothing to recalculate.
        if !docs.by_period.contains_key(&a) || suspended(env.ctx, a)? {
            continue;
        }
        let (accrued, other_income) = indexed_facts(env, facts.moves(), docs, a);
        let calc = salary_calc(env, salary_kind.id, emp, tl, a)?;
        // The days of a business trip of month `a` paid by the contract are worked, as in the month
        // itself.
        let trips: Vec<AccrualRow> =
            crate::payroll::documents::average_payment::payroll_rows(env, emp, tl, a, facts)?
                .into_iter()
                .filter(|r| Some(r.kind) == trip_kind)
                .collect();
        let (trip_share, trip_days) = trip_contract_share(env, emp, tl, a, &trips)?;
        let salary = if salary_kind.indexation_base {
            calc.total
        } else {
            Amount::ZERO
        };
        let main_income = match &main {
            Some((m, mtl, mfacts)) => {
                let (_, other) = indexed_facts(env, mfacts, docs, a);
                other
                    + if salary_kind.indexation_base {
                        salary_calc(env, salary_kind.id, m, mtl, a)?.total
                    } else {
                        Amount::ZERO
                    }
            }
            None => Amount::ZERO,
        };
        let mut c = if on { Calc::on() } else { Calc::off() };
        let registered = |who: Id| {
            move || {
                Source::register(ACCRUALS)
                    .filter("employee", who)
                    .filter("actionPeriod", a)
            }
        };
        // The indexation due for month `a` under the current data is a separate calculation.
        let mut n = c.nested();
        let salary_v = n.amount("salary", salary, Source::Input);
        let other_v = n.amount("otherIncome", other_income, registered(emp.id));
        let income = if other_income.is_zero() {
            salary_v
        } else if salary.is_zero() {
            other_v
        } else {
            n.add(&other_v, &salary_v)
        };
        let due = if income.is_positive() {
            // The idle time of the month is not worked, as in the month itself.
            let share = n.coef(
                "timeShare",
                (calc.share + Exact::new(trip_share)).decimal(),
                Source::Input,
            );
            let share = trip_worked_t(&mut n, share, trip_days);
            let rate = n.coef("workRate", work_rate_of(&calc.rows), Source::Input);
            let main_v = n.amount(
                "mainIncome",
                main_income,
                // saturate: in the trace source of the main income, without a main record the rows
                // are the employee's own
                registered(main.as_ref().map_or(emp.id, |(m, _, _)| m.id)),
            );
            due_at_rate_t(
                &mut n,
                env.ctx,
                &env.org,
                emp,
                a,
                &income,
                &share,
                &rate,
                env.policy(a)?.indexation_partial_month,
                &main_v,
            )?
            .map(|d| (non_negative_t(&mut n, &d.amount), d.base_month))
        } else {
            None
        };
        let (due_v, base) = match due {
            Some((v, base)) => {
                let trace = n.finish(rule::INDEXATION, &v);
                let amount = v.amount();
                (c.child("due", trace, amount), base)
            }
            None => (c.amount("due", Amount::ZERO, Source::Constant), a),
        };
        let accrued_v = c.amount("accrued", accrued, || {
            registered(emp.id)().filter("kind", kind_codes::INDEXATION)
        });
        let diff_v = c.sub(&due_v, &accrued_v);
        let diff = diff_v.amount();
        if diff.is_zero() {
            continue;
        }
        let due_amount = due_v.amount();
        c.note(|| {
            Reason::new(r::INDEX_RECALC_PAST_MONTH)
                .param("month", a)
                .param("baseMonth", base)
                .param("due", due_amount)
                .param("accrued", accrued)
        });
        let mut row = AccrualRow::new(emp.reference(), kind.reference(), a, diff);
        row.from = Some(a.first_day());
        row.to = Some(a.last_day());
        row.note = rule::recalc_note(a, due_amount, base, accrued);
        let traces = c
            .finish(rule::INDEXATION, &diff_v)
            .map(|t| vec![("amount", t)])
            // saturate: with its explanation off, the calculation gives the row no traces
            .unwrap_or_default();
        out.push((row, traces));
    }
    Ok(out)
}

/// Indexation accrued for month `a` by the payroll documents and the other indexed income of
/// the month (not the salary, which is recalculated): `(accrued indexation, other income)`.
fn indexed_facts(
    env: &Env<'_>,
    facts: &[AccrualFact],
    docs: &PayrollDocs,
    a: Period,
) -> (Amount, Amount) {
    let (mut accrued, mut other_income) = (Amount::ZERO, Amount::ZERO);
    for f in facts
        .iter()
        .filter(|f| f.action == a && docs.ids.contains(&f.recorder))
    {
        let Some(k) = env.kinds.get(&f.kind) else {
            continue;
        };
        if k.method == Method::Indexation {
            accrued += f.amount;
        } else if in_indexed_income(k) && k.method != Method::Salary {
            other_income += f.amount;
        }
    }
    (accrued, other_income)
}
