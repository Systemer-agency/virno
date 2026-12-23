//! Report `hr.discipline_journal` «Журнал стягнень і заохочень».

use chrono::NaiveDate;
use engine::kinds::Employee;
use engine::prelude::*;
use engine::typed::{FieldSet, Ref, ReportParams, ReportRowValues, TypedRow};

use crate::domain::text::fmt_date;
use crate::hr::documents::incentive_order;
use crate::hr::reports::common::{OrgParams, check_range, order_text, read_params};

/// The parameters of «Журнал стягнень і заохочень».
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub struct DisciplineJournalParams {
    #[field(flatten)]
    pub org: OrgParams,
    #[field(label = "З")]
    pub from: NaiveDate,
    #[field(label = "По")]
    pub to: NaiveDate,
    #[field(
        label = "Працівник",
        choice(crate::hr::model::choice::worked_in_range())
    )]
    pub employee: Option<Ref<Employee>>,
}

/// A row of «Журнал стягнень і заохочень»: an order of a disciplinary action, of its removal or
/// an incentive.
#[derive(engine::typed::ReportRow, Debug, Clone, PartialEq, Default)]
pub struct DisciplineJournalRow {
    #[column(label = "Дата")]
    pub date: Option<NaiveDate>,
    #[column(label = "Наказ")]
    pub document: Option<String>,
    #[column(label = "Вид")]
    pub kind: Option<String>,
    #[column(label = "Працівник")]
    pub name: Option<String>,
    #[column(label = "Зміст")]
    pub content: Option<String>,
    #[column(label = "Діє до")]
    pub valid_to: Option<NaiveDate>,
    #[column(label = "Знято")]
    pub removed: Option<String>,
}

/// `hr.discipline_journal` «Журнал стягнень і заохочень».
pub struct DisciplineJournal;

impl Report for DisciplineJournal {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of("hr.discipline_journal", "Журнал стягнень і заохочень")
            .params(DisciplineJournalParams::field_metas())
            .sortable(false)
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p: DisciplineJournalParams = read_params(params)?;
        let org = p.org.id();
        let (from, to) = check_range(p.from, p.to, DisciplineJournalParams::F.to.name())?;
        let employee = p.employee.map(|r| r.id());
        let mut result = ReportResult::new(
            "Журнал стягнень і заохочень",
            format!("{}–{}", fmt_date(from), fmt_date(to)),
            DisciplineJournalRow::columns(),
        );
        let doc_col = DisciplineJournalRow::F.document;
        let mut rows: Vec<(NaiveDate, String, ReportRow)> = Vec::new();
        // saturate: text for the user: a missing value shows as empty text
        let name = |id: &Id| ctx.repr(&id.to_string()).unwrap_or_default();
        for a in crate::hr::queries::discipline::actions(ctx, &org, p.employee, None)? {
            if a.date >= from && a.date <= to {
                let row = DisciplineJournalRow {
                    date: Some(a.date),
                    document: Some(format!("{} від {}", a.number, fmt_date(a.date))),
                    kind: Some(format!(
                        "Стягнення: {}",
                        crate::hr::queries::discipline::kind_label(&a.kind).to_lowercase()
                    )),
                    name: Some(name(&a.employee)),
                    content: Some(a.violation.clone()),
                    valid_to: Some(a.valid_to),
                    removed: a
                        .removed
                        .as_ref()
                        .map(|(_, n, d)| format!("{n} від {}", fmt_date(*d))),
                };
                rows.push((
                    a.date,
                    a.number.clone(),
                    ReportRow::of(0, &row).drill(doc_col, Drill::document(a.doc)),
                ));
            }
            if let Some((id, n, d)) = &a.removed
                && *d >= from
                && *d <= to
            {
                let row = DisciplineJournalRow {
                    date: Some(*d),
                    document: Some(format!("{n} від {}", fmt_date(*d))),
                    kind: Some("Зняття стягнення".into()),
                    name: Some(name(&a.employee)),
                    content: Some(format!(
                        "знято стягнення {} від {}",
                        a.number,
                        fmt_date(a.date)
                    )),
                    ..DisciplineJournalRow::default()
                };
                rows.push((
                    *d,
                    n.clone(),
                    ReportRow::of(0, &row).drill(doc_col, Drill::document(*id)),
                ));
            }
        }
        // The rows of «Наказ про заохочення».
        let line = incentive_order::IncentiveLine::F;
        for (d, r) in incentive_order::incentives(ctx, &org, from, to)? {
            let Some(e) = r.read(line.employee)?.map(|e| e.id()) else {
                continue;
            };
            if employee.is_some_and(|x| x != e) {
                continue;
            }
            // saturate: a blank amount means it was not entered (0), as the form shows it
            let amount = r.read(line.amount)?.unwrap_or(Amount::ZERO);
            let content = [
                // saturate: a blank reason means it was not entered (empty), as the form shows it
                r.read(line.reason)?.unwrap_or_default(),
                if amount.is_positive() {
                    crate::domain::text::fmt_amount(amount)
                } else {
                    String::new()
                },
            ]
            .into_iter()
            .filter(|s| !s.trim().is_empty())
            .collect::<Vec<_>>()
            .join("; ");
            let row = DisciplineJournalRow {
                date: Some(d.date),
                document: Some(order_text(&d)),
                kind: Some(format!(
                    "Заохочення: {}",
                    incentive_order::row_kind_label(&r)?.to_lowercase()
                )),
                name: Some(name(&e)),
                content: Some(content),
                ..DisciplineJournalRow::default()
            };
            rows.push((
                d.date,
                d.number.clone(),
                ReportRow::of(0, &row).drill(doc_col, Drill::document(d.id)),
            ));
        }
        rows.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)));
        result.rows = rows.into_iter().map(|r| r.2).collect();
        Ok(result)
    }
}
