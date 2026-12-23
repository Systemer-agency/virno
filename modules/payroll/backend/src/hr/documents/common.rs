//! Helpers shared by the personnel orders of [`crate::hr::documents`]: the employee of the header,
//! the fields of the employment terms and their record in the information register `payroll.hr`
//! (effective dates may be in the past; the next payroll recalculates the affected months), the
//! preview of the average earnings for an absence, the check of an absence against the others and
//! the withholdings of a document that accrues on its own (vacation, dismissal; see
//! [`crate::payroll::interim`]).

use chrono::NaiveDate;
use engine::analytics::CostAddress;
use engine::kinds::{Division, Employee as EmployeeKind};
use engine::people::position::Position;
use engine::prelude::*;
use engine::typed::FieldValue as _;
use engine::typed::{AnyDocRef, DocFields, Ref, TypedRow};
use kernel::Percent;

use crate::domain::text::fmt_date;
use crate::hr::model::calendar::Calendar;
use crate::hr::model::catalogs::employee::ContractKind;
use crate::hr::model::catalogs::employee::{EMPLOYEE, Employee};
use crate::hr::model::catalogs::work_schedule::WorkSchedule;
use crate::hr::model::work_rate::WorkRate;
use crate::hr::queries::employment::{Absences, Timeline};
use crate::hr::registers::payroll_hr::HR_REGISTER;
use crate::payroll::Kinds;
use crate::payroll::employee_average_facts;
use crate::payroll::history_bound;
use crate::payroll::{Average, AverageInputs};

/// Employee referenced by the header field `employee`, checked to belong to the document's
/// organization. `Ok(None)` when the field is empty.
pub(crate) fn header_employee(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    employee: Option<Ref<EmployeeKind>>,
    errors: &mut Vec<FieldError>,
) -> Result<Option<Employee>> {
    let Some(id) = employee else {
        return Ok(None);
    };
    let Some(item) = ctx.catalog_item_opt(&id.id())? else {
        return Ok(None);
    };
    if item.catalog_type != EMPLOYEE {
        return Ok(None);
    }
    if item.org != Some(*org) {
        errors.push(FieldError::new(
            PersonFields::F.employee.name(),
            format!("Працівник «{}» належить іншій організації", item.name),
        ));
    }
    Ok(Some(Employee::from_item(&item)?))
}

/// The fields shared by personnel documents and payroll absences (a sick leave, a business trip),
/// which the shared checks of this module read for any type: the employee and the period of an
/// absence. Not a form (the form of each type declares its own fields).
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct PersonFields {
    #[field(label = "Працівник")]
    pub employee: Option<Ref<EmployeeKind>>,
    #[field(label = "Дата початку")]
    pub start_date: Option<NaiveDate>,
    #[field(label = "Дата закінчення")]
    pub end_date: Option<NaiveDate>,
}

/// The employment terms of an order (hire, transfer) and of a record of `payroll.hr`: the
/// division, the position, the salary and the rate.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct TermsFields {
    #[field(label = "Підрозділ")]
    pub division: Option<Ref<Division>>,
    #[field(label = "Посада")]
    pub position: Option<Ref<Position>>,
    #[field(label = "Оклад")]
    pub salary: Amount,
    #[field(
        label = "Ставка",
        default_value(json!("1")),
        hint = "1 — повна ставка, 0,5 — половина"
    )]
    pub work_rate: WorkRate,
}

/// Checks the terms of an order; `max_rate` is the highest rate allowed (the setting
/// `hr.work_rate_max`).
pub(crate) fn check_terms(
    terms: &TermsFieldsDraft,
    max_rate: Percent,
    errors: &mut Vec<FieldError>,
) {
    let f = TermsFields::F;
    if let Some(s) = terms.salary
        && !s.is_positive()
    {
        errors.push(f.salary.error("Оклад має бути більшим за нуль"));
    }
    if let Some(r) = terms.work_rate
        && !r.in_range(max_rate)
    {
        errors.push(f.work_rate.error(format!(
            "Ставка має бути більшою за 0 і не більшою за {}",
            WorkRate::max_text(max_rate)
        )));
    }
}

/// The event of a record of `payroll.hr` (the enum of the record, [`TermsEvent`]).
pub use crate::hr::registers::payroll_hr::TermsEvent as HrEvent;

/// The terms that an order writes to `payroll.hr` (the value of the record, [`terms_record`]),
/// taken from the typed header of the order; anything the order does not have is blank.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct OrderTerms {
    pub division: Option<Ref<Division>>,
    pub position: Option<Ref<Position>>,
    pub salary: Amount,
    pub work_rate: Option<WorkRate>,
    pub indexation_raise: bool,
    pub work_schedule: Option<Ref<WorkSchedule>>,
    /// The transfer kind (`TRANSFER_KINDS`); blank if not a transfer.
    pub kind: Option<&'static str>,
    pub contract_kind: Option<ContractKind>,
    pub contract_end: Option<NaiveDate>,
    pub probation_end: Option<NaiveDate>,
    pub replaces_employee: Option<Ref<EmployeeKind>>,
    pub end_date: Option<NaiveDate>,
    /// The cost address of the wages from the date (a transfer).
    pub expense: Option<CostAddress>,
}

impl OrderTerms {
    /// The terms of the block [`TermsFields`].
    pub fn of(t: &TermsFields) -> Self {
        OrderTerms {
            division: t.division,
            position: t.position,
            salary: t.salary,
            work_rate: Some(t.work_rate),
            ..OrderTerms::default()
        }
    }
}

/// The value of a `payroll.hr` record (the keys of `registers::payroll_hr::def`): the JSON that the
/// orders write, key for key. A blank reference or date is `null`, and a blank code is an empty
/// string.
pub fn terms_record(doc: &Document, event: HrEvent, t: &OrderTerms) -> Value {
    let mut v = json!({
        "event": event.code(),
        "salary": t.salary,
        // saturate: text for the user: a missing value shows as empty text
        "workRate": t.work_rate.unwrap_or(WorkRate::FULL).text(),
        "position": t.position.map(|r| r.id()),
        "division": t.division.map(|r| r.id()),
        "indexationRaise": t.indexation_raise,
        "number": doc.number,
        "workSchedule": t.work_schedule.map(|r| r.id()),
        // saturate: an optional value that was not entered means none (0 / empty), as the form
        // shows it
        "kind": t.kind.unwrap_or_default(),
        // saturate: an optional value that was not entered means none (0 / empty), as the form
        // shows it
        "contractKind": t.contract_kind.map(|k| k.code()).unwrap_or_default(),
        "contractEnd": t.contract_end,
        "probationEnd": t.probation_end,
        "replacesEmployee": t.replaces_employee.map(|r| r.id()),
        "endDate": t.end_date,
    });
    // The cost address of the wages from this date (a transfer). If absent, the address in force
    // applies (a record without it reads as before).
    if let Some(a) = &t.expense {
        v[RECORD_ADDRESS] = a.write_value();
    }
    v
}

/// The key of the cost address of the wages in a `payroll.hr` record (a transfer). It is not part
/// of the register's definition; `queries::employment::record_terms` reads it.
pub const RECORD_ADDRESS: &str = "expense";

/// The platform's pseudo-parameter for a document choice: the status (`$status`).
pub const STATUS_PARAM: &str = "$status";
/// The platform's pseudo-parameters for an account choice: the code and «a leaf».
pub const ACCOUNT_PARAM: &str = "$account";
pub const LEAF_PARAM: &str = "$leaf";

/// The choice of an employee who works in the organization on the date of the document
/// (`@employedOn ← date`), with the message of the form.
pub fn employed_on_doc_date(message: &str) -> ChoiceParam {
    ChoiceParam::context(
        &format!("@{}", crate::hr::model::choice::EMPLOYED_ON.code),
        ChoiceContextKey::Date,
    )
    .message(message)
}

/// The hint for «Графік роботи» in an order.
pub const SCHEDULE_HINT: &str = "Порожньо — графік картки працівника або «П'ятиденка 40 год»";

/// HR order record: dims `[employee, document]`, so that orders of the same date never replace
/// each other and unposting one keeps the others.
pub(crate) fn hr_write(doc: &Document, employee: Id, period: NaiveDate, value: Value) -> InfoWrite {
    InfoWrite {
        register: HR_REGISTER.to_string(),
        org: Some(doc.org),
        period,
        dims: vec![employee.to_string(), doc.id.to_string()],
        value,
    }
}

/// Average-based amounts shown on HR documents.
pub(crate) struct Preview {
    pub(crate) daily: Amount,
    pub(crate) note: String,
}

pub(crate) fn preview_inputs<R>(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    emp: &Employee,
    f: impl FnOnce(&AverageInputs<'_>) -> Result<R>,
) -> Result<R> {
    preview_inputs_through(ctx, doc, emp, history_bound(doc), f)
}

/// [`preview_inputs`] with the accrual history read through `bound` instead of the document's own
/// moment, for an order issued before the event whose base period ends after the order: a business
/// trip ordered on 30.01 for February (Порядок № 100, п. 2 абз. 4: the two months before the month
/// of the event).
pub(crate) fn preview_inputs_through<R>(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    emp: &Employee,
    bound: MomentBound,
    f: impl FnOnce(&AverageInputs<'_>) -> Result<R>,
) -> Result<R> {
    preview_inputs_with(ctx, doc, emp, bound, None, f)
}

/// [`preview_inputs_through`] over the worked days of the employee's schedule, for a business trip,
/// whose days are paid by the same schedule ([`crate::hr::Schedules::pay_days`]). Порядок № 100,
/// п. 8 абз. 1: «заробітної плати за фактично відпрацьовані протягом двох місяців робочі … дні»
/// divided by «число відпрацьованих робочих днів».
pub(crate) fn preview_inputs_scheduled<R>(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    emp: &Employee,
    bound: MomentBound,
    schedules: &crate::hr::Schedules,
    f: impl FnOnce(&AverageInputs<'_>) -> Result<R>,
) -> Result<R> {
    let cal = Calendar::load(ctx)?;
    let tl = Timeline::load(ctx, &doc.org, emp)?;
    let working = |d: NaiveDate| schedules.day(&cal, emp, &tl, d).is_working();
    preview_inputs_with(ctx, doc, emp, bound, Some(&working), f)
}

fn preview_inputs_with<R>(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    emp: &Employee,
    bound: MomentBound,
    schedule_day: Option<&dyn Fn(NaiveDate) -> bool>,
    f: impl FnOnce(&AverageInputs<'_>) -> Result<R>,
) -> Result<R> {
    let cal = Calendar::load(ctx)?;
    let kinds = Kinds::load(ctx)?;
    let tl = Timeline::load(ctx, &doc.org, emp)?;
    let absences = Absences::load_of(ctx, &doc.org, &[emp.id], None)?;
    // The accruals and the initial data of the employee, by bounded reads.
    let facts = employee_average_facts(
        ctx,
        &doc.org,
        emp.reference(),
        bound,
        Some(AnyDocRef(doc.id)),
    )?;
    // A base month counts as accrued once its monthly payroll is posted within the bound; this is
    // read for the months that the averages ask about (`PayrollMonths`).
    let payroll_months = AverageInputs::payroll_months(ctx, doc.org, bound);
    let annual_bonus = crate::model::policy::PayrollPolicy::for_org(ctx, &doc.org, doc.date)?
        .annual_bonus_avg_method;
    let inputs = AverageInputs {
        cal: &cal,
        kinds: &kinds,
        employee: emp,
        timeline: &tl,
        absences: &absences,
        facts: &facts,
        annual_bonus,
        history_from: engine::closing::accounting_start(ctx, &doc.org)?,
        schedule_day,
        payroll_months: Some(&payroll_months),
    };
    let out = f(&inputs)?;
    payroll_months.finish()?;
    Ok(out)
}

/// Warnings about the base period of a document paid from the average earnings (`f`: the warnings
/// of its [`crate::payroll::AverageResult`] on the field of the average). For the payroll documents
/// paid by an average (a posted sick leave, the maternity leave, «Оплата за середнім заробітком»),
/// also «Розрахунок застарів» of `payroll.average_up_to_date` (the documents of the personnel
/// records report it themselves).
pub(crate) fn average_gap_warning(
    ctx: &dyn PostingReads,
    doc: &Document,
    field: &str,
    f: impl FnOnce(&AverageInputs<'_>) -> Result<Vec<FieldError>>,
) -> Result<Vec<FieldError>> {
    average_gap_warning_through(ctx, doc, field, history_bound(doc), f)
}

/// [`average_gap_warning`] with the accrual history read through `bound`, as the document reads
/// it for its average ([`event_bound`]).
pub(crate) fn average_gap_warning_through(
    ctx: &dyn PostingReads,
    doc: &Document,
    _field: &str,
    bound: MomentBound,
    f: impl FnOnce(&AverageInputs<'_>) -> Result<Vec<FieldError>>,
) -> Result<Vec<FieldError>> {
    let Some(emp) = load_employee_opt(ctx, doc)? else {
        return Ok(Vec::new());
    };
    let mut out = preview_inputs_through(ctx, doc, &emp, bound, f)?;
    let payroll_doc = matches!(
        doc.doc_type.as_str(),
        crate::hr::queries::employment::doc_types::SICK_LEAVE
            | crate::hr::queries::employment::doc_types::MATERNITY_LEAVE
            | crate::hr::queries::employment::doc_types::AVERAGE_PAYMENT
    );
    if payroll_doc && let Some(stale) = super::average_check::stale(ctx, doc)? {
        out.push(
            engine::notice::Notice::on(
                crate::payroll::PayrollNotice::AverageStale,
                FieldError::new(stale.field(), stale.text()),
            )
            .into_field_error(),
        );
    }
    Ok(out)
}

/// The bound of the accrual history of an order issued before the event it pays by the average: the
/// accruals dated before the first day of the event belong to its base period, even if the order is
/// dated earlier than the payroll of a base month (Порядок № 100, п. 2 абз. 1 і 4: the months
/// before the month of the event, whatever the date of the order; п. 3 абз. 2: the pay of a month
/// counts in the month it is accrued for). A business trip ordered on 30.01 for February sees the
/// payroll of January of 31.01. A vacation posted on 25.05 for June and posted again after the
/// payroll of May sees May, and so does one dated on the eve, 31.05 for 01.06, with the payroll of
/// May dated 31.05 and posted after it. An order dated on the first day of the event or later reads
/// the history before itself ([`history_bound`]).
pub(crate) fn event_bound(doc: &Document, from: NaiveDate) -> MomentBound {
    match from.pred_opt() {
        Some(day_before) if doc.date <= day_before => MomentBound::end_of_day(day_before),
        _ => history_bound(doc),
    }
}

/// The average of Порядок № 100 on `at` for a document that pays by it, read as the document reads
/// it: for a vacation, through the eve of the vacation ([`event_bound`]); for any other document (a
/// dismissal, a compensation), through its own moment. The print recomputes the average this way
/// for a version without its stored trace.
pub(crate) fn document_average_100(
    ctx: &dyn PostingReads,
    doc: &Document,
    emp: &Employee,
    at: NaiveDate,
) -> Result<Average> {
    let bound = if doc.doc_type == crate::hr::queries::employment::doc_types::VACATION {
        event_bound(doc, at)
    } else {
        history_bound(doc)
    };
    // The print shows what the document computed: a preliminary average when the base has gaps (the
    // document warns of them).
    preview_inputs_through(ctx, doc, emp, bound, |i| {
        i.order_100(ctx, at).map(|r| r.preliminary())
    })
}

/// The warnings of the calculation stamp of `doc` while the stamp holds
/// ([`crate::domain::average_stamp::stamped`]): the fingerprints of its base on the current data of
/// its employee, with the history read through the document's own moment, are those of the fill.
pub(crate) fn stamped(
    ctx: &dyn PostingReads,
    doc: &Document,
) -> Result<Option<crate::domain::average_stamp::CalcWarnings>> {
    stamped_through(ctx, doc, history_bound(doc))
}

/// [`stamped`] with the history read through `bound` ([`AverageInputs::stands`]), as the document
/// reads it for its average ([`event_bound`]).
pub(crate) fn stamped_through(
    ctx: &dyn PostingReads,
    doc: &Document,
    bound: MomentBound,
) -> Result<Option<crate::domain::average_stamp::CalcWarnings>> {
    crate::domain::average_stamp::stamped(doc, |prints| {
        match doc.header.read(PersonFields::F.employee)? {
            Some(e) => {
                AverageInputs::stands(ctx, &doc.org, e, bound, Some(AnyDocRef(doc.id)), prints)
            }
            None => Ok(false),
        }
    })
}

pub(crate) fn load_employee_opt(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
) -> Result<Option<Employee>> {
    let Some(id) = doc.header.read(PersonFields::F.employee)? else {
        return Ok(None);
    };
    match ctx.catalog_item_opt(&id.id())? {
        Some(item) if item.catalog_type == EMPLOYEE => Ok(Some(Employee::from_item(&item)?)),
        _ => Ok(None),
    }
}

pub(crate) fn check_absence(
    ctx: &dyn PostingReads,
    doc: &Document,
    errors: &mut Vec<FieldError>,
    must_be_employed_throughout: bool,
) -> Result<()> {
    let f = PersonFields::F;
    let (start, end) = (doc.header.read(f.start_date)?, doc.header.read(f.end_date)?);
    if let (Some(s), Some(e)) = (start, end)
        && e < s
    {
        errors.push(FieldError::new(
            f.end_date.name(),
            "Дата закінчення раніша за дату початку",
        ));
        return Ok(());
    }
    // A call-up without an end date runs on (ч. 3 ст. 119 КЗпП).
    let end = end.or_else(|| {
        (doc.doc_type == crate::hr::queries::employment::doc_types::MILITARY_CALL_UP)
            .then_some(crate::hr::queries::employment::OPEN_END)
    });
    let (Some(emp), Some(start), Some(end)) = (
        header_employee(ctx, &doc.org, doc.header.read(f.employee)?, errors)?,
        start,
        end,
    ) else {
        return Ok(());
    };
    let tl = Timeline::load(ctx, &doc.org, &emp)?;
    let employed = if must_be_employed_throughout {
        tl.employed_throughout(start, end)
    } else {
        tl.is_employed_on(start)
    };
    if !employed {
        errors.push(FieldError::new(
            f.start_date.name(),
            format!(
                "Працівник «{}» не працює в організації протягом {}–{}",
                emp.name,
                fmt_date(start),
                fmt_date(end)
            ),
        ));
    }
    let others = Absences::load_of(ctx, &doc.org, &[emp.id], Some(AnyDocRef(doc.id)))?;
    for a in others.overlapping(&emp.id, start, end) {
        errors.push(FieldError::new(
            f.start_date.name(),
            format!(
                "Період перетинається з документом {} ({}, {})",
                a.number,
                a.kind.label(),
                a.period_text()
            ),
        ));
    }
    Ok(())
}

/// Copies the withholdings of the only employee of a separate accrual document to the header.
pub(crate) fn put_withholdings(doc: &mut Document) {
    let row = doc.rows(crate::payroll::T_TAXES).first().cloned();
    if let Some(t) = row {
        for k in ["pdfo", "militaryLevy", "toPay"] {
            if let Some(v) = t.get(k) {
                doc.header.insert(k.to_string(), v.clone());
            }
        }
    }
}
