//! Vacations (Order 100) and sick leaves (Order 1266) through HR documents and the payroll.

use engine::prelude::*;
use pretty_assertions::assert_eq;

use super::common::*;

/// Employee hired 15.09.2025 with varied initial earnings: Sep 10 000; Oct 20 000; Nov 20 000 +
/// bonus 3 000; Dec 20 000 + sick 2 000 + vacation 5 000 (5 sick days); Jan 20 000; Feb 20 000.
///
/// Order 100 for a vacation in March 2026: the hire date is not the 1st, so the base period starts
/// on 01.10.2025 (п. 2 Порядку № 100): 01.10.2025–28.02.2026, 151 calendar days. The sick days are
/// not excluded, and the sick pay and the previous vacation pay count as earnings: 5 × 20 000 +
/// 3 000 + 2 000 + 5 000 = 110 000; 110 000 / 151 = 728.476… → 728.48.
fn vacation_fixture(t: &mut TestApp, org: Id) -> Id {
    let emp = employee(
        t,
        org,
        "Відпусткова Віра",
        "20000",
        json!({"hireDate": "2025-09-15"}),
    );
    history(
        t,
        org,
        "2026-03-01",
        emp,
        &[
            ("2025-09", "salary", "10000", 0),
            ("2025-10", "salary", "20000", 0),
            ("2025-11", "salary", "20000", 0),
            ("2025-11", "bonus", "3000", 0),
            ("2025-12", "salary", "20000", 5),
            ("2025-12", "sick_employer", "2000", 0),
            ("2025-12", "vacation", "5000", 0),
            ("2026-01", "salary", "20000", 0),
            ("2026-02", "salary", "20000", 0),
        ],
    );
    emp
}

#[test]
fn vacation_average_order_100_from_hire_date_with_exclusions() {
    let mut t = app();
    let org = t.org("ТОВ «Відпустки»");
    let emp = vacation_fixture(&mut t, org);
    let v = t.save_doc(
        t.doc_json(
            "hr.vacation",
            org,
            "2026-03-10",
            json!({"employee": emp, "vacationKind": "ANNUAL", "startDate": "2026-03-16", "endDate": "2026-03-29"}),
            json!({}),
        ),
        true,
    );
    // Base 01.10.2025–28.02.2026 (see the fixture): 110 000 / 151 = 728.476821… (728.48 in the
    // document); 14 days: 110 000 / 151 × 14 = 10 198.675… → 10 198.68 (the daily average is not
    // rounded first, which would give 728.48 × 14 = 10 198.72)
    assert_eq!(v["header"]["days"], 14);
    assert_eq!(v["header"]["avgDaily"], "728.48");
    assert_eq!(v["header"]["amount"], "10198.68");
    let calc = v["header"]["calculation"].as_str().unwrap();
    assert!(calc.contains("Порядок № 100"), "{calc}");
    assert!(calc.contains("110\u{a0}000,00 / 151 дн."), "{calc}");
    assert!(calc.contains("01.10.2025"), "{calc}");
    // The vacation accrues its own pay, to be paid before the vacation starts: ПДФО 10 198.68 × 18%
    // = 1 835.7624 → 1 835.76; ВЗ × 5% = 509.934 → 509.93; to pay 10 198.68 − 1 835.76 − 509.93 =
    // 7 852.99
    let vac = rows(&v, emp, Some(kind(&t, "vacation")));
    assert_eq!(vac.len(), 1);
    assert_eq!(vac[0]["actionPeriod"], "2026-03");
    assert_eq!(vac[0]["base"], "728.48");
    assert_eq!(vac[0]["amount"], "10198.68");
    assert_eq!(v["header"]["pdfo"], "1835.76");
    assert_eq!(v["header"]["militaryLevy"], "509.93");
    assert_eq!(v["header"]["toPay"], "7852.99");
    let vid = doc_id(&v);
    assert_eq!(
        sorted_entries(&t, vid),
        vec![
            ("661".into(), "641".into(), a("1835.76")),
            ("661".into(), "642".into(), a("509.93")),
            ("92".into(), "661".into(), a("10198.68")),
        ]
    );
    assert_eq!(t.net(org, "661", "2026-03-10"), a("-7852.99"));
    let doc = calculate_post(&mut t, org, "2026-03");
    // The monthly payroll does not accrue the vacation pay again.
    assert!(rows(&doc, emp, Some(kind(&t, "vacation"))).is_empty());
    // salary: 22 − 10 vacation working days (16–20, 23–27) = 12 → 20 000 × 12/22 = 10 909.09
    assert_eq!(sum_kind(&t, &doc, emp, "salary"), a("10909.09"));
    // Month's income 10 909.09 + 10 198.68 = 21 107.77: ПДФО 3 799.3986 → 3 799.40 − 1 835.76
    // withheld = 1 963.64; ВЗ 1 055.3885 → 1 055.39 − 509.93 = 545.46; ЄСВ on the whole month
    // 21 107.77 × 22% = 4 643.7094 → 4 643.71.
    let tx = taxes(&doc, emp);
    assert_eq!(tx["accrued"], "10909.09");
    assert_eq!(tx["otherAccrued"], "10198.68");
    assert_eq!(tx["pdfoBase"], "21107.77");
    assert_eq!(tx["otherPdfo"], "1835.76");
    assert_eq!(tx["otherMilitaryLevy"], "509.93");
    assert_eq!(tx["pdfo"], "1963.64");
    assert_eq!(tx["militaryLevy"], "545.46");
    assert_eq!(tx["esv"], "4643.71");
    // To pay at the month end: 10 909.09 − 1 963.64 − 545.46 = 8 399.99.
    assert_eq!(tx["toPay"], "8399.99");
    let line = esv_line(&doc, emp, "2026-03");
    assert_eq!(line["base"], "21107.77");
    // 641 for the month: 1 835.76 + 1 963.64 = 3 799.40
    assert_eq!(t.net(org, "641", "2026-03-31"), a("-3799.40"));
    assert_eq!(t.net(org, "642", "2026-03-31"), a("-1055.39"));
    // Unposting the payroll leaves the vacation accrual in place.
    t.ok("doc.unpost", json!({"id": doc_id(&doc)}));
    assert_eq!(t.net(org, "661", "2026-03-31"), a("-7852.99"));
}

#[test]
fn vacation_across_months_esv_by_months_of_action() {
    let mut t = app();
    let org = t.org("ТОВ «Через місяць»");
    let emp = vacation_fixture(&mut t, org);
    let vid = vacation(&mut t, org, emp, "2026-03-25", "2026-04-07");
    let v = t.ok("doc.get", json!({"id": vid}));
    let march = calculate_post(&mut t, org, "2026-03");
    assert!(rows(&march, emp, Some(kind(&t, "vacation"))).is_empty());
    let vac = rows(&v, emp, Some(kind(&t, "vacation")));
    // 25–31 March and 1–7 April, 7 days each: March 110 000 / 151 × 7 = 5 099.337… → 5 099.34,
    // April the rest of 110 000 / 151 × 14 = 10 198.68 − 5 099.34 = 5 099.34 (rounding the average
    // first would give 728.48 × 7 = 5 099.36 each)
    assert_eq!(vac.len(), 2);
    assert_eq!(
        (
            vac[0]["actionPeriod"].clone(),
            vac[0]["days"].clone(),
            vac[0]["amount"].clone()
        ),
        (json!("2026-03"), json!(7), json!("5099.34"))
    );
    assert_eq!(
        (
            vac[1]["actionPeriod"].clone(),
            vac[1]["days"].clone(),
            vac[1]["amount"].clone()
        ),
        (json!("2026-04"), json!(7), json!("5099.34"))
    );
    // March salary: 22 − 5 (25, 26, 27, 30, 31) = 17 → 15 454.55
    assert_eq!(sum_kind(&t, &march, emp, "salary"), a("15454.55"));
    // ESV March: (15 454.55 + 5 099.34) × 22% = 20 553.89 × 0.22 = 4 521.8558 → 4 521.86
    assert_eq!(esv_line(&march, emp, "2026-03")["esv"], "4521.86");
    // ESV April (vacation part only so far): 5 099.34 × 22% = 1 121.8548 → 1 121.85
    assert_eq!(esv_line(&march, emp, "2026-04")["esv"], "1121.85");
    assert_eq!(taxes(&march, emp)["esv"], "5643.71");
    // The vacation document withheld 10 198.68 × 18% = 1 835.76 and × 5% = 509.93; PDFO on all
    // income of the month: 25 653.23 × 18% = 4 617.5814 → 4 617.58 − 1 835.76 = 2 781.82; ВЗ
    // 1 282.6615 → 1 282.66 − 509.93 = 772.73.
    assert_eq!(v["header"]["pdfo"], "1835.76");
    assert_eq!(taxes(&march, emp)["pdfo"], "2781.82");
    assert_eq!(taxes(&march, emp)["militaryLevy"], "772.73");
    let april = calculate_post(&mut t, org, "2026-04");
    // April: 22 − 5 (1–3, 6–7) = 17 working days → 15 454.55; vacation is not accrued again
    assert_eq!(sum_kind(&t, &april, emp, "salary"), a("15454.55"));
    assert!(rows(&april, emp, Some(kind(&t, "vacation"))).is_empty());
    // ESV April total: (5 099.34 + 15 454.55) × 22% = 4 521.86, already charged 1 121.85 →
    // 3 400.01
    let line = esv_line(&april, emp, "2026-04");
    assert_eq!(line["esv"], "3400.01");
    assert_eq!(line["totalBase"], "20553.89");
    // 651 after both months: 4 521.86 + 1 121.85 + 3 400.01 = 9 043.72
    assert_eq!(t.net(org, "651", "2026-04-30"), a("-9043.72"));
}

#[test]
fn vacation_in_peacetime_excludes_holidays() {
    let mut t = app_on("2026-04-01");
    let org = t.org("ТОВ «Великдень»");
    t.ok(
        "norms.versions.set",
        json!({"code": "martial_law", "validFrom": "2026-01-01", "value": "0", "status": "ENACTED"}),
    );
    let emp = veteran(&mut t, org, "Святковий С.", "20000");
    let months = monthly("2025-04", "2026-03");
    let hist: Vec<(&str, &str, &str, i64)> = months
        .iter()
        .map(|p| (p.as_str(), "salary", "20000", 0))
        .collect();
    history(&mut t, org, "2026-04-01", emp, &hist);
    let v = t.save_doc(
        t.doc_json(
            "hr.vacation",
            org,
            "2026-04-01",
            json!({"employee": emp, "startDate": "2026-04-06", "endDate": "2026-04-19"}),
            json!({}),
        ),
        true,
    );
    // 14 calendar days − Easter (12 April) = 13
    assert_eq!(v["header"]["days"], 13);
    // Base 01.04.2025–31.03.2026: 365 days − holidays observed in peacetime (01.01.2026,
    // 08.03.2026) = 363; 240 000 / 363 = 661.157… (661.16 in the document); 240 000 / 363 × 13 =
    // 8 595.041… → 8 595.04 (rounding the average first would give 661.16 × 13 = 8 595.08)
    assert_eq!(v["header"]["avgDaily"], "661.16");
    assert_eq!(v["header"]["amount"], "8595.04");
    assert_eq!(sum_kind(&t, &v, emp, "vacation"), a("8595.04"));
    let doc = calculate(&mut t, org, "2026-04");
    assert!(rows(&doc, emp, Some(kind(&t, "vacation"))).is_empty());
    assert_eq!(taxes(&doc, emp)["otherAccrued"], "8595.04");
    // April norm 21 (Easter Monday off); vacation working days 6–10, 14–17 = 9 → 12 worked;
    // 20 000 × 12 / 21 = 11 428.571… → 11 428.57
    assert_eq!(sum_kind(&t, &doc, emp, "salary"), a("11428.57"));
}

#[test]
fn vacation_without_earnings_is_paid_from_salary() {
    let mut t = app();
    let org = t.org("ТОВ «Новачок»");
    let emp = employee(
        &mut t,
        org,
        "Новенький Н.",
        "20000",
        json!({"hireDate": "2026-03-02"}),
    );
    let v = t.save_doc(
        t.doc_json(
            "hr.vacation",
            org,
            "2026-03-20",
            json!({"employee": emp, "startDate": "2026-03-23", "endDate": "2026-03-27"}),
            json!({}),
        ),
        true,
    );
    // No base period: 20 000 × 12 / 365 (01.03.2025–28.02.2026) = 657.534… (657.53 in the
    // document); × 5 = 3 287.671… → 3 287.67 (rounding the average first would give 657.53 × 5 =
    // 3 287.65)
    assert_eq!(v["header"]["avgDaily"], "657.53");
    assert_eq!(v["header"]["amount"], "3287.67");
    assert!(
        v["header"]["calculation"]
            .as_str()
            .unwrap()
            .contains("розраховано з окладу")
    );
}

#[test]
fn sick_leave_employer_and_pfu_parts() {
    let mut t = app();
    let org = t.org("ТОВ «Лікарняні»");
    let emp = veteran(&mut t, org, "Хворенко Х.", "20000");
    let months = monthly("2025-03", "2026-02");
    let hist: Vec<(&str, &str, &str, i64)> = months
        .iter()
        .map(|p| (p.as_str(), "salary", "20000", 0))
        .collect();
    history(&mut t, org, "2026-03-01", emp, &hist);
    let sick = t.save_doc(
        t.doc_json(
            "payroll.sick_leave",
            org,
            "2026-03-12",
            json!({"employee": emp, "startDate": "2026-03-02", "endDate": "2026-03-11", "certificate": "ЕЛН-1"}),
            json!({}),
        ),
        true,
    );
    // Order 1266: 240 000 / 365 = 657.53 (shown); the payment is computed from the unrounded daily
    // average: employer 5 days = 240 000 / 365 × 5 = 3 287.67; PFU 5 days = 3 287.67
    assert_eq!(sick["header"]["avgDaily"], "657.53");
    assert_eq!(sick["header"]["employerDays"], 5);
    assert_eq!(sick["header"]["pfuDays"], 5);
    assert_eq!(sick["header"]["employerAmount"], "3287.67");
    assert_eq!(sick["header"]["pfuAmount"], "3287.67");
    assert_eq!(sick["header"]["percent"], "100");
    // The sick leave itself has no entries: the month's payroll accrues both parts (from the 6th
    // day the employer assigns and pays the benefit at the expense of the Pension Fund, ч. 1 і 3
    // ст. 22, ст. 26 Закону № 1105-XIV).
    assert!(t.entries(doc_id(&sick)).is_empty());
    let doc = calculate_post(&mut t, org, "2026-03");
    assert_eq!(sum_kind(&t, &doc, emp, "sick_employer"), a("3287.67"));
    assert_eq!(sum_kind(&t, &doc, emp, "sick_pfu"), a("3287.67"));
    // salary: 22 − 8 sick working days = 14 → 12 727.27
    assert_eq!(sum_kind(&t, &doc, emp, "salary"), a("12727.27"));
    let tx = taxes(&doc, emp);
    // Income 19 302.61: PDFO 3 474.47, ВЗ 965.13; ESV 4 246.57 on both parts, at the employer's
    // expense (абз. 2 п. 1 ч. 1 ст. 7 Закону № 2464-VI)
    assert_eq!(tx["accrued"], "19302.61");
    assert_eq!(tx["pdfo"], "3474.47");
    assert_eq!(tx["militaryLevy"], "965.13");
    assert_eq!(tx["esv"], "4246.57");
    let id = doc_id(&doc);
    // Withholdings split by income on 661 (12 727.27) and 663 (6 575.34): PDFO 2 290.91 / 1 183.56,
    // ВЗ 636.36 / 328.77.
    assert_eq!(
        sorted_entries(&t, id),
        vec![
            ("378".into(), "663".into(), a("3287.67")),
            ("661".into(), "641".into(), a("2290.91")),
            ("661".into(), "642".into(), a("636.36")),
            ("663".into(), "641".into(), a("1183.56")),
            ("663".into(), "642".into(), a("328.77")),
            ("92".into(), "651".into(), a("4246.57")),
            ("92".into(), "661".into(), a("12727.27")),
            ("92".into(), "663".into(), a("3287.67")),
        ]
    );
    // To pay: 661 = 12 727.27 − 2 290.91 − 636.36 = 9 800.00; 663 = 6 575.34 − 1 183.56 − 328.77 =
    // 5 063.01; 378 holds the receivable from the Fund until it finances the claim
    assert_eq!(t.net(org, "661", "2026-03-31"), a("-9800.00"));
    assert_eq!(t.net(org, "663", "2026-03-31"), a("-5063.01"));
    assert_eq!(t.net(org, "378", "2026-03-31"), a("3287.67"));
}

#[test]
fn sick_leave_daily_cap_and_tenure_percent() {
    let mut t = app();
    let org = t.org("ТОВ «Обмеження»");
    let emp = employee(
        &mut t,
        org,
        "Високий В.",
        "200000",
        json!({"hireDate": "2025-01-01", "sickPayPercent": "70"}),
    );
    let mut hist = Vec::new();
    let months = monthly("2025-03", "2026-02");
    for p in &months {
        let excluded = match p.as_str() {
            "2025-06" => 30,
            "2025-07" | "2025-08" => 31,
            "2025-09" => 8,
            _ => 0,
        };
        hist.push((p.as_str(), "salary", "200000", excluded));
    }
    history(&mut t, org, "2026-03-01", emp, &hist);
    let sick = t.save_doc(
        t.doc_json(
            "payroll.sick_leave",
            org,
            "2026-03-09",
            json!({"employee": emp, "startDate": "2026-03-02", "endDate": "2026-03-08"}),
            json!({}),
        ),
        true,
    );
    // Each month's earnings are limited by the maximum ESV base: 10 × 160 000 (2025) + 2 × 172 940
    // (2026) = 1 945 880; days 365 − 100 = 265 → 7 342.94 exceeds the cap, the maximum base of
    // February 2026 (the last month of the base period): 172 940 / 30.44 = 5 681.3403… → 5 681.34
    assert_eq!(sick["header"]["avgDaily"], "5681.34");
    let calc = sick["header"]["calculation"].as_str().unwrap();
    assert!(
        calc.contains("обмежено: максимальна база ЄСВ за лютий 2026 / 30,44"),
        "{calc}"
    );
    // 70%: employer 5 × 5 681.34 × 0.7 = 19 884.69; PFU 2 days = 7 953.876 → 7 953.88
    assert_eq!(sick["header"]["percent"], "70");
    assert_eq!(sick["header"]["employerAmount"], "19884.69");
    assert_eq!(sick["header"]["pfuAmount"], "7953.88");
    let doc = calculate(&mut t, org, "2026-03");
    assert_eq!(sum_kind(&t, &doc, emp, "sick_employer"), a("19884.69"));
    // The part at the expense of the Pension Fund is accrued by the employer too.
    assert_eq!(sum_kind(&t, &doc, emp, "sick_pfu"), a("7953.88"));
}

#[test]
fn sick_cap_in_january_uses_the_maximum_base_of_december() {
    let mut t = app_on("2026-01-20");
    let org = t.org("ТОВ «Січень»");
    let emp = veteran(&mut t, org, "Січневий С.", "200000");
    let months = monthly("2025-01", "2025-12");
    let hist: Vec<(&str, &str, &str, i64)> = months
        .iter()
        .map(|p| (p.as_str(), "salary", "200000", 0))
        .collect();
    history(&mut t, org, "2026-01-01", emp, &hist);
    let sick = t.save_doc(
        t.doc_json(
            "payroll.sick_leave",
            org,
            "2026-01-12",
            json!({"employee": emp, "startDate": "2026-01-05", "endDate": "2026-01-09", "percent": "100"}),
            json!({}),
        ),
        true,
    );
    // Earnings 12 × 160 000 (each month limited by the 2025 maximum base) = 1 920 000 / 365 =
    // 5 260.27 > cap of December 2025: 20 × 8 000 = 160 000 / 30.44 = 5 256.2418… → 5 256.24 (not
    // the January 2026 base 172 940, which would give 5 681.34).
    assert_eq!(sick["header"]["avgDaily"], "5256.24");
    // 5 days at the employer's expense from the unrounded cap: 160 000 / 30.44 × 5
    // = 26 281.208… → 26 281.21
    assert_eq!(sick["header"]["employerAmount"], "26281.21");
    assert_eq!(sick["header"]["pfuAmount"], "0.00");
    let calc = sick["header"]["calculation"].as_str().unwrap();
    assert!(calc.contains("за грудень 2025 / 30,44"), "{calc}");
    assert!(calc.contains("до обмеження 5\u{a0}260,27"), "{calc}");
}

/// Newly hired employee with 20 000 a month of initial earnings in `months`.
fn newcomer(t: &mut TestApp, org: Id, hired: &str, months: &[&str], entered: &str) -> Id {
    let emp = employee(t, org, "Новий Н.", "20000", json!({"hireDate": hired}));
    let rows: Vec<(&str, &str, &str, i64)> =
        months.iter().map(|p| (*p, "salary", "20000", 0)).collect();
    history(t, org, entered, emp, &rows);
    emp
}

#[test]
fn sick_cap_for_short_insurance_tenure_from_2026() {
    let mut t = app();
    let org = t.org("ТОВ «Стаж»");
    let emp = newcomer(
        &mut t,
        org,
        "2025-12-01",
        &["2025-12", "2026-01", "2026-02"],
        "2026-03-01",
    );
    let doc = |short: bool| {
        json!({"employee": emp, "startDate": "2026-03-02", "endDate": "2026-03-06",
               "percent": "100", "shortTenure": short})
    };
    // Base 01.12.2025–28.02.2026: 60 000 / 90 days = 666.666… → 666.67.
    let normal = t.ok(
        "doc.recalculate",
        json!({"doc": t.doc_json("payroll.sick_leave", org, "2026-03-09", doc(false), json!({}))}),
    );
    assert_eq!(normal["header"]["avgDaily"], "666.67");
    // Tenure under 6 months: minimum wage 8 647 / 30.44 = 284.0670… → 284.07; unrounded × 5 =
    // 1 420.335… → 1 420.34.
    let sick = t.save_doc(
        t.doc_json(
            "payroll.sick_leave",
            org,
            "2026-03-09",
            doc(true),
            json!({}),
        ),
        true,
    );
    assert_eq!(sick["header"]["avgDaily"], "284.07");
    assert_eq!(sick["header"]["employerAmount"], "1420.34");
    let calc = sick["header"]["calculation"].as_str().unwrap();
    // ч. 4 ст. 12 Закону № 1105-XIV, п. 29 Порядку № 1266: the minimum wage of the month of
    // the insured event (March 2026)
    assert!(
        calc.contains("страховий стаж менше 6 місяців — мінімальна зарплата за березень 2026"),
        "{calc}"
    );
    let payroll = calculate(&mut t, org, "2026-03");
    assert_eq!(sum_kind(&t, &payroll, emp, "sick_employer"), a("1420.34"));
}

/// The cap is in the law from 01.01.2015 (ч. 4 ст. 19 Закону № 1105-XIV until 31.12.2022, п. 1 ч. 4
/// ст. 12 from 01.01.2023), the program applied it from 2026 only.
#[test]
fn short_tenure_cap_applies_before_2026() {
    let mut t = app_on("2025-12-20");
    let org = t.org("ТОВ «Стаж 2025»");
    let emp = newcomer(
        &mut t,
        org,
        "2025-09-01",
        &["2025-09", "2025-10", "2025-11"],
        "2025-12-01",
    );
    let sick = t.ok(
        "doc.recalculate",
        json!({"doc": t.doc_json("payroll.sick_leave", org, "2025-12-12", json!({
            "employee": emp, "startDate": "2025-12-01", "endDate": "2025-12-05",
            "percent": "100", "shortTenure": true}), json!({}))}),
    );
    // min(60 000 / (30 + 31 + 30) = 659.34; the minimum wage of December 2025 8 000 / 30.44 =
    // 262.812…) → 262.81
    assert_eq!(sick["header"]["avgDaily"], "262.81");
}

#[test]
fn sick_leave_across_months_is_accrued_when_closed() {
    let mut t = app();
    let org = t.org("ТОВ «Межа місяців»");
    let emp = veteran(&mut t, org, "Межовий М.", "20000");
    let months = monthly("2025-03", "2026-02");
    let hist: Vec<(&str, &str, &str, i64)> = months
        .iter()
        .map(|p| (p.as_str(), "salary", "20000", 0))
        .collect();
    history(&mut t, org, "2026-03-01", emp, &hist);
    sick_leave(&mut t, org, emp, "2026-03-28", "2026-04-08");
    let march = calculate_post(&mut t, org, "2026-03");
    // The sick leave is not closed in March: no sick pay yet, salary for 20 working days.
    assert!(rows(&march, emp, Some(kind(&t, "sick_employer"))).is_empty());
    assert_eq!(sum_kind(&t, &march, emp, "salary"), a("18181.82"));
    // Incomplete month: ESV 18 181.82 × 22% = 4 000.0004 → 4 000.00.
    assert_eq!(taxes(&march, emp)["esv"], "4000.00");
    let april = calculate_post(&mut t, org, "2026-04");
    let employer = rows(&april, emp, Some(kind(&t, "sick_employer")));
    // Employer days 28.03–01.04 from the unrounded daily average: 4 days in March 240 000 / 365 × 4
    // = 2 630.14 + 1 day in April 657.53.
    assert_eq!(employer.len(), 2);
    assert_eq!(employer[0]["actionPeriod"], "2026-03");
    assert_eq!(employer[0]["amount"], "2630.14");
    assert_eq!(employer[1]["actionPeriod"], "2026-04");
    assert_eq!(employer[1]["amount"], "657.53");
    // PFU 02.04–08.04 (7 days: 240 000 / 365 × 7 = 4 602.74): accrued by the employer at the
    // expense of the Fund
    assert_eq!(sum_kind(&t, &april, emp, "sick_pfu"), a("4602.74"));
    // April salary: 22 − 6 sick working days = 16 → 14 545.45
    assert_eq!(sum_kind(&t, &april, emp, "salary"), a("14545.45"));
    // ESV April: (14 545.45 + 657.53 + 4 602.74) × 22% = 19 805.72 × 0.22 = 4 357.2584 → 4 357.26
    assert_eq!(esv_line(&april, emp, "2026-04")["esv"], "4357.26");
    // ESV March (month of action of the first sick days): (18 181.82 + 2 630.14) × 22%
    // = 4 578.6312 → 4 578.63 − 4 000.00 already charged = 578.63
    let mar = esv_line(&april, emp, "2026-03");
    assert_eq!(mar["base"], "2630.14");
    assert_eq!(mar["totalBase"], "20811.96");
    assert_eq!(mar["esv"], "578.63");
}

#[test]
fn absence_validation() {
    let mut t = app();
    let org = t.org("ТОВ «Перевірки»");
    let emp = employee(
        &mut t,
        org,
        "Пильний П.",
        "20000",
        json!({"hireDate": "2026-03-02"}),
    );
    vacation(&mut t, org, emp, "2026-03-16", "2026-03-20");
    // overlapping sick leave
    let err = t.err(
        "doc.save",
        json!({"doc": t.doc_json("payroll.sick_leave", org, "2026-03-20",
            json!({"employee": emp, "startDate": "2026-03-19", "endDate": "2026-03-25"}), json!({})), "post": true}),
    );
    assert_eq!(err.code, 1001);
    assert!(err.message.contains("перетинається"), "{}", err.message);
    // vacation before hire
    let err = t.err(
        "doc.save",
        json!({"doc": t.doc_json("hr.vacation", org, "2026-02-20",
            json!({"employee": emp, "startDate": "2026-02-23", "endDate": "2026-03-05"}), json!({})), "post": true}),
    );
    assert!(err.message.contains("не працює"), "{}", err.message);
    // end before start
    let err = t.err(
        "doc.save",
        json!({"doc": t.doc_json("hr.vacation", org, "2026-03-01",
            json!({"employee": emp, "startDate": "2026-03-10", "endDate": "2026-03-09"}), json!({})), "post": true}),
    );
    assert_eq!(err.data["messages"][0]["field"], "endDate");
    // Unpaid vacation days are calendar days, no amount.
    let v = t.save_doc(
        t.doc_json(
            "hr.vacation",
            org,
            "2026-03-01",
            json!({"employee": emp, "vacationKind": "UNPAID", "startDate": "2026-03-23", "endDate": "2026-03-29"}),
            json!({}),
        ),
        false,
    );
    assert_eq!(v["header"]["days"], 7);
    assert!(v["header"].get("amount").is_none());
}

#[test]
fn vacation_pay_counts_in_both_averages() {
    let mut t = app();
    let org = t.org("ТОВ «Дві бази»");
    let emp = veteran(&mut t, org, "Дворазовий Д.", "20000");
    let months = monthly("2025-03", "2026-02");
    let mut hist: Vec<(&str, &str, &str, i64)> = months
        .iter()
        .map(|p| (p.as_str(), "salary", "20000", 0))
        .collect();
    hist.push(("2025-12", "vacation", "5000", 0));
    history(&mut t, org, "2026-03-01", emp, &hist);
    let sick = t.save_doc(
        t.doc_json(
            "payroll.sick_leave",
            org,
            "2026-03-04",
            json!({"employee": emp, "startDate": "2026-03-02", "endDate": "2026-03-03"}),
            json!({}),
        ),
        false,
    );
    // Order 1266 includes vacation pay: (240 000 + 5 000) / 365 = 671.232… → 671.23
    assert_eq!(sick["header"]["avgDaily"], "671.23");
    // 2 days, both at the employer's expense: 245 000 / 365 × 2 = 1 342.465… → 1 342.47
    // (from the unrounded daily average)
    assert_eq!(sick["header"]["employerAmount"], "1342.47");
    assert_eq!(sick["header"]["pfuDays"], 0);
    let vac = t.save_doc(
        t.doc_json(
            "hr.vacation",
            org,
            "2026-03-04",
            json!({"employee": emp, "startDate": "2026-03-16", "endDate": "2026-03-20"}),
            json!({}),
        ),
        false,
    );
    // Order 100 includes the pay of the previous vacation too (п. 3 Порядку № 100):
    // (240 000 + 5 000) / 365 = 671.23
    assert_eq!(vac["header"]["avgDaily"], "671.23");
    assert_eq!(vac["header"]["vacationKind"], "ANNUAL");
}
