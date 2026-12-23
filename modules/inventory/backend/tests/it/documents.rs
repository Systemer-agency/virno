//! Documents of the module over RPC: metadata, defaults, recalculation, validation, posting,
//! «на підставі» and `inventory.count.fill`.

use crate::common::{Fx, a, fx, fx_with, id_of, q};
use engine::prelude::*;
use pretty_assertions::assert_eq;

fn meta(f: &mut Fx, code: &str) -> Value {
    let all = f.t.ok("meta.documentTypes", json!({}));
    all.as_array()
        .unwrap()
        .iter()
        .find(|m| m["code"] == code)
        .cloned()
        .unwrap_or_else(|| panic!("no metadata of {code}"))
}

/// Opening stock used by the scenarios: sugar 10 × 10.00 + 10 × 12.00, salt 20 × 3.00.
fn stocked() -> Fx {
    let mut f = fx();
    let (wh, sugar, salt) = (f.wh1, f.sugar, f.salt);
    f.receipt("2026-01-05", wh, sugar, "10", "100");
    f.receipt("2026-01-06", wh, sugar, "10", "120");
    f.receipt("2026-01-05", wh, salt, "20", "60");
    f
}

#[test]
fn metadata_of_the_documents() {
    let mut f = fx();
    let t = meta(&mut f, "inventory.stock_transfer");
    assert_eq!(t["label"], "Переміщення товарів");
    assert_eq!(t["module"], "inventory");
    assert_eq!(t["numberPrefix"], "ПМ-");
    assert_eq!(t["postable"], true);
    assert_eq!(t["fields"][0]["name"], "warehouseFrom");
    assert_eq!(t["fields"][0]["label"], "Склад-відправник");
    assert_eq!(t["fields"][0]["refType"], "warehouse");
    assert_eq!(t["tables"][0]["name"], "goods");
    assert_eq!(t["tables"][0]["label"], "Товари");
    assert_eq!(t["tables"][0]["fields"][2]["readOnly"], true);

    let w = meta(&mut f, "inventory.stock_writeoff");
    assert_eq!(w["label"], "Списання товарів");
    assert_eq!(w["basedOn"], json!(["inventory.count"]));
    let reason = &w["fields"][1];
    assert_eq!(reason["kind"], "ENUM");
    assert_eq!(reason["default"], "SHORTAGE");
    assert_eq!(
        reason["enumValues"][0]["label"],
        "Нестача за результатами інвентаризації"
    );
    // The account of the cost address of a row: its choice by the accounts of the write-off.
    let address = &w["tables"][0]["fields"][2];
    assert_eq!(address["kind"], "COST_ADDRESS");
    let account = &address["parts"][0];
    assert_eq!(account["name"], "account");
    let accounts: Vec<&str> = account["choice"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["param"] == "$account")
        .unwrap()["value"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    // The accounts that correspond to a credit of the stock accounts (Інструкція № 291, рах. 20,
    // 22, 26, 28); 943 (sale) and 946 (write-down) belong to other documents.
    assert_eq!(
        accounts,
        vec![
            "947", "23", "91", "92", "93", "949", "24", "151", "152", "153", "473", "474", "801",
            "802", "803", "804", "805", "806", "807", "808", "809", "84"
        ]
    );
    assert!(
        w["fields"][2]["hint"]
            .as_str()
            .unwrap()
            .contains("п. 198.5"),
        "conditional supply hint"
    );

    let s = meta(&mut f, "inventory.stock_surplus");
    assert_eq!(s["label"], "Оприбуткування лишків");
    assert_eq!(s["basedOn"], json!(["inventory.count"]));
    assert_eq!(s["numberPrefix"], "ОП-");

    let c = meta(&mut f, "inventory.count");
    assert_eq!(c["label"], "Інвентаризація товарів");
    assert_eq!(c["postable"], false);
    assert_eq!(c["numberPrefix"], "ІН-");
    // The form offers «Заповнити за обліковими залишками» once a warehouse is chosen.
    assert_eq!(c["commands"].as_array().unwrap().len(), 1);
    assert_eq!(c["commands"][0]["method"], "inventory.count.fill");
    assert_eq!(
        c["commands"][0]["label"],
        "Заповнити за обліковими залишками"
    );
    assert_eq!(c["commands"][0]["needs"], json!(["warehouse"]));
    assert!(
        c["commands"][0]["hint"]
            .as_str()
            .unwrap()
            .contains("обліковим залишком")
    );
    // The command's method is listed among the RPC methods.
    let methods = f.t.ok("rpc.discover", json!({}));
    assert!(
        methods["methods"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["name"] == c["commands"][0]["method"])
    );
    // The other documents have no commands.
    for code in [
        "inventory.stock_transfer",
        "inventory.stock_writeoff",
        "inventory.stock_surplus",
    ] {
        assert_eq!(meta(&mut f, code)["commands"], json!([]), "{code}");
    }
}

#[test]
fn transfer_recalc_estimates_cost_and_post_numbers_the_document() {
    let mut f = stocked();
    let (w1, w2, sugar, salt) = (f.wh1, f.wh2, f.sugar, f.salt);
    let mut doc = f.t.ok(
        "doc.new",
        json!({"type": "inventory.stock_transfer", "org": f.org}),
    );
    assert_eq!(doc["version"], 0);
    doc["date"] = json!("2026-01-10");
    doc["header"]["warehouseFrom"] = json!(w1);
    doc["header"]["warehouseTo"] = json!(w2);
    doc["tables"]["goods"] = json!([{"item": sugar, "qty": "12"}, {"item": salt, "qty": "5"}]);
    let r = f.t.ok("doc.recalculate", json!({"doc": doc}));
    // Sugar 10 × 10 + 2 × 12 = 124.00; salt 5 × 3 = 15.00.
    assert_eq!(r["tables"]["goods"][0]["amount"], "124.00");
    assert_eq!(r["tables"]["goods"][1]["amount"], "15.00");
    assert_eq!(r["totals"]["total"], "139.00");
    let saved = f.t.save_doc(r, true);
    assert_eq!(saved["number"], "ПМ-000001");
    assert_eq!(saved["status"], "POSTED");
    assert_eq!(saved["header"]["warehouseFrom$"], "Основний склад");
    let id = id_of(&saved);
    assert_eq!(f.cost(id), a("139"));
    // «Результат проведення»: GL and the stock movements of both warehouses
    let mv = f.t.ok("doc.movements.get", json!({"id": id}));
    let gl = mv["gl"].as_array().unwrap();
    assert_eq!(gl.len(), 2);
    assert_eq!(gl[0]["dr"], "281");
    assert_eq!(gl[0]["cr"], "281");
    assert_eq!(gl[0]["amount"], "124.00");
    let stock = mv["registers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["register"] == "stock")
        .unwrap();
    // sugar: 2 batches out of W1 and into W2; salt: one batch each way
    assert_eq!(stock["rows"].as_array().unwrap().len(), 6);
    // The journal shows the total.
    let list = f.t.ok(
        "doc.list",
        json!({"org": f.org, "types": ["inventory.stock_transfer"]}),
    );
    assert_eq!(list["items"][0]["total"], "139.00");
    f.assert_verified();
}

#[test]
fn transfer_validation() {
    let mut f = stocked();
    let service = f.t.service("Доставка");
    let doc = f.t.doc_json(
        "inventory.stock_transfer",
        f.org,
        "2026-01-10",
        json!({"warehouseFrom": f.wh1, "warehouseTo": f.wh1}),
        json!({"goods": [{"item": service, "qty": "1"}, {"item": f.sugar, "qty": "0"}]}),
    );
    let err = f.t.err("doc.save", json!({"doc": doc, "post": true}));
    assert_eq!(err.code, 1001);
    let messages: Vec<(String, String)> = err.data["messages"]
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
    assert_eq!(
        messages,
        vec![
            (
                "warehouseTo".into(),
                "Склад-отримувач має відрізнятися від складу-відправника".into()
            ),
            (
                "goods[0].item".into(),
                "Товари, рядок 1: «Доставка» — послуга, її не обліковують на складі".into()
            ),
            (
                "goods[1].qty".into(),
                "Товари, рядок 2: кількість має бути більшою за нуль".into()
            ),
        ]
    );
    // an empty document
    let doc = f.t.doc_json(
        "inventory.stock_transfer",
        f.org,
        "2026-01-10",
        json!({"warehouseFrom": f.wh1, "warehouseTo": f.wh2}),
        json!({"goods": []}),
    );
    let err =
        f.t.err("doc.save", json!({"doc": doc.clone(), "post": true}));
    assert_eq!(err.data["messages"][0]["field"], "goods");
    // Required header fields are checked by the engine on posting only: a draft can be saved.
    let mut draft = doc;
    draft["header"] = json!({});
    let saved = f.t.save_doc(draft, false);
    assert_eq!(saved["status"], "DRAFT");
    let err = f.t.err("doc.post", json!({"id": saved["id"]}));
    assert_eq!(err.code, 1001);
    assert!(err.message.contains("Склад-відправник"), "{}", err.message);
}

#[test]
fn writeoff_defaults_by_reason_and_posts_to_expense_accounts() {
    let mut f = stocked();
    let (wh, sugar, salt) = (f.wh1, f.sugar, f.salt);
    let shortage = f.t.by_code("expense_item", "shortage");
    let materials = f.t.by_code("expense_item", "materials");
    let production = f.t.by_code("expense_item", "production_materials");
    let mut doc = f.t.ok(
        "doc.new",
        json!({"type": "inventory.stock_writeoff", "org": f.org}),
    );
    assert_eq!(doc["header"]["reason"], "SHORTAGE");
    doc["date"] = json!("2026-01-12");
    doc["header"]["warehouse"] = json!(wh);
    doc["tables"]["goods"] = json!([
        {"item": sugar, "qty": "3"},
        {"item": salt, "qty": "2", "expense": {"account": "23", "analytics": {"expense_item": production}}}
    ]);
    let r = f.t.ok("doc.recalculate", json!({"doc": doc}));
    // A shortage beyond the norms is a conditional supply (п. 198.5 ПКУ), so the flag is set
    // automatically when the rows are entered.
    assert_eq!(r["header"]["conditionalSupply"], true);
    assert_eq!(r["tables"]["goods"][0]["expense"]["account"], "947");
    assert_eq!(
        r["tables"]["goods"][0]["expense"]["analytics"]["expense_item"],
        json!(shortage)
    );
    assert_eq!(
        r["tables"]["goods"][1]["expense"]["account"], "23",
        "explicit values stay"
    );
    // Sugar 3 × 10 = 30.00, salt 2 × 3 = 6.00.
    assert_eq!(r["tables"]["goods"][0]["amount"], "30.00");
    assert_eq!(r["totals"]["total"], "36.00");
    let saved = f.t.save_doc(r, true);
    assert_eq!(saved["number"], "СП-000001");
    let id = id_of(&saved);
    let entries: Vec<_> =
        f.t.entries(id)
            .into_iter()
            .filter(|e| e.source == "inventory.costing")
            .map(|e| e.entry)
            .collect();
    assert_eq!(entries.len(), 2);
    assert_eq!(
        (entries[0].dr.as_str(), entries[0].cr.as_str()),
        ("947", "281")
    );
    assert_eq!(entries[0].dr_sub[0], Some(shortage.to_string()));
    assert_eq!(entries[0].amount, a("30"));
    assert_eq!(
        entries[0].content,
        "Списання СП-000001: Нестача за результатами інвентаризації"
    );
    assert_eq!((entries[1].dr.as_str(), entries[1].amount), ("23", a("6")));
    assert_eq!(entries[1].dr_sub[0], Some(production.to_string()));
    // 30.00 + the VAT of the conditional supply 30.00 × 20 % = 6.00 (Dt 947 Ct 641)
    assert_eq!(f.t.net(f.org, "947", "2026-01-31"), a("36"));
    // The flag belongs to the document, so the salt on 23 bears VAT too: 6.00 + 6.00 × 20 % = 7.20.
    assert_eq!(f.t.net(f.org, "23", "2026-01-31"), a("7.2"));

    // The administrative reason suggests 92 / materials and is not a conditional supply.
    let doc = f.t.doc_json(
        "inventory.stock_writeoff",
        f.org,
        "2026-01-13",
        json!({"warehouse": wh, "reason": "ADMIN"}),
        json!({"goods": [{"item": sugar, "qty": "1"}]}),
    );
    let saved = f.t.save_doc(doc, true);
    assert_eq!(saved["header"]["conditionalSupply"], false);
    assert_eq!(saved["tables"]["goods"][0]["expense"]["account"], "92");
    assert_eq!(
        saved["tables"]["goods"][0]["expense"]["analytics"]["expense_item"],
        json!(materials)
    );
    // 1 × 10.00
    assert_eq!(f.t.net(f.org, "92", "2026-01-31"), a("10"));
    f.assert_verified();
}

/// The conditional supply flag follows the reason when the rows are entered and is set again when
/// the reason changes (`doc.recalculate {changed: [reason]}`); otherwise it stays as the accountant
/// set it.
#[test]
fn writeoff_mark_of_the_conditional_supply_follows_the_reason() {
    let mut f = stocked();
    let mut doc = f.t.ok(
        "doc.new",
        json!({"type": "inventory.stock_writeoff", "org": f.org}),
    );
    // There are no rows yet, so there is nothing to flag.
    assert!(doc["header"]["conditionalSupply"].is_null());
    doc["date"] = json!("2026-01-12");
    doc["header"]["warehouse"] = json!(f.wh1);
    doc["header"]["reason"] = json!("SPOILAGE");
    doc["tables"]["goods"] = json!([{"item": f.sugar, "qty": "1"}]);
    let r =
        f.t.ok("doc.recalculate", json!({"doc": doc, "changed": ["goods"]}));
    // Spoilage confirmed by an act: not marked.
    assert_eq!(r["header"]["conditionalSupply"], false);
    let mut doc = r;
    doc["header"]["reason"] = json!("SHORTAGE");
    let r = f.t.ok(
        "doc.recalculate",
        json!({"doc": doc, "changed": ["reason"]}),
    );
    // A shortage beyond the norms without a documented cause: marked by itself.
    assert_eq!(r["header"]["conditionalSupply"], true);
    let mut doc = r;
    doc["header"]["conditionalSupply"] = json!(false);
    let r = f.t.ok(
        "doc.recalculate",
        json!({"doc": doc, "changed": ["conditionalSupply"]}),
    );
    // The accountant turned it off, so it stays off.
    assert_eq!(r["header"]["conditionalSupply"], false);
    let mut doc = r;
    doc["header"]["reason"] = json!("NATURAL_LOSS");
    let r = f.t.ok(
        "doc.recalculate",
        json!({"doc": doc, "changed": ["reason"]}),
    );
    // The part of a natural loss beyond the norms is a shortage, flagged automatically (natural
    // loss within the norms bears no VAT). The shortage row is offered the natural loss expense
    // item again.
    assert_eq!(r["header"]["conditionalSupply"], true);
    assert_eq!(r["tables"]["goods"][0]["expense"]["account"], "947");
}

#[test]
fn writeoff_validation() {
    let mut f = stocked();
    let doc = f.t.doc_json(
        "inventory.stock_writeoff",
        f.org,
        "2026-01-12",
        json!({"warehouse": f.wh1, "reason": "SPOILAGE"}),
        json!({"goods": [{"item": f.sugar, "qty": "1", "expense": {"account": "361"}}]}),
    );
    let err = f.t.err("doc.save", json!({"doc": doc, "post": true}));
    assert_eq!(err.code, 1001);
    assert_eq!(err.data["messages"][0]["field"], "goods[0].expense.account");
    // A group of expense items cannot be used.
    let group = f.t.ok(
        "catalog.save",
        json!({"type": "expense_item", "item": {"name": "Група витрат", "isGroup": true, "data": {}}}),
    );
    let doc = f.t.doc_json(
        "inventory.stock_writeoff",
        f.org,
        "2026-01-12",
        json!({"warehouse": f.wh1}),
        json!({"goods": [{"item": f.sugar, "qty": "1", "expense": {"analytics": {"expense_item": group["id"]}}}]}),
    );
    let err = f.t.err("doc.save", json!({"doc": doc, "post": true}));
    // The error lists all field errors together: an address with a typed item is the accountant's
    // (`inventory.writeoffRowAddress`), so its blank account is rejected too.
    let fields: Vec<&str> = err.data["messages"]
        .as_array()
        .expect("messages")
        .iter()
        .filter_map(|m| m["field"].as_str())
        .collect();
    assert!(
        fields.contains(&"goods[0].expense.analytics.expense_item"),
        "{fields:?}"
    );
    assert!(
        err.message.contains("група статей витрат"),
        "{}",
        err.message
    );
}

#[test]
fn shortage_charged_to_a_culpable_person_is_booked_375_716() {
    let mut f = stocked();
    let (wh, sugar) = (f.wh1, f.sugar);
    let person = f.t.counterparty("Петренко Петро Петрович");
    let recovery = f.t.by_code("income_item", "loss_recovery");
    let shortage = f.t.by_code("expense_item", "shortage");
    let w = meta(&mut f, "inventory.stock_writeoff");
    let names: Vec<&str> = w["fields"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        vec![
            "warehouse",
            "reason",
            "conditionalSupply",
            "culpablePerson",
            "recoveryAmount",
            "recipient",
            "supportingDocument",
            "recoveryIncomeItem"
        ]
    );
    assert_eq!(w["fields"][3]["refType"], "counterparty");
    assert_eq!(w["fields"][4]["kind"], "AMOUNT");

    // Sugar is 3 short; the person pays the market price of 15.00 per unit: 3 × 15.00 = 45.00.
    let mut doc = f.t.ok(
        "doc.new",
        json!({"type": "inventory.stock_writeoff", "org": f.org}),
    );
    doc["date"] = json!("2026-01-12");
    doc["header"]["warehouse"] = json!(wh);
    doc["header"]["culpablePerson"] = json!(person);
    doc["header"]["recoveryAmount"] = json!("45");
    doc["tables"]["goods"] = json!([{"item": sugar, "qty": "3"}]);
    let r = f.t.ok("doc.recalculate", json!({"doc": doc}));
    assert_eq!(r["header"]["recoveryIncomeItem"], json!(recovery));
    assert_eq!(
        r["header"]["recoveryIncomeItem$"],
        "Відшкодування раніше списаних активів"
    );
    assert_eq!(r["header"]["culpablePerson$"], "Петренко Петро Петрович");
    let saved = f.t.save_doc(r, true);
    let id = id_of(&saved);

    // The loss at cost (FIFO 3 × 10.00 = 30.00), the recovery at the agreed amount and the VAT of
    // the conditional supply 30.00 × 20 % = 6.00: a shortage with a culpable person is flagged the
    // same as one without (TEMPORARY (а)).
    let entries = f.t.entries(id);
    assert_eq!(entries.len(), 3);
    let vat: Vec<_> = entries
        .iter()
        .filter(|e| e.source == "inventory.conditional")
        .collect();
    assert_eq!(
        (
            vat[0].entry.dr.as_str(),
            vat[0].entry.cr.as_str(),
            vat[0].entry.amount
        ),
        ("947", "641", a("6"))
    );
    let cost: Vec<_> = entries
        .iter()
        .filter(|e| e.source == "inventory.costing")
        .collect();
    assert_eq!(cost.len(), 1);
    assert_eq!(
        (cost[0].entry.dr.as_str(), cost[0].entry.cr.as_str()),
        ("947", "281")
    );
    assert_eq!(cost[0].entry.dr_sub[0], Some(shortage.to_string()));
    assert_eq!(cost[0].entry.amount, a("30"));
    let own: Vec<_> = entries
        .iter()
        .filter(|e| e.source != "inventory.costing" && e.source != "inventory.conditional")
        .collect();
    assert_eq!(own.len(), 1);
    let e = &own[0].entry;
    assert_eq!(
        (e.dr.as_str(), e.cr.as_str(), e.amount),
        ("375", "716", a("45"))
    );
    assert_eq!(e.dr_sub[0], Some(person.to_string()));
    assert_eq!(e.cr_sub[0], Some(recovery.to_string()));
    assert_eq!(
        e.content,
        "Відшкодування збитку винною особою: нестача за результатами інвентаризації СП-000001"
    );
    // 30.00 + 6.00
    assert_eq!(f.t.net(f.org, "947", "2026-01-31"), a("36"));
    assert_eq!(f.t.net(f.org, "375", "2026-01-31"), a("45"));
    assert_eq!(f.t.net(f.org, "716", "2026-01-31"), a("-45"));
    // 20 − 3 = 17 units left: 7 × 10.00 + 10 × 12.00 = 190.00
    assert_eq!(f.stock(wh, sugar, "2026-01-31"), (q("17"), a("190")));

    // «Результат проведення» shows the person's debt.
    let mv = f.t.ok("doc.movements.get", json!({"id": id}));
    let gl = mv["gl"].as_array().unwrap();
    let debt = gl.iter().find(|l| l["dr"] == "375").expect("375 line");
    assert_eq!(debt["cr"], "716");
    assert_eq!(debt["amount"], "45.00");
    assert_eq!(debt["drSub$"][0], "Петренко Петро Петрович");

    // Unposting removes both entries; reposting brings them back.
    f.unpost(id);
    assert!(f.t.entries(id).is_empty());
    assert_eq!(f.t.net(f.org, "375", "2026-01-31"), Amount::ZERO);
    f.post(id);
    assert_eq!(f.t.net(f.org, "375", "2026-01-31"), a("45"));
    assert_eq!(f.t.net(f.org, "716", "2026-01-31"), a("-45"));
    f.assert_verified();
}

#[test]
fn spoilage_charged_to_a_person_and_a_zero_recovery_without_one() {
    let mut f = stocked();
    let person = f.t.counterparty("Сидоренко С. С.");
    // Spoilage: 2 salt × 3.00 = 6.00 at cost, of which the person pays back 5.50.
    let doc = f.t.doc_json(
        "inventory.stock_writeoff",
        f.org,
        "2026-01-12",
        json!({"warehouse": f.wh1, "reason": "SPOILAGE", "culpablePerson": person, "recoveryAmount": "5.50"}),
        json!({"goods": [{"item": f.salt, "qty": "2"}]}),
    );
    let id = id_of(&f.t.save_doc(doc, true));
    assert_eq!(f.cost(id), a("6"));
    assert_eq!(f.t.net(f.org, "375", "2026-01-31"), a("5.5"));
    // With no person and a zero amount there is only the write-off, nothing on 375.
    let doc = f.t.doc_json(
        "inventory.stock_writeoff",
        f.org,
        "2026-01-13",
        json!({"warehouse": f.wh1, "recoveryAmount": "0"}),
        json!({"goods": [{"item": f.salt, "qty": "1"}]}),
    );
    let saved = f.t.save_doc(doc, true);
    assert!(saved["header"]["recoveryIncomeItem"].is_null());
    let id = id_of(&saved);
    // The write-off, the shortage VAT (flagged automatically), 3.00 × 20 % = 0.60, and Dt 072 for
    // the cost of a shortage without a culpable person (П(С)БО 9 п. 27). The spoilage above is not
    // flagged and, being charged to a person, is not on 072.
    assert_eq!(f.t.entries(id).len(), 3);
    assert_eq!(f.cost(id), a("3"));
    assert_eq!(f.t.net(f.org, "375", "2026-01-31"), a("5.5"));
    assert_eq!(f.t.net(f.org, "947", "2026-01-31"), a("9.6"));
    assert_eq!(f.t.net(f.org, "072", "2026-01-31"), a("3"));
}

#[test]
fn recovery_from_a_culpable_person_is_validated() {
    let mut f = stocked();
    let person = f.t.counterparty("Петренко П. П.");
    let fields_of = |f: &mut Fx, header: Value| -> Vec<(String, String)> {
        let mut h = json!({"warehouse": f.wh1});
        for (k, v) in header.as_object().unwrap() {
            h[k] = v.clone();
        }
        let doc = f.t.doc_json(
            "inventory.stock_writeoff",
            f.org,
            "2026-01-12",
            h,
            json!({"goods": [{"item": f.sugar, "qty": "1"}]}),
        );
        let err = f.t.err("doc.save", json!({"doc": doc, "post": true}));
        assert_eq!(err.code, 1001);
        err.data["messages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| {
                (
                    m["field"].as_str().unwrap().into(),
                    m["message"].as_str().unwrap().into(),
                )
            })
            .collect()
    };
    // A person without an amount.
    assert_eq!(
        fields_of(&mut f, json!({"culpablePerson": person})),
        vec![(
            "recoveryAmount".to_string(),
            "Вкажіть суму, яку відшкодовує винна особа: вона має бути більшою за нуль".to_string()
        )]
    );
    // a negative amount
    assert_eq!(
        fields_of(
            &mut f,
            json!({"culpablePerson": person, "recoveryAmount": "-1"})
        )[0]
        .0,
        "recoveryAmount"
    );
    // An amount without a person.
    assert_eq!(
        fields_of(&mut f, json!({"recoveryAmount": "10"})),
        vec![(
            "culpablePerson".to_string(),
            "Вкажіть винну особу, яка відшкодовує збиток".to_string()
        )]
    );
    // A person for an administrative use.
    assert_eq!(
        fields_of(
            &mut f,
            json!({"reason": "ADMIN", "culpablePerson": person, "recoveryAmount": "10"})
        ),
        vec![(
            "culpablePerson".to_string(),
            "Винну особу вказують лише для нестачі або псування, а не для підстави «Використання на адміністративні потреби»".to_string()
        )]
    );
    // A group of income items.
    let group = f.t.ok(
        "catalog.save",
        json!({"type": "income_item", "item": {"name": "Група доходів", "isGroup": true, "data": {}}}),
    );
    assert_eq!(
        fields_of(
            &mut f,
            json!({"culpablePerson": person, "recoveryAmount": "10", "recoveryIncomeItem": group["id"]})
        ),
        vec![(
            "recoveryIncomeItem".to_string(),
            "«Група доходів» — група статей доходів, оберіть статтю".to_string()
        )]
    );
    // nothing was written
    assert_eq!(f.t.net(f.org, "375", "2026-01-31"), Amount::ZERO);
}

#[test]
fn surplus_posts_281_719_and_opens_a_batch() {
    let mut f = fx();
    let (wh, sugar) = (f.wh1, f.sugar);
    let surplus_item = f.t.by_code("income_item", "surplus");
    let mut doc = f.t.ok(
        "doc.new",
        json!({"type": "inventory.stock_surplus", "org": f.org}),
    );
    assert_eq!(doc["header"]["incomeItem"], json!(surplus_item));
    doc["date"] = json!("2026-01-10");
    doc["header"]["warehouse"] = json!(wh);
    doc["tables"]["goods"] = json!([{"item": sugar, "qty": "4", "price": "7.25"}]);
    let saved = f.t.save_doc(doc, true);
    // 4 × 7.25 = 29.00
    assert_eq!(saved["tables"]["goods"][0]["amount"], "29.00");
    assert_eq!(saved["totals"]["total"], "29.00");
    assert_eq!(saved["number"], "ОП-000001");
    let id = id_of(&saved);
    let e = &f.t.entries(id)[0].entry;
    assert_eq!(
        (e.dr.as_str(), e.cr.as_str(), e.amount),
        ("281", "719", a("29"))
    );
    assert_eq!(
        e.dr_sub,
        [Some(sugar.to_string()), Some(wh.to_string()), None]
    );
    assert_eq!(e.cr_sub[0], Some(surplus_item.to_string()));
    assert_eq!(e.dr_qty, Some(q("4")));
    assert_eq!(f.stock(wh, sugar, "2026-01-31"), (q("4"), a("29")));
    // The surplus is a FIFO batch of its own document.
    let s = f.sale("2026-01-11", wh, sugar, "1");
    assert_eq!(f.derived(s), vec![(wh, Some(id), -1, q("1"), a("7.25"))]);
    // A zero price is refused.
    let doc = f.t.doc_json(
        "inventory.stock_surplus",
        f.org,
        "2026-01-12",
        json!({"warehouse": wh}),
        json!({"goods": [{"item": sugar, "qty": "1", "price": "0"}]}),
    );
    let err = f.t.err("doc.save", json!({"doc": doc, "post": true}));
    assert_eq!(err.data["messages"][0]["field"], "goods[0].price");
    assert_eq!(
        err.data["messages"][0]["message"],
        "Товари, рядок 1: ціна має бути більшою за нуль"
    );
}

#[test]
fn surplus_under_the_average_method_has_no_batch() {
    let mut f = fx_with(InventoryMethod::Average, false);
    let id = f.t.post_doc(
        "inventory.stock_surplus",
        f.org,
        "2026-01-10",
        json!({"warehouse": f.wh1, "incomeItem": f.t.by_code("income_item", "surplus")}),
        json!({"goods": [{"item": f.sugar, "qty": "2", "price": "5"}]}),
    );
    let mv = f.t.read(|ctx| ctx.recorder_movements(&id));
    assert_eq!(mv.len(), 1);
    assert_eq!(mv[0].row.dim("batch"), None);
}

#[test]
fn inventory_count_writeoff_and_surplus_on_its_basis() {
    let mut f = stocked();
    let (wh, sugar, salt) = (f.wh1, f.sugar, f.salt);
    // Before the count: sugar −3 (sale 12.01: 3 × 10 = 30.00) → 17 units, 190.00.
    f.sale("2026-01-12", wh, sugar, "3");
    let mut count =
        f.t.ok("doc.new", json!({"type": "inventory.count", "org": f.org}));
    count["date"] = json!("2026-01-15");
    count["header"]["warehouse"] = json!(wh);
    let filled = f.t.ok("inventory.count.fill", json!({"doc": count}));
    let rows = filled["tables"]["goods"].as_array().unwrap();
    // Sorted by name: «Сіль», «Цукор».
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["item"], json!(salt));
    assert_eq!(rows[0]["actualQty"], "20.000");
    assert_eq!(rows[1]["bookQty"], "17.000");
    assert_eq!(rows[1]["bookAmount"], "190.00");
    // 190 / 17 = 11.17647… → 11.1765
    assert_eq!(rows[1]["price"], "11.1765");
    assert_eq!(rows[1]["diffQty"], "0.000");
    // The counted quantities: sugar 15 (2 short), salt 21 (1 surplus).
    let mut count = filled;
    count["tables"]["goods"][0]["actualQty"] = json!("21");
    count["tables"]["goods"][1]["actualQty"] = json!("15");
    let saved = f.t.save_doc(count, false);
    assert_eq!(saved["number"], "ІН-000001");
    assert_eq!(saved["tables"]["goods"][1]["diffQty"], "-2.000");
    // 11.1765 × −2 = −22.353 → −22.35
    assert_eq!(saved["tables"]["goods"][1]["diffAmount"], "-22.35");
    // salt: 60 / 20 = 3.0000 × 1 = 3.00
    assert_eq!(saved["tables"]["goods"][0]["diffAmount"], "3.00");
    assert_eq!(saved["totals"]["bookAmount"], "250.00");
    assert_eq!(saved["totals"]["shortageAmount"], "22.35");
    assert_eq!(saved["totals"]["surplusAmount"], "3.00");
    let count_id = id_of(&saved);
    // A count has no movements.
    let err = f.t.err("doc.post", json!({"id": count_id}));
    assert_eq!(err.code, 1001);
    assert!(err.message.contains("не проводиться"), "{}", err.message);

    // The shortage is written off on the basis of the count.
    let w = f.t.ok(
        "doc.new",
        json!({"type": "inventory.stock_writeoff", "org": f.org, "basedOn": count_id}),
    );
    assert_eq!(w["basedOn"], json!(count_id));
    assert_eq!(w["date"], "2026-01-15");
    assert_eq!(w["header"]["warehouse"], json!(wh));
    assert_eq!(w["header"]["reason"], "SHORTAGE");
    assert_eq!(w["tables"]["goods"].as_array().unwrap().len(), 1);
    assert_eq!(w["tables"]["goods"][0]["item"], json!(sugar));
    assert_eq!(w["tables"]["goods"][0]["qty"], "2.000");
    assert_eq!(w["tables"]["goods"][0]["expense"]["account"], "947");
    // FIFO: 7 left of 10.00 from 05.01 → 2 × 10.00 = 20.00 (the estimate equals the result)
    assert_eq!(w["tables"]["goods"][0]["amount"], "20.00");
    let w = f.t.save_doc(w, true);
    assert_eq!(f.cost(id_of(&w)), a("20"));

    // Surplus on its basis at the unit cost of the count.
    let s = f.t.ok(
        "doc.new",
        json!({"type": "inventory.stock_surplus", "org": f.org, "basedOn": count_id}),
    );
    assert_eq!(s["tables"]["goods"][0]["item"], json!(salt));
    assert_eq!(s["tables"]["goods"][0]["qty"], "1.000");
    assert_eq!(s["tables"]["goods"][0]["price"], "3.0000");
    assert_eq!(s["tables"]["goods"][0]["amount"], "3.00");
    f.t.save_doc(s, true);
    assert_eq!(f.stock(wh, salt, "2026-01-31"), (q("21"), a("63")));
    assert_eq!(f.t.net(f.org, "719", "2026-01-31"), a("-3"));

    // The related-documents tree shows both documents.
    let tree = f.t.ok("links.get", json!({"id": count_id}));
    let children = tree["roots"][0]["children"].as_array().unwrap();
    assert_eq!(children.len(), 2);
    f.assert_verified();
}

#[test]
fn documents_on_the_basis_of_a_count_without_differences_are_refused() {
    let mut f = stocked();
    let count = f.t.doc_json(
        "inventory.count",
        f.org,
        "2026-01-15",
        json!({"warehouse": f.wh1}),
        json!({"goods": [{"item": f.salt, "actualQty": "20"}]}),
    );
    let count = id_of(&f.t.save_doc(count, false));
    let err = f.t.err(
        "doc.new",
        json!({"type": "inventory.stock_writeoff", "org": f.org, "basedOn": count}),
    );
    assert_eq!(err.code, 1006);
    assert_eq!(
        err.message,
        "В інвентаризації ІН-000001 немає нестач — списувати нічого"
    );
    let err = f.t.err(
        "doc.new",
        json!({"type": "inventory.stock_surplus", "org": f.org, "basedOn": count}),
    );
    assert_eq!(
        err.message,
        "В інвентаризації ІН-000001 немає надлишків — оприбутковувати нічого"
    );
    // A transfer cannot be entered on the basis of a count.
    let err = f.t.err(
        "doc.new",
        json!({"type": "inventory.stock_transfer", "org": f.org, "basedOn": count}),
    );
    assert_eq!(err.code, 1001);
}

#[test]
fn count_lines_are_validated_when_used() {
    let mut f = stocked();
    let count = f.t.doc_json(
        "inventory.count",
        f.org,
        "2026-01-15",
        json!({"warehouse": f.wh1}),
        json!({"goods": [
            {"item": f.salt, "actualQty": "19"},
            {"item": f.salt, "actualQty": "-1"}
        ]}),
    );
    let count = id_of(&f.t.save_doc(count, false));
    let err = f.t.err(
        "doc.new",
        json!({"type": "inventory.stock_writeoff", "org": f.org, "basedOn": count}),
    );
    assert_eq!(err.code, 1001);
    let fields: Vec<&str> = err.data["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["field"].as_str().unwrap())
        .collect();
    assert_eq!(fields, vec!["goods[1].item", "goods[1].actualQty"]);
    assert!(err.message.contains("уже є в рядку 1"), "{}", err.message);
}

#[test]
fn fill_count_requires_a_warehouse_and_a_count() {
    let mut f = stocked();
    let doc =
        f.t.ok("doc.new", json!({"type": "inventory.count", "org": f.org}));
    let err = f.t.err("inventory.count.fill", json!({"doc": doc}));
    assert_eq!(err.code, 1001);
    assert_eq!(err.data["messages"][0]["field"], "warehouse");
    let doc = f.t.ok(
        "doc.new",
        json!({"type": "inventory.stock_transfer", "org": f.org}),
    );
    let err = f.t.err("inventory.count.fill", json!({"doc": doc}));
    assert_eq!(err.data["messages"][0]["field"], "doc.type");
}

#[test]
fn copy_unpost_and_repost_a_writeoff() {
    let mut f = stocked();
    let id = f.t.post_doc(
        "inventory.stock_writeoff",
        f.org,
        "2026-01-12",
        json!({"warehouse": f.wh1}),
        json!({"goods": [{"item": f.sugar, "qty": "2"}]}),
    );
    assert_eq!(f.cost(id), a("20"));
    let copy = f.t.ok("doc.copy", json!({"id": id}));
    assert_eq!(copy["status"], "DRAFT");
    assert_eq!(copy["tables"]["goods"][0]["qty"], "2.000");
    f.unpost(id);
    assert!(f.t.entries(id).is_empty());
    assert_eq!(f.stock(f.wh1, f.sugar, "2026-01-31"), (q("20"), a("220")));
    f.post(id);
    assert_eq!(f.cost(id), a("20"));
    let versions = f.t.ok("doc.version.list", json!({"id": id}));
    assert_eq!(versions.as_array().unwrap().len(), 3);
}
