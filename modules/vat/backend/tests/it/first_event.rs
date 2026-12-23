//! `vat.taxInvoice.generate`: the first-event rule over `vat_events` written by test documents.
//! Expected numbers are computed by hand in the comments (VAT 20%: gross × 20 / 120).

use crate::common;

use common::{World, amt, id, triples};
use engine::prelude::*;
use engine::testing::amount;
use pretty_assertions::assert_eq;

fn created(v: &Value) -> Vec<Value> {
    v["created"].as_array().cloned().unwrap_or_default()
}

#[test]
fn prepayment_gives_invoice_on_payment_date_and_nothing_on_shipment() {
    let mut w = World::new();
    let pay = w.pay("2026-03-02", "1200");
    w.sell("2026-03-10", &[(w.sugar, "10", "120")]); // 10 × 120.00 = 1 200.00
    let r = w.generate("2026-03");
    let docs = created(&r);
    assert_eq!(docs.len(), 1, "{r}");
    let ti = &docs[0];
    assert_eq!(ti["type"], "vat.tax_invoice");
    assert_eq!(ti["date"], "2026-03-02");
    assert_eq!(ti["status"], "DRAFT");
    assert_eq!(ti["number"], "ПН-000001");
    assert_eq!(ti["header"]["firstEvent"], "PAYMENT");
    assert_eq!(ti["header"]["sourceDocument"], json!(pay));
    assert_eq!(ti["basedOn"], json!(pay));
    // 1200 × 20/120 = 200.00; net 1000.00
    assert_eq!(ti["totals"]["total"], "1200.00");
    assert_eq!(ti["totals"]["vat"], "200.00");
    assert_eq!(ti["totals"]["amount"], "1000.00");
    // Rows are taken from the next shipment of the contract (Цукор, УКТЗЕД 1701), without
    // quantities: the advance does not fix them.
    let row = &ti["tables"]["goods"][0];
    assert_eq!(row["item"], json!(w.sugar));
    assert_eq!(row["uktzed"], "1701");
    assert_eq!(row["vatRate"], "20");
    assert!(row.get("qty").is_none_or(Value::is_null), "{row}");
    assert!(r["skipped"].as_array().unwrap().is_empty());
    // A tax invoice without quantity and price gets a warning, because both are obligatory details
    // (п. 201.1 «е», «є» ПКУ). The advance was not paid against an invoice for payment that would
    // give the share of the supply, and without one the goods taken from the shipment are a guess:
    // the accountant checks them before registration.
    let warnings = r["warnings"].as_array().unwrap();
    assert_eq!(warnings.len(), 2, "{r}");
    let text = |w: &Value| w["message"].as_str().unwrap_or_default().to_string();
    assert!(
        warnings
            .iter()
            .any(|w| text(w).contains("номенклатуру підставлено умовно")),
        "{r}"
    );
    assert!(
        warnings
            .iter()
            .any(|w| text(w).contains("не зазначено кількість і ціну постачання без ПДВ")),
        "{r}"
    );
}

#[test]
fn postpayment_gives_invoice_on_shipment_with_quantities() {
    let mut w = World::new();
    let sale = w.sell("2026-03-05", &[(w.sugar, "5", "240")]); // 5 × 240 = 1 200.00
    w.pay("2026-03-20", "600");
    w.pay("2026-03-25", "600");
    let r = w.generate("2026-03");
    let docs = created(&r);
    assert_eq!(docs.len(), 1);
    let ti = &docs[0];
    assert_eq!(ti["date"], "2026-03-05");
    assert_eq!(ti["header"]["firstEvent"], "SHIPMENT");
    assert_eq!(ti["header"]["sourceDocument"], json!(sale));
    assert_eq!(ti["totals"]["total"], "1200.00");
    // The whole shipment is covered: qty 5, price without VAT 1000 / 5 = 200.0000.
    let row = &ti["tables"]["goods"][0];
    assert_eq!(row["qty"], "5.000");
    assert_eq!(row["price"], "200.0000");
    assert_eq!(row["amount"], "1000.00");
    assert_eq!(row["vat"], "200.00");
    assert_eq!(row["total"], "1200.00");
    assert_eq!(row["description"], "Цукор");
}

#[test]
fn partial_prepayment_gives_two_invoices() {
    let mut w = World::new();
    let pay = w.pay("2026-03-02", "500");
    let sale = w.sell("2026-03-10", &[(w.sugar, "10", "120")]);
    w.pay("2026-03-20", "700");
    let docs = created(&w.generate("2026-03"));
    assert_eq!(docs.len(), 2);
    // advance: 500 × 20/120 = 83.333 → 83.33; net 416.67
    assert_eq!(docs[0]["header"]["sourceDocument"], json!(pay));
    assert_eq!(docs[0]["totals"]["total"], "500.00");
    assert_eq!(docs[0]["totals"]["vat"], "83.33");
    assert_eq!(docs[0]["totals"]["amount"], "416.67");
    // Remainder on shipment: 1200 − 500 = 700; VAT 700 / 6 = 116.67; net 583.33.
    assert_eq!(docs[1]["header"]["sourceDocument"], json!(sale));
    assert_eq!(docs[1]["date"], "2026-03-10");
    assert_eq!(docs[1]["totals"]["total"], "700.00");
    assert_eq!(docs[1]["totals"]["vat"], "116.67");
    assert_eq!(docs[1]["totals"]["amount"], "583.33");
    // The invoice for the remainder shows the quantity not covered by the advance, at the supply
    // price (п. 201.1 «е», «є» ПКУ; Порядок № 1307 п. 16 пп. 5: графа 7 у гривнях з копійками):
    // 583.33 / 100.00 = 5.8333 (5.833 × 100 = 583.30)
    assert_eq!(docs[1]["tables"]["goods"][0]["qty"], "5.8333");
    assert_eq!(docs[1]["tables"]["goods"][0]["price"], "100.0000");
    // together: 83.33 + 116.67 = 200.00 = VAT of the shipment
}

#[test]
fn partial_payments_after_shipment_need_nothing_more() {
    let mut w = World::new();
    w.sell("2026-03-05", &[(w.sugar, "10", "120")]);
    w.pay("2026-03-06", "400");
    w.pay("2026-03-07", "800");
    let r = w.generate("2026-03");
    assert_eq!(created(&r).len(), 1);
    assert_eq!(created(&r)[0]["totals"]["total"], "1200.00");
}

#[test]
fn overpayment_is_an_advance_with_its_own_invoice() {
    let mut w = World::new();
    w.sell("2026-03-05", &[(w.sugar, "10", "120")]); // 1200
    let pay = w.pay("2026-03-06", "1500"); // 300 above the debt → advance
    let docs = created(&w.generate("2026-03"));
    assert_eq!(docs.len(), 2);
    assert_eq!(docs[1]["header"]["sourceDocument"], json!(pay));
    assert_eq!(docs[1]["header"]["firstEvent"], "PAYMENT");
    // 300 × 20/120 = 50.00
    assert_eq!(docs[1]["totals"]["total"], "300.00");
    assert_eq!(docs[1]["totals"]["vat"], "50.00");
}

#[test]
fn return_gives_decreasing_adjustment_against_the_invoice() {
    let mut w = World::new();
    w.sell("2026-03-05", &[(w.sugar, "10", "120")]);
    let r = w.generate_posted("2026-03");
    let ti = created(&r)[0].clone();
    assert_eq!(ti["status"], "POSTED");
    let ret = w.return_goods("2026-03-20", &[(w.sugar, "2", "120")]); // 240, VAT 40
    let r = w.generate_posted("2026-03");
    let docs = created(&r);
    assert_eq!(docs.len(), 1, "{r}");
    let rk = &docs[0];
    assert_eq!(rk["type"], "vat.tax_adjustment");
    assert_eq!(rk["number"], "РК-000001");
    assert_eq!(rk["date"], "2026-03-20");
    assert_eq!(rk["header"]["kind"], "DECREASE");
    assert_eq!(rk["header"]["reason"], "RETURN");
    assert_eq!(rk["header"]["taxInvoice"], ti["id"]);
    assert_eq!(rk["header"]["sourceDocument"], json!(ret));
    // 240 × 20/120 = 40.00; net 200.00
    assert_eq!(rk["totals"]["total"], "240.00");
    assert_eq!(rk["totals"]["vat"], "40.00");
    assert_eq!(rk["totals"]["amount"], "200.00");
    assert_eq!(rk["tables"]["goods"][0]["item"], json!(w.sugar));
    // The invoice was skipped this time (already issued).
    let skipped = r["skipped"].as_array().unwrap();
    assert_eq!(skipped.len(), 1);
    assert!(
        skipped[0]["reason"]
            .as_str()
            .unwrap()
            .starts_with("Податкову накладну ПН-000001 уже складено на 1\u{a0}200,00\u{a0}грн")
    );
    // GL: nothing until the buyer registers the РК. The sale booked its own liability Кт 641 200.00
    // (no advance) and the ПН booked nothing; 643: +40 (return, Дт 643 Кт 704), the decrease
    // waiting for the buyer
    assert_eq!(triples(&w.t, id(&rk["id"])), vec![]);
    assert_eq!(w.net("643", "2026-03-31"), amount("40"));
    assert_eq!(w.net("641", "2026-03-31"), amount("-200"));
    w.register(&ti, "2026-03-06");
    assert_eq!(w.submit(rk, "2026-03-21")["status"], "AWAITING_BUYER");
    w.t.ok(
        "vat.erpn.registerByBuyer",
        json!({"id": rk["id"], "date": "2026-03-23"}),
    );
    // registered: Dt 641 Ct 643 40.00 → 643 = 0, 641 (ПДВ) = −200 + 40 = −160
    assert_eq!(
        triples(&w.t, id(&rk["id"])),
        vec![("641".to_string(), "643".to_string(), amount("40"))]
    );
    assert_eq!(w.net("643", "2026-03-31"), Amount::ZERO);
    assert_eq!(w.net("641", "2026-03-22"), amount("-200"));
    assert_eq!(w.net("641", "2026-03-31"), amount("-160"));
}

#[test]
fn return_adjusts_the_invoice_of_the_returned_sale() {
    let mut w = World::new();
    let first = w.sell("2026-03-02", &[(w.sugar, "5", "120")]); // 600
    let second = w.sell("2026-03-05", &[(w.sugar, "2", "120")]); // 240
    w.sell("2026-03-08", &[(w.sugar, "1", "120")]); // 120
    let invoices = created(&w.generate_posted("2026-03"));
    assert_eq!(invoices.len(), 3);
    assert_eq!(invoices[1]["header"]["sourceDocument"], json!(second));
    // A return of the second sale (based on it): 1 × 120 → its ПН-000002, not the latest one
    // (ПН-000003) and not the oldest one (ПН-000001).
    let mut ret = w.t.doc_json(
        "test_return",
        w.org,
        "2026-03-10",
        json!({"counterparty": w.buyer, "contract": w.sale}),
        json!({"goods": [{"item": w.sugar, "qty": "1", "price": "120"}]}),
    );
    ret["basedOn"] = json!(second);
    w.t.save_doc(ret, true);
    let rks = created(&w.generate("2026-03"));
    assert_eq!(rks.len(), 1);
    assert_eq!(rks[0]["header"]["taxInvoice"], invoices[1]["id"]);
    assert_eq!(rks[0]["basedOn"], invoices[1]["id"]);
    assert_eq!(rks[0]["totals"]["total"], "120.00");
    // A return above the open amount of that ПН (240 − 120 = 120 left): 2 × 120 = 240 → 120 to
    // ПН-000002, the remaining 120 to the latest other invoice ПН-000003.
    let mut ret = w.t.doc_json(
        "test_return",
        w.org,
        "2026-03-12",
        json!({"counterparty": w.buyer, "contract": w.sale}),
        json!({"goods": [{"item": w.sugar, "qty": "2", "price": "120"}]}),
    );
    ret["basedOn"] = json!(second);
    w.t.save_doc(ret, true);
    let r = w.generate("2026-03");
    let rks: Vec<Value> = created(&r)
        .into_iter()
        .filter(|d| d["date"] == "2026-03-12")
        .collect();
    assert_eq!(rks.len(), 2, "{r}");
    assert_eq!(rks[0]["header"]["taxInvoice"], invoices[1]["id"]);
    assert_eq!(rks[0]["totals"]["total"], "120.00");
    assert_eq!(rks[1]["header"]["taxInvoice"], invoices[2]["id"]);
    assert_eq!(rks[1]["totals"]["total"], "120.00");
    let _ = first;
}

#[test]
fn return_after_prepayment_is_adjusted_on_the_return_not_on_the_refund() {
    // A return of paid goods recalculates the consideration (п. 192.1 ПКУ), so the adjustment is
    // drawn up on the return; the money becomes the seller's debt, and refunding it gives no tax
    // document.
    let mut w = World::new();
    w.pay("2026-03-01", "1200");
    w.sell("2026-03-05", &[(w.sugar, "10", "120")]);
    w.generate_posted("2026-03");
    let ret = w.return_goods("2026-03-10", &[(w.sugar, "2", "100")]);
    let r = w.generate_posted("2026-03");
    let docs = created(&r);
    assert_eq!(docs.len(), 1, "{r}");
    let rk = &docs[0];
    assert_eq!(rk["type"], "vat.tax_adjustment");
    assert_eq!(rk["header"]["reason"], "RETURN");
    assert_eq!(rk["header"]["sourceDocument"], json!(ret));
    // 200 × 20/120 = 33.33
    assert_eq!(rk["totals"]["total"], "200.00");
    assert_eq!(rk["totals"]["vat"], "33.33");
    assert_eq!(rk["tables"]["goods"][0]["item"], json!(w.sugar));
    w.refund("2026-03-12", "200");
    let r = w.generate("2026-03");
    assert!(created(&r).is_empty(), "{r}");
}

#[test]
fn decrease_is_spread_over_invoices_newest_first() {
    let mut w = World::new();
    w.sell("2026-03-02", &[(w.sugar, "5", "120")]); // 600
    w.sell("2026-03-03", &[(w.sugar, "1", "120")]); // 120
    let docs = created(&w.generate_posted("2026-03"));
    assert_eq!(docs.len(), 2);
    // Return 300: the newest invoice (120) is fully adjusted, the rest (180) goes to the first.
    w.return_goods("2026-03-10", &[(w.sugar, "3", "100")]);
    let r = w.generate("2026-03");
    let rks = created(&r);
    assert_eq!(rks.len(), 2, "{r}");
    assert_eq!(rks[0]["header"]["taxInvoice"], docs[1]["id"]);
    assert_eq!(rks[0]["totals"]["total"], "120.00");
    assert_eq!(rks[1]["header"]["taxInvoice"], docs[0]["id"]);
    assert_eq!(rks[1]["totals"]["total"], "180.00");
}

#[test]
fn sale_and_return_in_one_run_adjust_the_new_draft_invoice() {
    let mut w = World::new();
    w.sell("2026-03-02", &[(w.sugar, "5", "120")]); // 600
    w.return_goods("2026-03-10", &[(w.sugar, "1", "120")]); // 120, VAT 20
    // Drafts only: the ПН of the sale and an РК against that very draft.
    let r = w.t.ok(
        "vat.taxInvoice.generate",
        json!({"org": w.org, "period": "2026-03"}),
    );
    let docs = created(&r);
    assert_eq!(docs.len(), 2, "{r}");
    assert_eq!(docs[0]["type"], "vat.tax_invoice");
    assert_eq!(docs[0]["status"], "DRAFT");
    assert_eq!(docs[1]["type"], "vat.tax_adjustment");
    assert_eq!(docs[1]["header"]["taxInvoice"], docs[0]["id"]);
    assert_eq!(docs[1]["totals"]["total"], "120.00");
    assert_eq!(docs[1]["totals"]["vat"], "20.00");
    // The РК cannot be posted before its ПН …
    let err = w.t.err("doc.post", json!({"id": docs[1]["id"]}));
    assert_eq!(err.code, 1001);
    // … and is posted after it
    w.post_json(&docs[0]["id"]);
    assert_eq!(w.post_json(&docs[1]["id"])["status"], "POSTED");
}

#[test]
fn decrease_without_invoices_is_reported() {
    let mut w = World::new();
    // The sale of February has no tax invoice; generation of March only sees the return.
    w.sell("2026-02-20", &[(w.sugar, "5", "120")]);
    w.return_goods("2026-03-10", &[(w.sugar, "1", "120")]);
    let r = w.t.ok(
        "vat.taxInvoice.generate",
        json!({"org": w.org, "period": "2026-03"}),
    );
    assert!(created(&r).is_empty(), "{r}");
    let skipped = r["skipped"].as_array().unwrap();
    assert_eq!(skipped.len(), 1);
    assert!(
        skipped[0]["reason"]
            .as_str()
            .unwrap()
            .contains("немає проведених податкових накладних"),
        "{r}"
    );
}

#[test]
fn generation_is_idempotent_and_reports_changed_amounts() {
    let mut w = World::new();
    let sale = w.sell("2026-03-05", &[(w.sugar, "10", "120")]);
    assert_eq!(created(&w.generate("2026-03")).len(), 1);
    let again = w.generate("2026-03");
    assert!(created(&again).is_empty());
    let skipped = again["skipped"].as_array().unwrap();
    assert_eq!(skipped[0]["sourceDocument"], json!(sale));
    assert_eq!(
        skipped[0]["reason"],
        "Податкову накладну ПН-000001 уже складено на 1\u{a0}200,00\u{a0}грн"
    );
    // The sale is edited: 11 × 120 = 1 320.00.
    let mut doc = w.t.ok("doc.get", json!({"id": sale}));
    doc["tables"]["goods"][0]["qty"] = json!("11");
    w.t.save_doc(doc, true);
    let again = w.generate("2026-03");
    assert!(
        again["skipped"][0]["reason"]
            .as_str()
            .unwrap()
            .contains("а перша подія тепер становить 1\u{a0}320,00\u{a0}грн"),
        "{again}"
    );
    // A deleted invoice no longer blocks generation.
    let ti = w.t.ok(
        "doc.list",
        json!({"org": w.org, "types": ["vat.tax_invoice"]}),
    )["items"][0]["id"]
        .clone();
    w.t.ok("doc.markDeleted", json!({"id": ti, "mark": true}));
    let again = w.generate("2026-03");
    assert_eq!(created(&again).len(), 1);
    assert_eq!(created(&again)[0]["totals"]["total"], "1320.00");
}

#[test]
fn only_events_of_the_period_are_generated() {
    let mut w = World::new();
    w.pay("2026-02-20", "500");
    assert_eq!(created(&w.generate("2026-02")).len(), 1);
    let sale = w.sell("2026-03-05", &[(w.sugar, "10", "120")]);
    w.sell("2026-04-02", &[(w.sugar, "1", "120")]);
    let docs = created(&w.generate("2026-03"));
    // February advance is not repeated; March shipment needs 1200 − 500 = 700; April is ignored
    assert_eq!(docs.len(), 1);
    assert_eq!(docs[0]["header"]["sourceDocument"], json!(sale));
    assert_eq!(docs[0]["totals"]["total"], "700.00");
}

#[test]
fn non_payer_and_nonresident_buyers_get_reason_types() {
    let mut w = World::new();
    let person = w.t.catalog(
        "counterparty",
        "Іваненко Іван",
        json!({"kind": "PERSON", "edrpou": "1234567890"}),
    );
    let foreign = w.t.catalog(
        "counterparty",
        "Foreign Ltd",
        json!({"kind": "NONRESIDENT"}),
    );
    // The export is the mode of the contract, not the residence of the buyer.
    let export = w.t.catalog(
        "contract",
        "Контракт E-1",
        json!({"org": w.org, "counterparty": foreign, "kind": "SALE", "vatMode": "EXPORT"}),
    );
    for cp in [person, foreign] {
        let c = if cp == foreign {
            export
        } else {
            w.t.contract(w.org, engine::typed::Ref::new(cp), "SALE")
        };
        w.t.post_doc(
            "test_sale",
            w.org,
            "2026-03-05",
            json!({"counterparty": cp, "contract": c}),
            json!({"goods": [{"item": w.sugar, "qty": "1", "price": "120"}]}),
        );
    }
    let docs = created(&w.generate_posted("2026-03"));
    assert_eq!(docs.len(), 2);
    let by_cp = |cp: Id| {
        docs.iter()
            .find(|d| d["header"]["counterparty"] == json!(cp))
            .unwrap()
            .clone()
    };
    assert_eq!(by_cp(person)["header"]["reasonType"], "02");
    assert_eq!(by_cp(foreign)["header"]["reasonType"], "07");
    assert_eq!(by_cp(person)["status"], "POSTED");
}

#[test]
fn advance_without_any_goods_gets_a_generic_row_and_a_warning() {
    let mut w = World::new();
    w.pay("2026-03-02", "600");
    let r = w.generate("2026-03");
    let docs = created(&r);
    assert_eq!(docs.len(), 1);
    let row = &docs[0]["tables"]["goods"][0];
    let contract_name =
        w.t.ok("catalog.get", json!({"type": "contract", "id": w.sale}))["name"]
            .as_str()
            .unwrap()
            .to_string();
    assert_eq!(
        row["description"],
        json!(format!("Попередня оплата за договором «{contract_name}»"))
    );
    // 600 × 20/120 = 100.00; net 500.00
    assert_eq!(row["amount"], "500.00");
    assert_eq!(row["vat"], "100.00");
    assert!(row.get("uktzed").is_none_or(|v| v.as_str() == Some("")));
    let warnings = r["warnings"].as_array().unwrap();
    assert_eq!(warnings.len(), 1);
    assert_eq!(warnings[0]["code"], "vat.generated_without_goods");
    assert!(
        warnings[0]["message"]
            .as_str()
            .unwrap()
            .contains("без номенклатури")
    );
}

#[test]
fn advance_takes_rows_from_the_document_it_was_based_on() {
    let mut w = World::new();
    // An unposted sale acts as the customer invoice the payment refers to.
    let invoice = w.t.save_doc(
        w.t.doc_json(
            "test_sale",
            w.org,
            "2026-03-01",
            json!({"counterparty": w.buyer, "contract": w.sale}),
            json!({"goods": [{"item": w.coffee, "qty": "4", "price": "150"}]}),
        ),
        false,
    );
    let mut pay = w.t.doc_json(
        "test_receipt",
        w.org,
        "2026-03-02",
        json!({"counterparty": w.buyer, "contract": w.sale, "amount": "600"}),
        json!({}),
    );
    pay["basedOn"] = invoice["id"].clone();
    w.t.save_doc(pay, true);
    let docs = created(&w.generate("2026-03"));
    let row = &docs[0]["tables"]["goods"][0];
    assert_eq!(row["item"], json!(w.coffee));
    assert_eq!(row["uktzed"], "0901");
}

#[test]
fn rows_with_different_rates_keep_their_rates() {
    let mut w = World::new();
    let h = json!({"counterparty": w.buyer, "contract": w.sale});
    w.t.post_doc(
        "test_sale",
        w.org,
        "2026-03-05",
        h,
        json!({"goods": [
            {"item": w.sugar, "qty": "1", "price": "120", "vatRate": "20"},
            {"item": w.coffee, "qty": "1", "price": "107", "vatRate": "7"}
        ]}),
    );
    let docs = created(&w.generate_posted("2026-03"));
    assert_eq!(docs.len(), 1);
    let ti = &docs[0];
    // 120 → 100 + 20 (20%); 107 → 100 + 7 (7%); totals 227.00 / VAT 27.00
    assert_eq!(ti["totals"]["total"], "227.00");
    assert_eq!(ti["totals"]["vat"], "27.00");
    let rows = ti["tables"]["goods"].as_array().unwrap();
    assert_eq!(rows[0]["vatRate"], "20");
    assert_eq!(rows[0]["vat"], "20.00");
    assert_eq!(rows[1]["vatRate"], "7");
    assert_eq!(rows[1]["vat"], "7.00");
    // The register keeps the split by rate.
    let mv = w.t.ok("doc.movements.get", json!({"id": ti["id"]}));
    let reg = mv["registers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["register"] == "vat.invoices")
        .unwrap();
    let mut by_rate: Vec<(String, Amount, Amount)> = reg["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            (
                r["rate"].as_str().unwrap().to_string(),
                amt(&r["base"]),
                amt(&r["vat"]),
            )
        })
        .collect();
    by_rate.sort();
    assert_eq!(
        by_rate,
        vec![
            ("20".into(), amount("100"), amount("20")),
            ("7".into(), amount("100"), amount("7"))
        ]
    );
}

#[test]
fn contracts_are_independent() {
    let mut w = World::new();
    let second =
        w.t.contract(w.org, engine::typed::Ref::new(w.buyer), "SALE");
    w.pay("2026-03-01", "1200"); // advance under the first contract
    // Shipment under the second contract is not covered by that advance.
    w.t.post_doc(
        "test_sale",
        w.org,
        "2026-03-05",
        json!({"counterparty": w.buyer, "contract": second}),
        json!({"goods": [{"item": w.sugar, "qty": "10", "price": "120"}]}),
    );
    let docs = created(&w.generate("2026-03"));
    assert_eq!(docs.len(), 2);
    assert_eq!(docs[0]["header"]["contract"], json!(w.sale));
    assert_eq!(docs[1]["header"]["contract"], json!(second));
    assert_eq!(docs[1]["totals"]["total"], "1200.00");
}

#[test]
fn generation_errors() {
    let mut w = World::new();
    let err = w.t.err(
        "vat.taxInvoice.generate",
        json!({"org": Id::new(), "period": "2026-03"}),
    );
    assert_eq!(err.code, 1004);
    let err = w.t.err(
        "vat.taxInvoice.generate",
        json!({"org": w.org, "period": "2026-13"}),
    );
    assert_eq!(err.code, 1001);
    assert_eq!(err.data["messages"][0]["field"], "period");
    // Nothing to do: empty result.
    let r = w.generate("2026-01");
    assert_eq!(r, json!({"created": [], "skipped": [], "warnings": []}));
}

#[test]
fn exempt_supplies_keep_the_exempt_rate_from_event_attributes() {
    let mut w = World::new();
    w.sell_rate("2026-03-05", w.service, "2", "150", "EXEMPT"); // 300, no VAT
    let docs = created(&w.generate_posted("2026-03"));
    assert_eq!(docs.len(), 1);
    let row = &docs[0]["tables"]["goods"][0];
    // attrs.vatRate = exempt distinguishes it from 0% (rateBp is 0 for both)
    assert_eq!(row["vatRate"], "EXEMPT");
    assert_eq!(row["amount"], "300.00");
    assert_eq!(row["vat"], "0.00");
    assert_eq!(docs[0]["totals"]["total"], "300.00");
    // no VAT, no entry
    assert!(triples(&w.t, id(&docs[0]["id"])).is_empty());
}

/// Services sold to a nonresident are not «вивезення товарів»: the generated tax invoice gives them
/// neither type 07 nor the export rate `0_export` (the accountant chooses 21 or no invoice, by the
/// place of supply). Goods sold to the same nonresident are an export of goods: type 07,
/// `0_export`, VAT 0 (пп. 195.1.1 ПКУ).
#[test]
fn services_to_a_nonresident_are_not_an_export_of_goods() {
    let mut w = World::new();
    let foreign = w.t.catalog(
        "counterparty",
        "Foreign Buyer Ltd",
        json!({"kind": "NONRESIDENT", "vatPayer": false}),
    );
    let h = json!({"counterparty": foreign});
    // Services supplied in Ukraine without a contract «Експорт»: type 21 services: 120.00 with VAT
    // 20 % → net 100.00, VAT 20.00.
    w.t.post_doc(
        "test_sale",
        w.org,
        "2026-03-10",
        h.clone(),
        json!({"goods": [{"item": w.service, "qty": "1", "price": "120"}]}),
    );
    let r = w.generate("2026-03");
    let docs = created(&r);
    assert_eq!(docs.len(), 1, "{r}");
    let ti = &docs[0];
    assert_eq!(ti["header"]["reasonType"], "21", "{ti}");
    assert_eq!(ti["tables"]["goods"][0]["vatRate"], "20");
    assert_eq!(ti["totals"]["vat"], "20.00");
    assert_eq!(ti["totals"]["amount"], "100.00");
    // Goods to the same nonresident under an export contract: type 07 at the zero rate (gross
    // 600.00, VAT 0).
    let export = w.t.catalog(
        "contract",
        "Контракт E-1",
        json!({"org": w.org, "counterparty": foreign, "kind": "SALE", "vatMode": "EXPORT"}),
    );
    w.t.post_doc(
        "test_sale",
        w.org,
        "2026-03-20",
        json!({"counterparty": foreign, "contract": export}),
        json!({"goods": [{"item": w.sugar, "qty": "5", "price": "120"}]}),
    );
    let r = w.generate("2026-03");
    let docs = created(&r);
    assert_eq!(docs.len(), 1, "{r}");
    let ti = &docs[0];
    assert_eq!(ti["header"]["reasonType"], "07", "{ti}");
    assert_eq!(ti["tables"]["goods"][0]["vatRate"], "0_export");
    assert_eq!(ti["totals"]["vat"], "0.00");
}
