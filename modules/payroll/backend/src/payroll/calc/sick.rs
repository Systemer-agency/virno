//! Step 4 of the month: the sick pay of the sick leaves closed in the month. The first days are at
//! the employer's expense and the rest at the expense of the Pension Fund, split by months of
//! action, based on the daily average under Порядок № 1266 ([`crate::payroll::calc::average`]).

use chrono::{Days, NaiveDate};
use engine::prelude::*;
use engine::typed::{AnyDocRef, Ref};
use kernel::Percent;
use kernel::trace::{Calc, DocRef, Reason, Source, Val, Value};

use crate::hr::{AbsenceKind, Absences, Timeline};
use crate::hr::{EMPLOYEE, Employee};
use crate::hr::{calendar_days, split_by_month};
use crate::payroll::calc::average::{Average, AverageInputs};
use crate::payroll::calc::salary::{RowTraces, calc_of};
use crate::payroll::calc::{AccrualRow, Env};
use crate::payroll::documents::sick_leave::SickLeaveHeader;
use crate::payroll::documents::sick_leave::full_pay::full_pay;
use crate::payroll::domain::rules::average::avg_reasons as r;
use crate::payroll::explain::average as rule;
use crate::payroll::model::catalogs::accrual_kind::{SickPercent, kind_codes};
use crate::payroll::model::rates;

/// The insured case a sick leave belongs to. Under Закон № 1105-XIV, ст. 15, the days paid by the
/// employer and the limits for care are counted for «перших п'яти днів тимчасової
/// непрацездатності», «за період», not by certificate. Under Порядок № 1266, п. 25, the base period
/// is the 12 months before the month «в якому настав страховий випадок».
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SickCase {
    /// The first day of the case: the start of the primary certificate.
    pub start: NaiveDate,
    /// The calendar days of the certificates before this one in the case.
    pub days_before: i64,
    /// The calendar days of earlier certificates that count against the care limit: those without
    /// an in-patient hospital stay (абз. 1, 2 ч. 3 ст. 15 Закону № 1105-XIV; наказ МОЗ № 1066,
    /// розд. III п. 8: «не може перевищувати 14 календарних днів в амбулаторних умовах»; Інструкція
    /// № 455, п. 3.8 — з урахуванням днів «до стаціонарного лікування»).
    pub care_days_before: i64,
}

impl SickCase {
    /// The days of this case's leave paid by the employer: the number of first days the norm set at
    /// the start of the case, less those the earlier leaves had (абз. 2 ч. 2 ст. 15 Закону
    /// № 1105-XIV: «перших п'яти днів тимчасової непрацездатності» refers to the case, not to a
    /// certificate). The document «Тимчасова непрацездатність» and the month's payroll share this
    /// function (the print reads the document).
    pub(crate) fn employer_days(&self, ctx: &dyn engine::BoundedReads, cause: &str) -> Result<i64> {
        Ok((rates::sick_employer_days_for(ctx, self.start, cause)? - self.days_before).max(0))
    }
}

/// The flags of a sick leave that the payroll reads from its document (`SickLeaveHeader`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct LeaveMarks {
    /// Графа 9 заяви-розрахунку: «продовження» — the leave continues an earlier one.
    pub continuation: bool,
    /// The flags that change the limit of care days.
    pub care: rates::CareMarks,
}

impl LeaveMarks {
    /// Reads the flags from a sick leave header. A blank flag means «not marked», because the
    /// fields default to `false`.
    pub(crate) fn of(header: &Row) -> Result<Self> {
        use engine::typed::TypedRow;
        let f = SickLeaveHeader::F;
        Ok(Self {
            continuation: matches!(header.read(f.continuation)?, Some(true)),
            care: rates::CareMarks {
                child_inpatient: matches!(header.read(f.child_inpatient)?, Some(true)),
                child_chernobyl: matches!(header.read(f.child_chernobyl)?, Some(true)),
                care_exceptional: matches!(header.read(f.care_exceptional)?, Some(true)),
            },
        })
    }

    /// The flags of the posted leave `doc`.
    fn of_doc(ctx: &dyn engine::BoundedReads, doc: &Id) -> Result<Self> {
        Self::of(&ctx.document(doc)?.header)
    }
}

/// The case of the employee `emp`'s leave `doc` of `cause` beginning on `from`. A continuation
/// joins the leave with the same cause that ends the day before it, then the one before that, as
/// long as each is itself a continuation. A primary leave starts its own case.
fn sick_case(
    ctx: &dyn engine::BoundedReads,
    absences: &Absences,
    (emp, doc): (&Id, &Id),
    (from, cause): (NaiveDate, &str),
    continuation: bool,
) -> Result<SickCase> {
    let mut case = SickCase {
        start: from,
        days_before: 0,
        care_days_before: 0,
    };
    if !continuation {
        return Ok(case);
    }
    while let Some(a) = absences.of(emp).find(|a| {
        a.doc != *doc
            && a.kind == AbsenceKind::Sick
            && a.cause == cause
            && a.to + Days::new(1) == case.start
    }) {
        let days = i64::from(calendar_days(a.from, a.to));
        let marks = LeaveMarks::of_doc(ctx, &a.doc)?;
        case.days_before += days;
        if !marks.care.child_inpatient {
            case.care_days_before += days;
        }
        case.start = a.from;
        if !marks.continuation {
            break;
        }
    }
    Ok(case)
}

/// What a sick leave pays: its case, the employer's days, the last day of the benefit (`None` if
/// not a single day) and whether the annual limit for seasonal or temporary work cut it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SickTerms {
    pub case: SickCase,
    pub employer_days: i64,
    pub paid_to: Option<NaiveDate>,
    pub year_limited: bool,
}

/// The paid days in the year of `from` that the employee's posted leaves before `doc` had, for the
/// causes covered by the limit for seasonal or temporary work. Both the employer's and the Fund's
/// days count, as their documents computed them (a provisional decision: the employer's first days
/// are within the 75).
fn year_paid_days(
    ctx: &dyn engine::BoundedReads,
    absences: &Absences,
    (emp, doc): (&Id, &Id),
    from: NaiveDate,
) -> Result<i64> {
    use engine::typed::TypedRow;
    let f = SickLeaveHeader::F;
    let (y0, y1) = (
        Period::of(from).year_start().first_day(),
        Period::of(from).year_end().last_day(),
    );
    let mut days = 0i64;
    for b in absences
        .of(emp)
        .filter(|b| b.doc != *doc && b.kind == AbsenceKind::Sick && b.from < from && b.to >= y0)
    {
        if rates::sick_seasonal_year_days(ctx, b.from, &b.cause)?.is_none() {
            continue;
        }
        let h = &ctx.document(&b.doc)?.header;
        let (Some(employer), Some(fund)) = (h.read(f.employer_days)?, h.read(f.pfu_days)?) else {
            continue;
        };
        let paid = employer.get() + fund.get();
        if paid <= 0 {
            continue;
        }
        let paid_to = kernel::dates::add_days(b.from, paid - 1);
        let (s, t) = (b.from.max(y0), paid_to.min(y1));
        if s <= t {
            days += i64::from(calendar_days(s, t));
        }
    }
    Ok(days)
}

/// The first day of the insured case of the employee `emp`'s posted sick leave `doc` (from `from`,
/// of the cause `cause`). [`sick_rows_t`] takes the average of Порядок № 1266 as of this day (for a
/// continuation, the start of its primary leave), so the fill reads the accruals of the base period
/// of that day (`fact_months`).
pub(crate) fn case_start(
    ctx: &dyn engine::BoundedReads,
    absences: &Absences,
    (emp, doc): (&Id, &Id),
    (from, cause): (NaiveDate, &str),
) -> Result<NaiveDate> {
    let marks = LeaveMarks::of_doc(ctx, doc)?;
    Ok(sick_case(ctx, absences, (emp, doc), (from, cause), marks.continuation)?.start)
}

/// The terms of the employee `emp`'s leave `doc` (`from..=to`, `cause`, its flags): the case (a
/// continuation), the employer's days of the case, the care limits of the case (ч. 3, 4 ст. 15
/// Закону № 1105-XIV, not counting the days in an in-patient hospital) and, until 31.12.2022, the
/// 75 days in a calendar year for seasonal or temporary work (абз. 4 ч. 2 ст. 22). The law leaves
/// three points open, and the provisional decisions take the variant that pays nothing beyond the
/// unambiguous reading: the employer's first days are within the 75; an illness and care of a child
/// share one counter; the 14 days of a care stay and the days in an in-patient hospital are within
/// the 75. The document «Тимчасова непрацездатність» and the month's payroll share this function.
fn sick_terms(
    ctx: &dyn engine::BoundedReads,
    absences: &Absences,
    (emp, doc): (&Employee, &Id),
    ((from, to), cause): ((NaiveDate, NaiveDate), &str),
    marks: LeaveMarks,
) -> Result<SickTerms> {
    let case = sick_case(
        ctx,
        absences,
        (&emp.id, doc),
        (from, cause),
        marks.continuation,
    )?;
    let employer_days = case.employer_days(ctx, cause)?;
    let care_to =
        rates::sick_benefit_to(ctx, (from, to), cause, marks.care, case.care_days_before)?;
    let mut terms = SickTerms {
        case,
        employer_days,
        paid_to: care_to,
        year_limited: false,
    };
    let (Some(care_to), true) = (care_to, emp.seasonal_or_temporary()) else {
        return Ok(terms);
    };
    let Some(limit) = rates::sick_seasonal_year_days(ctx, from, cause)? else {
        return Ok(terms);
    };
    let left = (limit - year_paid_days(ctx, absences, (&emp.id, doc), from)?).max(0);
    if i64::from(calendar_days(from, care_to)) <= left {
        return Ok(terms);
    }
    terms.paid_to = (left > 0).then(|| kernel::dates::add_days(from, left - 1));
    terms.year_limited = true;
    Ok(terms)
}

/// [`sick_terms`] of the leave `doc` before it is posted (the document «Тимчасова
/// непрацездатність»): the posted leaves of the organization are read only when a continuation or
/// the annual limit needs them.
pub(crate) fn sick_terms_of(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    emp: &Employee,
    ((from, to), cause): ((NaiveDate, NaiveDate), &str),
) -> Result<SickTerms> {
    let marks = LeaveMarks::of(&doc.header)?;
    let year =
        emp.seasonal_or_temporary() && rates::sick_seasonal_year_days(ctx, from, cause)?.is_some();
    let absences = if marks.continuation || year {
        Absences::load_of(ctx, &doc.org, &[emp.id], Some(AnyDocRef(doc.id)))?
    } else {
        Absences { list: Vec::new() }
    };
    sick_terms(ctx, &absences, (emp, &doc.id), ((from, to), cause), marks)
}

/// The insured case of the employee `emp`'s leave `doc` beginning on `start`, before it is posted
/// (the document «Тимчасова непрацездатність» and its print). A continuation reads the
/// organization's posted leaves; a primary leave starts its own case.
pub(crate) fn sick_case_of(
    ctx: &dyn PostingReads,
    doc: &Document,
    emp: &Id,
    (start, cause): (NaiveDate, &str),
    continuation: bool,
) -> Result<SickCase> {
    let absences = if continuation {
        Absences::load_of(ctx, &doc.org, &[*emp], Some(AnyDocRef(doc.id)))?
    } else {
        Absences { list: Vec::new() }
    };
    sick_case(ctx, &absences, (emp, &doc.id), (start, cause), continuation)
}

/// The parameter names of [`r::SICK_CARE_DAYS_LIMIT`] (the text of the reason, `explain/average.rs`).
const CARE_DAYS: &str = "days";
const CARE_CAUSE: &str = "cause";
const CARE_UNPAID: &str = "unpaid";

/// The trace reason for the limit of care days (ч. 3, 4 ст. 15 Закону № 1105-XIV): `days` are paid,
/// `unpaid` are not. The document and the month's payroll share this builder.
pub(crate) fn care_days_limit_reason(days: i64, cause: &str, unpaid: i64) -> Reason {
    Reason::new(r::SICK_CARE_DAYS_LIMIT)
        .param(CARE_DAYS, Value::days(days))
        .param(CARE_CAUSE, Value::text(cause))
        .param(CARE_UNPAID, Value::days(unpaid))
}

/// The self-isolation percentage of the sick leave of `a`, with its source
/// ([`crate::payroll::documents::sick_leave::isolation_pay`]); `None` means the percentage by
/// tenure.
fn isolation_of(
    env: &Env<'_>,
    emp: &Employee,
    doc: &Id,
    cause: &str,
    from: chrono::NaiveDate,
) -> Result<Option<(kernel::Percent, Source)>> {
    use crate::payroll::documents::sick_leave::{IsolationPay, SickCause, SickLeaveHeader};
    use engine::typed::TypedRow;
    if cause != SickCause::Quarantine.code() {
        return Ok(None);
    }
    let profession = match env.ctx.document_opt(doc)? {
        Some(d) => d.header.read(SickLeaveHeader::F.isolation_profession)?,
        None => None,
    };
    Ok(
        match crate::payroll::documents::sick_leave::isolation_pay(
            env.ctx,
            Some(emp),
            from,
            cause,
            profession,
        )? {
            IsolationPay::Percent {
                percent, source, ..
            } => Some((percent, source)),
            IsolationPay::Tenure | IsolationPay::NoQuarantine { .. } => None,
        },
    )
}

/// The calendar days of `from..=to`.
fn days_of((from, to): (NaiveDate, NaiveDate)) -> i64 {
    i64::from(calendar_days(from, to))
}

/// The amount of `days` days at `percent` % by the average, as [`Average::pay_t`] computes it,
/// without a trace.
fn pay_of(avg: &Average, days: i64, percent: kernel::Percent) -> Amount {
    let mut off = Calc::off();
    let n = off.days("days", days, Source::Input);
    let p = off.percent("percent", percent.value(), Source::Input);
    avg.pay_t(&mut off, &n, &p).amount()
}

/// The amount of month part `i` of one payer of a sick leave (the employer or the Pension Fund)
/// whose days `parts` (`from..=to` of every month, in order) fall in several months, with its trace
/// (rule `payroll.sick_pay`). `days` is the number of days of part `i` (the operand `days`),
/// `percent` is the payment percentage. The document «Тимчасова непрацездатність» and the month's
/// payroll share the rule: the benefit is one calculation for all the days, and only the final
/// money amount is rounded. When it is split between months, one month gets the amount by the exact
/// calculation and the other the rest up to the total of the benefit:
///
/// * a part that is the only month, and every part but the last:
///   `round2(average × days × percent / 100)` from the unrounded daily average;
/// * the last part takes the rest: `round2(average × allDays × percent / 100) − otherMonths`, the
///   amount for all the payer's days rounded once, less the parts before it.
///
/// The monthly caps (ч. 3 ст. 17 Закону № 1105-XIV: the maximum base, a specialist of a Дія Сіті
/// resident) apply to the part afterwards.
pub(crate) fn month_part_t(
    c: &mut Calc,
    avg: &Average,
    parts: &[(NaiveDate, NaiveDate)],
    i: usize,
    days: &Val,
    percent: &Val,
) -> Val {
    if i + 1 < parts.len() || parts.len() <= 1 {
        return avg.pay_t(c, days, percent);
    }
    let all: i64 = parts.iter().copied().map(days_of).sum();
    let (first, last) = (parts[0].0, parts[i].1);
    let n = c.days("allDays", all, || Source::calendar(first, last));
    let total = avg.pay_t(c, &n, percent);
    let pct = kernel::Percent::new(percent.decimal());
    let other: Amount = parts[..i]
        .iter()
        .map(|p| pay_of(avg, days_of(*p), pct))
        .sum();
    let o = c.amount("otherMonths", other, Source::Input);
    let rest = c.sub(&total, &o);
    let t = total.amount();
    c.note(|| {
        Reason::new(r::SICK_LAST_PART_REST).param(
            crate::payroll::domain::rules::average::benefit_params::TOTAL,
            t,
        )
    });
    rest
}

/// The sick pay rows for the sick leaves closed in month `p`, with the traces of the values of
/// every row when `on`: the explanation of the rows that the fill of `payroll.accrual` sets
/// (`DocumentType::explain_filled`, origin `FILL`). The amount (rule `payroll.sick_pay`) is the
/// arithmetic `average × days × percent / 100`, rounded once, with the daily average nested. The
/// other traces cover the daily average to the kopeck in `base` (`payroll.average_1266`, as
/// `avgDaily` of the sick leave) and the sources of the calendar days and of the percentage (the
/// sick leave or the card).
pub fn sick_rows_t(
    env: &Env<'_>,
    emp: &Employee,
    tl: &Timeline,
    p: Period,
    facts: &crate::payroll::calc::History,
    on: bool,
) -> Result<Vec<(AccrualRow, RowTraces)>> {
    let absences = env.absences(&emp.id)?;
    let closed: Vec<_> = absences
        .of(&emp.id)
        .filter(|a| a.kind == AbsenceKind::Sick && p.contains(a.to))
        .collect();
    // No sick leave closed in the month, so there is no average and the initial data are not read.
    if closed.is_empty() {
        return Ok(Vec::new());
    }
    let facts = facts.averaged(env)?;
    let inputs = AverageInputs {
        cal: &env.cal,
        kinds: &env.kinds,
        employee: emp,
        timeline: tl,
        absences: &absences,
        facts,
        annual_bonus: env.policy(p)?.annual_bonus_avg_method,
        history_from: env.history_from,
        schedule_day: None,
        payroll_months: None,
    };
    let mut out = Vec::new();
    // Sick leaves closed in the month (the sick pay is paid on the nearest payday after it is
    // assigned, п. 1 ч. 2 ст. 24 Закону № 1105-XIV). The first days are at the employer's expense
    // (абз. 2 ч. 2 ст. 15: 5 calendar days of an illness, an injury or a self-isolation). From the
    // 6th day (and from the first day for other causes), the employer at the main place of work
    // assigns and pays the benefit at the expense of the Pension Fund (ч. 1 і 3 ст. 22, ст. 26
    // Закону № 1105-XIV: the Fund finances the insurer on its заява-розрахунок): Дт 378 (ПФУ) Кт
    // 663. Both parts are wages for PDFO and the military levy, and the employer charges ESV on
    // both at its own expense (абз. 7 п. 1 ч. 1 ст. 4, абз. 2 п. 1 ч. 1 ст. 7 Закону № 2464-VI).
    // The Fund pays directly only in the cases of абз. 3–5 ч. 1 ст. 22 (liquidation without a
    // successor, a closed sole proprietor, an insurer that cannot be found), which this program
    // does not handle.
    let employer = env.kinds.by_code(kind_codes::SICK_EMPLOYER)?;
    let pfu = env.kinds.by_code(kind_codes::SICK_PFU)?;
    for a in closed {
        // A continuation belongs to the case of its primary leave: its average and the employer's
        // days are those of the case.
        let marks = LeaveMarks::of_doc(env.ctx, &a.doc)?;
        let terms = sick_terms(
            env.ctx,
            &absences,
            (emp, &a.doc),
            ((a.from, a.to), &a.cause),
            marks,
        )?;
        let case = terms.case;
        // With less than a calendar month of employment before the insured case (п. 27 Порядку
        // № 1266), no benefit is computed: the accountant enters by hand the amount determined
        // outside the program.
        if inputs.under_a_month(case.start).is_some() {
            continue;
        }
        // While a month of the base period of the case is not accrued, the payroll of the sick
        // leave's month fails as the sick leave does. The document warns about an unknown month
        // before the start of accounting.
        let result = inputs.order_1266(env.ctx, case.start, a.short_tenure)?;
        let received = env.ctx.document(&a.doc)?.date;
        if let Some(text) = crate::payroll::documents::sick_leave::unaccrued_base_error(
            env.ctx, received, &result, false,
        )? {
            return Err(Error::business(text));
        }
        let avg = result.preliminary();
        // A self-isolation: the percent of the law regardless of the tenure (ч. 2 ст. 17 Закону
        // № 1105-XIV), as the sick leave computed it.
        let isolation = isolation_of(env, emp, &a.doc, &a.cause, a.from)?;
        // The band of the sick leave or of the card: the percentage of the scale on the first day.
        let percent = match &isolation {
            Some((p, _)) => p.value(),
            // Without its own percent: a category paid regardless of the tenure.
            None if a.percent.is_none() && full_pay(env.ctx, emp, a.from)? => {
                SickPercent::Full.pay_percent(env.ctx, a.from)?.value()
            }
            // A sick leave written before the percent became its own takes the percent of the card.
            None => match a.percent.or(emp.sick_percent) {
                Some(p) => crate::payroll::model::catalogs::accrual_kind::sick_pay_percent_of(
                    env.ctx,
                    kernel::Exact::new(p.value()),
                    a.from,
                )?
                .decimal(),
                // Any percent of no earnings is nothing.
                None if avg.daily.is_zero() => Percent::ZERO.value(),
                None => {
                    let d = env.ctx.document(&a.doc)?;
                    return Err(Error::business(format!(
                        "{} у лікарняному № {} від {} або в картці працівника: {}",
                        crate::payroll::documents::sick_leave::PERCENT_NEEDED,
                        d.number,
                        kernel::format_date_ua(d.date),
                        emp.name,
                    )));
                }
            },
        };
        // Only an illness, an injury and a self-isolation have employer's days (абз. 2 ч. 2 ст. 15
        // Закону № 1105-XIV): the first days of the case, less those the earlier leaves had (абз. 2
        // ч. 2 ст. 15: «перших п'яти днів тимчасової непрацездатності»).
        let employer_days = terms.employer_days;
        // The percentage comes from the sick leave, else from the employee's card.
        let percent_src = if !on {
            Source::Input
        } else if let Some((_, src)) = &isolation {
            src.clone()
        } else if a.percent.is_some() {
            let d = env.ctx.document(&a.doc)?;
            Source::document_field(DocRef::new(d.id, d.doc_type, d.number, d.date), "percent")
        } else {
            Source::catalog(EMPLOYEE, emp.id, "sickPayPercent")
        };
        // ч. 3 ст. 17 Закону № 1105-XIV: the benefit «в розрахунку на місяць» does not exceed the
        // maximum ESV base, as the sick leave computed it.
        let month_cap = crate::payroll::calc::average::benefit_month_cap(env.ctx, a.from)?;
        let mut employer_by_month: std::collections::BTreeMap<Period, Amount> =
            std::collections::BTreeMap::new();
        let mut parts = Vec::new();
        // Care for a sick child or a family member is paid for at most the number of days set by
        // law, and nobody pays the days after them (ч. 3, 4 ст. 15, until 2023 абз. 4 ч. 2 ст. 22
        // Закону № 1105-XIV; `sick_terms`).
        let Some(paid_to) = terms.paid_to else {
            continue;
        };
        let pfu_from = if employer_days > 0 {
            let employer_to = kernel::dates::add_days(a.from, employer_days - 1).min(paid_to);
            parts.push((employer.id, a.from, employer_to));
            employer_to + Days::new(1)
        } else {
            a.from
        };
        if pfu_from <= paid_to {
            parts.push((pfu.id, pfu_from, paid_to));
        }
        for (kind, part_from, part_to) in parts {
            let months = split_by_month(part_from, part_to);
            let ranges: Vec<(NaiveDate, NaiveDate)> =
                months.iter().map(|(_, f, t)| (*f, *t)).collect();
            for (i, (action, from, to)) in months.into_iter().enumerate() {
                let days = calendar_days(from, to);
                // From the unrounded daily average of Порядок № 1266: one product for all the paid
                // days of the payer, the last month the rest.
                let mut c = calc_of(on);
                let n = c.days("days", i64::from(days), || Source::calendar(from, to));
                let pc = c.percent("percent", percent, || percent_src.clone());
                let v = month_part_t(&mut c, &avg, &ranges, i, &n, &pc);
                // For a specialist of a Дія Сіті resident, the benefit for the Pension Fund's days
                // does not exceed the salary on which ESV was paid (ст. 17 ч. 3 Закону № 1105-XIV;
                // Порядок № 1266, п. 2 абз. 4). The employer's first days are not limited.
                let uncapped = v.amount();
                // The cap × the days of the Pension Fund of this month.
                let mut before_month = None;
                let v = if kind == pfu.id {
                    let v = avg.diia_capped_t(&mut c, v, &n);
                    before_month = Some(v.amount());
                    // The paid days cover the whole calendar month, as the sick leave computes it
                    // (the days after the limit of a care or of the year are paid by no one).
                    let whole = a.from <= action.first_day() && paid_to >= action.last_day();
                    match &month_cap {
                        Some(cap) if whole => {
                            // With no employer's days in the month, the Pension Fund's days take
                            // the whole cap.
                            let employer = match employer_by_month.get(&action) {
                                Some(e) => *e,
                                None => Amount::ZERO,
                            };
                            cap.apply_rest_t(&mut c, &v, employer)
                        }
                        Some(_) | None => v,
                    }
                } else {
                    *employer_by_month.entry(action).or_insert(Amount::ZERO) += v.amount();
                    v
                };
                // A capped row shows the daily cap, so its amount agrees with `base` × days. A row
                // that the monthly cap reduced shows its daily share to the kopeck (the row keeps
                // its amount: `topup` recomputes a row based on an average only when they
                // disagree).
                let base = match &avg.diia_cap {
                    _ if before_month.is_some_and(|b| v.amount() < b) => {
                        crate::payroll::domain::rules::average::daily_share(
                            v.amount(),
                            i64::from(days),
                            kernel::Percent::new(percent),
                        )
                    }
                    Some(cap) if v.amount() < uncapped => Amount::new(cap.value()),
                    Some(_) | None => avg.daily,
                };
                let cause = crate::payroll::documents::sick_leave::cause_label(&a.cause);
                if kind == employer.id {
                    c.note(|| {
                        Reason::new(r::SICK_EMPLOYER_DAYS)
                            .param("days", Value::days(employer_days))
                            .param("cause", Value::text(cause))
                    });
                } else if employer_days > 0 {
                    c.note(|| {
                        Reason::new(r::SICK_FUND_DAYS).param(
                            "days",
                            Value::days(i64::from(calendar_days(pfu_from, paid_to))),
                        )
                    });
                } else {
                    c.note(|| {
                        Reason::new(r::SICK_FUND_FROM_FIRST_DAY).param("cause", Value::text(cause))
                    });
                }
                if kind == pfu.id && paid_to < a.to {
                    c.note(|| {
                        care_days_limit_reason(
                            i64::from(calendar_days(a.from, paid_to)),
                            cause,
                            i64::from(calendar_days(paid_to + Days::new(1), a.to)),
                        )
                    });
                }
                let mut row = AccrualRow::new(emp.reference(), Ref::new(kind), action, v.amount());
                row.from = Some(from);
                row.to = Some(to);
                row.days = i64::from(days);
                row.base = Some(base);
                row.percent = Some(Percent::new(percent));
                row.source = Some(a.doc);
                row.note = format!(
                    "Лікарняний {} ({}–{}), {}%: {}",
                    a.number,
                    kernel::format_date_ua(a.from),
                    kernel::format_date_ua(a.to),
                    percent.normalize(),
                    avg.explain()
                );
                let mut traces: RowTraces = c
                    .finish(rule::SICK_PAY, &v)
                    .map(|t| ("amount", t))
                    .into_iter()
                    .collect();
                if on {
                    traces.extend(avg.shown_trace().map(|t| ("base", t)));
                    let mut d = Calc::on();
                    let n = d.days("days", i64::from(days), Source::calendar(from, to));
                    traces.extend(d.finish(rule::SICK_PAY, &n).map(|t| ("days", t)));
                    let mut d = Calc::on();
                    let pc = d.percent("percent", percent, percent_src.clone());
                    traces.extend(d.finish(rule::SICK_PAY, &pc).map(|t| ("percent", t)));
                }
                out.push((row, traces));
            }
        }
    }
    Ok(out)
}
