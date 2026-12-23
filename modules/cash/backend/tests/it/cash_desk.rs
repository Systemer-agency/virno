//! ПКО / ВКО, accountable persons and the advance report over RPC.

use crate::common::*;
use engine::prelude::*;
use pretty_assertions::assert_eq;

#[test]
fn cash_receipt_from_customer_splits_like_the_bank() {
    let mut f = Fx::new();
    f.sale("2026-03-01", "300.00");
    let doc = f.post_json(
        "cash.receipt",
        "2026-03-02",
        json!({"counterparty": f.customer, "contract": f.sale, "amount": "500",
               "receivedFrom": "Петренко П.П.", "basis": "Оплата за товар"}),
    );
    assert_eq!(doc["number"], "ПКО-000001");
    let id = id(&doc["id"]);
    // 300.00 debt + 200.00 advance; VAT of the advance 200.00 × 20 / 120 = 33.33
    assert_eq!(
        triples(&f.t, id),
        vec![
            tr("301", "361", "300.00"),
            tr("301", "681", "200.00"),
            tr("643", "641", "33.33")
        ]
    );
    assert_eq!(f.t.entries(id)[0].entry.dr_sub[0], Some(f.cash.to_string()));
    assert_eq!(f.cash_balance("CASH", f.cash, "2026-03-31"), a("500.00"));
    assert_eq!(f.movements(id, "vat_events").len(), 1);
}

#[test]
fn cash_expense_cannot_overdraw_the_cash_desk() {
    let mut f = Fx::new();
    f.open_money("0", "1000.00");
    let err = f.post_err(
        "cash.expense",
        "2026-03-03",
        json!({"operation": "ACCOUNTABLE_ISSUE", "employee": f.employee, "amount": "1000.01"}),
    );
    assert_eq!(err.code, 1003);
    assert!(err.message.contains("Основна каса"), "{}", err.message);
    // A receipt on the same day makes it possible: 1000.00 + 500.00 − 1500.00 = 0.
    f.post(
        "cash.receipt",
        "2026-03-03",
        json!({"operation": "OTHER", "corrAccount": "719", "amount": "500"}),
    );
    f.post(
        "cash.expense",
        "2026-03-03",
        json!({"operation": "ACCOUNTABLE_ISSUE", "employee": f.employee, "amount": "1500"}),
    );
    assert_eq!(f.cash_balance("CASH", f.cash, "2026-03-31"), a("0.00"));
    // A back-dated expense before the receipt is checked at its own moment.
    let err = f.post_err(
        "cash.expense",
        "2026-03-01",
        json!({"operation": "SALARY_PAYMENT", "employee": f.employee, "amount": "1000.01"}),
    );
    assert_eq!(err.code, 1003);
}

#[test]
fn accountable_issue_and_return() {
    let mut f = Fx::new();
    f.open_money("0", "5000.00");
    let issue = f.post(
        "cash.expense",
        "2026-03-01",
        json!({"operation": "ACCOUNTABLE_ISSUE", "employee": f.employee, "amount": "3000",
               "issuedTo": "Іваненко І.І.", "idDocument": "Паспорт"}),
    );
    assert_eq!(triples(&f.t, issue), vec![tr("372", "301", "3000.00")]);
    assert_eq!(
        f.t.entries(issue)[0].entry.dr_sub[0],
        Some(f.employee.to_string())
    );
    assert_eq!(f.accountable("2026-03-31"), a("3000.00"));
    let ret = f.post(
        "cash.receipt",
        "2026-03-10",
        json!({"operation": "ACCOUNTABLE_RETURN", "employee": f.employee, "amount": "400"}),
    );
    assert_eq!(triples(&f.t, ret), vec![tr("301", "372", "400.00")]);
    // 3000.00 − 400.00 = 2600.00
    assert_eq!(f.accountable("2026-03-31"), a("2600.00"));
    assert_eq!(f.t.net(f.org, "372", "2026-03-31"), a("2600.00"));
    // 5000 − 3000 + 400 = 2400.00
    assert_eq!(f.cash_balance("CASH", f.cash, "2026-03-31"), a("2400.00"));
}

#[test]
fn salary_and_supplier_payments_from_the_cash_desk() {
    let mut f = Fx::new();
    f.open_money("0", "10000.00");
    f.purchase("2026-03-01", "999.99");
    let p = f.post(
        "cash.expense",
        "2026-03-02",
        json!({"counterparty": f.supplier, "contract": f.purchase, "amount": "999.99"}),
    );
    assert_eq!(triples(&f.t, p), vec![tr("631", "301", "999.99")]);
    assert_eq!(f.supplier_balance("2026-03-31"), a("0.00"));
    let s = f.post(
        "cash.expense",
        "2026-03-05",
        json!({"operation": "SALARY_PAYMENT", "employee": f.employee, "amount": "4321.00"}),
    );
    assert_eq!(triples(&f.t, s), vec![tr("661", "301", "4321.00")]);
    // 10000.00 − 999.99 − 4321.00 = 4679.01
    assert_eq!(f.cash_balance("CASH", f.cash, "2026-03-31"), a("4679.01"));
    // Tax payments are not cash operations.
    let err = f.post_err(
        "cash.expense",
        "2026-03-05",
        json!({"operation": "TAX_PAYMENT", "amount": "1"}),
    );
    assert_eq!(err.code, 1001);
}

// ---- advance report -----------------------------------------------------------------------

fn trip_report(f: &Fx, warehouse: Id, goods: Id) -> Value {
    f.t.doc_json(
        "cash.advance_report",
        f.org,
        "2026-03-06",
        json!({"employee": f.employee, "purpose": "Відрядження до Львова",
               "tripFrom": "2026-03-02", "tripTo": "2026-03-04", "perDiemRate": "1000"}),
        json!({"expenses": [
            {"description": "Готель", "expense": {"account": "92"}, "counterparty": f.supplier,
             "amount": "1200.00", "vatAmount": "200.00", "docNumber": "Ф-17"},
            {"description": "Папір", "expense": {"account": "281"}, "item": goods, "warehouse": warehouse,
             "qty": "2", "counterparty": f.supplier, "amount": "600.00", "vatAmount": "100.00"}
        ]}),
    )
}

#[test]
fn advance_report_posts_expenses_vat_per_diem_and_excess() {
    let mut f = Fx::new();
    f.open_money("0", "5000.00");
    let issue = f.post(
        "cash.expense",
        "2026-03-01",
        json!({"operation": "ACCOUNTABLE_ISSUE", "employee": f.employee, "amount": "3000"}),
    );
    let wh = f.t.warehouse("Склад");
    let goods = f.t.goods("Папір А4");
    let doc = f.t.save_doc(trip_report(&f, wh, goods), true);
    let rid = id(&doc["id"]);
    // Per diem: 02.03–04.03 = 3 days × 1000.00 = 3000.00; norm 0.1 × 8647.00 = 864.70 a day, 864.70
    // × 3 = 2594.10 for the trip; excess (1000.00 − 864.70) × 3 = 135.30 × 3 = 405.90.
    assert_eq!(doc["header"]["perDiemDays"], 3);
    assert_eq!(doc["header"]["perDiemNorm"], "2594.10");
    assert_eq!(doc["header"]["perDiemAmount"], "3000.00");
    assert_eq!(doc["header"]["excessPerDiem"], "405.90");
    // Total 1200.00 + 600.00 + 3000.00 = 4800.00; issued 3000.00 → overspent 1800.00.
    assert_eq!(doc["totals"]["total"], "4800.00");
    assert_eq!(doc["totals"]["issued"], "3000.00");
    assert_eq!(doc["totals"]["overspent"], "1800.00");
    assert_eq!(doc["totals"]["remainder"], "0.00");
    assert_eq!(doc["number"], "АЗ-000001");
    // entries: hotel 1200 − 200 = 1000 on 92 + VAT 200; paper 600 − 100 = 500 on 281 + VAT 100;
    // per diem 3000 on 92
    assert_eq!(
        triples(&f.t, rid),
        vec![
            tr("92", "372", "1000.00"),
            tr("644", "372", "200.00"),
            tr("281", "372", "500.00"),
            tr("644", "372", "100.00"),
            tr("92", "372", "3000.00"),
        ]
    );
    let e = f.t.entries(rid);
    assert_eq!(e[2].entry.dr_qty, Some("2".parse().unwrap()));
    assert_eq!(
        e[2].entry.dr_sub[..2].to_vec(),
        vec![Some(goods.to_string()), Some(wh.to_string())]
    );
    // The per diem on the item «Добові» of the core, apart from the fares and the lodging
    // (№ 1-підприємництво ряд. 491, not гр. 6).
    assert_eq!(
        e[4].entry.dr_sub[0],
        Some(f.id_of("expense_item", "per_diem").to_string())
    );
    // The content is printed as is (generic_document): «1 000,00», not «1000.00».
    assert_eq!(
        e[4].entry.content,
        "Добові: 3 дн. × 1 000,00 (02.03.2026–04.03.2026)"
    );
    assert_eq!(e[0].entry.cr_sub[0], Some(f.employee.to_string()));
    // Stock receipt of the goods at net cost.
    let stock = f.movements(rid, "stock");
    assert_eq!(stock.len(), 1);
    assert_eq!(stock[0].row.amount("amount").unwrap(), a("500.00"));
    assert_eq!(stock[0].row.dim("batch"), Some(rid.to_string().as_str()));
    // Two input VAT events (20%).
    let ev = f.movements(rid, "vat_events");
    assert_eq!(ev.len(), 2);
    assert!(
        ev.iter()
            .all(|m| m.row.int("rateBp").unwrap() == 2000 && m.row.dim("event") == Some("SHIPMENT"))
    );
    // accountable: 3000.00 − 4800.00 = −1800.00 (overspent)
    assert_eq!(f.accountable("2026-03-31"), a("-1800.00"));
    assert_eq!(f.t.net(f.org, "372", "2026-03-31"), a("-1800.00"));

    // Reimbursement of the overspend based on the report.
    let draft = f.t.ok(
        "doc.new",
        json!({"type": "cash.expense", "org": f.org, "basedOn": rid}),
    );
    assert_eq!(draft["header"]["operation"], "ACCOUNTABLE_ISSUE");
    assert_eq!(draft["header"]["amount"], "1800.00");
    assert_eq!(draft["header"]["employee"], json!(f.employee));
    let mut draft = draft;
    draft["date"] = json!("2026-03-06");
    f.t.save_doc(draft, true);
    assert_eq!(f.accountable("2026-03-31"), a("0.00"));

    // Excess per diem for payroll.
    let excess = f.t.ok(
        "cash.accountableExcess.list",
        json!({"org": f.org, "from": "2026-03-01", "to": "2026-03-31"}),
    );
    assert_eq!(
        excess,
        json!([{"docId": rid, "number": "АЗ-000001", "date": "2026-03-06",
                "employee": f.employee, "employee$": "Іваненко Іван Іванович", "amount": "405.90"}])
    );
    // The report based on the issue picks the employee.
    let draft = f.t.ok(
        "doc.new",
        json!({"type": "cash.advance_report", "org": f.org, "basedOn": issue}),
    );
    assert_eq!(draft["header"]["employee"], json!(f.employee));
    assert_eq!(
        draft["header"]["perDiemExpense"]["analytics"]["expense_item"],
        json!(f.id_of("expense_item", "per_diem"))
    );
}

#[test]
fn advance_report_remainder_is_returned_to_the_cash_desk() {
    let mut f = Fx::new();
    f.open_money("0", "5000.00");
    f.post(
        "cash.expense",
        "2026-03-01",
        json!({"operation": "ACCOUNTABLE_ISSUE", "employee": f.employee, "amount": "1000"}),
    );
    let rid = f.t.post_doc(
        "cash.advance_report",
        f.org,
        "2026-03-05",
        json!({"employee": f.employee}),
        json!({"expenses": [{"description": "Пальне", "expense": {"account": "93"}, "amount": "350.50"}]}),
    );
    // 1000.00 − 350.50 = 649.50 to return
    let report = f.t.ok("doc.get", json!({"id": rid}));
    assert_eq!(report["totals"]["remainder"], "649.50");
    assert_eq!(triples(&f.t, rid), vec![tr("93", "372", "350.50")]);
    let draft = f.t.ok(
        "doc.new",
        json!({"type": "cash.receipt", "org": f.org, "basedOn": rid}),
    );
    assert_eq!(draft["header"]["operation"], "ACCOUNTABLE_RETURN");
    assert_eq!(draft["header"]["amount"], "649.50");
    let mut draft = draft;
    draft["date"] = json!("2026-03-05");
    f.t.save_doc(draft, true);
    assert_eq!(f.accountable("2026-03-31"), a("0.00"));
    // No per diem → no excess.
    let excess = f.t.ok(
        "cash.accountableExcess.list",
        json!({"org": f.org, "from": "2026-03-01", "to": "2026-03-31"}),
    );
    assert_eq!(excess, json!([]));
}

#[test]
fn per_diem_within_the_norm_has_no_excess() {
    let mut f = Fx::new();
    let doc = f.t.save_doc(
        f.t.doc_json(
            "cash.advance_report",
            f.org,
            "2026-03-10",
            json!({"employee": f.employee, "perDiemDays": 2, "perDiemRate": "864.70"}),
            json!({}),
        ),
        true,
    );
    // 2 × 864.70 = 1729.40, exactly the norm
    assert_eq!(doc["header"]["perDiemAmount"], "1729.40");
    assert_eq!(doc["header"]["excessPerDiem"], "0.00");
    // 2025 norm is 800.00: (900.00 − 800.00) × 1 = 100.00
    let doc = f.t.save_doc(
        f.t.doc_json(
            "cash.advance_report",
            f.org,
            "2026-01-10",
            json!({"employee": f.employee, "tripFrom": "2025-12-31", "tripTo": "2025-12-31",
                   "perDiemRate": "900"}),
            json!({}),
        ),
        false,
    );
    assert_eq!(doc["header"]["perDiemNorm"], "800.00");
    assert_eq!(doc["header"]["excessPerDiem"], "100.00");
}

#[test]
fn advance_report_validation() {
    let mut f = Fx::new();
    let wh = f.t.warehouse("Склад");
    let err = f.t.err(
        "doc.save",
        json!({"doc": f.t.doc_json("cash.advance_report", f.org, "2026-03-06",
            json!({"employee": f.employee, "tripFrom": "2026-03-05", "tripTo": "2026-03-04"}),
            json!({"expenses": [
                {"description": "Готель", "expense": {"account": "92"}, "amount": "100", "vatAmount": "100"},
                {"description": "Товар", "expense": {"account": "281"}, "warehouse": wh, "amount": "10"},
                {"description": "Каса", "expense": {"account": "301"}, "amount": "10"},
                {"description": "Нуль", "expense": {"account": "92"}, "amount": "0"}
            ]})), "post": true}),
    );
    assert_eq!(err.code, 1001);
    let fields: Vec<String> = err.data["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["field"].as_str().unwrap().to_string())
        .collect();
    for expected in [
        "tripTo",
        "expenses[0].vatAmount",
        "expenses[0].counterparty",
        "expenses[1].item",
        "expenses[1].qty",
        "expenses[2].expense.account",
        "expenses[3].amount",
    ] {
        assert!(
            fields.contains(&expected.to_string()),
            "{expected} not in {fields:?}"
        );
    }
    // an empty report
    let err = f.t.err(
        "doc.save",
        json!({"doc": f.t.doc_json("cash.advance_report", f.org, "2026-03-06",
            json!({"employee": f.employee}), json!({})), "post": true}),
    );
    assert!(
        err.message.contains("Додайте хоча б одну витрату"),
        "{}",
        err.message
    );
}

#[test]
fn unposting_the_report_restores_the_accountable_balance() {
    let mut f = Fx::new();
    f.open_money("0", "1000.00");
    f.post(
        "cash.expense",
        "2026-03-01",
        json!({"operation": "ACCOUNTABLE_ISSUE", "employee": f.employee, "amount": "500"}),
    );
    let rid = f.t.post_doc(
        "cash.advance_report",
        f.org,
        "2026-03-05",
        json!({"employee": f.employee}),
        json!({"expenses": [{"description": "Таксі", "expense": {"account": "92"}, "amount": "120"}]}),
    );
    assert_eq!(f.accountable("2026-03-31"), a("380.00"));
    f.t.ok("doc.unpost", json!({"id": rid}));
    assert_eq!(f.accountable("2026-03-31"), a("500.00"));
    f.t.ok("doc.markDeleted", json!({"id": rid, "mark": true}));
    let err = f.t.err("doc.post", json!({"id": rid}));
    assert_eq!(err.code, 1001);
}
