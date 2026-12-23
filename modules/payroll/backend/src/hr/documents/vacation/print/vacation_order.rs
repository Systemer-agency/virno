//! `hr.vacation_order` — «Наказ (розпорядження) про надання відпустки» (типова форма № П-3, наказ
//! Держкомстату України від 05.12.2008 № 489), document `hr.vacation`: the order and the
//! calculation of the vacation pay based on the average earnings of Порядок № 100.

use crate::hr::print::common::data_value;
use chrono::NaiveDate;
use engine::prelude::*;
use engine::typed::TypedRow;
use print::data::{self, Align, Col, Table};
use print::format;
use serde::Serialize;

use crate::hr::documents::vacation::{
    VacationHeader, VacationKind, VacationPartRow, VacationTables,
};

use crate::hr::model::catalogs::employee::{Employee, VacationRightKind, vacation_right_rows};
use crate::hr::queries::employment::{Timeline, doc_types};
use crate::payroll::traced;
use crate::payroll::{average_block, exact_daily};
use crate::print::common::{
    accountant_signatures, date_quoted, employee_of, expect_document, form_ref_489, head_signature,
    hryvnias, org_block, person, source, terms_on,
};

pub const VACATION_ORDER: &str = "hr.vacation_order";

const VACATION_TYP: &str = include_str!("../../../../../templates/vacation_order.typ");

/// «За період роботи з … по …» of П-3: the working years to which the document itself charged the
/// days (header `workYearFrom` / `workYearTo` and the table `parts`, filled by
/// [`crate::hr::documents::vacation::rights::fill_vacation_parts`]), so the order shows the same
/// years as the posting of `hr.vacation_days`. With several working years, the second value lists
/// each one with its days. A vacation that writes off no days (without saving the pay, study,
/// childcare) leaves the line empty; the template shows the line for the annual vacations only.
fn work_years_of(doc: &Document) -> Result<(String, Vec<String>)> {
    let f = VacationHeader::F;
    let (Some(from), Some(to)) = (
        doc.header.read(f.work_year_from)?,
        doc.header.read(f.work_year_to)?,
    ) else {
        return Ok((String::new(), Vec::new()));
    };
    let span = format!("з {} по {}", date_quoted(from), date_quoted(to));
    let parts = doc.rows(VacationTables::F.parts.name());
    if parts.len() < 2 {
        return Ok((span, Vec::new()));
    }
    let p = VacationPartRow::F;
    let mut lines = Vec::new();
    for r in parts {
        let (Some(a), Some(b)) = (r.read(p.work_year_from)?, r.read(p.work_year_to)?) else {
            continue;
        };
        // saturate: print: a missing or unreadable value prints as a blank cell (the document was
        // checked when posted)
        let days = r.read(p.days)?.unwrap_or_default().decimal().normalize();
        // A fraction governs the genitive singular: «2,5 календарного дня».
        let unit = match days.trunc().to_string().parse::<u64>() {
            Ok(n) if days.fract().is_zero() => print::words::plural(
                n,
                ["календарний день", "календарні дні", "календарних днів"],
            ),
            _ => "календарного дня",
        };
        lines.push(format!(
            "{}: з {} по {} — {} {unit}",
            // saturate: print: a missing or unreadable value prints as a blank cell (the document was
            // checked when posted)
            crate::hr::queries::vacation_rights::kind_label(&r.read(p.kind)?.unwrap_or_default()),
            format::date(a),
            format::date(b),
            format::decimal(days, 0, 2),
        ));
    }
    Ok((span, lines))
}

/// How the order names the additional Chornobyl leave: its duration (14 working days, converted to
/// calendar days by the parameter `hr.chornobyl_leave_days`; Закон «Про відпустки» ч. 1 ст. 5;
/// Порядок № 936 п. 4 пп. 9) and the ground of the card right in force on the start (п. 22 ч. 1
/// ст. 20 for category 1, п. 1 ч. 1 ст. 21 for category 2, п. 3 ч. 3 ст. 30 for a parent). With no
/// right in force, all three are listed
/// ([`crate::hr::model::catalogs::employee::CHORNOBYL_GROUNDS_ALL`]).
fn chornobyl_text(ctx: &ReadCtx<'_>, emp: &Employee, start: NaiveDate) -> Result<String> {
    let calendar = crate::hr::model::norms::keys::CHORNOBYL_LEAVE_DAYS
        .on(ctx, start)?
        .get();
    let mut grounds: Vec<&'static str> = Vec::new();
    if let Some(item) = ctx.catalog_item_opt(&emp.id)? {
        for r in vacation_right_rows(&item)? {
            let Some(ground) = r.kind.and_then(VacationRightKind::chornobyl_ground) else {
                continue;
            };
            if r.from.is_some_and(|f| f > start) || r.to.is_some_and(|t| t < start) {
                continue;
            }
            if !grounds.contains(&ground) {
                grounds.push(ground);
            }
        }
    }
    let grounds = if grounds.is_empty() {
        crate::hr::model::catalogs::employee::CHORNOBYL_GROUNDS_ALL.to_string()
    } else {
        grounds.join(", ")
    };
    let unit = print::words::plural(
        // saturate: print: a missing or unreadable value prints as a blank cell (the document was
        // checked when posted)
        u64::try_from(calendar).unwrap_or_default(),
        ["календарний день", "календарні дні", "календарних днів"],
    );
    Ok(format!(
        "{} строком 14 робочих днів ({calendar} {unit}) ({grounds} Закону України «Про статус і соціальний захист громадян, які постраждали внаслідок Чорнобильської катастрофи»)",
        VacationKind::Chornobyl.order_text()
    ))
}

/// How the order names the annual additional vacation: by the text of the right
/// ([`VacationRightKind::order_text`]) for the ground the employee chose (ч. 1 ст. 10 Закону «Про
/// відпустки»). For the collective agreement and the other leaves of the law it adds the «Підстава»
/// of the card right in force on the start. A document without a ground (an older one) gets the
/// word «додаткова», as the form asks.
fn additional_text(
    ctx: &ReadCtx<'_>,
    doc: &Document,
    emp: &Employee,
    start: NaiveDate,
) -> Result<String> {
    let Some(ground) = doc.header.read(VacationHeader::F.additional_ground)? else {
        return Ok(VacationKind::Additional.order_text().to_string());
    };
    let right = ground.right();
    let basis = match ctx.catalog_item_opt(&emp.id)? {
        Some(item) => vacation_right_rows(&item)?
            .into_iter()
            .filter(|r| r.kind == Some(right))
            .filter(|r| r.from.is_none_or(|f| f <= start) && r.to.is_none_or(|t| t >= start))
            .find_map(|r| r.basis),
        None => None,
    };
    Ok(match right.order_text(basis.as_deref()) {
        Some(text) => text,
        None => VacationKind::Additional.order_text().to_string(),
    })
}

/// The print form of «Відпустка»: типова форма № П-3 with the calculation of the vacation pay.
pub struct VacationOrder;

/// Data for the vacation order template (П-3).
#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
struct VacationOrderData {
    frame: Value,
    form_ref: Value,
    org: Value,
    number: String,
    date: String,
    employee: Value,
    kind: String,
    /// Whether to print the line «за період роботи», which only the annual vacations have
    /// ([`VacationKind::for_work_year`]).
    for_work_year: bool,
    work_year_caption: &'static str,
    work_year: Value,
    work_years: Value,
    days: String,
    from: String,
    to: String,
    basis: String,
    head: Value,
    calc: Value,
}

impl PrintForm for VacationOrder {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(VACATION_ORDER, "Наказ про надання відпустки (П-3)")
            .document(doc_types::VACATION)
            .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let doc = expect_document(input, "Наказ про надання відпустки")?;
        let title = "Наказ про надання відпустки";
        let org = ctx.organization(&doc.org, doc.date)?;
        let emp = employee_of(ctx, doc)?;
        let tl = Timeline::load(ctx, &doc.org, &emp)?;
        let f = VacationHeader::F;
        let start = doc.header.read_req(f.start_date)?;
        let end = doc.header.read_req(f.end_date)?;
        // A blank kind means the annual main vacation, which is paid.
        let kind = doc.header.read(f.vacation_kind)?;
        let unpaid = !kind.is_none_or(VacationKind::is_paid);
        // saturate: print: a blank kind is the annual main vacation, the default of the field
        let kind = kind.unwrap_or(VacationKind::Annual);
        let kind_text = match kind {
            VacationKind::Chornobyl => chornobyl_text(ctx, &emp, start)?,
            VacationKind::Additional => additional_text(ctx, doc, &emp, start)?,
            VacationKind::Veteran
            | VacationKind::Birth
            | VacationKind::Adoption
            | VacationKind::Annual
            | VacationKind::Children
            | VacationKind::Study
            | VacationKind::Unpaid
            | VacationKind::UnpaidMandatory
            | VacationKind::Childcare
            | VacationKind::Childcare6
            | VacationKind::Creative
            | VacationKind::CreativeUnpaid
            | VacationKind::UnpaidStudy
            | VacationKind::UnpaidMartial
            | VacationKind::UnpaidMartialIdp
            | VacationKind::UnpaidOther => kind.order_text().to_string(),
        };
        let (work_year, work_years) = work_years_of(doc)?;
        // saturate: print: a missing or unreadable value prints as a blank cell (the document was
        // checked when posted)
        let days = doc.header.read(f.days)?.unwrap_or_default().get();
        let terms = terms_on(&tl, &emp, start);
        let calc = if unpaid {
            Value::Null
        } else {
            let mut by_month = Table::new(vec![
                Col::text("Місяць, на який припадає відпустка", 1),
                Col::fixed("Дні відпустки", 44, Align::Center),
                Col::fixed("Календарних днів", 20, Align::Right),
                Col::fixed("Середньоденна, грн", 24, Align::Right),
                Col::fixed("Сума, грн", 24, Align::Right),
            ])
            .size(75);
            // Prints the unrounded daily average, so that days × average gives the sum of the month
            // («659,154929…», not «659,15», whose product is 9 228,10).
            let daily = engine::format::amount_exact(exact_daily(ctx, doc, &emp, start)?);
            let mut total = Amount::ZERO;
            for r in doc.rows(crate::payroll::T_ACCRUALS) {
                let amount = r.get_amount("amount")?;
                total += amount;
                let period: Period = r
                    .get_period("actionPeriod")?
                    .unwrap_or_else(|| Period::of(start));
                let range = match (r.get_date("dateFrom")?, r.get_date("dateTo")?) {
                    (Some(a), Some(b)) => format::date_range(a, b),
                    _ => String::new(),
                };
                by_month.row(vec![
                    format::period(period),
                    range,
                    r.get_i64("days")?.to_string(),
                    daily.clone(),
                    format::amount(amount),
                ]);
            }
            by_month.bold_row(vec![
                "Разом".into(),
                String::new(),
                days.to_string(),
                String::new(),
                format::amount(total),
            ]);
            by_month.fit_width(data::PORTRAIT_WIDTH_MM);
            // The average and the vacation pay of the stored explanation of the printed version.
            let pay = traced::field(ctx, doc, f.amount.name())?;
            let mut block = average_block(ctx, doc, &emp, &tl, start, &[pay])?;
            block["accruals"] = by_month.to_json();
            block["totals"] = json!([
                [
                    "Нарахована оплата відпустки",
                    // saturate: print: a missing or unreadable value prints as a blank cell (the document was
                    // checked when posted)
                    hryvnias(doc.header.read(f.amount)?.unwrap_or_default())
                ],
                [
                    "Утримано ПДФО",
                    // saturate: print: a missing or unreadable value prints as a blank cell (the document was
                    // checked when posted)
                    hryvnias(doc.header.read(f.pdfo)?.unwrap_or_default())
                ],
                [
                    "Утримано військовий збір",
                    // saturate: print: a missing or unreadable value prints as a blank cell (the document was
                    // checked when posted)
                    hryvnias(doc.header.read(f.military_levy)?.unwrap_or_default())
                ],
                [
                    "До виплати",
                    // saturate: print: a missing or unreadable value prints as a blank cell (the document was
                    // checked when posted)
                    hryvnias(doc.header.read(f.to_pay)?.unwrap_or_default())
                ],
            ]);
            block["signatures"] = accountant_signatures(&org);
            block
        };
        let data = data_value(&VacationOrderData {
            frame: data::document_frame(ctx, doc, title),
            form_ref: form_ref_489("П-3"),
            org: org_block(&org),
            number: doc.number.clone(),
            date: format::date(doc.date),
            employee: person(ctx, &emp, &terms)?,
            kind: kind_text,
            for_work_year: kind.for_work_year(),
            // Under ст. 19 the leave is for a calendar year.
            work_year_caption: if kind == VacationKind::Children {
                "календарний рік, за який надається відпустка"
            } else {
                "робочий рік, за який надається відпустка"
            },
            work_year: json!(work_year),
            work_years: json!(work_years),
            days: days.to_string(),
            from: date_quoted(start),
            to: date_quoted(end),
            // «Документ-підстава» (заява, довідка-виклик), or else the comment of the document
            basis: doc
                .header
                .read(f.basis_doc)?
                .map(|b| b.trim().to_string())
                .filter(|b| !b.is_empty())
                .unwrap_or_else(|| doc.comment.trim().to_string()),
            head: head_signature(&org),
            calc,
        });
        Ok(source(
            VACATION_TYP,
            data,
            data::document_file_name(title, doc),
        ))
    }
}
