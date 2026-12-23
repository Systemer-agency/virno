//! The calculation that a print form shows, read from the stored explanation of the printed version
//! of the document: the month table of an average, the daily average and its cap, the parts of a
//! payment, the norms of the rule and a row's calculation in one line. The form does not recompute
//! the average, so a parameter or the initial earnings changed after the document was saved do not
//! change what it prints.
//!
//! A version saved before the program kept explanations has no trace of the subject; the form then
//! computes the calculation again and says so with [`RECOMPUTED_NOTE`].
//!
//! The columns of the table `months` are those of `calc::average::months_table` (`period`, `from`,
//! `to`, `calendarDays`, `holidays`, `excludedDays`, `excludedWhy`, `days`, `earnings`, `maxBase`,
//! `normDays`, `counted`); a column missing from the trace is not printed.

use kernel::{FractionalDays, Percent};
use std::collections::BTreeMap;

use chrono::NaiveDate;
use engine::App;
use engine::explain::{CalcRule, Subject, text};
use engine::prelude::*;
use kernel::trace::{Node, NodeKind, Op, Source, Trace, TraceTable};
use print::data::{self, Align, Col, Table};
use print::format;

use crate::payroll::calc::average::{CapKind, Order};
use crate::payroll::domain::rules::average::avg_reasons as r;
use crate::payroll::explain::average::{cap_label, month_column};
use crate::print::common::hryvnias;

/// The note on a calculation computed again at print time: the printed version has no stored
/// explanation (it was saved before the program kept them).
pub(crate) const RECOMPUTED_NOTE: &str = "Розрахунок відтворено на дату друку: документ записано до того, як програма почала зберігати розрахунок разом із документом, тому числа розрахунку обчислено наново за даними на дату друку.";

/// The maximum length, in characters, of a one-line calculation printed under a row of a payslip or
/// a notice. A longer line keeps the formula with its result and drops the reason texts; a formula
/// that is still longer is cut at a word and ends with «…» (the program shows the whole
/// calculation, Shift+F1 on the value).
pub(crate) const FORMULA_MAX_CHARS: usize = 160;

/// The stored trace of `subject` for the printed version of `doc`; `None` if there is no
/// explanation.
pub(crate) fn trace(ctx: &PrintCtx<'_>, doc: &Document, subject: Subject) -> Result<Option<Trace>> {
    ctx.explanation_of(doc, &subject)
}

/// The trace of a field of the header.
pub(crate) fn field(ctx: &PrintCtx<'_>, doc: &Document, name: &str) -> Result<Option<Trace>> {
    trace(ctx, doc, Subject::field(name))
}

/// The trace of a cell of a table part.
pub(crate) fn cell(
    ctx: &PrintCtx<'_>,
    doc: &Document,
    table: &str,
    row: usize,
    name: &str,
) -> Result<Option<Trace>> {
    trace(ctx, doc, Subject::cell(table, row, name))
}

fn rule_of<'a>(app: &'a App, trace: &Trace) -> Option<&'a CalcRule> {
    app.calc_rule(trace.rule())
}

/// The calculation in one line, as the explanations API returns it (`text`).
pub(crate) fn line(app: &App, trace: &Trace) -> String {
    text::line(trace, rule_of(app, trace))
}

/// The texts of the reasons of a trace, as [`line`] appends them («; …»).
fn reasons_suffix(app: &App, trace: &Trace) -> String {
    let rule = rule_of(app, trace);
    trace
        .reasons()
        .iter()
        .map(|x| format!("; {}", text::reason_text(x, rule)))
        .collect()
}

/// The formula with its result («240 000,00 / 365 дн. = 657,53»): [`line`] without the reasons.
pub(crate) fn formula_with_result(app: &App, trace: &Trace) -> String {
    let full = line(app, trace);
    let suffix = reasons_suffix(app, trace);
    // saturate: print: a missing or unreadable value prints as a blank cell (the document was
    // checked when posted)
    full.strip_suffix(&suffix).unwrap_or(&full).to_string()
}

/// The formula alone («240 000,00 / 365 дн.»).
pub(crate) fn formula_only(app: &App, trace: &Trace) -> String {
    let f = formula_with_result(app, trace);
    let result = format!(" = {}", text::value_text(&trace.result()));
    // saturate: print: a missing or unreadable value prints as a blank cell (the document was
    // checked when posted)
    f.strip_suffix(&result).unwrap_or(&f).to_string()
}

/// Shortens the one-line calculation `full` (whose formula with the result is `formula`) to fit
/// [`FORMULA_MAX_CHARS`].
pub(crate) fn shorten(full: &str, formula: &str) -> String {
    if full.chars().count() <= FORMULA_MAX_CHARS {
        return full.to_string();
    }
    if formula.chars().count() < FORMULA_MAX_CHARS {
        return format!("{formula}; …");
    }
    let cut: String = formula.chars().take(FORMULA_MAX_CHARS - 2).collect();
    let cut = match cut.rsplit_once(' ') {
        Some((head, _)) if !head.is_empty() => head,
        _ => cut.as_str(),
    };
    format!("{} …", cut.trim_end())
}

/// The one-line calculations of the several rows that make up one printed line (a salary with
/// several terms). `None` if any of them has no trace, because a partial formula would mislead.
pub(crate) fn joined_short_lines(app: &App, traces: &[Option<Trace>]) -> Option<String> {
    if traces.is_empty() {
        return None;
    }
    let mut parts = Vec::new();
    for t in traces {
        parts.push(t.as_ref()?);
    }
    let fulls: Vec<String> = parts.iter().map(|t| line(app, t)).collect();
    let formulas: Vec<String> = parts.iter().map(|t| formula_with_result(app, t)).collect();
    Some(shorten(&fulls.join("; "), &formulas.join("; ")))
}

/// The one-line calculation of a printed line, from the stored explanations of its rows
/// (`table/<row>/field` of each document). It is the `text` of the explanations API, shortened by
/// [`FORMULA_MAX_CHARS`]; rows with a zero value are left out. It is empty if a row has no
/// explanation (a version saved before explanations were kept, a value changed by hand), because a
/// partial formula would mislead.
pub(crate) fn rows_formula(
    ctx: &PrintCtx<'_>,
    docs: &BTreeMap<Id, &Document>,
    rows: &[(Id, usize)],
    table: &str,
    field: &str,
) -> Result<String> {
    let mut traces = Vec::new();
    for (id, i) in rows {
        let Some(doc) = docs.get(id) else {
            return Ok(String::new());
        };
        let zero = doc
            .rows(table)
            .get(*i)
            .map(|r| r.get_amount(field).map(|a| a.is_zero()))
            .transpose()?
            .is_none_or(|b| b);
        if zero {
            continue;
        }
        traces.push(cell(ctx, doc, table, *i, field)?);
    }
    // saturate: print: a missing or unreadable value prints as a blank cell (the document was
    // checked when posted)
    Ok(joined_short_lines(ctx.app(), &traces).unwrap_or_default())
}

// ---------------------------------------------------------------------------------------------
// Norms

/// The verified norms of the rules in `traces` that are in force on `date`, by act: the norms of
/// each whole rule and those of the operands and reasons the calculation went through. Unverified
/// norms and the basis of a decision (a provisional decision while a question is open) are not
/// printed: `Норми: Порядок № 1266 п. 3 абз. 1, п. 5; Закон № 1105-XIV ст. 25.` Empty if there are
/// none.
pub(crate) fn norms_text(app: &App, traces: &[&Trace], date: NaiveDate) -> String {
    let mut acts: Vec<(String, Vec<String>)> = Vec::new();
    let mut add = |act: &str, article: &str| {
        let i = match acts.iter().position(|(a, _)| a == act) {
            Some(i) => i,
            None => {
                acts.push((act.to_string(), Vec::new()));
                acts.len() - 1
            }
        };
        if !acts[i].1.iter().any(|a| a == article) {
            acts[i].1.push(article.to_string());
        }
    };
    for t in traces {
        let Some(rule) = rule_of(app, t) else {
            continue;
        };
        let mut codes: Vec<String> = t.reasons().iter().map(|x| x.code().to_string()).collect();
        for n in t.operands() {
            if let Some((code, _)) = n.operand() {
                codes.push(code.to_string());
            }
        }
        for n in rule.norms_on(date) {
            let of_used = n.of.as_ref().is_none_or(|of| codes.contains(of));
            if n.norm.verified && n.norm.is_given() && of_used {
                add(&n.norm.act, &n.norm.article);
            }
        }
        for x in t.reasons() {
            if let Some(n) = rule.reason_def(x.code()).and_then(|d| d.norm.as_ref())
                && n.verified
                && n.is_given()
            {
                add(&n.act, &n.article);
            }
        }
    }
    if acts.is_empty() {
        return String::new();
    }
    let list: Vec<String> = acts
        .iter()
        .map(|(act, articles)| format!("{act} {}", articles.join(", ")))
        .collect();
    format!("Норми: {}.", list.join("; "))
}

// ---------------------------------------------------------------------------------------------
// The month table of an average

fn column_index(t: &TraceTable, key: &str) -> Option<usize> {
    t.columns().iter().position(|c| c.key() == key)
}

fn has_column(t: &TraceTable, key: &str) -> bool {
    column_index(t, key).is_some()
}

fn cell_text<'a>(t: &'a TraceTable, row: usize, key: &str) -> Option<&'a str> {
    let i = column_index(t, key)?;
    t.rows().get(row)?.get(i)?.as_deref()
}

fn amount_of(s: Option<&str>) -> Amount {
    // saturate: print: a missing or unreadable value prints as a blank cell (the document was
    // checked when posted)
    s.and_then(|v| v.parse().ok()).unwrap_or(Amount::ZERO)
}

fn decimal_of(s: Option<&str>) -> Decimal {
    // saturate: print: a missing or unreadable value prints as a blank cell (the document was
    // checked when posted)
    s.and_then(|v| v.parse().ok()).unwrap_or(Decimal::ZERO)
}

fn date_of(s: Option<&str>) -> Option<NaiveDate> {
    // saturate: print: a missing or unreadable value prints as a blank cell (the document was
    // checked when posted)
    NaiveDate::parse_from_str(s?, "%Y-%m-%d").ok()
}

fn days_text(d: Decimal) -> String {
    format::decimal(d.normalize(), 0, 2)
}

/// One month of the `months` table in an average's trace, with the values the document was
/// calculated with (the inverse of `calc::average::months_table`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct TracedMonth {
    pub period: Option<Period>,
    pub from: Option<NaiveDate>,
    pub to: Option<NaiveDate>,
    pub calendar_days: FractionalDays,
    pub holidays: FractionalDays,
    pub excluded_days: FractionalDays,
    /// Codes of the reasons the days are excluded for.
    pub why: Vec<String>,
    pub days: FractionalDays,
    pub earnings: Amount,
    pub max_base: Option<Amount>,
    pub norm_days: FractionalDays,
    pub counted: Amount,
}

impl TracedMonth {
    pub(crate) fn from_row(t: &TraceTable, i: usize) -> TracedMonth {
        let c = |k: &str| cell_text(t, i, k);
        TracedMonth {
            // saturate: print: a missing or unreadable value prints as a blank cell (the document was
            // checked when posted)
            period: c("period").and_then(|p| p.parse().ok()),
            from: date_of(c("from")),
            to: date_of(c("to")),
            calendar_days: FractionalDays::new(decimal_of(c("calendarDays"))),
            holidays: FractionalDays::new(decimal_of(c("holidays"))),
            excluded_days: FractionalDays::new(decimal_of(c("excludedDays"))),
            why: c("excludedWhy")
                .map(|w| {
                    w.split(',')
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_string)
                        .collect()
                })
                // saturate: print: a missing or unreadable value prints as a blank cell (the document was
                // checked when posted)
                .unwrap_or_default(),
            days: FractionalDays::new(decimal_of(c("days"))),
            earnings: amount_of(c("earnings")),
            max_base: c("maxBase").map(|v| amount_of(Some(v))),
            norm_days: FractionalDays::new(decimal_of(c("normDays"))),
            counted: amount_of(c("counted")),
        }
    }

    pub(crate) fn all(t: &TraceTable) -> Vec<TracedMonth> {
        (0..t.rows().len())
            .map(|i| TracedMonth::from_row(t, i))
            .collect()
    }

    /// `липень 2025 р.`, with the first day when the month is incomplete (`з 09.02.2025`).
    fn label(&self) -> String {
        let Some(p) = self.period else {
            return String::new();
        };
        let label = format::period(p);
        match self.from {
            Some(f) if f != p.first_day() => format!("{label} (з {})", format::date(f)),
            _ => label,
        }
    }
}

/// The cause of excluded days as printed: the rule's reason text without «виключено дні» and
/// without the explanation after a colon («тимчасової непрацездатності», «місяць виключено
/// повністю»).
fn why_label(rule: Option<&CalcRule>, code: &str) -> String {
    let label = rule
        .and_then(|r| r.reason_def(code))
        .map(|d| d.label.clone())
        .unwrap_or_else(|| code.to_string());
    // saturate: print: a missing or unreadable value prints as a blank cell (the document was
    // checked when posted)
    let label = label.strip_prefix("виключено дні ").unwrap_or(&label);
    // saturate: print: a missing or unreadable value prints as a blank cell (the document was
    // checked when posted)
    let label = label.split(':').next().unwrap_or(label).trim();
    label.to_string()
}

/// The month table from an average's trace, with the columns the trace has; `None` if there is no
/// table (an average calculated from the salary).
pub(crate) fn months_table(app: &App, trace: &Trace) -> Option<Value> {
    let t = trace.table("months")?;
    let rule = rule_of(app, trace);
    let months = TracedMonth::all(t);
    let causes: Vec<String> = months
        .iter()
        .map(|m| {
            m.why
                .iter()
                .map(|c| why_label(rule, c))
                .collect::<Vec<_>>()
                .join("; ")
        })
        .collect();
    let with_causes = causes.iter().any(|c| !c.is_empty());
    let two_months = has_column(t, "normDays");
    // The column names are those of the explanation (`explain::average::month_column`).
    // saturate: print: an absent or unreadable value prints as a blank cell of the form (the
    // document was checked when posted)
    let order = Order::of_rule(trace.rule()).unwrap_or(if two_months {
        Order::O100Other
    } else {
        Order::O1266
    });
    let name = |key: &str| month_column(order, key).to_string();
    let money = |key: &str| format!("{}, грн", month_column(order, key));
    let max_base = has_column(t, "maxBase");
    let holidays = has_column(t, "holidays");

    // (header, width, cell of a month, total)
    type Cell = Box<dyn Fn(usize, &TracedMonth) -> String>;
    let mut cols: Vec<(Col, Cell, String)> = Vec::new();
    let sum = |f: fn(&TracedMonth) -> Decimal| -> Decimal { months.iter().map(f).sum() };
    let sum_amount = |f: fn(&TracedMonth) -> Amount| -> Amount { months.iter().map(f).sum() };
    cols.push((
        Col::text(&name("period"), 2),
        Box::new(|_, m: &TracedMonth| m.label()),
        "Разом".to_string(),
    ));
    if two_months {
        cols.push((
            Col::fixed(&name("normDays"), 20, Align::Right),
            Box::new(|_, m: &TracedMonth| days_text(m.norm_days.decimal())),
            days_text(sum(|m| m.norm_days.decimal())),
        ));
        cols.push((
            Col::fixed(&name("days"), 22, Align::Right),
            Box::new(|_, m: &TracedMonth| days_text(m.days.decimal())),
            days_text(sum(|m| m.days.decimal())),
        ));
    } else {
        cols.push((
            Col::fixed(&name("calendarDays"), 18, Align::Right),
            Box::new(|_, m: &TracedMonth| days_text(m.calendar_days.decimal())),
            days_text(sum(|m| m.calendar_days.decimal())),
        ));
        if holidays {
            cols.push((
                Col::fixed(&name("holidays"), 18, Align::Right),
                Box::new(|_, m: &TracedMonth| days_text(m.holidays.decimal())),
                days_text(sum(|m| m.holidays.decimal())),
            ));
        }
        cols.push((
            Col::fixed(&name("excludedDays"), 18, Align::Right),
            Box::new(|_, m: &TracedMonth| days_text(m.excluded_days.decimal())),
            days_text(sum(|m| m.excluded_days.decimal())),
        ));
    }
    if with_causes {
        let causes = causes.clone();
        cols.push((
            Col::text(&name("excludedWhy"), 2),
            Box::new(move |i, _| causes[i].clone()),
            String::new(),
        ));
    }
    if !two_months {
        cols.push((
            Col::fixed(&name("days"), 18, Align::Right),
            Box::new(|_, m: &TracedMonth| days_text(m.days.decimal())),
            days_text(sum(|m| m.days.decimal())),
        ));
    }
    cols.push((
        Col::fixed(&money("earnings"), 21, Align::Right),
        Box::new(|_, m: &TracedMonth| format::amount(m.earnings)),
        format::amount(sum_amount(|m| m.earnings)),
    ));
    if max_base {
        cols.push((
            Col::fixed(&money("maxBase"), 22, Align::Right),
            // saturate: print: a missing or unreadable value prints as a blank cell (the document was
            // checked when posted)
            Box::new(|_, m: &TracedMonth| m.max_base.map(format::amount).unwrap_or_default()),
            String::new(),
        ));
    }
    cols.push((
        Col::fixed(&money("counted"), 22, Align::Right),
        Box::new(|_, m: &TracedMonth| format::amount(m.counted)),
        format::amount(sum_amount(|m| m.counted)),
    ));

    let mut table = Table::new(cols.iter().map(|(c, _, _)| c.clone()).collect()).size(70);
    for (i, m) in months.iter().enumerate() {
        table.row(cols.iter().map(|(_, f, _)| f(i, m)).collect());
    }
    table.bold_row(cols.iter().map(|(_, _, total)| total.clone()).collect());
    table.fit_width(data::PORTRAIT_WIDTH_MM);
    Some(table.to_json())
}

/// The base period from an average's trace: `з 01.02.2025 по 31.01.2026` (from the first day of the
/// table's first month to the last day of its last month).
pub(crate) fn base_period(trace: &Trace) -> String {
    let Some(t) = trace.table("months") else {
        return String::new();
    };
    let n = t.rows().len();
    if n == 0 {
        return String::new();
    }
    match (
        date_of(cell_text(t, 0, "from")),
        date_of(cell_text(t, n - 1, "to")),
    ) {
        (Some(a), Some(b)) => format!("з {} по {}", format::date(a), format::date(b)),
        _ => String::new(),
    }
}

/// The value of a trace before it was rounded to the kopeck: for a daily average
/// `round2(earnings / days)` (`avgDaily`), it is `earnings / days`; for an unrounded formula
/// (`avgMonthly`, a nested average), the result itself. That is the daily average the payments by
/// it are computed from, so a product printed with it gives the payment.
pub(crate) fn unrounded(trace: &Trace) -> Option<Decimal> {
    match trace.formula().kind() {
        NodeKind::Op {
            op: Op::Round { .. },
            args,
        } => args.first().and_then(|a| a.value().decimal()),
        NodeKind::Op { .. }
        | NodeKind::Operand { .. }
        | NodeKind::SumOf { .. }
        | NodeKind::Child { .. } => trace.result().decimal(),
    }
}

/// The value of the first operand `code` in a trace's formula.
fn operand(trace: &Trace, code: &str) -> Option<Decimal> {
    trace
        .operands()
        .into_iter()
        .find(|n| n.operand().is_some_and(|(c, _)| c == code))
        .map(Node::decimal)
}

fn money(trace: &Trace) -> Amount {
    // saturate: print: a missing or unreadable value prints as a blank cell (the document was
    // checked when posted)
    Amount::new(trace.result().decimal().unwrap_or_default())
}

/// The cap of the daily average of a trace: its kind, the label and the average before it.
fn cap(trace: &Trace) -> Option<(String, Amount)> {
    for kind in [
        CapKind::MaxBase,
        CapKind::ShortTenure,
        CapKind::ShortTenureMaternity,
        CapKind::FloorMinWage,
        CapKind::DiiaEsvPaid,
    ] {
        let Some(reason) = trace.reason(kind.reason()) else {
            continue;
        };
        let month = reason
            .get("month")
            .and_then(|v| v.as_period())
            .unwrap_or_else(|| Period::of(NaiveDate::MIN));
        let avg_days = reason
            .get("avgMonthDays")
            .and_then(|v| v.decimal())
            // saturate: print: a missing or unreadable value prints as a blank cell (the document was
            // checked when posted)
            .unwrap_or_default();
        let before = reason
            .get("before")
            .and_then(|v| v.decimal())
            .map(Amount::new)
            // saturate: print: a missing or unreadable value prints as a blank cell (the document was
            // checked when posted)
            .unwrap_or(Amount::ZERO);
        return Some((cap_label(kind, month, avg_days), before));
    }
    None
}

/// Whether a reason is printed in the table or in the lines of the average, not in its note.
fn shown_elsewhere(code: &str) -> bool {
    code.starts_with("AVG_EXCLUDED_")
        || CapKind::of_reason(code).is_some()
        || code == r::AVG_BY_SALARY
}

fn sentence(s: &str) -> String {
    let mut c = s.chars();
    let mut out: String = match c.next() {
        Some(f) => f.to_uppercase().chain(c).collect(),
        None => return String::new(),
    };
    if !out.ends_with('.') {
        out.push('.');
    }
    out
}

/// The reason texts of a trace that its table and lines do not show (bonuses counted in part,
/// earlier months of work, months without data, the unrounded average), as sentences.
pub(crate) fn reasons_note(app: &App, trace: &Trace) -> String {
    let rule = rule_of(app, trace);
    trace
        .reasons()
        .iter()
        .filter(|x| !shown_elsewhere(x.code()))
        .map(|x| sentence(&text::reason_text(x, rule)))
        .collect::<Vec<_>>()
        .join(" ")
}

/// The lines of a daily average: the earnings and days of the base period and the daily average
/// (with its cap), or the calculation from the salary if there were no earnings.
pub(crate) fn average_lines(app: &App, trace: &Trace) -> Value {
    let daily = money(trace);
    if trace.reason(r::AVG_BY_SALARY).is_some() {
        let mut lines = Vec::new();
        if let Some(s) = operand(trace, "salary") {
            lines.push(json!(["Оклад", hryvnias(Amount::new(s))]));
        }
        if let Some(rate) = operand(trace, "rate") {
            lines.push(json!(["Ставка", format::decimal(rate.normalize(), 0, 4)]));
        }
        if trace.reason(r::AVG_SALARY_BELOW_MIN_WAGE).is_some()
            && let Some(mw) = operand(trace, "minWage")
        {
            lines.push(json!([
                "Мінімальна заробітна плата (оклад менший за неї)",
                hryvnias(Amount::new(mw))
            ]));
        }
        lines.push(json!([
            format!(
                "Середньоденна заробітна плата з окладу: {}",
                formula_only(app, trace)
            ),
            hryvnias(daily)
        ]));
        return Value::Array(lines);
    }
    let t = trace.table("months");
    let earnings = t
        .and_then(|t| t.total_of("counted").map(|v| amount_of(Some(v))))
        .or_else(|| operand(trace, "earnings").map(Amount::new))
        // saturate: print: a missing or unreadable value prints as a blank cell (the document was
        // checked when posted)
        .unwrap_or(Amount::ZERO);
    let days = t
        .and_then(|t| t.total_of("days").map(|v| decimal_of(Some(v))))
        .or_else(|| operand(trace, "days"))
        // saturate: print: a missing or unreadable value prints as a blank cell (the document was
        // checked when posted)
        .unwrap_or_default();
    let days_label = if Order::of_rule(trace.rule()) == Some(Order::O100Other) {
        "Кількість відпрацьованих робочих днів розрахункового періоду"
    } else {
        "Кількість днів розрахункового періоду"
    };
    let mut lines = vec![
        json!(["Заробіток за розрахунковий період", hryvnias(earnings)]),
        json!([days_label, days_text(days)]),
    ];
    let shown = format!(
        "Середньоденна заробітна плата: {} : {}",
        format::amount(earnings),
        days_text(days)
    );
    match cap(trace) {
        Some((label, before)) => {
            lines.push(json!([shown, hryvnias(before)]));
            lines.push(json!([
                format!("Середньоденна з обмеженням ({label})"),
                hryvnias(daily)
            ]));
        }
        None => lines.push(json!([shown, hryvnias(daily)])),
    }
    Value::Array(lines)
}

/// The block of an average for the templates (`basePeriod`, `months`, `lines`, `text`, `norms`,
/// `recomputed`), built from its trace. `norms` holds the traces whose norms are printed under it
/// (the average and the payments by it).
pub(crate) fn average_block(app: &App, trace: &Trace, norms: &[&Trace], date: NaiveDate) -> Value {
    json!({
        "basePeriod": base_period(trace),
        // saturate: print: a missing or unreadable value prints as a blank cell (the document was
        // checked when posted)
        "months": if trace.reason(r::AVG_BY_SALARY).is_some() { Value::Null } else { months_table(app, trace).unwrap_or(Value::Null) },
        "lines": average_lines(app, trace),
        "text": reasons_note(app, trace),
        "norms": norms_text(app, norms, date),
        "recomputed": "",
    })
}

// ---------------------------------------------------------------------------------------------
// The parts of a payment by an average

/// One part of a payment by an average: `average × days × percent / 100` for the days of
/// `from..=to`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PayPart {
    pub from: Option<NaiveDate>,
    pub to: Option<NaiveDate>,
    pub days: FractionalDays,
    pub percent: Option<Percent>,
    pub amount: Amount,
}

fn find_operand<'a>(node: &'a Node, code: &str) -> Option<&'a Node> {
    let mut found = None;
    node.walk(&mut |n: &'a Node| {
        if found.is_none() && n.operand().is_some_and(|(c, _)| c == code) {
            found = Some(n);
        }
    });
    found
}

fn is_round(node: &Node) -> bool {
    matches!(
        node.kind(),
        NodeKind::Op {
            op: Op::Round { .. },
            ..
        }
    )
}

fn collect_parts(node: &Node, out: &mut Vec<PayPart>) {
    if is_round(node)
        && let Some(days) = find_operand(node, "days")
    {
        let inner = node.args().iter().any(|a| has_part(a));
        if !inner {
            let (from, to) = match days.operand() {
                Some((_, Source::Calendar { from, to })) => (Some(*from), Some(*to)),
                _ => (None, None),
            };
            out.push(PayPart {
                from,
                to,
                days: FractionalDays::new(days.decimal()),
                percent: (find_operand(node, "percent").map(Node::decimal)).map(Percent::new),
                amount: Amount::new(node.decimal()),
            });
            return;
        }
    }
    for a in node.args() {
        collect_parts(a, out);
    }
}

fn has_part(node: &Node) -> bool {
    let mut found = false;
    node.walk(&mut |n: &Node| {
        if !found && is_round(n) && find_operand(n, "days").is_some() {
            found = true;
        }
    });
    found
}

/// The parts of a payment by an average in the formula of its trace (a sick pay of two months:
/// one part a month), left to right.
pub(crate) fn pay_parts(trace: &Trace) -> Vec<PayPart> {
    let mut out = Vec::new();
    collect_parts(trace.formula(), &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_line_keeps_the_formula_and_drops_the_reasons() {
        let formula = "(4 500,00 − 1 664,00) × 18 % = 510,48";
        let reasons = "; пільгу застосовано: ".to_string() + &"дуже довге пояснення ".repeat(10);
        let full = format!("{formula}{reasons}");
        assert_eq!(shorten(formula, formula), formula);
        assert_eq!(shorten(&full, formula), format!("{formula}; …"));
        let long = "1 000,00 + ".repeat(20) + "1 000,00 = 21 000,00";
        let cut = shorten(&long, &long);
        assert!(cut.ends_with(" …"), "{cut}");
        assert!(cut.chars().count() <= FORMULA_MAX_CHARS, "{cut}");
    }

    #[test]
    fn the_cause_of_excluded_days_is_short() {
        assert_eq!(why_label(None, "AVG_EXCLUDED_SICK"), "AVG_EXCLUDED_SICK");
        let rule = CalcRule::new("payroll.average_1266", "Середня")
            .reason(
                r::AVG_EXCLUDED_SICK,
                engine::explain::Tone::Info,
                "виключено дні тимчасової непрацездатності",
            )
            .reason(
                r::AVG_EXCLUDED_WHOLE_MONTH,
                engine::explain::Tone::Info,
                "місяць виключено повністю: усі його робочі дні не відпрацьовано з поважних причин",
            );
        assert_eq!(
            why_label(Some(&rule), r::AVG_EXCLUDED_SICK),
            "тимчасової непрацездатності"
        );
        assert_eq!(
            why_label(Some(&rule), r::AVG_EXCLUDED_WHOLE_MONTH),
            "місяць виключено повністю"
        );
    }
}
