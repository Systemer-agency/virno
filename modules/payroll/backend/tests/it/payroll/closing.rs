//! Closing step `payroll.check`.

use engine::prelude::*;
use pretty_assertions::assert_eq;

use super::common::*;

/// Runs the step as month closing does: inside the explicit closing operation, where the registry
/// rules the step asks check the month being closed.
fn run_check(t: &mut TestApp, org: Id, period: &str) -> StepOutcome {
    let p: Period = period.parse().unwrap();
    t.write(|ctx| {
        let steps = ctx.app().closing_steps().to_vec();
        let step = steps.iter().find(|s| s.code() == "payroll.check").unwrap();
        engine::testing::with_period_key(
            ctx,
            engine::PeriodKey::closing_run(org, p.first_day()),
            |ctx| engine::testing::run_closing_step(ctx, step.as_ref(), &org, p),
        )
    })
}

fn codes(out: &StepOutcome) -> Vec<String> {
    out.diagnostics
        .iter()
        .map(|d| d.code().to_string())
        .collect()
}

#[test]
fn step_is_registered_with_order_60() {
    let mut t = app();
    let steps = t.ok("meta.closingSteps", json!({}));
    // The steps of the module (the core adds the revaluation of monetary items, `engine::fx`).
    let steps: Vec<Value> = steps
        .as_array()
        .unwrap()
        .iter()
        .filter(|s| s["module"] != "engine")
        .cloned()
        .collect();
    let steps = json!(steps);
    // The vacation reserve is a payroll step with order 31: before the cost calculation (32–40) and
    // before 60.
    assert_eq!(
        steps,
        json!([
            // The PDFO surcharge Дт 949 Кт 641 and the ESV surcharge Дт 23/91/92/93 Кт 651 come
            // before the cost calculation 32–40
            {"code": "payroll.diia_city_check", "label": "Перевірка вимог Дія Сіті", "order": 28,
             "scope": "EVERY_MONTH", "module": "payroll",
             "postsTo": ["949", "64", "23", "91", "92", "93", "65"]},
            {"code": "payroll.vacation_reserve", "label": "Забезпечення виплат відпусток", "order": 31,
             "scope": "EVERY_MONTH", "module": "payroll", "postsTo": ["23", "91", "92", "93", "441", "471", "65", "661", "663"]},
            {"code": "payroll.check", "label": "Перевірка зарплати", "order": 60, "scope": "EVERY_MONTH",
             "module": "payroll", "postsTo": []}
        ])
    );
}

#[test]
fn nothing_to_check_without_employees() {
    let mut t = app();
    let org = t.org("ТОВ «Порожня»");
    let out = run_check(&mut t, org, "2026-03");
    assert!(out.skipped);
    assert!(out.diagnostics.is_empty());
    assert!(out.movements.is_empty());
}

#[test]
fn missing_payroll_is_an_error_then_summary_after_posting() {
    let mut t = app();
    let org = t.org("ТОВ «Закриття»");
    veteran(&mut t, org, "Закривайко З.", "20000");
    let out = run_check(&mut t, org, "2026-03");
    assert_eq!(codes(&out), vec!["payroll.month_accrued"]);
    assert!(out.has_errors());
    assert_eq!(
        out.diagnostics[0].message,
        "Зарплату за березень 2026 не нараховано"
    );
    calculate_post(&mut t, org, "2026-03");
    let out = run_check(&mut t, org, "2026-03");
    assert!(!out.has_errors(), "{:?}", out.diagnostics);
    assert_eq!(codes(&out), vec!["payroll.payroll_summary"]);
    assert_eq!(
        out.diagnostics[0].message,
        "Нараховано 20\u{a0}000,00 грн; ПДФО 3\u{a0}600,00 грн, військовий збір 1\u{a0}000,00 грн, ЄСВ 4\u{a0}400,00 грн"
    );
}

#[test]
fn changes_after_posting_are_reported() {
    let mut t = app();
    let org = t.org("ТОВ «Зміни»");
    let emp = veteran(&mut t, org, "Змінний З.", "20000");
    let months = monthly("2025-03", "2026-02");
    let hist: Vec<(&str, &str, &str, i64)> = months
        .iter()
        .map(|p| (p.as_str(), "salary", "20000", 0))
        .collect();
    history(&mut t, org, "2026-03-01", emp, &hist);
    let payroll = calculate_post(&mut t, org, "2026-03");
    // A sick leave closed in March is posted after the payroll, plus a draft order.
    let sick = sick_leave(&mut t, org, emp, "2026-03-02", "2026-03-04");
    t.save_doc(
        t.doc_json(
            "hr.transfer",
            org,
            "2026-03-20",
            json!({"employee": emp, "effectiveDate": "2026-03-20", "salary": "21000", "workRate": "1"}),
            json!({}),
        ),
        false,
    );
    let out = run_check(&mut t, org, "2026-03");
    let c = codes(&out);
    assert!(c.contains(&"payroll.payroll_draft".to_string()), "{c:?}");
    assert!(c.contains(&"payroll.payroll_outdated".to_string()), "{c:?}");
    assert!(c.contains(&"payroll.absences_accrued".to_string()), "{c:?}");
    let outdated = out
        .diagnostics
        .iter()
        .find(|d| d.code() == "payroll.payroll_outdated")
        .unwrap();
    // due: 22 − 3 sick days = 19 → 20 000 × 19 / 22 = 17 272.73; accrued 20 000.00
    assert_eq!(
        outdated.message,
        "Змінний З.: оплата за березень 2026 не відповідає кадровим даним — належить 17\u{a0}272,73, нараховано 20\u{a0}000,00"
    );
    let not_accrued = out
        .diagnostics
        .iter()
        .find(|d| d.code() == "payroll.absences_accrued")
        .unwrap();
    assert_eq!(not_accrued.link, Some(Link::Document { id: sick }));
    // Recalculating and reposting the payroll resolves both.
    let again = t.ok(
        "payroll.calculate",
        json!({"org": org, "period": "2026-03", "post": true}),
    );
    assert_eq!(again["id"], payroll["id"]);
    let out = run_check(&mut t, org, "2026-03");
    let c = codes(&out);
    assert!(
        !c.contains(&"payroll.payroll_outdated".to_string()),
        "{c:?}"
    );
    assert!(
        !c.contains(&"payroll.absences_accrued".to_string()),
        "{c:?}"
    );
    // PFU part is absent (3 days ≤ 5 employer days): no PFU receivable
    assert!(!c.contains(&"payroll.pfu_receivable".to_string()), "{c:?}");
}

#[test]
fn stale_taxes_overpayment_and_pfu_receivable() {
    let mut t = app();
    let org = t.org("ТОВ «Застаріле»");
    let emp = veteran(&mut t, org, "Переплачений П.", "20000");
    let months = monthly("2025-03", "2026-02");
    let hist: Vec<(&str, &str, &str, i64)> = months
        .iter()
        .map(|p| (p.as_str(), "salary", "20000", 0))
        .collect();
    history(&mut t, org, "2026-03-01", emp, &hist);
    sick_leave(&mut t, org, emp, "2026-03-02", "2026-03-11");
    let payroll = calculate_post(&mut t, org, "2026-03");
    // The employee gets a disability status after posting, so the ESV rate differs.
    let mut card = t.ok("catalog.get", json!({"type": "employee", "id": emp}));
    card["data"]["disabled"] = json!(true);
    t.ok(
        "catalog.save",
        json!({"type": "employee", "item": {"id": emp, "name": card["name"], "data": card["data"]}}),
    );
    // overpayment: pay 20 000 although 9 800.00 is due on 661
    let bank = funded_bank_account(&mut t, org, "50000");
    t.post_doc(
        "payroll.salary_payment",
        org,
        "2026-03-31",
        json!({"method": "BANK", "bankAccount": bank}),
        json!({"payments": [{"employee": emp, "account": "661", "amount": "20000"}]}),
    );
    let out = run_check(&mut t, org, "2026-03");
    let c = codes(&out);
    assert!(c.contains(&"payroll.taxes_up_to_date".to_string()), "{c:?}");
    assert!(out.has_errors());
    let over = out
        .diagnostics
        .iter()
        .find(|d| d.code() == "payroll.no_overpayment")
        .unwrap();
    // 20 000 − 9 800.00 = 10 200.00
    assert!(over.message.contains("10\u{a0}200,00"), "{}", over.message);
    // The part from the 6th day is accrued at the Pension Fund's expense (Дт 378 Кт 663) and not
    // yet financed, so the receivable 240 000 / 365 × 5 = 3 287.67 is shown.
    let pfu = out
        .diagnostics
        .iter()
        .find(|d| d.code() == "payroll.pfu_receivable")
        .unwrap();
    assert!(pfu.message.contains("3\u{a0}287,67"), "{}", pfu.message);
    // Posting the stale document again is refused until it is recalculated.
    let err = t.err("doc.post", json!({"id": payroll["id"]}));
    assert_eq!(err.code, 1006);
    assert!(
        err.message.contains("Перерахуйте документ"),
        "{}",
        err.message
    );
    let doc = t.ok("doc.get", json!({"id": payroll["id"]}));
    let resaved = t.save_doc(doc, true);
    // (12 727.27 + 3 287.65 + 3 287.65 at the expense of the Pension Fund) = 19 302.57 × 8.41%
    // = 1 623.346… → 1 623.35
    assert_eq!(taxes(&resaved, emp)["esv"], "1623.35");
}
