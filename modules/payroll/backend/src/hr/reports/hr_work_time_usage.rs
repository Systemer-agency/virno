//! Report `hr.work_time_usage` «Використання робочого часу» by the posted timesheets
//! with the cells of days and codes.

use chrono::NaiveDate;
use engine::kinds::Division;
use engine::prelude::*;
use engine::typed::{FieldSet, Ref, ReportParams, ReportRowValues};
use kernel::Hours;
use kernel::WorkingDays;

use crate::domain::text::fmt_date;
use crate::hr::documents::time_sheet::cells;
use crate::hr::model::catalogs::employee::Employee;
use crate::hr::queries::employment::Timeline;
use crate::hr::reports::common::{OrgParams, dec_cell, read_params};

/// The parameters of «Використання робочого часу».
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub struct WorkTimeUsageParams {
    #[field(flatten)]
    pub org: OrgParams,
    #[field(label = "З")]
    pub from: NaiveDate,
    #[field(label = "По")]
    pub to: NaiveDate,
    #[field(label = "Підрозділ")]
    pub division: Option<Ref<Division>>,
}

/// A row of the report: an employee with the norm and the time of the posted timesheets. The
/// hours are decimals written without trailing zeros («7.5»).
#[derive(engine::typed::ReportRow, Debug, Clone, PartialEq)]
pub struct WorkTimeUsageRow {
    #[column(label = "Працівник")]
    pub name: String,
    #[column(label = "Норма, днів")]
    pub norm_days: WorkingDays,
    #[column(label = "Норма, годин", kind = "decimal")]
    pub norm_hours: String,
    #[column(label = "Відпрацьовано днів")]
    pub worked_days: WorkingDays,
    #[column(label = "Відпрацьовано годин", kind = "decimal")]
    pub worked_hours: String,
    #[column(label = "ВЧ", kind = "decimal")]
    pub evening_hours: String,
    #[column(label = "РН", kind = "decimal")]
    pub night_hours: String,
    #[column(label = "НУ", kind = "decimal")]
    pub overtime_hours: String,
    #[column(label = "РВ", kind = "decimal")]
    pub weekend_hours: String,
    #[column(label = "Неявки, днів")]
    pub absence_days: i64,
    #[column(label = "Неявки за кодами")]
    pub absences: String,
    #[column(label = "Використання, %", kind = "decimal")]
    pub usage_percent: String,
}

/// `hr.work_time_usage` «Використання робочого часу» by the posted v2 timesheets.
pub struct WorkTimeUsage;

impl Report for WorkTimeUsage {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of("hr.work_time_usage", "Використання робочого часу")
            .params(WorkTimeUsageParams::field_metas())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p: WorkTimeUsageParams = read_params(params)?;
        let (org, from, to) = (p.org.id(), p.from, p.to);
        let division = p.division.map(|r| r.id());
        let mut result = ReportResult::new(
            "Використання робочого часу",
            format!(
                "з {} по {} (за проведеними табелями)",
                fmt_date(from),
                fmt_date(to)
            ),
            WorkTimeUsageRow::columns(),
        );
        let docs = ctx.all_documents(&DocFilter {
            org: Some(org),
            types: Some(vec![crate::hr::documents::time_sheet::TIMESHEET_DOC.into()]),
            status: Some(DocStatus::Posted),
            include_deleted: Some(false),
            ascending: true,
            ..Default::default()
        })?;
        let mut cells: Vec<cells::Cell> = Vec::new();
        for d in docs.iter().filter(|d| cells::is_v2(d)) {
            cells.extend(
                cells::effective_cells(ctx, d)?
                    .into_iter()
                    .filter(|c| c.date >= from && c.date <= to),
            );
        }
        let mut emps: Vec<Id> = cells.iter().map(|c| c.employee).collect();
        emps.sort();
        emps.dedup();
        let cal = crate::hr::model::calendar::Calendar::load(ctx)?;
        let schedules = crate::hr::model::catalogs::work_schedule::Schedules::load(ctx, &org)?;
        let mut rows = Vec::new();
        let mut emps: Vec<(Id, Employee)> = emps
            .into_iter()
            .map(|id| Ok((id, Employee::load(ctx, &id)?)))
            .collect::<Result<_>>()?;
        emps.sort_by_cached_key(|(id, e)| (engine::catalog::uk_sort_key(&e.name), *id));
        for (id, emp) in emps {
            let tl = Timeline::load(ctx, &org, &emp)?;
            if division.is_some()
                && tl
                    // saturate: a report or a read method shows a missing value as empty (0 /
                    // blank); it writes nothing to the books
                    .terms_on(to.min(tl.employment_end(from).unwrap_or(to)))
                    .and_then(|t| t.value().division)
                    != division
            {
                continue;
            }
            let mine: Vec<&cells::Cell> = cells.iter().filter(|c| c.employee == id).collect();
            let t = cells::totals(&mine);
            let n = schedules.norm(&cal, &emp, &tl, from, to);
            let usage = if n.hours > Hours::new(Decimal::ZERO) {
                (t.worked_hours.value() * Decimal::from(100) / n.hours.value())
                    .round_dp_with_strategy(1, kernel::ROUNDING)
            } else {
                Decimal::ZERO
            };
            let row = WorkTimeUsageRow {
                name: emp.name.clone(),
                norm_days: WorkingDays::new(i64::from(n.days)),
                norm_hours: dec_cell(n.hours.value()),
                worked_days: WorkingDays::new(i64::from(t.worked_days)),
                worked_hours: dec_cell(t.worked_hours.value()),
                evening_hours: dec_cell(t.evening.value()),
                night_hours: dec_cell(t.night.value()),
                overtime_hours: dec_cell(t.overtime.value()),
                weekend_hours: dec_cell(t.weekend.value()),
                absence_days: i64::from(t.absence_days()),
                absences: t.absence_text(),
                usage_percent: dec_cell(usage),
            };
            rows.push(ReportRow::of(0, &row));
        }
        result.rows = rows;
        Ok(result)
    }
}
