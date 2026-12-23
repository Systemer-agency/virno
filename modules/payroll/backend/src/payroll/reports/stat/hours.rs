//! Hours of the statistical forms by the codes of the timesheet П-5 (наказ Держкомстату від
//! 05.12.2008 № 489):
//!
//! * worked (1-ПВ ряд. 1060, 7010 гр. 3; Роз'яснення до 1-ПВ (місячна) розд. II п. 4: «фактично
//!   відпрацьованих … зокрема у вихідні …, святкові та неробочі дні, період службових відряджень,
//!   на надурочних роботах …, і тих, які працюють за сумісництвом на тому самому підприємстві … (у
//!   повному обсязі)»): Р, РС, РВ, НУ and the business trip ВД at the hours of the schedule; ВЧ and
//!   РН are «у тому числі» of the hours of Р and are not added twice;
//! * lost (1-ПВ (квартальна) розділ II): БЗ is leave without pay for the time of a stop of work
//!   (ряд. 4080), НД part time on the initiative of the employer (ряд. 4090), С strikes (ряд.
//!   4100); a day without hours takes the hours of the schedule.
//!
//! The source is the posted timesheet of the month (register `hr.worked_time`). A month without a
//! posted timesheet takes the cells that the timesheet would be filled with (the schedule and the
//! posted vacations, sick leaves and business trips: [`Planner`]).

use kernel::Hours;
use std::collections::BTreeMap;

use engine::prelude::*;
use kernel::OnDate;

use crate::hr::EmploymentType;
use crate::hr::Planner;
use crate::hr::{WORKED_TIME, WorkedTimeMove};
use crate::payroll::reports::stat::staff::StatList;

/// Codes of the worked time (П-5 01, 02, 05, 06, 07).
pub const WORKED: &[&str] = &["Р", "РС", "НУ", "РВ", "ВД"];

/// Codes of the lost time of section II of 1-ПВ (квартальна): (code, row).
pub const LOST: &[(&str, &str)] = &[("БЗ", "4080"), ("НД", "4090"), ("С", "4100")];

/// The hours worked by the staff: the single value of № 1-ПВ ряд. 1060 (7010 гр. 3) and of the
/// staff part of № 1-підприємництво ряд. 601 (Роз'яснення до № 1-підприємництво, розд. XIII:
/// «розд. 6 ряд. 601 ≥ ∑ ряд. 1060 гр. 1 ф. № 1-ПВ (місячна) за 12 міс.»; розд. VII п. 2: business
/// trips are worked time). Only [`MonthHours::worked`] creates it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
#[repr(transparent)]
pub struct WorkedHours(Decimal);

impl WorkedHours {
    pub fn value(self) -> Decimal {
        self.0
    }
}

/// Hours of a month by person and code (staff records only: main and internal combined jobs).
#[derive(Debug, Clone, Default)]
pub struct MonthHours {
    /// `(person, code)` → hours.
    pub by_person: BTreeMap<(String, String), Decimal>,
    /// The hours come from a posted timesheet (otherwise from the schedule).
    pub from_timesheet: bool,
}

impl MonthHours {
    /// Worked hours of the persons that pass `filter`.
    pub fn worked(&self, filter: impl Fn(&str) -> bool) -> WorkedHours {
        WorkedHours(
            self.by_person
                .iter()
                .filter(|((p, c), _)| WORKED.contains(&c.as_str()) && filter(p))
                .map(|(_, h)| *h)
                .sum(),
        )
    }

    /// The hours of a code and the number of persons with them.
    pub fn of_code(&self, code: &str) -> (Decimal, usize) {
        let mut persons = std::collections::BTreeSet::new();
        let h = self
            .by_person
            .iter()
            .filter(|((_, c), v)| c == code && v.is_sign_positive() && !v.is_zero())
            .map(|((p, _), v)| {
                persons.insert(p.clone());
                *v
            })
            .sum();
        (h, persons.len())
    }
}

/// The hours of the staff of a month.
pub fn month_hours(
    ctx: &dyn PostingReads,
    org: &Id,
    list: &StatList,
    p: Period,
) -> Result<MonthHours> {
    let planner = Planner::load(ctx, org, p)?;
    let staff = |emp: &Id| {
        list.records.iter().find(|r| {
            &r.emp.id == emp
                && matches!(
                    r.emp.employment,
                    EmploymentType::Main | EmploymentType::InternalCombo
                )
        })
    };
    let movements = ctx.movements(
        &MovementQuery::new(WORKED_TIME, *org)
            .after(MomentBound::end_of_day(p.prev().last_day()))
            .through(MomentBound::end_of_day(p.last_day())),
    )?;
    let mut out = MonthHours {
        from_timesheet: !movements.is_empty(),
        ..Default::default()
    };
    let mut add = |emp: &Id, code: &str, d: chrono::NaiveDate, hours: Decimal| {
        let Some(r) = staff(emp) else {
            return;
        };
        let counted = WORKED.contains(&code) || LOST.iter().any(|(c, _)| *c == code);
        if !counted || (!list.person_in_average(&r.person, d) && WORKED.contains(&code)) {
            return;
        }
        let hours = if hours > Decimal::ZERO {
            hours
        } else {
            // A business trip or a lost day takes the hours of the schedule, rounded to 0,01 hour
            // by the even digit of the forms on labour (Інструкція № 286, додаток, п. 3).
            let rate =
                r.tl.terms_on(d)
                    .map(OnDate::into_value)
                    // saturate: a report or a read method shows a missing value as empty (0 /
                    // blank); it writes nothing to the books
                    .map_or(Decimal::ONE, |t| t.rate.value());
            crate::payroll::reports::stat::even_digit(
                kernel::Exact::new(
                    planner
                        .schedules()
                        .day(planner.cal(), &r.emp, &r.tl, d)
                        .hours
                        .value()
                        * rate,
                ),
                2,
            )
            .decimal()
        };
        *out.by_person
            .entry((r.person.clone(), code.to_string()))
            .or_insert(Decimal::ZERO) += hours;
    };
    if movements.is_empty() {
        let emps = planner.employees(p, None)?;
        for c in planner.month(p, &emps) {
            add(
                &c.employee,
                &c.code,
                c.date,
                // saturate: a report or a read method shows a missing value as empty (0 /
                // blank); it writes nothing to the books
                (c.hours.unwrap_or(Hours::new(Decimal::ZERO))).value(),
            );
        }
    } else {
        for m in movements {
            let w = WorkedTimeMove::F;
            let (Some(emp), Some(code)) = (m.row.ref_id(w.employee)?, m.row.dim(w.code.name()))
            else {
                continue;
            };
            let sign = if m.sign < 0 {
                -Decimal::ONE
            } else {
                Decimal::ONE
            };
            let hours = m.row.qty(WorkedTimeMove::F.hours.name())?.decimal() * sign;
            let code = code.to_string();
            add(&emp, &code, m.moment.date, hours);
        }
    }
    Ok(out)
}
