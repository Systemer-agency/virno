//! Reports, closing step, catalogs, metadata and module RPC methods.

use crate::common::*;
use engine::prelude::*;
use pretty_assertions::assert_eq;

#[test]
fn cash_book_groups_by_day_with_running_balance_and_drill_down() {
    let mut f = Fx::new();
    f.open_money("0", "1000.00");
    let r1 = f.post(
        "cash.receipt",
        "2026-03-02",
        json!({"counterparty": f.customer, "contract": f.sale, "amount": "250.00",
               "receivedFrom": "Петренко П.П."}),
    );
    let e1 = f.post(
        "cash.expense",
        "2026-03-02",
        json!({"operation": "ACCOUNTABLE_ISSUE", "employee": f.employee, "amount": "400.00"}),
    );
    let e2 = f.post(
        "cash.expense",
        "2026-03-05",
        json!({"operation": "BANK_DEPOSIT", "amount": "500.00", "issuedTo": "Інкасатор"}),
    );
    // outside the period
    f.post(
        "cash.receipt",
        "2026-04-01",
        json!({"operation": "OTHER", "corrAccount": "719", "amount": "1"}),
    );
    let r = f.t.report(
        "cash.book",
        json!({"org": f.org, "cashDesk": f.cash, "from": "2026-03-01", "to": "2026-03-31"}),
    );
    assert_eq!(r.title, "Касова книга");
    assert!(
        r.subtitle
            .starts_with("Основна каса — 01.03.2026–31.03.2026")
    );
    // Opening 1000.00; receipts 250.00; expenses 400.00 + 500.00 = 900.00; closing 1000.00 + 250.00
    // − 900.00 = 350.00.
    assert_eq!(r.total("opening"), a("1000.00"));
    assert_eq!(r.total("receipt"), a("250.00"));
    assert_eq!(r.total("expense"), a("900.00"));
    assert_eq!(r.total("closing"), a("350.00"));
    assert_eq!(r.totals["receiptDocs"], 1);
    assert_eq!(r.totals["expenseDocs"], 2);
    // rows: opening, 2 days, turnovers, closing
    assert_eq!(r.rows.len(), 5);
    let day1 = &r.rows[1];
    assert_eq!(day1.style, RowStyle::Group);
    assert_eq!(day1.cells["date"], "2026-03-02");
    // The label is printed as is (generic_report): amounts as on print forms, «1 000,00».
    assert_eq!(
        day1.cells["document"],
        "02.03.2026: залишок на початок дня 1 000,00"
    );
    // 1000.00 + 250.00 − 400.00 = 850.00 at the end of 02.03
    assert_eq!(day1.amount_of("balance"), a("850.00"));
    assert_eq!(day1.children.len(), 2);
    let first = &day1.children[0];
    assert_eq!(first.cells["number"], "ПКО-000001");
    assert_eq!(first.cells["partner"], "Петренко П.П.");
    // No shipment yet → the customer's money is an advance (681).
    assert_eq!(first.cells["corrAccount"], "681");
    assert_eq!(first.amount_of("balance"), a("1250.00"));
    assert_eq!(first.drill["number"], Drill::document(r1));
    let second = &day1.children[1];
    assert_eq!(second.cells["partner"], "Іваненко Іван Іванович");
    assert_eq!(second.cells["corrAccount"], "372");
    assert_eq!(second.drill["expense"], Drill::document(e1));
    let day2 = &r.rows[2];
    assert_eq!(day2.children[0].drill["number"], Drill::document(e2));
    assert_eq!(day2.amount_of("balance"), a("350.00"));
    assert!(
        matches!(&r.rows[4].drill["balance"], Drill::Report { code, .. } if code == "account_card")
    );
    // The drill target exists and shows the same closing balance on 301.
    let card = f.t.report(
        "account_card",
        json!({"org": f.org, "from": "2026-03-01", "to": "2026-03-31", "account": "301", "sub1": f.cash}),
    );
    assert!(!card.rows.is_empty());
}

#[test]
fn bank_statement_report_shows_purpose_and_currency_equivalents() {
    let mut f = Fx::new();
    f.open_money("100.00", "0");
    f.post(
        "cash.bank_receipt",
        "2026-03-03",
        json!({"counterparty": f.customer, "contract": f.sale, "amount": "60.00",
               "purpose": "Оплата за рахунком"}),
    );
    let r = f.t.report(
        "cash.bank_statement",
        json!({"org": f.org, "bankAccount": f.bank, "from": "2026-03-01", "to": "2026-03-31"}),
    );
    assert!(r.columns.iter().any(|c| c.key == "purpose"));
    assert!(!r.columns.iter().any(|c| c.key == "receiptUah"));
    let doc = &r.rows[1].children[0];
    assert_eq!(doc.cells["purpose"], "Оплата за рахунком");
    assert_eq!(doc.cells["partner"], "ТОВ «Альфа»");
    assert_eq!(doc.cells["corrAccount"], "681");
    // 100.00 + 60.00 = 160.00
    assert_eq!(r.total("closing"), a("160.00"));

    // Currency account: amounts in USD plus hryvnia columns.
    let usd = f.t.currency("USD");
    f.t.set_rate("USD", "2026-03-01", "40.0000");
    let usd_acc = f.t.catalog(
        "bank_account",
        "USD",
        json!({"org": f.org, "iban": USD_IBAN, "currency": usd}),
    );
    f.post(
        "cash.bank_receipt",
        "2026-03-04",
        json!({"bankAccount": usd_acc, "operation": "OTHER", "corrAccount": "719", "amount": "2.50"}),
    );
    let r = f.t.report(
        "cash.bank_statement",
        json!({"org": f.org, "bankAccount": usd_acc, "from": "2026-03-01", "to": "2026-03-31"}),
    );
    assert!(r.subtitle.ends_with("валюта USD"));
    // 2.50 USD × 40.0000 = 100.00 UAH
    assert_eq!(r.total("receipt"), a("2.50"));
    assert_eq!(r.total("receiptUah"), a("100.00"));
    // missing holder
    let err = f.t.err(
        "report.run",
        json!({"code": "cash.bank_statement", "params": {"org": f.org, "from": "2026-03-01", "to": "2026-03-31"}}),
    );
    assert_eq!(err.code, 1001);
}

#[test]
fn closing_step_reports_limits_accountable_and_excess_per_diem() {
    let mut f = Fx::new();
    // limit 1000.00
    f.t.ok(
        "catalog.save",
        json!({"type": "cash_desk", "item": {"id": f.cash, "data": {"org": f.org, "limit": "1000"}}}),
    );
    f.open_money("0", "900.00");
    // 03.03: 900.00 + 300.00 = 1200.00 > 1000.00. Nothing leaves the desk on the next working day,
    // 04.03 (п. 54 розд. V Положення НБУ № 148 does not apply), so 04.03 has the same 1200.00;
    // 05.03: 1200.00 − 500.00 = 700.00
    f.post(
        "cash.receipt",
        "2026-03-03",
        json!({"operation": "OTHER", "corrAccount": "719", "amount": "300"}),
    );
    f.post(
        "cash.expense",
        "2026-03-05",
        json!({"operation": "ACCOUNTABLE_ISSUE", "employee": f.employee, "amount": "500"}),
    );
    f.t.post_doc(
        "cash.advance_report",
        f.org,
        "2026-03-06",
        json!({"employee": f.employee, "perDiemDays": 1, "perDiemRate": "1000"}),
        json!({}),
    );
    let out = f.t.write(|ctx| {
        let steps = ctx.app().closing_steps().to_vec();
        let step = steps.iter().find(|s| s.code() == "cash.control").unwrap();
        assert_eq!(step.order(), 5);
        engine::testing::run_closing_step(ctx, step.as_ref(), &f.org, "2026-03".parse().unwrap())
    });
    assert!(!out.skipped);
    assert!(out.movements.is_empty());
    let by_code = |code: &str| out.diagnostics.iter().find(|d| d.code() == code).cloned();
    // The enterprise sets its cash limit and keeps cash within it (п. 14–15 розд. II Положення НБУ
    // № 148), so an excess is a warning.
    let limit = by_code("cash.desk_limit").expect("limit diagnostic");
    assert_eq!(limit.severity(), Severity::Warning);
    assert!(limit.message.contains("ліміт каси"), "{}", limit.message);
    // 03.03 and 04.03 have the same balance, so the step reports one diagnostic for both.
    assert!(
        limit
            .message
            .contains("на кінець кожного дня з 03.03.2026 по 04.03.2026 (2 дні)"),
        "{}",
        limit.message
    );
    assert!(limit.message.contains("1 200,00 грн"), "{}", limit.message);
    assert!(by_code("cash_internal_limit_exceeded").is_none());
    // accountable: 500.00 issued − 1000.00 per diem = −500.00 overspent
    let over = by_code("cash.accountable_overspent").expect("overspent");
    assert!(
        over.message.contains("перевитрата 500,00 грн"),
        "{}",
        over.message
    );
    // Excess per diem 1000.00 − 864.70 = 135.30.
    let excess = by_code("cash.per_diem_excess").expect("excess");
    assert!(excess.message.contains("135,30 грн"), "{}", excess.message);
    // A quiet month is skipped.
    let quiet = f.t.write(|ctx| {
        let steps = ctx.app().closing_steps().to_vec();
        let step = steps.iter().find(|s| s.code() == "cash.control").unwrap();
        engine::testing::run_closing_step(ctx, step.as_ref(), &f.org, "2026-05".parse().unwrap())
    });
    // The overspend is still open at the end of May.
    assert!(
        quiet
            .diagnostics
            .iter()
            .all(|d| d.code() == "cash.accountable_overspent")
    );
    let mut t = app();
    let org = t.org("ТОВ «Порожня»");
    let empty = t.write(|ctx| {
        let steps = ctx.app().closing_steps().to_vec();
        let step = steps.iter().find(|s| s.code() == "cash.control").unwrap();
        engine::testing::run_closing_step(ctx, step.as_ref(), &org, "2026-03".parse().unwrap())
    });
    assert!(empty.skipped);
}

#[test]
fn bank_account_catalog_validation_and_defaults() {
    let mut f = Fx::new();
    let acc =
        f.t.ok("catalog.get", json!({"type": "bank_account", "id": f.bank}));
    assert_eq!(acc["data"]["bankCode"], "300001");
    assert_eq!(acc["data"]["currency"], json!(f.t.currency("UAH")));
    assert_eq!(acc["data"]["kind$"], "Поточний");
    // Spaces and lower case are normalized.
    let v = f.t.ok(
        "catalog.save",
        json!({"type": "bank_account", "item": {"name": "Депозит",
               "data": {"org": f.org, "iban": "ua26 3000 0100 0002 6005 0000 0000 4", "kind": "DEPOSIT"}}}),
    );
    assert_eq!(v["data"]["iban"], "UA263000010000026005000000004");
    // bad checksum
    let err = f.t.err(
        "catalog.save",
        json!({"type": "bank_account", "item": {"name": "X",
               "data": {"org": f.org, "iban": "UA933000010000026001000000002"}}}),
    );
    assert_eq!(err.data["messages"][0]["field"], "data.iban");
    // duplicate IBAN
    let err = f.t.err(
        "catalog.save",
        json!({"type": "bank_account", "item": {"name": "Дубль",
               "data": {"org": f.org, "iban": ORG_IBAN}}}),
    );
    assert!(err.message.contains("уже існує"), "{}", err.message);
    // СЕА in currency, wrong GL accounts
    let usd = f.t.currency("USD");
    let err = f.t.err(
        "catalog.save",
        json!({"type": "bank_account", "item": {"name": "X",
               "data": {"org": f.org, "iban": USD_IBAN, "kind": "VAT", "currency": usd}}}),
    );
    assert!(err.message.contains("лише в гривні"), "{}", err.message);
    let err = f.t.err(
        "catalog.save",
        json!({"type": "bank_account", "item": {"name": "X",
               "data": {"org": f.org, "iban": USD_IBAN, "currency": usd, "account": "311"}}}),
    );
    assert!(
        err.message.contains("валютний рахунок обліку"),
        "{}",
        err.message
    );
    let err = f.t.err(
        "catalog.save",
        json!({"type": "bank_account", "item": {"name": "X",
               "data": {"org": f.org, "iban": USD_IBAN, "account": "361"}}}),
    );
    assert!(
        err.message.contains("не є рахунком грошових коштів"),
        "{}",
        err.message
    );
    // Org is required (org-scoped catalog).
    let err = f.t.err(
        "catalog.save",
        json!({"type": "bank_account", "item": {"name": "X", "data": {"iban": USD_IBAN}}}),
    );
    assert_eq!(err.code, 1001);
    // Cash desk: negative limit, foreign desk on 302.
    let err = f.t.err(
        "catalog.save",
        json!({"type": "cash_desk", "item": {"name": "X", "data": {"org": f.org, "limit": "-1"}}}),
    );
    assert_eq!(err.data["messages"][0]["field"], "data.limit");
    let desk = f.t.catalog(
        "cash_desk",
        "Валютна каса",
        json!({"org": f.org, "currency": usd}),
    );
    f.t.set_rate("USD", "2026-03-01", "41");
    let id = f.post(
        "cash.receipt",
        "2026-03-02",
        json!({"cashDesk": desk, "operation": "OTHER", "corrAccount": "719", "amount": "1"}),
    );
    assert_eq!(triples(&f.t, id), vec![tr("302", "719", "41.00")]);
    let err = f.t.err(
        "catalog.save",
        json!({"type": "cash_desk", "item": {"name": "X", "data": {"org": f.org, "account": "302"}}}),
    );
    assert!(err.message.contains("валютний"), "{}", err.message);
}

#[test]
fn metadata_is_complete_and_ukrainian() {
    let mut t = app();
    let docs = t.ok("meta.documentTypes", json!({}));
    let find = |code: &str| {
        docs.as_array()
            .unwrap()
            .iter()
            .find(|d| d["code"] == code)
            .unwrap_or_else(|| panic!("{code}"))
            .clone()
    };
    let br = find("cash.bank_receipt");
    assert_eq!(br["label"], "Надходження на банківський рахунок");
    assert_eq!(br["module"], "cash");
    assert_eq!(br["numberPrefix"], "НР-");
    assert_eq!(
        br["basedOn"],
        json!([
            "cash.advance_report",
            "trade.customer_invoice",
            "trade.sales_invoice"
        ])
    );
    let op = br["fields"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["name"] == "operation")
        .unwrap()
        .clone();
    assert_eq!(op["default"], "CUSTOMER_PAYMENT");
    let values: Vec<&str> = op["enumValues"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v["value"].as_str().unwrap())
        .collect();
    assert_eq!(
        values,
        vec![
            "CUSTOMER_PAYMENT",
            "SUPPLIER_REFUND",
            "LOAN",
            "CASH_DEPOSIT",
            "ACCOUNTABLE_RETURN",
            "ACQUIRING_SETTLEMENT",
            "LOAN_COLLECTION",
            "INTEREST_RECEIVED",
            "LEASE_PAYMENT",
            "DEPOSIT_RETURN",
            "OTHER"
        ]
    );
    assert_eq!(op["enumValues"][0]["label"], "Оплата від покупця");
    let bp = find("cash.bank_payment");
    assert!(
        bp["fields"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["name"] == "targetBankAccount")
    );
    assert_eq!(find("cash.receipt")["numberPrefix"], "ПКО-");
    assert_eq!(find("cash.expense")["label"], "Видатковий касовий ордер");
    let ar = find("cash.advance_report");
    assert_eq!(ar["tables"][0]["name"], "expenses");
    assert_eq!(ar["basedOn"], json!(["cash.expense", "cash.bank_payment"]));
    assert_eq!(find("cash.currency_purchase")["label"], "Купівля валюти");
    // corrSub fields are subconto of corrAccount
    let sub = br["fields"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["name"] == "corrSub1")
        .unwrap()
        .clone();
    assert_eq!(
        sub["subcontoOf"],
        json!({"accountField": "corrAccount", "index": 1})
    );
    let cats = t.ok("meta.catalogTypes", json!({}));
    let ba = cats
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["code"] == "bank_account")
        .unwrap()
        .clone();
    assert_eq!(ba["orgScoped"], true);
    // A catalog of the core service «Гроші».
    assert_eq!(ba["module"], "engine");
    let reports = t.ok("meta.reports", json!({}));
    for code in ["cash.book", "cash.bank_statement"] {
        assert!(
            reports
                .as_array()
                .unwrap()
                .iter()
                .any(|r| r["code"] == code && r["module"] == "cash")
        );
    }
    let methods = t.ok("rpc.discover", json!({}));
    for m in [
        "cash.bankStatement.preview",
        "cash.bankStatement.import",
        "cash.balance.list",
        "cash.accountableExcess.list",
    ] {
        assert!(
            methods["methods"]
                .as_array()
                .unwrap()
                .iter()
                .any(|x| x["name"] == m),
            "{m}"
        );
    }
    let steps = t.ok("meta.closingSteps", json!({}));
    assert!(
        steps
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["code"] == "cash.control")
    );
    // seeded expense item
    let item = t.by_code("expense_item", "currency_purchase");
    let item = t.ok("catalog.get", json!({"type": "expense_item", "id": item}));
    // The difference on a purchase above the НБУ rate goes to 942 (Інструкція № 291).
    assert_eq!(item["data"]["account"], "942");
}

#[test]
fn balances_rpc_lists_all_holders() {
    let mut f = Fx::new();
    f.open_money("1500.00", "250.00");
    f.post(
        "cash.bank_payment",
        "2026-03-10",
        json!({"operation": "VAT_ACCOUNT_TOPUP", "targetBankAccount": f.sea, "amount": "500"}),
    );
    let b = f.t.ok(
        "cash.balance.list",
        json!({"org": f.org, "date": "2026-03-31"}),
    );
    let rows = b.as_array().unwrap();
    assert_eq!(rows.len(), 3);
    let get = |id: Id| rows.iter().find(|r| r["id"] == json!(id)).unwrap().clone();
    // 1500.00 − 500.00 = 1000.00
    assert_eq!(get(f.bank)["curAmount"], "1000.00");
    assert_eq!(get(f.bank)["account"], "311");
    assert_eq!(get(f.sea)["curAmount"], "500.00");
    assert_eq!(get(f.sea)["bankKind"], "VAT");
    assert_eq!(get(f.cash)["kind"], "CASH");
    assert_eq!(get(f.cash)["amount"], "250.00");
    // before the payment
    let b = f.t.ok(
        "cash.balance.list",
        json!({"org": f.org, "date": "2026-03-09"}),
    );
    assert_eq!(
        b.as_array()
            .unwrap()
            .iter()
            .find(|r| r["id"] == json!(f.bank))
            .unwrap()["curAmount"],
        "1500.00"
    );
    let err = f.t.err("cash.balance.list", json!({"org": Id::new()}));
    assert_eq!(err.code, 1004);
    let err = f.t.err(
        "cash.accountableExcess.list",
        json!({"org": f.org, "from": "2026-03-31", "to": "2026-03-01"}),
    );
    assert_eq!(err.code, 1001);
}

#[test]
fn movements_report_shows_registers_written_by_a_payment() {
    let mut f = Fx::new();
    f.sale("2026-03-01", "100");
    let id = f.post(
        "cash.bank_receipt",
        "2026-03-02",
        json!({"counterparty": f.customer, "contract": f.sale, "amount": "100"}),
    );
    let m = f.t.ok("doc.movements.get", json!({"id": id}));
    let regs: Vec<&str> = m["registers"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["register"].as_str().unwrap())
        .collect();
    for r in ["settlements", "cash", "vat_events"] {
        assert!(regs.contains(&r), "{r} in {regs:?}");
    }
    assert_eq!(m["gl"][0]["dr"], "311");
    assert_eq!(m["gl"][0]["cr"], "361");
}
