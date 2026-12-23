//! Retroactive recalculation: the difference is accrued in the current month, with its period of
//! action in the past. An addition goes into the ESV base of the current month (Наказ МФУ № 4 у
//! ред. № 243, Д1 графа 09); a decrease corrects the month of action.

use engine::prelude::*;
use pretty_assertions::assert_eq;

use super::common::*;

fn transfer(t: &mut TestApp, org: Id, emp: Id, date: &str, from: &str, salary: &str) -> Id {
    post_hr(
        t,
        "hr.transfer",
        org,
        date,
        json!({"employee": emp, "effectiveDate": from, "salary": salary, "workRate": "1"}),
    )
}

fn recalc_rows(t: &TestApp, doc: &Value, emp: Id) -> Vec<(String, Amount)> {
    rows(doc, emp, Some(kind(t, "recalc")))
        .iter()
        .map(|r| {
            (
                r["actionPeriod"].as_str().unwrap().to_string(),
                amt(&r["amount"]),
            )
        })
        .collect()
}

#[test]
fn salary_raise_from_january_ordered_in_march() {
    let mut t = app();
    let org = t.org("ТОВ «Ретро»");
    let emp = veteran(&mut t, org, "Ретроспективний Р.", "20000");
    calculate_post(&mut t, org, "2026-01");
    calculate_post(&mut t, org, "2026-02");
    // Order of 10.03.2026: salary 25 000 from 01.01.2026.
    transfer(&mut t, org, emp, "2026-03-10", "2026-01-01", "25000");
    let march = calculate_post(&mut t, org, "2026-03");
    assert_eq!(sum_kind(&t, &march, emp, "salary"), a("25000.00"));
    // January and February: due 25 000, accrued 20 000 → +5 000 each
    assert_eq!(
        recalc_rows(&t, &march, emp),
        vec![
            ("2026-01".to_string(), a("5000.00")),
            ("2026-02".to_string(), a("5000.00"))
        ]
    );
    let note = rows(&march, emp, Some(kind(&t, "recalc")))[0]["note"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(note.contains("січень 2026"), "{note}");
    // ESV: the additions for January and February are wages of March:
    // (25 000 + 5 000 + 5 000) × 22% = 7 700.00, no lines for January and February
    assert_eq!(esv_line(&march, emp, "2026-03")["esv"], "7700.00");
    assert_eq!(esv_line(&march, emp, "2026-03")["totalBase"], "35000.00");
    assert_eq!(march["tables"]["esv"].as_array().map(Vec::len), Some(1));
    let tx = taxes(&march, emp);
    assert_eq!(tx["esv"], "7700.00");
    // PDFO and military levy on all income of March: 35 000 × 18% = 6 300; × 5% = 1 750
    assert_eq!(tx["pdfo"], "6300.00");
    assert_eq!(tx["militaryLevy"], "1750.00");
    // Recalculating March again gives the same differences (the document excludes itself).
    let again = calculate(&mut t, org, "2026-03");
    assert_eq!(recalc_rows(&t, &again, emp), recalc_rows(&t, &march, emp));
    assert_eq!(again["tables"]["esv"], march["tables"]["esv"]);
    // April: nothing left to recalculate
    let april = calculate(&mut t, org, "2026-04");
    assert!(recalc_rows(&t, &april, emp).is_empty());
    // 651 after three months: 4 400 + 4 400 + 7 700 = 16 500
    assert_eq!(t.net(org, "651", "2026-03-31"), a("-16500.00"));
}

#[test]
fn salary_decrease_is_reversed_with_negative_amounts() {
    let mut t = app();
    let org = t.org("ТОВ «Зменшення»");
    let emp = veteran(&mut t, org, "Зменшений З.", "20000");
    calculate_post(&mut t, org, "2026-01");
    calculate_post(&mut t, org, "2026-02");
    transfer(&mut t, org, emp, "2026-03-05", "2026-02-01", "18000");
    let march = calculate_post(&mut t, org, "2026-03");
    assert_eq!(
        recalc_rows(&t, &march, emp),
        vec![("2026-02".to_string(), a("-2000.00"))]
    );
    // ESV February: 18 000 × 22% − 4 400 = −440.00; March 18 000 × 22% = 3 960.00
    assert_eq!(esv_line(&march, emp, "2026-02")["esv"], "-440.00");
    assert_eq!(esv_line(&march, emp, "2026-03")["esv"], "3960.00");
    // Income 18 000 − 2 000 = 16 000: PDFO 2 880.00, ВЗ 800.00.
    let tx = taxes(&march, emp);
    assert_eq!(tx["pdfo"], "2880.00");
    assert_eq!(tx["militaryLevy"], "800.00");
    let id = doc_id(&march);
    let entries = sorted_entries(&t, id);
    assert!(entries.contains(&("92".into(), "661".into(), a("-2000.00"))));
    assert!(entries.contains(&("92".into(), "651".into(), a("-440.00"))));
    // February ESV in the register: 4 400 − 440 = 3 960
    assert_eq!(t.net(org, "651", "2026-03-31"), a("-12320.00"));
}

#[test]
fn retro_raise_absorbed_by_the_minimum_wage_top_up() {
    let mut t = app();
    let org = t.org("ТОВ «Мінімальна»");
    let emp = veteran(&mut t, org, "Мінімальний М.", "7000");
    let jan = calculate_post(&mut t, org, "2026-01");
    // January: 7 000 + top-up 1 647 = 8 647
    assert_eq!(sum_kind(&t, &jan, emp, "min_wage_topup"), a("1647.00"));
    transfer(&mut t, org, emp, "2026-02-10", "2026-01-01", "8000");
    let feb = calculate_post(&mut t, org, "2026-02");
    // January due: 8 000 + top-up 647 = 8 647 = accrued → no recalculation
    assert!(recalc_rows(&t, &feb, emp).is_empty());
    assert_eq!(sum_kind(&t, &feb, emp, "min_wage_topup"), a("647.00"));
    // Raise above the minimum wage: due 9 000 for January and February, accrued 8 647 → +353.
    transfer(&mut t, org, emp, "2026-03-02", "2026-01-01", "9000");
    let march = calculate(&mut t, org, "2026-03");
    assert_eq!(
        recalc_rows(&t, &march, emp),
        vec![
            ("2026-01".to_string(), a("353.00")),
            ("2026-02".to_string(), a("353.00"))
        ]
    );
    // ESV: the additions are wages of March: (9 000 + 353 + 353) × 22% = 2 135.32
    assert_eq!(esv_line(&march, emp, "2026-03")["esv"], "2135.32");
}

#[test]
fn retroactive_hire_accrues_the_missed_salary() {
    let mut t = app();
    let org = t.org("ТОВ «Запізнілий наказ»");
    veteran(&mut t, org, "Старожил С.", "20000");
    let newbie = employee(&mut t, org, "Запізнілий З.", "20000", json!({}));
    calculate_post(&mut t, org, "2026-02");
    post_hr(
        &mut t,
        "hr.hire",
        org,
        "2026-03-05",
        json!({"employee": newbie, "startDate": "2026-02-16", "salary": "20000", "workRate": "1"}),
    );
    let march = calculate(&mut t, org, "2026-03");
    // February 16–27: 10 of 20 working days → 10 000.00
    assert_eq!(
        recalc_rows(&t, &march, newbie),
        vec![("2026-02".to_string(), a("10000.00"))]
    );
    assert_eq!(sum_kind(&t, &march, newbie, "salary"), a("20000.00"));
    // The salary of February accrued in March is a wage of March: (20 000 + 10 000) × 22% =
    // 6 600.00.
    assert_eq!(esv_line(&march, newbie, "2026-03")["esv"], "6600.00");
}

#[test]
fn retro_rows_must_refer_to_the_past() {
    let mut t = app();
    let org = t.org("ТОВ «Ручний перерахунок»");
    let emp = veteran(&mut t, org, "Ручний Р.", "20000");
    let mut doc = calculate(&mut t, org, "2026-03");
    doc["tables"]["accruals"]
        .as_array_mut()
        .unwrap()
        .push(json!({"employee": emp, "kind": kind(&t, "recalc"), "actionPeriod": "2026-03", "amount": "100"}));
    let err = t.err("doc.save", json!({"doc": doc, "post": true}));
    assert_eq!(err.code, 1001);
    assert_eq!(err.data["messages"][0]["field"], "accruals[1].actionPeriod");
}
