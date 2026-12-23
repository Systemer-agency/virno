//! Personnel events (`hr.personnel_history`, `hr.event.list`): every HR order of an
//! organization with its effective date and the changes of the terms «було → стало» (from the
//! register `payroll.hr`), the absences of the posted vacations, sick leaves, suspensions and
//! business trips, and the other posted personnel orders on their dates: disciplinary actions
//! and their removal, incentive orders, military registration reconciliations and reservations.

use std::collections::HashMap;

use chrono::NaiveDate;
use engine::prelude::*;
use schemars::JsonSchema;
use serde::Serialize;

use engine::typed::{FieldEnum, Ref, TypedRow};

use crate::domain::text::{fmt_amount, fmt_date};
use crate::hr::documents::business_trip::{BUSINESS_TRIP, BusinessTripHeader};
use crate::hr::documents::disciplinary_action::{DISCIPLINARY_ACTION, DisciplinaryActionHeader};
use crate::hr::documents::disciplinary_removal::{DISCIPLINARY_REMOVAL, DisciplinaryRemovalHeader};
use crate::hr::documents::incentive_order::{self, INCENTIVE_ORDER};
use crate::hr::documents::military_reconciliation::{
    DiscrepancyRow, MILITARY_RECONCILIATION, MilitaryReconciliationHeader, T_DISCREPANCIES,
};
use crate::hr::documents::reservation::{RESERVATION, ReservationHeader};
use crate::hr::queries::employment::{Absences, record_event};
use crate::hr::registers::payroll_hr::{HR_REGISTER, HrTermsRecord, TermsEvent};

#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "HrEventChange")]
pub struct Change {
    pub field: String,
    pub label: String,
    pub before: Value,
    pub after: Value,
}

#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "HrEvent")]
pub struct HrEvent {
    pub doc: Id,
    pub doc_type: String,
    pub number: String,
    pub date: NaiveDate,
    pub effective_date: NaiveDate,
    /// `None` for an order of the whole organization (a military registration reconciliation
    /// without discrepancies).
    pub employee: Option<Id>,
    #[serde(rename = "employee$")]
    pub employee_name: String,
    /// The kind of the event; `None` for a record of «Кадри: умови праці» without one.
    pub event: Option<HrEventKind>,
    /// The Ukrainian name of the event for the column «Подія» (`HrEventKind::label`; blank if there
    /// is no event).
    #[serde(rename = "event$")]
    pub event_label: String,
    pub summary: String,
    pub changes: Vec<Change>,
}

fn label(ctx: &ReadCtx<'_>, v: &Value) -> String {
    // saturate(not_only_ids): a changed card value is an id, a date or a code; one that is not an
    // id is shown as its text
    match v.as_str().and_then(|s| Id::parse(s).ok()) {
        // saturate: text for the user: a missing value shows as empty text
        Some(id) => ctx.repr(&id.to_string()).unwrap_or_default(),
        None => v
            .as_str()
            .map(str::to_string)
            .unwrap_or_else(|| v.to_string()),
    }
}

/// Events of `from..=to` (effective dates), optionally of one employee and of document types.
pub fn events(
    ctx: &ReadCtx<'_>,
    org: &Id,
    from: NaiveDate,
    to: NaiveDate,
    employee: Option<Ref<engine::kinds::Employee>>,
    kinds: &[String],
) -> Result<Vec<HrEvent>> {
    let employee = employee.map(|e| e.id());
    let mut out = Vec::new();
    // saturate: an optional value that was not entered means none (0 / empty), as the form shows it
    let dims: Vec<String> = employee.map(|e| vec![e.to_string()]).unwrap_or_default();
    let dims: Vec<&str> = dims.iter().map(String::as_str).collect();
    let mut records = ctx.info_history(HR_REGISTER, Some(org), &dims)?;
    records.sort_by_key(|r| r.period);
    let mut last: HashMap<String, Value> = HashMap::new();
    let mut names: HashMap<Id, String> = HashMap::new();
    let mut name_of = |id: Id| -> String {
        names
            .entry(id)
            .or_insert_with(|| {
                ctx.catalog_item_opt(&id)
                    // saturate: a deleted or missing card reads as none, and the row shows it blank
                    .ok()
                    .flatten()
                    .map(|i| i.name)
                    // saturate: text for the user: a missing value shows as empty text
                    .unwrap_or_default()
            })
            .clone()
    };
    for r in records {
        let Some(emp_s) = r.dims[0].clone() else {
            continue;
        };
        let Ok(emp) = Id::parse(&emp_s) else { continue };
        let v = r.value.clone();
        let prev = last.insert(emp_s.clone(), v.clone());
        if r.period < from || r.period > to {
            continue;
        }
        let Some(doc_id) = r.recorder else { continue };
        let Ok(doc) = ctx.document(&doc_id) else {
            continue;
        };
        if !kinds.is_empty() && !kinds.contains(&doc.doc_type) {
            continue;
        }
        let kind = record_event(&r)?;
        let event = kind.map(HrEventKind::of_terms);
        let rec = HrTermsRecord::F;
        let mut changes = Vec::new();
        if kind != Some(TermsEvent::Dismissal) {
            // «було → стало» of the stored values of the terms, as they are stored
            for (field, lbl) in [
                (rec.salary.name(), rec.salary.label()),
                (rec.work_rate.name(), rec.work_rate.label()),
                (rec.position.name(), rec.position.label()),
                (rec.division.name(), rec.division.label()),
                (rec.work_schedule.name(), rec.work_schedule.label()),
            ] {
                // saturate: an absent key of the stored JSON reads as null (not entered)
                let after = v.get(field).cloned().unwrap_or(Value::Null);
                let before = prev
                    .as_ref()
                    .and_then(|p| p.get(field).cloned())
                    // saturate: an absent key of the stored JSON reads as null (not entered)
                    .unwrap_or(Value::Null);
                if after != before && !(after.is_null() && kind == Some(TermsEvent::Transfer)) {
                    changes.push(Change {
                        field: field.into(),
                        label: lbl.into(),
                        before,
                        after,
                    });
                }
            }
        }
        let text = |c: &Change| {
            let f = |v: &Value| {
                if v.is_null() {
                    "—".to_string()
                } else if c.field == rec.salary.name() {
                    v.as_str()
                        // saturate: the program wrote this value itself (an id, a date, a code in
                        // its own JSON); an unreadable one is treated as missing
                        .and_then(|s| s.parse::<Amount>().ok())
                        .map(fmt_amount)
                        .unwrap_or_else(|| label(ctx, v))
                } else {
                    label(ctx, v)
                }
            };
            format!("{}: {} → {}", c.label, f(&c.before), f(&c.after))
        };
        let head = match kind {
            Some(TermsEvent::Hire) => "Прийняття на роботу".to_string(),
            Some(TermsEvent::Dismissal) => format!(
                "Звільнення, останній робочий день {}",
                // saturate: calendar arithmetic on a date the program accepts
                // (kernel::MIN_YEAR…MAX_YEAR) cannot fail; the fallback is never taken
                fmt_date(r.period.pred_opt().unwrap_or(r.period))
            ),
            Some(TermsEvent::Transfer) | None => {
                if v.as_object()
                    .is_some_and(|o| !o.blank_at(rec.return_of_temp))
                {
                    "Повернення з тимчасового переведення".to_string()
                } else if v.get(SALARY_CHANGE_KEY).is_some() {
                    "Зміна окладу".to_string()
                } else {
                    "Переведення".to_string()
                }
            }
        };
        let summary = std::iter::once(head)
            .chain(changes.iter().map(text))
            .collect::<Vec<_>>()
            .join("; ");
        out.push(HrEvent {
            doc: doc.id,
            doc_type: doc.doc_type.clone(),
            number: doc.number.clone(),
            date: doc.date,
            effective_date: r.period,
            employee: Some(emp),
            employee_name: name_of(emp),
            // saturate: a text for the user: a record of «Кадри: умови праці» without its event shows an empty column «Подія»
            event_label: event.map(HrEventKind::label).unwrap_or_default().into(),
            event,
            summary,
            changes,
        });
    }
    for a in Absences::load(ctx, org, None)?.list {
        if a.to < from || a.from > to || employee.is_some_and(|e| e != a.employee) {
            continue;
        }
        let Ok(doc) = ctx.document(&a.doc) else {
            continue;
        };
        if !kinds.is_empty() && !kinds.contains(&doc.doc_type) {
            continue;
        }
        let (event, summary) = if doc.doc_type == BUSINESS_TRIP {
            (
                HrEventKind::BusinessTrip,
                format!(
                    "Відрядження: {} {}–{}",
                    doc.header
                        .read_or_default(BusinessTripHeader::F.destination)?,
                    fmt_date(a.from),
                    fmt_date(a.to)
                ),
            )
        } else {
            (
                HrEventKind::Absence,
                format!("{} {}", a.kind.label(), a.period_text()),
            )
        };
        out.push(HrEvent {
            doc: doc.id,
            doc_type: doc.doc_type.clone(),
            number: doc.number.clone(),
            date: doc.date,
            effective_date: a.from,
            employee: Some(a.employee),
            employee_name: name_of(a.employee),
            event: Some(event),
            event_label: event.label().into(),
            summary,
            changes: Vec::new(),
        });
    }
    for (doc, emp, event, summary) in orders(ctx, org, from, to, kinds)? {
        if employee.is_some() && emp != employee {
            continue;
        }
        out.push(HrEvent {
            doc: doc.id,
            doc_type: doc.doc_type.clone(),
            number: doc.number.clone(),
            date: doc.date,
            effective_date: doc.date,
            employee: emp,
            // saturate: an optional value that was not entered means none (0 / empty), as the form shows it
            employee_name: emp.map(&mut name_of).unwrap_or_default(),
            event: Some(event),
            event_label: event.label().into(),
            summary,
            changes: Vec::new(),
        });
    }
    out.sort_by(|a, b| {
        a.effective_date
            .cmp(&b.effective_date)
            .then(a.number.cmp(&b.number))
    });
    Ok(out)
}

/// The kind of a personnel event of `hr.event.list`; its label is the column «Подія» of the journal
/// (`event$`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, engine::CodeEnum)]
pub enum HrEventKind {
    #[value(code = "HIRE", label = "Прийняття")]
    Hire,
    #[value(code = "TRANSFER", label = "Переведення")]
    Transfer,
    #[value(code = "DISMISSAL", label = "Звільнення")]
    Dismissal,
    /// An absence of the employee: a leave, a sick leave, a suspension… (`AbsenceKind`).
    #[value(code = "ABSENCE", label = "Відсутність")]
    Absence,
    #[value(code = "BUSINESS_TRIP", label = "Відрядження")]
    BusinessTrip,
    #[value(code = "DISCIPLINARY", label = "Дисциплінарне стягнення")]
    Disciplinary,
    #[value(code = "DISCIPLINARY_REMOVAL", label = "Зняття стягнення")]
    DisciplinaryRemoval,
    #[value(code = "INCENTIVE", label = "Заохочення")]
    Incentive,
    #[value(
        code = "MILITARY_RECONCILIATION",
        label = "Звіряння військового обліку"
    )]
    MilitaryReconciliation,
    #[value(code = "RESERVATION", label = "Бронювання")]
    Reservation,
}

engine::labelled_codes!(HrEventKind, "HrEventKind");

impl HrEventKind {
    /// The event of a record of «Кадри: умови праці».
    fn of_terms(e: TermsEvent) -> HrEventKind {
        match e {
            TermsEvent::Hire => HrEventKind::Hire,
            TermsEvent::Transfer => HrEventKind::Transfer,
            TermsEvent::Dismissal => HrEventKind::Dismissal,
        }
    }

    /// The event of «Кадри: умови праці» it is (a hire, a transfer, a dismissal), if any.
    pub fn terms(self) -> Option<TermsEvent> {
        TermsEvent::ALL
            .iter()
            .copied()
            .find(|&t| HrEventKind::of_terms(t) == self)
    }
}

/// The key with which a salary change (`hr.salary_change`) marks its `payroll.hr` record.
const SALARY_CHANGE_KEY: &str = "salaryChange";

/// The label of the value of a code field (empty if blank or unknown).
fn enum_label<E: FieldEnum + engine::typed::FieldValue>(
    row: &Row,
    f: engine::typed::FieldId<E, impl Sized>,
) -> Result<String> {
    Ok(row
        .read(f)?
        .map(|k| k.label().to_string())
        // saturate: text for the user: a blank value shows as empty text
        .unwrap_or_default())
}

/// A text field: empty if blank; a damaged one is an error of the field.
fn text(row: &Row, f: engine::typed::FieldId<String, impl Sized>) -> Result<String> {
    row.read_or_default(f)
}

/// An order of the journal: `(document, employee, event, summary)`.
type OrderEvent = (Document, Option<Id>, HrEventKind, String);

/// The other personnel orders posted in `from..=to` (by the date of the order).
fn orders(
    ctx: &ReadCtx<'_>,
    org: &Id,
    from: NaiveDate,
    to: NaiveDate,
    kinds: &[String],
) -> Result<Vec<OrderEvent>> {
    let types: Vec<String> = [
        DISCIPLINARY_ACTION,
        DISCIPLINARY_REMOVAL,
        INCENTIVE_ORDER,
        MILITARY_RECONCILIATION,
        RESERVATION,
    ]
    .into_iter()
    .filter(|t| ctx.app().document_meta(t).is_some())
    .filter(|t| kinds.is_empty() || kinds.iter().any(|k| k == t))
    .map(str::to_string)
    .collect();
    if types.is_empty() {
        return Ok(Vec::new());
    }
    let docs = ctx.all_documents(&DocFilter {
        org: Some(*org),
        types: Some(types),
        from: Some(from),
        to: Some(to),
        status: Some(DocStatus::Posted),
        include_deleted: Some(false),
        ascending: true,
        ..Default::default()
    })?;
    let mut out = Vec::new();
    for d in docs {
        match d.doc_type.as_str() {
            DISCIPLINARY_ACTION => {
                let f = DisciplinaryActionHeader::F;
                let summary = format!(
                    "Дисциплінарне стягнення: {} — {}",
                    enum_label(&d.header, f.kind)?.to_lowercase(),
                    text(&d.header, f.violation)?
                );
                let emp = d.header.read(f.employee)?.map(|e| e.id());
                out.push((d, emp, HrEventKind::Disciplinary, summary));
            }
            DISCIPLINARY_REMOVAL => {
                let f = DisciplinaryRemovalHeader::F;
                let action = match d.header.read(f.action)? {
                    Some(a) => ctx
                        .document_opt(&a.id())?
                        .map(|a| format!(" {} від {}", a.number, fmt_date(a.date)))
                        // saturate: text for the user: a missing value shows as empty text
                        .unwrap_or_default(),
                    None => String::new(),
                };
                let summary =
                    format!("Зняття дисциплінарного стягнення{action} (ч. 2 ст. 151 КЗпП)");
                let emp = d.header.read(f.employee)?.map(|e| e.id());
                out.push((d, emp, HrEventKind::DisciplinaryRemoval, summary));
            }
            INCENTIVE_ORDER => {
                let line = incentive_order::IncentiveLine::F;
                let rows: Vec<(Option<Id>, String)> = d
                    .rows(incentive_order::T_ROWS)
                    .iter()
                    .map(|r| -> engine::Result<(Option<Id>, String)> {
                        let mut s = format!(
                            "Заохочення: {}",
                            incentive_order::row_kind_label(r)?.to_lowercase()
                        );
                        if let Some(a) = r.read(line.amount)?
                            && a.is_positive()
                        {
                            s.push_str(&format!(" {}", fmt_amount(a)));
                        }
                        let reason = r.read_or_default(line.reason)?;
                        if !reason.is_empty() {
                            s.push_str(&format!(" — {reason}"));
                        }
                        Ok((r.read(line.employee)?.map(|e| e.id()), s))
                    })
                    .collect::<engine::Result<_>>()?;
                for (emp, s) in rows {
                    out.push((d.clone(), emp, HrEventKind::Incentive, s));
                }
            }
            MILITARY_RECONCILIATION => {
                let kind = enum_label(&d.header, MilitaryReconciliationHeader::F.kind)?;
                let row = DiscrepancyRow::F;
                let rows: Vec<(Option<Id>, String)> = d
                    .rows(T_DISCREPANCIES)
                    .iter()
                    .map(|r| -> engine::Result<(Option<Id>, String)> {
                        Ok((
                            r.read(row.employee)?.map(|e| e.id()),
                            format!(
                                "{kind}: розбіжність «{}»{}",
                                text(r, row.field)?,
                                if r.read(row.fixed)?.is_some_and(|b| b) {
                                    ", виправлено"
                                } else {
                                    ""
                                }
                            ),
                        ))
                    })
                    .collect::<engine::Result<_>>()?;
                if rows.is_empty() {
                    let s = format!("{kind}: розбіжностей немає");
                    out.push((d, None, HrEventKind::MilitaryReconciliation, s));
                } else {
                    for (emp, s) in rows {
                        out.push((d.clone(), emp, HrEventKind::MilitaryReconciliation, s));
                    }
                }
            }
            RESERVATION => {
                let f = ReservationHeader::F;
                let mut s = format!(
                    "Бронювання: {}",
                    enum_label(&d.header, f.status)?.to_lowercase()
                );
                if let Some(v) = d.header.read(f.valid_to)? {
                    s.push_str(&format!(", відстрочка до {}", fmt_date(v)));
                }
                let emp = d.header.read(f.employee)?.map(|e| e.id());
                out.push((d, emp, HrEventKind::Reservation, s));
            }
            _ => {}
        }
    }
    Ok(out)
}
