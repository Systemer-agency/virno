//! «Надходження на банківський рахунок» and «Списання з банківського рахунку» over RPC.

use crate::common::*;
use engine::prelude::*;
use pretty_assertions::assert_eq;

// ---- customer payments: debt / advance split ---------------------------------------------

#[test]
fn customer_payment_above_debt_is_split_into_debt_and_advance() {
    let mut f = Fx::new();
    f.sale("2026-03-01", "1000.00");
    let doc = f.post_json(
        "cash.bank_receipt",
        "2026-03-05",
        json!({"operation": "CUSTOMER_PAYMENT", "counterparty": f.customer, "contract": f.sale,
               "amount": "1500"}),
    );
    let id = id(&doc["id"]);
    // Debt 1000.00 → Дт 311 Кт 361 1000.00; the rest 1500.00 − 1000.00 = 500.00 → Кт 681; the VAT
    // of the advance (ПКУ п. 187.1): 1500.00 × 20 / 120 = 250.00 × 500 / 1500 = 83.33 → Дт 643 Кт
    // 641.
    assert_eq!(
        triples(&f.t, id),
        vec![
            tr("311", "361", "1000.00"),
            tr("311", "681", "500.00"),
            tr("643", "641", "83.33")
        ]
    );
    // VAT in the payment: 1500.00 × 20 / 120 = 250.00
    assert_eq!(doc["header"]["vatAmount"], "250.00");
    assert_eq!(doc["totals"]["debt"], "1000.00");
    assert_eq!(doc["totals"]["advance"], "500.00");
    assert_eq!(doc["totals"]["total"], "1500.00");
    assert_eq!(doc["number"], "НР-000001");
    // settlements: +1000.00 − 1500.00 = −500.00 (advance received)
    assert_eq!(f.customer_balance("2026-03-31"), a("-500.00"));
    assert_eq!(f.t.net(f.org, "361", "2026-03-31"), a("0.00"));
    assert_eq!(f.t.net(f.org, "681", "2026-03-31"), a("-500.00"));
    assert_eq!(f.cash_balance("BANK", f.bank, "2026-03-31"), a("1500.00"));
    // subconto: bank account and the cash-flow items of each part
    let e = f.t.entries(id);
    let receipts = f.id_of("cash_flow_item", "customer_receipts").to_string();
    let advances = f.id_of("cash_flow_item", "advances_received").to_string();
    assert_eq!(e[0].entry.dr_sub[0], Some(f.bank.to_string()));
    assert_eq!(e[0].entry.dr_sub[1], Some(receipts));
    assert_eq!(e[1].entry.dr_sub[1], Some(advances));
    assert_eq!(
        e[0].entry.cr_sub[..2].to_vec(),
        vec![Some(f.customer.to_string()), Some(f.sale.to_string())]
    );
    // First event for VAT: out / payment on the whole amount.
    let ev = f.movements(id, "vat_events");
    assert_eq!(ev.len(), 1);
    assert_eq!(ev[0].row.dim("direction"), Some("OUT"));
    assert_eq!(ev[0].row.dim("event"), Some("PAYMENT"));
    assert_eq!(ev[0].row.amount("amountWithVat").unwrap(), a("1500.00"));
    assert_eq!(ev[0].row.amount("vatAmount").unwrap(), a("250.00"));
    assert_eq!(ev[0].row.int("rateBp").unwrap(), 2000);
}

#[test]
fn partial_payment_only_reduces_the_debt() {
    let mut f = Fx::new();
    f.sale("2026-03-01", "1000.00");
    let id = f.post(
        "cash.bank_receipt",
        "2026-03-05",
        json!({"counterparty": f.customer, "contract": f.sale, "amount": "400.00"}),
    );
    assert_eq!(triples(&f.t, id), vec![tr("311", "361", "400.00")]);
    // 1000.00 − 400.00 = 600.00 still owed
    assert_eq!(f.customer_balance("2026-03-31"), a("600.00"));
}

#[test]
fn prepayment_without_debt_is_an_advance() {
    let mut f = Fx::new();
    let id = f.post(
        "cash.bank_receipt",
        "2026-03-05",
        json!({"counterparty": f.customer, "contract": f.sale, "amount": "1200.00"}),
    );
    // The VAT of the advance: 1200.00 × 20 / 120 = 200.00.
    assert_eq!(
        triples(&f.t, id),
        vec![tr("311", "681", "1200.00"), tr("643", "641", "200.00")]
    );
    // A later payment while an advance is open is an advance as well.
    let id2 = f.post(
        "cash.bank_receipt",
        "2026-03-06",
        json!({"counterparty": f.customer, "contract": f.sale, "amount": "300.00"}),
    );
    // 300.00 × 20 / 120 = 50.00
    assert_eq!(
        triples(&f.t, id2),
        vec![tr("311", "681", "300.00"), tr("643", "641", "50.00")]
    );
    // −1200.00 − 300.00 = −1500.00
    assert_eq!(f.customer_balance("2026-03-31"), a("-1500.00"));
}

#[test]
fn split_uses_the_balance_at_the_document_moment() {
    let mut f = Fx::new();
    // The sale is dated after the payment: on 03-05 nothing is owed yet.
    f.sale("2026-03-10", "1000.00");
    let id = f.post(
        "cash.bank_receipt",
        "2026-03-05",
        json!({"counterparty": f.customer, "contract": f.sale, "amount": "1000.00"}),
    );
    // The VAT of the advance: 1000.00 × 20 / 120 = 166.67.
    assert_eq!(
        triples(&f.t, id),
        vec![tr("311", "681", "1000.00"), tr("643", "641", "166.67")]
    );
    // After the sale the balance is 0 (advance 1000 offset by the shipment in settlements).
    assert_eq!(f.customer_balance("2026-03-31"), a("0.00"));
    // Reposting after moving the payment past the sale turns it into a debt payment.
    let mut doc = f.t.ok("doc.get", json!({"id": id}));
    doc["date"] = json!("2026-03-12");
    let saved = f.t.save_doc(doc, false);
    assert_eq!(saved["status"], "POSTED");
    assert_eq!(triples(&f.t, id), vec![tr("311", "361", "1000.00")]);
}

#[test]
fn repost_replaces_movements_and_unpost_removes_them() {
    let mut f = Fx::new();
    f.sale("2026-03-01", "1000.00");
    let doc = f.post_json(
        "cash.bank_receipt",
        "2026-03-05",
        json!({"counterparty": f.customer, "contract": f.sale, "amount": "700.00"}),
    );
    let id = id(&doc["id"]);
    let mut edited = doc.clone();
    edited["header"]["amount"] = json!("1300.00");
    f.t.save_doc(edited, false);
    // 1300.00 = 1000.00 debt + 300.00 advance; VAT of the advance 300.00 × 20 / 120 = 50.00
    assert_eq!(
        triples(&f.t, id),
        vec![
            tr("311", "361", "1000.00"),
            tr("311", "681", "300.00"),
            tr("643", "641", "50.00")
        ]
    );
    assert_eq!(f.cash_balance("BANK", f.bank, "2026-03-31"), a("1300.00"));
    f.t.ok("doc.unpost", json!({"id": id}));
    assert!(f.t.entries(id).is_empty());
    assert_eq!(f.cash_balance("BANK", f.bank, "2026-03-31"), a("0.00"));
    assert_eq!(f.customer_balance("2026-03-31"), a("1000.00"));
}

#[test]
fn recalc_previews_the_split_without_saving() {
    let mut f = Fx::new();
    f.sale("2026-03-01", "800.00");
    let doc = f.money(
        "cash.bank_receipt",
        "2026-03-05",
        json!({"operation": "CUSTOMER_PAYMENT", "counterparty": f.customer, "contract": f.sale,
               "amount": "1000"}),
    );
    let r = f.t.ok("doc.recalculate", json!({"doc": doc}));
    // 800.00 covers the debt, 1000.00 − 800.00 = 200.00 advance; VAT 1000 / 6 = 166.67
    assert_eq!(r["totals"]["debt"], "800.00");
    assert_eq!(r["totals"]["advance"], "200.00");
    assert_eq!(r["header"]["vatAmount"], "166.67");
    assert_eq!(r["header"]["amountUah"], "1000.00");
    let list = f.t.ok("doc.list", json!({"types": ["cash.bank_receipt"]}));
    assert_eq!(list["total"], 0);
}

#[test]
fn vat_events_follow_payer_status_and_rate() {
    let mut f = Fx::new();
    // Exempt rate: no VAT, the first event of the exempt supply without VAT (п. 187.1 «а», 201.7
    // ПКУ).
    let id = f.post(
        "cash.bank_receipt",
        "2026-03-05",
        json!({"counterparty": f.customer, "contract": f.sale, "amount": "100", "vatRate": "EXEMPT"}),
    );
    let ev = f.movements(id, "vat_events");
    assert_eq!(ev.len(), 1);
    assert_eq!(ev[0].row.amount("amountWithVat").unwrap(), a("100.00"));
    assert_eq!(ev[0].row.amount("vatAmount").unwrap(), a("0.00"));
    assert!(f.t.doc(id).header.get("vatAmount").is_none());
    // 7%: 107.00 × 7 / 107 = 7.00
    let id = f.post(
        "cash.bank_receipt",
        "2026-03-05",
        json!({"counterparty": f.customer, "contract": f.sale, "amount": "107", "vatRate": "7"}),
    );
    let ev = f.movements(id, "vat_events");
    assert_eq!(ev[0].row.amount("vatAmount").unwrap(), a("7.00"));
    assert_eq!(ev[0].row.int("rateBp").unwrap(), 700);

    // An organization that is not a VAT payer writes no events.
    let mut t = app();
    let org = t.catalog(
        "organization",
        "ФОП Петренко",
        json!({"edrpou": "1234567890", "vatPayer": false, "taxSystem": "SINGLE_3"}),
    );
    let bank = t.catalog(
        "bank_account",
        "Рахунок",
        json!({"org": org, "iban": ORG_IBAN}),
    );
    let cp = t.counterparty("Покупець");
    let contract = t.contract(org, engine::typed::Ref::new(cp), "SALE");
    let id = t.post_doc(
        "cash.bank_receipt",
        org,
        "2026-03-05",
        json!({"bankAccount": bank, "counterparty": cp, "contract": contract, "amount": "600"}),
        json!({}),
    );
    let ev = t.read(|ctx| ctx.recorder_movements(&id));
    assert!(ev.iter().all(|m| m.register != "vat_events"));
}

#[test]
fn customer_payment_requires_a_matching_contract() {
    let mut f = Fx::new();
    // On save, a blank contract gets the customer's main contract (the default operation «Оплата
    // від покупця»), so the error tested is a contract that does not match.
    let err = f.post_err(
        "cash.bank_receipt",
        "2026-03-05",
        json!({"operation": "CUSTOMER_PAYMENT", "counterparty": f.customer, "contract": f.purchase, "amount": "100"}),
    );
    assert_eq!(err.code, 1001);
    assert!(
        err.data["messages"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["field"] == "contract")
    );
    // contract of another counterparty
    let err = f.post_err(
        "cash.bank_receipt",
        "2026-03-05",
        json!({"counterparty": f.customer, "contract": f.purchase, "amount": "100"}),
    );
    let text = err.message;
    assert!(text.contains("укладено з іншим контрагентом"), "{text}");
    // The contract field gets one message (choice conditions); for a contract of the same
    // counterparty it is about the kind.
    let wrong_kind = f.t.catalog(
        "contract",
        "Договір постачання №8",
        json!({"org": f.org, "counterparty": f.customer, "kind": "PURCHASE"}),
    );
    let err = f.post_err(
        "cash.bank_receipt",
        "2026-03-05",
        json!({"counterparty": f.customer, "contract": wrong_kind, "amount": "100"}),
    );
    let text = err.message;
    assert!(text.contains("потребує договору з покупцем"), "{text}");
    // Zero amount and unknown operation.
    let err = f.post_err(
        "cash.bank_receipt",
        "2026-03-05",
        json!({"counterparty": f.customer, "contract": f.sale, "amount": "0"}),
    );
    assert!(
        err.message.contains("Сума має бути більшою за нуль"),
        "{}",
        err.message
    );
    let err = f.post_err(
        "cash.bank_receipt",
        "2026-03-05",
        json!({"operation": "TAX_PAYMENT", "amount": "10"}),
    );
    assert_eq!(err.code, 1001);
    assert_eq!(err.data["messages"][0]["field"], "operation");
}

#[test]
fn bank_account_of_another_org_is_rejected() {
    let mut f = Fx::new();
    let other = f.t.org("ТОВ «Інша»");
    let foreign_bank = f.t.catalog(
        "bank_account",
        "Чужий рахунок",
        json!({"org": other, "iban": USD_IBAN}),
    );
    let err = f.post_err(
        "cash.bank_receipt",
        "2026-03-05",
        json!({"bankAccount": foreign_bank, "operation": "OTHER", "corrAccount": "719", "amount": "10"}),
    );
    assert!(
        err.message.contains("належить іншій організації"),
        "{}",
        err.message
    );
}

#[test]
fn locked_period_is_refused() {
    let mut f = Fx::new();
    f.t.set_lock(f.org, Some("2026-03-31"));
    let err = f.post_err(
        "cash.bank_receipt",
        "2026-03-05",
        json!({"counterparty": f.customer, "contract": f.sale, "amount": "100"}),
    );
    assert_eq!(err.code, 1002);
}

// ---- supplier payments ---------------------------------------------------------------------

#[test]
fn supplier_payment_is_split_and_writes_input_vat_event() {
    let mut f = Fx::new();
    f.open_money("5000.00", "0");
    f.purchase("2026-03-01", "800.00");
    let id = f.post(
        "cash.bank_payment",
        "2026-03-05",
        json!({"operation": "SUPPLIER_PAYMENT", "counterparty": f.supplier, "contract": f.purchase,
               "amount": "1000.00"}),
    );
    // Debt 800.00 → Дт 631; 1000.00 − 800.00 = 200.00 → Дт 371 (advance paid).
    assert_eq!(
        triples(&f.t, id),
        vec![tr("631", "311", "800.00"), tr("371", "311", "200.00")]
    );
    // 800.00 − 1000.00 = −200.00
    assert_eq!(f.supplier_balance("2026-03-31"), a("-200.00"));
    // 5000.00 − 1000.00 = 4000.00
    assert_eq!(f.cash_balance("BANK", f.bank, "2026-03-31"), a("4000.00"));
    let ev = f.movements(id, "vat_events");
    assert_eq!(ev.len(), 1);
    assert_eq!(ev[0].row.dim("direction"), Some("IN"));
    // 1000.00 × 20 / 120 = 166.666… → 166.67
    assert_eq!(ev[0].row.amount("vatAmount").unwrap(), a("166.67"));
    let e = f.t.entries(id);
    assert_eq!(
        e[0].entry.cr_sub[1],
        Some(f.id_of("cash_flow_item", "supplier_payments").to_string())
    );
}

#[test]
fn payment_to_a_non_vat_supplier_has_no_vat_event() {
    let mut f = Fx::new();
    f.open_money("1000.00", "0");
    let cp = f.t.counterparty("ФОП без ПДВ");
    let contract = f.t.contract(f.org, engine::typed::Ref::new(cp), "PURCHASE");
    let id = f.post(
        "cash.bank_payment",
        "2026-03-05",
        json!({"counterparty": cp, "contract": contract, "amount": "100"}),
    );
    assert_eq!(triples(&f.t, id), vec![tr("371", "311", "100.00")]);
    assert!(f.movements(id, "vat_events").is_empty());
}

#[test]
fn negative_bank_balance_is_refused() {
    let mut f = Fx::new();
    f.open_money("500.00", "0");
    let err = f.post_err(
        "cash.bank_payment",
        "2026-03-05",
        json!({"counterparty": f.supplier, "contract": f.purchase, "amount": "500.01"}),
    );
    // 500.00 − 500.01 = −0.01
    assert_eq!(err.code, 1003);
    assert_eq!(err.data["register"], "cash");
    assert!(err.message.contains("-0,01"), "{}", err.message);
    // Exactly the balance is fine.
    f.post(
        "cash.bank_payment",
        "2026-03-05",
        json!({"counterparty": f.supplier, "contract": f.purchase, "amount": "500.00"}),
    );
    assert_eq!(f.cash_balance("BANK", f.bank, "2026-03-31"), a("0.00"));
}

#[test]
fn refunds_reduce_advances_first() {
    let mut f = Fx::new();
    f.open_money("10000.00", "0");
    // customer: debt 1000, paid 1500 → advance 500; refund 700 = 500 advance + 200 new debt
    f.sale("2026-03-01", "1000.00");
    f.post(
        "cash.bank_receipt",
        "2026-03-02",
        json!({"counterparty": f.customer, "contract": f.sale, "amount": "1500"}),
    );
    let r = f.post(
        "cash.bank_payment",
        "2026-03-03",
        json!({"operation": "CUSTOMER_REFUND", "counterparty": f.customer, "contract": f.sale,
               "amount": "700"}),
    );
    assert_eq!(
        triples(&f.t, r),
        vec![
            tr("681", "311", "500.00"),
            tr("361", "311", "200.00"),
            // The VAT of the refunded advance, 500 × 20 / 120 = 83,33, goes from «ПДВ авансу» to
            // «зменшення, що чекає реєстрації РК».
            tr("643", "643", "83.33"),
        ]
    );
    // −500.00 + 700.00 = 200.00
    assert_eq!(f.customer_balance("2026-03-31"), a("200.00"));
    // п. 192.1 ПКУ: the refund lowers the first-event payments (out/payment, expense); 700.00 × 20
    // / 120 = 116.666… → 116.67
    let ev = f.movements(r, "vat_events");
    assert_eq!(ev.len(), 1);
    assert_eq!(ev[0].sign, -1);
    assert_eq!(ev[0].row.dim("direction"), Some("OUT"));
    assert_eq!(ev[0].row.dim("event"), Some("PAYMENT"));
    assert_eq!(ev[0].row.amount("amountWithVat").unwrap(), a("700.00"));
    assert_eq!(ev[0].row.amount("vatAmount").unwrap(), a("116.67"));

    // supplier: debt 800, paid 1000 → advance 200; refund 300 = 200 advance + 100
    f.purchase("2026-03-01", "800.00");
    f.post(
        "cash.bank_payment",
        "2026-03-02",
        json!({"counterparty": f.supplier, "contract": f.purchase, "amount": "1000"}),
    );
    let r = f.post(
        "cash.bank_receipt",
        "2026-03-03",
        json!({"operation": "SUPPLIER_REFUND", "counterparty": f.supplier, "contract": f.purchase,
               "amount": "300"}),
    );
    assert_eq!(
        triples(&f.t, r),
        vec![tr("311", "371", "200.00"), tr("311", "631", "100.00")]
    );
    // −200.00 + 300.00 = 100.00
    assert_eq!(f.supplier_balance("2026-03-31"), a("100.00"));
    // The VAT-paying supplier returned money: in/payment, expense; 300.00 / 6 = 50.00.
    let ev = f.movements(r, "vat_events");
    assert_eq!(ev.len(), 1);
    assert_eq!(ev[0].sign, -1);
    assert_eq!(ev[0].row.dim("direction"), Some("IN"));
    assert_eq!(ev[0].row.amount("amountWithVat").unwrap(), a("300.00"));
    assert_eq!(ev[0].row.amount("vatAmount").unwrap(), a("50.00"));
}

#[test]
fn refund_is_based_on_the_receipt() {
    let mut f = Fx::new();
    let rid = f.post(
        "cash.bank_receipt",
        "2026-03-02",
        json!({"counterparty": f.customer, "contract": f.sale, "amount": "250"}),
    );
    let draft = f.t.ok(
        "doc.new",
        json!({"type": "cash.bank_payment", "org": f.org, "basedOn": rid}),
    );
    assert_eq!(draft["header"]["operation"], "CUSTOMER_REFUND");
    assert_eq!(draft["header"]["counterparty"], json!(f.customer));
    assert_eq!(draft["header"]["contract"], json!(f.sale));
    assert_eq!(draft["header"]["amount"], "250.00");
    assert_eq!(draft["header"]["bankAccount"], json!(f.bank));
    assert_eq!(draft["basedOn"], json!(rid));
}

// ---- other operations --------------------------------------------------------------------

#[test]
fn tax_salary_fee_and_accountable_payments() {
    let mut f = Fx::new();
    f.open_money("10000.00", "0");
    let vat = f.id_of("tax", "vat");
    let tax = f.post(
        "cash.bank_payment",
        "2026-03-10",
        json!({"operation": "TAX_PAYMENT", "tax": vat, "amount": "1500"}),
    );
    assert_eq!(triples(&f.t, tax), vec![tr("641", "311", "1500.00")]);
    assert_eq!(f.t.entries(tax)[0].entry.dr_sub[0], Some(vat.to_string()));
    let esv = f.id_of("tax", "esv");
    // The ЄСВ of an employer is paid to the account of ГУ ДПС у м. Києві the program seeds.
    let tax2 = f.post(
        "cash.bank_payment",
        "2026-03-10",
        json!({"operation": "TAX_PAYMENT", "tax": esv, "amount": "200"}),
    );
    assert_eq!(triples(&f.t, tax2), vec![tr("651", "311", "200.00")]);

    let salary = f.post(
        "cash.bank_payment",
        "2026-03-11",
        json!({"operation": "SALARY_PAYMENT", "employee": f.employee, "amount": "5000"}),
    );
    assert_eq!(triples(&f.t, salary), vec![tr("661", "311", "5000.00")]);
    assert_eq!(
        f.t.entries(salary)[0].entry.dr_sub[0],
        Some(f.employee.to_string())
    );

    let fee = f.post(
        "cash.bank_payment",
        "2026-03-31",
        json!({"operation": "BANK_FEE", "amount": "150"}),
    );
    assert_eq!(triples(&f.t, fee), vec![tr("92", "311", "150.00")]);
    assert_eq!(
        f.t.entries(fee)[0].entry.dr_sub[0],
        Some(f.id_of("expense_item", "bank_fees").to_string())
    );

    let adv = f.post(
        "cash.bank_payment",
        "2026-03-12",
        json!({"operation": "ACCOUNTABLE_ISSUE", "employee": f.employee, "amount": "700"}),
    );
    assert_eq!(triples(&f.t, adv), vec![tr("372", "311", "700.00")]);
    assert_eq!(f.accountable("2026-03-31"), a("700.00"));
    // 10000 − 1500 − 200 − 5000 − 150 − 700 = 2450.00
    assert_eq!(f.cash_balance("BANK", f.bank, "2026-03-31"), a("2450.00"));

    // Missing analytics are reported together.
    let err = f.post_err(
        "cash.bank_payment",
        "2026-03-12",
        json!({"operation": "SALARY_PAYMENT", "amount": "1"}),
    );
    assert_eq!(err.data["messages"][0]["field"], "employee");
    let err = f.post_err(
        "cash.bank_payment",
        "2026-03-12",
        json!({"operation": "TAX_PAYMENT", "amount": "1"}),
    );
    assert_eq!(err.data["messages"][0]["field"], "tax");
}

#[test]
fn vat_account_topup_moves_money_between_own_accounts() {
    let mut f = Fx::new();
    f.open_money("3000.00", "0");
    let id = f.post(
        "cash.bank_payment",
        "2026-03-15",
        json!({"operation": "VAT_ACCOUNT_TOPUP", "targetBankAccount": f.sea, "amount": "2000"}),
    );
    // The СЕА account is subaccount 315 (Інструкція № 291, рах. 31).
    assert_eq!(triples(&f.t, id), vec![tr("315", "311", "2000.00")]);
    let e = &f.t.entries(id)[0].entry;
    assert_eq!(e.dr_sub[0], Some(f.sea.to_string()));
    assert_eq!(e.cr_sub[0], Some(f.bank.to_string()));
    // 3000.00 − 2000.00 = 1000.00 on the current account, 2000.00 on СЕА
    assert_eq!(f.cash_balance("BANK", f.bank, "2026-03-31"), a("1000.00"));
    assert_eq!(f.cash_balance("BANK", f.sea, "2026-03-31"), a("2000.00"));
    // From СЕА only VAT can be paid.
    let pdfo = f.id_of("tax", "pdfo");
    let err = f.post_err(
        "cash.bank_payment",
        "2026-03-16",
        json!({"bankAccount": f.sea, "operation": "TAX_PAYMENT", "tax": pdfo, "amount": "10"}),
    );
    assert!(err.message.contains("лише ПДВ"), "{}", err.message);
    let err = f.post_err(
        "cash.bank_payment",
        "2026-03-16",
        json!({"bankAccount": f.sea, "counterparty": f.supplier, "contract": f.purchase, "amount": "10"}),
    );
    assert!(
        err.message
            .contains("недоступна для електронного рахунку в СЕА ПДВ"),
        "{}",
        err.message
    );
    let vat = f.id_of("tax", "vat");
    let ok = f.post(
        "cash.bank_payment",
        "2026-03-16",
        json!({"bankAccount": f.sea, "operation": "TAX_PAYMENT", "tax": vat, "amount": "1500"}),
    );
    assert_eq!(triples(&f.t, ok), vec![tr("641", "315", "1500.00")]);
    // 2000.00 − 1500.00 = 500.00
    assert_eq!(f.cash_balance("BANK", f.sea, "2026-03-31"), a("500.00"));
}

#[test]
fn transfer_validation() {
    let mut f = Fx::new();
    f.open_money("3000.00", "0");
    let deposit = f.t.catalog(
        "bank_account",
        "Депозит",
        json!({"org": f.org, "iban": "UA263000010000026005000000004", "kind": "DEPOSIT"}),
    );
    // top-up must target СЕА
    let err = f.post_err(
        "cash.bank_payment",
        "2026-03-15",
        json!({"operation": "VAT_ACCOUNT_TOPUP", "targetBankAccount": deposit, "amount": "10"}),
    );
    assert!(
        err.message.contains("не є електронним рахунком у СЕА ПДВ"),
        "{}",
        err.message
    );
    // the same account
    let err = f.post_err(
        "cash.bank_payment",
        "2026-03-15",
        json!({"operation": "OWN_TRANSFER", "targetBankAccount": f.bank, "amount": "10"}),
    );
    assert!(err.message.contains("збігається"), "{}", err.message);
    // Own transfer to the deposit: Дт 313 Кт 311.
    let id = f.post(
        "cash.bank_payment",
        "2026-03-15",
        json!({"operation": "OWN_TRANSFER", "targetBankAccount": deposit, "amount": "1000"}),
    );
    assert_eq!(triples(&f.t, id), vec![tr("313", "311", "1000.00")]);
    assert_eq!(f.cash_balance("BANK", deposit, "2026-03-31"), a("1000.00"));
    // currency mismatch
    let usd = f.t.currency("USD");
    let usd_acc = f.t.catalog(
        "bank_account",
        "Валютний",
        json!({"org": f.org, "iban": USD_IBAN, "currency": usd}),
    );
    f.t.set_rate("USD", "2026-03-01", "41");
    let err = f.post_err(
        "cash.bank_payment",
        "2026-03-15",
        json!({"operation": "OWN_TRANSFER", "targetBankAccount": usd_acc, "amount": "10"}),
    );
    assert!(err.message.contains("Купівля валюти"), "{}", err.message);
}

#[test]
fn loans_cash_transit_and_other_operations() {
    let mut f = Fx::new();
    let bank_cp = f.t.counterparty("АТ «Демо Банк»");
    let loan = f.post(
        "cash.bank_receipt",
        "2026-03-01",
        json!({"operation": "LOAN", "counterparty": bank_cp, "amount": "50000"}),
    );
    assert_eq!(triples(&f.t, loan), vec![tr("311", "601", "50000.00")]);
    let long = f.post(
        "cash.bank_receipt",
        "2026-03-01",
        json!({"operation": "LOAN", "counterparty": bank_cp, "corrAccount": "501", "amount": "1000"}),
    );
    assert_eq!(triples(&f.t, long), vec![tr("311", "501", "1000.00")]);
    let err = f.post_err(
        "cash.bank_receipt",
        "2026-03-01",
        json!({"operation": "LOAN", "counterparty": bank_cp, "corrAccount": "361", "amount": "1"}),
    );
    assert!(err.message.contains("класу 50 або 60"), "{}", err.message);
    let repay = f.post(
        "cash.bank_payment",
        "2026-03-20",
        json!({"operation": "LOAN_REPAYMENT", "counterparty": bank_cp, "amount": "10000"}),
    );
    assert_eq!(triples(&f.t, repay), vec![tr("601", "311", "10000.00")]);
    // Cash withdrawal through 333 and the cash receipt that closes it.
    let w = f.post(
        "cash.bank_payment",
        "2026-03-21",
        json!({"operation": "CASH_WITHDRAWAL", "amount": "3000"}),
    );
    assert_eq!(triples(&f.t, w), vec![tr("333", "311", "3000.00")]);
    let r = f.post(
        "cash.receipt",
        "2026-03-21",
        json!({"operation": "BANK_WITHDRAWAL", "amount": "3000", "receivedFrom": "Касир"}),
    );
    assert_eq!(triples(&f.t, r), vec![tr("301", "333", "3000.00")]);
    assert_eq!(f.t.net(f.org, "333", "2026-03-31"), a("0.00"));
    // deposit back through 333
    let d = f.post(
        "cash.expense",
        "2026-03-22",
        json!({"operation": "BANK_DEPOSIT", "amount": "1000"}),
    );
    assert_eq!(triples(&f.t, d), vec![tr("333", "301", "1000.00")]);
    let dr = f.post(
        "cash.bank_receipt",
        "2026-03-22",
        json!({"operation": "CASH_DEPOSIT", "amount": "1000"}),
    );
    assert_eq!(triples(&f.t, dr), vec![tr("311", "333", "1000.00")]);
    // Other income with subconto: Дт 311 Кт 719 (income item).
    let other_item = f.id_of("income_item", "other");
    let o = f.post(
        "cash.bank_receipt",
        "2026-03-25",
        json!({"operation": "OTHER", "corrAccount": "719", "corrSub1": other_item, "amount": "12.34"}),
    );
    assert_eq!(triples(&f.t, o), vec![tr("311", "719", "12.34")]);
    assert_eq!(
        f.t.entries(o)[0].entry.cr_sub[0],
        Some(other_item.to_string())
    );
    let err = f.post_err(
        "cash.bank_receipt",
        "2026-03-25",
        json!({"operation": "OTHER", "amount": "1"}),
    );
    assert_eq!(err.data["messages"][0]["field"], "corrAccount");
    let err = f.post_err(
        "cash.bank_receipt",
        "2026-03-25",
        json!({"operation": "OTHER", "corrAccount": "36", "amount": "1"}),
    );
    assert!(err.message.contains("має субрахунки"), "{}", err.message);
    // 50000 + 1000 − 10000 − 3000 + 1000 + 12.34 = 39012.34
    assert_eq!(f.cash_balance("BANK", f.bank, "2026-03-31"), a("39012.34"));
    // 3000 − 1000 = 2000.00 in the cash desk
    assert_eq!(f.cash_balance("CASH", f.cash, "2026-03-31"), a("2000.00"));
}

#[test]
fn based_on_trade_documents_fills_the_payment() {
    let mut f = Fx::new();
    let inv = f.t.save_doc(
        f.t.doc_json(
            "trade.customer_invoice",
            f.org,
            "2026-03-02",
            json!({"counterparty": f.customer, "contract": f.sale, "amount": "960"}),
            json!({}),
        ),
        false,
    );
    let inv_id = id(&inv["id"]);
    let draft = f.t.ok(
        "doc.new",
        json!({"type": "cash.bank_receipt", "org": f.org, "basedOn": inv_id}),
    );
    assert_eq!(draft["header"]["operation"], "CUSTOMER_PAYMENT");
    assert_eq!(draft["header"]["amount"], "960.00");
    assert_eq!(draft["header"]["invoice"], json!(inv_id));
    assert_eq!(draft["header"]["contract"], json!(f.sale));
    assert!(
        draft["header"]["purpose"]
            .as_str()
            .unwrap()
            .contains("РП-000001")
    );
    // 960.00 × 20 / 120 = 160.00
    assert_eq!(draft["header"]["vatAmount"], "160.00");
    let pr = f.purchase("2026-03-03", "480");
    let draft = f.t.ok(
        "doc.new",
        json!({"type": "cash.bank_payment", "org": f.org, "basedOn": pr}),
    );
    assert_eq!(draft["header"]["operation"], "SUPPLIER_PAYMENT");
    assert_eq!(draft["header"]["counterparty"], json!(f.supplier));
    assert_eq!(draft["header"]["amount"], "480.00");
    let err = f.t.err(
        "doc.new",
        json!({"type": "cash.bank_receipt", "org": f.org, "basedOn": pr}),
    );
    assert_eq!(err.code, 1001);
}

#[test]
fn single_contract_is_picked_automatically() {
    let mut f = Fx::new();
    // The invoice has no contract: the only sale contract of the customer is used.
    let inv = f.t.save_doc(
        f.t.doc_json(
            "trade.customer_invoice",
            f.org,
            "2026-03-02",
            json!({"counterparty": f.customer, "amount": "1"}),
            json!({}),
        ),
        false,
    );
    let draft = f.t.ok(
        "doc.new",
        json!({"type": "cash.receipt", "org": f.org, "basedOn": id(&inv["id"])}),
    );
    assert_eq!(draft["header"]["contract"], json!(f.sale));
    assert_eq!(draft["header"]["cashDesk"], json!(f.cash));
}

// ---- currency accounts ---------------------------------------------------------------------

#[test]
fn supplier_payment_from_a_currency_account() {
    let mut f = Fx::new();
    let usd = f.t.currency("USD");
    f.t.set_rate("USD", "2026-03-01", "41.0000");
    f.t.set_rate("USD", "2026-03-20", "42.0000");
    let usd_acc = f.t.catalog(
        "bank_account",
        "Валютний рахунок",
        json!({"org": f.org, "iban": USD_IBAN, "currency": usd}),
    );
    let foreign = f.t.catalog(
        "counterparty",
        "Supplier Ltd",
        json!({"kind": "NONRESIDENT"}),
    );
    let contract = f.t.catalog(
        "contract",
        "Contract 2026/1",
        json!({"org": f.org, "counterparty": foreign, "kind": "PURCHASE", "currency": usd}),
    );
    // 2000.00 USD at 41.0000 = 82000.00 UAH
    f.t.post_doc(
        "opening_balance",
        f.org,
        "2026-02-28",
        json!({}),
        json!({"cash": [{"kind": "BANK", "bankAccount": usd_acc, "currency": usd,
                         "amount": "82000.00", "curAmount": "2000.00"}]}),
    );
    // Debt 600.00 USD = 24600.00 UAH.
    f.t.post_doc(
        "trade.purchase_receipt",
        f.org,
        "2026-03-01",
        json!({"counterparty": foreign, "contract": contract, "amount": "24600.00", "curAmount": "600.00"}),
        json!({}),
    );
    let doc = f.post_json(
        "cash.bank_payment",
        "2026-03-05",
        json!({"bankAccount": usd_acc, "counterparty": foreign, "contract": contract, "amount": "1000.00"}),
    );
    // Rate on 03-05 is 41.0000: 1000 USD = 41000.00; 600 USD × 41 = 24600.00 → 632, 41000.00 −
    // 24600.00 = 16400.00 → 371.
    assert_eq!(doc["header"]["rate"], "41.0000");
    assert_eq!(doc["header"]["amountUah"], "41000.00");
    let pid = id(&doc["id"]);
    assert_eq!(
        triples(&f.t, pid),
        vec![tr("632", "312", "24600.00"), tr("371", "312", "16400.00")]
    );
    let e = f.t.entries(pid);
    assert_eq!(e[0].entry.dr_currency_code().as_deref(), Some("USD"));
    assert_eq!(e[0].entry.dr_cur_amount(), Some(a("600.00")));
    assert_eq!(e[0].entry.cr_cur_amount(), Some(a("600.00")));
    assert_eq!(e[1].entry.dr_currency_code(), None);
    assert_eq!(e[1].entry.cr_cur_amount(), Some(a("400.00")));
    // 2000 − 1000 = 1000.00 USD left; 82000 − 41000 = 41000.00 UAH
    let usd_left = f.cash_balance("BANK", usd_acc, "2026-03-31");
    assert_eq!(usd_left, a("1000.00"));
    // A hryvnia contract cannot be paid from the currency account.
    let err = f.post_err(
        "cash.bank_payment",
        "2026-03-06",
        json!({"bankAccount": usd_acc, "counterparty": f.supplier, "contract": f.purchase, "amount": "1"}),
    );
    assert!(err.message.contains("Валюта договору"), "{}", err.message);
    // no rate before 03-01
    let err = f.post_err(
        "cash.bank_payment",
        "2026-02-27",
        json!({"bankAccount": usd_acc, "operation": "BANK_FEE", "amount": "1"}),
    );
    assert!(err.message.contains("Курс USD"), "{}", err.message);
    // Later payment at 42.0000: 100 USD = 4200.00 UAH as an advance (debt already covered).
    let late = f.post(
        "cash.bank_payment",
        "2026-03-20",
        json!({"bankAccount": usd_acc, "operation": "BANK_FEE", "amount": "10.00"}),
    );
    // 10 × 42 = 420.00; their book value 41000.00 × 10 / 1000 = 410.00 is brought to the day's
    // rate: gain 10.00 (НП(С)БО 21 п. 8)
    assert_eq!(
        triples(&f.t, late),
        vec![tr("92", "312", "420.00"), tr("312", "714", "10.00")]
    );
}

/// A currency contract with a supplier: 2000.00 USD on the currency account (41.0000).
struct CurrencyDeal {
    f: Fx,
    usd_acc: Id,
    supplier: Id,
    contract: Id,
}

fn currency_deal() -> CurrencyDeal {
    let mut f = Fx::new();
    let usd = f.t.currency("USD");
    f.t.set_rate("USD", "2026-03-01", "41.0000");
    let usd_acc = f.t.catalog(
        "bank_account",
        "Валютний рахунок",
        json!({"org": f.org, "iban": USD_IBAN, "currency": usd}),
    );
    let supplier = f.t.catalog(
        "counterparty",
        "Supplier Ltd",
        json!({"kind": "NONRESIDENT"}),
    );
    let contract = f.t.catalog(
        "contract",
        "Contract 2026/2",
        json!({"org": f.org, "counterparty": supplier, "kind": "PURCHASE", "currency": usd}),
    );
    // 2000.00 USD × 41.0000 = 82000.00 UAH
    f.t.post_doc(
        "opening_balance",
        f.org,
        "2026-02-28",
        json!({}),
        json!({"cash": [{"kind": "BANK", "bankAccount": usd_acc, "currency": usd,
                         "amount": "82000.00", "curAmount": "2000.00"}]}),
    );
    CurrencyDeal {
        f,
        usd_acc,
        supplier,
        contract,
    }
}

impl CurrencyDeal {
    /// Receipt of 600.00 USD = 24600.00 UAH on 03-01 (Кт 632).
    fn receipt(&mut self) -> Id {
        self.f.t.post_doc(
            "trade.purchase_receipt",
            self.f.org,
            "2026-03-01",
            json!({"counterparty": self.supplier, "contract": self.contract,
                   "amount": "24600.00", "curAmount": "600.00"}),
            json!({}),
        )
    }

    /// Payment of 1000.00 USD on 03-05.
    fn payment(&mut self) -> Id {
        let (acc, cp, c) = (self.usd_acc, self.supplier, self.contract);
        self.f.post(
            "cash.bank_payment",
            "2026-03-05",
            json!({"bankAccount": acc, "counterparty": cp, "contract": c, "amount": "1000.00"}),
        )
    }

    fn corrections(&self, doc: Id) -> Vec<StoredGlEntry> {
        self.f
            .t
            .entries(doc)
            .into_iter()
            .filter(|e| e.source == "settlement_split")
            .collect()
    }

    fn net_cur(&self, account: &str) -> (Amount, Amount) {
        let org = self.f.org;
        let rows = self.f.t.read(|ctx| {
            ctx.account_balance(
                &org,
                &AccountQuery::new(account).by_currency(),
                MomentBound::end_of_day(engine::testing::date("2026-03-31")),
            )
        });
        (
            rows.iter().map(AccBalanceRow::net).sum(),
            AccBalanceRow::cur_total(&rows)
                .unwrap()
                .map_or(Amount::ZERO, |c| c.amount()),
        )
    }
}

#[test]
fn currency_payment_becomes_an_advance_when_the_receipt_is_unposted() {
    let mut d = currency_deal();
    let receipt = d.receipt();
    let payment = d.payment();
    // 600 USD × 41 = 24600.00 → 632, the rest 400 USD = 16400.00 → 371
    assert_eq!(
        triples(&d.f.t, payment),
        vec![tr("632", "312", "24600.00"), tr("371", "312", "16400.00")]
    );
    d.f.t.ok("doc.unpost", json!({"id": receipt}));
    // Nothing is owed: the payment is rebuilt as a repost would post it. All 1000 USD are an
    // advance, 41000.00, without a reclassification by the calculator.
    assert!(d.corrections(payment).is_empty());
    assert_eq!(triples(&d.f.t, payment), vec![tr("371", "312", "41000.00")]);
    // 632 is closed in both currencies; 371 = 41000.00
    assert_eq!(d.net_cur("632"), (a("0.00"), a("0.00")));
    assert_eq!(d.f.t.net(d.f.org, "371", "2026-03-31"), a("41000.00"));
    // Reposting the receipt gives the payment its first split back.
    d.f.t.ok("doc.post", json!({"id": receipt}));
    assert!(d.corrections(payment).is_empty());
    assert_eq!(
        triples(&d.f.t, payment),
        vec![tr("632", "312", "24600.00"), tr("371", "312", "16400.00")]
    );
    assert_eq!(d.net_cur("632"), (a("0.00"), a("0.00")));
    assert_eq!(d.f.t.net(d.f.org, "371", "2026-03-31"), a("16400.00"));
}

#[test]
fn back_dated_currency_receipt_resplits_the_payment() {
    let mut d = currency_deal();
    let payment = d.payment();
    // Nothing is owed yet: 1000 USD × 41 = 41000.00 is an advance.
    assert_eq!(triples(&d.f.t, payment), vec![tr("371", "312", "41000.00")]);
    // The receipt of 600 USD is dated before the payment: 600 USD of the payment pay the debt (600
    // × 41 = 24600.00 Дт 632), and the rest is an advance. The payment is rebuilt as a repost would
    // post it, without a reclassification by the calculator.
    d.receipt();
    assert!(d.corrections(payment).is_empty());
    assert_eq!(
        triples(&d.f.t, payment),
        vec![tr("632", "312", "24600.00"), tr("371", "312", "16400.00")]
    );
    let debt = &d.f.t.entries(payment)[0];
    assert_eq!(debt.entry.dr_currency_code().as_deref(), Some("USD"));
    assert_eq!(debt.entry.dr_cur_amount(), Some(a("600.00")));
    assert_eq!(d.net_cur("632"), (a("0.00"), a("0.00")));
    // 41000.00 − 24600.00 = 16400.00 for the remaining 400 USD
    assert_eq!(d.f.t.net(d.f.org, "371", "2026-03-31"), a("16400.00"));
}

/// The contract's «Вид діяльності» decides the cash flow statement lines of a payment under it
/// (НП(С)БО 4). It is read strictly: a value outside the list stored on the card (by a script or in
/// a damaged database) rejects the posting and names the field, never defaulting to an operating
/// payment.
#[test]
fn a_damaged_activity_of_the_contract_refuses_the_payment() {
    let mut f = Fx::new();
    let changed = engine::testing::unguarded(|| {
        f.t.conn.execute(
            "UPDATE pri_core_catalog_items SET data = json_set(data, '$.activity', 'ІНВЕСТ') WHERE id = ?1",
            [f.sale.to_string()],
        )
    })
    .unwrap();
    assert_eq!(changed, 1);
    let err = f.post_err(
        "cash.bank_receipt",
        "2026-03-10",
        json!({"operation": "CUSTOMER_PAYMENT", "counterparty": f.customer,
               "contract": f.sale, "amount": "1200.00"}),
    );
    let text = format!("{} {}", err.message, err.data);
    assert!(
        text.contains("У картці договору «Договір продажу №1» поле «Вид діяльності")
            && text.contains("недопустиме значення «ІНВЕСТ»"),
        "{text}"
    );
}
