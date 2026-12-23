//! Reports with drill-down: payroll sheet, payslip, tax report.

use engine::prelude::*;
use pretty_assertions::assert_eq;

use super::common::*;

/// Two employees: 20 000 full-time and 7 000 (top-up to 8 647), March paid via bank.
fn scenario(t: &mut TestApp) -> (Id, Id, Id, Value, Value) {
    let org = t.org("ТОВ «Звіти»");
    let a_emp = veteran(t, org, "Антоненко А.", "20000");
    let b_emp = employee(
        t,
        org,
        "Бондар Б.",
        "7000",
        json!({"hireDate": "2025-01-01", "disabled": true}),
    );
    let bank = funded_bank_account(t, org, "100000");
    let payroll = calculate_post(t, org, "2026-03");
    let mut pay = t.ok(
        "doc.new",
        json!({"type": "payroll.salary_payment", "org": org, "basedOn": payroll["id"]}),
    );
    pay["date"] = json!("2026-03-31");
    pay["header"]["bankAccount"] = json!(bank);
    let pay = t.save_doc(pay, true);
    (org, a_emp, b_emp, payroll, pay)
}

#[test]
fn payroll_sheet_groups_by_employee_with_drill() {
    let mut t = app();
    let (org, a_emp, _b, payroll, _pay) = scenario(&mut t);
    let r = t.report(
        "payroll.sheet",
        json!({"org": org, "from": "2026-03-01", "to": "2026-03-31"}),
    );
    assert_eq!(r.title, "Розрахункова відомість");
    assert_eq!(r.rows.len(), 2);
    let a_row = &r.rows[0];
    assert_eq!(a_row.cells["name"], "Антоненко А.");
    assert_eq!(a_row.amount_of("accrued"), a("20000.00"));
    assert_eq!(a_row.amount_of("toPay"), a("15400.00"));
    assert!(
        matches!(&a_row.drill["name"], Drill::Report { code, .. } if code == "payroll.payslip")
    );
    assert_eq!(a_row.children.len(), 1);
    assert_eq!(a_row.children[0].cells["name"], "Оплата за окладом");
    assert_eq!(a_row.children[0].cells["days"], 22);
    assert_eq!(
        a_row.children[0].drill["accrued"],
        Drill::document(doc_id(&payroll))
    );
    let b_row = &r.rows[1];
    // 7 000 + 1 647 = 8 647; PDFO 1 556.46; ВЗ 432.35; ESV 8.41% × 8 647 = 727.2127 → 727.21
    assert_eq!(b_row.amount_of("accrued"), a("8647.00"));
    assert_eq!(b_row.amount_of("esv"), a("727.21"));
    assert_eq!(b_row.children.len(), 2);
    // totals: accrued 28 647; ESV 4 400 + 727.21 = 5 127.21; to pay 15 400 + 6 658.19 = 22 058.19
    assert_eq!(r.total("accrued"), a("28647.00"));
    assert_eq!(r.total("esv"), a("5127.21"));
    assert_eq!(r.total("toPay"), a("22058.19"));
    // employee filter
    let r = t.report(
        "payroll.sheet",
        json!({"org": org, "from": "2026-03-01", "to": "2026-03-31", "employee": a_emp}),
    );
    assert_eq!(r.rows.len(), 1);
    assert_eq!(r.total("accrued"), a("20000.00"));
    // another month is empty
    let r = t.report(
        "payroll.sheet",
        json!({"org": org, "from": "2026-02-01", "to": "2026-02-28"}),
    );
    assert!(r.rows.is_empty());
}

#[test]
fn payslip_balances_add_up() {
    let mut t = app();
    let (org, a_emp, _b, _payroll, pay) = scenario(&mut t);
    let r: ReportResult = serde_json::from_value(t.ok(
        "payroll.payslip.get",
        json!({"org": org, "period": "2026-03", "employee": a_emp}),
    ))
    .unwrap();
    assert_eq!(r.title, "Розрахунковий листок: Антоненко А.");
    assert_eq!(r.totals.get_amount("opening").unwrap(), Amount::ZERO);
    assert_eq!(r.totals.get_amount("accrued").unwrap(), a("20000.00"));
    assert_eq!(r.totals.get_amount("withheld").unwrap(), a("4600.00"));
    assert_eq!(r.totals.get_amount("paid").unwrap(), a("15400.00"));
    // 0 + 20 000 − 4 600 − 15 400 = 0
    assert_eq!(r.totals.get_amount("closing").unwrap(), Amount::ZERO);
    let paid = r.find_row("name", "Виплачено").unwrap();
    assert_eq!(paid.children.len(), 1);
    assert_eq!(
        paid.children[0].drill["amount"],
        Drill::document(doc_id(&pay))
    );
    let esv = r
        .find_row("name", "Довідково: ЄСВ, нарахований роботодавцем")
        .unwrap();
    assert_eq!(esv.amount_of("amount"), a("4400.00"));
    assert!(matches!(&esv.drill["amount"], Drill::Report { code, .. } if code == "payroll.sheet"));
    let pdfo = r.find_row("name", "ПДФО").unwrap();
    assert_eq!(pdfo.amount_of("amount"), a("3600.00"));
    // The 661 card of the employee shows the withholding entries.
    let Drill::Report { code, params } = &pdfo.drill["amount"] else {
        panic!("report drill expected");
    };
    let card = t.report(code, params.clone());
    assert!(card.rows.len() >= 3, "{:?}", card.rows);
    // The same through report.run; April shows the opening balance from March.
    let april = t.report(
        "payroll.payslip",
        json!({"org": org, "period": "2026-04", "employee": a_emp}),
    );
    assert_eq!(april.totals.get_amount("opening").unwrap(), Amount::ZERO);
    // errors: employee of another organization, bad period
    let other = t.org("ТОВ «Інша»");
    let err = t.err(
        "payroll.payslip.get",
        json!({"org": other, "period": "2026-03", "employee": a_emp}),
    );
    assert_eq!(err.data["messages"][0]["field"], "employee");
    let err = t.err(
        "payroll.payslip.get",
        json!({"org": org, "period": "березень", "employee": a_emp}),
    );
    assert_eq!(err.data["messages"][0]["field"], "period");
}

#[test]
fn payslip_shows_debt_without_payment() {
    let mut t = app();
    let org = t.org("ТОВ «Борг»");
    let emp = veteran(&mut t, org, "Боржник Б.", "10000");
    calculate_post(&mut t, org, "2026-02");
    calculate_post(&mut t, org, "2026-03");
    let r = t.report(
        "payroll.payslip",
        json!({"org": org, "period": "2026-03", "employee": emp}),
    );
    // February net: 10 000 − 1 800 − 500 = 7 700 → opening debt of March
    assert_eq!(r.totals.get_amount("opening").unwrap(), a("7700.00"));
    assert_eq!(r.totals.get_amount("closing").unwrap(), a("15400.00"));
    let opening = r
        .find_row("name", "Заборгованість на початок місяця")
        .unwrap();
    assert!(
        matches!(&opening.drill["amount"], Drill::Report { code, .. } if code == "account_card")
    );
}

#[test]
fn tax_report_j0500111_style() {
    let mut t = app();
    let (org, a_emp, b_emp, _payroll, _pay) = scenario(&mut t);
    let r = t.report(
        "payroll.tax_report",
        json!({"org": org, "from": "2026-03-01", "to": "2026-03-31"}),
    );
    // Two parts: додаток 4ДФ and додаток Д1 (table 6).
    assert_eq!(r.rows.len(), 2);
    let (df, d1) = (&r.rows[0].children, &r.rows[1].children);
    assert_eq!(df.len(), 2);
    assert_eq!(d1.len(), 2);
    let a_row = &df[0];
    assert_eq!(a_row.cells["name"], "Антоненко А.");
    let a_card = t.ok("catalog.get", json!({"type": "employee", "id": a_emp}));
    assert_eq!(a_row.cells["rnokpp"], a_card["data"]["rnokpp"]);
    assert_eq!(a_row.cells["incomeCode"], "101");
    assert_eq!(a_row.amount_of("income"), a("20000.00"));
    assert_eq!(a_row.amount_of("pdfo"), a("3600.00"));
    assert_eq!(a_row.amount_of("militaryLevy"), a("1000.00"));
    let a_esv = &d1[0];
    assert_eq!(a_esv.cells["name"], "Антоненко А.");
    assert_eq!(a_esv.cells["category"], "1");
    assert_eq!(a_esv.cells["actionPeriod"], "2026-03");
    assert_eq!(a_esv.amount_of("esvBase"), a("20000.00"));
    assert_eq!(a_esv.amount_of("esv"), a("4400.00"));
    let _ = b_emp;
    // Disabled person: category 2, ESV 8.41% of the minimum base 8 647 = 727.2127 → 727.21.
    assert_eq!(d1[1].cells["name"], "Бондар Б.");
    assert_eq!(d1[1].cells["category"], "2");
    assert_eq!(d1[1].amount_of("esvBase"), a("8647.00"));
    assert_eq!(d1[1].amount_of("esv"), a("727.21"));
    // totals: PDFO 3 600 + 1 556.46 = 5 156.46; ВЗ 1 000 + 432.35 = 1 432.35
    assert_eq!(r.total("pdfo"), a("5156.46"));
    assert_eq!(r.total("militaryLevy"), a("1432.35"));
    assert_eq!(r.total("income"), a("28647.00"));
    assert_eq!(r.total("esv"), a("5127.21"));
    assert!(
        matches!(&a_row.drill["income"], Drill::Report { code, .. } if code == "payroll.sheet")
    );
    // The reports are registered with their params.
    let metas = t.ok("meta.reports", json!({}));
    let codes: Vec<&str> = metas
        .as_array()
        .unwrap()
        .iter()
        .filter(|m| m["module"] == "payroll")
        .map(|m| m["code"].as_str().unwrap())
        .collect();
    assert_eq!(
        codes,
        vec![
            "payroll.sheet",
            "payroll.pay_terms",
            "payroll.payslip",
            "payroll.tax_report",
            "payroll.vacation_balances",
            "payroll.tax_quarterly",
            "payroll.diia_city_limit",
            "payroll.stat_1pv",
            "payroll.stat_1pv_quarterly",
            "payroll.stat_3borg",
            "payroll.diia_city_qualified_income",
            "payroll.diia_city_annual",
            "hr.staffing",
            "hr.vacation_schedule_progress",
            "hr.work_time_usage",
            "hr.personnel_history",
            "hr.personal_card",
            "hr.military_list",
            "hr.military_control",
            "hr.discipline_journal",
            "hr.turnover",
            "hr.employees_list",
            "hr.contract_control",
            "hr.sick_register",
            "hr.pfu_labour_records",
            "hr.pfu_claim",
            "hr.pfu_payment_notice",
            "hr.reservation_check",
            "hr.military_check_journal"
        ]
    );
}

#[test]
fn tax_report_separates_sick_pay_and_vacation_months() {
    let mut t = app();
    let org = t.org("ТОВ «Д1»");
    // A: sick leave 2–11 March (Order 1266: 240 000 / 365 = 657.53 a day)
    let a_emp = veteran(&mut t, org, "Антоненко А.", "20000");
    let hist: Vec<(String, &str, &str, i64)> = monthly("2025-03", "2026-02")
        .into_iter()
        .map(|p| (p, "salary", "20000", 0))
        .collect();
    let hist: Vec<(&str, &str, &str, i64)> = hist
        .iter()
        .map(|(p, k, a, e)| (p.as_str(), *k, *a, *e))
        .collect();
    history(&mut t, org, "2026-03-01", a_emp, &hist);
    sick_leave(&mut t, org, a_emp, "2026-03-02", "2026-03-11");
    // B: vacation 25 March – 7 April paid on 20 March (Order 100: 180 000 / 365 = 493.150684…,
    // 493.15 in the document)
    let b_emp = veteran(&mut t, org, "Бондар Б.", "15000");
    let hist: Vec<(String, &str, &str, i64)> = monthly("2025-03", "2026-02")
        .into_iter()
        .map(|p| (p, "salary", "15000", 0))
        .collect();
    let hist: Vec<(&str, &str, &str, i64)> = hist
        .iter()
        .map(|(p, k, a, e)| (p.as_str(), *k, *a, *e))
        .collect();
    history(&mut t, org, "2026-03-01", b_emp, &hist);
    let v = post_hr(
        &mut t,
        "hr.vacation",
        org,
        "2026-03-20",
        json!({"employee": b_emp, "vacationKind": "ANNUAL", "startDate": "2026-03-25", "endDate": "2026-04-07"}),
    );
    let v = t.ok("doc.get", json!({"id": v}));
    // The vacation pay 180 000 / 365 × 14 = 6 904.109… → 6 904.11 (rounding the average first would
    // give 493.15 × 14 = 6 904.10); March 180 000 / 365 × 7 = 3 452.054… → 3 452.05, April the rest
    // 3 452.06.
    assert_eq!(v["header"]["amount"], "6904.11");
    calculate_post(&mut t, org, "2026-03");
    let r = t.report(
        "payroll.tax_report",
        json!({"org": org, "from": "2026-03-01", "to": "2026-03-31"}),
    );
    let (df, d1) = (&r.rows[0].children, &r.rows[1].children);
    // 4ДФ: one code 101 per person.
    // A: 12 727.27 (14 of 22 days) + 3 287.67 sick pay of the employer's 5 days + 3 287.67 at
    // the expense of the Pension Fund (accrued by the employer, ч. 1 ст. 22 Закону № 1105-XIV;
    // 240 000 / 365 × 5 from the unrounded daily average) = 19 302.61; ПДФО
    // 19 302.61 × 18% = 3 474.4698 → 3 474.47, ВЗ 965.1305 → 965.13
    // B: 11 590.91 (17 of 22 days) + 6 904.11 vacation pay = 18 495.02;
    //    ПДФО 18 495.02 × 18% = 3 329.1036 → 3 329.10; ВЗ × 5% = 924.751 → 924.75
    assert_eq!(df.len(), 2);
    assert_eq!(
        (df[0].amount_of("income"), df[0].amount_of("pdfo")),
        (a("19302.61"), a("3474.47"))
    );
    assert_eq!(df[0].amount_of("militaryLevy"), a("965.13"));
    assert_eq!(df[1].cells["name"], "Бондар Б.");
    assert_eq!(
        (df[1].amount_of("income"), df[1].amount_of("pdfo")),
        (a("18495.02"), a("3329.10"))
    );
    assert_eq!(df[1].amount_of("militaryLevy"), a("924.75"));
    let line = |i: usize| {
        let row = &d1[i];
        (
            row.cells["name"].as_str().unwrap().to_string(),
            row.cells["category"].as_str().unwrap().to_string(),
            row.cells["actionPeriod"].as_str().unwrap().to_string(),
            row.cells
                .get("accrualType")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            row.amount_of("esvBase"),
            row.amount_of("esv"),
        )
    };
    let s = |x: &str| x.to_string();
    // Д1: A's salary (category 1) and sick pay of both sources (category 29, one row) on separate
    // rows, ЄСВ of the month 19 302.61 × 22% = 4 246.5742 → 4 246.57 split by the bases: 2 800.00
    // and 1 446.57 (6 575.34); B — the rows of the file (the report reads the Д1 rows of J0500111):
    // the vacation pay is its own row with КТН 10, March (11 590.91 + 3 452.05) × 22% = 3 309.4512
    // → 3 309.45 split by the bases: the salary 3 309.45 × 11 590.91 / 15 042.96 = 2 549.9993 →
    // 2 550.00, the vacation pay of March the rest 759.45; April with КТН 10 3 452.06 × 22% =
    // 759.4532 → 759.45
    assert_eq!(d1.len(), 5);
    assert_eq!(
        line(0),
        (
            s("Антоненко А."),
            s("1"),
            s("2026-03"),
            s(""),
            a("12727.27"),
            a("2800.00")
        )
    );
    assert_eq!(
        line(1),
        (
            s("Антоненко А."),
            s("29"),
            s("2026-03"),
            s(""),
            a("6575.34"),
            a("1446.57")
        )
    );
    assert_eq!(
        line(2),
        (
            s("Бондар Б."),
            s("1"),
            s("2026-03"),
            s(""),
            a("11590.91"),
            a("2550.00")
        )
    );
    assert_eq!(
        line(3),
        (
            s("Бондар Б."),
            s("1"),
            s("2026-03"),
            s("10"),
            a("3452.05"),
            a("759.45")
        )
    );
    assert_eq!(
        line(4),
        (
            s("Бондар Б."),
            s("1"),
            s("2026-04"),
            s("10"),
            a("3452.06"),
            a("759.45")
        )
    );
    // totals: income 19 302.61 + 18 495.02 = 37 797.63; ПДФО 3 474.47 + 3 329.10 = 6 803.57;
    // ЄСВ 4 246.57 + 2 550.00 + 759.45 + 759.45 = 8 315.47 on the base 19 302.61 + 11 590.91 +
    // 3 452.05 + 3 452.06 = 37 797.63
    assert_eq!(r.total("income"), a("37797.63"));
    assert_eq!(r.total("pdfo"), a("6803.57"));
    assert_eq!(r.total("militaryLevy"), a("1889.88"));
    assert_eq!(r.total("esv"), a("8315.47"));
    assert_eq!(r.total("esvBase"), a("37797.63"));
}
