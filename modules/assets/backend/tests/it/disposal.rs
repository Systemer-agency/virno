//! «Вибуття необоротних активів»: sale and liquidation, depreciation of the month of disposal,
//! write-off of accumulated depreciation and residual value, tax register, stop of depreciation.

use crate::common::*;
use engine::prelude::*;
use pretty_assertions::assert_eq;

/// Server: cost 36 000, straight line 36 months (1 000.00 per month), tax 60 months (600.00),
/// commissioned 15.01.2026, February and March closed: accumulated 2 000 / tax 1 200.
fn server(f: &mut Fx) -> Id {
    let asset = f.acquire("Сервер", json!({}), "36000", "2026-01-05", "2026-01-15");
    f.close_range("2026-02", "2026-03");
    assert_eq!(f.accumulated(asset, "2026-03-31"), a("2000.00"));
    asset
}

#[test]
fn sale_with_depreciation_of_the_month_of_disposal() {
    let mut f = fx();
    let asset = server(&mut f);
    let draft =
        f.t.ok("doc.new", json!({"type": "assets.disposal", "org": f.org}));
    assert_eq!(draft["header"]["kind"], "LIQUIDATION");
    assert_eq!(draft["header"]["accrueDepreciation"], true);
    // The cost address of the residual value stays blank: the account follows the kind, and the
    // item is «Списання необоротних активів».
    assert!(draft["header"]["expense"].is_null(), "{draft}");
    let income = draft["header"]["incomeItem"].clone();
    assert!(income.is_string());
    let mut doc = draft;
    doc["date"] = json!("2026-04-10");
    doc["header"]["kind"] = json!("SALE");
    doc["header"]["counterparty"] = json!(f.buyer);
    doc["header"]["contract"] = json!(f.sale);
    doc["tables"]["assets"] = json!([{"asset": asset, "amount": "30000", "vatRate": "20"}]);
    let saved = f.t.save_doc(doc, true);
    assert_eq!(saved["number"], "ВНА-000001");
    // Shown before the document: cost 36 000, accumulated 2 000, residual 34 000.
    let row = &saved["tables"]["assets"][0];
    assert_eq!(row["cost"], "36000.00");
    assert_eq!(row["accumulated"], "2000.00");
    assert_eq!(row["residual"], "34000.00");
    // 30 000 + 20% = 36 000
    assert_eq!(row["vat"], "6000.00");
    assert_eq!(saved["totals"]["total"], "36000.00");
    let id = id_of(&saved["id"]);
    // April: month 3 → planned 3 000 − 2 000 = 1 000; accumulated 3 000; residual 33 000.
    assert_eq!(
        f.t.entry_triples(id),
        vec![
            tr("92", "131", "1000.00"),
            tr("131", "104", "3000.00"),
            // A sold asset passes through 286 (П(С)БО 27) and is expensed on 943 (Наказ 291), not
            // on 972 (impairment losses).
            tr("286", "104", "33000.00"),
            tr("943", "286", "33000.00"),
            // The buyer's debt on 377 (the default of a new document: Інструкція № 291 рах. 36 is
            // for goods, works and services); «Оплата від покупця» closes it.
            tr("377", "712", "36000.00"),
            // No advance: the liability of the first event goes straight to 641.
            tr("712", "641", "6000.00"),
            // п. 188.1 ПКУ: the tax base is not lower than the residual value at the start of the
            // month, 34 000; (34 000 − 30 000) × 20% = 800 is the seller's liability, on 641.
            tr("949", "641", "800.00"),
        ]
    );
    assert_eq!(saved["header"]["debtAccount"], "377");
    // The debt on 377 stays outside the settlements register (there is no advance to offset).
    let mv = f.t.ok("doc.movements.get", json!({"id": id}));
    assert!(
        !mv["registers"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["register"] == "settlements"),
        "{mv:#}"
    );
    let e = f.t.entries(id);
    let disposal_item = f.t.by_code("expense_item", "asset_disposal");
    let asset_sub = Some(asset.to_string());
    assert_eq!(e[2].entry.dr_sub[0], asset_sub);
    assert_eq!(e[2].entry.cr_sub[0], asset_sub);
    assert_eq!(
        e[3].entry.dr_sub[0].as_deref(),
        Some(disposal_item.to_string().as_str())
    );
    assert_eq!(e[3].entry.cr_sub[0], asset_sub);
    assert_eq!(
        e[4].entry.dr_sub[0].as_deref(),
        Some(f.buyer.to_string().as_str())
    );
    assert_eq!(e[4].entry.cr_sub[0], income.as_str().map(str::to_string));
    assert_eq!(
        e[0].entry.content,
        "Амортизація «Сервер» (інв. № 0001) за квітень 2026 (місяць вибуття)"
    );
    assert_eq!(f.asset_net("104", asset, "2026-04-30"), Amount::ZERO);
    assert_eq!(f.asset_net("286", asset, "2026-04-30"), Amount::ZERO);
    assert_eq!(f.accumulated(asset, "2026-04-30"), Amount::ZERO);
    assert_eq!(f.in_use(asset, "2026-04-30"), 0);
    // tax: April 600 (C3 = 1 800 − 1 200), then cost and accumulated are written off
    assert_eq!(
        f.tax_balance(asset, "2026-04-09"),
        (a("36000.00"), a("1200.00"))
    );
    assert_eq!(
        f.tax_balance(asset, "2026-04-30"),
        (Amount::ZERO, Amount::ZERO)
    );
    // VAT event for the first-event rule
    let mv = f.t.ok("doc.movements.get", json!({"id": id}));
    let vat = mv["registers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["register"] == "vat_events")
        .unwrap();
    assert_eq!(vat["rows"][0]["direction"], "OUT");
    assert_eq!(vat["rows"][0]["amountWithVat"], "36000.00");
    assert_eq!(vat["rows"][0]["vatAmount"], "6000.00");
    // The April closing no longer depreciates the sold asset.
    let out = f.close("2026-04");
    assert_eq!(f.closing_amount("2026-04", asset), Amount::ZERO);
    assert!(out.skipped);
}

#[test]
fn liquidation_without_depreciation_of_the_month() {
    let mut f = fx();
    let asset = server(&mut f);
    let id = f.t.post_doc(
        "assets.disposal",
        f.org,
        "2026-04-05",
        json!({"kind": "LIQUIDATION", "accrueDepreciation": false, "reason": "Акт списання №3", "vatExemption": "DISMANTLING_DOC", "exemptionDocDate": "2026-12-31", "exemptionDocNumber": "1"}),
        json!({"assets": [{"asset": asset}]}),
    );
    // 2 000 accumulated, residual 34 000 → 976
    assert_eq!(
        f.t.entry_triples(id),
        vec![tr("131", "104", "2000.00"), tr("976", "104", "34000.00")]
    );
    let doc = f.t.ok("doc.get", json!({"id": id}));
    assert_eq!(doc["totals"]["total"], "34000.00");
    assert!(doc["tables"]["assets"][0].get("amount").is_none());
    assert_eq!(
        f.tax_balance(asset, "2026-04-30"),
        (Amount::ZERO, Amount::ZERO)
    );
}

#[test]
fn liquidation_with_custom_residual_account() {
    let mut f = fx();
    let asset = server(&mut f);
    let other = f.t.by_code("expense_item", "other");
    let id = f.t.post_doc(
        "assets.disposal",
        f.org,
        "2026-04-05",
        json!({"kind": "LIQUIDATION", "expense": {"account": "977", "analytics": {"expense_item": other}}, "vatExemption": "DISMANTLING_DOC", "exemptionDocDate": "2026-12-31", "exemptionDocNumber": "1"}),
        json!({"assets": [{"asset": asset}]}),
    );
    assert_eq!(
        f.t.entry_triples(id),
        vec![
            tr("92", "131", "1000.00"),
            tr("131", "104", "3000.00"),
            tr("977", "104", "33000.00"),
        ]
    );
    // A residual account without expense items is rejected.
    let doc = f.t.doc_json(
        "assets.disposal",
        f.org,
        "2026-04-06",
        json!({"kind": "LIQUIDATION", "expense": {"account": "631"}, "vatExemption": "DISMANTLING_DOC", "exemptionDocDate": "2026-12-31", "exemptionDocNumber": "1"}),
        json!({"assets": [{"asset": asset}]}),
    );
    let err = f.t.err("doc.save", json!({"doc": doc, "post": true}));
    assert_eq!(err.data["messages"][0]["field"], "expense.account");
}

#[test]
fn fully_depreciated_asset_has_no_residual_entry() {
    let mut f = fx();
    // 24 000 / 13 months (the shortest useful life of a fixed asset, НП(С)БО 7 п. 4); depreciation
    // Feb 2026 … Feb 2027 → fully depreciated (cumulative rounding ends on the cost)
    let asset = f.acquire(
        "Сервер",
        json!({"usefulLife": 13}),
        "24000",
        "2026-01-05",
        "2026-01-15",
    );
    f.close_range("2026-02", "2027-02");
    let id = f.t.post_doc(
        "assets.disposal",
        f.org,
        "2027-04-05",
        json!({"kind": "LIQUIDATION", "vatExemption": "DISMANTLING_DOC", "exemptionDocDate": "2026-12-31", "exemptionDocNumber": "1"}),
        json!({"assets": [{"asset": asset}]}),
    );
    assert_eq!(f.t.entry_triples(id), vec![tr("131", "104", "24000.00")]);
}

#[test]
fn disposal_validation_and_state_checks() {
    let mut f = fx();
    let never = f.asset("Не введений", json!({}));
    let doc = f.t.doc_json(
        "assets.disposal",
        f.org,
        "2026-04-05",
        json!({"kind": "LIQUIDATION", "vatExemption": "DISMANTLING_DOC", "exemptionDocDate": "2026-12-31", "exemptionDocNumber": "1"}),
        json!({"assets": [{"asset": never}]}),
    );
    let err = f.t.err("doc.save", json!({"doc": doc, "post": true}));
    assert_eq!(err.data["messages"][0]["field"], "assets[0].asset");
    assert!(
        err.message.contains("не перебуває в експлуатації"),
        "{}",
        err.message
    );

    let asset = server(&mut f);
    // sale without a buyer
    let doc = f.t.doc_json(
        "assets.disposal",
        f.org,
        "2026-04-05",
        json!({"kind": "SALE"}),
        json!({"assets": [{"asset": asset, "amount": "-5", "vatRate": "20"}]}),
    );
    let err = f.t.err("doc.save", json!({"doc": doc, "post": true}));
    let fields: Vec<&str> = err.data["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["field"].as_str().unwrap())
        .collect();
    assert_eq!(fields, vec!["counterparty", "contract", "assets[0].amount"]);
    // The buyer's contract must belong to the buyer.
    let doc = f.t.doc_json(
        "assets.disposal",
        f.org,
        "2026-04-05",
        json!({"kind": "SALE", "counterparty": f.buyer, "contract": f.purchase}),
        json!({"assets": [{"asset": asset, "amount": "100", "vatRate": "20"}]}),
    );
    let err = f.t.err("doc.save", json!({"doc": doc, "post": true}));
    assert_eq!(err.data["messages"][0]["field"], "contract");

    // disposed twice
    f.t.post_doc(
        "assets.disposal",
        f.org,
        "2026-04-05",
        json!({"kind": "LIQUIDATION", "vatExemption": "DISMANTLING_DOC", "exemptionDocDate": "2026-12-31", "exemptionDocNumber": "1"}),
        json!({"assets": [{"asset": asset}]}),
    );
    let doc = f.t.doc_json(
        "assets.disposal",
        f.org,
        "2026-04-06",
        json!({"kind": "LIQUIDATION", "vatExemption": "DISMANTLING_DOC", "exemptionDocDate": "2026-12-31", "exemptionDocNumber": "1"}),
        json!({"assets": [{"asset": asset}]}),
    );
    let err = f.t.err("doc.save", json!({"doc": doc, "post": true}));
    assert!(err.message.contains("не перебуває в експлуатації"));
}

#[test]
fn unposting_disposal_resumes_depreciation() {
    let mut f = fx();
    let asset = server(&mut f);
    let id = f.t.post_doc(
        "assets.disposal",
        f.org,
        "2026-04-05",
        json!({"kind": "LIQUIDATION", "vatExemption": "DISMANTLING_DOC", "exemptionDocDate": "2026-12-31", "exemptionDocNumber": "1"}),
        json!({"assets": [{"asset": asset}]}),
    );
    let _ = f.close("2026-04");
    assert_eq!(f.closing_amount("2026-04", asset), Amount::ZERO);
    f.t.ok("doc.unpost", json!({"id": id}));
    assert_eq!(f.in_use(asset, "2026-04-30"), 1);
    let _ = f.close("2026-04");
    assert_eq!(f.closing_amount("2026-04", asset), a("1000.00"));
    assert_eq!(f.closing_tax("2026-04", asset), a("600.00"));
}

#[test]
fn disposal_based_on_commissioning() {
    let mut f = fx();
    let a1 = f.asset("Сервер", json!({}));
    let a2 = f.asset("Комутатор", json!({}));
    f.receive("2026-01-05", &[(a1, "36000", "20"), (a2, "24000", "20")]);
    let c = f.commission("2026-01-15", &[a1, a2]);
    let draft = f.t.ok(
        "doc.new",
        json!({"type": "assets.disposal", "org": f.org, "basedOn": c}),
    );
    let rows = draft["tables"]["assets"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["asset"], json!(a1));
    assert_eq!(rows[1]["asset"], json!(a2));
    // The «today» of the test (10.01.2026) is before the commissioning. A document «на підставі» is
    // never dated before its base document, so the draft is dated 15.01.2026 and shows the asset.
    assert_eq!(draft["date"], "2026-01-15");
    assert_eq!(rows[1]["cost"], "24000.00");
    let mut doc = draft.clone();
    doc["date"] = json!("2026-04-01");
    let recalculated = f.t.ok("doc.recalculate", json!({"doc": doc}));
    assert_eq!(recalculated["tables"]["assets"][1]["cost"], "24000.00");
    assert_eq!(recalculated["tables"]["assets"][1]["residual"], "24000.00");
    // Liquidation total = residual values 36 000 + 24 000.
    assert_eq!(recalculated["totals"]["total"], "60000.00");
    // Not allowed on a receipt.
    let third = f.asset("Ще один", json!({}));
    let receipt = f.receive("2026-01-20", &[(third, "21000", "20")]);
    let err = f.t.err(
        "doc.new",
        json!({"type": "assets.disposal", "org": f.org, "basedOn": receipt}),
    );
    assert_eq!(err.code, 1001);
}

#[test]
fn disposal_of_production_method_asset_uses_output_of_the_month() {
    let mut f = fx();
    // (60 000 − 0) / 6 000 units = 10.00 per unit; tax straight line 60 000 / 60 = 1 000
    let asset = f.acquire(
        "Дробарка",
        json!({"method": "PRODUCTION", "expectedOutput": "6000", "taxMethod": "STRAIGHT_LINE", "usefulLife": 60}),
        "60000",
        "2026-01-05",
        "2026-01-10",
    );
    f.output("2026-02-10", asset, "100");
    let _ = f.close("2026-02");
    assert_eq!(f.accumulated(asset, "2026-02-28"), a("1000.00"));
    f.output("2026-03-05", asset, "30");
    let id = f.t.post_doc(
        "assets.disposal",
        f.org,
        "2026-03-06",
        json!({"kind": "LIQUIDATION", "vatExemption": "DISMANTLING_DOC", "exemptionDocDate": "2026-12-31", "exemptionDocNumber": "1"}),
        json!({"assets": [{"asset": asset}]}),
    );
    // March: 30 units × 10 = 300; tax month 2: 2 000 − 1 000 = 1 000 accumulated 1 300, residual
    // 58 700
    assert_eq!(
        f.t.entry_triples(id),
        vec![
            tr("92", "131", "300.00"),
            tr("131", "104", "1300.00"),
            tr("976", "104", "58700.00"),
        ]
    );
    let mv = f.t.ok("doc.movements.get", json!({"id": id}));
    let tax = mv["registers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["register"] == "assets.tax_depreciation")
        .unwrap();
    let rows = tax["rows"].as_array().unwrap();
    assert_eq!(rows[0]["operation"], "ACCRUAL");
    assert_eq!(rows[0]["amount"], "1000.00");
    assert_eq!(rows[1]["operation"], "DISPOSAL");
    assert_eq!(rows[1]["cost"], "60000.00");
    assert_eq!(rows[1]["amount"], "2000.00");
}
