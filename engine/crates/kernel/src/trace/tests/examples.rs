//! The ten examples from the explanation design, built with the builder. The numbers and tree
//! structure follow the design; what the rule registry adds when an explanation is read (names,
//! norms, text) is not part of a trace. The parameters are those of 2026: minimum wage 8 647,00,
//! maximum base 20 minimum wages, benefit 1 664,00, income limit 4 660,00, PDFO 18 %, military levy
//! 5 %, ESV 22 %. Employees, documents and identifiers are fictional.
//!
//! Only the numbers and tree shapes are checked here. A trace carries no norms of a rule: they come
//! from the rule registry when an explanation is read. The `legalRef` texts of the parameter
//! sources below are opaque sample data copied from the design, not norms verified against the law.

use pretty_assertions::assert_eq;
use serde_json::{Value as Json, json};

use super::super::{Calc, DocRef, Reason, Source, Trace, TraceTable, Unit, Val, Value};
use super::{a, d, date, exact, id, json_of, period, run};

fn value(unit: &str, text: &str) -> Json {
    json!({"unit": unit, "value": text})
}

fn money(text: &str) -> Json {
    value("MONEY", text)
}

fn exact_money(text: &str) -> Json {
    value("MONEY_EXACT", text)
}

/// The fictional employees of the examples.
const MELNYK: u128 = 0x0193b2;
const TKACH: u128 = 0x0193b3;

fn pdfo_rate(c: &mut Calc) -> Val {
    c.rate("rate", d("0.18"), || {
        Source::norm("pdfo_rate", date(2016, 1, 1), "ПКУ п. 167.1")
    })
}

fn pdfo_rate_json() -> Json {
    json!({"operand": "rate", "value": value("RATE", "0.18"),
           "source": {"kind": "NORM", "code": "pdfo_rate", "validFrom": "2016-01-01", "legalRef": "ПКУ п. 167.1"}})
}

// ---- 1. PDFO with the social tax benefit ----

/// The benefit 1 664,00 applies: the income 4 500,00 does not exceed 4 660,00.
fn psp(c: &mut Calc) -> Val {
    let mut n = c.nested();
    let benefit = n.amount("benefit", a("1664.00"), || {
        Source::norm(
            "payroll.psp_amount",
            date(2026, 1, 1),
            "ПКУ пп. 169.1.1: 50 % прожиткового мінімуму на 1 січня",
        )
    });
    let income = n.amount("income", a("4500.00"), || {
        Source::rows("accruals", 1)
            .filter("employee", id(MELNYK))
            .filter("actionPeriod", period("2026-03"))
    });
    let psp = n.min(&benefit, &income);
    let psp = n.because(psp, || {
        Reason::new("PSP_APPLIED")
            .param("income", a("4500.00"))
            .param("limit", a("4660.00"))
    });
    let trace = n.finish("payroll.psp", &psp);
    c.child("psp", trace, psp)
}

fn pdfo_with_benefit(c: &mut Calc) -> Val {
    let income = c.amount("income", a("4500.00"), || Source::field("taxes/0/pdfoBase"));
    let psp = psp(c);
    let rate = pdfo_rate(c);
    let base = c.sub_nonzero(&income, &psp);
    let tax = c.mul(&base, &rate);
    c.money(&tax)
}

#[test]
fn example_1_pdfo_with_benefit() {
    let (tax, trace) = run("payroll.pdfo", pdfo_with_benefit);
    // (4 500,00 − 1 664,00) × 18 % = 2 836,00 × 0,18 = 510,48
    assert_eq!(tax.amount(), a("510.48"));
    assert_eq!(trace.formula_text(), "round2((income − psp) × rate)");
    assert_eq!(
        trace.child("psp").unwrap().formula_text(),
        "min(benefit, income)"
    );
    assert_eq!(
        json_of(&trace),
        json!({
            "rule": "payroll.pdfo",
            "result": money("510.48"),
            "formula": {"op": "ROUND", "scale": 2, "value": money("510.48"), "args": [
                {"op": "MUL", "value": exact_money("510.4800"), "args": [
                    {"op": "SUB", "value": money("2836.00"), "args": [
                        {"operand": "income", "value": money("4500.00"),
                         "source": {"kind": "FIELD", "path": "taxes/0/pdfoBase"}},
                        {"child": "psp", "value": money("1664.00")}]},
                    pdfo_rate_json()]}]},
            "reasons": [],
            "tables": [],
            "children": [{
                "key": "psp",
                "rule": "payroll.psp",
                "result": money("1664.00"),
                "formula": {"op": "MIN", "value": money("1664.00"), "reason": "PSP_APPLIED", "args": [
                    {"operand": "benefit", "value": money("1664.00"),
                     "source": {"kind": "NORM", "code": "payroll.psp_amount", "validFrom": "2026-01-01",
                                "legalRef": "ПКУ пп. 169.1.1: 50 % прожиткового мінімуму на 1 січня"}},
                    {"operand": "income", "value": money("4500.00"),
                     "source": {"kind": "ROWS", "table": "accruals",
                                "filter": {"employee": id(MELNYK).to_string(), "actionPeriod": "2026-03"},
                                "count": 1}}]},
                "reasons": [{"code": "PSP_APPLIED",
                             "params": {"income": money("4500.00"), "limit": money("4660.00")}}],
                "tables": [],
                "children": []}],
        })
    );
}

// ---- 2. PDFO without the benefit ----

fn pdfo_without_benefit(c: &mut Calc) -> Val {
    let income = c.amount("income", a("20000.00"), || {
        Source::field("taxes/1/pdfoBase")
    });
    // The income 20 000,00 exceeds 4 660,00: no benefit, the branch leaves only a reason.
    let psp = c.amount("psp", a("0"), Source::Input);
    c.note(|| {
        Reason::new("PSP_INCOME_OVER_LIMIT")
            .param("income", a("20000.00"))
            .param("limit", a("4660.00"))
    });
    let rate = pdfo_rate(c);
    let base = c.sub_nonzero(&income, &psp);
    let tax = c.mul(&base, &rate);
    c.money(&tax)
}

#[test]
fn example_2_pdfo_without_benefit() {
    let (tax, trace) = run("payroll.pdfo", pdfo_without_benefit);
    // 20 000,00 × 18 % = 3 600,00
    assert_eq!(tax.amount(), a("3600.00"));
    assert_eq!(trace.formula_text(), "round2(income × rate)");
    assert_eq!(
        json_of(&trace),
        json!({
            "rule": "payroll.pdfo",
            "result": money("3600.00"),
            "formula": {"op": "ROUND", "scale": 2, "value": money("3600.00"), "args": [
                {"op": "MUL", "value": exact_money("3600.0000"), "args": [
                    {"operand": "income", "value": money("20000.00"),
                     "source": {"kind": "FIELD", "path": "taxes/1/pdfoBase"}},
                    pdfo_rate_json()]}]},
            "reasons": [{"code": "PSP_INCOME_OVER_LIMIT",
                         "params": {"income": money("20000.00"), "limit": money("4660.00")}}],
            "tables": [],
            "children": [],
        })
    );
}

// ---- 3. Military levy ----

fn military_levy(c: &mut Calc) -> Val {
    let base = c.amount("base", a("20000.00"), || {
        Source::rows("accruals", 1).filter("employee", id(TKACH))
    });
    let rate = c.rate("rate", d("0.05"), || {
        Source::norm("military_levy_rate", date(2024, 12, 1), "Закон № 4015-IX")
    });
    let levy = c.mul(&base, &rate);
    c.money(&levy)
}

#[test]
fn example_3_military_levy() {
    let (levy, trace) = run("payroll.military_levy", military_levy);
    // 20 000,00 × 5 % = 1 000,00
    assert_eq!(levy.amount(), a("1000.00"));
    assert_eq!(trace.formula_text(), "round2(base × rate)");
    assert_eq!(
        json_of(&trace),
        json!({
            "rule": "payroll.military_levy",
            "result": money("1000.00"),
            "formula": {"op": "ROUND", "scale": 2, "value": money("1000.00"), "args": [
                {"op": "MUL", "value": exact_money("1000.0000"), "args": [
                    {"operand": "base", "value": money("20000.00"),
                     "source": {"kind": "ROWS", "table": "accruals",
                                "filter": {"employee": id(TKACH).to_string()}, "count": 1}},
                    {"operand": "rate", "value": value("RATE", "0.05"),
                     "source": {"kind": "NORM", "code": "military_levy_rate",
                                "validFrom": "2024-12-01", "legalRef": "Закон № 4015-IX"}}]}]},
            "reasons": [],
            "tables": [],
            "children": [],
        })
    );
}

// ---- 4 and 5. ESV with the minimum and with the maximum base ----

fn min_wage(c: &mut Calc) -> Val {
    c.amount("minWage", a("8647.00"), || {
        Source::norm(
            "min_wage",
            date(2026, 1, 1),
            "Закон про Держбюджет-2026, ст. 8",
        )
    })
}

/// The maximum base: 20 minimum wages, a whole number of kopecks.
fn max_base(c: &mut Calc, min_wage: &Val) -> Val {
    let mult = c.coef("maxBaseMult", d("20"), || {
        Source::norm(
            "esv_max_base_mult",
            date(2025, 1, 1),
            "Закони про Держбюджет-2025 (№ 4059-IX, ст. 39) і Держбюджет-2026 (№ 4695-IX, ст. 32)",
        )
    });
    let max_base = c.mul(min_wage, &mult);
    c.as_unit(max_base, Unit::Money)
}

fn esv_rate(c: &mut Calc) -> Val {
    c.rate("rate", d("0.22"), || {
        Source::norm("esv_rate", date(2016, 1, 1), "Закон № 2464-VI, ст. 8")
    })
}

fn min_wage_json() -> Json {
    json!({"kind": "NORM", "code": "min_wage", "validFrom": "2026-01-01",
           "legalRef": "Закон про Держбюджет-2026, ст. 8"})
}

fn max_base_json() -> Json {
    json!({"op": "MUL", "value": money("172940.00"), "args": [
        {"operand": "minWage", "value": money("8647.00"), "source": min_wage_json()},
        {"operand": "maxBaseMult", "value": value("COEF", "20"),
         "source": {"kind": "NORM", "code": "esv_max_base_mult", "validFrom": "2025-01-01",
                    "legalRef": "Закони про Держбюджет-2025 (№ 4059-IX, ст. 39) і Держбюджет-2026 (№ 4695-IX, ст. 32)"}}]})
}

fn esv_rate_json() -> Json {
    json!({"operand": "rate", "value": value("RATE", "0.22"),
           "source": {"kind": "NORM", "code": "esv_rate", "validFrom": "2016-01-01",
                      "legalRef": "Закон № 2464-VI, ст. 8"}})
}

fn esv_min_base(c: &mut Calc) -> Val {
    let min_wage = min_wage(c);
    let max_base = max_base(c, &min_wage);
    // 4 500,00 accrued at the main job for a full month: the base is the minimum wage
    let base = c.because(min_wage.clone(), || {
        Reason::new("ESV_MIN_BASE_APPLIED")
            .param("accrued", a("4500.00"))
            .param("minWage", a("8647.00"))
            .param("minAdd", a("4147.00"))
    });
    let base = c.min(&base, &max_base);
    let rate = esv_rate(c);
    let esv = c.mul(&base, &rate);
    c.money(&esv)
}

#[test]
fn example_4_esv_minimum_base() {
    let (esv, trace) = run("payroll.esv", esv_min_base);
    // 8 647,00 × 22 % = 1 902,34
    assert_eq!(esv.amount(), a("1902.34"));
    assert_eq!(
        trace.formula_text(),
        "round2(min(minWage, minWage × maxBaseMult) × rate)"
    );
    assert_eq!(
        json_of(&trace),
        json!({
            "rule": "payroll.esv",
            "result": money("1902.34"),
            "formula": {"op": "ROUND", "scale": 2, "value": money("1902.34"), "args": [
                {"op": "MUL", "value": exact_money("1902.3400"), "args": [
                    {"op": "MIN", "value": money("8647.00"), "args": [
                        {"operand": "minWage", "value": money("8647.00"),
                         "reason": "ESV_MIN_BASE_APPLIED", "source": min_wage_json()},
                        max_base_json()]},
                    esv_rate_json()]}]},
            "reasons": [{"code": "ESV_MIN_BASE_APPLIED",
                         "params": {"accrued": money("4500.00"), "minWage": money("8647.00"),
                                    "minAdd": money("4147.00")}}],
            "tables": [],
            "children": [],
        })
    );
}

fn esv_max_base(c: &mut Calc) -> Val {
    let accrued = c.amount("accrued", a("200000.00"), || Source::field("esv/2/accrued"));
    let min_wage = min_wage(c);
    let max_base = max_base(c, &min_wage);
    let base = c.min(&accrued, &max_base);
    let base = c.because(base, || {
        Reason::new("ESV_MAX_BASE_APPLIED")
            .param("accrued", a("200000.00"))
            .param("maxBase", a("172940.00"))
    });
    let rate = esv_rate(c);
    let esv = c.mul(&base, &rate);
    c.money(&esv)
}

#[test]
fn example_5_esv_maximum_base() {
    let (esv, trace) = run("payroll.esv", esv_max_base);
    // 8 647,00 × 20 = 172 940,00; 172 940,00 × 22 % = 38 046,80
    assert_eq!(esv.amount(), a("38046.80"));
    assert_eq!(
        trace.formula_text(),
        "round2(min(accrued, minWage × maxBaseMult) × rate)"
    );
    assert_eq!(
        json_of(&trace),
        json!({
            "rule": "payroll.esv",
            "result": money("38046.80"),
            "formula": {"op": "ROUND", "scale": 2, "value": money("38046.80"), "args": [
                {"op": "MUL", "value": exact_money("38046.8000"), "args": [
                    {"op": "MIN", "value": money("172940.00"), "reason": "ESV_MAX_BASE_APPLIED", "args": [
                        {"operand": "accrued", "value": money("200000.00"),
                         "source": {"kind": "FIELD", "path": "esv/2/accrued"}},
                        max_base_json()]},
                    esv_rate_json()]}]},
            "reasons": [{"code": "ESV_MAX_BASE_APPLIED",
                         "params": {"accrued": money("200000.00"), "maxBase": money("172940.00")}}],
            "tables": [],
            "children": [],
        })
    );
}

// ---- 6. Salary for worked days and the filled cell «Дні» ----

/// `((salary × rate) × days) / norm`, the order of `rules::salary_for_days`.
fn salary_by_days(c: &mut Calc) -> Val {
    let salary = c.amount("salary", a("22000.00"), || Source::field("accruals/0/base"));
    let work_rate = c.coef("workRate", d("1"), || Source::field("accruals/0/workRate"));
    let days = c.days("days", 15, || Source::field("accruals/0/days"));
    let norm = c.days("normDays", 22, || Source::field("accruals/0/normDays"));
    let by_rate = c.mul(&salary, &work_rate);
    let by_days = c.mul(&by_rate, &days);
    let pay = c.div(&by_days, &norm).expect("the norm is not zero");
    c.money(&pay)
}

/// March 2026 has 22 working days; the vacation of 02.03–10.03 takes 7 of them.
fn worked_days(c: &mut Calc) -> Val {
    let working = c.days("workingDays", 22, || {
        Source::calendar(date(2026, 3, 1), date(2026, 3, 31))
    });
    let absent = c.days("absentDays", 7, || {
        Source::document(
            DocRef::new(id(0x0193c4), "hr.vacation", "ВП-000002", date(2026, 2, 24)).version(2),
        )
    });
    c.sub(&working, &absent)
}

#[test]
fn example_6_salary_for_worked_days() {
    let (pay, trace) = run("payroll.salary_by_days", salary_by_days);
    // 22 000,00 × 1 × 15 / 22 = 330 000,00 / 22 = 15 000,00
    assert_eq!(pay.amount(), a("15000.00"));
    assert_eq!(
        trace.formula_text(),
        "round2(salary × workRate × days / normDays)"
    );
    assert_eq!(
        json_of(&trace),
        json!({
            "rule": "payroll.salary_by_days",
            "result": money("15000.00"),
            "formula": {"op": "ROUND", "scale": 2, "value": money("15000.00"), "args": [
                // The design writes this intermediate value as 15000; the division of the kernel
                // keeps the two decimals of the dividend.
                {"op": "DIV", "value": exact_money("15000.00"), "args": [
                    {"op": "MUL", "value": exact_money("330000.00"), "args": [
                        {"op": "MUL", "value": exact_money("22000.00"), "args": [
                            {"operand": "salary", "value": money("22000.00"),
                             "source": {"kind": "FIELD", "path": "accruals/0/base"}},
                            {"operand": "workRate", "value": value("COEF", "1"),
                             "source": {"kind": "FIELD", "path": "accruals/0/workRate"}}]},
                        {"operand": "days", "value": value("DAYS", "15"),
                         "source": {"kind": "FIELD", "path": "accruals/0/days"}}]},
                    {"operand": "normDays", "value": value("DAYS", "22"),
                     "source": {"kind": "FIELD", "path": "accruals/0/normDays"}}]}]},
            "reasons": [],
            "tables": [],
            "children": [],
        })
    );

    let (days, trace) = run("payroll.worked_days", worked_days);
    // 22 − 7 = 15
    assert_eq!(days.value(), Value::days(15));
    assert_eq!(trace.formula_text(), "workingDays − absentDays");
    assert_eq!(
        json_of(&trace),
        json!({
            "rule": "payroll.worked_days",
            "result": value("DAYS", "15"),
            "formula": {"op": "SUB", "value": value("DAYS", "15"), "args": [
                {"operand": "workingDays", "value": value("DAYS", "22"),
                 "source": {"kind": "CALENDAR", "from": "2026-03-01", "to": "2026-03-31"}},
                {"operand": "absentDays", "value": value("DAYS", "7"),
                 "source": {"kind": "DOCUMENT", "id": id(0x0193c4).to_string(), "type": "hr.vacation",
                            "number": "ВП-000002", "date": "2026-02-24", "version": 2}}]},
            "reasons": [],
            "tables": [],
            "children": [],
        })
    );
}

// ---- 7. Sick pay ----

/// Twelve months of 20 000,00 starting at `first`: each month's calendar days and the table rows
/// the test expects.
fn months(first: &str) -> Vec<(String, i64)> {
    let first = period(first);
    first
        .through(first.add_months(11))
        .map(|p| (p.to_string(), i64::from(p.days())))
        .collect()
}

/// The daily average of Порядок № 1266 for 01.02.2025–31.01.2026: 240 000,00 over 365 days,
/// not rounded.
fn average_1266(c: &mut Calc) -> Val {
    let mut n = c.nested();
    let table = n.table(|| {
        let mut table = TraceTable::new("months")
            .column("period", Unit::Period)
            .column("calendarDays", Unit::Days)
            .column("excludedDays", Unit::Days)
            .column("days", Unit::Days)
            .column("earnings", Unit::Money)
            .column("maxBase", Unit::Money)
            .column("counted", Unit::Money);
        for (month, days) in months("2025-02") {
            // The maximum base is 20 × 8 000,00 in 2025 and 20 × 8 647,00 in 2026.
            let max_base = if month.starts_with("2025") {
                a("160000.00")
            } else {
                a("172940.00")
            };
            table.push_row([
                period(&month).into(),
                days.into(),
                0.into(),
                days.into(),
                a("20000.00").into(),
                max_base.into(),
                a("20000.00").into(),
            ]);
        }
        table
    });
    // The totals come from the calculation itself; the table must add up to them.
    let earnings = n
        .column_sum(&table, "counted", a("240000.00"))
        .expect("the months add up to the earnings");
    let days = n
        .column_sum(&table, "days", Value::days(365))
        .expect("the months add up to the days");
    let average = n.div(&earnings, &days).expect("there are days");
    n.note("AVG_NOT_ROUNDED");
    let trace = n.finish("payroll.average_1266", &average);
    c.child("average", trace, average)
}

/// The sick leave 10.02–19.02.2026: the employer pays the first 5 days, 70 % by the insurance
/// tenure of 5–8 years.
fn sick_pay(c: &mut Calc) -> Val {
    let average = average_1266(c);
    let days = c.days("days", 5, || Source::field("employerDays"));
    let days = c.because(days, || {
        Reason::new("SICK_EMPLOYER_DAYS").param("days", Value::days(5))
    });
    let percent = c.percent("percent", d("70"), || Source::field("percent"));
    let hundred = c.constant("hundred", d("100"), Unit::Coef);
    let by_days = c.mul(&average, &days);
    let by_percent = c.mul(&by_days, &percent);
    let pay = c.div(&by_percent, &hundred).expect("100 is not zero");
    c.money(&pay)
}

fn months_1266_json() -> Json {
    let rows: Vec<Json> = months("2025-02")
        .into_iter()
        .map(|(month, days)| {
            let max_base = if month.starts_with("2025") {
                "160000.00"
            } else {
                "172940.00"
            };
            json!([
                month,
                days.to_string(),
                "0",
                days.to_string(),
                "20000.00",
                max_base,
                "20000.00"
            ])
        })
        .collect();
    json!({
        "code": "months",
        "columns": [{"key": "period", "unit": "PERIOD"}, {"key": "calendarDays", "unit": "DAYS"},
                    {"key": "excludedDays", "unit": "DAYS"}, {"key": "days", "unit": "DAYS"},
                    {"key": "earnings", "unit": "MONEY"}, {"key": "maxBase", "unit": "MONEY"},
                    {"key": "counted", "unit": "MONEY"}],
        "rows": rows,
        "totals": {"days": "365", "counted": "240000.00"},
    })
}

#[test]
fn example_7_sick_pay() {
    let (pay, trace) = run("payroll.sick_pay", sick_pay);
    // 240 000,00 / 365 = 657,5342465753…; × 5 × 70 / 100 = 2 301,3698630… → 2 301,37
    assert_eq!(pay.amount(), a("2301.37"));
    assert_eq!(
        trace.formula_text(),
        "round2(average × days × percent / hundred)"
    );
    let average = trace.child("average").unwrap();
    assert_eq!(
        average.formula_text(),
        "sum(months.counted) / sum(months.days)"
    );
    assert_eq!(average.tables()[0].rows().len(), 12);

    // The intermediate amounts are those of the plain expression, digit for digit; the first 28
    // digits are the ones the design writes.
    let daily = d("240000.00") / d("365");
    let by_days = daily * d("5");
    let by_percent = by_days * d("70");
    let unrounded = by_percent / d("100");
    assert!(
        daily
            .to_string()
            .starts_with("657.5342465753424657534246575")
    );
    assert!(
        unrounded
            .to_string()
            .starts_with("2301.36986301369863013698630")
    );
    let daily = exact_money(&daily.to_string());
    assert_eq!(
        json_of(&trace),
        json!({
            "rule": "payroll.sick_pay",
            "result": money("2301.37"),
            "formula": {"op": "ROUND", "scale": 2, "value": money("2301.37"), "args": [
                {"op": "DIV", "value": exact_money(&unrounded.to_string()), "args": [
                    {"op": "MUL", "value": exact_money(&by_percent.to_string()), "args": [
                        {"op": "MUL", "value": exact_money(&by_days.to_string()), "args": [
                            {"child": "average", "value": daily},
                            {"operand": "days", "value": value("DAYS", "5"), "reason": "SICK_EMPLOYER_DAYS",
                             "source": {"kind": "FIELD", "path": "employerDays"}}]},
                        {"operand": "percent", "value": value("PERCENT", "70"),
                         "source": {"kind": "FIELD", "path": "percent"}}]},
                    {"operand": "hundred", "value": value("COEF", "100"),
                     "source": {"kind": "CONSTANT"}}]}]},
            "reasons": [{"code": "SICK_EMPLOYER_DAYS", "params": {"days": value("DAYS", "5")}}],
            "tables": [],
            "children": [{
                "key": "average",
                "rule": "payroll.average_1266",
                "result": daily,
                "formula": {"op": "DIV", "value": daily, "args": [
                    {"sumOf": {"table": "months", "column": "counted"}, "value": money("240000.00")},
                    {"sumOf": {"table": "months", "column": "days"}, "value": value("DAYS", "365")}]},
                "reasons": [{"code": "AVG_NOT_ROUNDED", "params": {}}],
                "tables": [months_1266_json()],
                "children": []}],
        })
    );
}

// ---- 8. Vacation pay ----

/// The daily average of Порядок № 100 for 01.06.2025–31.05.2026, rounded to the kopeck.
fn average_100(c: &mut Calc) -> Val {
    let mut n = c.nested();
    let table = n.table(|| {
        let mut table = TraceTable::new("months")
            .column("period", Unit::Period)
            .column("calendarDays", Unit::Days)
            .column("holidays", Unit::Days)
            .column("excludedDays", Unit::Days)
            .column("days", Unit::Days)
            .column("counted", Unit::Money);
        for (month, days) in months("2025-06") {
            table.push_row([
                period(&month).into(),
                days.into(),
                0.into(),
                0.into(),
                days.into(),
                a("20000.00").into(),
            ]);
        }
        table
    });
    let earnings = n
        .column_sum(&table, "counted", a("240000.00"))
        .expect("the months add up to the earnings");
    let days = n
        .column_sum(&table, "days", Value::days(365))
        .expect("the months add up to the days");
    let average = n.div(&earnings, &days).expect("there are days");
    let average = n.money(&average);
    let trace = n.finish("payroll.average_100", &average);
    c.child("average", trace, average)
}

/// The vacation 01.06–14.06.2026, 14 calendar days.
fn vacation_pay(c: &mut Calc) -> Val {
    let average = average_100(c);
    let days = c.days("days", 14, || Source::field("accruals/0/days"));
    let percent = c.constant("percent", d("100"), Unit::Percent);
    let hundred = c.constant("hundred", d("100"), Unit::Coef);
    let by_days = c.mul(&average, &days);
    let by_percent = c.mul(&by_days, &percent);
    let pay = c.div(&by_percent, &hundred).expect("100 is not zero");
    c.money(&pay)
}

#[test]
fn example_8_vacation_pay() {
    let (pay, trace) = run("payroll.vacation_pay", vacation_pay);
    // 240 000,00 / 365 = 657,534… → 657,53; 657,53 × 14 = 9 205,42
    assert_eq!(pay.amount(), a("9205.42"));
    assert_eq!(
        trace.formula_text(),
        "round2(average × days × percent / hundred)"
    );
    let average = trace.child("average").unwrap();
    assert_eq!(
        average.formula_text(),
        "round2(sum(months.counted) / sum(months.days))"
    );
    assert_eq!(average.result(), Value::money(a("657.53")));
    let table = &average.tables()[0];
    assert_eq!(table.rows().len(), 12);
    assert_eq!(
        table.totals().collect::<Vec<_>>(),
        [("days", "365"), ("counted", "240000.00")]
    );
    // The three rows the design shows.
    let row = |i: usize| -> Vec<&str> {
        table.rows()[i]
            .iter()
            .map(|c| c.as_deref().unwrap())
            .collect()
    };
    assert_eq!(row(0), ["2025-06", "30", "0", "0", "30", "20000.00"]);
    assert_eq!(row(1), ["2025-07", "31", "0", "0", "31", "20000.00"]);
    assert_eq!(row(11), ["2026-05", "31", "0", "0", "31", "20000.00"]);

    let unrounded = d("240000.00") / d("365");
    assert_eq!(
        json_of(&trace)["formula"],
        json!({"op": "ROUND", "scale": 2, "value": money("9205.42"), "args": [
            {"op": "DIV", "value": exact_money("9205.42"), "args": [
                {"op": "MUL", "value": exact_money("920542.00"), "args": [
                    {"op": "MUL", "value": exact_money("9205.42"), "args": [
                        {"child": "average", "value": money("657.53")},
                        {"operand": "days", "value": value("DAYS", "14"),
                         "source": {"kind": "FIELD", "path": "accruals/0/days"}}]},
                    {"operand": "percent", "value": value("PERCENT", "100"),
                     "source": {"kind": "CONSTANT"}}]},
                {"operand": "hundred", "value": value("COEF", "100"),
                 "source": {"kind": "CONSTANT"}}]}]})
    );
    assert_eq!(
        json_of(average)["formula"],
        json!({"op": "ROUND", "scale": 2, "value": money("657.53"), "args": [
            {"op": "DIV", "value": exact_money(&unrounded.to_string()), "args": [
                {"sumOf": {"table": "months", "column": "counted"}, "value": money("240000.00")},
                {"sumOf": {"table": "months", "column": "days"}, "value": value("DAYS", "365")}]}]})
    );
    assert!(trace.reasons().is_empty());
    assert!(average.reasons().is_empty());
}

// ---- 9. Indexation ----

/// The base month is January 2026; the cumulative index exceeded 103 % in April (103,4 %), so
/// June's indexation is 3,4 % of the income within the subsistence minimum.
fn indexation(c: &mut Calc) -> Val {
    c.table(|| {
        TraceTable::new("cpi")
            .column("period", Unit::Period)
            .column("index", Unit::Percent)
            .column("cumulative", Unit::Percent)
            .column("increment", Unit::Percent)
            .row([
                period("2026-02").into(),
                d("101.0").into(),
                d("101.0").into(),
                0.into(),
            ])
            .row([
                period("2026-03").into(),
                d("101.5").into(),
                d("102.5").into(),
                0.into(),
            ])
            .row([
                period("2026-04").into(),
                d("100.9").into(),
                d("103.4").into(),
                d("3.4").into(),
            ])
            .total("increment", d("3.4"))
    });
    c.note(|| Reason::new("INDEX_BASE_BUDGET_LAW").param("baseMonth", period("2026-01")));
    c.note(|| {
        Reason::new("INDEX_THRESHOLD_EXCEEDED")
            .param("month", period("2026-04"))
            .param("threshold", Value::percent(d("103")))
            .param("from", period("2026-06"))
    });
    let income = c.amount("income", a("20000.00"), || {
        Source::rows("accruals", 1)
            .filter("employee", id(TKACH))
            .filter("actionPeriod", period("2026-06"))
    });
    let subsistence = c.amount("subsistenceMin", a("3328.00"), || {
        Source::norm(
            "subsistence_min_able",
            date(2026, 1, 1),
            "Закон про Держбюджет-2026, ст. 7",
        )
    });
    let indexed = c.min(&income, &subsistence);
    let indexed = c.because(indexed, || {
        Reason::new("INDEX_INCOME_CAPPED").param("income", a("20000.00"))
    });
    let growth = c.percent("growth", d("3.4"), || Source::table("cpi", "increment"));
    let hundred = c.constant("hundred", d("100"), Unit::Coef);
    let by_growth = c.mul(&indexed, &growth);
    let amount = c.div(&by_growth, &hundred).expect("100 is not zero");
    c.money(&amount)
}

#[test]
fn example_9_indexation() {
    let (amount, trace) = run("payroll.indexation", indexation);
    // 3 328,00 × 3,4 / 100 = 113,152 → 113,15
    assert_eq!(amount.amount(), a("113.15"));
    assert_eq!(
        trace.formula_text(),
        "round2(min(income, subsistenceMin) × growth / hundred)"
    );
    assert_eq!(
        json_of(&trace),
        json!({
            "rule": "payroll.indexation",
            "result": money("113.15"),
            "formula": {"op": "ROUND", "scale": 2, "value": money("113.15"), "args": [
                {"op": "DIV", "value": exact_money("113.152"), "args": [
                    {"op": "MUL", "value": exact_money("11315.200"), "args": [
                        {"op": "MIN", "value": money("3328.00"), "reason": "INDEX_INCOME_CAPPED", "args": [
                            {"operand": "income", "value": money("20000.00"),
                             "source": {"kind": "ROWS", "table": "accruals",
                                        "filter": {"employee": id(TKACH).to_string(), "actionPeriod": "2026-06"},
                                        "count": 1}},
                            {"operand": "subsistenceMin", "value": money("3328.00"),
                             "source": {"kind": "NORM", "code": "subsistence_min_able",
                                        "validFrom": "2026-01-01",
                                        "legalRef": "Закон про Держбюджет-2026, ст. 7"}}]},
                        {"operand": "growth", "value": value("PERCENT", "3.4"),
                         "source": {"kind": "TABLE", "table": "cpi", "column": "increment"}}]},
                    {"operand": "hundred", "value": value("COEF", "100"),
                     "source": {"kind": "CONSTANT"}}]}]},
            "reasons": [
                {"code": "INDEX_BASE_BUDGET_LAW", "params": {"baseMonth": value("PERIOD", "2026-01")}},
                {"code": "INDEX_THRESHOLD_EXCEEDED",
                 "params": {"month": value("PERIOD", "2026-04"), "threshold": value("PERCENT", "103"),
                            "from": value("PERIOD", "2026-06")}},
                {"code": "INDEX_INCOME_CAPPED", "params": {"income": money("20000.00")}}],
            "tables": [{
                "code": "cpi",
                "columns": [{"key": "period", "unit": "PERIOD"}, {"key": "index", "unit": "PERCENT"},
                            {"key": "cumulative", "unit": "PERCENT"}, {"key": "increment", "unit": "PERCENT"}],
                "rows": [["2026-02", "101.0", "101.0", "0"], ["2026-03", "101.5", "102.5", "0"],
                         ["2026-04", "100.9", "103.4", "3.4"]],
                "totals": {"increment": "3.4"}}],
            "children": [],
        })
    );
}

// ---- 10. A deduction with a limit ----

/// The amount after the taxes: 20 000,00 − (3 600,00 + 1 000,00) = 15 400,00.
fn net(c: &mut Calc) -> Val {
    let mut n = c.nested();
    let accrued = n.amount("accrued", a("20000.00"), || {
        Source::field("taxes/1/accrued")
    });
    let pdfo = n.amount("pdfo", a("3600.00"), || Source::field("taxes/1/pdfo"));
    let levy = n.amount("militaryLevy", a("1000.00"), || {
        Source::field("taxes/1/militaryLevy")
    });
    let taxes = n.add(&pdfo, &levy);
    let net = n.sub(&accrued, &taxes);
    let trace = n.finish("payroll.deduction_base", &net);
    c.child("net", trace, net)
}

/// A writ of 5 000,00 a month: one writ may take at most 20 % of the net pay, and all writs
/// together at most 50 %.
fn deduction(c: &mut Calc) -> Val {
    let due = c.amount("due", a("5000.00"), || {
        Source::document_field(
            DocRef::new(
                id(0x0193a8),
                "payroll.deduction_order",
                "УТ-000001",
                date(2026, 2, 10),
            )
            .version(1),
            "amount",
        )
    });
    let net = net(c);
    let limit = c.rate("limit", d("0.20"), || {
        Source::norm(
            "payroll.deduction_limit_general",
            date(2016, 10, 5),
            "КЗпП, ст. 128",
        )
    });
    let own = c.mul(&net, &limit);
    let own = c.money(&own);
    let writs_limit = c.rate("writsLimit", d("0.50"), || {
        Source::norm(
            "payroll.deduction_limit_writs_total",
            date(2016, 10, 5),
            "КЗпП, ст. 128; Закон № 1404-VIII, ст. 70",
        )
    });
    let all = c.mul(&net, &writs_limit);
    let all = c.money(&all);
    let withheld = c.min_all(&[due, own, all]).expect("three values");
    c.because(withheld, || {
        Reason::new("DEDUCTION_LIMITED").param("carried", a("1920.00"))
    })
}

#[test]
fn example_10_deduction_with_a_limit() {
    let (withheld, trace) = run("payroll.deduction_limits", deduction);
    // 15 400,00 × 20 % = 3 080,00 < 5 000,00; 5 000,00 − 3 080,00 = 1 920,00 is carried over
    assert_eq!(withheld.amount(), a("3080.00"));
    assert_eq!(
        trace.formula_text(),
        "min(due, round2(net × limit), round2(net × writsLimit))"
    );
    assert_eq!(
        trace.child("net").unwrap().formula_text(),
        "accrued − (pdfo + militaryLevy)"
    );
    let net = json!({"child": "net", "value": money("15400.00")});
    assert_eq!(
        json_of(&trace),
        json!({
            "rule": "payroll.deduction_limits",
            "result": money("3080.00"),
            "formula": {"op": "MIN", "value": money("3080.00"), "reason": "DEDUCTION_LIMITED", "args": [
                {"operand": "due", "value": money("5000.00"),
                 "source": {"kind": "DOCUMENT", "id": id(0x0193a8).to_string(), "type": "payroll.deduction_order",
                            "number": "УТ-000001", "date": "2026-02-10", "version": 1, "path": "amount"}},
                {"op": "ROUND", "scale": 2, "value": money("3080.00"), "args": [
                    {"op": "MUL", "value": exact_money("3080.0000"), "args": [
                        net,
                        {"operand": "limit", "value": value("RATE", "0.20"),
                         "source": {"kind": "NORM", "code": "payroll.deduction_limit_general",
                                    "validFrom": "2016-10-05", "legalRef": "КЗпП, ст. 128"}}]}]},
                {"op": "ROUND", "scale": 2, "value": money("7700.00"), "args": [
                    {"op": "MUL", "value": exact_money("7700.0000"), "args": [
                        net,
                        {"operand": "writsLimit", "value": value("RATE", "0.50"),
                         "source": {"kind": "NORM", "code": "payroll.deduction_limit_writs_total",
                                    "validFrom": "2016-10-05",
                                    "legalRef": "КЗпП, ст. 128; Закон № 1404-VIII, ст. 70"}}]}]}]},
            "reasons": [{"code": "DEDUCTION_LIMITED", "params": {"carried": money("1920.00")}}],
            "tables": [],
            "children": [{
                "key": "net",
                "rule": "payroll.deduction_base",
                "result": money("15400.00"),
                "formula": {"op": "SUB", "value": money("15400.00"), "args": [
                    {"operand": "accrued", "value": money("20000.00"),
                     "source": {"kind": "FIELD", "path": "taxes/1/accrued"}},
                    {"op": "ADD", "value": money("4600.00"), "args": [
                        {"operand": "pdfo", "value": money("3600.00"),
                         "source": {"kind": "FIELD", "path": "taxes/1/pdfo"}},
                        {"operand": "militaryLevy", "value": money("1000.00"),
                         "source": {"kind": "FIELD", "path": "taxes/1/militaryLevy"}}]}]},
                "reasons": [],
                "tables": [],
                "children": []}],
        })
    );
}

/// An example: the code of its rule and its calculation.
pub(crate) type Example = (&'static str, fn(&mut Calc) -> Val);

/// All examples, for the schema and budget tests.
pub(crate) fn all() -> Vec<Example> {
    vec![
        ("payroll.pdfo", pdfo_with_benefit),
        ("payroll.pdfo", pdfo_without_benefit),
        ("payroll.military_levy", military_levy),
        ("payroll.esv", esv_min_base),
        ("payroll.esv", esv_max_base),
        ("payroll.salary_by_days", salary_by_days),
        ("payroll.worked_days", worked_days),
        ("payroll.sick_pay", sick_pay),
        ("payroll.vacation_pay", vacation_pay),
        ("payroll.indexation", indexation),
        ("payroll.deduction_limits", deduction),
    ]
}

/// The traces of every example.
pub(crate) fn traces() -> Vec<Trace> {
    all()
        .into_iter()
        .map(|(rule, build)| {
            let mut c = Calc::on();
            let v = build(&mut c);
            c.finish(rule, &v).unwrap()
        })
        .collect()
}

/// The examples fit the budget of a stored trace: a typical one is within 2 KB, those with a
/// twelve-month table within 4 KB, and all are far from the limits on nodes, nesting and tables.
#[test]
fn the_examples_fit_the_budget() {
    for trace in traces() {
        let stats = trace.stats();
        let bytes = trace.to_json().len();
        assert!(stats.within_budget(), "{}: {stats:?}", trace.rule());
        assert!(stats.nodes <= 15, "{}: {stats:?}", trace.rule());
        let limit = if stats.tables == 0 {
            2 * 1024
        } else {
            4 * 1024
        };
        assert!(bytes <= limit, "{}: {bytes} bytes", trace.rule());
    }
    // The same number with the recording off, and the exact decimals of an unrounded average.
    let mut off = Calc::off();
    assert_eq!(exact(&sick_pay(&mut off)), "2301.37");
}
