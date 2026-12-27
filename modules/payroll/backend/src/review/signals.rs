//! The signals «Потребує уваги» of «Кадри» and «Зарплата» (plan «Робоче місце ділянки», §10): the
//! counts of the reports the area already has, with no rule of the books of their own.
//!
//! * **«Повідомлення до ТЦК»** — the hires, dismissals, transfers and changes of the data of
//!   persons on the military registration without a posted notice, with the last day of the notice
//!   (п. 34 Порядку № 1487: seven days of the order, the changes — monthly by the 5th), the same
//!   rows as the report «Контроль військового обліку». Overdue — an error, within the horizon of
//!   the panel — a warning.
//! * **«Відпустки за графіком»** — the rows of the posted schedule of the year (and of the next one
//!   whose notice is due — a vacation of early January is notified in December): the notice is due
//!   within the horizon (ст. 10 Закону «Про відпустки»: not later than two weeks before the start —
//!   a warning), overdue (an error), the vacation not taken by its end (the work of the area); the
//!   same states as the report «Виконання графіка відпусток».
//! * **«Дія Сіті: відповідність вимогам»** (Зп-4) — the months of the year up to the previous one
//!   the requirements apply to (preferential, not of Дефенс Сіті) whose check is not made, is
//!   outdated or found a requirement not met (п. 2, 3 ч. 1 ст. 5 Закону № 1667-IX) — the last until
//!   the deadline of the tax calculation of the month, when the surcharges are due (пп. 170.14¹.5
//!   ПКУ); a warning, not an error; a resident of Дія Сіті only.
//!
//! No name of an employee and no amount of a person on a tile: the number, the nearest date, and
//! the report where the rights hold.

use chrono::Datelike;
use engine::Severity;
use engine::access::{Perm, ProcAction};
use engine::calendar::{FilingPeriod, NormCalendar};
use engine::platform::api::target::Target;
use engine::prelude::*;
use engine::review::{ReviewCtx, SignalMeta, SignalScope, SignalSource, SignalValue};
use engine::sections::Section;

use crate::domain::text::fmt_date;
use crate::hr::reports::hr_vacation_schedule_progress::{State, progress};
use crate::payroll::registers::diia_city_compliance::COMPLIANCE;

/// The code of «Повідомлення до ТЦК».
pub const TCK_NOTICES: &str = "hr.tck_notices";
/// The code of «Відпустки за графіком».
pub const VACATION_SCHEDULE: &str = "hr.vacation_schedule";
/// The code of «Дія Сіті: відповідність вимогам».
pub const DIIA_CITY_COMPLIANCE: &str = "payroll.diia_city_compliance";

const MILITARY_CONTROL: &str = "hr.military_control";
const VACATION_PROGRESS: &str = "hr.vacation_schedule_progress";
const COMPLIANCE_SCREEN: &str = "payroll.diiaCityCompliance";

const MILITARY_SUBJECTS: &[Perm] = &[Perm::report(MILITARY_CONTROL)];
const VACATION_SUBJECTS: &[Perm] = &[Perm::report(VACATION_PROGRESS)];
const COMPLIANCE_SUBJECTS: &[Perm] = &[Perm::processor(COMPLIANCE_SCREEN, ProcAction::View)];

/// A report of the area generated with `params` (the organization is the client's): the tile and
/// the report read the same rows on the same day, so the report shows the tile's number (a form
/// that has not been generated would show nothing to compare with).
pub(super) fn report(code: &str, params: &[(&str, Value)]) -> Target {
    Target::Report {
        code: code.to_string(),
        params: Some(
            params
                .iter()
                .map(|(k, v)| ((*k).to_string(), v.clone()))
                .collect(),
        ),
        run: true,
    }
}

/// «Прострочено — 1, найдавніший строк — 13.03.2026» / «Найближчий строк — 18.12.2026»: the wording
/// of the core's deadline groups.
fn deadlines_text(overdue: u32, oldest_overdue: Option<Date>, nearest: Option<Date>) -> String {
    match (overdue, oldest_overdue, nearest) {
        (n, Some(d), _) if n > 0 => {
            format!("Прострочено — {n}, найдавніший строк — {}", fmt_date(d))
        }
        (_, _, Some(d)) => format!("Найближчий строк — {}", fmt_date(d)),
        _ => String::new(),
    }
}

/// «Повідомлення до ТЦК».
struct TckNotices;

impl SignalSource for TckNotices {
    fn meta(&self) -> SignalMeta {
        SignalMeta::new(
            TCK_NOTICES,
            "Повідомлення до ТЦК",
            "Прийняття, звільнення, переведення й зміни облікових даних призовників, \
             військовозобов'язаних і резервістів, про які ще не подано повідомлення до ТЦК, зі строком, що минув або настане в горизонті \
             панелі: сім днів з дня наказу, зміни даних — щомісяця до 5 числа (Порядок № 1487 \
             п. 34)",
            MILITARY_SUBJECTS,
        )
        .task("Повідомити ТЦК")
        .place(Section::Hr, 30)
        .today()
    }

    fn count(&self, ctx: &ReviewCtx<'_>, scope: &SignalScope) -> Result<SignalValue> {
        let read = ctx.read();
        let horizon = kernel::dates::add_days(scope.today, scope.horizon_days);
        let mut due: Vec<Date> =
            crate::hr::documents::tck_notice::pending_marked(&read, &scope.org)?
                .into_iter()
                .filter_map(|p| p.deadline)
                .filter(|d| *d <= horizon)
                .collect();
        due.sort();
        // saturate: a line count is shown as is; it cannot exceed u32::MAX
        let count = u32::try_from(due.len()).unwrap_or(u32::MAX);
        let overdue: Vec<Date> = due.iter().copied().filter(|d| *d < scope.today).collect();
        let nearest = due.iter().copied().find(|d| *d >= scope.today);
        // saturate: a line count is shown as is; it cannot exceed u32::MAX
        let n_overdue = u32::try_from(overdue.len()).unwrap_or(u32::MAX);
        let severity = if n_overdue > 0 {
            Severity::Error
        } else {
            Severity::Warning
        };
        let mut v = SignalValue::new(
            count,
            deadlines_text(n_overdue, overdue.first().copied(), nearest),
            severity,
            report(
                MILITARY_CONTROL,
                &[("date", Value::from(scope.today.to_string()))],
            ),
        );
        if let Some(d) = overdue.first().copied().or(nearest) {
            v = v.date(d);
        }
        if count > 0 {
            v = v.overdue(n_overdue);
        }
        Ok(v)
    }
}

/// «Відпустки за графіком».
struct VacationSchedule;

impl SignalSource for VacationSchedule {
    fn meta(&self) -> SignalMeta {
        SignalMeta::new(
            VACATION_SCHEDULE,
            "Відпустки за графіком",
            "Рядки графіка відпусток цього року — і наступного, якщо строк повідомлення вже \
             настає: працівника треба письмово повідомити про початок відпустки не пізніш як за два \
             тижні — строк минув або настане в горизонті панелі (ст. 10 Закону «Про відпустки»); \
             відпустку за графіком не надано, а її строк минув",
            VACATION_SUBJECTS,
        )
        .task("Повідомити працівників про відпустки")
        .place(Section::Hr, 40)
        .today()
    }

    fn count(&self, ctx: &ReviewCtx<'_>, scope: &SignalScope) -> Result<SignalValue> {
        let read = ctx.read();
        let today = scope.today;
        let horizon = kernel::dates::add_days(today, scope.horizon_days);
        // Keeps the notice dates with the year of their schedule: the report the tile opens is for
        // the year of the date shown.
        let (mut late, mut notify, mut not_taken) = (Vec::new(), Vec::new(), 0u32);
        // Takes the schedule of the year and of the next one, because a vacation in the first days
        // of January is notified in December; from the next year only the notices that are due,
        // since the rest is not today's work.
        for year in [today.year(), today.year() + 1] {
            for p in progress(&read, &scope.org, year, today)? {
                match p.state {
                    State::NoticeOverdue => late.push((p.row.notify_by, year)),
                    State::NotTaken => not_taken += 1,
                    State::Planned
                        if p.row.notified_on.is_none()
                            && p.row.notify_by >= today
                            && p.row.notify_by <= horizon =>
                    {
                        notify.push((p.row.notify_by, year));
                    }
                    State::Ok | State::Moved | State::Planned => {}
                }
            }
        }
        late.sort();
        notify.sort();
        // saturate: a line count is shown as is; it cannot exceed u32::MAX
        let n_late = u32::try_from(late.len()).unwrap_or(u32::MAX);
        // saturate: a line count is shown as is; it cannot exceed u32::MAX
        let n_notify = u32::try_from(notify.len()).unwrap_or(u32::MAX);
        let count = n_late + n_notify + not_taken;
        let mut parts = Vec::new();
        if let Some((d, _)) = late.first() {
            parts.push(format!(
                "повідомлення прострочено — {n_late}, найдавніший строк — {}",
                fmt_date(*d)
            ));
        }
        if let Some((d, _)) = notify.first() {
            parts.push(format!("повідомити до {} — {n_notify}", fmt_date(*d)));
        }
        if not_taken > 0 {
            parts.push(format!("не використано — {not_taken}"));
        }
        let text = parts.join("; ");
        let text = match text.chars().next() {
            Some(c) => c.to_uppercase().chain(text.chars().skip(1)).collect(),
            None => text,
        };
        let severity = if n_late > 0 {
            Severity::Error
        } else if n_notify > 0 {
            Severity::Warning
        } else {
            Severity::Info
        };
        let shown = late.first().or(notify.first()).copied();
        let year = match shown {
            Some((_, y)) => y,
            None => today.year(),
        };
        let mut v = SignalValue::new(
            count,
            text,
            severity,
            report(
                VACATION_PROGRESS,
                &[
                    ("year", Value::from(year)),
                    ("date", Value::from(today.to_string())),
                ],
            ),
        );
        if let Some((d, _)) = shown {
            v = v.date(d);
        }
        if n_late > 0 {
            v = v.overdue(n_late);
        }
        Ok(v)
    }
}

/// «Дія Сіті: відповідність вимогам» (Зп-4).
struct DiiaCityCompliance;

/// The month has no preferential accrual and no payout of the specialists: the closing step
/// `payroll.diia_city_check` skips it, so a closed month without a record is not a gap.
fn nothing_to_check(read: &ReadCtx<'_>, org: &Id, p: Period) -> Result<bool> {
    let c = crate::payroll::queries::diia::compliance::month_compliance(read, org, p)?;
    Ok(c.persons.is_empty() && c.paid.is_empty())
}

impl SignalSource for DiiaCityCompliance {
    fn meta(&self) -> SignalMeta {
        SignalMeta::new(
            DIIA_CITY_COMPLIANCE,
            "Дія Сіті: відповідність вимогам",
            "Місяці резидентства цього року до попереднього включно, для яких діють вимоги п. 2, \
             3 ч. 1 ст. 5 Закону № 1667-IX (з місяця після набуття статусу, крім місяців резидента \
             Дефенс Сіті): перевірку не виконано (місяць не закрито або закрито без перевірки), \
             її результат застарів після змін документів або вимогу не виконано — тоді \
             донараховані ПДФО і ЄСВ сплачують до подання податкового розрахунку за місяць (ПКУ \
             пп. 170.14-1.5), і місяць видно до граничного строку розрахунку",
            COMPLIANCE_SUBJECTS,
        )
        .task("Перевірити вимоги Дія Сіті")
        .place(Section::Payroll, 50)
        .visible(Visibility::flag(engine::ProfileFlag::DiiaCityResident))
        .today()
        .heavy()
    }

    fn count(&self, ctx: &ReviewCtx<'_>, scope: &SignalScope) -> Result<SignalValue> {
        let read = ctx.read();
        let last = Period::of(scope.today).prev();
        let mut first = last.year_start();
        if let Some(start) = engine::closing::accounting_start(&read, &scope.org)? {
            first = first.max(Period::of(start));
        }
        let closed = engine::closing::recorded_closed_months(&read, &scope.org)?;
        let cal = NormCalendar::load(&read)?;
        // Months with a requirement not met, with the last day of the month's tax calculation: the
        // surcharges are paid before it is filed (пп. 170.14¹.5, 49.18.1, п. 49.20 ПКУ).
        let (mut unchecked, mut outdated, mut failed) = (Vec::new(), Vec::new(), Vec::new());
        let mut p = first;
        while p <= last {
            // The requirements apply to a month that is preferential (from the month after the
            // status was acquired, ст. 5 ч. 1 п. 2, 3 Закону № 1667-IX) and not of a resident of
            // Дефенс Сіті (Закон № 4577-IX): the months the closing step checks.
            let regime = crate::payroll::queries::diia::month_regime(&read, &scope.org, p)?
                .filter(|r| r.preferential && !r.defence_city);
            let Some(regime) = regime else {
                p = p.next();
                continue;
            };
            let record = read
                .slice_last(COMPLIANCE, Some(&scope.org), p.first_day(), &[])?
                .filter(|r| r.period == p.first_day())
                .map(|r| r.value);
            match record {
                // A closed month without a record is skipped only on the step's own condition:
                // nothing to check, with no preferential accrual and no payout
                // (`payroll.diia_city_check`); a month closed without the euro rate in the
                // transition period stays unchecked.
                None if closed.contains(&p) && nothing_to_check(&read, &scope.org, p)? => {}
                None => unchecked.push(p),
                Some(_) => {
                    // A surcharge is due when п. 2, 3 ч. 1 ст. 5 are not met (a manual record too)
                    // or the month is marked with the tax debt (the ESV).
                    let result = crate::payroll::queries::diia::compliance::stored_result(
                        &read,
                        &scope.org,
                        p,
                        regime.transition.within(),
                    )?;
                    let due = result.is_some_and(|r| !r.esv_minimum);
                    let pdfo = result.is_some_and(|r| !r.compliant);
                    if crate::payroll::queries::diia::compliance::computed_outdated(
                        &read, &scope.org, p,
                    )? {
                        outdated.push(p);
                    } else if due {
                        let due = cal.next_working_day(
                            cal.filing_deadline(FilingPeriod::Month, p.last_day())?,
                        );
                        // After the day the fact cannot be changed: off the tile.
                        if due >= scope.today {
                            failed.push((p, due, pdfo));
                        }
                    }
                }
            }
            p = p.next();
        }
        let months = |ps: &[Period]| {
            ps.iter()
                .map(|p| p.label_ua())
                .collect::<Vec<_>>()
                .join(", ")
        };
        let nearest_due = failed.iter().map(|(_, d, _)| *d).min();
        let failed_months: Vec<Period> = failed.iter().map(|(p, _, _)| *p).collect();
        // A month with the tax debt only owes the ESV.
        let taxes = if failed.iter().any(|(_, _, pdfo)| *pdfo) {
            "ПДФО і ЄСВ"
        } else {
            "ЄСВ"
        };
        let mut parts = Vec::new();
        if let Some(due) = nearest_due {
            parts.push(format!(
                "вимоги не виконано: {} — донараховані {taxes} сплатіть до подання податкового \
                 розрахунку, до {}",
                months(&failed_months),
                fmt_date(due)
            ));
        }
        if !outdated.is_empty() {
            parts.push(format!("перезакрийте: {}", months(&outdated)));
        }
        if !unchecked.is_empty() {
            parts.push(format!("не перевірено: {}", months(&unchecked)));
        }
        let text = parts.join("; ");
        let text = match text.chars().next() {
            Some(c) => c.to_uppercase().chain(text.chars().skip(1)).collect(),
            None => text,
        };
        let count =
            // saturate: a line count is shown as is; it cannot exceed u32::MAX
            u32::try_from(failed.len() + outdated.len() + unchecked.len()).unwrap_or(u32::MAX);
        let mut v = SignalValue::new(
            count,
            text,
            Severity::Warning,
            // The screen shows the twelve months of a year: of the oldest month of the tile, not of
            // the working period.
            Target::Processor {
                code: COMPLIANCE_SCREEN.to_string(),
                period: failed_months
                    .iter()
                    .chain(&outdated)
                    .chain(&unchecked)
                    .min()
                    .copied(),
            },
        );
        if let Some(d) = nearest_due.or(outdated
            .first()
            .or(unchecked.first())
            .map(|p| p.first_day()))
        {
            v = v.date(d);
        }
        Ok(v)
    }
}

/// The text with its first letter upper-case: the parts of a text are joined lower-case.
pub(super) fn capitalized(text: String) -> String {
    match text.chars().next() {
        Some(c) => c.to_uppercase().chain(text.chars().skip(1)).collect(),
        None => text,
    }
}

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.signals(TckNotices);
    m.signals(VacationSchedule);
    m.signals(DiiaCityCompliance);
}
