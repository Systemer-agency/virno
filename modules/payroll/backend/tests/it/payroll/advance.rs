//! Separate accrual documents before the monthly payroll: the first half of the month
//! (`payroll.salary_advance`), vacation pay paid before the vacation, and how the monthly payroll takes
//! them into the month's PSP, PDFO, military levy and ESV.

use engine::prelude::*;
use pretty_assertions::assert_eq;
use proptest::prelude::*;

use super::common::*;

fn run_check(t: &mut TestApp, org: Id, period: &str) -> StepOutcome {
    let p: Period = period.parse().unwrap();
    t.write(|ctx| {
        let steps = ctx.app().closing_steps().to_vec();
        let step = steps.iter().find(|s| s.code() == "payroll.check").unwrap();
        engine::testing::run_closing_step(ctx, step.as_ref(), &org, p)
    })
}

fn first_half(t: &mut TestApp, org: Id, period: &str, post: bool) -> Value {
    t.ok(
        "payroll.calculate",
        json!({"org": org, "period": period, "firstHalf": true, "post": post}),
    )
}

fn pay_based_on(t: &mut TestApp, src: &Value, date: &str, bank: Id) -> Value {
    let mut pay = t.ok(
        "doc.new",
        json!({"type": "payroll.salary_payment", "org": src["org"], "basedOn": src["id"]}),
    );
    pay["date"] = json!(date);
    pay["header"]["bankAccount"] = json!(bank);
    t.save_doc(pay, true)
}

#[test]
fn first_half_is_accrued_taxed_and_offset_at_the_month_end() {
    let mut t = app();
    let org = t.org("ТОВ «Аванс»");
    let a_emp = veteran(&mut t, org, "Авансовий А.", "22000");
    // Part-time 0.5 of 9 000 with the PSP application: 4 500 a month ≤ 4 660.
    let b_emp = employee(
        &mut t,
        org,
        "Пільговий Б.",
        "9000",
        json!({"hireDate": "2025-01-01", "workRate": "0.5", "psp": true}),
    );
    let bank = funded_bank_account(&mut t, org, "100000");
    let adv = first_half(&mut t, org, "2026-03", true);
    assert_eq!(adv["type"], "payroll.salary_advance");
    assert_eq!(adv["number"], "НПМ-000001");
    assert_eq!(adv["date"], "2026-03-15");
    // 1–15 March 2026: working days 2–6 and 9–13 = 10 of the month's 22
    // A: 22 000 × 10 / 22 = 10 000.00; ПДФО 1 800.00, ВЗ 500.00, to pay 7 700.00
    // B: 9 000 × 0.5 × 10 / 22 = 2 045.4545… → 2 045.45; no PSP at the first half:
    //    ПДФО 368.181 → 368.18, ВЗ 102.2725 → 102.27, to pay 1 575.00
    let a_rows = rows(&adv, a_emp, Some(kind(&t, "salary")));
    assert_eq!(a_rows.len(), 1);
    assert_eq!(
        (a_rows[0]["days"].clone(), a_rows[0]["normDays"].clone()),
        (json!(10), json!(22))
    );
    assert_eq!(a_rows[0]["dateTo"], "2026-03-15");
    assert_eq!(a_rows[0]["amount"], "10000.00");
    assert_eq!(sum_kind(&t, &adv, b_emp, "salary"), a("2045.45"));
    let ta = taxes(&adv, a_emp);
    assert_eq!(
        (
            ta["pdfo"].clone(),
            ta["militaryLevy"].clone(),
            ta["toPay"].clone()
        ),
        (json!("1800.00"), json!("500.00"), json!("7700.00"))
    );
    let tb = taxes(&adv, b_emp);
    assert_eq!(
        (
            tb["pdfo"].clone(),
            tb["militaryLevy"].clone(),
            tb["toPay"].clone()
        ),
        (json!("368.18"), json!("102.27"), json!("1575.00"))
    );
    assert_eq!(
        sorted_entries(&t, doc_id(&adv)),
        vec![
            ("661".into(), "641".into(), a("368.18")),
            ("661".into(), "641".into(), a("1800.00")),
            ("661".into(), "642".into(), a("102.27")),
            ("661".into(), "642".into(), a("500.00")),
            ("92".into(), "661".into(), a("2045.45")),
            ("92".into(), "661".into(), a("10000.00")),
        ]
    );
    // Paid on the 20th with the taxes of the first half.
    let pay = pay_based_on(&mut t, &adv, "2026-03-20", bank);
    assert_eq!(pay["header"]["period"], "2026-03");
    assert_eq!(pay["totals"]["total"], "9275.00");
    assert_eq!(t.net(org, "661", "2026-03-20"), Amount::ZERO);

    let month = calculate_post(&mut t, org, "2026-03");
    // The whole month's salary and the offset of the first half.
    assert_eq!(sum_kind(&t, &month, a_emp, "salary"), a("22000.00"));
    assert_eq!(
        sum_kind(&t, &month, a_emp, "advance_offset"),
        a("-10000.00")
    );
    let off = &rows(&month, a_emp, Some(kind(&t, "advance_offset")))[0];
    assert_eq!(off["sourceDoc"], adv["id"]);
    assert_eq!(off["days"], 10);
    assert_eq!(sum_kind(&t, &month, b_emp, "advance_offset"), a("-2045.45"));
    // A: month 22 000: ПДФО 3 960 − 1 800 = 2 160.00; ВЗ 1 100 − 500 = 600.00;
    //    to pay (22 000 − 10 000) − 2 160 − 600 = 9 240.00; ЄСВ 22 000 × 22% = 4 840.00
    let ma = taxes(&month, a_emp);
    assert_eq!(ma["accrued"], "12000.00");
    assert_eq!(ma["otherAccrued"], "10000.00");
    assert_eq!(ma["pdfo"], "2160.00");
    assert_eq!(ma["militaryLevy"], "600.00");
    assert_eq!(ma["toPay"], "9240.00");
    assert_eq!(ma["esv"], "4840.00");
    // B: month 4 500 ≤ 4 660 → PSP 1 664: ПДФО (4 500 − 1 664) × 18% = 510.48 − 368.18 = 142.30;
    //    ВЗ 225.00 − 102.27 = 122.73; to pay 2 454.55 − 142.30 − 122.73 = 2 189.52;
    //    ЄСВ from the minimum base 8 647 × 22% = 1 902.34
    let mb = taxes(&month, b_emp);
    assert_eq!(mb["psp"], "1664.00");
    assert_eq!(mb["pdfo"], "142.30");
    assert_eq!(mb["militaryLevy"], "122.73");
    assert_eq!(mb["toPay"], "2189.52");
    assert_eq!(mb["esv"], "1902.34");
    // No minimum wage top-up for B: 8 647 × 0.5 = 4 323.50 < 4 500.
    assert!(rows(&month, b_emp, Some(kind(&t, "min_wage_topup"))).is_empty());
    // The offset is a negative accrual entry.
    let entries = sorted_entries(&t, doc_id(&month));
    assert!(entries.contains(&("92".into(), "661".into(), a("-10000.00"))));
    assert!(entries.contains(&("92".into(), "661".into(), a("-2045.45"))));
    // The month's taxes on 641/642 match the month's income: 3 960 + 510.48 = 4 470.48; 1 100 + 225
    // = 1 325.00.
    assert_eq!(t.net(org, "641", "2026-03-31"), a("-4470.48"));
    assert_eq!(t.net(org, "642", "2026-03-31"), a("-1325.00"));
    // expenses: salary 22 000 + 4 500 = 26 500 accrued once
    let (dr, _) = t
        .read(|ctx| {
            ctx.account_turnovers(
                &org,
                &AccountQuery::new("92"),
                engine::testing::date("2026-03-01"),
                engine::testing::date("2026-03-31"),
            )
        })
        .iter()
        .fold((Amount::ZERO, Amount::ZERO), |acc, r| {
            (acc.0 + r.dr, acc.1 + r.cr)
        });
    // 26 500 + ЄСВ 4 840 + 1 902.34 = 33 242.34
    assert_eq!(dr, a("33242.34"));
    // Owed at the month end: 9 240.00 + 2 189.52 = 11 429.52.
    assert_eq!(t.net(org, "661", "2026-03-31"), a("-11429.52"));
    // The second payment based on the payroll pays the rest.
    let pay2 = pay_based_on(&mut t, &month, "2026-04-03", bank);
    assert_eq!(pay2["totals"]["total"], "11429.52");
    // The accrued salary is complete: nothing to recalculate.
    let out = run_check(&mut t, org, "2026-03");
    // The test transfers no PDFO / military levy: the payouts of the month get the warning
    // `payroll.payout_taxes_paid` (пп. 168.1.2 ПКУ), the rest is complete.
    let codes: Vec<&str> = out
        .diagnostics
        .iter()
        .map(|d| d.code())
        .filter(|c| *c != "payroll.payout_taxes_paid")
        .collect();
    assert_eq!(
        codes,
        vec!["payroll.payroll_summary"],
        "{:?}",
        out.diagnostics
    );
    // The summary counts the first half: accrued 26 500, ПДФО 4 470.48, ВЗ 1 325.00.
    let summary = &out.diagnostics[0].message;
    assert!(summary.contains("Нараховано 26\u{a0}500,00"), "{summary}");
    assert!(summary.contains("ПДФО 4\u{a0}470,48"), "{summary}");
    // The payslip shows both documents and balances.
    let slip = t.report(
        "payroll.payslip",
        json!({"org": org, "period": "2026-03", "employee": a_emp}),
    );
    // Accrued 10 000 + 22 000 − 10 000 = 22 000; withheld 1 800 + 500 + 2 160 + 600 = 5 060; paid
    // 7 700 within March; closing 22 000 − 5 060 − 7 700 = 9 240.
    assert_eq!(slip.totals.get_amount("accrued").unwrap(), a("22000.00"));
    assert_eq!(slip.totals.get_amount("withheld").unwrap(), a("5060.00"));
    assert_eq!(slip.totals.get_amount("paid").unwrap(), a("7700.00"));
    assert_eq!(slip.totals.get_amount("closing").unwrap(), a("9240.00"));
    // J0500111: the month's taxes once
    let tax = t.report(
        "payroll.tax_report",
        json!({"org": org, "from": "2026-03-01", "to": "2026-03-31"}),
    );
    assert_eq!(tax.total("income"), a("26500.00"));
    assert_eq!(tax.total("pdfo"), a("4470.48"));
    assert_eq!(tax.total("militaryLevy"), a("1325.00"));
    assert_eq!(tax.total("psp"), a("1664.00"));
    // 4 840 + 1 902.34
    assert_eq!(tax.total("esv"), a("6742.34"));
}

#[test]
fn first_half_validation_and_recalculation() {
    let mut t = app();
    let org = t.org("ТОВ «Перевірки авансу»");
    let emp = veteran(&mut t, org, "Перевірений П.", "22000");
    // A draft is reused by the next calculation.
    let draft = t.ok(
        "payroll.calculate",
        json!({"org": org, "period": "2026-03", "firstHalf": true}),
    );
    assert_eq!(draft["status"], "DRAFT");
    // A bonus paid with the first half is kept on recalculation.
    let mut d = draft.clone();
    d["tables"]["accruals"]
        .as_array_mut()
        .unwrap()
        .push(json!({"employee": emp, "kind": kind(&t, "bonus"), "amount": "1000"}));
    t.save_doc(d, false);
    let again = first_half(&mut t, org, "2026-03", true);
    assert_eq!(again["id"], draft["id"]);
    assert_eq!(sum_kind(&t, &again, emp, "bonus"), a("1000.00"));
    // (10 000 + 1 000) × 18% = 1 980.00
    assert_eq!(taxes(&again, emp)["pdfo"], "1980.00");
    // The bonus is not offset at the month end: it remains accrued in the first-half document.
    let month = calculate(&mut t, org, "2026-03");
    assert_eq!(sum_kind(&t, &month, emp, "advance_offset"), a("-10000.00"));
    assert!(rows(&month, emp, Some(kind(&t, "bonus"))).is_empty());
    // Month income 22 000 + 1 000: ПДФО 4 140 − 1 980 = 2 160.00.
    assert_eq!(taxes(&month, emp)["pdfo"], "2160.00");
    // Only salary and manual kinds; positive amounts; one posted document per month.
    let mut bad = t.doc_json(
        "payroll.salary_advance",
        org,
        "2026-03-16",
        json!({"period": "2026-03"}),
        json!({"accruals": [
            {"employee": emp, "kind": kind(&t, "vacation"), "amount": "100"},
            {"employee": emp, "kind": kind(&t, "bonus"), "amount": "-5"}
        ]}),
    );
    let err = t.err("doc.save", json!({"doc": bad.clone(), "post": true}));
    let fields: Vec<&str> = err.data["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["field"].as_str().unwrap())
        .collect();
    assert_eq!(fields, vec!["accruals[0].kind", "accruals[1].amount"]);
    bad["tables"]["accruals"] =
        json!([{"employee": emp, "kind": kind(&t, "bonus"), "amount": "5"}]);
    let err = t.err("doc.save", json!({"doc": bad, "post": true}));
    assert_eq!(err.code, 1006);
    assert!(err.message.contains("уже проведено"), "{}", err.message);
    let outside = t.doc_json(
        "payroll.salary_advance",
        org,
        "2026-04-01",
        json!({"period": "2026-03"}),
        json!({"accruals": [{"employee": emp, "kind": kind(&t, "bonus"), "amount": "5"}]}),
    );
    let err = t.err("doc.save", json!({"doc": outside, "post": true}));
    assert_eq!(err.data["messages"][0]["field"], "date");
}

#[test]
fn vacation_is_paid_before_it_starts_and_the_month_end_keeps_esv() {
    let mut t = app_on("2026-07-01");
    let org = t.org("ТОВ «Відпустка наперед»");
    let emp = veteran(&mut t, org, "Відпочивальна В.", "22000");
    let bank = funded_bank_account(&mut t, org, "100000");
    let hist: Vec<(String, &str, &str, i64)> = monthly("2025-07", "2026-06")
        .into_iter()
        .map(|p| (p, "salary", "22000", 0))
        .collect();
    let hist: Vec<(&str, &str, &str, i64)> = hist
        .iter()
        .map(|(p, k, a, e)| (p.as_str(), *k, *a, *e))
        .collect();
    history(&mut t, org, "2026-07-01", emp, &hist);
    // Order of 1 July for 6–19 July; paid on 2 July.
    let v = t.save_doc(
        t.doc_json(
            "hr.vacation",
            org,
            "2026-07-01",
            json!({"employee": emp, "startDate": "2026-07-06", "endDate": "2026-07-19"}),
            json!({}),
        ),
        true,
    );
    // Порядок №100: 22 000 × 12 = 264 000 / 365 = 723.287… (723.29 in the document); × 14 =
    // 10 126.027… → 10 126.03 (rounding the average first would give 723.29 × 14 = 10 126.06).
    // ПДФО 10 126.03 × 18% = 1 822.6854 → 1 822.69; ВЗ × 5% = 506.3015 → 506.30; to pay 10 126.03 −
    // 1 822.69 − 506.30 = 7 797.04
    assert_eq!(v["header"]["amount"], "10126.03");
    assert_eq!(v["header"]["toPay"], "7797.04");
    let pay = pay_based_on(&mut t, &v, "2026-07-02", bank);
    assert_eq!(pay["header"]["period"], "2026-07");
    assert_eq!(pay["tables"]["payments"][0]["amount"], json!("7797.04"));
    assert_eq!(t.net(org, "661", "2026-07-02"), Amount::ZERO);
    // A vacation order dated after the start is refused.
    let late = t.doc_json(
        "hr.vacation",
        org,
        "2026-07-21",
        json!({"employee": emp, "startDate": "2026-07-20", "endDate": "2026-07-22"}),
        json!({}),
    );
    let err = t.err("doc.save", json!({"doc": late, "post": true}));
    assert_eq!(err.data["messages"][0]["field"], "date");
    // July payroll: salary 22 000 × 13 / 23 = 12 434.78 (July 2026: 23 working days, 10 of
    // them in the vacation); indexation of the incomplete month — the subsistence minimum in
    // proportion to the worked time: 3 328 × 13 / 23 ×
    // 4.2 % = 79.0038 → 79.00 (base month January 2026 by the budget law, the CPI threshold
    // crossed in April 2026); ПДФО (12 434.78 + 79.00 + 10 126.03) × 18% = 4 075.1658 →
    // 4 075.17 − 1 822.69 = 2 252.48; ВЗ 1 131.9905 → 1 131.99 − 506.30 = 625.69; ЄСВ 22 639.81
    // × 22% = 4 980.7582 → 4 980.76
    let july = calculate_post(&mut t, org, "2026-07");
    assert_eq!(sum_kind(&t, &july, emp, "salary"), a("12434.78"));
    assert_eq!(sum_kind(&t, &july, emp, "indexation"), a("79.00"));
    let tx = taxes(&july, emp);
    assert_eq!(tx["pdfo"], "2252.48");
    assert_eq!(tx["militaryLevy"], "625.69");
    assert_eq!(tx["esv"], "4980.76");
    // The closing check sees the vacation as accrued (by its own document).
    let out = run_check(&mut t, org, "2026-07");
    // (no taxes are transferred: the payouts get `payroll.payout_taxes_paid`)
    assert!(
        out.diagnostics
            .iter()
            .all(|d| d.code() == "payroll.payroll_summary"
                || d.code() == "payroll.payout_taxes_paid"),
        "{:?}",
        out.diagnostics
    );
    // The payroll becomes stale when another vacation of the month is posted after it.
    t.save_doc(
        t.doc_json(
            "hr.vacation",
            org,
            "2026-07-24",
            json!({"employee": emp, "startDate": "2026-07-27", "endDate": "2026-07-28"}),
            json!({}),
        ),
        true,
    );
    let out = run_check(&mut t, org, "2026-07");
    assert!(
        out.diagnostics
            .iter()
            .any(|d| d.code() == "payroll.taxes_up_to_date"),
        "{:?}",
        out.diagnostics
    );
}

#[test]
fn employee_on_vacation_the_whole_month_gets_esv_without_payroll_rows() {
    let mut t = app_on("2026-03-01");
    let org = t.org("ТОВ «Увесь місяць»");
    let emp = veteran(&mut t, org, "Відсутній В.", "20000");
    let hist: Vec<(String, &str, &str, i64)> = monthly("2025-03", "2026-02")
        .into_iter()
        .map(|p| (p, "salary", "20000", 0))
        .collect();
    let hist: Vec<(&str, &str, &str, i64)> = hist
        .iter()
        .map(|(p, k, a, e)| (p.as_str(), *k, *a, *e))
        .collect();
    history(&mut t, org, "2026-03-01", emp, &hist);
    // 2–31 March (all working days of the month): 240 000 / 365 × 30 = 19 726.027… → 19 726.03
    // (rounding the average first would give 657.53 × 30 = 19 725.90).
    // ПДФО 19 726.03 × 18% = 3 550.6854 → 3 550.69; ВЗ × 5% = 986.3015 → 986.30
    let v = t.save_doc(
        t.doc_json(
            "hr.vacation",
            org,
            "2026-03-01",
            json!({"employee": emp, "startDate": "2026-03-02", "endDate": "2026-03-31"}),
            json!({}),
        ),
        true,
    );
    assert_eq!(v["header"]["amount"], "19726.03");
    assert_eq!(v["header"]["pdfo"], "3550.69");
    assert_eq!(v["header"]["militaryLevy"], "986.30");
    // The payroll has no rows of the employee but charges the month's ESV: 19 726.03 × 22% =
    // 4 339.7266 → 4 339.73; the withholdings are already complete.
    let march = calculate_post(&mut t, org, "2026-03");
    assert!(rows(&march, emp, None).is_empty());
    let tx = taxes(&march, emp);
    assert_eq!(tx["otherAccrued"], "19726.03");
    assert_eq!(tx["pdfo"], "0.00");
    assert_eq!(tx["militaryLevy"], "0.00");
    assert_eq!(tx["toPay"], "0.00");
    assert_eq!(esv_line(&march, emp, "2026-03")["esv"], "4339.73");
    assert_eq!(
        sorted_entries(&t, doc_id(&march)),
        vec![("92".into(), "651".into(), a("4339.73"))]
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(12))]

    /// With or without the first-half accrual the month's taxes and the net paid are the same:
    /// the first half only moves part of the withholdings to its payment date.
    #[test]
    fn first_half_does_not_change_the_month(
        salary in 300_000i64..6_000_000,
        psp in any::<bool>(),
        rate_half in any::<bool>(),
    ) {
        let salary = Amount::from_scaled(salary).to_string();
        let rate = if rate_half { "0.5" } else { "1" };
        let run = |with_advance: bool| {
            let mut t = app();
            let org = t.org("ТОВ «Властивість»");
            let emp = employee(
                &mut t,
                org,
                "Довільний Д.",
                &salary,
                json!({"hireDate": "2025-01-01", "workRate": rate, "psp": psp}),
            );
            let mut withheld = Amount::ZERO;
            let mut net = Amount::ZERO;
            if with_advance {
                let adv = first_half(&mut t, org, "2026-03", true);
                let tx = taxes(&adv, emp);
                withheld += amt(&tx["pdfo"]) + amt(&tx["militaryLevy"]);
                net += amt(&tx["toPay"]);
            }
            let month = calculate_post(&mut t, org, "2026-03");
            let tx = taxes(&month, emp);
            withheld += amt(&tx["pdfo"]) + amt(&tx["militaryLevy"]);
            net += amt(&tx["toPay"]);
            let esv = amt(&tx["esv"]);
            let accrued = t.net(org, "92", "2026-03-31");
            (withheld, net, esv, accrued, t.net(org, "641", "2026-03-31"))
        };
        prop_assert_eq!(run(true), run(false));
    }
}
