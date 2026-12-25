//! Explanations of the averages and of the payments based on them: the daily average of Порядок
//! № 1266 (sick pay, maternity benefit) and of Порядок № 100 (12 months: vacation, compensation; 2
//! months: business trips, state duties, severance), the sick pay by the days of the employer and
//! of the Pension Fund, the maternity benefit, the vacation pay and its compensation, the pay by
//! the average and the severance.
//!
//! The numbers come from the rows of the sick pay ([`crate::payroll::calc::sick`]) and of the
//! maternity benefit in `payroll.accrual`, and from the fields and rows of `payroll.sick_leave`,
//! `payroll.maternity_leave`, `payroll.average_payment`, `hr.vacation`, `hr.dismissal` and
//! `hr.business_trip`. The averages are in [`crate::payroll::calc::average`], the arithmetic in
//! [`crate::payroll::domain::rules::average`].
//!
//! The notes of the documents («Розрахунок», the field `calculation`) are written from the traces
//! ([`note`], [`pay_line`]) in their established wording, which the cases and the print forms keep;
//! the explanation itself (`text`) is the line of the engine. [`register`] declares the rules: the
//! norms checked against the primary sources, the operands, the reasons, the parameters, the basis
//! and the cases.

use chrono::NaiveDate;
use engine::Basis;

use crate::payroll::model::norms as payroll_norms;
use engine::explain::{CalcRule, CalcRules, Tone};
use engine::norms::keys;
use engine::prelude::*;
use kernel::trace::{Node, NodeKind, Trace, TraceTable, Unit};

use crate::domain::text::{fmt_amount, fmt_exact};
use crate::hr::doc_types;
use crate::payroll::calc::ACCRUAL_DOC;
use crate::payroll::calc::average::{CapKind, Order};
use crate::payroll::domain::rules::average::avg_reasons as r;

/// The daily average of Порядок № 1266.
pub const AVERAGE_1266: &str = "payroll.average_1266";
/// The sick pay: the days of the employer and of the Pension Fund, the percent by the tenure.
pub const SICK_PAY: &str = "payroll.sick_pay";
/// The maternity benefit.
pub const MATERNITY_BENEFIT: &str = "payroll.maternity_benefit";
/// The daily average of Порядок № 100 (12 months).
pub const AVERAGE_100: &str = "payroll.average_100";
/// The vacation pay.
pub const VACATION_PAY: &str = "payroll.vacation_pay";
/// Compensation for unused vacation.
pub const VACATION_COMPENSATION: &str = "payroll.vacation_compensation";
/// The average earnings of 2 months (Порядок № 100, п. 8).
pub const AVERAGE_100_OTHER: &str = "payroll.average_100_other";
/// The pay by the average: business trips, state duties, blood donation.
pub const AVERAGE_PAY: &str = "payroll.average_pay";
/// The severance pay.
pub const SEVERANCE: &str = "payroll.severance";

/// Codes of the rules of this area.
pub const CODES: &[&str] = &[
    AVERAGE_1266,
    SICK_PAY,
    MATERNITY_BENEFIT,
    AVERAGE_100,
    VACATION_PAY,
    VACATION_COMPENSATION,
    AVERAGE_100_OTHER,
    AVERAGE_PAY,
    SEVERANCE,
];

/// The label of a cap of the daily average («максимальна база ЄСВ за грудень 2025 року / 30,44»):
/// the reason of the trace and [`crate::payroll::calc::average::Average::cap_reason`].
pub fn cap_label(kind: CapKind, month: Period, avg_days: Decimal) -> String {
    let days = avg_days.normalize().to_string().replace('.', ",");
    match kind {
        CapKind::MaxBase => format!("максимальна база ЄСВ за {} / {days}", month.label_ua()),
        CapKind::ShortTenure => format!(
            "страховий стаж менше 6 місяців — мінімальна зарплата за {} / {days}",
            month.label_ua()
        ),
        CapKind::ShortTenureMaternity => format!(
            "страховий стаж менше 6 місяців — 2 мінімальні зарплати за {} / {days}",
            month.label_ua()
        ),
        CapKind::FloorMinWage => format!("не менше мінімальної зарплати / {days}"),
        CapKind::DiiaEsvPaid => format!(
            "спеціаліст резидента Дія Сіті — зарплата за {}, з якої сплачено ЄСВ, / {days}",
            month.label_ua()
        ),
    }
}

/// The warning about the months of the base period before the start of accounting that have no
/// earnings. `months` lists their runs («серпень 2025 – червень 2026»).
pub fn missing_text(months: &str, since: Option<NaiveDate>) -> String {
    let since = since
        .map(|d| {
            format!(
                " (облік у програмі ведеться з {})",
                kernel::format_date_ua(d)
            )
        })
        // saturate: a calculation explanation shows a missing operand as 0 / blank; no number in
        // the books changes
        .unwrap_or_default();
    format!(
        "немає даних про заробіток за {months} — місяці розрахункового періоду до початку обліку{since}: середній без них занижено. Внесіть заробіток цих місяців документом «Початкові дані для середнього заробітку» (Зарплата) і перерахуйте документ"
    )
}

/// The cells of the table column with the given key.
fn column<'a>(t: &'a TraceTable, key: &str) -> Vec<Option<&'a str>> {
    let Some(i) = t.columns().iter().position(|c| c.key() == key) else {
        return Vec::new();
    };
    t.rows()
        .iter()
        .map(|row| row.get(i).and_then(|c| c.as_deref()))
        .collect()
}

fn cell<'a>(t: &'a TraceTable, row: usize, key: &str) -> Option<&'a str> {
    column(t, key).get(row).copied().flatten()
}

fn date_of(text: Option<&str>) -> Option<NaiveDate> {
    // saturate: a calculation explanation shows a missing operand as 0 / blank; no number in
    // the books changes
    NaiveDate::parse_from_str(text?, "%Y-%m-%d").ok()
}

fn period_of(text: Option<&str>) -> Option<Period> {
    // saturate: a calculation explanation shows a missing operand as 0 / blank; no number in
    // the books changes
    text?.parse().ok()
}

fn amount_of(text: Option<&str>) -> Amount {
    // saturate: a calculation explanation shows a missing operand as 0 / blank; no number in
    // the books changes
    text.and_then(|t| t.parse().ok()).unwrap_or(Amount::ZERO)
}

fn decimal_of(text: Option<&str>) -> Decimal {
    // saturate: a calculation explanation shows a missing operand as 0 / blank; no number in
    // the books changes
    text.and_then(|t| t.parse().ok()).unwrap_or(Decimal::ZERO)
}

/// The first operand `code` in the formula of a trace (not in its nested traces).
fn operand(t: &Trace, code: &str) -> Option<Decimal> {
    t.operands()
        .into_iter()
        .find(|n| n.operand().is_some_and(|(c, _)| c == code))
        .map(Node::decimal)
}

/// The value of the nested calculation `key` in the formula of a trace.
fn child_value(t: &Trace, key: &str) -> Option<Decimal> {
    let mut found = None;
    t.formula().walk(&mut |n: &Node| {
        if found.is_none()
            && let NodeKind::Child { key: k } = n.kind()
            && k == key
        {
            found = Some(n.decimal());
        }
    });
    found
}

fn reason_decimal(t: &Trace, code: &str, param: &str) -> Option<Decimal> {
    t.reason(code)?.get(param)?.decimal()
}

/// The note of a daily average, written from its trace (`payroll.average_100`,
/// `payroll.average_100_other`, `payroll.average_1266`): «Середньоденна 657,53 (Порядок №1266:
/// 240 000,00 / 365 дн. за 01.02.2025–31.01.2026)», then the bonuses counted in part, the cap, the
/// unrounded average and the months without data.
pub fn note(t: &Trace) -> String {
    // saturate: a calculation explanation shows a missing operand as 0 / blank; no number in
    // the books changes
    let order = Order::of_rule(t.rule()).unwrap_or(Order::O100);
    // saturate: a calculation explanation shows a missing operand as 0 / blank; no number in
    // the books changes
    let daily = Amount::new(t.result().decimal().unwrap_or_default());
    let label = order.label();
    let mut s = if t.reason(r::AVG_BY_SALARY).is_some() {
        format!(
            "Середньоденна {} ({label}: заробітку в розрахунковому періоді немає, розраховано з окладу)",
            fmt_amount(daily)
        )
    } else {
        let months = t.table("months");
        let (from, to) = match months {
            Some(m) if !m.rows().is_empty() => (
                date_of(cell(m, 0, "from")),
                date_of(cell(m, m.rows().len() - 1, "to")),
            ),
            _ => (None, None),
        };
        let earnings = months
            .and_then(|m| m.total_of("counted"))
            .map(|v| amount_of(Some(v)))
            .or_else(|| operand(t, "earnings").map(Amount::new))
            // saturate: a calculation explanation shows a missing operand as 0 / blank; no number in
            // the books changes
            .unwrap_or(Amount::ZERO);
        let days = months
            .and_then(|m| m.total_of("days"))
            .map(|v| decimal_of(Some(v)))
            .or_else(|| operand(t, "days"))
            // saturate: a calculation explanation shows a missing operand as 0 / blank; no number in
            // the books changes
            .unwrap_or_default();
        let unit = if order == Order::O100Other {
            "роб. дн."
        } else {
            "дн."
        };
        format!(
            "Середньоденна {} ({label}: {} / {} {unit} за {}–{})",
            fmt_amount(daily),
            fmt_amount(earnings),
            days.normalize(),
            // saturate: a calculation explanation shows a missing operand as 0 / blank; no number in
            // the books changes
            from.map(kernel::format_date_ua).unwrap_or_default(),
            // saturate: a calculation explanation shows a missing operand as 0 / blank; no number in
            // the books changes
            to.map(kernel::format_date_ua).unwrap_or_default()
        )
    };
    if let Some(b) = t.table("bonuses") {
        for i in 0..b.rows().len() {
            s.push_str("; ");
            s.push_str(&bonus_text(b, i));
        }
    }
    for kind in [
        CapKind::MaxBase,
        CapKind::ShortTenure,
        CapKind::ShortTenureMaternity,
        CapKind::FloorMinWage,
        CapKind::DiiaEsvPaid,
    ] {
        let Some(reason) = t.reason(kind.reason()) else {
            continue;
        };
        let month = reason
            .get("month")
            .and_then(|v| v.as_period())
            .unwrap_or_else(|| Period::of(NaiveDate::MIN));
        let avg_days = reason
            .get("avgMonthDays")
            .and_then(|v| v.decimal())
            // saturate: a calculation explanation shows a missing operand as 0 / blank; no number in
            // the books changes
            .unwrap_or_default();
        let before = reason
            .get("before")
            .and_then(|v| v.decimal())
            .map(Amount::new)
            // saturate: a calculation explanation shows a missing operand as 0 / blank; no number in
            // the books changes
            .unwrap_or(Amount::ZERO);
        s.push_str(&format!(
            "; обмежено: {} (до обмеження {})",
            cap_label(kind, month, avg_days),
            fmt_amount(before)
        ));
    }
    if t.reason(r::AVG_NOT_ROUNDED).is_some() {
        // «математично округлюється кінцевий грошовий результат» (the accepted reading): the
        // unrounded value with the digits the product needs
        s.push_str(&format!(
            "; суму пораховано з середньоденної без округлення до копійки ({})",
            // saturate: a calculation explanation shows a missing operand as 0 / blank; no number in
            // the books changes
            fmt_exact(t.result().decimal().unwrap_or_default())
        ));
    }
    if let Some(reason) = t.reason(r::AVG_MISSING_MONTHS) {
        let months = reason
            .get("months")
            .map(ToString::to_string)
            // saturate: a calculation explanation shows a missing operand as 0 / blank; no number in
            // the books changes
            .unwrap_or_default();
        let since = reason.get("since").and_then(|v| v.as_date());
        s.push_str("; ");
        s.push_str(&missing_text(&months, since));
    }
    s
}

/// The note for a partly counted bonus (row `i` of the table `bonuses`).
fn bonus_text(b: &TraceTable, i: usize) -> String {
    let amount = fmt_amount(amount_of(cell(b, i, "amount")));
    let date = |k: &str| {
        date_of(cell(b, i, k))
            .map(kernel::format_date_ua)
            // saturate: a calculation explanation shows a missing operand as 0 / blank; no number in
            // the books changes
            .unwrap_or_default()
    };
    let month = |k: &str| {
        period_of(cell(b, i, k))
            .map(Period::label_ua)
            // saturate: a calculation explanation shows a missing operand as 0 / blank; no number in
            // the books changes
            .unwrap_or_default()
    };
    let (span_from, span_to) = (cell(b, i, "spanFrom"), cell(b, i, "spanTo"));
    let span = if span_from != span_to {
        format!("{}–{}", month("spanFrom"), month("spanTo"))
    } else {
        month("spanFrom")
    };
    let whole = decimal_of(cell(b, i, "whole")).normalize();
    let part = decimal_of(cell(b, i, "part")).normalize();
    let counted = fmt_amount(amount_of(cell(b, i, "counted")));
    let what = if cell(b, i, "method") == Some("MONTHS") {
        "місяців"
    } else {
        "відпрацьованих робочих днів"
    };
    format!(
        "премія {amount} за {}–{}, нарахована за {}: {amount} / {whole} × {part} {what} у розрахунковому періоді ({span}) = {counted}",
        date("from"),
        date("to"),
        month("accrued")
    )
}

/// The numbers of a payment by an average for its note: the unrounded daily average (the nested
/// calculation `average`), the operand `days` and the result. The note formats the average with
/// [`fmt_exact`], so that the product gives the result.
pub fn pay_line(t: &Trace) -> (Decimal, Decimal, Amount) {
    // saturate: a calculation explanation shows a missing operand as 0 / blank; no number in
    // the books changes
    let daily = child_value(t, "average").unwrap_or_default();
    // saturate: a calculation explanation shows a missing operand as 0 / blank; no number in
    // the books changes
    let days = operand(t, "days").unwrap_or_default();
    // saturate: a calculation explanation shows a missing operand as 0 / blank; no number in
    // the books changes
    let amount = Amount::new(t.result().decimal().unwrap_or_default());
    (daily, days, amount)
}

/// The numbers of the severance pay for its note: the unrounded average monthly earnings (the
/// nested calculation `monthly`), the operand `severanceMonths` and the result.
pub fn severance_line(t: &Trace) -> (Decimal, Decimal, Amount) {
    // saturate: a calculation explanation shows a missing operand as 0 / blank; no number in
    // the books changes
    let monthly = child_value(t, "monthly").unwrap_or_default();
    // saturate: a calculation explanation shows a missing operand as 0 / blank; no number in
    // the books changes
    let months = operand(t, "severanceMonths").unwrap_or_default();
    // saturate: a calculation explanation shows a missing operand as 0 / blank; no number in
    // the books changes
    let amount = Amount::new(t.result().decimal().unwrap_or_default());
    (monthly, months, amount)
}

/// The reason for the choice of the pay for a business trip day (ч. 5 ст. 121 КЗпП), for the note
/// of the row: `(contract, by the average)` when the contract pay was higher.
pub fn trip_choice(t: &Trace) -> Option<(Amount, Amount)> {
    let reason = t.reason(r::TRIP_CONTRACT_HIGHER)?;
    let v = |k: &str| reason.get(k).and_then(|v| v.decimal()).map(Amount::new);
    Some((v("contract")?, v("byAverage")?))
}

/// The value of a parameter of a reason as an amount.
pub fn reason_amount(t: &Trace, code: &str, param: &str) -> Option<Amount> {
    reason_decimal(t, code, param).map(Amount::new)
}

const SINCE: &str = "0.11.0";
const PAYROLL: &str = "payroll";
const HR: &str = "hr";
const VACATION: &str = doc_types::VACATION;
const DISMISSAL: &str = doc_types::DISMISSAL;
const VACATION_COMPENSATION_DOC: &str = doc_types::VACATION_COMPENSATION;
const SICK_LEAVE: &str = doc_types::SICK_LEAVE;
const MATERNITY_LEAVE: &str = doc_types::MATERNITY_LEAVE;
const AVERAGE_PAYMENT: &str = doc_types::AVERAGE_PAYMENT;
const BUSINESS_TRIP: &str = crate::hr::BUSINESS_TRIP;

/// Порядок № 1266, redaction 01.05.2026 (533-2026-п).
fn p1266(article: &str) -> Basis {
    Basis::verified("Порядок № 1266", article, 2026, 5, 1)
}

/// Порядок № 100, redaction 18.12.2025.
fn p100(article: &str) -> Basis {
    Basis::verified("Порядок № 100", article, 2025, 12, 18)
}

/// Закон № 1105-XIV, redaction of 29.09.2026 (Рішення КСУ № 6-р/2026, only п. 1 ч. 1 ст. 40;
/// ст. 12, 15, 17–19, 22, 24–26 are not changed in 2026, checked; there is no redaction of
/// 08.11.2026).
fn law1105(article: &str) -> Basis {
    Basis::verified("Закон № 1105-XIV", article, 2026, 9, 29)
}

/// Закон «Про відпустки», redaction 12.10.2025 (№ 4514-IX).
fn vacations(article: &str) -> Basis {
    Basis::verified("Закон «Про відпустки»", article, 2025, 10, 12)
}

/// КЗпП as amended on 04.11.2026.
fn kzpp(article: &str) -> Basis {
    Basis::verified("КЗпП", article, 2026, 11, 4)
}

/// The column keys of the table `months` in the trace of an average
/// (`calc::average::months_table`); a trace has the columns of its order ([`Order`]).
pub(crate) const MONTH_COLUMNS: [&str; 13] = [
    "period",
    "from",
    "to",
    "normDays",
    "calendarDays",
    "holidays",
    "excludedDays",
    "excludedWhy",
    "days",
    "earnings",
    "maxBase",
    "esvPaid",
    "counted",
];

/// The name of a column of the table `months` of an average of `order`. This is the one place that
/// holds the names, so that the explanation card (`doc.explanation.get`) and the print forms
/// (`print::traced::months_table`; the form adds «, грн» to an amount) name a column the same way.
pub(crate) fn month_column(order: Order, key: &str) -> &'static str {
    match key {
        "period" => "Місяць розрахункового періоду",
        "from" => "З",
        "to" => "По",
        "normDays" => "Робочих днів за календарем",
        "calendarDays" => "Календарних днів",
        "holidays" => "Святкових днів",
        "excludedDays" => "Виключено днів",
        // Порядок № 100, 2 months: the days are the working days worked, and the note says why a
        // month has none.
        "excludedWhy" if order == Order::O100Other => "Примітка",
        "excludedWhy" => "Причина виключення днів",
        "days" if order == Order::O100Other => "Відпрацьовано робочих днів",
        "days" => "Враховано днів",
        "earnings" => "Заробіток",
        "maxBase" => "Максимальна база ЄСВ",
        "esvPaid" => "Зарплата, з якої сплачено ЄСВ (Дія Сіті)",
        "counted" => "Враховано заробітку",
        _ => "",
    }
}

/// The operands and the reasons of a daily average of `order` ([`crate::payroll::calc::average`]).
fn with_average_terms(rule: CalcRule, order: Order) -> CalcRule {
    rule.operand(
        "earnings",
        "Заробіток розрахункового періоду",
        Unit::Money,
    )
    .operand("days", "Днів розрахункового періоду", Unit::Days)
    .operand("salary", "Оклад (тарифна ставка)", Unit::Money)
    .operand("rate", "Ставка (частка посади)", Unit::Coef)
    .operand("minWage", "Мінімальна заробітна плата", Unit::Money)
    .operand("months", "Кількість місяців", Unit::Count)
    .operand(
        "salaryDays",
        "Днів, на які ділиться оклад, за виробничим календарем",
        Unit::Days,
    )
    .operand("zero", "Нуль", Unit::Money)
    // The tables of the trace ([`crate::payroll::calc::average`]: `months_table`, `bonuses_table`);
    // the columns of the months are named as the print forms name them ([`month_column`]).
    .table(
        "months",
        "Місяці розрахункового періоду",
        &MONTH_COLUMNS.map(|key| (key, month_column(order, key))),
    )
    .table(
        "bonuses",
        "Премії за період, враховані частково",
        &[
            ("amount", "Сума премії"),
            ("from", "Період премії з"),
            ("to", "Період премії по"),
            ("accrued", "Нараховано за місяць"),
            ("method", "Спосіб урахування"),
            ("whole", "Днів (місяців) періоду премії"),
            ("part", "З них у розрахунковому періоді"),
            ("spanFrom", "Розподілено з місяця"),
            ("spanTo", "Розподілено по місяць"),
            ("counted", "Враховано"),
        ],
    )
    .table_values(
        "bonuses",
        &[
            ("MONTHS", "пропорційно місяцям"),
            ("WORKED_DAYS", "пропорційно відпрацьованим робочим дням"),
        ],
    )
    .reason(
        r::AVG_BY_SALARY,
        Tone::Info,
        "заробітку в розрахунковому періоді немає — середню розраховано з окладу",
    )
    .reason(
        r::AVG_NOT_ROUNDED,
        Tone::Info,
        "суму пораховано із середньоденної без округлення до копійки ({exact}); у документі її показано як {daily}",
    )
    .reason(
        r::AVG_MISSING_MONTHS,
        Tone::Warning,
        "немає даних про заробіток за {months} — місяці розрахункового періоду до початку обліку: середній без них занижено",
    )
    .reason(
        r::AVG_MONTHS_NOT_ADDITIVE,
        Tone::Warning,
        "стовпці таблиці місяців не дають підсумку розрахунку: заробіток {earnings}, днів {days}",
    )
    .reason(
        r::AVG_EXCLUDED_SICK,
        Tone::Info,
        "виключено дні тимчасової непрацездатності",
    )
    .reason(
        r::AVG_EXCLUDED_MATERNITY,
        Tone::Info,
        "виключено дні відпустки у зв'язку з вагітністю та пологами",
    )
    .reason(
        r::AVG_EXCLUDED_CHILD_CARE,
        Tone::Info,
        "виключено дні відпустки для догляду за дитиною",
    )
    .reason(
        r::AVG_EXCLUDED_UNPAID,
        Tone::Info,
        "виключено дні відпустки без збереження заробітної плати",
    )
    .reason(
        r::AVG_EXCLUDED_SUSPENSION,
        Tone::Info,
        "виключено дні призупинення дії трудового договору",
    )
    .reason(
        r::AVG_EXCLUDED_MOBILIZATION,
        Tone::Info,
        "виключено дні мобілізації (заробіток не зберігався)",
    )
    .reason(
        r::AVG_EXCLUDED_OTHER,
        Tone::Info,
        "виключено дні інших відсутностей",
    )
    .reason(
        r::AVG_EXCLUDED_INITIAL_DATA,
        Tone::Info,
        "виключено дні з початкових даних для середнього заробітку",
    )
}

/// The text of the warning of a benefit the Pension Fund finances
/// ([`crate::payroll::calc::average::pfu_daily_rounded`]): one rule for the sick pay at the Fund's
/// expense and the maternity benefit.
const PFU_DAILY_ROUNDED_TEXT: &str = "Суму допомоги пораховано з неокругленої середньоденної й округлено один раз: {days} × {daily} = {amount}. У прикладах ПФУ денну виплату округлено до копійки: {days} × {dailyRounded} = {amountRounded}. Якщо ПФУ профінансує іншу суму, різницю відкоригуйте за повідомленням ПФУ";

/// Adds the operands and the reasons of a payment by an average.
fn with_pay_terms(rule: CalcRule) -> CalcRule {
    rule.operand("days", "Днів оплати", Unit::Days)
        .operand("percent", "Відсоток оплати", Unit::Percent)
        .operand("hundred", "Сто відсотків (100)", Unit::Coef)
        .operand("zero", "Нуль", Unit::Money)
}

/// The calculation rules of the averages and of the payments based on them.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    // The daily average of Порядок № 1266.
    m.contribute::<CalcRules>(
        with_average_terms(CalcRule::new(
            AVERAGE_1266,
            "Середньоденна заробітна плата за Порядком № 1266",
        ), Order::O1266)
        .norm(p1266("п. 3 абз. 1"))
        .norm_of(
            p1266("п. 3 абз. 2 (з 18.07.2025 — постанова № 837, з 01.05.2026 — № 533)"),
            r::AVG_EXCLUDED_WHOLE_MONTH,
        )
        .reads_norm(payroll_norms::AVG1266_WHOLE_MONTH_EXCLUSION.code())
        .norm_of(p1266("п. 4"), r::AVG_CAP_MAX_BASE)
        .norm(p1266("п. 5"))
        .norm(p1266("п. 25–27"))
        // 30,44 is the number of п. 5 itself: п. 28 (from the salary) and п. 29 (the caps of a
        // short tenure) are computed by п. 5
        .norm_of(p1266("п. 28, п. 5"), r::AVG_BY_SALARY)
        .norm_of(p1266("п. 29 абз. 2, п. 5"), r::AVG_CAP_SHORT_TENURE)
        .norm_of(p1266("п. 29 абз. 3, п. 5"), r::AVG_CAP_SHORT_TENURE_MATERNITY)
        .norm(p1266("п. 30"))
        .norm(p1266("п. 2 абз. 4"))
        .norm_of(
            law1105("п. 1 ч. 4 ст. 12 (до 31.12.2022 — ч. 4 ст. 19)"),
            r::AVG_CAP_SHORT_TENURE,
        )
        .norm_of(law1105("п. 2 ч. 4 ст. 12"), r::AVG_CAP_SHORT_TENURE_MATERNITY)
        .norm_of(law1105("ст. 19 ч. 2"), r::AVG_FLOOR_MIN_WAGE)
        .norm(law1105("ст. 25"))
        .operand(
            "maxBaseMult",
            "Максимальна база ЄСВ, мінімальних зарплат",
            Unit::Coef,
        )
        .operand(
            "avgMonthDays",
            "Середня кількість календарних днів у місяці (30,44)",
            Unit::Coef,
        )
        .operand(
            "minWageMult",
            "Кратність мінімальної зарплати (страховий стаж менше 6 місяців)",
            Unit::Coef,
        )
        .reads_norm(payroll_norms::MATERNITY_SHORT_TENURE_MW_MULT.code())
        .reason(
            r::AVG_CAP_MAX_BASE,
            Tone::Limit,
            "обмежено: максимальна база ЄСВ за {month} / {avgMonthDays} (до обмеження {before})",
        )
        .reason(
            r::AVG_CAP_SHORT_TENURE,
            Tone::Limit,
            "обмежено: страховий стаж менше 6 місяців — мінімальна зарплата за {month} / {avgMonthDays} (до обмеження {before})",
        )
        .reason(
            r::AVG_CAP_SHORT_TENURE_MATERNITY,
            Tone::Limit,
            "обмежено: страховий стаж менше 6 місяців — 2 мінімальні зарплати за {month} / {avgMonthDays} (до обмеження {before})",
        )
        .reason(
            r::AVG_FLOOR_MIN_WAGE,
            Tone::Limit,
            "не менше мінімальної зарплати / {avgMonthDays} (до обмеження {before})",
        )
        .reason(
            r::AVG_EXCLUDED_WHOLE_MONTH,
            Tone::Info,
            "місяць виключено повністю: його не відпрацьовано з поважних причин, нараховане за нього в середню не входить",
        )
        // the accepted reading
        .norm_of(law1105("ст. 17 ч. 1 п. 6"), r::AVG_DIIA_ESV_PAID)
        .norm_of(law1105("ст. 19 ч. 1"), r::SICK_DIIA_CAP)
        .operand(
            "esvPaidLastMonth",
            "Зарплата останнього місяця розрахункового періоду, з якої сплачено ЄСВ (Дія Сіті)",
            Unit::Money,
        )
        .reason(
            r::SICK_DIIA_CAP,
            Tone::Limit,
            "обмежено: спеціаліст резидента Дія Сіті — зарплата за {month}, з якої сплачено ЄСВ, / {avgMonthDays} (до обмеження {before})",
        )
        .reason(
            r::AVG_DIIA_ESV_PAID,
            Tone::Info,
            "спеціаліст резидента Дія Сіті: у місяцях мінімального внеску заробіток — зарплата, з якої фактично сплачено ЄСВ (мінімальна зарплата за пільгову частину)",
        )
        .reads_norm(keys::MIN_WAGE.code())
        .reads_norm(keys::ESV_MAX_BASE_MULT.code())
        .reads_norm(crate::payroll::model::rates::AVG_MONTH_DAYS_NORM)
        .subject(SICK_LEAVE, "field:avgDaily")
        .subject(MATERNITY_LEAVE, "field:avgDaily")
        // The daily average of a row of the sick pay in the payroll (the fill).
        .subject(ACCRUAL_DOC, "field:accruals/*/base")
        .help(HR, "doc-payroll.sick_leave")
        .since(SINCE),
    );

    // the sick pay
    let sick_pay = with_pay_terms(CalcRule::new(
        SICK_PAY,
        "Оплата тимчасової непрацездатності",
    ))
    // The employer pays the first five days (абз. 2), the fund from the sixth day (абз. 1); ч. 3–5
    // are the cases that the fund pays from the first day.
    .norm_of(law1105("ст. 15 ч. 2 абз. 2"), r::SICK_EMPLOYER_DAYS)
    .norm_of(p1266("п. 2 абз. 1"), r::SICK_EMPLOYER_DAYS)
    .norm_of(law1105("ст. 36 ч. 3 абз. 3"), r::SICK_EMPLOYER_DAYS)
    .norm_of(law1105("ст. 15 ч. 3–5"), r::SICK_FUND_FROM_FIRST_DAY)
    .norm_of(law1105("ст. 15 ч. 3, 4"), r::SICK_CARE_DAYS_LIMIT)
    .norm_of(law1105("ст. 17 ч. 1 п. 1–6"), "percent")
    .norm(law1105("ст. 17 ч. 3"))
    .norm_of(law1105("ст. 15 ч. 2 абз. 1"), r::SICK_FUND_DAYS)
    .norm_of(law1105("ст. 22 ч. 1, 3"), r::SICK_FUND_DAYS)
    .norm(law1105("ст. 24"))
    .norm(law1105("ст. 26"))
    .reason(
        r::SICK_EMPLOYER_DAYS,
        Tone::Info,
        "перші {days} оплачує роботодавець: причина — {cause}",
    )
    .reason(
        r::SICK_FUND_DAYS,
        Tone::Info,
        "решту днів ({days}) оплачено коштом Пенсійного фонду: допомогу призначає й виплачує роботодавець",
    )
    .reason(
        r::SICK_FUND_FROM_FIRST_DAY,
        Tone::Info,
        "з першого дня — коштом Пенсійного фонду: причина — {cause}",
    )
    .reason(
        r::SICK_CARE_DAYS_LIMIT,
        Tone::Warning,
        "допомогу нараховано не більш як за {days}: межа закону для причини «{cause}»; решта днів ({unpaid}) — без оплати",
    )
    .norm_of(p1266("п. 2 абз. 4"), r::SICK_DIIA_CAP)
    // Self-isolation, observation: the percentage does not depend on the tenure (ч. 2 ст. 17,
    // before 2023 ч. 2 ст. 24 Закону № 1105-XIV).
    .norm_of(law1105("ст. 17 ч. 2 (до 31.12.2022 — ст. 24 ч. 2)"), "percent")
    // «в розрахунку на місяць» (ч. 3 ст. 17), the accepted reading
    .operand("minWage", "Мінімальна заробітна плата", Unit::Money)
    .operand(
        "maxBaseMult",
        "Максимальна база ЄСВ, мінімальних зарплат",
        Unit::Coef,
    )
    .operand(
        "employerPart",
        "Допомога за дні роботодавця цього місяця",
        Unit::Money,
    )
    // ч. 3, 4 ст. 15 Закону № 1105-XIV: the days of a care after the limit
    .operand("leaveDays", "Календарних днів листка", Unit::Days)
    .operand("paidDays", "Оплачених днів (межа закону)", Unit::Days)
    // How much the cap cut only because of the employer's days.
    .operand(
        "fundWithinCap",
        "Допомога ПФУ місяця в межах максимальної бази без днів роботодавця",
        Unit::Money,
    )
    .operand(
        "fundAfterCap",
        "Допомога ПФУ місяця після межі разом з днями роботодавця",
        Unit::Money,
    )
    .reads_norm(payroll_norms::SICK_CHILD_CARE_DAYS.code())
    .reads_norm(payroll_norms::SICK_FAMILY_CARE_DAYS.code())
    .reads_norm(payroll_norms::SICK_FAMILY_CARE_EXCEPTIONAL_DAYS.code())
    .reason(
        r::BENEFIT_MONTH_CAP,
        Tone::Limit,
        "обмежено: допомога за календарний місяць — не більше максимальної бази ЄСВ за {month} (до обмеження {before})",
    )
    .reads_norm(payroll_norms::BENEFIT_MONTH_CAP.code())
    .reads_norm(keys::MIN_WAGE.code())
    .reads_norm(keys::ESV_MAX_BASE_MULT.code())
    .reads_norm(payroll_norms::SICK_ISOLATION_RULE.code())
    .reads_norm(payroll_norms::SICK_ISOLATION_PERCENT.code())
    .reads_norm(payroll_norms::SICK_ISOLATION_FULL_PERCENT.code())
    .reads_norm(payroll_norms::KMU_QUARANTINE.code())
    .reads_norm(crate::payroll::model::rates::AVG_MONTH_DAYS_NORM)
    .operand(
        "esvPaidLastMonth",
        "Зарплата останнього місяця розрахункового періоду, з якої сплачено ЄСВ (Дія Сіті)",
        Unit::Money,
    )
    .operand(
        "avgMonthDays",
        "Середня кількість календарних днів у місяці (30,44)",
        Unit::Coef,
    )
    .reason(
        r::SICK_DIIA_CAP,
        Tone::Limit,
        "обмежено: спеціаліст резидента Дія Сіті — допомога не більша за зарплату за {month}, з якої сплачено ЄСВ, / {avgMonthDays} × дні коштом ПФУ ({pfuDays}) (до обмеження {before})",
    )
    .reason(
        r::SICK_DIIA_CAP_SHARE_ROUNDED,
        Tone::Warning,
        "ПФУ радить округлювати денну частку до копійки (лист від 07.08.2025 № 2800-030401-8/52666): {share} × {pfuDays} = {limitRounded}. Програма частку не округлює, округлює лише підсумок: {esvPaid} / {avgMonthDays} × {pfuDays} = {limit}. Різниця {diff}: під час перевірки заяви-розрахунку ПФУ може порахувати по-своєму",
    )
    .operand(
        "allDays",
        "Календарні дні листка за цим джерелом оплати (усі місяці)",
        Unit::Days,
    )
    .operand(
        "otherMonths",
        "Сума за попередні місяці листка за цим джерелом оплати",
        Unit::Money,
    )
    .reason(
        r::SICK_LAST_PART_REST,
        Tone::Info,
        "останній місяць — решта суми за всі дні листка за цим джерелом оплати {total}: суму пораховано одним добутком і округлено один раз",
    )
    .reason(
        r::BENEFIT_PFU_DAILY_ROUNDED,
        Tone::Warning,
        PFU_DAILY_ROUNDED_TEXT,
    )
    .reason(
        r::SICK_DIIA_MIN_WAGE_BASE,
        Tone::Warning,
        "Середню й межу пораховано з мінімальної зарплати, з якої сплачено внесок (п. 6 ч. 1, ч. 3 ст. 17 Закону № 1105-XIV). У звіті з ЄСВ нарахована зарплата ({accrued}) і доплата до мінімальної ({topup}) показані окремо; якщо ПФУ порахує з нарахованої, він профінансує менше (на {less})",
    )
    .invariant("payroll.sick_leave_employer_days")
    .subject(SICK_LEAVE, "field:employerAmount")
    .subject(SICK_LEAVE, "field:pfuAmount")
    .subject(SICK_LEAVE, "field:benefitUnpaidDays")
    .subject(SICK_LEAVE, "field:monthCapEmployerCut")
    .subject(ACCRUAL_DOC, "field:accruals/*/amount")
    .subject(ACCRUAL_DOC, "field:accruals/*/days")
    .subject(ACCRUAL_DOC, "field:accruals/*/percent")
    .help(HR, "doc-payroll.sick_leave")
    .since(SINCE);
    m.contribute::<CalcRules>(sick_pay);

    // the maternity benefit
    m.contribute::<CalcRules>(
        with_pay_terms(CalcRule::new(
            MATERNITY_BENEFIT,
            "Допомога по вагітності та пологах",
        ))
        .norm(vacations("ст. 17"))
        .norm(law1105("ст. 18 ч. 1"))
        .norm(law1105("ст. 19 ч. 1–2"))
        .norm(law1105("п. 2 ч. 4 ст. 12"))
        .norm(p1266("п. 2 абз. 3"))
        .norm(p1266("п. 5"))
        .norm(p1266("п. 29 абз. 3"))
        .norm(Basis::verified("ПКУ", "пп. 165.1.1", 2026, 11, 1))
        .operand("total", "Допомога за весь період відпустки", Unit::Money)
        .operand(
            "average",
            "Середньоденна заробітна плата першого документа",
            Unit::MoneyExact,
        )
        .operand(
            "part",
            "Частина допомоги за місяць (документ відпустки)",
            Unit::Money,
        )
        .reason(
            r::MATERNITY_LAST_PART_REST,
            Tone::Info,
            "останній місяць — решта суми, щоб частини дорівнювали допомозі за весь період {total}",
        )
        // The sum under a floor or a cap of the day is one product, rounded once.
        .reason(r::BENEFIT_PFU_DAILY_ROUNDED, Tone::Warning, PFU_DAILY_ROUNDED_TEXT)
        .reason(
            r::MATERNITY_FIRST_DOCUMENT,
            Tone::Info,
            "продовження того самого страхового випадку: середньоденна {daily} — з документа {number}, середня не перераховується",
        )
        // «у розрахунку на місяць» (ч. 2 ст. 19), the accepted reading
        .operand("minWage", "Мінімальна заробітна плата", Unit::Money)
        .operand(
            "maxBaseMult",
            "Максимальна база ЄСВ, мінімальних зарплат",
            Unit::Coef,
        )
        .reason(
            r::BENEFIT_MONTH_CAP,
            Tone::Limit,
            "обмежено: допомога за календарний місяць — не більше максимальної бази ЄСВ за {month} (до обмеження {before})",
        )
        .reads_norm(payroll_norms::BENEFIT_MONTH_CAP.code())
        .reads_norm(keys::MIN_WAGE.code())
        .reads_norm(keys::ESV_MAX_BASE_MULT.code())
        .reads_norm(payroll_norms::MATERNITY_DAYS_NORMAL.code())
        .subject(MATERNITY_LEAVE, "field:amount")
        .subject(MATERNITY_LEAVE, "field:parts/*/amount")
        .subject(ACCRUAL_DOC, "field:accruals/*/amount")
        .subject(ACCRUAL_DOC, "field:accruals/*/base")
        .subject(ACCRUAL_DOC, "field:accruals/*/days")
        .subject(ACCRUAL_DOC, "field:accruals/*/percent")
        .help(HR, "doc-payroll.maternity_leave")
        .since(SINCE),
    );

    // The daily average of Порядок № 100, 12 months.
    m.contribute::<CalcRules>(
        with_average_terms(CalcRule::new(
            AVERAGE_100,
            "Середньоденна заробітна плата за Порядком № 100",
        ), Order::O100)
        .norm(p100("п. 2 абз. 1"))
        .norm(p100("п. 2 абз. 3"))
        .norm(p100("п. 2 абз. 7"))
        .norm(p100("п. 3 абз. 2"))
        .norm_of(p100("п. 3 абз. 3 (ред. постанови № 917)"), r::AVG_BONUS_SHARES)
        .norm(p100("п. 3 абз. 4"))
        .norm_of(p100("п. 4"), r::AVG_SALARY_BELOW_MIN_WAGE)
        .norm(p100("п. 7 абз. 1"))
        .reason(
            r::AVG_SALARY_BELOW_MIN_WAGE,
            Tone::Limit,
            "оклад {salary} менший за мінімальну зарплату {minWage}: середню розраховано з мінімальної зарплати",
        )
        .reason(
            r::AVG_BONUS_SHARES,
            Tone::Info,
            "премії за період враховано частинами, що припадають на розрахунковий період (таблиця премій)",
        )
        // A month that is worked but not yet accrued is not among the days with zero earnings (п. 7
        // абз. 1: «відповідну кількість календарних днів»); the accepted reading is a preliminary
        // average without it.
        .reason(
            r::AVG_MONTH_NOT_ACCRUED,
            Tone::Warning,
            "за {months} зарплату ще не нараховано: ці місяці не враховано ні в заробітку, ні в днях, середній попередній",
        )
        .reads_norm(keys::MIN_WAGE.code())
        .policy(PAYROLL, "annualBonusAvgMethod")
        .subject(VACATION, "field:avgDaily")
        .subject(DISMISSAL, "field:avgDaily")
        .subject(VACATION_COMPENSATION_DOC, "field:avgDaily")
        .help(HR, "doc-hr.vacation")
        .since(SINCE),
    );

    // the vacation pay
    m.contribute::<CalcRules>(
        with_pay_terms(CalcRule::new(VACATION_PAY, "Відпускні"))
            .norm(vacations("ст. 6 ч. 1"))
            .norm(vacations("ст. 21 ч. 1–2"))
            .norm(kzpp("ст. 115 ч. 5"))
            .norm(p100("п. 7 абз. 1–2"))
            // Redaction 19.05.2026 (Рішення КСУ № 3-р/2026 on абз. 2 ч. 1 ст. 12).
            .norm(Basis::verified(
                "Закон № 2136-IX",
                "ст. 12 ч. 1, ч. 6 ст. 6",
                2026,
                5,
                19,
            ))
            .operand(
                "amount",
                "Відпускні за місяць (рядок документа)",
                Unit::Money,
            )
            .reason(
                r::AVG_LAST_PART_REST,
                Tone::Info,
                "останній місяць — решта відпускних за всі дні відпустки {total}, щоб місяці дорівнювали середньоденній × дні відпустки",
            )
            .subject(VACATION, "field:accruals/*/amount")
            .subject(VACATION, "field:amount")
            .help(HR, "doc-hr.vacation")
            .since(SINCE),
    );

    // The compensation for unused vacation.
    m.contribute::<CalcRules>(
        with_pay_terms(CalcRule::new(
            VACATION_COMPENSATION,
            "Компенсація невикористаної відпустки",
        ))
        .norm(kzpp("ст. 83 ч. 1"))
        .norm(vacations("ст. 24 ч. 1, 2, 5"))
        .norm(p100("п. 2 абз. 1–2"))
        .norm(p100("п. 7"))
        .norm(kzpp("ч. 1 ст. 116"))
        .subject(DISMISSAL, "field:compensation")
        .subject(DISMISSAL, "field:accruals/*/amount")
        .subject(VACATION_COMPENSATION_DOC, "field:compensation")
        .subject(VACATION_COMPENSATION_DOC, "field:accruals/*/amount")
        .help(HR, "doc-hr.dismissal")
        .since(SINCE),
    );

    // The average of Порядок № 100, 2 months.
    m.contribute::<CalcRules>(
        with_average_terms(CalcRule::new(
            AVERAGE_100_OTHER,
            "Середній заробіток за Порядком № 100 (2 місяці)",
        ), Order::O100Other)
        .norm(p100("п. 2 абз. 4"))
        .norm_of(p100("п. 2 абз. 5"), r::AVG_EARLIER_MONTHS)
        .norm_of(p100("п. 4"), r::AVG_SALARY_BELOW_MIN_WAGE)
        .norm(p100("п. 8 абз. 1"))
        .norm_of(p100("п. 8 абз. 2"), r::AVG_BY_SALARY)
        .norm_of(p100("п. 8 абз. 3–4"), "normDays")
        .operand(
            "normDays",
            "Робочих днів двох місяців за виробничим календарем",
            Unit::Days,
        )
        .reason(
            r::AVG_SALARY_BELOW_MIN_WAGE,
            Tone::Limit,
            "оклад {salary} менший за мінімальну зарплату {minWage}: середню розраховано з мінімальної зарплати",
        )
        .reason(
            r::AVG_BONUS_SHARES,
            Tone::Info,
            "премії за період враховано частинами, що припадають на розрахунковий період (таблиця премій)",
        )
        .reason(
            r::AVG_EARLIER_MONTHS,
            Tone::Info,
            "у двох місяцях перед подією працівник не працював: узято попередні два місяці роботи ({from}–{to})",
        )
        .reason(
            r::AVG_MONTH_NOT_ACCRUED,
            Tone::Warning,
            "за {months} зарплату ще не нараховано: ці місяці не враховано ні в заробітку, ні в днях, середній попередній",
        )
        .reads_norm(keys::MIN_WAGE.code())
        .reads_norm(payroll_norms::AVG_BASE_MONTHS.code())
        .policy(PAYROLL, "annualBonusAvgMethod")
        .subject(AVERAGE_PAYMENT, "field:avgDaily")
        .subject(DISMISSAL, "field:avgMonthly")
        .subject(BUSINESS_TRIP, "field:travellers/*/avgDaily")
        // The daily average of a row of pay by the average in the payroll (the fill).
        .subject(ACCRUAL_DOC, "field:accruals/*/base")
        .help(HR, "doc-payroll.average_payment")
        .since(SINCE),
    );

    // The pay by the average.
    m.contribute::<CalcRules>(
        with_pay_terms(CalcRule::new(
            AVERAGE_PAY,
            "Оплата за середнім заробітком: відрядження, державні обов'язки, донорство",
        ))
        .norm(kzpp("ст. 119 ч. 1"))
        .norm_of(kzpp("ст. 121 ч. 5"), r::TRIP_CONTRACT_HIGHER)
        .norm(kzpp("ст. 124"))
        .operand(
            "contract",
            "Оплата днів відрядження за умовами трудового договору",
            Unit::Money,
        )
        .operand("contractDaily", "Оплата одного дня за договором", Unit::MoneyExact)
        .reason(
            r::TRIP_CONTRACT_HIGHER,
            Tone::Limit,
            "за умовами трудового договору (оклад за ці дні) {contract} — більше, ніж за середнім {byAverage}: оплата не нижче середнього заробітку",
        )
        .reason(
            r::TRIP_AVERAGE_NOT_LOWER,
            Tone::Info,
            "за середнім {byAverage} — не менше, ніж за умовами трудового договору {contract}",
        )
        .subject(AVERAGE_PAYMENT, "field:amount")
        .subject(BUSINESS_TRIP, "field:travellers/*/amount")
        .subject(ACCRUAL_DOC, "field:accruals/*/amount")
        .subject(ACCRUAL_DOC, "field:accruals/*/days")
        .subject(ACCRUAL_DOC, "field:accruals/*/percent")
        .help(HR, "doc-payroll.average_payment")
        .since(SINCE),
    );

    // the severance pay
    m.contribute::<CalcRules>(
        CalcRule::new(SEVERANCE, "Вихідна допомога")
            .norm(kzpp("ст. 44"))
            .norm(p100("п. 2 абз. 4"))
            .norm(p100("п. 8 абз. 3–4"))
            .operand(
                "severanceMonths",
                "Вихідна допомога, середніх місячних заробітків",
                Unit::Coef,
            )
            // Under п. 3 ст. 36 КЗпП, the amount «у розмірі двох мінімальних заробітних плат» is
            // the minimum wage on the dismissal date × the number from the norm
            // `hr.severance_minimums` (the field `severanceMinWages` of the order keeps it).
            .operand(
                "severanceMinWages",
                "Вихідна допомога, мінімальних заробітних плат",
                Unit::Coef,
            )
            .operand("minWage", "Мінімальна заробітна плата", Unit::Money)
            .operand(
                "severanceMonthsMin",
                "Мінімум вихідної допомоги, середніх місячних заробітків",
                Unit::Coef,
            )
            .reads_norm(keys::MIN_WAGE.code())
            .subject(DISMISSAL, "field:severance")
            .subject(DISMISSAL, "field:accruals/*/amount")
            .subject(DISMISSAL, "field:severanceMonthsMin")
            .subject(DISMISSAL, "field:severanceMinWages")
            .subject(DISMISSAL, "field:minWage")
            .help(HR, "doc-hr.dismissal")
            .since(SINCE),
    );
}
