//! Documents `vat.tax_invoice`, `vat.tax_adjustment`, `vat.incoming_tax_invoice` through RPC: metadata,
//! recalculation, validation, postings, register movements and the freeze after registration.

use crate::common;

use common::{World, amt, id, triples, vat_payer};
use engine::prelude::*;
use engine::testing::amount;
use pretty_assertions::assert_eq;

fn doc_type<'a>(types: &'a Value, code: &str) -> &'a Value {
    types
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["code"] == code)
        .unwrap_or_else(|| panic!("{code} not registered"))
}

#[test]
fn metadata_is_complete_and_ukrainian() {
    let mut w = World::new();
    let types = w.t.ok("meta.documentTypes", json!({}));
    let ti = doc_type(&types, "vat.tax_invoice");
    assert_eq!(ti["label"], "Податкова накладна");
    assert_eq!(ti["labelPlural"], "Податкові накладні");
    assert_eq!(ti["module"], "vat");
    assert_eq!(ti["numberPrefix"], "ПН-");
    // «Податкова накладна» (mod_vat::invoices::print) is the default print form
    assert_eq!(ti["printable"], true);
    assert_eq!(ti["printForms"][0]["code"], "vat.tax_invoice");
    assert_eq!(ti["printForms"][0]["default"], true);
    let fields: Vec<&str> = ti["fields"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        fields,
        vec![
            "counterparty",
            "contract",
            "serialNumber",
            "firstEvent",
            "reasonType",
            "consolidated",
            // The use of a nonresident's services (type 14, ст. 199 ПКУ).
            "creditUsage",
            "customsDeclarationNumber",
            "customsDeclarationDate",
            "sourceDocument",
            // hidden: the column «VIN / IMEI» of the rows is shown
            "unitCodesShown"
        ]
    );
    assert_eq!(
        ti["fields"][3]["enumValues"][1]["label"],
        "Оплата (передоплата)"
    );
    assert_eq!(ti["fields"][9]["refType"], "document");
    assert_eq!(ti["tables"][0]["name"], "goods");
    assert_eq!(ti["tables"][0]["label"], "Товари / послуги");
    let row_fields: Vec<&str> = ti["tables"][0]["fields"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        row_fields,
        vec![
            "item",
            "description",
            "uktzed",
            "unit",
            "qty",
            "price",
            "amount",
            "vatRate",
            "benefitCode",
            "vat",
            "total",
            // The VIN codes or IMEI of the units (пп. «е» п. 201.1 ПКУ).
            "unitCodes",
            "unitCodesConfirmed"
        ]
    );
    let rk = doc_type(&types, "vat.tax_adjustment");
    assert_eq!(rk["label"], "Розрахунок коригування");
    assert_eq!(rk["basedOn"], json!(["vat.tax_invoice"]));
    assert_eq!(rk["numberPrefix"], "РК-");
    assert_eq!(
        rk["fields"][1]["enumValues"][0]["label"],
        "Зменшення податкових зобов'язань"
    );
    let inc = doc_type(&types, "vat.incoming_tax_invoice");
    assert_eq!(inc["label"], "Вхідна податкова накладна");
    assert_eq!(inc["numberPrefix"], "ВПН-");
    // «Документ надходження» references any purchase: every `Cap::Supply(Supplier)` type lists the
    // incoming tax invoices that name it among its related objects.
    let receipt = doc_type(&types, "trade.purchase_receipt");
    let invoices: Vec<&Value> = receipt["related"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["type"] == "vat.incoming_tax_invoice")
        .collect();
    assert_eq!(
        invoices,
        vec![&json!({
            "kind": "DOCUMENT",
            "type": "vat.incoming_tax_invoice",
            "field": "purchase",
            "label": "Вхідні податкові накладні"
        })],
        "{}",
        receipt["related"]
    );
    // Register, reports, closing step, rpc methods, parameters.
    let regs = w.t.ok("meta.registers", json!({}));
    assert!(
        regs.as_array()
            .unwrap()
            .iter()
            .any(|r| r["code"] == "vat.invoices")
    );
    let reports = w.t.ok("meta.reports", json!({}));
    for code in [
        "vat.register_out",
        "vat.register_in",
        "vat.control",
        "vat.first_event",
    ] {
        let r = reports
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["code"] == code)
            .unwrap_or_else(|| panic!("{code}"));
        assert_eq!(r["module"], "vat");
    }
    let steps = w.t.ok("meta.closingSteps", json!({}));
    // The steps of the module (the core adds the revaluation of monetary items, `engine::fx`).
    let steps: Vec<Value> = steps
        .as_array()
        .unwrap()
        .iter()
        .filter(|s| s["module"] != "engine")
        .cloned()
        .collect();
    assert_eq!(
        json!(steps),
        json!([{"code": "vat.control", "label": "Контроль ПДВ: перша подія, ПН/РК, сальдо 643",
                "order": 50, "scope": "EVERY_MONTH", "module": "vat", "postsTo": []}])
    );
    let methods = w.t.ok("rpc.discover", json!({}));
    let names: Vec<&str> = methods["methods"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["name"].as_str().unwrap())
        .collect();
    for m in [
        "vat.taxInvoice.generate",
        "vat.erpn.submit",
        "vat.erpn.explain",
        "vat.erpnStatus.list",
        "vat.dataTable.get",
        "vat.dataTable.set",
        "vat.registrationLimit.get",
        "vat.declaration.get",
        "vat.deadline.list",
    ] {
        assert!(names.contains(&m), "{m}");
    }
    let params = w.t.ok(
        "norms.versions.list",
        json!({"code": "vat.late_penalty_martial"}),
    );
    // The penalty scale of п. 90 підрозд. 2 розд. XX ПКУ from 16.01.2023: the number of days from
    // which each percentage applies.
    assert_eq!(params[0]["validFrom"], "2023-01-16");
    let rows: Value = serde_json::from_str(params[0]["value"].as_str().unwrap()).unwrap();
    assert_eq!(
        rows,
        json!([
            {"fromDays": 1, "percent": 2},
            {"fromDays": 16, "percent": 5},
            {"fromDays": 31, "percent": 10},
            {"fromDays": 61, "percent": 15},
            {"fromDays": 366, "percent": 25}
        ])
    );
}

#[test]
fn new_and_recalc_fill_defaults_from_items() {
    let mut w = World::new();
    let doc =
        w.t.ok("doc.new", json!({"type": "vat.tax_invoice", "org": w.org}));
    assert_eq!(doc["header"]["firstEvent"], "SHIPMENT");
    assert_eq!(doc["tables"]["goods"], json!([]));
    assert_eq!(doc["totals"]["total"], "0.00");
    let mut doc = doc;
    doc["header"]["contract"] = json!(w.sale);
    doc["tables"]["goods"] = json!([{"item": w.sugar, "qty": "3", "price": "33.3333"}]);
    let r = w.t.ok(
        "doc.recalculate",
        json!({"doc": doc, "changed": ["contract", "goods[0].item"]}),
    );
    // Counterparty from the contract (choice `fillFrom`), defaults from the item.
    assert_eq!(r["header"]["counterparty"], json!(w.buyer));
    let row = &r["tables"]["goods"][0];
    assert_eq!(row["uktzed"], "1701");
    assert_eq!(row["vatRate"], "20");
    assert_eq!(row["description"], "Цукор");
    assert_eq!(row["unit"], json!(w.t.unit("pcs")));
    // 3 × 33.3333 = 99.9999 → 100.00; VAT 20.00; total 120.00
    assert_eq!(row["amount"], "100.00");
    assert_eq!(row["vat"], "20.00");
    assert_eq!(row["total"], "120.00");
    assert_eq!(
        r["totals"],
        json!({"amount": "100.00", "vat": "20.00", "total": "120.00"})
    );
}

#[test]
fn tax_invoice_by_hand_posts_only_its_register() {
    let mut w = World::new();
    let ti = w.invoice("2026-03-10", &[(w.sugar, "10", "100")]); // 1000 + VAT 200
    assert_eq!(ti["status"], "POSTED");
    assert_eq!(ti["number"], "ПН-000001");
    assert_eq!(ti["totals"]["total"], "1200.00");
    let ti_id = id(&ti["id"]);
    // A tax invoice keyed in by hand books no Дт 643 Кт 641: the document of the event (the
    // shipment) or the accountant's operation books the liability.
    assert!(w.t.entries(ti_id).is_empty());
    assert_eq!(w.net("641", "2026-03-31"), Amount::ZERO);
    // Register movement: out / invoice / 20% / shipment.
    let mv = w.t.ok("doc.movements.get", json!({"id": ti_id}));
    let reg = &mv["registers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["register"] == "vat.invoices")
        .unwrap()["rows"][0];
    assert_eq!(reg["direction"], "OUT");
    assert_eq!(reg["kind"], "INVOICE");
    assert_eq!(reg["rate"], "20");
    assert_eq!(reg["basis"], "SHIPMENT");
    assert_eq!(amt(&reg["base"]), amount("1000"));
    assert_eq!(amt(&reg["vat"]), amount("200"));
    // journal shows the total
    let list = w.t.ok(
        "doc.list",
        json!({"org": w.org, "types": ["vat.tax_invoice"]}),
    );
    assert_eq!(list["items"][0]["total"], "1200.00");
    assert_eq!(list["items"][0]["typeLabel"], "Податкова накладна");
    // Unposting removes the register movement.
    w.t.ok("doc.unpost", json!({"id": ti_id}));
    let mv = w.t.ok("doc.movements.get", json!({"id": ti_id}));
    assert!(
        mv["registers"]
            .as_array()
            .unwrap()
            .iter()
            .all(|r| r["register"] != "vat.invoices" || r["rows"] == json!([])),
        "{mv:#}"
    );
}

#[test]
fn zero_rate_and_exempt_rows_post_no_vat_entry() {
    let mut w = World::new();
    // п. 17 Порядку № 1307: exempt supplies go to a separate tax invoice
    let mixed = w.t.doc_json(
        "vat.tax_invoice",
        w.org,
        "2026-03-10",
        json!({"counterparty": w.buyer, "contract": w.sale, "firstEvent": "OTHER"}),
        json!({"goods": [
            {"item": w.sugar, "qty": "1", "price": "100", "vatRate": "0_domestic"},
            {"item": w.coffee, "qty": "1", "price": "50", "vatRate": "EXEMPT"}
        ]}),
    );
    let err = w.t.err("doc.save", json!({"doc": mixed, "post": true}));
    assert_eq!(err.code, 1001);
    assert!(
        err.message.contains("п. 17 Порядку № 1307"),
        "{}",
        err.message
    );
    for (rate, price) in [("0_domestic", "100"), ("EXEMPT", "50")] {
        let doc = w.t.doc_json(
            "vat.tax_invoice",
            w.org,
            "2026-03-10",
            json!({"counterparty": w.buyer, "contract": w.sale, "firstEvent": "OTHER"}),
            json!({"goods": [{"item": w.sugar, "qty": "1", "price": price, "vatRate": rate}]}),
        );
        let ti = w.t.save_doc(doc, true);
        assert_eq!(ti["totals"]["vat"], "0.00");
        assert!(w.t.entries(id(&ti["id"])).is_empty());
        let mv = w.t.ok("doc.movements.get", json!({"id": ti["id"]}));
        let rows = mv["registers"][0]["rows"].as_array().unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["basis"], "OTHER");
        // The rate of the register is the rate of the row.
        assert_eq!(rows[0]["rate"], rate, "{rows:#?}");
    }
}

#[test]
fn tax_invoice_validation() {
    let mut w = World::new();
    // no rows
    let doc = w.t.doc_json(
        "vat.tax_invoice",
        w.org,
        "2026-03-10",
        json!({"counterparty": w.buyer, "contract": w.sale}),
        json!({}),
    );
    let err =
        w.t.err("doc.save", json!({"doc": doc.clone(), "post": true}));
    assert_eq!(err.code, 1001);
    assert_eq!(err.data["messages"][0]["field"], "goods");
    // A draft without rows can be saved.
    let draft = w.t.save_doc(doc, false);
    assert_eq!(draft["status"], "DRAFT");
    // Zero amount, malformed code, missing description.
    let doc = w.t.doc_json(
        "vat.tax_invoice",
        w.org,
        "2026-03-10",
        json!({"counterparty": w.buyer, "contract": w.sale}),
        json!({"goods": [{"amount": "0", "vatRate": "20", "uktzed": "12"}]}),
    );
    let err = w.t.err("doc.save", json!({"doc": doc, "post": true}));
    let fields: Vec<&str> = err.data["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["field"].as_str().unwrap())
        .collect();
    assert_eq!(
        fields,
        vec!["goods[0].amount", "goods[0].uktzed", "goods[0].description"]
    );
    assert_eq!(
        err.data["messages"][0]["message"],
        "Товари / послуги, рядок 1: обсяг постачання має бути більшим за нуль"
    );
    // contract of another counterparty
    let other = vat_payer(&mut w.t, "ТОВ «Інший»", "40000303", "400003030003");
    let doc = w.t.doc_json(
        "vat.tax_invoice",
        w.org,
        "2026-03-10",
        json!({"counterparty": other, "contract": w.sale}),
        json!({"goods": [{"item": w.sugar, "qty": "1", "price": "10"}]}),
    );
    let err = w.t.err("doc.save", json!({"doc": doc, "post": true}));
    assert_eq!(err.data["messages"][0]["field"], "contract");
    assert!(err.message.contains("укладено з іншим контрагентом"));
    // A resident buyer who is not a VAT payer gets type 02 automatically.
    let person = w.t.catalog(
        "counterparty",
        "Петренко Петро",
        json!({"kind": "PERSON", "edrpou": "2234567890"}),
    );
    let doc = w.t.doc_json(
        "vat.tax_invoice",
        w.org,
        "2026-03-10",
        json!({"counterparty": person}),
        json!({"goods": [{"item": w.sugar, "qty": "1", "price": "10"}]}),
    );
    let posted = w.t.save_doc(doc, true);
    assert_eq!(posted["status"], "POSTED");
    assert_eq!(posted["header"]["reasonType"], "02");
    // Goods to a nonresident without an export contract are handed over in Ukraine, so type 02
    // «Неплатник» is filled in automatically (export is a mode of the contract).
    let foreign = w.t.catalog(
        "counterparty",
        "Foreign Buyer Ltd",
        json!({"kind": "NONRESIDENT"}),
    );
    let doc = w.t.doc_json(
        "vat.tax_invoice",
        w.org,
        "2026-03-10",
        json!({"counterparty": foreign}),
        json!({"goods": [{"item": w.sugar, "qty": "1", "price": "10"}]}),
    );
    let saved = w.t.ok("doc.save", json!({"doc": doc, "post": false}));
    assert_eq!(saved["header"]["reasonType"], "02", "{saved}");
    // Type 02 for a VAT payer is refused.
    let doc = w.t.doc_json(
        "vat.tax_invoice",
        w.org,
        "2026-03-10",
        json!({"counterparty": w.buyer, "contract": w.sale, "reasonType": "02"}),
        json!({"goods": [{"item": w.sugar, "qty": "1", "price": "10"}]}),
    );
    let err = w.t.err("doc.save", json!({"doc": doc, "post": true}));
    assert_eq!(err.data["messages"][0]["field"], "reasonType");
    assert!(
        err.message.contains("платник ПДВ: ПН видається йому"),
        "{}",
        err.message
    );
    // An organization that is not a VAT payer issues no tax invoices.
    let single = w.t.catalog(
        "organization",
        "ФОП Сидоренко",
        json!({"edrpou": "3234567890", "taxSystem": "SINGLE_3"}),
    );
    let doc = w.t.doc_json(
        "vat.tax_invoice",
        single,
        "2026-03-10",
        json!({"counterparty": w.buyer}),
        json!({"goods": [{"item": w.sugar, "qty": "1", "price": "10"}]}),
    );
    let err = w.t.err("doc.save", json!({"doc": doc, "post": true}));
    assert_eq!(err.data["messages"][0]["field"], "org");
    assert!(err.message.contains("не є платником ПДВ"));
}

#[test]
fn period_lock_applies() {
    let mut w = World::new();
    w.t.set_lock(w.org, Some("2026-03-31"));
    let doc = w.t.doc_json(
        "vat.tax_invoice",
        w.org,
        "2026-03-10",
        json!({"counterparty": w.buyer, "contract": w.sale}),
        json!({"goods": [{"item": w.sugar, "qty": "1", "price": "10"}]}),
    );
    let err = w.t.err("doc.save", json!({"doc": doc, "post": true}));
    assert_eq!(err.code, 1002);
}

#[test]
fn adjustment_based_on_invoice_decrease_and_increase() {
    let mut w = World::new();
    // The ПН keyed in by hand books nothing; the accountant books the shipment it stands for: Дт
    // 702 Кт 641 10 × 100,00 × 20 % = 200,00.
    w.shipment_vat("2026-03-10", "200");
    let ti = w.invoice("2026-03-10", &[(w.sugar, "10", "100")]); // gross 1200
    let draft = w.t.ok(
        "doc.new",
        json!({"type": "vat.tax_adjustment", "org": w.org, "basedOn": ti["id"]}),
    );
    assert_eq!(draft["header"]["taxInvoice"], ti["id"]);
    assert_eq!(draft["header"]["counterparty"], json!(w.buyer));
    assert_eq!(draft["header"]["contract"], json!(w.sale));
    assert_eq!(draft["header"]["kind"], "DECREASE");
    assert_eq!(draft["basedOn"], ti["id"]);
    // With no decrease in the books, the invoice rows come without a change and without a reason:
    // the accountant states what changed (п. 192.1 ПКУ).
    assert!(draft["header"].get("reason").is_none_or(Value::is_null));
    assert_eq!(draft["tables"]["goods"][0]["item"], json!(w.sugar));
    assert_eq!(draft["totals"]["total"], "0.00");
    let mut rk = draft;
    rk["date"] = json!("2026-03-20");
    rk["header"]["reason"] = json!("RETURN");
    rk["tables"]["goods"][0]["qty"] = json!("4"); // 4 × 100 = 400, VAT 80
    rk["tables"]["goods"][0]["price"] = json!("100");
    let rk = w.t.save_doc(rk, true);
    assert_eq!(rk["number"], "РК-000001");
    assert_eq!(rk["totals"]["vat"], "80.00");
    // A decrease does not touch 641 until the buyer registers it (ПКУ пп. 192.1.1, останній абзац).
    assert_eq!(triples(&w.t, id(&rk["id"])), vec![]);
    assert_eq!(w.net("641", "2026-03-31"), amount("-200"));
    w.register(&ti, "2026-03-10");
    assert_eq!(w.submit(&rk, "2026-03-20")["status"], "AWAITING_BUYER");
    assert_eq!(triples(&w.t, id(&rk["id"])), vec![]);
    // The buyer registers it on 25.03: Dt 641 Ct 643 80.00 dated 25.03.
    w.t.ok(
        "vat.erpn.registerByBuyer",
        json!({"id": rk["id"], "date": "2026-03-25"}),
    );
    assert_eq!(
        triples(&w.t, id(&rk["id"])),
        vec![("641".into(), "643".into(), amount("80"))]
    );
    assert_eq!(w.net("641", "2026-03-24"), amount("-200"));
    assert_eq!(w.net("641", "2026-03-25"), amount("-120"));
    // A repost of the registered РК keeps the entry on the registration date.
    w.t.ok("doc.post", json!({"id": rk["id"]}));
    assert_eq!(w.net("641", "2026-03-24"), amount("-200"));
    assert_eq!(w.net("641", "2026-03-25"), amount("-120"));
    // The open amount is 1200 − 480 = 720: a decrease of 840 is refused.
    let too_much = w.t.doc_json(
        "vat.tax_adjustment",
        w.org,
        "2026-03-21",
        json!({"taxInvoice": ti["id"], "kind": "DECREASE", "reason": "PRICE"}),
        json!({"goods": [{"item": w.sugar, "qty": "7", "price": "100"}]}),
    );
    let err =
        w.t.err("doc.save", json!({"doc": too_much.clone(), "post": true}));
    assert_eq!(err.code, 1001);
    assert_eq!(err.data["messages"][0]["field"], "goods");
    assert!(
        err.message
            .contains("Сума зменшення 840,00\u{a0}грн перевищує залишок податкової накладної ПН-000001 (720,00\u{a0}грн)"),
        "{}",
        err.message
    );
    // An increase of 100 + 20 opens more room (720 + 120 = 840), so the same decrease fits.
    let inc = w.t.doc_json(
        "vat.tax_adjustment",
        w.org,
        "2026-03-21",
        json!({"taxInvoice": ti["id"], "kind": "INCREASE", "reason": "PRICE"}),
        json!({"goods": [{"item": w.sugar, "qty": "1", "price": "100"}]}),
    );
    let inc = w.t.save_doc(inc, true);
    // An increasing adjustment keyed in by hand books nothing; the extra charge of 1 × 100,00 × 20
    // % = 20,00 is booked with its event: Дт 702 Кт 641 20,00.
    assert_eq!(triples(&w.t, id(&inc["id"])), vec![]);
    w.shipment_vat("2026-03-21", "20");
    let ok = w.t.save_doc(too_much, true);
    assert_eq!(ok["status"], "POSTED");
    // 641: −200 + 80 (registered) − 20; the decrease of 140 is not registered yet
    assert_eq!(w.net("641", "2026-03-31"), amount("-140"));
    // The buyer is not a VAT payer → the supplier registers the decrease itself.
    let mut buyer = w.t.ok(
        "catalog.get",
        json!({"type": "counterparty", "id": w.buyer}),
    );
    buyer["data"]["vatPayer"] = json!(false);
    w.t.ok(
        "catalog.save",
        json!({"type": "counterparty", "item": buyer}),
    );
    let r = w.submit(&ok, "2026-03-28");
    assert_eq!(r["status"], "REGISTERED", "{r}");
    // 641: −140 + 140 = 0
    assert_eq!(w.net("641", "2026-03-31"), Amount::ZERO);
}

#[test]
fn adjustment_validation() {
    let mut w = World::new();
    let ti = w.invoice("2026-03-10", &[(w.sugar, "1", "100")]);
    let (org, sugar) = (w.org, w.sugar);
    let rk = move |date: &str, ti: &Value, cp: Id| {
        json!({"type": "vat.tax_adjustment", "org": org, "date": date,
               "header": {"taxInvoice": ti, "counterparty": cp, "kind": "DECREASE", "reason": "RETURN"},
               // A tenth of a unit at the price of the invoice row (the quantity changes, the price
               // stays: Порядок № 1307 п. 23).
               "tables": {"goods": [{"item": sugar, "qty": "0.1", "price": "100"}]}})
    };
    // date before the invoice
    let err = w.t.err(
        "doc.save",
        json!({"doc": rk("2026-03-09", &ti["id"], w.buyer), "post": true}),
    );
    assert_eq!(err.data["messages"][0]["field"], "date");
    assert!(
        err.message
            .contains("раніше дати податкової накладної (10.03.2026)")
    );
    // another buyer
    let other = vat_payer(&mut w.t, "ТОВ «Інший»", "40000303", "400003030003");
    let err = w.t.err(
        "doc.save",
        json!({"doc": rk("2026-03-12", &ti["id"], other), "post": true}),
    );
    let fields: Vec<&str> = err.data["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["field"].as_str().unwrap())
        .collect();
    // The invoice was issued to another buyer; the contract is taken from the invoice and belongs
    // to the original buyer.
    assert_eq!(fields, vec!["taxInvoice", "contract"], "{}", err.message);
    // An unposted invoice cannot be adjusted.
    w.t.ok("doc.unpost", json!({"id": ti["id"]}));
    let err = w.t.err(
        "doc.save",
        json!({"doc": rk("2026-03-12", &ti["id"], w.buyer), "post": true}),
    );
    assert!(err.message.contains("не проведена"), "{}", err.message);
    // not a tax invoice
    let sale = w.sell("2026-03-05", &[(w.sugar, "1", "12")]);
    let err = w.t.err(
        "doc.save",
        json!({"doc": rk("2026-03-12", &json!(sale), w.buyer), "post": true}),
    );
    assert_eq!(err.code, 1001);
    // basedOn of another type is refused by doc.new
    let err = w.t.err(
        "doc.new",
        json!({"type": "vat.tax_adjustment", "org": w.org, "basedOn": sale}),
    );
    assert_eq!(err.code, 1001);
}

#[test]
fn incoming_invoice_confirms_credit_against_first_event() {
    let mut w = World::new();
    w.buy("2026-03-03", &[(w.sugar, "10", "120")]); // gross 1200, VAT 200 (Dt 644)
    assert_eq!(w.net("644", "2026-03-31"), amount("200"));
    let inc = |w: &World, number: &str, supplier_date: &str, date: &str, price: &str| {
        w.t.doc_json(
            "vat.incoming_tax_invoice",
            w.org,
            date,
            json!({"counterparty": w.supplier, "contract": w.purchase,
                   "supplierNumber": number, "supplierDate": supplier_date,
                   "registrationDate": date}),
            json!({"goods": [{"item": w.sugar, "qty": "10", "price": price}]}),
        )
    };
    // 10 × 110 = 1100 + 220 = 1320 > first event 1200: posted with a warning, the credit of 120,00
    // (VAT 220 × 120 / 1320 = 20,00) is taken back until the date of its first event.
    let first =
        w.t.save_doc(inc(&w, "15", "2026-03-03", "2026-03-10", "110"), true);
    assert_eq!(first["number"], "ВПН-000001");
    assert_eq!(first["header"]["registrationDate"], "2026-03-10");
    assert!(
        first["warnings"][0]["message"]
            .as_str()
            .unwrap()
            .contains("на 10.03.2026 на 120,00\u{a0}грн"),
        "{first:#}"
    );
    assert_eq!(
        triples(&w.t, id(&first["id"])),
        vec![
            ("641".into(), "644".into(), amount("220")),
            ("644".into(), "641".into(), amount("20")),
        ]
    );
    // 641: 220 − 20 = 200 (the credit of the first event); 644: 200 − 220 + 20 = 0
    assert_eq!(w.net("641", "2026-03-31"), amount("200"));
    assert_eq!(w.net("644", "2026-03-31"), Amount::ZERO);
    // The same supplier number and date cannot be registered twice.
    let err = w.t.err(
        "doc.save",
        json!({"doc": inc(&w, "15", "2026-03-03", "2026-03-11", "1"), "post": true}),
    );
    assert_eq!(err.data["messages"][0]["field"], "supplierNumber");
    // An advance to the supplier (first event = payment): cover max(1200, 600) = 1200, nothing yet.
    w.pay_supplier("2026-03-12", "600");
    assert_eq!(w.net("641", "2026-03-31"), amount("200"));
    // Payments 1800 → cover 1800: the remaining 120,00 get their credit on 13.03 (VAT 20,00)
    w.pay_supplier("2026-03-13", "1200");
    assert_eq!(w.net("641", "2026-03-12"), amount("200"));
    assert_eq!(w.net("641", "2026-03-13"), amount("220"));
    // 10 × 50 = 500 + 100 = 600 against the room 1800 − 1320 = 480: 120,00 (VAT 20,00) waits
    let ok =
        w.t.save_doc(inc(&w, "17", "2026-03-13", "2026-03-14", "50"), true);
    assert_eq!(ok["status"], "POSTED");
    assert_eq!(w.net("641", "2026-03-31"), amount("300"));
}

#[test]
fn incoming_invoice_date_rules() {
    let mut w = World::on("2026-03-15");
    w.buy("2022-01-05", &[(w.sugar, "1", "120")]);
    let (org, supplier, purchase, sugar) = (w.org, w.supplier, w.purchase, w.sugar);
    let doc = move |supplier_date: &str, registration: Option<&str>, date: &str| {
        let mut h = json!({"counterparty": supplier, "contract": purchase,
                           "supplierNumber": "1", "supplierDate": supplier_date});
        if let Some(r) = registration {
            h["registrationDate"] = json!(r);
        }
        json!({"type": "vat.incoming_tax_invoice", "org": org, "date": date, "header": h,
               "tables": {"goods": [{"item": sugar, "qty": "1", "price": "100"}]}})
    };
    let err = w.t.err(
        "doc.save",
        json!({"doc": doc("2026-03-20", None, "2026-03-15"), "post": true}),
    );
    assert_eq!(err.data["messages"][0]["field"], "supplierDate");
    let err = w.t.err(
        "doc.save",
        json!({"doc": doc("2026-03-10", Some("2026-03-09"), "2026-03-15"), "post": true}),
    );
    assert_eq!(err.data["messages"][0]["field"], "registrationDate");
    let err = w.t.err(
        "doc.save",
        json!({"doc": doc("2026-03-10", Some("2026-03-16"), "2026-03-15"), "post": true}),
    );
    assert_eq!(err.data["messages"][0]["field"], "registrationDate");
    // п. 198.6 ПКУ: 05.01.2025 + 365 days = 05.01.2026 < 15.03.2026 → the right to credit is lost
    let err = w.t.err(
        "doc.save",
        json!({"doc": doc("2025-01-05", Some("2026-03-14"), "2026-03-15"), "post": true}),
    );
    assert_eq!(err.data["messages"][0]["field"], "supplierDate");
    assert!(err.message.contains("понад 365 днів"));
    // the same invoice without the registration gives no credit and is posted
    let saved = w.t.ok(
        "doc.save",
        json!({"doc": doc("2025-01-05", None, "2026-03-15"), "post": true}),
    );
    assert_eq!(saved["status"], "POSTED");
    assert_eq!(saved["header"]["registrationState"], "NOT_REGISTERED");
}

#[test]
fn registered_invoice_is_frozen_but_can_be_reposted() {
    let mut w = World::new();
    let ti = w.invoice("2026-03-10", &[(w.sugar, "1", "100")]);
    w.fund_sea("2026-03-10", "20");
    let r = w.submit(&ti, "2026-03-11");
    assert_eq!(r["status"], "REGISTERED");
    // Repost without changes is fine (also through doc.repost).
    w.t.ok("doc.post", json!({"id": ti["id"]}));
    let rep = w.t.ok(
        "doc.repost",
        json!({"org": w.org, "from": "2026-03-01", "to": "2026-03-31"}),
    );
    assert_eq!(rep["errors"], json!([]));
    // a change is refused
    let mut doc = w.t.ok("doc.get", json!({"id": ti["id"]}));
    doc["tables"]["goods"][0]["qty"] = json!("2");
    let err = w.t.err("doc.save", json!({"doc": doc, "post": false}));
    assert_eq!(err.code, 1006);
    assert!(
        err.message
            .starts_with("Податкову накладну ПН-000001 зареєстровано в ЄРПН 11.03.2026"),
        "{}",
        err.message
    );
    assert!(err.message.contains("складіть розрахунок коригування"));
}
