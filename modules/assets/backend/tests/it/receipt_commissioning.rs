//! Documents «Надходження» and «Введення в експлуатацію» over RPC: entries, registers,
//! validation, «ввести на підставі», МНМА 100% and 50/50.

use crate::common::*;
use engine::prelude::*;
use engine::testing::date;
use pretty_assertions::assert_eq;

fn settlements(f: &Fx) -> (Amount, Amount) {
    let (org, cp, contract) = (f.org, f.supplier, f.purchase);
    f.t.read(|ctx| {
        let r = ctx.balance_total(
            "settlements",
            &org,
            MomentBound::end_of_day(date("2026-12-31")),
            &DimFilter::new()
                .eq("counterparty", cp)
                .eq("contract", contract)
                .eq("side", "SUPPLIER"),
        )?;
        Ok((r.amount("amount").unwrap(), r.amount("vatAmount").unwrap()))
    })
}

#[test]
fn receipt_posts_cost_vat_and_registers() {
    let mut f = fx();
    let asset = f.asset("Сервер", json!({}));
    let doc = f.t.doc_json(
        "assets.receipt",
        f.org,
        "2026-01-12",
        json!({"counterparty": f.supplier, "contract": f.purchase, "incomingNumber": "ВН-17"}),
        json!({"assets": [{"asset": asset, "amount": "30000", "vatRate": "20"}]}),
    );
    let saved = f.t.save_doc(doc, true);
    assert_eq!(saved["number"], "НА-000001");
    assert_eq!(saved["status"], "POSTED");
    // 30 000 × 20% = 6 000; total 36 000
    assert_eq!(saved["tables"]["assets"][0]["vat"], "6000.00");
    assert_eq!(saved["tables"]["assets"][0]["total"], "36000.00");
    assert_eq!(saved["totals"]["amount"], "30000.00");
    assert_eq!(saved["totals"]["vat"], "6000.00");
    assert_eq!(saved["totals"]["total"], "36000.00");
    assert_eq!(saved["tables"]["assets"][0]["asset$"], "Сервер");
    let id = id_of(&saved["id"]);
    assert_eq!(
        f.t.entry_triples(id),
        vec![tr("152", "631", "30000.00"), tr("644", "631", "6000.00")]
    );
    let e = f.t.entries(id);
    assert_eq!(
        e[0].entry.dr_sub[0].as_deref(),
        Some(asset.to_string().as_str())
    );
    assert_eq!(
        e[0].entry.cr_sub[0].as_deref(),
        Some(f.supplier.to_string().as_str())
    );
    assert_eq!(
        e[0].entry.cr_sub[1].as_deref(),
        Some(f.purchase.to_string().as_str())
    );
    assert_eq!(e[0].entry.content, "Надходження «Сервер» (інв. № 0001)");
    assert_eq!(settlements(&f), (a("36000.00"), a("6000.00")));
    // vat_events (in, shipment)
    let mv = f.t.ok("doc.movements.get", json!({"id": id}));
    let vat = mv["registers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["register"] == "vat_events")
        .unwrap();
    let row = &vat["rows"][0];
    assert_eq!(row["direction"], "IN");
    assert_eq!(row["event"], "SHIPMENT");
    assert_eq!(row["amountWithVat"], "36000.00");
    assert_eq!(row["vatAmount"], "6000.00");
    assert_eq!(row["rateBp"], 2000);
    // unposting removes everything
    f.t.ok("doc.unpost", json!({"id": id}));
    assert!(f.t.entry_triples(id).is_empty());
    assert_eq!(settlements(&f), (Amount::ZERO, Amount::ZERO));
}

#[test]
fn receipt_groups_vat_events_by_rate_and_skips_exempt() {
    let mut f = fx();
    let a1 = f.asset("Сервер", json!({}));
    let a2 = f.asset(
        "Книги",
        json!({"account": "111", "taxGroup": "10", "usefulLife": null, "taxUsefulLife": null}),
    );
    let a3 = f.asset(
        "Ліцензія",
        json!({"account": "127", "taxGroup": "NMA6", "usefulLife": 12, "taxUsefulLife": 24}),
    );
    // VAT: 30 000 × 20% = 6 000; 1 000.50 × 7% = 70.035 → 70.04; exempt: 0.
    let id = f.receive(
        "2026-01-12",
        &[
            (a1, "30000", "20"),
            (a2, "1000.50", "7"),
            (a3, "500", "EXEMPT"),
        ],
    );
    assert_eq!(
        f.t.entry_triples(id),
        vec![
            tr("152", "631", "30000.00"),
            tr("644", "631", "6000.00"),
            // Library funds (111): 153 «Придбання (виготовлення) інших необоротних матеріальних
            // активів» (Наказ 291).
            tr("153", "631", "1000.50"),
            tr("644", "631", "70.04"),
            tr("154", "631", "500.00"),
        ]
    );
    // settlements: 36 000 + 1 070.54 + 500 = 37 570.54, VAT 6 070.04
    assert_eq!(settlements(&f), (a("37570.54"), a("6070.04")));
    let mv = f.t.ok("doc.movements.get", json!({"id": id}));
    let rows = mv["registers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["register"] == "vat_events")
        .unwrap()["rows"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(rows.len(), 2, "exempt rows do not create VAT events");
    let bp: Vec<i64> = rows.iter().map(|r| r["rateBp"].as_i64().unwrap()).collect();
    assert!(bp.contains(&2000) && bp.contains(&700));
}

#[test]
fn receipt_offsets_advance_paid_to_supplier() {
    let mut f = fx();
    // Advance paid earlier: settlements −10 000 (Dt 371).
    f.t.post_doc(
        "opening_balance",
        f.org,
        "2025-12-31",
        json!({}),
        json!({"settlements": [{"counterparty": f.supplier, "contract": f.purchase,
                                "side": "SUPPLIER", "amount": "-10000"}]}),
    );
    let asset = f.asset("Сервер", json!({}));
    let id = f.receive("2026-01-12", &[(asset, "30000", "20")]);
    // Offset = min(10 000, 36 000) = 10 000.
    assert_eq!(
        f.t.entry_triples(id),
        vec![
            tr("152", "631", "30000.00"),
            tr("644", "631", "6000.00"),
            tr("631", "371", "10000.00"),
        ]
    );
    // −10 000 + 36 000 = 26 000 still owed
    assert_eq!(settlements(&f).0, a("26000.00"));
    assert_eq!(f.t.net(f.org, "371", "2026-01-31"), Amount::ZERO);
    assert_eq!(f.t.net(f.org, "631", "2026-01-31"), a("-26000.00"));
}

#[test]
fn receipt_validation() {
    let mut f = fx();
    let asset = f.asset("Сервер", json!({}));
    let other = f.t.counterparty("Інший");
    let foreign_contract =
        f.t.contract(f.org, engine::typed::Ref::new(other), "PURCHASE");
    let doc = f.t.doc_json(
        "assets.receipt",
        f.org,
        "2026-01-12",
        json!({"counterparty": f.supplier, "contract": foreign_contract}),
        json!({"assets": [{"asset": asset, "amount": "0", "vatRate": "20"},
                          {"asset": asset, "amount": "10", "vatRate": "20"}]}),
    );
    let err =
        f.t.err("doc.save", json!({"doc": doc.clone(), "post": true}));
    assert_eq!(err.code, 1001);
    assert_eq!(err.data["kind"], "VALIDATION");
    let msgs: Vec<(String, String)> = err.data["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| {
            (
                m["field"].as_str().unwrap().into(),
                m["message"].as_str().unwrap().into(),
            )
        })
        .collect();
    // Document order: the header, then the rows (the contract is checked by its choice conditions).
    assert_eq!(
        msgs,
        vec![
            (
                "contract".into(),
                "Договір «Договір №6» укладено з іншим контрагентом".to_string()
            ),
            (
                "assets[0].amount".into(),
                "Необоротні активи, рядок 1: сума має бути більшою за нуль".into()
            ),
            (
                "assets[1].asset".into(),
                "Необоротні активи, рядок 2: актив уже вказано в рядку 1".into()
            ),
        ]
    );
    // A draft can be saved anyway.
    let saved = f.t.save_doc(doc, false);
    assert_eq!(saved["status"], "DRAFT");
    // no rows
    let doc = f.t.doc_json(
        "assets.receipt",
        f.org,
        "2026-01-12",
        json!({"counterparty": f.supplier, "contract": f.purchase}),
        json!({"assets": []}),
    );
    let err = f.t.err("doc.save", json!({"doc": doc, "post": true}));
    assert_eq!(err.data["messages"][0]["field"], "assets");
    // required header
    let doc = f.t.doc_json(
        "assets.receipt",
        f.org,
        "2026-01-12",
        json!({}),
        json!({"assets": [{"asset": asset, "amount": "10", "vatRate": "20"}]}),
    );
    let err = f.t.err("doc.save", json!({"doc": doc, "post": true}));
    assert_eq!(err.data["messages"][0]["field"], "counterparty");
}

#[test]
fn receipt_for_an_asset_in_use_collects_improvement_costs() {
    // П(С)БО 7 п. 14: costs of an improvement of an asset in use are capital investments
    // (Dt 152 Ct 631) until «Поліпшення (модернізація) необоротних активів» adds them to the initial cost
    let mut f = fx();
    let asset = f.acquire("Сервер", json!({}), "36000", "2026-01-05", "2026-01-10");
    let id = f.receive("2026-01-20", &[(asset, "1000", "20")]);
    assert_eq!(
        f.t.entry_triples(id),
        vec![tr("152", "631", "1000.00"), tr("644", "631", "200.00")]
    );
    assert_eq!(f.asset_net("152", asset, "2026-01-31"), a("1000.00"));
}

#[test]
fn commissioning_moves_capital_investments_to_the_asset_account() {
    let mut f = fx();
    let asset = f.asset("Сервер", json!({}));
    // Two receipts: equipment 30 000 and installation 6 000 → initial cost 36 000.
    let receipt = f.receive("2026-01-05", &[(asset, "30000", "20")]);
    f.receive("2026-01-08", &[(asset, "6000", "20")]);
    // «на підставі» the first receipt
    let draft = f.t.ok(
        "doc.new",
        json!({"type": "assets.commissioning", "org": f.org, "basedOn": receipt}),
    );
    assert_eq!(draft["basedOn"], json!(receipt));
    assert_eq!(draft["tables"]["assets"][0]["asset"], json!(asset));
    // Shown cost: balance of 152 at the end of «today» (10.01.2026) = 36 000.
    assert_eq!(draft["tables"]["assets"][0]["cost"], "36000.00");
    let mut doc = draft.clone();
    doc["date"] = json!("2026-01-10");
    let saved = f.t.save_doc(doc, true);
    assert_eq!(saved["number"], "ВЕ-000001");
    // A posted document shows the cost before itself.
    assert_eq!(saved["tables"]["assets"][0]["cost"], "36000.00");
    assert_eq!(saved["totals"]["total"], "36000.00");
    let id = id_of(&saved["id"]);
    assert_eq!(f.t.entry_triples(id), vec![tr("104", "152", "36000.00")]);
    assert_eq!(f.asset_net("152", asset, "2026-01-31"), Amount::ZERO);
    assert_eq!(f.in_use(asset, "2026-01-10"), 1);
    assert_eq!(
        f.tax_balance(asset, "2026-01-31"),
        (a("36000.00"), Amount::ZERO)
    );
    // The document structure shows the receipt → commissioning chain.
    let related = f.t.ok("links.get", json!({"id": id}));
    assert_eq!(related["roots"][0]["id"], json!(receipt));

    // A second commissioning of the same asset.
    let doc = f.t.doc_json(
        "assets.commissioning",
        f.org,
        "2026-01-15",
        json!({}),
        json!({"assets": [{"asset": asset}]}),
    );
    let err = f.t.err("doc.save", json!({"doc": doc, "post": true}));
    assert_eq!(
        err.message,
        "Необоротні активи, рядок 1: «Сервер» (інв. № 0001) уже введено в експлуатацію 10.01.2026; витрати на поліпшення включіть до первісної вартості документом «Поліпшення (модернізація) необоротних активів»"
    );
    // Unposting returns the cost to 152.
    f.t.ok("doc.unpost", json!({"id": id}));
    assert_eq!(f.asset_net("152", asset, "2026-01-31"), a("36000.00"));
    assert_eq!(f.in_use(asset, "2026-01-31"), 0);
}

#[test]
fn commissioning_checks_cost_and_threshold() {
    let mut f = fx();
    // Nothing on 152.
    let empty = f.asset("Порожній", json!({}));
    let doc = f.t.doc_json(
        "assets.commissioning",
        f.org,
        "2026-01-15",
        json!({}),
        json!({"assets": [{"asset": empty}]}),
    );
    let err = f.t.err("doc.save", json!({"doc": doc, "post": true}));
    assert_eq!(err.data["messages"][0]["field"], "assets[0].asset");
    assert!(
        err.message.contains("на рахунку 152 немає вартості"),
        "{}",
        err.message
    );

    // Fixed asset must cost more than 20 000 (policy threshold).
    let cheap = f.asset("Монітор", json!({}));
    f.receive("2026-01-05", &[(cheap, "20000", "20")]);
    let doc = f.t.doc_json(
        "assets.commissioning",
        f.org,
        "2026-01-15",
        json!({}),
        json!({"assets": [{"asset": cheap}]}),
    );
    let err = f.t.err("doc.save", json!({"doc": doc, "post": true}));
    assert_eq!(
        err.message,
        "Необоротні активи, рядок 1: первісна вартість «Монітор» (інв. № 0002) (20 000,00 грн) не перевищує вартісної межі 20 000,00 грн з облікової політики; облікуйте об'єкт як МНМА на рахунку 112"
    );
    // 20 000.01 is above the threshold
    let ok = f.asset("Монітор 2", json!({}));
    f.receive("2026-01-05", &[(ok, "20000.01", "20")]);
    f.commission("2026-01-15", &[ok]);

    // МНМА must not cost more than the threshold
    let big = f.asset(
        "Шафа",
        json!({"account": "112", "taxGroup": "11", "usefulLife": null, "taxUsefulLife": null}),
    );
    f.receive("2026-01-05", &[(big, "20000.01", "20")]);
    let doc = f.t.doc_json(
        "assets.commissioning",
        f.org,
        "2026-01-15",
        json!({}),
        json!({"assets": [{"asset": big}]}),
    );
    let err = f.t.err("doc.save", json!({"doc": doc, "post": true}));
    assert!(
        err.message.contains("перевищує вартісну межу МНМА"),
        "{}",
        err.message
    );

    // Residual value above the cost.
    let r = f.asset("Прилад", json!({"residualValue": "50000"}));
    f.receive("2026-01-05", &[(r, "30000", "20")]);
    let doc = f.t.doc_json(
        "assets.commissioning",
        f.org,
        "2026-01-15",
        json!({}),
        json!({"assets": [{"asset": r}]}),
    );
    let err = f.t.err("doc.save", json!({"doc": doc, "post": true}));
    assert!(
        err.message.contains("ліквідаційна вартість"),
        "{}",
        err.message
    );
}

#[test]
fn commissioning_respects_the_period_lock() {
    let mut f = fx();
    let asset = f.asset("Сервер", json!({}));
    f.receive("2026-01-05", &[(asset, "30000", "20")]);
    f.t.set_lock(f.org, Some("2026-01-31"));
    let doc = f.t.doc_json(
        "assets.commissioning",
        f.org,
        "2026-01-15",
        json!({}),
        json!({"assets": [{"asset": asset}]}),
    );
    let err = f.t.err("doc.save", json!({"doc": doc, "post": true}));
    assert_eq!(err.code, 1002);
}

#[test]
fn low_value_asset_is_depreciated_100_percent_at_commissioning() {
    let mut f = fx();
    let chair = f.asset(
        "Крісло",
        json!({"account": "112", "taxGroup": "11", "usefulLife": null, "taxUsefulLife": null}),
    );
    f.receive("2026-01-05", &[(chair, "6000", "20")]);
    let c = f.commission("2026-01-10", &[chair]);
    // Dt 112 Ct 153 6 000 (Наказ 291: 153 for other tangible assets); 100%: Dt 92 Ct 132 6 000
    assert_eq!(
        f.t.entry_triples(c),
        vec![tr("112", "153", "6000.00"), tr("92", "132", "6000.00")]
    );
    let e = &f.t.entries(c)[1];
    assert_eq!(
        e.entry.content,
        "Амортизація «Крісло» (інв. № 0001) (100% вартості)"
    );
    assert_eq!(
        f.tax_balance(chair, "2026-01-31"),
        (a("6000.00"), a("6000.00"))
    );
    // Monthly closing does not touch МНМА.
    let out = f.close("2026-02");
    assert_eq!(f.closing_amount("2026-02", chair), Amount::ZERO);
    assert!(out.skipped);
}

#[test]
fn low_value_asset_50_50() {
    let mut f = fx();
    f.set_mnma_half("2026-01-01");
    let chair = f.asset(
        "Крісло",
        json!({"account": "112", "taxGroup": "11", "usefulLife": null, "taxUsefulLife": null}),
    );
    f.receive("2026-01-05", &[(chair, "5000.01", "20")]);
    let c = f.commission("2026-01-10", &[chair]);
    // 5 000.01 × 50% = 2 500.005 → 2 500.01
    assert_eq!(
        f.t.entry_triples(c),
        vec![tr("112", "153", "5000.01"), tr("92", "132", "2500.01")]
    );
    assert_eq!(
        f.t.entries(c)[1].entry.content,
        "Амортизація «Крісло» (інв. № 0001) (50% вартості при введенні в експлуатацію)"
    );
    assert_eq!(
        f.tax_balance(chair, "2026-01-31"),
        (a("5000.01"), a("2500.01"))
    );
    // The second half at liquidation: 5 000.01 − 2 500.01 = 2 500.00, then Dt 132 Ct 112. The
    // write-off of a low-value asset bought with VAT gives ПЗ за пп. «г» п. 198.5 ПКУ on the
    // residual value at 01.05: 2 500.00 × 20 % = 500.00 (a provisional decision).
    let d = f.t.post_doc(
        "assets.disposal",
        f.org,
        "2026-05-20",
        json!({"kind": "LIQUIDATION"}),
        json!({"assets": [{"asset": chair, "inputVat": "VAT_20"}]}),
    );
    assert_eq!(
        f.t.entry_triples(d),
        vec![
            tr("976", "641", "500.00"),
            tr("92", "132", "2500.00"),
            tr("132", "112", "5000.01")
        ]
    );
    assert_eq!(
        f.tax_balance(chair, "2026-05-31"),
        (Amount::ZERO, Amount::ZERO)
    );
    assert_eq!(f.asset_net("112", chair, "2026-05-31"), Amount::ZERO);
    assert_eq!(f.asset_net("132", chair, "2026-05-31"), Amount::ZERO);
}

#[test]
fn library_funds_follow_the_same_policy() {
    let mut f = fx();
    let books = f.asset(
        "Бібліотека",
        json!({"account": "111", "taxGroup": "10", "usefulLife": null, "taxUsefulLife": null}),
    );
    // No threshold for library funds: 25 000 is accepted.
    f.receive("2026-01-05", &[(books, "25000", "EXEMPT")]);
    let c = f.commission("2026-01-10", &[books]);
    assert_eq!(
        f.t.entry_triples(c),
        vec![tr("111", "153", "25000.00"), tr("92", "132", "25000.00")]
    );
}

/// Policy with a cost limit of fixed assets (П(С)БО 7 п. 5.2) and assets options.
fn threshold_policy(f: &mut Fx, limit: i64, assets: Value) {
    threshold_policy_with(f, limit, "100", assets);
}

/// The options of the section `assets` (НП(С)БО 7 п. 5.2, п. 27): the cost limit, the method of
/// МНМА (`100` / `50_50`) and the other options of `assets`.
fn threshold_policy_with(f: &mut Fx, limit: i64, mnma: &str, assets: Value) {
    let mut section = match assets {
        Value::Object(m) => m,
        _ => serde_json::Map::new(),
    };
    section.insert("assetThreshold".into(), json!(Amount::from_int(limit)));
    section.insert("mnmaMethod".into(), json!(mnma));
    let mut policy = AccountingPolicy::default();
    policy.merge_json("assets", Value::Object(section));
    f.t.set_policy(f.org, "2026-01-01", &policy);
}

#[test]
fn tax_group_11_on_104_is_depreciated_at_commissioning() {
    // The policy limit is 6 000; 15 000 on 104, group 11: accounting 15 000 / 60 = 250.00 a month
    // from February, tax 100 % (15 000.00) in the first month of use.
    let mut f = fx();
    threshold_policy(&mut f, 6000, json!({}));
    let asset = f.acquire(
        "Верстат",
        json!({"usefulLife": 60, "taxGroup": "11", "taxUsefulLife": null}),
        "15000",
        "2026-01-10",
        "2026-01-12",
    );
    assert_eq!(
        f.tax_balance(asset, "2026-01-31"),
        (a("15000.00"), a("15000.00"))
    );
    f.close_range("2026-01", "2026-02");
    assert_eq!(f.closing_amount("2026-02", asset), a("250.00"));
    assert_eq!(f.closing_tax("2026-02", asset), Amount::ZERO);
}

#[test]
fn tax_group_11_half_at_commissioning_and_half_at_disposal() {
    // The tax register of group 11 follows the accounting method of low-value assets.
    let mut f = fx();
    threshold_policy_with(&mut f, 6000, "50_50", json!({}));
    let asset = f.acquire(
        "Верстат",
        json!({"usefulLife": 60, "taxGroup": "11", "taxUsefulLife": null}),
        "15000",
        "2026-01-10",
        "2026-01-12",
    );
    assert_eq!(f.tax_balance(asset, "2026-01-31").1, a("7500.00"));
}

#[test]
fn low_value_asset_of_group_4_is_depreciated_monthly_for_tax() {
    // Limit of the policy 30 000; 25 000 on 112, group 4: accounting 100 % at commissioning, tax
    // 25 000 / 60 = 416.67 a month from February.
    let mut f = fx();
    threshold_policy(&mut f, 30000, json!({}));
    let asset = f.acquire(
        "Ноутбук",
        json!({"account": "112", "usefulLife": null, "taxGroup": "4", "taxUsefulLife": 60}),
        "25000",
        "2026-01-10",
        "2026-01-12",
    );
    assert_eq!(f.accumulated(asset, "2026-01-31"), a("25000.00"));
    assert_eq!(
        f.tax_balance(asset, "2026-01-31"),
        (a("25000.00"), Amount::ZERO)
    );
    f.close_range("2026-01", "2026-03");
    assert_eq!(f.closing_amount("2026-02", asset), Amount::ZERO);
    assert_eq!(f.closing_tax("2026-02", asset), a("416.67"));
    assert_eq!(f.closing_tax("2026-03", asset), a("416.66"));
}

#[test]
fn tax_group_must_fit_the_cost_at_commissioning() {
    let mut f = fx();
    threshold_policy(&mut f, 6000, json!({}));
    let printer = f.asset(
        "Принтер",
        json!({"usefulLife": 48, "taxGroup": "11", "taxUsefulLife": null}),
    );
    f.receive("2026-01-10", &[(printer, "25000", "20")]);
    let err = f.t.err(
        "doc.save",
        json!({"doc": {"type": "assets.commissioning", "org": f.org, "date": "2026-01-12",
                        "header": {}, "tables": {"assets": [{"asset": printer}]}}, "post": true}),
    );
    assert_eq!(err.code, 1001);
    assert!(
        err.message.contains("перевищує податкову вартісну межу"),
        "{}",
        err.message
    );
    let desk = f.asset(
        "Стіл",
        json!({"account": "106", "taxGroup": "6", "taxUsefulLife": 48}),
    );
    f.receive("2026-01-10", &[(desk, "15000", "20")]);
    let err = f.t.err(
        "doc.save",
        json!({"doc": {"type": "assets.commissioning", "org": f.org, "date": "2026-01-12",
                        "header": {}, "tables": {"assets": [{"asset": desk}]}}, "post": true}),
    );
    assert!(err.message.contains("групи 11"), "{}", err.message);
}
