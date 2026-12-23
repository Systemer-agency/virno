//! Shared parts of the payroll print forms: the average earnings blocks (vacation and dismissal
//! orders, the sick pay calculation) and the order for a payroll document that has no standard form
//! (with the mandatory details of ст. 9 Закону № 996-XIV).

use chrono::NaiveDate;
use engine::prelude::*;
use print::data::{self, Align, Col, Table};
use print::format;

use crate::hr::Employee;
use crate::hr::Timeline;
use crate::payroll::calc::average::{Average, AverageMonth};
use crate::payroll::print::traced;
use crate::print::common::{
    accountant_signatures, head_signature, hryvnias, person, rate_text, source, terms_on,
};
use kernel::trace::Trace;

/// The base period table of an Order 100 average computed again (for a version without a trace):
/// earnings and days by month.
pub(crate) fn months_table_100(months: &[AverageMonth]) -> Value {
    let mut t = Table::new(vec![
        Col::text("Місяць розрахункового періоду", 1),
        Col::fixed("Календарних днів", 20, Align::Right),
        Col::fixed("Святкових днів", 20, Align::Right),
        Col::fixed(
            "Днів хвороби, відпусток без збереження зарплати",
            34,
            Align::Right,
        ),
        Col::fixed("Враховано днів", 20, Align::Right),
        Col::fixed("Заробіток, грн", 24, Align::Right),
    ])
    .size(75);
    let (mut cal, mut hol, mut exc, mut days, mut sum) = (0u32, 0u32, 0u32, 0u32, Amount::ZERO);
    for m in months {
        cal += m.calendar_days;
        hol += m.holidays;
        exc += m.excluded_days;
        days += m.days;
        sum += m.counted;
        t.row(vec![
            month_cell(m),
            m.calendar_days.to_string(),
            m.holidays.to_string(),
            m.excluded_days.to_string(),
            m.days.to_string(),
            format::amount(m.counted),
        ]);
    }
    t.bold_row(vec![
        "Разом".to_string(),
        cal.to_string(),
        hol.to_string(),
        exc.to_string(),
        days.to_string(),
        format::amount(sum),
    ]);
    t.fit_width(data::PORTRAIT_WIDTH_MM);
    t.to_json()
}

/// `липень 2025 р.`, with the days when the month is incomplete (`з 09.02.2025`).
pub(crate) fn month_cell(m: &AverageMonth) -> String {
    let label = format::period(m.period);
    if m.from != m.period.first_day() {
        format!("{label} (з {})", format::date(m.from))
    } else {
        label
    }
}

/// Lines of an average: the earnings, the days and the daily average, or the calculation from
/// the salary when there were no earnings.
pub(crate) fn average_lines(avg: &Average, salary: Amount, rate: Decimal) -> Value {
    if avg.by_salary {
        let months = match avg.order {
            crate::payroll::calc::average::Order::O100 => 12,
            crate::payroll::calc::average::Order::O100Other
            | crate::payroll::calc::average::Order::O1266 => 1,
        };
        let days_label = match avg.order {
            crate::payroll::calc::average::Order::O100 => "календарних днів року без святкових",
            crate::payroll::calc::average::Order::O100Other => "робочих днів місяця",
            crate::payroll::calc::average::Order::O1266 => "календарних днів місяця",
        };
        return json!([
            ["Оклад", hryvnias(salary)],
            ["Ставка", rate_text(rate)],
            [
                format!(
                    "Середньоденна заробітна плата: оклад × ставка × {months} : {} {days_label}",
                    avg.days
                ),
                hryvnias(avg.daily)
            ],
        ]);
    }
    let mut lines = vec![
        json!(["Заробіток за розрахунковий період", hryvnias(avg.earnings)]),
        json!([
            "Кількість днів розрахункового періоду",
            avg.days.to_string()
        ]),
    ];
    match avg.capped_from {
        Some(before) => {
            lines.push(json!([
                format!(
                    "Середньоденна заробітна плата: {} : {}",
                    format::amount(avg.earnings),
                    avg.days
                ),
                hryvnias(before)
            ]));
            lines.push(json!([
                format!("Середньоденна з обмеженням ({})", avg.cap_reason),
                hryvnias(avg.daily)
            ]));
        }
        None => lines.push(json!([
            format!(
                "Середньоденна заробітна плата: {} : {}",
                format::amount(avg.earnings),
                avg.days
            ),
            hryvnias(avg.daily)
        ])),
    }
    Value::Array(lines)
}

/// The base period of an average (`з 01.07.2024 по 30.06.2025`).
pub(crate) fn base_period_text(avg: &Average) -> String {
    match avg.from {
        Some(from) => format!("з {} по {}", format::date(from), format::date(avg.to)),
        None => String::new(),
    }
}

/// Recomputes the document's Order 100 average with its base months; `None` if it no longer matches
/// the stored daily average, and then the stored calculation text is printed instead.
fn average_100(
    ctx: &ReadCtx<'_>,
    doc: &Document,
    emp: &Employee,
    at: NaiveDate,
) -> Result<Option<(Average, Vec<AverageMonth>)>> {
    // The vacation reads its history through the eve of the vacation, as it did when posted.
    let avg = crate::hr::document_average_100(ctx, doc, emp, at)?;
    let months = avg.parts.months.clone();
    let stored = doc.header.opt_amount("avgDaily")?;
    Ok((stored == Some(avg.daily)).then_some((avg, months)))
}

/// The unrounded daily average of an Order 100 document, for the products a form prints
/// («728,767123… × 5»). It comes from the stored `avgDaily` trace of the printed version. For a
/// version without one, it is the recomputed average if that still gives the document's daily
/// average, and otherwise the document's daily average to the kopeck.
pub(crate) fn exact_daily(
    ctx: &PrintCtx<'_>,
    doc: &Document,
    emp: &Employee,
    at: NaiveDate,
) -> Result<Decimal> {
    if let Some(d) = traced::field(ctx, doc, "avgDaily")?
        .as_ref()
        .and_then(traced::unrounded)
    {
        return Ok(d);
    }
    if let Some((avg, _)) = average_100(ctx, doc, emp, at)? {
        return Ok(avg.daily_exact());
    }
    Ok(doc.header.get_amount("avgDaily")?.decimal())
}

/// The calculation block of an Order 100 average, from the stored `avgDaily` trace of the printed
/// version: the month table, the lines, and the norms of the average and of the payments by it
/// (`pays`). For a version without a trace it is computed again and marked with
/// [`traced::RECOMPUTED_NOTE`].
pub(crate) fn average_block(
    ctx: &PrintCtx<'_>,
    doc: &Document,
    emp: &Employee,
    tl: &Timeline,
    at: NaiveDate,
    pays: &[Option<Trace>],
) -> Result<Value> {
    if let Some(avg) = traced::field(ctx, doc, "avgDaily")? {
        let mut norms = vec![&avg];
        norms.extend(pays.iter().flatten());
        return Ok(traced::average_block(ctx.app(), &avg, &norms, doc.date));
    }
    let terms = terms_on(tl, emp, at);
    Ok(match average_100(ctx, doc, emp, at)? {
        Some((avg, months)) => json!({
            "basePeriod": base_period_text(&avg),
            "months": if avg.by_salary { Value::Null } else { months_table_100(&months) },
            "lines": average_lines(&avg, terms.salary, terms.rate.value()),
            "text": "",
            "norms": "",
            "recomputed": traced::RECOMPUTED_NOTE,
        }),
        None => json!({
            "basePeriod": "",
            "months": Value::Null,
            "lines": [["Середньоденна заробітна плата", hryvnias(doc.header.get_amount("avgDaily")?)]],
            "text": doc.header.text_of(
                "calculation",
                &ctx.app().doc_field_label(&doc.doc_type, None, "calculation"),
            )?,
            "norms": "",
            "recomputed": traced::RECOMPUTED_NOTE,
        }),
    })
}

const ORDER_TYP: &str = include_str!("../../../templates/payroll_order.typ");

/// Data of the generic order / calculation template.
pub(crate) struct OrderData {
    pub(crate) title: &'static str,
    /// `true`: «НАКАЗ (РОЗПОРЯДЖЕННЯ)» with the subject; `false`: a calculation titled `title`.
    pub(crate) is_order: bool,
    pub(crate) subject: String,
    pub(crate) subtitle: String,
    pub(crate) employee: Value,
    pub(crate) department: String,
    pub(crate) lines: Vec<Value>,
    pub(crate) sections: Vec<Value>,
    pub(crate) words: String,
    pub(crate) words_label: &'static str,
    pub(crate) head: bool,
    /// The signatures under the text. If `Null`, they are those of the accounting department when
    /// the form has a calculation ([`OrderData::calc`]), and none otherwise.
    pub(crate) signatures: Value,
    /// The form has an accounting department calculation (amounts, an average), so «Розрахунок
    /// склав / Перевірив» goes under it. A calculation (`is_order == false`) has one; an order only
    /// when it says so: the mobilization order, without any amount, must not end with «Розрахунок
    /// склав: Бухгалтер».
    pub(crate) calc: bool,
}

impl OrderData {
    pub(crate) fn new(title: &'static str, is_order: bool) -> Self {
        OrderData {
            title,
            is_order,
            subject: String::new(),
            subtitle: String::new(),
            employee: Value::Null,
            department: String::new(),
            lines: Vec::new(),
            sections: Vec::new(),
            words: String::new(),
            words_label: "Сума",
            head: true,
            signatures: Value::Null,
            calc: !is_order,
        }
    }

    pub(crate) fn line(&mut self, label: &str, value: impl Into<String>, caption: Option<&str>) {
        self.lines.push(json!([label, value.into(), caption]));
    }

    pub(crate) fn build(self, ctx: &PrintCtx<'_>, doc: &Document) -> Result<PrintSource> {
        let org = ctx.organization(&doc.org, doc.date)?;
        let data = json!({
            "frame": data::document_frame(ctx, doc, self.title),
            "org": org,
            "isOrder": self.is_order,
            "title": self.title,
            "subject": self.subject,
            "subtitle": self.subtitle,
            "number": doc.number,
            "date": format::date(doc.date),
            "employee": self.employee,
            "department": self.department,
            "lines": self.lines,
            "sections": self.sections,
            "words": self.words,
            "wordsLabel": self.words_label,
            "head": if self.head { head_signature(&org) } else { Value::Null },
            "signatures": match self.signatures {
                Value::Null if self.calc => accountant_signatures(&org),
                Value::Null => Value::Null,
                s @ (Value::Bool(_)
                | Value::Number(_)
                | Value::String(_)
                | Value::Array(_)
                | Value::Object(_)) => s,
            },
        });
        Ok(source(
            ORDER_TYP,
            data,
            data::document_file_name(self.title, doc),
        ))
    }
}

pub(crate) fn employee_block(
    ctx: &ReadCtx<'_>,
    doc: &Document,
    at: chrono::NaiveDate,
) -> Result<(Value, String)> {
    let Some(id) = doc.header.get_id("employee")? else {
        return Ok((Value::Null, String::new()));
    };
    let emp = Employee::load(ctx, &id)?;
    let tl = Timeline::load(ctx, &doc.org, &emp)?;
    let terms = terms_on(&tl, &emp, at);
    let department = match terms.division.or(emp.division) {
        Some(d) => ctx
            .catalog_item_opt(&d)?
            .map(|c| c.name)
            // saturate: print: a missing or unreadable value prints as a blank cell (the document
            // was checked when posted)
            .unwrap_or_default(),
        None => String::new(),
    };
    Ok((person(ctx, &emp, &terms)?, department))
}
