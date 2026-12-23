//! Report `hr.vacation_schedule_progress` «Виконання графіка відпусток»: the plan of
//! the vacation schedule against the posted vacations.

use chrono::{Datelike, NaiveDate};
use engine::prelude::*;
use engine::report::ColumnKey;
use engine::typed::{FieldSet, Ref, ReportParams, ReportRowValues};
use kernel::{Days, Year};

use crate::domain::text::fmt_date;
use crate::hr::documents::vacation_schedule;
use crate::hr::reports::common::{OrgParams, name, read_params};
use crate::hr::reports::hr_personnel_history;
use crate::model::settings::VACATION_SCHEDULE_MATCH_DAYS;

/// The parameters of «Виконання графіка відпусток»: the year of the schedule and the date.
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub struct VacationScheduleProgressParams {
    #[field(flatten)]
    pub org: OrgParams,
    #[field(label = "Рік", ctor = int, plain)]
    pub year: Year,
    #[field(label = "На дату")]
    pub date: NaiveDate,
}

/// The state of a schedule row compared with the posted vacations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum State {
    Ok,
    Moved,
    NoticeOverdue,
    NotTaken,
    Planned,
}

impl State {
    fn code(self) -> &'static str {
        match self {
            State::Ok => "ok",
            State::Moved => "moved",
            State::NoticeOverdue => "notice_overdue",
            State::NotTaken => "not_taken",
            State::Planned => "planned",
        }
    }

    /// The color of the word: red for an overdue notice, orange for a vacation not taken.
    fn tone(self) -> Option<engine::Severity> {
        match self {
            State::NoticeOverdue => Some(engine::Severity::Error),
            State::NotTaken => Some(engine::Severity::Warning),
            State::Ok | State::Moved | State::Planned => None,
        }
    }

    fn label(self) -> &'static str {
        match self {
            State::Ok => "за графіком",
            State::Moved => "перенесено",
            State::NoticeOverdue => "повідомлення прострочено",
            State::NotTaken => "не використано",
            State::Planned => "заплановано",
        }
    }
}

/// A row of the report: a row of the posted schedule with the vacation taken.
#[derive(engine::typed::ReportRow, Debug, Clone, PartialEq)]
pub struct VacationProgressRow {
    #[column(label = "Працівник")]
    pub name: String,
    #[column(label = "За графіком з")]
    pub planned_start: NaiveDate,
    #[column(label = "Днів")]
    pub days: Days,
    #[column(label = "Повідомити до")]
    pub notify_by: NaiveDate,
    #[column(label = "Повідомлено")]
    pub notified_on: Option<NaiveDate>,
    #[column(label = "Документ")]
    pub fact_doc: Option<String>,
    #[column(label = "Фактично з")]
    pub fact_start: Option<NaiveDate>,
    #[column(label = "Фактично днів")]
    pub fact_days: Option<Days>,
    /// The days between the planned and the actual start.
    #[column(label = "Відхилення, днів")]
    pub deviation: Option<i64>,
    /// The state in words; its code is the cell `state` without a column.
    #[column(label = "Стан")]
    pub state_label: String,
}

/// A row of the posted schedule of a year with the vacation taken for it and its state on a date.
pub(crate) struct Progress {
    pub row: vacation_schedule::PlanRow,
    pub fact: Option<crate::hr::queries::employment::Absence>,
    pub state: State,
}

/// Compares the rows of the posted schedule of `year` with the posted vacations on `date`. The
/// report and the «Відпустки за графіком» signal of «Кадри» read the same states.
pub(crate) fn progress(
    ctx: &ReadCtx<'_>,
    org: &Id,
    year: i32,
    date: NaiveDate,
) -> Result<Vec<Progress>> {
    let plan = vacation_schedule::posted_rows(ctx, org, year)?;
    // The vacations of the year only, by the key of their ends: a vacation of the year (its start
    // in the year) overlaps the year.
    let jan1 = chrono::NaiveDate::from_ymd_opt(year, 1, 1)
        .ok_or_else(|| Error::business(format!("Рік {year} поза межами дат")))?;
    let absences = crate::hr::queries::employment::Absences::load_window(
        ctx,
        org,
        jan1,
        Some(kernel::dates::last_day_of_year(jan1)),
    )?;
    let tolerance = VACATION_SCHEDULE_MATCH_DAYS.get(ctx)?.get();
    let mut out = Vec::new();
    for r in plan {
        let fact = absences
            .of(&r.employee)
            .filter(|a| a.kind == crate::hr::queries::employment::AbsenceKind::PaidVacation)
            .filter(|a| a.from.year() == year)
            .filter(|a| {
                a.from <= kernel::dates::add_days(r.end, tolerance)
                    && kernel::dates::add_days(a.to, tolerance) >= r.start
            })
            .min_by_key(|a| (a.from - r.start).num_days().abs())
            .cloned();
        let state = match (&fact, r.notified_on) {
            (Some(a), _) if a.from == r.start => State::Ok,
            (Some(_), _) => State::Moved,
            (None, None) if date > r.notify_by && date < r.start => State::NoticeOverdue,
            (None, _) if date > r.end => State::NotTaken,
            (None, _) => State::Planned,
        };
        let state = if state == State::Planned && r.notified_on.is_none() && date > r.notify_by {
            State::NoticeOverdue
        } else {
            state
        };
        out.push(Progress {
            row: r,
            fact,
            state,
        });
    }
    Ok(out)
}

/// The state code (`ok`, `moved`, `notice_overdue`, `not_taken`, `planned`): a cell without a
/// column, for the cases and the API; the «Стан» column says it in words.
const STATE: ColumnKey<String> = ColumnKey::flow("state");
/// The number of rows with an overdue notice: a total without a column.
const NOTICE_OVERDUE: ColumnKey<i64> = ColumnKey::flow("noticeOverdue");

/// `hr.vacation_schedule_progress` «Виконання графіка відпусток».
pub struct VacationScheduleProgress;

impl Report for VacationScheduleProgress {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of(
            "hr.vacation_schedule_progress",
            "Виконання графіка відпусток",
        )
        .params(VacationScheduleProgressParams::field_metas())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p: VacationScheduleProgressParams = read_params(params)?;
        let (org, date, year) = (p.org.id(), p.date, p.year.get());
        let mut result = ReportResult::new(
            "Виконання графіка відпусток",
            format!("{year} рік, на {}", fmt_date(date)),
            VacationProgressRow::columns(),
        );
        let mut overdue = 0i64;
        for Progress {
            row: r,
            fact,
            state,
        } in progress(ctx, &org, year, date)?
        {
            let fact = fact.as_ref();
            if state == State::NoticeOverdue {
                overdue += 1;
            }
            let cells = VacationProgressRow {
                name: name(ctx, Some(r.employee)),
                planned_start: r.start,
                days: Days::new(r.days),
                notify_by: r.notify_by,
                notified_on: r.notified_on,
                fact_doc: fact.map(|a| a.number.clone()),
                fact_start: fact.map(|a| a.from),
                fact_days: fact.map(|a| {
                    Days::new(i64::from(crate::hr::model::calendar::calendar_days(
                        a.from, a.to,
                    )))
                }),
                deviation: fact.map(|a| (a.from - r.start).num_days()),
                state_label: state.label().to_string(),
            };
            // The employee's name drills down to the employee («Кадрова історія», as in the other
            // reports of the area), never to the schedule of all employees (the rule for reports);
            // the planned date drills down to the schedule.
            let mut row = ReportRow::of(0, &cells)
                .put(&STATE, &state.code().to_string())
                .drill(
                    VacationProgressRow::F.name,
                    hr_personnel_history::drill(org, Ref::new(r.employee)),
                )
                .drill(VacationProgressRow::F.planned_start, Drill::document(r.doc));
            if let Some(a) = fact {
                row = row.drill(VacationProgressRow::F.fact_doc, Drill::document(a.doc));
            }
            if let Some(t) = state.tone() {
                row = row.tone(VacationProgressRow::F.state_label.name(), t);
            }
            result.rows.push(row);
        }
        result.totals = ReportRow::new(0).put(&NOTICE_OVERDUE, &overdue).cells;
        Ok(result)
    }
}
