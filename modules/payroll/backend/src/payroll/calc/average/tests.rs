//! Tests of the averages and their traces.

use crate::hr::WorkRate;
use kernel::trace::{Calc, Unit};
use kernel::{Exact, FractionalDays};
use rust_decimal_macros::dec;

use super::*;
use crate::domain::text::fmt_amount;
use crate::payroll::domain::rules;
use crate::payroll::domain::rules::average::avg_reasons as r;
use crate::payroll::explain::average as rule;
use pretty_assertions::assert_eq;

fn p(s: &str) -> Period {
    s.parse().unwrap()
}

fn a(s: &str) -> Amount {
    s.parse().unwrap()
}

fn d(s: &str) -> NaiveDate {
    NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
}

/// A full month of the base period with its earnings (no days excluded).
fn month(order: Order, period: &str, earnings: &str) -> AverageMonth {
    let period = p(period);
    let days = period.days();
    let e = a(earnings);
    let max_base = (order == Order::O1266).then(|| {
        if period.year() < 2026 {
            a("160000")
        } else {
            a("172940")
        }
    });
    AverageMonth {
        period,
        from: period.first_day(),
        to: period.last_day(),
        calendar_days: days,
        holidays: 0,
        excluded_days: 0,
        days,
        earnings: e,
        counted: max_base.map_or(e, |m| e.min_of(m)),
        max_base,
        esv_paid: None,
        norm_days: None,
        why: Vec::new(),
    }
}

/// An average over 12 whole months of 20 000,00, starting from `first`.
fn twelve(order: Order, first: &str) -> Average {
    let first = p(first);
    let months: Vec<AverageMonth> = (0..12)
        .map(|i| month(order, &first.add_months(i).to_string(), "20000"))
        .collect();
    let days = AverageDays::of(order, months.iter().map(|m| m.days).sum());
    let earnings = months.iter().map(|m| m.counted).sum();
    Average {
        order,
        from: Some(first.first_day()),
        to: first.add_months(11).last_day(),
        earnings,
        days,
        daily: Amount::ZERO,
        exact: None,
        by_salary: false,
        capped_from: None,
        cap_reason: String::new(),
        diia_cap: None,
        parts: AverageParts {
            months,
            ..AverageParts::default()
        },
    }
    .settle()
}

fn src() -> Source {
    Source::norm("min_wage", d("2026-01-01"), "ДБ-2026 ст. 8")
}

#[test]
fn the_average_of_order_1266_is_traced_with_its_months_example_7() {
    // Example 7: 12 × 20 000 = 240 000 over 365 days = 657,5342…, unrounded.
    let avg = twelve(Order::O1266, "2025-02");
    assert_eq!(avg.days, AverageDays::Calendar(kernel::Days::new(365)));
    assert_eq!(avg.daily, a("657.53"));
    assert_eq!(
        avg.exact,
        Some(Exact::new(rules::daily_average_exact(a("240000"), 365)))
    );
    let t = avg.trace().unwrap();
    assert!(t.verify().is_ok());
    assert_eq!(t.rule(), rule::AVERAGE_1266);
    assert_eq!(t.formula_text(), "sum(months.counted) / sum(months.days)");
    let months = t.table("months").unwrap();
    assert_eq!(months.rows().len(), 12);
    assert_eq!(months.total_of("days"), Some("365"));
    assert_eq!(months.total_of("counted"), Some("240000.00"));
    assert!(t.reason(r::AVG_NOT_ROUNDED).is_some());
    assert_eq!(
        avg.explain(),
        "Середньоденна 657,53 (Порядок № 1266: 240\u{a0}000,00 / 365 дн. за 01.02.2025–31.01.2026); суму пораховано з середньоденної без округлення до копійки (657,534246…)"
    );
    // The document shows the kopeck value.
    let shown = avg.shown_trace().unwrap();
    assert_eq!(shown.result().to_string(), "657.53");
    assert_eq!(
        shown.formula_text(),
        "round2(sum(months.counted) / sum(months.days))"
    );
    // The sick pay: 657,5342… × 5 × 70 % = 2 301,3698… → 2 301,37.
    let mut c = Calc::on();
    let n = c.days("days", 5, Source::Input);
    let pc = c.percent("percent", dec!(70), Source::Input);
    let v = avg.pay_t(&mut c, &n, &pc);
    assert_eq!(v.amount(), a("2301.37"));
    assert_eq!(v.amount(), avg.pay(5, dec!(70)));
    let pay = c.finish(rule::SICK_PAY, &v).unwrap();
    assert_eq!(
        pay.formula_text(),
        "round2(average × days × percent / hundred)"
    );
    assert_eq!(pay.child("average"), Some(&t));
    println!("payroll.sick_pay:\n{}", pay.to_json());
}

#[test]
fn a_cap_of_the_average_is_its_reason_and_its_note() {
    // The year 2025 at 200 000 a month, each month limited by its maximum base 160 000: 12 ×
    // 160 000 = 1 920 000 / 365 = 5 260,2739…; the cap of December 2025 (the last month of the base
    // period) is 8 000 × 20 / 30,44 = 5 256,2417…
    let mut avg = twelve(Order::O1266, "2025-01");
    for m in avg.parts.months.iter_mut() {
        m.earnings = a("200000");
        m.counted = m.earnings.min_of(m.max_base.unwrap());
    }
    avg.earnings = avg.parts.months.iter().map(|m| m.counted).sum();
    let avg = avg.settle();
    assert_eq!(avg.earnings, a("1920000"));
    assert_eq!(avg.daily, a("5260.27"));
    let cap = Cap {
        kind: CapKind::MaxBase,
        month: p("2025-12"),
        min_wage: a("8000"),
        min_wage_src: src(),
        mult: Some((dec!(20), src())),
        avg_days: FractionalDays::new(dec!(30.44)),
        avg_days_src: Source::Constant,
        before: Amount::ZERO,
    };
    let avg = avg.with_cap(cap);
    assert_eq!(avg.daily, a("5256.24"));
    assert_eq!(avg.daily, rules::sick_daily_cap(a("160000"), dec!(30.44)));
    assert_eq!(avg.capped_from, Some(a("5260.27")));
    assert_eq!(
        avg.cap_reason,
        "максимальна база ЄСВ за грудень 2025 / 30,44"
    );
    let t = avg.trace().unwrap();
    assert!(t.verify().is_ok());
    assert_eq!(
        t.formula_text(),
        "min(sum(months.counted) / sum(months.days), round2(minWage × maxBaseMult) / avgMonthDays)"
    );
    assert!(t.reason(r::AVG_CAP_MAX_BASE).is_some());
    assert_eq!(
        avg.explain(),
        "Середньоденна 5\u{a0}256,24 (Порядок № 1266: 1\u{a0}920\u{a0}000,00 / 365 дн. за 01.01.2025–31.12.2025); обмежено: максимальна база ЄСВ за грудень 2025 / 30,44 (до обмеження 5\u{a0}260,27); суму пораховано з середньоденної без округлення до копійки (5\u{a0}256,241787…)"
    );
}

#[test]
fn the_average_of_order_100_and_its_note_example_8() {
    // Example 8: 240 000 / 365 = 657,534… (657,53 in the document), unrounded (the final amount of
    // money is rounded); × 14 = 9 205,479… → 9 205,48 (from the rounded 657,53, × 14 would give
    // 9 205,42).
    let avg = twelve(Order::O100, "2025-06");
    assert_eq!(avg.daily, a("657.53"));
    assert_eq!(
        avg.exact,
        Some(Exact::new(rules::daily_average_exact(a("240000"), 365)))
    );
    let t = avg.trace().unwrap();
    assert_eq!(t.rule(), rule::AVERAGE_100);
    assert_eq!(t.formula_text(), "sum(months.counted) / sum(months.days)");
    assert_eq!(
        t.reasons().iter().map(|x| x.code()).collect::<Vec<_>>(),
        vec![r::AVG_NOT_ROUNDED]
    );
    assert_eq!(
        avg.explain(),
        "Середньоденна 657,53 (Порядок № 100: 240\u{a0}000,00 / 365 дн. за 01.06.2025–31.05.2026); суму пораховано з середньоденної без округлення до копійки (657,534246…)"
    );
    let shown = avg.shown_trace().unwrap();
    assert_eq!(shown.result().to_string(), "657.53");
    let mut c = Calc::on();
    let n = c.days("days", 14, Source::Input);
    let pc = c.constant("percent", dec!(100), Unit::Percent);
    let v = avg.pay_t(&mut c, &n, &pc);
    assert_eq!(v.amount(), a("9205.48"));
    assert_eq!(v.amount(), avg.pay(14, dec!(100)));
    println!(
        "payroll.vacation_pay:\n{}",
        c.finish(rule::VACATION_PAY, &v).unwrap().to_json()
    );
}

#[test]
fn bonuses_and_missing_months_are_in_the_note() {
    let mut avg = twelve(Order::O100, "2025-06");
    avg.parts.bonuses.push(BonusShare {
        amount: a("12000"),
        from: d("2025-01-01"),
        to: d("2025-12-31"),
        accrued: p("2025-12"),
        by_months: false,
        whole: 250,
        part: 21,
        span: (p("2025-12"), p("2025-12")),
        counted: a("1008"),
    });
    avg.parts.unknown = vec![p("2025-06"), p("2025-07")];
    avg.parts.history_from = Some(d("2025-08-01"));
    let avg = avg.settle();
    let t = avg.trace().unwrap();
    assert!(t.verify().is_ok());
    assert_eq!(t.table("bonuses").map(|b| b.rows().len()), Some(1));
    assert!(t.reason(r::AVG_BONUS_SHARES).is_some());
    assert!(t.reason(r::AVG_MISSING_MONTHS).is_some());
    assert_eq!(
        avg.explain(),
        "Середньоденна 657,53 (Порядок № 100: 240\u{a0}000,00 / 365 дн. за 01.06.2025–31.05.2026); премія 12\u{a0}000,00 за 01.01.2025–31.12.2025, нарахована за грудень 2025: 12\u{a0}000,00 / 250 × 21 відпрацьованих робочих днів у розрахунковому періоді (грудень 2025) = 1\u{a0}008,00; суму пораховано з середньоденної без округлення до копійки (657,534246…); немає даних про заробіток за червень 2025 – липень 2025 — місяці розрахункового періоду до початку обліку (облік у програмі ведеться з 01.08.2025): середній без них занижено. Внесіть заробіток цих місяців документом «Початкові дані для середнього заробітку» (Зарплата) і перерахуйте документ"
    );
}

#[test]
fn an_average_by_the_salary_not_below_the_minimum_wage() {
    // Порядок № 100, п. 4: 7 000 < 8 647 → 8 647 × 1 × 12 / 365 = 284,284931… (284,28 in the
    // document; a payment takes it unrounded).
    let avg = Average {
        order: Order::O100,
        from: None,
        to: d("2026-05-31"),
        earnings: Amount::ZERO,
        days: AverageDays::Calendar(kernel::Days::new(365)),
        daily: Amount::ZERO,
        exact: None,
        by_salary: true,
        capped_from: None,
        cap_reason: String::new(),
        diia_cap: None,
        parts: AverageParts {
            salary: Some(SalaryBase {
                salary: a("7000"),
                salary_src: Source::Input,
                rate: WorkRate::new(dec!(1)),
                rate_src: Source::Input,
                min_wage: Some((a("8647"), src())),
                divisor: SalaryDivisor::Days {
                    months: 12,
                    days: AverageDays::Calendar(kernel::Days::new(365)),
                    from: d("2025-06-01"),
                    to: d("2026-05-31"),
                },
            }),
            ..AverageParts::default()
        },
    }
    .settle();
    assert_eq!(avg.daily, a("284.28"));
    assert_eq!(
        avg.daily,
        rules::daily_from_salary(a("8647"), dec!(1), 12, 365)
    );
    let t = avg.trace().unwrap();
    assert!(t.verify().is_ok());
    assert_eq!(
        t.formula_text(),
        "max(salary, minWage) × rate × months / salaryDays"
    );
    assert!(t.reason(r::AVG_BY_SALARY).is_some());
    assert!(t.reason(r::AVG_SALARY_BELOW_MIN_WAGE).is_some());
    assert_eq!(
        avg.explain(),
        "Середньоденна 284,28 (Порядок № 100: заробітку в розрахунковому періоді немає, розраховано з окладу); суму пораховано з середньоденної без округлення до копійки (284,284931…)"
    );
}

#[test]
fn months_span_joins_runs() {
    let p = |s: &str| s.parse::<Period>().unwrap();
    assert_eq!(
        months_span(&[p("2025-08"), p("2025-09"), p("2025-10")]),
        "серпень 2025 – жовтень 2025"
    );
    assert_eq!(
        months_span(&[p("2025-12"), p("2026-01"), p("2026-03")]),
        "грудень 2025 – січень 2026, березень 2026"
    );
    assert_eq!(months_span(&[p("2026-06")]), "червень 2026");
}

#[test]
fn amount_formatting() {
    assert_eq!(fmt_amount("12345.6".parse().unwrap()), "12\u{a0}345,60");
    assert_eq!(fmt_amount("653.59".parse().unwrap()), "653,59");
    assert_eq!(fmt_amount("-1000".parse().unwrap()), "-1\u{a0}000,00");
    assert_eq!(
        fmt_amount("1234567.01".parse().unwrap()),
        "1\u{a0}234\u{a0}567,01"
    );
}
