//! Fills a month's payroll documents (`payroll.calculate`) with the accruals of the month or of its
//! first half, generated from HR orders, time sheets and accrual kinds. Rows the user entered by
//! hand are kept.

use engine::prelude::*;
use engine::typed::Kind as _;

use crate::hr::Timeline;
use crate::payroll::calc::{self, ACCRUAL_DOC, AccrualRow, Env, T_ACCRUALS, doc_period};
use crate::payroll::documents::interim::ADVANCE_DOC;
use crate::payroll::documents::payroll_accrual::model::{AccrualLine, PayrollAccrualHeader};
use crate::payroll::documents::salary_advance;
use engine::document::fill::{self, FilledTable, Generated, RowKey};
use engine::kinds;
use engine::typed::{AnyDocRef, Ref, TypedRow};

use crate::payroll::model::catalogs::accrual_kind::{AccrualKindItem, Kinds, Method};

/// What [`calculate`] and [`preview`] fill.
#[derive(Debug, Clone)]
pub struct MonthPayroll {
    pub org: Id,
    pub period: Period,
    /// Calculate the first half of the month (`payroll.salary_advance`) instead of the whole month.
    pub first_half: bool,
}

/// The document of a type for a month to fill: the posted one, otherwise the latest draft.
fn existing(ctx: &ReadCtx<'_>, doc_type: &str, org: &Id, p: Period) -> Result<Option<Document>> {
    let mut filter = DocFilter {
        org: Some(*org),
        types: Some(vec![doc_type.into()]),
        include_deleted: Some(false),
        ..Default::default()
    };
    // Filters by the month of the document: the key `period`, which every payroll and personnel
    // type with a month has.
    filter.where_.push(engine::typed::KeyFilter::named(
        "period",
        engine::typed::KeyCond::Eq(json!(p.to_string())),
    ));
    let mut of_period = ctx.all_documents(&filter)?;
    if let Some(i) = of_period.iter().position(Document::is_posted) {
        return Ok(Some(of_period.swap_remove(i)));
    }
    Ok(of_period.into_iter().next())
}

/// The month's payroll document (with `first_half`, the accrual for the first half of the month),
/// filled and recalculated but not saved. It is the posted document of the month, else its latest
/// draft, else a new one.
fn filled(ctx: &mut WriteCtx<'_>, p: &MonthPayroll) -> Result<Document> {
    let period = p.period;
    ctx.catalog_item_of(engine::kinds::Organization::CODE, &p.org)
        .map_err(|_| Error::field("org", "Організацію не знайдено"))?;
    let doc_type = if p.first_half {
        ADVANCE_DOC
    } else {
        ACCRUAL_DOC
    };
    let mut doc = match existing(&ctx.read(), doc_type, &p.org, period)? {
        Some(d) => d,
        None => ctx.new_document(doc_type, &p.org, None)?,
    };
    doc.header.write(PayrollAccrualHeader::F.period, period);
    if !period.contains(doc.date) {
        doc.date = if p.first_half {
            salary_advance::first_half_end(period)
        } else {
            period.last_day()
        };
    }
    fill_rows(&ctx.read(), &mut doc, p.first_half)?;
    ctx.recalc_document(doc)
}

/// Fills and saves the month's payroll document (`payroll.calculate`; a posted one is reposted),
/// posts it with `post`: the receipt of the saved document, with the warnings of its posting.
pub fn calculate(ctx: &mut WriteCtx<'_>, p: &MonthPayroll, post: bool) -> Result<DocReceipt> {
    let doc = filled(ctx, p)?;
    let doc = ctx.save_document(doc, post)?;
    DocReceipt::posted(ctx, &doc, Vec::new())
}

/// The month's payroll document filled as [`calculate`] would save it, unsaved
/// (`payroll.preview`).
pub fn preview(ctx: &mut WriteCtx<'_>, p: &MonthPayroll) -> Result<Value> {
    let doc = filled(ctx, p)?;
    ctx.document_json(&doc)
}

/// The «Нарахування» rows that a fill produces and the core merges. A row's key is the employee,
/// the kind, the month of action (blank means the month of the document), the dates and the source
/// document. A row the user entered stays among the employee's rows.
pub const ACCRUALS_FILLED: FilledTable =
    FilledTable::new(T_ACCRUALS, accrual_key).grouped(accrual_group);

/// The rule that fills a payroll document (the origin of its generated rows).
pub const FILL_RULE: &str = "payroll.accrual_fill";

/// The key of a «Нарахування» row ([`ACCRUALS_FILLED`]).
pub fn accrual_key(doc: &Document, r: &Row) -> Result<Option<RowKey>> {
    let f = AccrualLine::F;
    let action = match r.read(f.action_period)? {
        Some(a) => Some(a),
        None => doc_period(doc)?,
    };
    let (Some(employee), Some(kind), Some(action)) = (r.read(f.employee)?, r.read(f.kind)?, action)
    else {
        return Ok(None);
    };
    Ok(Some(key_of(
        employee,
        kind,
        action,
        r.read(f.date_from)?,
        r.read(f.date_to)?,
        r.read(f.source_doc)?.map(|d| AnyDocRef(d.id())),
    )))
}

fn key_of(
    employee: Ref<kinds::Employee>,
    kind: Ref<AccrualKindItem>,
    action: Period,
    from: Option<chrono::NaiveDate>,
    to: Option<chrono::NaiveDate>,
    source: Option<AnyDocRef>,
) -> RowKey {
    RowKey::of([
        employee.to_string(),
        kind.to_string(),
        action.to_string(),
        RowKey::part(from),
        RowKey::part(to),
        RowKey::part(source.map(|d| d.id())),
    ])
}

/// The key of a typed accrual row.
fn row_key(r: &AccrualRow) -> RowKey {
    key_of(
        Ref::new(r.employee),
        Ref::new(r.kind),
        r.action,
        r.from,
        r.to,
        r.source.map(AnyDocRef),
    )
}

/// The row a recalculation derives (an indexation row, a top-up to the minimum wage) by `rule`.
pub fn derived(row: &AccrualRow, rule: &str) -> Row {
    fill::derived(row.to_row(), row_key(row), rule)
}

fn accrual_group(r: &Row) -> Result<Option<String>> {
    Ok(r.read(AccrualLine::F.employee)?.map(|e| e.id().to_string()))
}

/// Whether `r` is a row that the recalculation derives by the method `method` for month `p`: an
/// indexation row or a top-up to the minimum wage. A blank month of action means the month of the
/// document.
pub(crate) fn is_derived_of(kinds: &Kinds, r: &Row, method: Method, p: Period) -> Result<bool> {
    Ok(kinds.of_row(r)?.is_some_and(|k| k.method == method)
        && match r.read(AccrualLine::F.action_period)? {
            Some(a) => a == p,
            None => true,
        })
}

/// Puts the rows that the recalculation derives (`new`, one per employee) into `rows` in place of
/// the previous ones (`old`). An employee's previous row is replaced in place, a new row goes after
/// the employee's last row, and a row no longer due is removed, so the other rows keep their places
/// and indices.
pub(crate) fn place_derived(
    rows: &mut Vec<Row>,
    old: &dyn Fn(&Row) -> Result<bool>,
    new: Vec<(Id, AccrualRow)>,
    rule: &str,
) -> Result<()> {
    let employee =
        |r: &Row| -> Result<Option<Id>> { Ok(r.read(AccrualLine::F.employee)?.map(|e| e.id())) };
    let mut new: Vec<Option<(Id, AccrualRow)>> = new.into_iter().map(Some).collect();
    let mut i = 0;
    while i < rows.len() {
        if !old(&rows[i])? {
            i += 1;
            continue;
        }
        let emp = employee(&rows[i])?;
        match new
            .iter_mut()
            .find(|n| n.as_ref().is_some_and(|(e, _)| Some(*e) == emp))
            .and_then(Option::take)
        {
            Some((_, row)) => {
                rows[i] = derived(&row, rule);
                i += 1;
            }
            None => {
                rows.remove(i);
            }
        }
    }
    for (emp, row) in new.into_iter().flatten() {
        // After the last row of the employee, at the end without one.
        let mut at = rows.len();
        for (p, r) in rows.iter().enumerate().rev() {
            if employee(r)? == Some(emp) {
                at = p + 1;
                break;
            }
        }
        rows.insert(at, derived(&row, rule));
    }
    Ok(())
}

/// The generated row for a typed accrual row of `doc` (`rule` is the rule that produces it).
pub fn generated(row: &AccrualRow, rule: &str) -> Generated {
    Generated::new(row.to_row(), row_key(row), rule)
}

/// Fills the accruals of [doc] from HR orders, time sheets and accrual kinds; nothing is saved.
/// [doc] is the month's payroll or, with `first_half`, the accrual for the first half of the month.
/// The fill produces only generated rows, and the core merges them: the rows of the previous fill
/// are replaced (a bonus of an incentive order is not added twice), and the rows the accountant
/// entered or changed stay. `payroll.calculate` and the form's command «Заповнити»
/// (`payroll.payrollAccrual.fill`) share this function. On a posted document the command
/// recalculates it in place: the document is reposted when it is saved.
pub fn fill_rows(ctx: &dyn PostingReads, doc: &mut Document, first_half: bool) -> Result<()> {
    let read = ctx;
    let period = period_of(doc)?;
    let env = Env::load(read, doc.org)?;
    let rows = if first_half {
        salary_advance::generate(&env, period)?
    } else {
        calc::generate(&env, period, doc)?
    };
    let generated: Vec<Generated> = rows.iter().map(|r| generated(r, FILL_RULE)).collect();
    fill::merge_into(doc, &ACCRUALS_FILLED, generated)?;
    if doc.rows(T_ACCRUALS).is_empty()
        && (first_half
            || crate::payroll::documents::interim::load_month(read, &doc.org, period)?.is_empty())
    {
        return Err(no_staff_error(
            read,
            &doc.org,
            no_staff(period, first_half),
        )?);
    }
    Ok(())
}

/// The month of an accrual. A blank month is an error of its field; the command's check and the
/// fill read it the same way.
fn period_of(doc: &Document) -> Result<Period> {
    doc_period(doc)?.ok_or_else(|| Error::field("header.period", "Вкажіть місяць нарахування"))
}

/// The kinds of errors that pressing «Заповнити» on an accrual can return
/// (`DocumentType::fill_press_refusals`). `NO_STAFF`: nobody worked in the month although somebody
/// was hired by its end (and dismissed before it, [`fill_rows`]). `NOT_HIRED`: the same, with the
/// staff never hired named.
pub const PRESS_REFUSALS: &[&str] = &[NO_STAFF, NOT_HIRED];

/// The error kind for a month without accruals.
const NO_STAFF: &str = "NO_STAFF";
/// The error kind for a month without accruals that names the staff never hired.
const NOT_HIRED: &str = "NOT_HIRED";

/// The error message for a month without accruals.
fn no_staff(period: Period, first_half: bool) -> String {
    format!(
        "За {} немає нарахувань: в організації немає працівників, які працювали в цьому {}",
        period.label_ua(),
        if first_half {
            "місяці до 15 числа"
        } else {
            "місяці"
        }
    )
}

/// Checks whether «Заповнити» can run for the month's payroll (or, with `first_half`, for the
/// accrual for its first half). This is the declared cheap check (`DocumentType::fill_check`): the
/// month is given, and somebody in the organization was hired by the end of the month (by the 15th
/// for the first half, [`Timeline::hired_by`]). The error is the same as in [`fill_rows`]. The case
/// where somebody was hired but nobody worked in the month is reported by the command when it is
/// pressed.
pub fn fill_check(ctx: &dyn engine::BoundedReads, doc: &Document, first_half: bool) -> Result<()> {
    let period = period_of(doc)?;
    let until = if first_half {
        salary_advance::first_half_end(period)
    } else {
        period.last_day()
    };
    if Timeline::hired_by(ctx, &doc.org, until)? {
        return Ok(());
    }
    Err(no_staff_error(ctx, &doc.org, no_staff(period, first_half))?)
}

/// The error for a month without accruals (`NO_STAFF`). It names the staff employees who were never
/// hired (no hire order and no «Дата прийняття» in the card, such as cards the setup wizard made
/// for salary debts) and says what to do: the calculation takes only hired employees (КЗпП ст. 24:
/// укладення трудового договору оформлюється наказом про прийняття на роботу).
/// `data.kind = "NOT_HIRED"` lets the client offer «Прийняття на роботу».
fn no_staff_error(ctx: &dyn engine::BoundedReads, org: &Id, message: String) -> Result<Error> {
    let not_hired = Timeline::never_hired(ctx, org)?;
    if not_hired.is_empty() {
        return crate::domain::refusal::refused(message, NO_STAFF);
    }
    let names: Vec<&str> = not_hired.iter().map(|e| e.name.as_str()).collect();
    Ok(Error::refused(
        format!(
            "{message}. Не прийнято на роботу: {}. Проведіть документ «Прийняття на роботу» \
             (Кадри) або, якщо працівника взято на облік з іншої програми, вкажіть «Дату \
             прийняття» в його картці",
            names.join(", ")
        ),
        serde_json::to_value(NotHiredData {
            kind: NOT_HIRED,
            employees: not_hired
                .iter()
                .map(|e| NotHiredEmployee {
                    id: e.id,
                    name: &e.name,
                })
                .collect(),
        })?,
    ))
}

/// The data of the refusal `NOT_HIRED`: the staff never hired, for «Прийняття на роботу».
#[derive(serde::Serialize)]
struct NotHiredData<'a> {
    kind: &'static str,
    employees: Vec<NotHiredEmployee<'a>>,
}

/// An employee never hired in the refusal `NOT_HIRED`.
#[derive(serde::Serialize)]
struct NotHiredEmployee<'a> {
    id: Id,
    name: &'a str,
}
