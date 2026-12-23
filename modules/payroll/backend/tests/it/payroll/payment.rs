//! `payroll.salary_payment`: based on the payroll, Dt 661/663 Ct 311/301, cash register control.

use engine::prelude::*;
use pretty_assertions::assert_eq;

use super::common::*;

#[test]
fn payment_based_on_payroll_closes_settlements() {
    let mut t = app();
    let org = t.org("ТОВ «Виплата»");
    let emp = veteran(&mut t, org, "Отримувач О.", "20000");
    let bank = funded_bank_account(&mut t, org, "100000");
    let payroll = calculate_post(&mut t, org, "2026-03");
    let mut pay = t.ok(
        "doc.new",
        json!({"type": "payroll.salary_payment", "org": org, "basedOn": payroll["id"]}),
    );
    assert_eq!(pay["basedOn"], payroll["id"]);
    assert_eq!(pay["header"]["period"], "2026-03");
    assert_eq!(pay["header"]["cashFlowItem$"], "Виплата заробітної плати");
    // Net 20 000 − 3 600 − 1 000 = 15 400.00 on 661; the row is the fill's: its origin names the
    // rule, the rest is the row itself.
    let mut rows = pay["tables"]["payments"].clone();
    let origin = rows[0]
        .as_object_mut()
        .and_then(|r| r.remove(engine::document::fill::ORIGIN))
        .expect("a generated row carries its origin");
    assert_eq!(origin["rule"], "payroll.payment_due");
    assert_eq!(
        rows,
        // The party's role: the employee of a row is EMPLOYEE.
        json!([{"employee": emp, "employee$": "Отримувач О.", "account": "661",
                "account$": "Заробітна плата (661)", "amount": "15400.00",
                "employee$role": "EMPLOYEE", "employee$role$": "Працівник"}])
    );
    pay["date"] = json!("2026-04-05");
    pay["header"]["bankAccount"] = json!(bank);
    let saved = t.save_doc(pay, true);
    assert_eq!(saved["number"], "ВЗП-000001");
    assert_eq!(saved["totals"]["total"], "15400.00");
    let id = doc_id(&saved);
    assert_eq!(
        t.entry_triples(id),
        vec![("661".into(), "311".into(), a("15400.00"))]
    );
    let e = &t.entries(id)[0];
    assert_eq!(e.entry.cr_sub[0], Some(bank.to_string()));
    assert_eq!(
        e.entry.cr_sub[1],
        Some(t.by_code("cash_flow_item", "salary").to_string())
    );
    assert_eq!(t.net(org, "661", "2026-04-30"), Amount::ZERO);
    // Cash register: 100 000 − 15 400 = 84 600.
    let cash = t.read(|ctx| {
        ctx.balance_total(
            "cash",
            &org,
            MomentBound::end_of_day(engine::testing::date("2026-04-30")),
            &DimFilter::new().eq("account", bank),
        )
    });
    assert_eq!(cash.amount("curAmount").unwrap(), a("84600.00"));
    // Structure of subordination shows the payment under the payroll.
    let related = t.ok("links.get", json!({"id": payroll["id"]}));
    assert_eq!(related["roots"][0]["children"][0]["id"], saved["id"]);
}

#[test]
fn payment_of_sick_pay_from_663_and_cash_desk() {
    let mut t = app();
    let org = t.org("ТОВ «Каса»");
    let emp = veteran(&mut t, org, "Касовий К.", "20000");
    let months = monthly("2025-03", "2026-02");
    let hist: Vec<(&str, &str, &str, i64)> = months
        .iter()
        .map(|p| (p.as_str(), "salary", "20000", 0))
        .collect();
    history(&mut t, org, "2026-03-01", emp, &hist);
    sick_leave(&mut t, org, emp, "2026-03-02", "2026-03-11");
    let payroll = calculate_post(&mut t, org, "2026-03");
    let pay = t.ok(
        "doc.new",
        json!({"type": "payroll.salary_payment", "org": org, "basedOn": payroll["id"]}),
    );
    // 661: 9 800.00; 663: 5 063.01 — the sick pay of both sources (see the sick leave test;
    // 6 575.34 − ПДФО 1 183.56 − ВЗ 328.77)
    let rows = pay["tables"]["payments"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(
        (rows[0]["account"].clone(), rows[0]["amount"].clone()),
        (json!("661"), json!("9800.00"))
    );
    assert_eq!(
        (rows[1]["account"].clone(), rows[1]["amount"].clone()),
        (json!("663"), json!("5063.01"))
    );
    let desk = t.catalog("cash_desk", "Основна каса", json!({"org": org}));
    t.post_doc(
        "opening_balance",
        org,
        "2025-12-31",
        json!({}),
        json!({"cash": [{"kind": "CASH", "cashDesk": desk, "amount": "20000"}]}),
    );
    let mut pay = pay;
    pay["date"] = json!("2026-04-03");
    pay["header"]["method"] = json!("CASH");
    pay["header"]["cashDesk"] = json!(desk);
    let saved = t.save_doc(pay, true);
    let id = doc_id(&saved);
    assert_eq!(
        t.entry_triples(id),
        vec![
            ("661".into(), "301".into(), a("9800.00")),
            ("663".into(), "301".into(), a("5063.01")),
        ]
    );
    assert_eq!(t.net(org, "66", "2026-04-30"), Amount::ZERO);
    // 20 000 − 9 800.00 − 5 063.01 = 5 136.99
    assert_eq!(t.net(org, "301", "2026-04-30"), a("5136.99"));
}

#[test]
fn payment_validation_and_negative_cash_control() {
    let mut t = app();
    let org = t.org("ТОВ «Без грошей»");
    let emp = veteran(&mut t, org, "Безгрошовий Б.", "20000");
    let bank = funded_bank_account(&mut t, org, "1000");
    let doc = |bank: Value, amount: &str| {
        json!({"type": "payroll.salary_payment", "org": org, "date": "2026-03-31",
               "header": {"method": "BANK", "bankAccount": bank},
               "tables": {"payments": [{"employee": emp, "account": "661", "amount": amount}]}})
    };
    // no bank account
    let err = t.err(
        "doc.save",
        json!({"doc": doc(Value::Null, "100"), "post": true}),
    );
    assert_eq!(err.data["messages"][0]["field"], "bankAccount");
    // zero amount
    let err = t.err(
        "doc.save",
        json!({"doc": doc(json!(bank), "0"), "post": true}),
    );
    assert_eq!(err.data["messages"][0]["field"], "payments[0].amount");
    // More than the bank balance → 1003.
    let err = t.err(
        "doc.save",
        json!({"doc": doc(json!(bank), "1500"), "post": true}),
    );
    assert_eq!(err.code, 1003);
    // foreign currency account
    let usd = t.bank_account(org, "Валютний", "USD", json!({}));
    let err = t.err(
        "doc.save",
        json!({"doc": doc(json!(usd), "100"), "post": true}),
    );
    assert!(err.message.contains("у валюті USD"), "{}", err.message);
    // VAT electronic administration account cannot pay salary
    let sea = t.bank_account(org, "СЕА ПДВ", "UAH", json!({"kind": "VAT"}));
    let err = t.err(
        "doc.save",
        json!({"doc": doc(json!(sea), "100"), "post": true}),
    );
    assert!(err.message.contains("СЕА ПДВ"), "{}", err.message);
    // Within the balance: an advance before the payroll is allowed (661 debit).
    t.save_doc(doc(json!(bank), "500"), true);
    assert_eq!(t.net(org, "661", "2026-03-31"), a("500.00"));
}
