//! The workers of a month for the statistical forms: `engine::ports::Staffing::month_workers`
//! (№ 1-підприємництво розд. III гр. 1, розд. VI ряд. 600, 601). It gives every person of the
//! organization with the days, the full-time equivalent and the hours worked, by the rules of the
//! Інструкція зі статистики кількості працівників (наказ Держкомстату від 28.09.2005 № 286).
//!
//! * The staff (`MAIN`): the calendar days on the list, the same days as in the average number of
//!   staff of [`crate::hr::queries::headcount`] (a day off takes the number of the previous working
//!   day, п. 3.2.1; women on maternity and child care leave are not on the list, п. 3.2.2); a
//!   person with several main records counts once a day by any of them
//!   ([`crate::hr::queries::staff_days`]). The full-time equivalent (розд. 4, п. 4.2): the paid
//!   working days (those worked, paid vacations and time paid by the average, such as business
//!   trips) × the rate, divided by the working days of the month; the days of temporary disability
//!   and the leaves without pay are not paid time (п. 4.2.2). The hours worked are those of № 1-ПВ
//!   ряд. 1060 ([`crate::payroll::labour_facts`]: the codes of the timesheet П-5 with the business
//!   trips; Роз'яснення до № 1-підприємництво, розд. VII п. 2, XIII); a month before the start of
//!   the books has none, and there is no estimate by the calendar.
//! * An external combined job (`EXTERNAL_COMBO`, п. 3.3): the days of the employment as whole
//!   units, a day off with the number of the previous working day (п. 3.3 абз. 3: «Кількість
//!   працівників за вихідний або святковий і неробочий день ураховується на рівні робочого дня, що
//!   їм передував»: dismissed on Friday, still counted on Saturday and Sunday); the equivalent and
//!   the hours are computed as for the staff, by its paid time (п. 4.2).
//! * A civil-law contract (`GPH`) or a gig contract (`GIG`, a civil-law contract by п. 1 ч. 1 ст. 1
//!   Закону № 1667-IX): the days on which the contracts of the catalog «Договори ЦПХ» are in force,
//!   as whole units (п. 3.3); without a contract, the dates of the card. A day off takes the number
//!   of the previous working day (п. 3.3 абз. 1: «аналогічно» п. 3.2, п. 3.2.1 абз. 2; абз. 3),
//!   which may lie in the previous month: a contract until Friday is still counted on Saturday and
//!   Sunday, and one from Saturday is counted from Monday (the same as ряд. 7040 of № 1-ПВ). The
//!   equivalent is the calendar days in force divided by the days of the month (п. 4.4.2); the
//!   hours are the working days in force × 8 (the norm of the enterprise, Роз'яснення Держстату до
//!   № 1-підприємництво, розд. VII.2). A person who is on the staff of the same employer is not
//!   counted among the contracts on the days on the staff list (п. 2.6.2 абз. 2: «враховується в
//!   обліковій та середньообліковій кількості працівників один раз за місцем основної роботи та не
//!   враховується у кількості працюючих за цивільно-правовими договорами»), and a day off takes the
//!   staff list of the previous working day; the equivalent and the hours of the contract remain:
//!   the calendar days in force (п. 4.4.2).
//!
//! An internal combined job is the same person as the main record: it is not counted again.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use chrono::NaiveDate;
use engine::ports::{WorkerKind, WorkerMonth};
use engine::prelude::*;
use kernel::{DailyHours, Exact, WorkingDays};

use crate::domain::count::Tally;
use crate::hr::documents::time_sheet::Timesheets;
use crate::hr::model::calendar::days;
use crate::hr::model::catalogs::employee::{Employee, EmploymentType};
use crate::hr::queries::employment::{AbsenceKind, Timeline};
use crate::hr::queries::staff_days::{Card, ListRule, StaffRules};

/// The workers of `org` in the month `p`.
pub fn month_workers(ctx: &dyn PostingReads, org: &Id, p: Period) -> Result<Vec<WorkerMonth>> {
    let rules = StaffRules::load(ctx, org)?;
    let (absences, cal) = (rules.absences(), rules.calendar());
    let sheets = Timesheets::load(ctx, org, None)?;
    // A day off at the start of the month takes the previous working day, which may be in the
    // previous month, so the contracts and the staff list are known from that day.
    let since = rules.first_read_day(p);
    // The hours of the staff (those of № 1-ПВ ряд. 1060, `stat::hours::month_hours`) and the
    // contracts of «Договори ЦПХ».
    let facts = crate::payroll::labour_facts(ctx, org, p)?;
    let contracts = contract_days(&facts.contracts, since, p.last_day());
    let norm = cal.month_working(p);
    // The hours of a working day of the five-day week of the normal working time (ч. 1 ст. 50 КЗпП,
    // `hr.week_hours_normal`: 40 / 5 = 8).
    let day_hours = crate::hr::model::catalogs::work_schedule::five_day_hours(
        crate::hr::model::norms::keys::WEEK_HOURS_NORMAL.on(ctx, p.first_day())?,
    )
    .value();
    let hours_per_day = DailyHours::new(day_hours)
        .map_err(|e| Error::internal(format!("годин у робочому дні {day_hours}: {e}")))?;
    let mut out = Vec::new();
    let mut staff_persons: BTreeSet<String> = BTreeSet::new();
    let mut contract_persons: BTreeSet<(String, bool)> = BTreeSet::new();
    let records = Employee::list(ctx, org)?
        .into_iter()
        .map(|emp| Timeline::load(ctx, org, &emp).map(|tl| (emp, tl)))
        .collect::<Result<Vec<_>>>()?;
    // The days (from `since`) on which each person is on the staff list, that is, has an employed
    // main record (п. 2.6.2 абз. 2: not counted again among the civil-law contracts).
    let mut on_staff: HashMap<String, BTreeSet<NaiveDate>> = HashMap::new();
    for (emp, tl) in &records {
        if emp.is_main() {
            on_staff
                .entry(emp.person_key())
                .or_default()
                .extend(days(since, p.last_day()).filter(|d| tl.terms_on(*d).is_some()));
        }
    }
    // A month before the start of the books: the program has no records of the time worked.
    let before_start = engine::year_frame::YearFrame::of_date(ctx, org, p.last_day())?
        .accounting_start()
        .is_some_and(|start| p.last_day() < start);
    for record in &records {
        let (emp, tl) = record;
        match emp.employment {
            EmploymentType::Gph | EmploymentType::Gig => {
                let gig = emp.employment == EmploymentType::Gig;
                // The days in force from `since` to the end of the month.
                let in_force_since: BTreeSet<NaiveDate> = match contracts.get(&emp.id) {
                    Some(d) => d.clone(),
                    None => tl
                        .clip(since, p.last_day())
                        .into_iter()
                        .flat_map(|(from, to, _)| days(from, to))
                        .collect(),
                };
                let staff_days = on_staff.get(&emp.person_key());
                // п. 3.3 абз. 1, 3: a day off at the level of the previous working day; п. 2.6.2: a
                // day on which the person is on the staff list is not counted.
                let listed_days = rules
                    .non_staff_days(
                        p,
                        |w| in_force_since.contains(&w),
                        |w| staff_days.is_some_and(|s| s.contains(&w)),
                    )
                    .iter()
                    .tally();
                // The calendar days of the month in force (п. 4.4.2: for the equivalent and the
                // hours).
                let in_force: BTreeSet<NaiveDate> =
                    in_force_since.range(p.first_day()..).copied().collect();
                // A contract until the last Friday of the previous month: the weekend at the start
                // of the month is still counted, with no time worked.
                if (in_force.is_empty() && listed_days == 0)
                    || !contract_persons.insert((emp.person_key(), gig))
                {
                    continue;
                }
                let working = in_force
                    .iter()
                    .filter(|d| cal.is_working_day(**d))
                    .working_days();
                out.push(WorkerMonth {
                    employee: emp.id,
                    kind: WorkerKind::CivilContract,
                    gig,
                    listed_days,
                    fte: Exact::new(
                        Decimal::from(in_force.iter().tally()) / Decimal::from(p.days()),
                    ),
                    worked_hours: Exact::new((working * hours_per_day).value()),
                });
            }
            EmploymentType::InternalCombo => {}
            EmploymentType::Main | EmploymentType::ExternalCombo => {
                let external = emp.employment == EmploymentType::ExternalCombo;
                if !external && !staff_persons.insert(emp.person_key()) {
                    continue;
                }
                // The records of the worker: an external combined job on its own; for the staff,
                // all the main records of the person (a rehire on a new card).
                let mine: Vec<&(Employee, Timeline)> = if external {
                    vec![record]
                } else {
                    records
                        .iter()
                        .filter(|(e, _)| e.is_main() && e.person_key() == emp.person_key())
                        .collect()
                };
                let listed_days = if external {
                    // п. 3.3 абз. 3: a day off takes the number of the previous working day.
                    rules
                        .non_staff_days(p, |w| tl.terms_on(w).is_some(), |_| false)
                        .iter()
                        .tally()
                } else {
                    let cards: Vec<Card<'_>> = mine
                        .iter()
                        .map(|(e, t)| Card {
                            employee: &e.id,
                            timeline: t,
                        })
                        .collect();
                    rules
                        .staff_days(ListRule::Instruction286, &cards, p)
                        .iter()
                        .tally()
                };
                // The working days weighted by the rate of the terms (a free decimal: 0,5 of a
                // day).
                let (mut paid, mut worked) = (Decimal::ZERO, Decimal::ZERO);
                let mut employed = false;
                let wd = |n: u32| WorkingDays::new(i64::from(n));
                for (e, t) in &mine {
                    let segments = t.clip(p.first_day(), p.last_day());
                    employed |= !segments.is_empty();
                    let (paid_before, worked_before) = (paid, worked);
                    let mut trip_days = 0_i64;
                    for (from, to, terms) in &segments {
                        let working = cal.working(*from, *to);
                        let absent = wd(absences.absent_working_days(&e.id, *from, *to, cal));
                        let trip = wd(absences.working_days_of(&e.id, *from, *to, cal, |k| {
                            k == AbsenceKind::AveragePaid
                        }));
                        let vacation = wd(absences.working_days_of(&e.id, *from, *to, cal, |k| {
                            k == AbsenceKind::PaidVacation
                        }));
                        let worked_days = working - absent + trip;
                        let weighted = |d: WorkingDays| Decimal::from(d.get()) * terms.rate.value();
                        paid += weighted(worked_days + vacation);
                        worked += weighted(worked_days);
                        trip_days += trip.get();
                    }
                    // The timesheet replaces the computed days worked of the month. A business trip
                    // is worked time (Роз'яснення до № 1-підприємництво, розд. VII п. 2: «…період
                    // службових відряджень…»), whichever column of the timesheet holds it.
                    if let Some(days) = sheets.worked(&e.id, p) {
                        let rate = segments
                            .last()
                            // saturate: with no terms in force, the full rate (1) applies, the rate
                            // of a card without its own value
                            .map_or(Decimal::ONE, |(_, _, t)| t.rate.value());
                        let vacation_paid = (paid - paid_before) - (worked - worked_before);
                        worked = worked_before + Decimal::from(i64::from(days) + trip_days) * rate;
                        paid = paid_before + (worked - worked_before) + vacation_paid;
                    }
                }
                // Dismissed on the last Friday of the previous month: the weekend at the start of
                // the month is still counted (п. 3.2.1, 3.3), with no time worked.
                if !employed && listed_days == 0 {
                    continue;
                }
                // The hours: there is no estimate before the start of the books, and the form names
                // the months that the program has no records of. The staff's hours are those of
                // № 1-ПВ ряд. 1060 (one function, `month_hours`).
                let worked_hours = if before_start {
                    // No hours: the hours of nobody of the month.
                    facts.hours.worked(|_| false).value()
                } else if external {
                    worked * hours_per_day.value()
                } else {
                    let key = emp.person_key();
                    facts.hours.worked(|person| person == key).value()
                };
                out.push(WorkerMonth {
                    employee: emp.id,
                    kind: if external {
                        WorkerKind::ExternalCombined
                    } else {
                        WorkerKind::Staff
                    },
                    gig: false,
                    listed_days,
                    fte: if norm.is_zero() {
                        Exact::ZERO
                    } else {
                        Exact::new(paid / Decimal::from(norm.get()))
                    },
                    worked_hours: Exact::new(worked_hours),
                });
            }
        }
    }
    Ok(out)
}

/// The calendar days from `since` to `until` on which the contracts of «Договори ЦПХ» are in force,
/// by employee.
fn contract_days(
    contracts: &BTreeMap<Id, Vec<(NaiveDate, NaiveDate)>>,
    since: NaiveDate,
    until: NaiveDate,
) -> HashMap<Id, BTreeSet<NaiveDate>> {
    contracts
        .iter()
        .map(|(emp, spans)| {
            let set = spans
                .iter()
                .flat_map(|(from, to)| days((*from).max(since), (*to).min(until)))
                .collect();
            (*emp, set)
        })
        .collect()
}
