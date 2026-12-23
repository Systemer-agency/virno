//! Salary by working days, minimum wage top-up, ESV limits, PSP, on full documents over RPC.

use engine::prelude::*;
use pretty_assertions::assert_eq;

use super::common::*;

#[test]
fn full_month_salary_posts_all_entries() {
    let mut t = app();
    let org = t.org("ТОВ «Зарплата»");
    let emp = veteran(&mut t, org, "Іваненко Іван Іванович", "20000");
    let doc = calculate_post(&mut t, org, "2026-03");
    assert_eq!(doc["status"], "POSTED");
    assert_eq!(doc["number"], "НЗ-000001");
    assert_eq!(doc["date"], "2026-03-31");
    // March 2026 under martial law: 22 weekdays, all worked → 20 000.00
    let salary = rows(&doc, emp, Some(kind(&t, "salary")));
    assert_eq!(salary.len(), 1);
    assert_eq!(salary[0]["days"], 22);
    assert_eq!(salary[0]["normDays"], 22);
    assert_eq!(salary[0]["amount"], "20000.00");
    assert_eq!(salary[0]["actionPeriod"], "2026-03");
    // No top-up: 20 000 > 8 647.
    assert!(rows(&doc, emp, Some(kind(&t, "min_wage_topup"))).is_empty());
    let tx = taxes(&doc, emp);
    // PDFO 20 000 × 18% = 3 600.00; military levy × 5% = 1 000.00; ESV × 22% = 4 400.00
    assert_eq!(tx["pdfo"], "3600.00");
    assert_eq!(tx["militaryLevy"], "1000.00");
    assert_eq!(tx["esv"], "4400.00");
    assert_eq!(tx["psp"], "0.00");
    // To pay 20 000 − 3 600 − 1 000 = 15 400.00.
    assert_eq!(tx["toPay"], "15400.00");
    assert_eq!(doc["totals"]["total"], "20000.00");
    assert_eq!(doc["totals"]["esv"], "4400.00");
    let id = doc_id(&doc);
    assert_eq!(
        t.entry_triples(id),
        vec![
            ("92".into(), "661".into(), a("20000.00")),
            ("92".into(), "651".into(), a("4400.00")),
            ("661".into(), "641".into(), a("3600.00")),
            ("661".into(), "642".into(), a("1000.00")),
        ]
    );
    // subconto: 92 by expense item «Заробітна плата» / «ЄСВ», 661 by employee, 64x/651 by tax
    let entries = t.entries(id);
    let salary_item = t.by_code("expense_item", "salary");
    let esv_item = t.by_code("expense_item", "esv");
    assert_eq!(entries[0].entry.dr_sub[0], Some(salary_item.to_string()));
    assert_eq!(entries[0].entry.cr_sub[0], Some(emp.to_string()));
    assert_eq!(entries[1].entry.dr_sub[0], Some(esv_item.to_string()));
    assert_eq!(
        entries[1].entry.cr_sub[0],
        Some(t.by_code("tax", "esv").to_string())
    );
    assert_eq!(
        entries[2].entry.cr_sub[0],
        Some(t.by_code("tax", "pdfo").to_string())
    );
    assert_eq!(
        entries[3].entry.cr_sub[0],
        Some(t.by_code("tax", "military_levy").to_string())
    );
    // balances: 661 credit 15 400, 651 credit 4 400, 92 debit 24 400
    assert_eq!(t.net(org, "661", "2026-03-31"), a("-15400.00"));
    assert_eq!(t.net(org, "651", "2026-03-31"), a("-4400.00"));
    assert_eq!(t.net(org, "641", "2026-03-31"), a("-3600.00"));
    assert_eq!(t.net(org, "642", "2026-03-31"), a("-1000.00"));
    assert_eq!(t.net(org, "92", "2026-03-31"), a("24400.00"));
    let tb = t.trial_balance(org, "2026-03-01", "2026-03-31");
    assert_eq!(tb.total("closeDr"), tb.total("closeCr"));
}

#[test]
fn hire_in_the_middle_of_the_month() {
    let mut t = app();
    let org = t.org("ТОВ «Новий»");
    let emp = employee(
        &mut t,
        org,
        "Петренко Петро",
        "22000",
        json!({"hireDate": "2026-03-16"}),
    );
    let doc = calculate_post(&mut t, org, "2026-03");
    let r = &rows(&doc, emp, Some(kind(&t, "salary")))[0];
    // Working days 16–31 March: 5 + 5 + 2 = 12 of 22 → 22 000 × 12 / 22 = 12 000.00.
    assert_eq!(r["days"], 12);
    assert_eq!(r["dateFrom"], "2026-03-16");
    assert_eq!(r["amount"], "12000.00");
    // Incomplete month → no minimum base: ESV 12 000 × 22% = 2 640.00.
    let tx = taxes(&doc, emp);
    assert_eq!(tx["esv"], "2640.00");
    assert_eq!(tx["pdfo"], "2160.00");
    assert_eq!(tx["militaryLevy"], "600.00");
    // Top-up by worked time: 8 647 × 12/22 = 4 716.55 < 12 000 → none.
    assert!(rows(&doc, emp, Some(kind(&t, "min_wage_topup"))).is_empty());
}

#[test]
fn salary_change_in_the_middle_of_the_month_splits_rows() {
    let mut t = app();
    let org = t.org("ТОВ «Переведення»");
    let emp = veteran(&mut t, org, "Сидоренко Олена", "20000");
    post_hr(
        &mut t,
        "hr.transfer",
        org,
        "2026-03-16",
        json!({"employee": emp, "effectiveDate": "2026-03-16", "salary": "26400", "workRate": "1"}),
    );
    let doc = calculate(&mut t, org, "2026-03");
    let salary = rows(&doc, emp, Some(kind(&t, "salary")));
    assert_eq!(salary.len(), 2);
    // 2–13 March: 10 working days × 20 000 / 22 = 9 090.909… → 9 090.91
    assert_eq!(salary[0]["days"], 10);
    assert_eq!(salary[0]["amount"], "9090.91");
    // 16–31 March: 12 working days × 26 400 / 22 = 14 400.00
    assert_eq!(salary[1]["days"], 12);
    assert_eq!(salary[1]["base"], "26400.00");
    assert_eq!(salary[1]["amount"], "14400.00");
    // 9 090.91 + 14 400.00 = 23 490.91; PDFO 4 228.3638 → 4 228.36
    assert_eq!(taxes(&doc, emp)["accrued"], "23490.91");
    assert_eq!(taxes(&doc, emp)["pdfo"], "4228.36");
}

#[test]
fn minimum_wage_top_up_full_time_and_with_bonus() {
    let mut t = app();
    let org = t.org("ТОВ «Мінімалка»");
    let emp = veteran(&mut t, org, "Коваль Ганна", "7000");
    let doc = calculate(&mut t, org, "2026-03");
    // 8 647.00 − 7 000.00 = 1 647.00
    assert_eq!(sum_kind(&t, &doc, emp, "min_wage_topup"), a("1647.00"));
    let tx = taxes(&doc, emp);
    assert_eq!(tx["accrued"], "8647.00");
    // 8 647 × 18% = 1 556.46; × 5% = 432.35; ESV × 22% = 1 902.34
    assert_eq!(tx["pdfo"], "1556.46");
    assert_eq!(tx["militaryLevy"], "432.35");
    assert_eq!(tx["esv"], "1902.34");
    // A bonus of 500 is compared with the minimum wage: top-up 8 647 − 7 500 = 1 147.00.
    let mut doc = doc;
    let bonus = json!({"employee": emp, "kind": kind(&t, "bonus"), "amount": "500"});
    doc["tables"]["accruals"]
        .as_array_mut()
        .unwrap()
        .push(bonus);
    let doc = t.ok("doc.recalculate", json!({"doc": doc}));
    assert_eq!(sum_kind(&t, &doc, emp, "min_wage_topup"), a("1147.00"));
    assert_eq!(taxes(&doc, emp)["accrued"], "8647.00");
    // The payroll calculates the indexation (Порядок № 1078), and only with a base month: an
    // indexation row entered by hand is rebuilt, and without a base month it disappears.
    let mut doc = doc;
    let idx = json!({"employee": emp, "kind": kind(&t, "indexation"), "amount": "100"});
    doc["tables"]["accruals"].as_array_mut().unwrap().push(idx);
    let doc = t.save_doc(doc, true);
    assert_eq!(sum_kind(&t, &doc, emp, "indexation"), Amount::ZERO);
    assert_eq!(sum_kind(&t, &doc, emp, "min_wage_topup"), a("1147.00"));
    assert_eq!(taxes(&doc, emp)["accrued"], "8647.00");
    // Recalculation keeps the manual rows and rebuilds the generated ones.
    let again = calculate(&mut t, org, "2026-03");
    assert_eq!(again["id"], doc["id"]);
    assert_eq!(sum_kind(&t, &again, emp, "bonus"), a("500.00"));
    assert_eq!(sum_kind(&t, &again, emp, "min_wage_topup"), a("1147.00"));
    assert_eq!(rows(&again, emp, None).len(), 3);
}

#[test]
fn part_time_minimum_wage_top_up_minimum_esv_and_psp() {
    let mut t = app();
    let org = t.org("ТОВ «Пів ставки»");
    let emp = employee(
        &mut t,
        org,
        "Мельник Оксана",
        "8000",
        json!({"hireDate": "2025-01-01", "workRate": "0.5", "psp": true}),
    );
    let doc = calculate_post(&mut t, org, "2026-03");
    // Salary 8 000 × 0.5 = 4 000.00; top-up 8 647 × 0.5 − 4 000 = 323.50.
    assert_eq!(sum_kind(&t, &doc, emp, "salary"), a("4000.00"));
    assert_eq!(sum_kind(&t, &doc, emp, "min_wage_topup"), a("323.50"));
    let tx = taxes(&doc, emp);
    assert_eq!(tx["accrued"], "4323.50");
    // Income 4 323.50 ≤ 4 660 → PSP 1 664.00; PDFO (4 323.50 − 1 664) × 18% = 478.71.
    assert_eq!(tx["psp"], "1664.00");
    assert_eq!(tx["pdfo"], "478.71");
    // Military levy on the full income: 4 323.50 × 5% = 216.175 → 216.18.
    assert_eq!(tx["militaryLevy"], "216.18");
    // Full month, base below the minimum wage → ESV from 8 647: 1 902.34.
    assert_eq!(tx["esv"], "1902.34");
    let line = esv_line(&doc, emp, "2026-03");
    assert_eq!(line["base"], "4323.50");
    assert_eq!(line["totalBase"], "8647.00");
    assert_eq!(
        line["note"],
        "Застосовано мінімальну базу (мінімальна зарплата)"
    );
    // To pay 4 323.50 − 478.71 − 216.18 = 3 628.61.
    assert_eq!(tx["toPay"], "3628.61");
    assert_eq!(t.net(org, "651", "2026-03-31"), a("-1902.34"));
}

#[test]
fn psp_limit_boundary() {
    let mut t = app();
    let org = t.org("ТОВ «ПСП»");
    // 9 000 × 0.5 = 4 500.00 ≤ 4 660 → PSP; 9 400 × 0.5 = 4 700.00 > 4 660 → no PSP
    let low = employee(
        &mut t,
        org,
        "Андрієнко А.",
        "9000",
        json!({"hireDate": "2025-01-01", "workRate": "0.5", "psp": true}),
    );
    let high = employee(
        &mut t,
        org,
        "Борисенко Б.",
        "9400",
        json!({"hireDate": "2025-01-01", "workRate": "0.5", "psp": true}),
    );
    let no_app = employee(
        &mut t,
        org,
        "Василенко В.",
        "9000",
        json!({"hireDate": "2025-01-01", "workRate": "0.5", "psp": false}),
    );
    let doc = calculate(&mut t, org, "2026-03");
    // (4 500 − 1 664) × 18% = 510.48
    assert_eq!(taxes(&doc, low)["psp"], "1664.00");
    assert_eq!(taxes(&doc, low)["pdfo"], "510.48");
    // 4 700 × 18% = 846.00
    assert_eq!(taxes(&doc, high)["psp"], "0.00");
    assert_eq!(taxes(&doc, high)["pdfo"], "846.00");
    // Without the application: 4 500 × 18% = 810.00.
    assert_eq!(taxes(&doc, no_app)["pdfo"], "810.00");
    // 4 500.00 is above half of the minimum wage (4 323.50): no top-up
    assert!(rows(&doc, low, Some(kind(&t, "min_wage_topup"))).is_empty());
}

#[test]
fn maximum_esv_base_and_disabled_rate() {
    let mut t = app();
    let org = t.org("ТОВ «Великі оклади»");
    let rich = veteran(&mut t, org, "Директор Д.", "200000");
    let disabled = employee(
        &mut t,
        org,
        "Інваліденко І.",
        "20000",
        json!({"hireDate": "2025-01-01", "disabled": true}),
    );
    let doc = calculate_post(&mut t, org, "2026-03");
    // Max base 20 × 8 647 = 172 940; ESV 172 940 × 22% = 38 046.80.
    let tx = taxes(&doc, rich);
    assert_eq!(tx["esv"], "38046.80");
    assert_eq!(esv_line(&doc, rich, "2026-03")["totalBase"], "172940.00");
    // PDFO and military levy are not limited: 36 000.00 and 10 000.00
    assert_eq!(tx["pdfo"], "36000.00");
    assert_eq!(tx["militaryLevy"], "10000.00");
    // disabled: 20 000 × 8.41% = 1 682.00
    assert_eq!(taxes(&doc, disabled)["esv"], "1682.00");
    assert_eq!(esv_line(&doc, disabled, "2026-03")["ratePercent"], "8.41");
    // 651 = 38 046.80 + 1 682.00 = 39 728.80
    assert_eq!(t.net(org, "651", "2026-03-31"), a("-39728.80"));
}

#[test]
fn expense_account_of_the_employee_is_used() {
    let mut t = app();
    let org = t.org("ТОВ «Цех»");
    let worker = employee(
        &mut t,
        org,
        "Робітник Р.",
        "15000",
        json!({"hireDate": "2025-01-01", "expense": {"account": "23"}}),
    );
    let seller = employee(
        &mut t,
        org,
        "Продавець П.",
        "12000",
        json!({"hireDate": "2025-01-01", "expense": {"account": "93"}}),
    );
    let doc = calculate_post(&mut t, org, "2026-03");
    let _ = (worker, seller);
    // 23: 15 000 + ESV 3 300 = 18 300; 93: 12 000 + 2 640 = 14 640
    assert_eq!(t.net(org, "23", "2026-03-31"), a("18300.00"));
    assert_eq!(t.net(org, "93", "2026-03-31"), a("14640.00"));
    assert_eq!(t.net(org, "92", "2026-03-31"), Amount::ZERO);
    assert_eq!(doc["totals"]["accrued"], "27000.00");
}

#[test]
fn unpaid_leave_reduces_salary_and_keeps_the_esv_minimum() {
    let mut t = app();
    let org = t.org("ТОВ «Без збереження»");
    let emp = employee(
        &mut t,
        org,
        "Гнатюк Г.",
        "8000",
        json!({"hireDate": "2025-01-01"}),
    );
    post_hr(
        &mut t,
        "hr.vacation",
        org,
        "2026-03-02",
        json!({"employee": emp, "vacationKind": "UNPAID", "startDate": "2026-03-02", "endDate": "2026-03-06"}),
    );
    let doc = calculate(&mut t, org, "2026-03");
    // 22 − 5 = 17 working days: 8 000 × 17 / 22 = 6 181.818… → 6 181.82
    assert_eq!(sum_kind(&t, &doc, emp, "salary"), a("6181.82"));
    // Top-up for worked time: 8 647 × 17/22 = 6 681.77 − 6 181.82 = 499.95.
    assert_eq!(sum_kind(&t, &doc, emp, "min_wage_topup"), a("499.95"));
    // Unpaid leave does not end the employment, so the month is full for the ESV minimum
    // (Інструкція № 449, розд. III п. 2 пп. 6): 8 647 × 22 % = 1 902.34.
    assert_eq!(taxes(&doc, emp)["esv"], "1902.34");
    // No vacation pay for unpaid leave.
    assert!(rows(&doc, emp, Some(kind(&t, "vacation"))).is_empty());
}

#[test]
fn peacetime_calendar_excludes_holidays() {
    let mut t = app();
    let org = t.org("ТОВ «Мирний час»");
    t.ok(
        "norms.versions.set",
        json!({"code": "martial_law", "validFrom": "2026-01-01", "value": "0", "status": "ENACTED"}),
    );
    let emp = employee(
        &mut t,
        org,
        "Мирний М.",
        "21000",
        json!({"hireDate": "2026-03-16"}),
    );
    let full = veteran(&mut t, org, "Повний П.", "21000");
    let doc = calculate(&mut t, org, "2026-03");
    // Peacetime March 2026: 22 weekdays − Monday 9 March (8 March is Sunday) = 21.
    let r = &rows(&doc, emp, Some(kind(&t, "salary")))[0];
    assert_eq!(r["normDays"], 21);
    // 16–31 March has no holidays: 12 days → 21 000 × 12 / 21 = 12 000.00
    assert_eq!(r["amount"], "12000.00");
    assert_eq!(sum_kind(&t, &doc, full, "salary"), a("21000.00"));
    // Under martial law the same hire gives 21 000 × 12 / 22 = 11 454.545… → 11 454.55.
    t.ok(
        "norms.versions.set",
        json!({"code": "martial_law", "validFrom": "2026-01-01", "value": "1", "status": "ENACTED"}),
    );
    let doc = calculate(&mut t, org, "2026-03");
    assert_eq!(sum_kind(&t, &doc, emp, "salary"), a("11454.55"));
}

#[test]
fn dismissed_employee_gets_compensation_and_nothing_after() {
    let mut t = app();
    let org = t.org("ТОВ «Звільнення»");
    let emp = employee(
        &mut t,
        org,
        "Звільненко З.",
        "20000",
        json!({"hireDate": "2025-03-01"}),
    );
    let months = monthly("2025-03", "2026-02");
    let rows_hist: Vec<(&str, &str, &str, i64)> = months
        .iter()
        .map(|p| (p.as_str(), "salary", "20000", 0))
        .collect();
    history(&mut t, org, "2026-03-01", emp, &rows_hist);
    let dismissal = t.save_doc(
        t.doc_json(
            "hr.dismissal",
            org,
            "2026-03-20",
            json!({"employee": emp, "dismissalDate": "2026-03-20", "unusedVacationDays": 10}),
            json!({}),
        ),
        true,
    );
    // Order 100: 12 × 20 000 = 240 000 / 365 days = 657.534… (657.53 in the document); × 10 =
    // 6 575.342… → 6 575.34 (rounding the average first would give 657.53 × 10 = 6 575.30)
    assert_eq!(dismissal["header"]["avgDaily"], "657.53");
    assert_eq!(dismissal["header"]["compensation"], "6575.34");
    // The dismissal document accrues the compensation itself (paid on the day of dismissal): ПДФО
    // 6 575.34 × 18% = 1 183.5612 → 1 183.56; ВЗ × 5% = 328.767 → 328.77; to pay 6 575.34 −
    // 1 183.56 − 328.77 = 5 063.01
    assert_eq!(
        sum_kind(&t, &dismissal, emp, "vacation_compensation"),
        a("6575.34")
    );
    let comp = &rows(&dismissal, emp, Some(kind(&t, "vacation_compensation")))[0];
    assert_eq!(comp["actionPeriod"], "2026-03");
    assert_eq!(dismissal["header"]["pdfo"], "1183.56");
    assert_eq!(dismissal["header"]["militaryLevy"], "328.77");
    assert_eq!(dismissal["header"]["toPay"], "5063.01");
    assert_eq!(
        sorted_entries(&t, doc_id(&dismissal)),
        vec![
            ("661".into(), "641".into(), a("1183.56")),
            ("661".into(), "642".into(), a("328.77")),
            ("92".into(), "661".into(), a("6575.34")),
        ]
    );
    let doc = calculate_post(&mut t, org, "2026-03");
    // 2–20 March: 15 working days → 20 000 × 15 / 22 = 13 636.363… → 13 636.36
    assert_eq!(sum_kind(&t, &doc, emp, "salary"), a("13636.36"));
    assert!(rows(&doc, emp, Some(kind(&t, "vacation_compensation"))).is_empty());
    // Month's income 20 211.70: ПДФО 3 638.106 → 3 638.11 − 1 183.56 = 2 454.55; ВЗ 1 010.585 →
    // 1 010.59 − 328.77 = 681.82.
    let tx = taxes(&doc, emp);
    assert_eq!(tx["otherAccrued"], "6575.34");
    assert_eq!(tx["pdfo"], "2454.55");
    assert_eq!(tx["militaryLevy"], "681.82");
    // Incomplete month: ESV (13 636.36 + 6 575.34) × 22% = 20 211.70 × 0.22 = 4 446.574 → 4 446.57.
    assert_eq!(tx["esv"], "4446.57");
    // The final settlement: 5 063.01 + (13 636.36 − 2 454.55 − 681.82 = 10 499.99) = 15 563.00.
    assert_eq!(t.net(org, "661", "2026-03-31"), a("-15563.00"));
    // April: not employed, nothing to calculate
    let err = t.err("payroll.preview", json!({"org": org, "period": "2026-04"}));
    assert_eq!(err.code, 1006);
    assert!(err.message.contains("квітень 2026"), "{}", err.message);
}
