//! «Переведення до утримуваних для продажу» (П(С)БО 27): the residual value moves to 286,
//! depreciation stops from the next month, the asset stays on the balance until the sale, which
//! writes off 286 (Dt 943 Ct 286) and the tax register.

use crate::common::*;
use engine::prelude::*;
use engine::testing::date;
use pretty_assertions::assert_eq;

/// Server: cost 36 000, straight line 36 months (1 000.00 per month), tax 60 months (600.00),
/// commissioned 15.01.2026, February and March closed: accumulated 2 000 / tax 1 200.
fn server(f: &mut Fx) -> Id {
    let asset = f.acquire("Сервер", json!({}), "36000", "2026-01-05", "2026-01-15");
    f.close_range("2026-02", "2026-03");
    assert_eq!(f.accumulated(asset, "2026-03-31"), a("2000.00"));
    asset
}

fn held_count(f: &Fx, asset: Id, on: &str) -> i64 {
    let org = f.org;
    f.t.read(|ctx| {
        Ok(ctx
            .balance_total(
                "assets.held_for_sale",
                &org,
                MomentBound::end_of_day(date(on)),
                &DimFilter::new().eq("asset", asset),
            )?
            .int("count")
            .unwrap())
    })
}

fn reclassify(f: &mut Fx, on: &str, asset: Id, header: Value) -> Id {
    f.t.post_doc(
        "assets.held_for_sale",
        f.org,
        on,
        header,
        json!({"assets": [{"asset": asset}]}),
    )
}

#[test]
fn reclassification_moves_the_residual_value_to_286_and_stops_depreciation() {
    let mut f = fx();
    let asset = server(&mut f);
    let draft = f.t.ok(
        "doc.new",
        json!({"type": "assets.held_for_sale", "org": f.org}),
    );
    assert_eq!(draft["header"]["accrueDepreciation"], true);
    let mut doc = draft;
    doc["date"] = json!("2026-04-10");
    doc["header"]["reason"] = json!("Наказ № 12 про продаж сервера");
    doc["tables"]["assets"] = json!([{"asset": asset}]);
    let saved = f.t.save_doc(doc, true);
    assert_eq!(saved["number"], "УП-000001");
    let row = &saved["tables"]["assets"][0];
    assert_eq!(row["cost"], "36000.00");
    assert_eq!(row["accumulated"], "2000.00");
    assert_eq!(row["residual"], "34000.00");
    let id = id_of(&saved["id"]);
    // April is the 3rd month: 3 000 − 2 000 = 1 000; accumulated 3 000; residual 33 000.
    assert_eq!(
        f.t.entry_triples(id),
        vec![
            tr("92", "131", "1000.00"),
            tr("131", "104", "3000.00"),
            tr("286", "104", "33000.00"),
        ]
    );
    let e = f.t.entries(id);
    assert_eq!(
        e[0].entry.content,
        "Амортизація «Сервер» (інв. № 0001) за квітень 2026 (місяць переведення до утримуваних для продажу)"
    );
    let asset_sub = Some(asset.to_string());
    assert_eq!(e[2].entry.dr_sub[0], asset_sub);
    assert_eq!(e[2].entry.cr_sub[0], asset_sub);
    assert_eq!(f.in_use(asset, "2026-04-30"), 0);
    assert_eq!(held_count(&f, asset, "2026-04-30"), 1);
    // The closings of April and of the following months no longer depreciate it.
    let out = f.close("2026-04");
    assert!(out.skipped);
    f.close_range("2026-05", "2026-06");
    assert_eq!(f.closing_amount("2026-05", asset), Amount::ZERO);
    assert_eq!(f.closing_amount("2026-06", asset), Amount::ZERO);
    assert_eq!(f.closing_tax("2026-06", asset), Amount::ZERO);
    // On 30.06 (between the decision and the sale) the asset is on 286 (balance line 1200).
    assert_eq!(f.asset_net("286", asset, "2026-06-30"), a("33000.00"));
    assert_eq!(f.asset_net("104", asset, "2026-06-30"), Amount::ZERO);
    assert_eq!(f.accumulated(asset, "2026-06-30"), Amount::ZERO);
    // Tax: 1 200 + April 600 = 1 800, frozen with the cost of 36 000 until the disposal from 286
    // (no tax depreciation after April, and the reclassification writes nothing off).
    assert_eq!(
        f.tax_balance(asset, "2026-06-30"),
        (a("36000.00"), a("1800.00"))
    );
}

#[test]
fn sale_of_an_asset_held_for_sale_writes_off_286() {
    let mut f = fx();
    let asset = server(&mut f);
    let reclass = reclassify(&mut f, "2026-04-10", asset, json!({}));
    f.close_range("2026-04", "2026-06");
    // The sale is entered on the basis of the reclassification.
    let draft = f.t.ok(
        "doc.new",
        json!({"type": "assets.disposal", "org": f.org, "basedOn": reclass}),
    );
    assert_eq!(draft["tables"]["assets"][0]["asset"], json!(asset));
    let mut doc = draft;
    doc["date"] = json!("2026-07-08");
    doc["header"]["kind"] = json!("SALE");
    doc["header"]["counterparty"] = json!(f.buyer);
    doc["header"]["contract"] = json!(f.sale);
    doc["tables"]["assets"][0]["amount"] = json!("30000");
    doc["tables"]["assets"][0]["vatRate"] = json!("20");
    let saved = f.t.save_doc(doc, true);
    // shown: the carrying amount on 286
    let row = &saved["tables"]["assets"][0];
    assert_eq!(row["cost"], "0.00");
    assert_eq!(row["accumulated"], "0.00");
    assert_eq!(row["residual"], "33000.00");
    assert_eq!(saved["totals"]["residual"], "33000.00");
    let id = id_of(&saved["id"]);
    // No depreciation in July: it stopped after April; 30 000 + VAT 6 000.
    assert_eq!(
        f.t.entry_triples(id),
        vec![
            tr("943", "286", "33000.00"),
            // The buyer's debt on 377 (the default).
            tr("377", "712", "36000.00"),
            // No advance: the liabilities go straight to 641.
            tr("712", "641", "6000.00"),
            // п. 188.1 ПКУ: 286 on 01.07 is 33 000; (33 000 − 30 000) × 20% = 600
            tr("949", "641", "600.00"),
        ]
    );
    let disposal_item = f.t.by_code("expense_item", "asset_disposal");
    let e = f.t.entries(id);
    assert_eq!(
        e[0].entry.dr_sub[0].as_deref(),
        Some(disposal_item.to_string().as_str())
    );
    assert_eq!(e[0].entry.cr_sub[0], Some(asset.to_string()));
    assert_eq!(f.asset_net("286", asset, "2026-07-31"), Amount::ZERO);
    assert_eq!(held_count(&f, asset, "2026-07-31"), 0);
    assert_eq!(f.in_use(asset, "2026-07-31"), 0);
    assert_eq!(
        f.tax_balance(asset, "2026-07-31"),
        (Amount::ZERO, Amount::ZERO)
    );
    // Tax differences of the year: accounting 3 × 1 000 = 3 000 + residual 33 000 = 36 000; tax 3 ×
    // 600 = 1 800 + tax residual 36 000 − 1 800 = 34 200 → 36 000; net 0.
    let d = f.t.ok(
        "assets.taxDifferences.get",
        json!({"org": f.org, "from": "2026-01-01", "to": "2026-12-31"}),
    );
    assert_eq!(d["accountingDepreciation"], "3000.00");
    assert_eq!(d["taxDepreciation"], "1800.00");
    assert_eq!(d["disposedBookValue"], "33000.00");
    assert_eq!(d["disposedTaxBookValue"], "34200.00");
    assert_eq!(d["increase"], "36000.00");
    assert_eq!(d["decrease"], "36000.00");
    assert_eq!(d["net"], "0.00");
    // April alone: the reclassification gives no residual values, only the depreciation of April,
    // 1 000 in accounting and 600 in tax accounting.
    let d = f.t.ok(
        "assets.taxDifferences.get",
        json!({"org": f.org, "from": "2026-04-01", "to": "2026-04-30"}),
    );
    assert_eq!(d["accountingDepreciation"], "1000.00");
    assert_eq!(d["taxDepreciation"], "600.00");
    assert_eq!(d["disposedBookValue"], "0.00");
    assert_eq!(d["disposedTaxBookValue"], "0.00");
    // July, the sale from 286: row 1.1.2 is the residual value moved to 286, 33 000; row 1.2.2 is
    // the tax residual value 36 000 − 1 800 = 34 200; 33 000 − 34 200 = −1 200.
    let d = f.t.ok(
        "assets.taxDifferences.get",
        json!({"org": f.org, "from": "2026-07-01", "to": "2026-07-31"}),
    );
    assert_eq!(d["accountingDepreciation"], "0.00");
    assert_eq!(d["taxDepreciation"], "0.00");
    assert_eq!(d["disposedBookValue"], "33000.00");
    assert_eq!(d["disposedTaxBookValue"], "34200.00");
    assert_eq!(d["net"], "-1200.00");
    let c = f.t.ok(
        "assets.card.get",
        json!({"asset": asset, "date": "2026-07-31"}),
    );
    assert_eq!(c["status"], "DISPOSED");
    assert_eq!(c["disposedOn"], "2026-07-08");
    assert_eq!(c["disposedBy"], json!(id));
    assert_eq!(c["heldForSaleOn"], Value::Null);
}

#[test]
fn card_list_and_schedule_of_an_asset_held_for_sale() {
    let mut f = fx();
    let asset = server(&mut f);
    let reclass = reclassify(
        &mut f,
        "2026-04-10",
        asset,
        json!({"accrueDepreciation": false}),
    );
    // Without the April depreciation: accumulated 2 000, residual 34 000.
    assert_eq!(
        f.t.entry_triples(reclass),
        vec![tr("131", "104", "2000.00"), tr("286", "104", "34000.00")]
    );
    let c = f.t.ok(
        "assets.card.get",
        json!({"asset": asset, "date": "2026-05-31"}),
    );
    assert_eq!(c["status"], "HELD_FOR_SALE");
    assert_eq!(c["status$"], "Утримується для продажу");
    assert_eq!(c["heldForSaleOn"], "2026-04-10");
    assert_eq!(c["heldForSaleBy"], json!(reclass));
    assert_eq!(c["disposedOn"], Value::Null);
    assert_eq!(c["monthsUsed"], 0);
    assert_eq!(c["cost"], "0.00");
    assert_eq!(c["heldForSale"], "34000.00");
    assert_eq!(c["bookValue"], "34000.00");
    // The tax side is frozen at the reclassification: February and March, 2 × 600 = 1 200; the
    // second amount is the residual value moved to 286, 34 000.
    assert_eq!(c["tax"]["cost"], "36000.00");
    assert_eq!(c["tax"]["accumulated"], "1200.00");
    assert_eq!(c["tax"]["bookValue"], "34800.00");
    assert_eq!(c["tax"]["heldBookValue"], "34000.00");
    // Before the reclassification it was in use.
    let c = f.t.ok(
        "assets.card.get",
        json!({"asset": asset, "date": "2026-04-09"}),
    );
    assert_eq!(c["status"], "IN_USE");
    assert_eq!(c["heldForSale"], "0.00");
    assert_eq!(c["tax"]["heldBookValue"], Value::Null);

    let err = f.t.err(
        "assets.depreciationSchedule.get",
        json!({"asset": asset, "date": "2026-05-31"}),
    );
    assert!(
        err.message.contains("утримується для продажу"),
        "{}",
        err.message
    );

    let r =
        f.t.report("assets.list", json!({"org": f.org, "date": "2026-05-31"}));
    let groups: Vec<&str> = r
        .rows
        .iter()
        .map(|g| g.cells["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        groups,
        vec!["286 Необоротні активи та групи вибуття, утримувані для продажу"]
    );
    let g = &r.rows[0];
    assert_eq!(g.amount_of("cost"), a("34000.00"));
    assert_eq!(g.amount_of("depreciation"), Amount::ZERO);
    assert_eq!(g.amount_of("bookValue"), a("34000.00"));
    // The tax cost stays, frozen: 36 000 − 1 200 = 34 800.
    assert_eq!(g.amount_of("taxCost"), a("36000.00"));
    assert_eq!(g.amount_of("taxBookValue"), a("34800.00"));
    let line = &g.children[0];
    assert_eq!(line.cells["name"], "Сервер");
    assert_eq!(line.cells["commissionedOn"], "2026-01-15");
    assert_eq!(
        line.cells["method"],
        "Не амортизується (утримується для продажу)"
    );
    assert_eq!(
        line.drill["cost"],
        Drill::report(
            "account_card",
            json!({"org": f.org, "from": "2026-01-01", "to": "2026-05-31", "account": "286", "sub1": asset})
        )
    );
}

#[test]
fn liquidation_of_an_asset_held_for_sale() {
    let mut f = fx();
    let asset = server(&mut f);
    reclassify(&mut f, "2026-04-10", asset, json!({}));
    let id = f.t.post_doc(
        "assets.disposal",
        f.org,
        "2026-05-15",
        json!({"kind": "LIQUIDATION", "reason": "Пошкоджено під час зберігання", "vatExemption": "DISMANTLING_DOC", "exemptionDocDate": "2026-12-31", "exemptionDocNumber": "1"}),
        json!({"assets": [{"asset": asset}]}),
    );
    // 33 000 on 286 → 976, no depreciation of May
    assert_eq!(f.t.entry_triples(id), vec![tr("976", "286", "33000.00")]);
    assert_eq!(f.asset_net("286", asset, "2026-05-31"), Amount::ZERO);
    // The tax side, frozen since April (36 000 − 3 × 600), now leaves together with the book
    // residual value moved to 286: rows 1.1.2 = 33 000 and 1.2.2 = 34 200 in May.
    assert_eq!(
        f.tax_balance(asset, "2026-05-14"),
        (a("36000.00"), a("1800.00"))
    );
    assert_eq!(
        f.tax_balance(asset, "2026-05-31"),
        (Amount::ZERO, Amount::ZERO)
    );
    let d = f.t.ok(
        "assets.taxDifferences.get",
        json!({"org": f.org, "from": "2026-05-01", "to": "2026-05-31"}),
    );
    assert_eq!(d["disposedBookValue"], "33000.00");
    assert_eq!(d["disposedTaxBookValue"], "34200.00");
    assert_eq!(d["net"], "-1200.00");
}

#[test]
fn reclassification_state_checks() {
    let mut f = fx();
    let never = f.asset("Не введений", json!({}));
    let doc = f.t.doc_json(
        "assets.held_for_sale",
        f.org,
        "2026-04-05",
        json!({}),
        json!({"assets": [{"asset": never}]}),
    );
    let err = f.t.err("doc.save", json!({"doc": doc, "post": true}));
    assert_eq!(err.data["messages"][0]["field"], "assets[0].asset");
    assert!(
        err.message.contains("не перебуває в експлуатації"),
        "{}",
        err.message
    );
    // an empty table
    let doc = f.t.doc_json(
        "assets.held_for_sale",
        f.org,
        "2026-04-05",
        json!({}),
        json!({"assets": []}),
    );
    let err = f.t.err("doc.save", json!({"doc": doc, "post": true}));
    assert_eq!(err.data["messages"][0]["field"], "assets");

    let asset = server(&mut f);
    reclassify(&mut f, "2026-04-10", asset, json!({}));
    // twice
    let doc = f.t.doc_json(
        "assets.held_for_sale",
        f.org,
        "2026-04-20",
        json!({}),
        json!({"assets": [{"asset": asset}]}),
    );
    let err = f.t.err("doc.save", json!({"doc": doc, "post": true}));
    assert!(
        err.message
            .contains("уже переведено до утримуваних для продажу 10.04.2026"),
        "{}",
        err.message
    );
    // No output, receipt, commissioning or opening balances for an asset held for sale.
    let doc = f.t.doc_json(
        "assets.receipt",
        f.org,
        "2026-04-20",
        json!({"counterparty": f.supplier, "contract": f.purchase}),
        json!({"assets": [{"asset": asset, "amount": "100", "vatRate": "20"}]}),
    );
    let err = f.t.err("doc.save", json!({"doc": doc, "post": true}));
    assert!(
        err.message.contains("утримується для продажу"),
        "{}",
        err.message
    );
    let doc = f.t.doc_json(
        "assets.commissioning",
        f.org,
        "2026-04-20",
        json!({}),
        json!({"assets": [{"asset": asset}]}),
    );
    let err = f.t.err("doc.save", json!({"doc": doc, "post": true}));
    assert!(
        err.message.contains("утримується для продажу"),
        "{}",
        err.message
    );
    let doc = f.t.doc_json(
        "assets.opening",
        f.org,
        "2026-04-20",
        json!({}),
        json!({"assets": [{"asset": asset, "commissionedOn": "2026-01-15", "cost": "100"}]}),
    );
    let err = f.t.err("doc.save", json!({"doc": doc, "post": true}));
    assert!(
        err.message.contains("утримуваний для продажу"),
        "{}",
        err.message
    );
}

#[test]
fn unposting_restores_the_asset_in_use() {
    let mut f = fx();
    let asset = server(&mut f);
    let reclass = reclassify(&mut f, "2026-04-10", asset, json!({}));
    let sale = f.t.post_doc(
        "assets.disposal",
        f.org,
        "2026-05-12",
        json!({"kind": "SALE", "counterparty": f.buyer, "contract": f.sale}),
        json!({"assets": [{"asset": asset, "amount": "30000", "vatRate": "20"}]}),
    );
    f.t.ok("doc.unpost", json!({"id": sale}));
    assert_eq!(held_count(&f, asset, "2026-05-31"), 1);
    assert_eq!(f.asset_net("286", asset, "2026-05-31"), a("33000.00"));
    f.t.ok("doc.unpost", json!({"id": reclass}));
    assert_eq!(held_count(&f, asset, "2026-05-31"), 0);
    assert_eq!(f.in_use(asset, "2026-05-31"), 1);
    assert_eq!(f.asset_net("286", asset, "2026-05-31"), Amount::ZERO);
    assert_eq!(f.asset_net("104", asset, "2026-05-31"), a("36000.00"));
    // Depreciation resumes: April 1 000, May 1 000.
    f.close_range("2026-04", "2026-05");
    assert_eq!(f.closing_amount("2026-04", asset), a("1000.00"));
    assert_eq!(f.closing_amount("2026-05", asset), a("1000.00"));
}

#[test]
fn low_value_asset_held_for_sale_keeps_the_second_half_until_the_sale() {
    let mut f = fx();
    f.set_mnma_half("2026-01-01");
    let chair = f.asset(
        "Крісло",
        json!({"account": "112", "taxGroup": "11", "usefulLife": null, "taxUsefulLife": null}),
    );
    f.receive("2026-01-05", &[(chair, "5000.01", "20")]);
    f.commission("2026-01-10", &[chair]);
    // 50% at commissioning: 2 500.01; the rest 2 500.00 moves to 286 without depreciation
    let reclass = reclassify(&mut f, "2026-03-03", chair, json!({}));
    assert_eq!(
        f.t.entry_triples(reclass),
        vec![tr("132", "112", "2500.01"), tr("286", "112", "2500.00")]
    );
    let sale = f.t.post_doc(
        "assets.disposal",
        f.org,
        "2026-04-07",
        json!({"kind": "SALE", "counterparty": f.buyer, "contract": f.sale}),
        json!({"assets": [{"asset": chair, "amount": "1000", "vatRate": "20"}]}),
    );
    // A document saved without `debtAccount` (raw API, documents of earlier versions) gets 377,
    // without the settlements register.
    assert_eq!(
        f.t.entry_triples(sale),
        vec![
            tr("943", "286", "2500.00"),
            tr("377", "712", "1200.00"),
            // No advance: the liabilities go straight to 641.
            tr("712", "641", "200.00"),
            // п. 188.1 ПКУ: 286 on 01.04 is 2 500; (2 500 − 1 000) × 20% = 300
            tr("949", "641", "300.00"),
        ]
    );
    // tax: the second half 2 500.00 at the removal from the balance, then everything is
    // written off
    let mv = f.t.ok("doc.movements.get", json!({"id": sale}));
    let tax = mv["registers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["register"] == "assets.tax_depreciation")
        .unwrap();
    let rows = tax["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 3, "{rows:#?}");
    assert_eq!(rows[0]["operation"], "ACCRUAL");
    assert_eq!(rows[0]["amount"], "2500.00");
    // The book residual value moved to 286 leaves with the asset; a group 11 asset stays outside
    // the differences of ст. 138, but the amount is still kept.
    assert_eq!(rows[1]["operation"], "HELD_FOR_SALE");
    assert_eq!(rows[1]["book"], "2500.00");
    assert_eq!(rows[2]["operation"], "DISPOSAL");
    assert_eq!(rows[2]["cost"], "5000.01");
    assert_eq!(rows[2]["amount"], "5000.01");
    assert_eq!(
        f.tax_balance(chair, "2026-04-30"),
        (Amount::ZERO, Amount::ZERO)
    );
    assert_eq!(f.asset_net("286", chair, "2026-04-30"), Amount::ZERO);
}
