//! Explanations of the time-based pay and of the other rows that the fill of the month sets: the
//! salary for the worked days or hours, the worked days by the calendar, the schedule and the
//! timesheet, the minimum wage top-up, the recalculation of past months, the offset of the first
//! half of the month, the idle time, the extra work and the bonuses of incentive orders.
//!
//! The numbers come from the table `accruals` of `payroll.accrual`, filled by
//! [`crate::payroll::calc::MonthFill`] ([`crate::payroll::calc::salary`],
//! [`crate::payroll::calc::retro`], [`crate::payroll::calc::rows`], the document
//! `payroll.extra_work`, the incentive orders) and recalculated by [`crate::payroll::calc::topup`].
//! The arithmetic is in [`crate::payroll::domain::rules::salary`].
//!
//! Two origins:
//!
//! * the recalculation on every save (`RECALC`) explains the amount of a salary row from its cells
//!   (`payroll.salary_by_days`) and the minimum wage top-up (`payroll.min_wage_topup`), see
//!   [`crate::payroll::calc::topup::put_row_traces`]; for the first half of the month
//!   (`payroll.salary_advance`), the amount of its salary rows;
//! * the values that «Заповнити» sets (`FILL`) are traced on saving by [`explain_filled`]: the
//!   worked days, the norm and the salary of a salary row, the amounts of the recalculation of past
//!   months and of the indexation of past months, of the offset of the first half, of the idle
//!   time, of the extra work, of the sick pay, the maternity benefit, the pay by the average and of
//!   a business trip, of the per diem above the norm and of the bonuses of incentive orders. Only
//!   the employees whose rows changed since the stored version are filled again; the others keep
//!   the traces of that version. For the first half of the month (`payroll.salary_advance`): the
//!   worked days, the norm and the salary of its salary rows ([`explain_advance_filled`]).
//!
//! [`register`] declares the rules with the norms checked against the primary sources.

use std::collections::BTreeMap;

use engine::Basis;

use crate::payroll::model::norms as payroll_norms;
use engine::explain::{CalcRule, CalcRules, ItemState, Origin, Subject, Tone};
use engine::norms::keys;
use engine::prelude::*;
use engine::typed::TypedRow;
use kernel::trace::{Trace, Unit};

use crate::hr::Employee;
use crate::payroll::calc::salary::RowTraces;
use crate::payroll::calc::{ACCRUAL_DOC, AccrualRow, Env, MonthFill, T_ACCRUALS, doc_period};
use crate::payroll::documents::interim::ADVANCE_DOC;
use crate::payroll::documents::payroll_accrual::model::AccrualLine;
use crate::payroll::domain::rules::pay_reasons as why;

/// The salary for the worked days or hours.
pub const SALARY_BY_DAYS: &str = "payroll.salary_by_days";
/// The worked days by the calendar, the schedule and the timesheet.
pub const WORKED_DAYS: &str = "payroll.worked_days";
/// The minimum wage top-up.
pub const MIN_WAGE_TOPUP: &str = "payroll.min_wage_topup";
/// The recalculation of past months.
pub const RETRO_RECALC: &str = "payroll.retro_recalc";
/// The recalculation of a past month caused by an absence document posted after its payroll.
pub const RETRO_RECALC_ABSENCE: &str = "payroll.retro_recalc_absence";
/// The offset of the accrual for the first half of the month.
pub const ADVANCE_OFFSET: &str = "payroll.advance_offset";
/// The idle time pay.
pub const IDLE_PAY: &str = "payroll.idle_pay";
/// Overtime, night work and work on a day off.
pub const EXTRA_WORK: &str = "payroll.extra_work";
/// A regular allowance of an order for a month.
pub const ALLOWANCE: &str = "payroll.allowance";
/// The recalculation of the allowances of a past month.
pub const ALLOWANCE_RECALC: &str = "payroll.allowance_recalc";
/// The bonus of an incentive order.
pub const PLANNED_BONUS: &str = "payroll.planned_bonus";
/// Compensation for the loss of part of the wages due to delayed payment (Закон № 2050-III, Порядок
/// № 159; [`crate::payroll::calc::delay_compensation`]).
pub const DELAY_COMPENSATION: &str = "payroll.delay_compensation";

/// Reason codes of the traces of [`DELAY_COMPENSATION`].
pub mod delay_reasons {
    /// The wages for the month of the income are paid after the number of calendar months of delay
    /// that the law requires (ст. 2 Закону № 2050-III).
    pub const DELAY_MONTHS: &str = "DELAY_MONTHS";
}

/// Codes of the rules of this area.
pub const CODES: &[&str] = &[
    SALARY_BY_DAYS,
    WORKED_DAYS,
    MIN_WAGE_TOPUP,
    RETRO_RECALC,
    RETRO_RECALC_ABSENCE,
    ADVANCE_OFFSET,
    IDLE_PAY,
    EXTRA_WORK,
    ALLOWANCE,
    ALLOWANCE_RECALC,
    PLANNED_BONUS,
    DELAY_COMPENSATION,
];

/// The filled values of a payroll document (`DocumentType::explain_filled` of `payroll.accrual`,
/// origin `FILL`): the platform calls it on saving if the table `accruals` changed since the stored
/// version (or that version has no set).
///
/// Only the employees whose rows changed are filled again ([`MonthFill::employee_t`], the same fill
/// as «Заповнити»): an employee whose rows are the same as in the stored version, in any place of
/// the table, gets the filled traces of that version again (moved to the new rows). If the stored
/// version has no filled traces at all, no employee gets them, and every employee is filled. A row
/// of the fill is matched to a row of the document by the employee, the kind, the month of action,
/// the dates and the source document; a value that the accountant changed is then `NOT_REPRODUCED`
/// with the number of the fill (the platform compares). If the fill fails, the rows only lack
/// explanations: the save does not depend on it.
pub fn explain_filled(ctx: &ReadCtx<'_>, doc: &Document) -> Result<()> {
    if !ctx.explain().is_on() {
        return Ok(());
    }
    if let Err(e) = fill_traces(ctx, doc) {
        tracing::warn!(doc = %doc.id, "the filled values of the payroll are not explained: {e}");
    }
    Ok(())
}

/// The rows of each employee in the order of the table: `(employee, indices)`.
fn by_employee(rows: &[Row]) -> Result<Vec<(Id, Vec<usize>)>> {
    let mut out: Vec<(Id, Vec<usize>)> = Vec::new();
    for (i, r) in rows.iter().enumerate() {
        let Some(e) = r.read(AccrualLine::F.employee)?.map(|e| e.id()) else {
            continue;
        };
        match out.iter_mut().find(|(id, _)| *id == e) {
            Some((_, v)) => v.push(i),
            None => out.push((e, vec![i])),
        }
    }
    Ok(out)
}

/// The filled traces of the stored version by row: `field → trace` (`None` means `NOT_REPRODUCED`).
type StoredFill = BTreeMap<usize, Vec<(String, Option<Trace>)>>;

/// The stored version of the document and its filled traces; `None` when it has no filled
/// trace (a new document, a version saved before the explanations, a set without them).
fn stored_fill(ctx: &ReadCtx<'_>, doc: &Document) -> Result<Option<(Document, StoredFill)>> {
    let Some(old) = ctx.document_opt(&doc.id)? else {
        return Ok(None);
    };
    let Some(set) = ctx.explanation_set(&doc.id, old.version)? else {
        return Ok(None);
    };
    let mut out: StoredFill = BTreeMap::new();
    for item in ctx.explanation_items(&set)? {
        if item.origin != Origin::Fill {
            continue;
        }
        let Some((i, field)) = cell_of(&item.subject) else {
            continue;
        };
        let trace = match (&item.state, &item.hash) {
            (ItemState::Explained, Some(h)) => ctx.explanation_trace(h)?,
            _ => None,
        };
        out.entry(i).or_default().push((field, trace));
    }
    Ok((!out.is_empty()).then_some((old, out)))
}

/// `field:accruals/<i>/<field>` → `(i, field)`.
fn cell_of(subject: &str) -> Option<(usize, String)> {
    let path = subject.strip_prefix("field:")?;
    let mut parts = path.split('/');
    if parts.next()? != T_ACCRUALS {
        return None;
    }
    let i = parts.next()?.parse().ok()?;
    let field = parts.next()?.to_string();
    parts.next().is_none().then_some((i, field))
}

fn fill_traces(ctx: &ReadCtx<'_>, doc: &Document) -> Result<()> {
    let Some(p) = doc_period(doc)? else {
        return Ok(());
    };
    let ex = ctx.explain();
    let rows = doc.rows(T_ACCRUALS);
    let stored = stored_fill(ctx, doc)?;
    let old_by = match &stored {
        Some((old, _)) => by_employee(old.rows(T_ACCRUALS))?,
        None => Vec::new(),
    };
    let mut changed: Vec<Id> = Vec::new();
    for (emp, new_idx) in by_employee(rows)? {
        let carried = stored.as_ref().and_then(|(old, fill)| {
            let (_, old_idx) = old_by.iter().find(|(e, _)| *e == emp)?;
            let old_rows = old.rows(T_ACCRUALS);
            let same = old_idx.len() == new_idx.len()
                && old_idx
                    .iter()
                    .zip(&new_idx)
                    .all(|(o, n)| old_rows[*o] == rows[*n]);
            let explained = old_idx
                .iter()
                .flat_map(|o| fill.get(o).into_iter().flatten())
                .all(|(_, t)| t.is_some());
            (same && explained).then(|| {
                old_idx
                    .iter()
                    .zip(&new_idx)
                    .flat_map(|(o, n)| {
                        fill.get(o)
                            .into_iter()
                            .flatten()
                            .filter_map(move |(f, t)| t.clone().map(|t| (*n, f.clone(), t)))
                    })
                    .collect::<Vec<_>>()
            })
        });
        match carried {
            Some(items) => {
                for (n, field, trace) in items {
                    ex.put(|| Subject::cell(T_ACCRUALS, n, &field), Some(trace));
                }
            }
            None => changed.push(emp),
        }
    }
    if changed.is_empty() {
        return Ok(());
    }
    let env = Env::load(ctx, doc.org)?;
    let month = MonthFill::load_t(&env, p, doc, true)?;
    let typed: Vec<Option<AccrualRow>> = rows
        .iter()
        .map(|r| AccrualRow::from_row(r, p))
        .collect::<Result<_>>()?;
    let employees = Employee::list(ctx, &doc.org)?;
    for emp in changed {
        let Some(e) = employees.iter().find(|x| x.id == emp) else {
            continue;
        };
        let filled = month.employee_t(&env, e)?;
        put_matched(ex, &typed, emp, filled);
    }
    Ok(())
}

/// The fields of the first half of the month (`payroll.salary_advance`) the fill sets and explains.
const ADVANCE_FILLED: &[&str] = &["days", "normDays", "base", "workRate"];

/// The filled values of the first half of the month (`DocumentType::explain_filled` of
/// `payroll.salary_advance`, origin `FILL`): the worked days of the 1st–15th, the norm of the month
/// and the salary of each salary row. These come from the fill of «Заповнити»
/// ([`crate::payroll::documents::salary_advance::generate_t`]) with the traces recorded, matched to
/// the rows of the document as in [`explain_filled`]. The platform calls it when the table changed
/// since the stored version; the whole document is filled again (one pass over the employees, as in
/// «Заповнити»). If the fill fails, the rows only lack explanations.
pub fn explain_advance_filled(ctx: &ReadCtx<'_>, doc: &Document) -> Result<()> {
    if !ctx.explain().is_on() {
        return Ok(());
    }
    if let Err(e) = advance_traces(ctx, doc) {
        tracing::warn!(doc = %doc.id, "the filled values of the first half are not explained: {e}");
    }
    Ok(())
}

fn advance_traces(ctx: &ReadCtx<'_>, doc: &Document) -> Result<()> {
    let Some(p) = doc_period(doc)? else {
        return Ok(());
    };
    let env = Env::load(ctx, doc.org)?;
    let typed: Vec<Option<AccrualRow>> = doc
        .rows(T_ACCRUALS)
        .iter()
        .map(|r| AccrualRow::from_row(r, p))
        .collect::<Result<_>>()?;
    let filled = crate::payroll::documents::salary_advance::generate_t(&env, p, true)?;
    let mut by_emp: Vec<(Id, Vec<(AccrualRow, RowTraces)>)> = Vec::new();
    for (row, traces) in filled {
        let traces = traces
            .into_iter()
            .filter(|(f, _)| ADVANCE_FILLED.contains(f))
            .collect();
        match by_emp.iter_mut().find(|(e, _)| *e == row.employee) {
            Some((_, v)) => v.push((row, traces)),
            None => by_emp.push((row.employee, vec![(row, traces)])),
        }
    }
    for (emp, rows) in by_emp {
        put_matched(ctx.explain(), &typed, emp, rows);
    }
    Ok(())
}

/// The key a filled row is matched by.
fn key(
    r: &AccrualRow,
) -> (
    Id,
    Period,
    Option<chrono::NaiveDate>,
    Option<chrono::NaiveDate>,
    Option<Id>,
) {
    (r.kind, r.action, r.from, r.to, r.source)
}

/// Puts the traces of the fill rows of `emp` on the document rows that they match (the first row
/// with the same key that is not matched yet).
fn put_matched(
    ex: engine::explain::Explain<'_>,
    typed: &[Option<AccrualRow>],
    emp: Id,
    filled: Vec<(AccrualRow, RowTraces)>,
) {
    let mut used = vec![false; typed.len()];
    for (row, traces) in filled {
        let k = key(&row);
        let Some(i) = typed.iter().enumerate().position(|(i, r)| {
            !used[i] && r.as_ref().is_some_and(|r| r.employee == emp && key(r) == k)
        }) else {
            continue;
        };
        used[i] = true;
        // A cell the accountant cleared is `NOT_REPRODUCED` with the number of the fill (the
        // platform compares).
        for (field, trace) in traces {
            ex.put(|| Subject::cell(T_ACCRUALS, i, field), Some(trace));
        }
    }
}

const SINCE: &str = "0.11.0";
const HELP: &str = "payroll";

/// Закон «Про оплату праці» № 108/95-ВР, redaction 23.09.2026 (№ 4887-IX).
fn zop(article: &str) -> Basis {
    Basis::verified("Закон «Про оплату праці»", article, 2026, 9, 23)
}

/// КЗпП as amended on 04.11.2026.
fn kzpp(article: &str) -> Basis {
    Basis::verified("КЗпП", article, 2026, 11, 4)
}

/// The operands of the salary for the worked days (`payroll.salary_by_days`), also nested in the
/// top-up and the recalculation.
fn with_pay_terms(rule: CalcRule) -> CalcRule {
    longer_week(rule)
        .operand("salary", "Оклад", Unit::Money)
        .operand("tariff", "Годинна тарифна ставка", Unit::Money)
        .operand("workRate", "Ставка (частка посади)", Unit::Coef)
        .operand("days", "Відпрацьовано днів", Unit::Days)
        .operand("normDays", "Норма днів місяця", Unit::Days)
        .operand("hours", "Відпрацьовано годин", Unit::Hours)
        .operand("zero", "Нуль", Unit::Money)
        .operand("zeroDays", "Нуль днів", Unit::Days)
}

/// The reason of a salary increased for a normal week above 40 hours
/// ([`crate::payroll::calc::salary::month_salary`]).
fn longer_week(rule: CalcRule) -> CalcRule {
    rule.norm_of(
        Basis::verified("Закон № 2136-IX", "ч. 7 ст. 6", 2026, 5, 19),
        why::LONGER_WEEK,
    )
    .reason(
        why::LONGER_WEEK,
        Tone::Info,
        "оклад {salary} збільшено пропорційно нормі {weekly} проти {normal} на тиждень (об'єкт критичної інфраструктури)",
    )
}

/// The calculation rules of the time-based pay and of the other rows of the fill.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    let accruals = |rule: CalcRule, fields: &[&str]| {
        fields.iter().fold(rule, |rule, f| {
            rule.subject(ACCRUAL_DOC, &format!("field:accruals/*/{f}"))
        })
    };

    // The salary for the worked days or hours.
    m.contribute::<CalcRules>(
        accruals(
            with_pay_terms(CalcRule::new(
                SALARY_BY_DAYS,
                "Оклад за відпрацьовані дні чи години",
            ))
            // The salary for the worked time: ст. 1, ст. 2 ч. 1 (checked: ст. 3¹ ч. 5 is about the
            // minimum wage, which is the rule `payroll.min_wage_topup`; ст. 56 ч. 2 КЗпП is about
            // part-time work and applies to a full rate by analogy).
            .norm(zop("ст. 1"))
            .norm(zop("ст. 2 ч. 1"))
            .norm(kzpp("ст. 56 ч. 2 (за аналогією)"))
            .norm(kzpp("ст. 97 ч. 2"))
            .help(HELP, "doc-payroll.accrual")
            .since(SINCE),
            &["amount", "base", "workRate"],
        )
        .subject(ADVANCE_DOC, "field:accruals/*/amount")
        .subject(ADVANCE_DOC, "field:accruals/*/base")
        .subject(ADVANCE_DOC, "field:accruals/*/workRate"),
    );

    // The worked days by the calendar, the schedule and the timesheet.
    m.contribute::<CalcRules>(
        accruals(
            CalcRule::new(
                WORKED_DAYS,
                "Відпрацьовані дні за календарем, графіком і табелем",
            )
            .norm(kzpp("ст. 50, 52, 53, 67, 73"))
            // Redaction 19.05.2026 (Рішення КСУ № 3-р/2026; ч. 6 ст. 6 not changed).
            .norm(Basis::verified("Закон № 2136-IX", "ч. 6 ст. 6", 2026, 5, 19))
            .norm(zop("ст. 30 ч. 2"))
            .norm(Basis::verified(
                "Наказ Держкомстату № 489",
                "форма П-5 (примітка 2)",
                2010,
                1,
                1,
            ))
            .operand(
                "workingDays",
                "Робочих днів за виробничим календарем чи графіком",
                Unit::Days,
            )
            .operand("absentDays", "Робочих днів відсутності", Unit::Days)
            .operand(
                "timesheetCut",
                "Днів, не відпрацьованих за табелем",
                Unit::Days,
            )
            .operand("hours", "Відпрацьовано годин", Unit::Hours)
            .reason(
                why::TIMESHEET_DAYS,
                Tone::Info,
                "за табелем відпрацьовано {timesheet} дн. із {calendar} за календарем",
            )
            .reason(
                why::TIMESHEET_DAYS_ABOVE_SUMMARIZED,
                Tone::Info,
                "за табелем відпрацьовано {timesheet}, за нормою — {calendar}: оклад нараховано за днями норми, а години понад норму облікового періоду оплачуються як надурочні в останньому місяці періоду (підсумований облік, ст. 61, ч. 3 ст. 106 КЗпП)",
            )
            .reason(
                why::TIMESHEET_DAYS_ABOVE,
                Tone::Info,
                "за табелем відпрацьовано {timesheet}, за нормою — {calendar}: оклад нараховано за днями норми; робота у вихідний день оплачується окремим рядком, якщо табель позначає її як роботу у вихідний (ст. 72, 107 КЗпП)",
            )
            .reason(
                why::BY_SCHEDULE,
                Tone::Info,
                "дні й норма — за графіком роботи працівника",
            )
            .reason(
                why::TIMESHEET_HOURS,
                Tone::Info,
                "години — за табелем обліку використання робочого часу",
            )
            .help(HELP, "doc-payroll.accrual")
            .since(SINCE),
            &["days", "normDays", "hours"],
        )
        .subject(ADVANCE_DOC, "field:accruals/*/days")
        .subject(ADVANCE_DOC, "field:accruals/*/normDays"),
    );

    // the minimum wage top-up
    m.contribute::<CalcRules>(accruals(
        with_pay_terms(CalcRule::new(
            MIN_WAGE_TOPUP,
            "Доплата до мінімальної заробітної плати",
        ))
        .norm(zop("ст. 3¹ ч. 1–3, 5, 6"))
        .norm(Basis::verified(
            "Закон про Державний бюджет України на 2026 рік № 4695-IX",
            "ст. 8",
            2026,
            6,
            24,
        ))
        .operand("minWage", "Мінімальна заробітна плата", Unit::Money)
        .operand(
            "minWageHourly",
            "Мінімальна заробітна плата за годину",
            Unit::Money,
        )
        .operand(
            "compared",
            "Нарахування, що порівнюється з мінімальною зарплатою",
            Unit::Money,
        )
        .operand(
            "otherCompared",
            "Інші нарахування за місяць, що порівнюються з мінімальною зарплатою",
            Unit::Money,
        )
        .operand("zeroShare", "Нульова частка часу", Unit::Coef)
        .reason(
            why::TOPUP_HOURLY,
            Tone::Info,
            "погодинна оплата: мінімальна зарплата за годину × відпрацьовані години",
        )
        .reads_norm(keys::MIN_WAGE.code())
        .reads_norm(payroll_norms::MIN_WAGE_HOURLY.code())
        .help(HELP, "doc-payroll.accrual")
        .since(SINCE),
        &["amount"],
    ));

    // The recalculation of past months.
    m.contribute::<CalcRules>(accruals(
        CalcRule::new(RETRO_RECALC, "Перерахунок минулих місяців")
            .norm(Basis::verified(
                "Порядок № 4",
                "розд. II підрозд. 2 п. 1 (додаток Д1, графа 09, абзац до графи 17)",
                2026,
                7,
                17,
            ))
            .norm(Basis::verified("ПКУ", "пп. 169.4.1 абз. 3", 2026, 11, 1))
            .norm(Basis::verified(
                "Порядок № 100",
                "п. 3 абз. 2",
                2025,
                12,
                18,
            ))
            .operand(
                "salary",
                "Належить за окладом за поточними кадровими даними",
                Unit::Money,
            )
            .operand(
                "topup",
                "Належить доплати до мінімальної зарплати",
                Unit::Money,
            )
            .operand(
                "accrued",
                "Нараховано за місяць проведеними документами",
                Unit::Money,
            )
            .policy("payroll", "retroDepth")
            .help(HELP, "doc-payroll.accrual")
            .since(SINCE),
        &["amount"],
    ));

    // The recalculation of a past month caused by a late absence: a separate row, so that Д1 shows
    // a decrease of the worked time by a vacation, a sickness or a maternity leave as a negative
    // row and the rest of the recalculation with КТН 3.
    m.contribute::<CalcRules>(accruals(
        CalcRule::new(
            RETRO_RECALC_ABSENCE,
            "Перерахунок минулого місяця через відсутність, внесену пізніше",
        )
        .norm(Basis::verified(
            "Порядок № 4",
            "розд. II підрозд. 2 п. 1 (додаток Д1, графа 09)",
            2026,
            7,
            17,
        ))
        .operand(
            "salary",
            "Належить за окладом з урахуванням документа відсутності",
            Unit::Money,
        )
        .operand(
            "topup",
            "Належить доплати до мінімальної зарплати з урахуванням документа відсутності",
            Unit::Money,
        )
        .operand(
            "salaryBefore",
            "Належало за окладом без цього документа відсутності",
            Unit::Money,
        )
        .operand(
            "topupBefore",
            "Належало доплати до мінімальної зарплати без цього документа відсутності",
            Unit::Money,
        )
        .policy("payroll", "retroDepth")
        .help(HELP, "doc-payroll.accrual")
        .since("0.22.0"),
        &["amount"],
    ));

    // The offset of the accrual for the first half of the month.
    m.contribute::<CalcRules>(accruals(
        CalcRule::new(
            ADVANCE_OFFSET,
            "Зарахування нарахування за першу половину місяця",
        )
        .norm(kzpp("ст. 115 ч. 1, 3"))
        .operand(
            "firstHalf",
            "Оклад, нарахований за першу половину місяця",
            Unit::Money,
        )
        .help(HELP, "doc-payroll.accrual")
        .since(SINCE),
        &["amount"],
    ));

    // the idle time
    m.contribute::<CalcRules>(accruals(
        longer_week(CalcRule::new(
            IDLE_PAY,
            "Оплата часу простою не з вини працівника",
        ))
            .norm(kzpp("ст. 113 ч. 1, 3, 4"))
            .operand("salary", "Оклад", Unit::Money)
            .operand("tariff", "Годинна тарифна ставка", Unit::Money)
            .operand("workRate", "Ставка (частка посади)", Unit::Coef)
            .operand("idleDays", "Робочих днів простою", Unit::Days)
            .operand("idleHours", "Годин простою за графіком", Unit::Hours)
            .operand("normDays", "Норма днів місяця", Unit::Days)
            .operand(
                "idlePercent",
                "Оплата простою за обліковою політикою",
                Unit::Percent,
            )
            .operand("hundred", "Сто", Unit::Coef)
            .operand(
                "lawNumerator",
                "Частка оплати простою за законом — чисельник",
                Unit::Coef,
            )
            .operand(
                "lawDenominator",
                "Частка оплати простою за законом — знаменник",
                Unit::Coef,
            )
            .operand(
                "accruedSalary",
                "Оклад, уже нарахований за дні простою",
                Unit::Money,
            )
            .reads_norm(payroll_norms::IDLE_PAY_MIN_SHARE.code())
            .reason_norm(
                why::IDLE_TWO_THIRDS,
                Tone::Limit,
                "оплата за політикою менша за дві третини окладу — застосовано 2/3",
                kzpp("ст. 113 ч. 1"),
            )
            .reason_norm(
                why::IDLE_LEFT_TO_EMPLOYEE,
                Tone::Info,
                "переплату залишено працівникові (рішення в табелі): оплата простою — оклад, уже нарахований за ці дні",
                kzpp("ст. 113 ч. 1"),
            )
            .policy("payroll", "idlePayPercent")
            .help(HELP, "doc-payroll.accrual")
            .since(SINCE),
        &["amount"],
    ));

    // Overtime, night work, work on a day off.
    m.contribute::<CalcRules>(accruals(
        CalcRule::new(
            EXTRA_WORK,
            "Надурочна робота, робота в нічний і вечірній час, у вихідний день",
        )
        .norm(kzpp("ст. 54 ч. 3"))
        .norm(kzpp("ст. 61"))
        .norm(kzpp("ст. 72"))
        .norm(kzpp("ст. 97 ч. 1–2"))
        .norm(kzpp("ст. 106"))
        .norm(kzpp("ст. 107"))
        .norm(kzpp("ст. 108"))
        .operand("salary", "Оклад за повну ставку", Unit::Money)
        .operand("tariff", "Годинна тарифна ставка", Unit::Money)
        .operand("normHours", "Норма годин місяця", Unit::Hours)
        // The rate under summarized accounting is computed from the average monthly norm of the
        // period.
        .operand(
            "periodNormHours",
            "Норма годин облікового періоду",
            Unit::Hours,
        )
        .operand("periodMonths", "Місяців в обліковому періоді", Unit::Coef)
        .operand("hours", "Години", Unit::Hours)
        .operand("percent", "Відсоток годинної ставки", Unit::Percent)
        .operand(
            "paidOnce",
            "Уже оплачено в одинарному розмірі за табелем",
            Unit::Percent,
        )
        .operand("zeroPercent", "Нуль відсотків", Unit::Percent)
        .operand("hundred", "Сто", Unit::Coef)
        .operand(
            "payMult",
            "Кратність годинної ставки за законом",
            Unit::Coef,
        )
        .reads_norm(payroll_norms::OVERTIME_PAY_MULT.code())
        .reads_norm(payroll_norms::REST_DAY_PAY_MULT.code())
        .reads_norm(payroll_norms::NIGHT_PAY_MIN_PERCENT.code())
        .reason_norm(
            why::WEEKEND_HOURS_PAID,
            Tone::Info,
            "години вихідного дня вже оплачено погодинно за табелем; доплачується різниця до подвійного розміру",
            kzpp("ст. 72"),
        )
        .policy("payroll", "nightPercent")
        .policy("payroll", "eveningPercent")
        .policy("hr", "summarizedRateMonth")
        .help(HELP, "doc-payroll.accrual")
        .since(SINCE),
        &["amount"],
    ));

    // The regular allowances of the orders.
    m.contribute::<CalcRules>(accruals(
        CalcRule::new(ALLOWANCE, "Доплата чи надбавка за наказом")
            .norm(kzpp("ст. 97 ч. 1–2"))
            .operand("salary", "Оклад за повну ставку", Unit::Money)
            .operand("workRate", "Ставка", Unit::Coef)
            .operand("tariff", "Годинна тарифна ставка", Unit::Money)
            .operand("hours", "Години", Unit::Hours)
            .operand("percent", "Відсоток окладу за наказом", Unit::Percent)
            .operand("hundred", "Сто", Unit::Coef)
            .operand("monthly", "Сума на місяць за наказом", Unit::Money)
            .operand("days", "Відпрацьовано днів", Unit::Days)
            .operand("normDays", "Норма днів місяця", Unit::Days)
            .operand("normHours", "Норма годин місяця", Unit::Hours)
            .operand("none", "Немає норми робочого часу", Unit::Money)
            .help(HELP, "doc-payroll.accrual")
            .since(SINCE),
        &["amount", "base", "percent", "hours", "days", "normDays"],
    ));
    m.contribute::<CalcRules>(accruals(
        CalcRule::new(
            ALLOWANCE_RECALC,
            "Перерахунок доплати чи надбавки за минулий місяць",
        )
        .norm(kzpp("ст. 97 ч. 1–2"))
        .operand("due", "Належить за місяць за чинними наказами", Unit::Money)
        .operand("accrued", "Нараховано за місяць", Unit::Money)
        .help(HELP, "doc-payroll.accrual")
        .since(SINCE),
        &["amount"],
    ));

    // The bonus of an incentive order.
    m.contribute::<CalcRules>(accruals(
        CalcRule::new(PLANNED_BONUS, "Премія за наказом про заохочення")
            .norm(zop("ст. 2 ч. 2–3"))
            .norm(zop("ст. 15"))
            .norm(kzpp("ст. 97 ч. 2–3"))
            .norm(kzpp("ст. 143"))
            .norm(kzpp("ст. 144 ч. 2"))
            .operand("bonus", "Сума премії за наказом", Unit::Money)
            .help(HELP, "doc-payroll.accrual")
            .since(SINCE),
        &["amount"],
    ));

    // Compensation for delayed wages: the months of delay are counted in calendar months from the
    // month of the income (a provisional decision, named by the case).
    m.contribute::<CalcRules>(accruals(
        CalcRule::new(
            DELAY_COMPENSATION,
            "Компенсація втрати частини заробітної плати через порушення строків її виплати",
        )
        .norm(law_2050("ст. 2"))
        .norm(law_2050("ст. 3"))
        .norm(law_2050("ст. 4"))
        .norm(order_159("п. 4"))
        .operand(
            "paid",
            "Виплачена із затримкою зарплата за місяць (після утримання податків)",
            Unit::Money,
        )
        .operand(
            "cpi",
            "Індекс споживчих цін місяця періоду невиплати",
            Unit::Percent,
        )
        .operand(
            "hundredIndex",
            "Сто відсотків (індекс без зростання)",
            Unit::Percent,
        )
        .operand("hundred", "Сто (приріст — у відсотках)", Unit::Coef)
        .reason_norm(
            delay_reasons::DELAY_MONTHS,
            Tone::Info,
            "зарплату виплачено із затримкою на один і більше календарних місяців: компенсація нараховується в місяці виплати; ІСЦ місяця доходу й місяця виплати не враховуються",
            law_2050("ст. 2"),
        )
        .table(
            "cpi",
            "Індекси споживчих цін періоду невиплати",
            &[("period", "Місяць"), ("index", "Індекс споживчих цін місяця")],
        )
        .reads_norm(payroll_norms::CPI_MONTHLY.code())
        .reads_norm(payroll_norms::DELAY_COMPENSATION_MIN_MONTHS.code())
        .help(HELP, "doc-payroll.salary_payment")
        .since(SINCE),
        &["amount", "base", "percent"],
    ));
}

/// Закон № 2050-III «Про компенсацію громадянам втрати частини доходів у зв'язку з порушенням
/// строків їх виплати», ст. 3 in the redaction of № 431-IV від 16.01.2003.
fn law_2050(article: &str) -> Basis {
    Basis::verified("Закон № 2050-III", article, 2003, 1, 16)
}

/// Порядок проведення компенсації № 159 (постанова КМУ від 21.02.2001), redaction 14.04.2021
/// (№ 355).
fn order_159(article: &str) -> Basis {
    Basis::verified("Порядок № 159", article, 2021, 4, 14)
}
