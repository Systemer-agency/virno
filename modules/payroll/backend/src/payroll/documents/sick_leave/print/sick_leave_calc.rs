//! `payroll.sick_leave_calc`, «Розрахунок допомоги по тимчасовій непрацездатності»: the default
//! print form of the document `payroll.sick_leave`.
//!
//! The calculation follows Порядок обчислення середньої заробітної плати (доходу, грошового
//! забезпечення) для розрахунку виплат за загальнообов'язковим державним соціальним страхуванням
//! (постанова КМУ від 26.09.2001 № 1266). It takes the earnings of the 12 calendar months before
//! the month of the disability, each month limited by the maximum ESV base, and divides them by the
//! calendar days of the base period without the days of sickness and leave without pay. The first
//! five days are paid at the employer's expense (абз. 2 ч. 2 ст. 15 Закону № 1105-XIV), the rest at
//! the expense of the Pension Fund of Ukraine; the employer assigns and pays both (ч. 1 і 3 ст. 22,
//! ст. 26: the Fund finances it on the заява-розрахунок, whose sum the form gives). The percentage
//! of the average follows the insurance tenure (ст. 17), and a tenure under six months caps the
//! benefit by the minimum wage (ч. 4 ст. 12).
//!
//! Mandatory details (Art. 9 of Law 996-XIV): the title, number and date, the organization, the
//! employee with the personnel number and position, the certificate (ЕЛН), the period, the
//! calculation, the total in words, and the positions and names of the accountants.

use chrono::Days;
use engine::prelude::*;
use print::data::{self, Align, Col, Table};
use print::{format, words};

use crate::hr::Employee;
use crate::hr::preview_inputs;
use crate::hr::{Timeline, doc_types};
use crate::hr::{calendar_days, split_by_month};
use crate::payroll::calc::average::AverageMonth;
use crate::payroll::documents::sick_leave::{
    IsolationPay, SickCause, SickLeaveHeader, full_pay::full_pay, isolation_pay,
};
use crate::payroll::domain::rules;
use crate::payroll::model::catalogs::accrual_kind::{
    Kinds, SICK_PERCENTS, SickPercent, kind_codes, sick_pay_percent_of,
};
use crate::payroll::model::rates;
use crate::payroll::print::common::{average_lines, base_period_text, month_cell};
use crate::payroll::print::traced;
use crate::print::common::{
    accountant_signatures, expect_document, hryvnias, kind_text, person, source, terms_on,
};
use engine::typed::{FieldSet, TypedRow};
use kernel::{Exact, Percent};

pub const SICK_LEAVE_CALC: &str = "payroll.sick_leave_calc";

const TEMPLATE: &str = include_str!("../../../../../templates/sick_leave_calc.typ");

/// The base period table of an Order 1266 average.
fn months_table_1266(months: &[AverageMonth]) -> Value {
    let mut t = Table::new(vec![
        Col::text("Місяць розрахункового періоду", 1),
        Col::fixed("Календарних днів", 18, Align::Right),
        Col::fixed(
            "Днів хвороби, відпусток без збереження заробітної плати",
            30,
            Align::Right,
        ),
        Col::fixed("Враховано днів", 18, Align::Right),
        Col::fixed("Заробіток, грн", 22, Align::Right),
        Col::fixed(
            "Максимальна величина бази нарахування ЄСВ, грн",
            24,
            Align::Right,
        ),
        Col::fixed("Враховано заробітку, грн", 24, Align::Right),
    ])
    .size(70);
    let (mut cal, mut exc, mut days) = (0u32, 0u32, 0u32);
    let (mut earned, mut counted) = (Amount::ZERO, Amount::ZERO);
    for m in months {
        cal += m.calendar_days;
        exc += m.excluded_days;
        days += m.days;
        earned += m.earnings;
        counted += m.counted;
        t.row(vec![
            month_cell(m),
            m.calendar_days.to_string(),
            m.excluded_days.to_string(),
            m.days.to_string(),
            format::amount(m.earnings),
            // saturate: print: a missing or unreadable value prints as a blank cell (the document
            // was checked when posted)
            m.max_base.map(format::amount).unwrap_or_default(),
            format::amount(m.counted),
        ]);
    }
    t.bold_row(vec![
        "Разом".into(),
        cal.to_string(),
        exc.to_string(),
        days.to_string(),
        format::amount(earned),
        String::new(),
        format::amount(counted),
    ]);
    t.fit_width(data::PORTRAIT_WIDTH_MM);
    t.to_json()
}

/// Payer of the first days (абз. 2 ч. 2 ст. 15 Закону № 1105-XIV).
pub const EMPLOYER_PAYER: &str = "За рахунок роботодавця";
/// Source from the 6th day: the employer pays at the expense of the Pension Fund (ч. 1 ст. 22,
/// ст. 26 Закону № 1105-XIV).
pub const PFU_PAYER: &str = "За рахунок коштів Пенсійного фонду України";

/// A part of the sick pay: who pays it, the days and the amount.
#[derive(Debug, Clone, PartialEq)]
pub struct SickPart {
    pub payer: &'static str,
    pub from: chrono::NaiveDate,
    pub to: chrono::NaiveDate,
    pub days: i64,
    pub amount: Amount,
}

/// Splits the days of the sick pay by payer and month (the employer pays the first `employer_days`
/// calendar days, the Pension Fund the rest). Returns the payer, `from` and `to` of each month
/// part, in order.
fn sick_months(
    start: chrono::NaiveDate,
    end: chrono::NaiveDate,
    employer_days: i64,
) -> Vec<(&'static str, chrono::NaiveDate, chrono::NaiveDate)> {
    let total = i64::from(calendar_days(start, end));
    let employer = total.min(employer_days.max(0));
    let employer_to = kernel::dates::add_days(start, employer.max(1) - 1);
    let mut out = Vec::new();
    for (_, f, t) in split_by_month(start, end) {
        let part_employer = if employer > 0 && f <= employer_to {
            i64::from(calendar_days(f, t.min(employer_to)))
        } else {
            0
        };
        if part_employer > 0 {
            out.push((EMPLOYER_PAYER, f, t.min(employer_to)));
        }
        if i64::from(calendar_days(f, t)) > part_employer {
            let from = if part_employer > 0 {
                employer_to + Days::new(1)
            } else {
                f
            };
            out.push((PFU_PAYER, from, t));
        }
    }
    out
}

/// Parts of the sick pay by payer and month, exactly as the document calculates them without a cap
/// ([`crate::payroll::calc::sick::month_part_t`]). The amount of a payer is one product of the
/// daily average and all its days, rounded once; each month except the last gets its days × the
/// daily average, rounded, and the last gets the rest.
pub fn sick_parts(
    start: chrono::NaiveDate,
    end: chrono::NaiveDate,
    employer_days: i64,
    daily: Decimal,
    percent: Decimal,
) -> Vec<SickPart> {
    let months = sick_months(start, end, employer_days);
    let mut out = Vec::new();
    for payer in [EMPLOYER_PAYER, PFU_PAYER] {
        let mine: Vec<_> = months.iter().filter(|(p, _, _)| *p == payer).collect();
        let all: i64 = mine
            .iter()
            .map(|(_, f, t)| i64::from(calendar_days(*f, *t)))
            .sum();
        let total = rules::average_pay_exact(daily, all, percent);
        let mut used = Amount::ZERO;
        for (i, (_, from, to)) in mine.iter().enumerate() {
            let days = i64::from(calendar_days(*from, *to));
            let amount = if i + 1 == mine.len() {
                total - used
            } else {
                rules::average_pay_exact(daily, days, percent)
            };
            used += amount;
            out.push(SickPart {
                payer,
                from: *from,
                to: *to,
                days,
                amount,
            });
        }
    }
    // By the days: the employer's days come first, then the Fund's, month by month.
    out.sort_by_key(|p| p.from);
    out
}

/// The amounts of the month parts of a payer from the stored trace of its sum: the parts of the sum
/// (`n` of them) or the only part. `None` if the trace has a different shape (saved by an earlier
/// version of the program); the parts are then read from the formula ([`traced::pay_parts`]).
fn traced_amounts(trace: &kernel::trace::Trace, n: usize) -> Option<Vec<Amount>> {
    let top = trace.formula();
    if n == 1 {
        return Some(vec![Amount::new(top.decimal())]);
    }
    (top.op() == Some(kernel::trace::Op::Sum) && top.args().len() == n).then(|| {
        top.args()
            .iter()
            .map(|a| Amount::new(a.decimal()))
            .collect()
    })
}

/// The texts of the warnings of a trace (the reasons with tone «warning» in its rule): the Pension
/// Fund may finance its sum differently.
pub(crate) fn warning_texts(app: &engine::App, trace: &kernel::trace::Trace) -> Vec<String> {
    let rule = app.calc_rule(trace.rule());
    trace
        .reasons()
        .iter()
        .filter(|x| {
            rule.and_then(|r| r.reason_def(x.code()))
                .is_some_and(|d| d.tone == engine::explain::Tone::Warning)
        })
        .map(|x| engine::explain::text::reason_text(x, rule))
        .collect()
}

/// The number of days in a field that the leave calculation wrote.
fn days_of(d: Option<kernel::Days>) -> i64 {
    match d {
        Some(d) => d.get(),
        // A leave not calculated yet has no such days.
        None => 0,
    }
}

/// «Розрахунок допомоги по тимчасовій непрацездатності».
pub struct SickLeaveCalc;

impl PrintForm for SickLeaveCalc {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(
            SICK_LEAVE_CALC,
            "Розрахунок допомоги по тимчасовій непрацездатності",
        )
        .document(doc_types::SICK_LEAVE)
        .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let doc = expect_document(input, "Розрахунок допомоги по тимчасовій непрацездатності")?;
        let title = "Розрахунок допомоги по тимчасовій непрацездатності";
        let org = ctx.organization(&doc.org, doc.date)?;
        let f = SickLeaveHeader::F;
        let emp = Employee::load(ctx, &doc.header.read_req(f.employee)?.id())?;
        let tl = Timeline::load(ctx, &doc.org, &emp)?;
        let start = doc.header.read_req(f.start_date)?;
        let end = doc.header.read_req(f.end_date)?;
        let h = SickLeaveHeader::read_draft(&doc.header).strict()?;
        let percent = match h.percent {
            Some(p) => Some(Percent::new(p.pay_percent(ctx, start)?.value())),
            None => {
                // saturate: print: a missing or unreadable value prints as a blank cell (the document
                // was checked when posted)
                let cause = h.cause.map_or("", SickCause::code);
                match isolation_pay(ctx, Some(&emp), start, cause, h.isolation_profession)? {
                    // The percent of the law regardless of the tenure.
                    IsolationPay::Percent { percent, .. } => Some(percent),
                    IsolationPay::Tenure | IsolationPay::NoQuarantine { .. } => {
                        match emp.sick_percent {
                            _ if full_pay(ctx, &emp, start)? => Some(Percent::new(
                                SickPercent::Full.pay_percent(ctx, start)?.value(),
                            )),
                            Some(p) => Some(Percent::new(
                                sick_pay_percent_of(ctx, Exact::new(p.value()), start)?.decimal(),
                            )),
                            None => None,
                        }
                    }
                }
            }
        };
        let short_tenure = h.short_tenure.is_some_and(|b| b);
        // saturate: print: a missing or unreadable value prints as a blank cell (the document
        // was checked when posted)
        let stored_daily = h.avg_daily.unwrap_or_default();
        let terms = terms_on(&tl, &emp, start);

        // Takes the average and the payments from the stored explanation of the printed version. A
        // version without one is computed again, with the mark.
        let traces = (
            traced::field(ctx, doc, f.avg_daily.name())?,
            traced::field(ctx, doc, f.employer_amount.name())?,
            traced::field(ctx, doc, f.pfu_amount.name())?,
        );
        let (average, parts, pay_norms, warnings) = match traces {
            (Some(avg), Some(employer), Some(pfu)) => {
                let app = ctx.app();
                // The month parts need the employer's days and the paid days that the document
                // wrote (ч. 3, 4 ст. 15 Закону № 1105-XIV: nobody pays days of care beyond the
                // legal limit).
                let months = h.employer_days.map(|d| {
                    let paid = d.get() + days_of(h.pfu_days);
                    if paid > 0 {
                        sick_months(
                            start,
                            kernel::dates::add_days(start, paid - 1).min(end),
                            d.get(),
                        )
                    } else {
                        Vec::new()
                    }
                });
                let mut parts: Vec<SickPart> = Vec::new();
                for (payer, t) in [(EMPLOYER_PAYER, &employer), (PFU_PAYER, &pfu)] {
                    let mine: Vec<_> = months
                        .iter()
                        .flatten()
                        .filter(|(p, _, _)| *p == payer)
                        .collect();
                    // The month parts of the payer's sum (the last takes the rest).
                    if let Some(amounts) =
                        months.as_ref().and_then(|_| traced_amounts(t, mine.len()))
                    {
                        for ((_, from, to), amount) in mine.into_iter().zip(amounts) {
                            parts.push(SickPart {
                                payer,
                                from: *from,
                                to: *to,
                                days: i64::from(calendar_days(*from, *to)),
                                amount,
                            });
                        }
                        continue;
                    }
                    for p in traced::pay_parts(t) {
                        parts.push(SickPart {
                            payer,
                            // saturate: print: a missing or unreadable value prints as a blank cell (the document
                            // was checked when posted)
                            from: p.from.unwrap_or(start),
                            // saturate: print: a missing or unreadable value prints as a blank cell (the document
                            // was checked when posted)
                            to: p.to.unwrap_or(end),
                            // saturate: print: a missing or unreadable value prints as a blank cell (the document
                            // was checked when posted)
                            days: p.days.decimal().trunc().to_string().parse().unwrap_or(0),
                            amount: p.amount,
                        });
                    }
                }
                // By the days: the employer's days come first, then the Fund's, month by month.
                parts.sort_by_key(|p| p.from);
                (
                    traced::average_block(app, &avg, &[&avg], doc.date),
                    parts,
                    traced::norms_text(app, &[&employer, &pfu], doc.date),
                    warning_texts(app, &pfu).join(" "),
                )
            }
            _ => {
                let (average, parts, norms) =
                    recomputed(ctx, doc, &emp, start, end, percent, short_tenure)?;
                (average, parts, norms, String::new())
            }
        };
        let mut pay = Table::new(vec![
            Col::text("Джерело виплати", 1),
            Col::fixed("Період", 40, Align::Center),
            Col::fixed("Календарних днів", 20, Align::Right),
            Col::fixed("Середньоденна, грн", 22, Align::Right),
            Col::fixed("Відсоток оплати", 18, Align::Right),
            Col::fixed("Сума, грн", 22, Align::Right),
        ])
        .size(75);
        let mut total = Amount::ZERO;
        let mut employer_total = Amount::ZERO;
        let mut days = 0i64;
        for p in &parts {
            total += p.amount;
            days += p.days;
            if p.payer == EMPLOYER_PAYER {
                employer_total += p.amount;
            }
            pay.row(vec![
                p.payer.to_string(),
                format::date_range(p.from, p.to),
                p.days.to_string(),
                format::amount(stored_daily),
                match percent {
                    Some(p) => percent_cell(p),
                    // Not known: a blank cell, never 100 %.
                    None => String::new(),
                },
                format::amount(p.amount),
            ]);
        }
        // A draft whose percentage is not entered yet has no amount: the print says so instead of a
        // zero.
        let unknown = percent.is_none() && parts.is_empty();
        if !unknown {
            pay.bold_row(vec![
                "Разом".into(),
                String::new(),
                days.to_string(),
                String::new(),
                String::new(),
                format::amount(total),
            ]);
        }
        let (total_text, employer_text, pfu_text, words_text) = if unknown {
            let text = "не розраховано: немає відсотка оплати".to_string();
            (text, String::new(), String::new(), String::new())
        } else {
            (
                hryvnias(total),
                hryvnias(employer_total),
                hryvnias(total - employer_total),
                words::words_uah(total),
            )
        };
        pay.fit_width(data::PORTRAIT_WIDTH_MM);

        // saturate: print: a missing or unreadable value prints as a blank cell (the document
        // was checked when posted)
        let cause_text = h.cause.map_or("", SickCause::label);
        let percent_text = match percent {
            Some(p) => {
                let key = p.value().normalize().to_string();
                SICK_PERCENTS
                    .iter()
                    .find(|(c, _)| *c == key)
                    .map(|(_, l)| l.to_string())
                    .unwrap_or_else(|| percent_cell(p))
            }
            // A draft: the percent is not entered yet.
            None => String::new(),
        };
        let employee = person(ctx, &emp, &terms)?;
        // The first days of the employer: five, seventeen for an accident at work, or none.
        let cause = doc.header.read_code(SickLeaveHeader::F.cause)?;
        let payers = match rates::sick_employer_days_for(ctx, start, &cause)? {
            0 => "з першого дня —".to_string(),
            n => format!("за перші {n} днів — своїм коштом, з {}-го дня —", n + 1),
        };
        let data = json!({
            "frame": data::document_frame(ctx, doc, title),
            "title": title,
            "subtitle": format!("№ {} від {}", doc.number, format::date_long(doc.date)),
            "org": org,
            "employee": employee,
            "info": [
                ["Працівник", format!("{}, табельний № {}", emp.name, emp.code)],
                ["Посада", employee["position"]],
                // saturate: print: a missing or unreadable value prints as a blank cell (the document
                // was checked when posted)
                ["Листок непрацездатності", h.certificate.clone().unwrap_or_default()],
                ["Причина непрацездатності", cause_text],
                ["Період непрацездатності", format!(
                    "з {} по {} ({} {})",
                    format::date(start),
                    format::date(end),
                    calendar_days(start, end),
                    words::plural(u64::from(calendar_days(start, end)), ["календарний день", "календарні дні", "календарних днів"])
                )],
                ["Днів без оплати", match h.benefit_unpaid_days.map(|d| d.get()) {
                    Some(n) if n > 0 => format!(
                        "{n} — догляд понад межу ч. {} ст. 15 Закону № 1105-XIV",
                        if h.cause == Some(SickCause::ChildCare) { 3 } else { 4 }
                    ),
                    Some(_) | None => String::new(),
                }],
                ["Оплата за страховим стажем", percent_text],
                ["Страховий стаж", if short_tenure {
                    "менше 6 місяців за останні 12 місяців (середньоденна не більше мінімальної заробітної плати / 30,44)"
                } else { "" }],
            ],
            "average": average,
            "payments": pay.to_json(),
            "payNorms": pay_norms,
            "pfuWarnings": warnings,
            "total": total_text,
            "employerTotal": employer_text,
            "pfuTotal": pfu_text,
            "words": words_text,
            "taxNote": format!("Допомогу призначає і виплачує роботодавець за основним місцем роботи: {payers} коштом Пенсійного фонду України, який фінансує її за заявою-розрахунком протягом 3 робочих днів (ч. 1 і 3 ст. 22, ст. 26 Закону № 1105-XIV). Допомогу нараховують у заробітній платі за місяць, у якому листок непрацездатності закрито, і виплачують у найближчий строк виплати заробітної плати (п. 1 ч. 2 ст. 24): з усієї суми утримуються ПДФО і військовий збір, на всю суму роботодавець своїм коштом нараховує єдиний внесок 22 %. Частину коштом ПФУ ({}) зазначають у заяві-розрахунку до ПФУ.", kind_text(&Kinds::load(ctx)?, kind_codes::SICK_PFU)?),
            "signatures": accountant_signatures(&org),
        });
        Ok(source(TEMPLATE, data, data::document_file_name(title, doc)))
    }
}

/// The percent of a row of the payments.
fn percent_cell(percent: Percent) -> String {
    format!("{}%", percent.value().normalize())
}

/// The average and the parts for a version without a stored explanation (saved before the program
/// stored them). They are computed again as the document computes them and marked with
/// [`traced::RECOMPUTED_NOTE`].
fn recomputed(
    ctx: &PrintCtx<'_>,
    doc: &Document,
    emp: &Employee,
    start: chrono::NaiveDate,
    end: chrono::NaiveDate,
    percent: Option<Percent>,
    short_tenure: bool,
) -> Result<(Value, Vec<SickPart>, String)> {
    let rc = ctx.read();
    let tl = Timeline::load(ctx, &doc.org, emp)?;
    let terms = terms_on(&tl, emp, start);
    let h = SickLeaveHeader::read_draft(&doc.header).strict()?;
    // saturate: print: a missing or unreadable value prints as a blank cell (the document
    // was checked when posted)
    let stored_daily = h.avg_daily.unwrap_or_default();
    // The base period of the insured case (for a continuation, that of its primary leave).
    let case_start = crate::payroll::documents::sick_leave::sick_case_of(
        &rc,
        doc,
        &emp.id,
        start,
        // saturate: print: a missing or unreadable value prints as a blank cell (the document
        // was checked when posted)
        h.cause.map_or("", SickCause::code),
    )?
    .start;
    let (avg, months) = preview_inputs(&rc, doc, emp, |i| {
        Ok((
            i.order_1266(&rc, case_start, short_tenure)?.preliminary(),
            i.months_1266(&rc, case_start)?,
        ))
    })?;
    let average = if avg.daily == stored_daily {
        json!({
            "basePeriod": base_period_text(&avg),
            "months": if avg.by_salary { Value::Null } else { months_table_1266(&months) },
            "lines": average_lines(&avg, terms.salary, terms.rate.value()),
            "text": "",
            "norms": "",
            "recomputed": traced::RECOMPUTED_NOTE,
        })
    } else {
        json!({
            "basePeriod": "",
            "months": Value::Null,
            "lines": [["Середньоденна заробітна плата", hryvnias(stored_daily)]],
            // saturate: print: a missing or unreadable value prints as a blank cell (the document
            // was checked when posted)
            "text": h.calculation.clone().unwrap_or_default(),
            "norms": "",
            "recomputed": traced::RECOMPUTED_NOTE,
        })
    };
    // The days the document computed: a continuation has only the first days its case left.
    let employer_days = days_of(h.employer_days);
    // The payment of the document: from the unrounded daily average when the recomputed average is
    // the stored one, otherwise from the stored kopeck value.
    let daily = if avg.daily == stored_daily {
        avg.daily_exact()
    } else {
        stored_daily.decimal()
    };
    // Under ч. 3, 4 ст. 15 Закону № 1105-XIV care is paid for at most the days set by law; these
    // are the paid days that the document computed (a continuation counts the leaves it continues).
    let paid = employer_days + days_of(h.pfu_days);
    // A draft without the percent has no sums.
    let parts = if let Some(percent) = percent
        && paid > 0
    {
        sick_parts(
            start,
            kernel::dates::add_days(start, paid - 1).min(end),
            employer_days,
            daily,
            percent.value(),
        )
    } else {
        Vec::new()
    };
    Ok((average, parts, String::new()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;
    use rust_decimal_macros::dec;

    fn d(s: &str) -> chrono::NaiveDate {
        s.parse().unwrap()
    }

    #[test]
    fn parts_by_payer_and_month() {
        // 28.02.2026–06.03.2026: 7 calendar days, 5 by the employer (28.02, 01.03–04.03), 2 by
        // the PFU (05.03–06.03); daily 1 000,00 at 70%: 700,00 a day
        let parts = sick_parts(d("2026-02-28"), d("2026-03-06"), 5, dec!(1000), dec!(70));
        let shown: Vec<(&str, String, i64, String)> = parts
            .iter()
            .map(|p| {
                (
                    p.payer,
                    format::date_range(p.from, p.to),
                    p.days,
                    format::amount(p.amount),
                )
            })
            .collect();
        assert_eq!(
            shown,
            vec![
                (
                    "За рахунок роботодавця",
                    "28.02.2026".to_string(),
                    1,
                    "700,00".to_string()
                ),
                (
                    "За рахунок роботодавця",
                    "01.03.2026 – 04.03.2026".to_string(),
                    4,
                    "2 800,00".to_string()
                ),
                (
                    "За рахунок коштів Пенсійного фонду України",
                    "05.03.2026 – 06.03.2026".to_string(),
                    2,
                    "1 400,00".to_string()
                ),
            ]
        );
        // A short sick leave is paid by the employer only.
        let parts = sick_parts(d("2026-03-02"), d("2026-03-04"), 5, dec!(1000), dec!(100));
        assert_eq!(parts.len(), 1);
        assert_eq!(parts[0].days, 3);
    }
}
