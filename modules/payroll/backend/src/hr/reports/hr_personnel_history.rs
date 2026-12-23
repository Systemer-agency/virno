//! Report `hr.personnel_history` «Кадрова історія» of an employee: the personnel
//! events with the changes of the terms.

use chrono::NaiveDate;
use engine::kinds::Employee;
use engine::prelude::*;
use engine::typed::{FieldSet, Ref, ReportParams, ReportRowValues};

use crate::domain::text::fmt_date;
use crate::hr::queries::events;
use crate::hr::reports::common::{OrgParams, name, read_params};

/// Report code.
pub const PERSONNEL_HISTORY: &str = "hr.personnel_history";

/// The parameters of «Кадрова історія»: the employee and an optional period.
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub struct PersonnelHistoryParams {
    #[field(flatten)]
    pub org: OrgParams,
    #[field(
        label = "Працівник",
        choice(crate::hr::model::choice::worked_in_range())
    )]
    pub employee: Ref<Employee>,
    #[field(label = "З")]
    pub from: Option<NaiveDate>,
    #[field(label = "По")]
    pub to: Option<NaiveDate>,
}

/// The drill from a row of another report to the history of the employee.
pub fn drill(org: Id, employee: Ref<Employee>) -> Drill {
    let mut params = Row::new();
    PersonnelHistoryParams {
        org: OrgParams { org: Ref::new(org) },
        employee,
        from: None,
        to: None,
    }
    .write(&mut params);
    Drill::report(PERSONNEL_HISTORY, Value::Object(params))
}

/// A row of «Кадрова історія»: a personnel event.
#[derive(engine::typed::ReportRow, Debug, Clone, PartialEq)]
pub struct PersonnelHistoryRow {
    #[column(label = "Діє з")]
    pub date: NaiveDate,
    #[column(label = "Документ")]
    pub document: String,
    #[column(label = "Подія")]
    pub event: String,
    #[column(label = "Зміст")]
    pub summary: String,
}

/// `hr.personnel_history` «Кадрова історія» of an employee.
pub struct PersonnelHistory;

impl Report for PersonnelHistory {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of(PERSONNEL_HISTORY, "Кадрова історія")
            .params(PersonnelHistoryParams::field_metas())
            .sortable(false)
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p: PersonnelHistoryParams = read_params(params)?;
        let (org, employee) = (p.org.id(), p.employee.id());
        // saturate: a report or a read method shows a missing value as empty (0 / blank); it writes
        // nothing to the books
        let from = p.from.unwrap_or(NaiveDate::MIN);
        // saturate: a report or a read method shows a missing value as empty (0 / blank); it writes
        // nothing to the books
        let to = p.to.unwrap_or(NaiveDate::MAX);
        let mut result = ReportResult::new(
            "Кадрова історія",
            name(ctx, Some(employee)),
            PersonnelHistoryRow::columns(),
        );
        for e in events::events(ctx, &org, from, to, Some(p.employee), &[])? {
            let row = PersonnelHistoryRow {
                date: e.effective_date,
                document: format!("{} від {}", e.number, fmt_date(e.date)),
                event: e.event_label.clone(),
                summary: e.summary.clone(),
            };
            result.rows.push(
                ReportRow::of(0, &row)
                    .drill(PersonnelHistoryRow::F.document, Drill::document(e.doc)),
            );
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_drill_names_the_organization_and_the_employee() {
        let (org, emp) = (Id::new(), Id::new());
        let mut expected = Row::new();
        expected.insert("org".into(), Value::String(org.to_string()));
        expected.insert("employee".into(), Value::String(emp.to_string()));
        assert_eq!(
            drill(org, Ref::new(emp)),
            Drill::report(PERSONNEL_HISTORY, Value::Object(expected))
        );
    }
}
