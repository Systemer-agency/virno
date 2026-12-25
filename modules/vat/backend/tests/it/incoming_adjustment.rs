//! Buyer side of adjustments: `vat.incoming_tax_adjustment` after a return to the supplier (ПКУ
//! п. 192.1), its first-event checks, the tax credit line 14 of the declaration, ΣНакл, the
//! control «registered tax credit above the first event», and imports / non-payers that give
//! no tax credit at risk.

use crate::common;

use common::{World, amt, id, triples};
use engine::caps::refs::SupplyReturnSupplierDeal;
use engine::prelude::*;
use engine::testing::{TestFields, amount};
use engine::typed::{Basis, ByCap, FromBasis, Taken};
use mod_vat::invoices::documents::IncomingTaxAdjustment;
use pretty_assertions::assert_eq;

fn run_step(w: &mut World, period: &str) -> StepOutcome {
    let org = w.org;
    let period: Period = period.parse().unwrap();
    w.t.write(|ctx| {
        let steps = ctx.app().closing_steps().to_vec();
        let step = steps.iter().find(|s| s.code() == "vat.control").unwrap();
        engine::testing::run_closing_step(ctx, step.as_ref(), &org, period)
    })
}

fn has(out: &StepOutcome, code: &str) -> bool {
    out.diagnostics.iter().any(|d| d.code() == code)
}

fn line_vat(decl: &Value, code: &str) -> (Amount, Amount) {
    let l = decl["lines"]
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["code"] == code)
        .unwrap_or_else(|| panic!("line {code}"));
    (amt(&l["base"]), amt(&l["vat"]))
}

/// Purchase 10 × 120 (1200, VAT 200) on 03.03 and its registered incoming ПН №77 (10 × 100 net).
fn purchase_with_invoice(w: &mut World) -> (Id, Value) {
    let receipt = w.buy("2026-03-03", &[(w.sugar, "10", "120")]);
    let mut doc = w.t.doc_json(
        "vat.incoming_tax_invoice",
        w.org,
        "2026-03-04",
        json!({"counterparty": w.supplier, "contract": w.purchase, "supplierNumber": "77",
               "supplierDate": "2026-03-04", "registrationDate": "2026-03-04"}),
        json!({"goods": [{"item": w.sugar, "qty": "10", "price": "100"}]}),
    );
    doc["basedOn"] = json!(receipt);
    (receipt, w.t.save_doc(doc, true))
}

fn adjustment(
    w: &mut World,
    on: &str,
    invoice: &Value,
    kind: &str,
    number: &str,
    qty: &str,
) -> Value {
    w.t.doc_json(
        "vat.incoming_tax_adjustment",
        w.org,
        on,
        json!({"taxInvoice": invoice["id"], "kind": kind, "reason": "RETURN",
               "supplierNumber": number, "supplierDate": on}),
        json!({"goods": [{"item": w.sugar, "qty": qty, "price": "100"}]}),
    )
}

#[test]
fn return_to_supplier_reduces_the_tax_credit_on_registration() {
    let mut w = World::on("2026-04-10");
    let (receipt, invoice) = purchase_with_invoice(&mut w);
    // 644: +200 (purchase) − 200 (ПН) = 0; 641: +200 (credit)
    assert_eq!(w.net("644", "2026-03-04"), Amount::ZERO);
    // Return of 2 × 120 = 240 (VAT 40): Dt 631 Ct 644 → 644 has a credit balance of 40.
    w.return_to_supplier("2026-03-10", receipt, &[(w.sugar, "2", "120")]);
    assert_eq!(w.net("644", "2026-03-10"), amount("-40"));
    // The control: registered credit 1200 above the first event 1200 − 240 = 960.
    let out = run_step(&mut w, "2026-03");
    let d = out
        .diagnostics
        .iter()
        .find(|d| d.code() == "vat.credit_adjustment_expected")
        .unwrap_or_else(|| panic!("{:?}", out.diagnostics));
    assert_eq!(d.severity(), Severity::Warning);
    assert!(
        d.message.ends_with(
            "зареєстровано вхідних ПН і РК на 1\u{a0}200,00\u{a0}грн, а перша подія закупівель — 960,00\u{a0}грн"
        ),
        "{}",
        d.message
    );
    // The cause, then the action of the case (the action of the catalogue is `fix`).
    assert!(
        d.cause.as_deref().is_some_and(|c| c.starts_with(
            "Після повернення товарів постачальнику, зниження ним ціни або повернення авансу податковий кредит зменшується на 240,00\u{a0}грн (з ПДВ): у декларації — рядком 15 у місяці повернення чи зниження ціни, навіть без РК (пп. «б» пп. 192.1.1 ПКУ); РК постачальника потрібен для обліку на рахунку 641. "
        )),
        "{:?}",
        d.cause
    );
    assert!(!has(&out, "vat.credit_at_risk"));

    // The supplier's РК №5 of 10.03, registered by us in ЄРПН on 12.03: «на підставі» the ПН.
    let draft = w.t.ok(
        "doc.new",
        json!({"type": "vat.incoming_tax_adjustment", "org": w.org, "basedOn": invoice["id"]}),
    );
    assert_eq!(draft["header"]["taxInvoice"], invoice["id"]);
    assert_eq!(draft["header"]["counterparty"], json!(w.supplier));
    assert_eq!(draft["header"]["contract"], json!(w.purchase));
    assert_eq!(draft["header"]["kind"], "DECREASE");
    assert_eq!(draft["totals"]["total"], "1200.00");
    let mut rk = draft;
    rk["date"] = json!("2026-03-12");
    rk["header"]["supplierNumber"] = json!("5");
    rk["header"]["supplierDate"] = json!("2026-03-10");
    rk["header"]["registrationDate"] = json!("2026-03-12");
    rk["header"]["reason"] = json!("RETURN");
    rk["tables"]["goods"][0]["qty"] = json!("2"); // 2 × 100 = 200 + 40
    let rk = w.t.save_doc(rk, true);
    assert_eq!(rk["number"], "ВРК-000001");
    assert_eq!(rk["totals"]["vat"], "40.00");
    assert_eq!(
        triples(&w.t, id(&rk["id"])),
        vec![("644".to_string(), "641".to_string(), amount("40"))]
    );
    // 644: −40 + 40 = 0; 641: +200 − 40 = 160 (credit)
    assert_eq!(w.net("644", "2026-03-31"), Amount::ZERO);
    assert_eq!(w.net("641", "2026-03-31"), amount("160"));
    let out = run_step(&mut w, "2026-03");
    assert!(!has(&out, "vat.credit_adjustment_expected"));
    assert!(!has(&out, "vat.credit_at_risk"));

    // The declaration: 10.1 = 1000 / 200, line 14 = −200 / −40, line 17 = 200 − 40 = 160.
    let d = w.t.ok(
        "vat.declaration.get",
        json!({"org": w.org, "period": "2026-03"}),
    );
    assert_eq!(line_vat(&d, "10.1"), (amount("1000"), amount("200")));
    assert_eq!(line_vat(&d, "14"), (amount("-200"), amount("-40")));
    assert_eq!(line_vat(&d, "17").1, amount("160"));
    assert_eq!(d["credit"], "160.00");
    assert!(
        d["xml"]
            .as_str()
            .unwrap()
            .contains("<R140G4>-40.00</R140G4>")
    );
    // ΣНакл: registered incoming 200 − 40 = 160
    let sea = w.t.ok(
        "vat.registrationLimit.get",
        json!({"org": w.org, "date": "2026-03-31"}),
    );
    assert_eq!(sea["components"]["incoming"], "160.00");
    assert_eq!(
        w.t.ok(
            "vat.registrationLimit.get",
            json!({"org": w.org, "date": "2026-03-11"})
        )["components"]["incoming"],
        "200.00"
    );
    // The register of received documents shows the decrease with a minus.
    let rep = w.t.report(
        "vat.register_in",
        json!({"org": w.org, "from": "2026-03-01", "to": "2026-03-31"}),
    );
    assert_eq!(rep.rows.len(), 2);
    assert_eq!(rep.rows[0].cells["kind"], "ПН");
    assert_eq!(rep.rows[1].cells["kind"], "РК (зменшення)");
    assert_eq!(rep.rows[1].cells["supplierNumber"], "5");
    assert_eq!(rep.rows[1].amount_of("total"), amount("-240"));
    // 1200 − 240 = 960; VAT 200 − 40 = 160
    assert_eq!(rep.total("total"), amount("960"));
    assert_eq!(rep.total("vat"), amount("160"));
}

#[test]
fn incoming_adjustment_is_checked_against_the_first_event() {
    let mut w = World::on("2026-04-10");
    let (receipt, invoice) = purchase_with_invoice(&mut w);
    // Without a return the first event is still 1200: no decrease is possible.
    let doc = adjustment(&mut w, "2026-03-08", &invoice, "DECREASE", "4", "1");
    let err = w.t.err("doc.save", json!({"doc": doc, "post": true}));
    assert_eq!(err.code, 1001);
    assert_eq!(err.data["messages"][0]["field"], "goods");
    assert!(
        err.message.starts_with(
            "Сума зменшення 120,00\u{a0}грн перевищує зменшення першої події за договором"
        ),
        "{}",
        err.message
    );
    assert!(
        err.message.contains(
            "зареєстровано ПН і РК на 1\u{a0}200,00\u{a0}грн, перша подія на 08.03.2026 — 1\u{a0}200,00\u{a0}грн, тож зменшити можна не більше ніж на 0,00\u{a0}грн"
        ),
        "{}",
        err.message
    );
    // After the return of 240 a decrease of 240 fits, 360 does not.
    w.return_to_supplier("2026-03-10", receipt, &[(w.sugar, "2", "120")]);
    let doc = adjustment(&mut w, "2026-03-12", &invoice, "DECREASE", "5", "3");
    let err = w.t.err("doc.save", json!({"doc": doc, "post": true}));
    assert!(
        err.message
            .contains("тож зменшити можна не більше ніж на 240,00\u{a0}грн"),
        "{}",
        err.message
    );
    // Above the open amount of the invoice (1200): the invoice check comes first.
    let doc = adjustment(&mut w, "2026-03-12", &invoice, "DECREASE", "5", "11");
    let err = w.t.err("doc.save", json!({"doc": doc, "post": true}));
    assert!(
        err.message.contains(
            "Сума зменшення 1\u{a0}320,00\u{a0}грн перевищує залишок податкової накладної № 77 (1\u{a0}200,00\u{a0}грн)"
        ),
        "{}",
        err.message
    );
    let ok = adjustment(&mut w, "2026-03-12", &invoice, "DECREASE", "5", "2");
    let ok = w.t.save_doc(ok, true);
    assert_eq!(ok["status"], "POSTED");
    // The same supplier number and date again.
    let dup = adjustment(&mut w, "2026-03-12", &invoice, "DECREASE", "5", "1");
    let err = w.t.err("doc.save", json!({"doc": dup, "post": true}));
    assert!(
        err.message.contains(
            "РК № 5 від 12.03.2026 цього постачальника вже зареєстровано документом ВРК-000001"
        ),
        "{}",
        err.message
    );
    // An increase needs more first event: 960 + 120 > 960 …
    let inc = adjustment(&mut w, "2026-03-20", &invoice, "INCREASE", "6", "1");
    let err =
        w.t.err("doc.save", json!({"doc": inc.clone(), "post": true}));
    assert!(
        err.message
            .contains("після збільшення (1\u{a0}080,00\u{a0}грн) перевищить першу подію за даними обліку на 20.03.2026 (960,00\u{a0}грн)"),
        "{}",
        err.message
    );
    // … a payment of 1080 raises the cover to max(960, 1080) = 1080 → the increase fits
    w.pay_supplier("2026-03-15", "1080");
    let inc = w.t.save_doc(inc, true);
    assert_eq!(
        triples(&w.t, id(&inc["id"])),
        vec![("641".to_string(), "644".to_string(), amount("20"))]
    );
    // 641: 200 − 40 + 20 = 180
    assert_eq!(w.net("641", "2026-03-31"), amount("180"));
}

#[test]
fn incoming_adjustment_validation() {
    let mut w = World::on("2026-04-10");
    let (receipt, invoice) = purchase_with_invoice(&mut w);
    w.return_to_supplier("2026-03-10", receipt, &[(w.sugar, "1", "120")]);
    let field = |w: &mut World, doc: Value| -> String {
        let err = w.t.err("doc.save", json!({"doc": doc, "post": true}));
        assert_eq!(err.code, 1001, "{}", err.message);
        err.data["messages"][0]["field"]
            .as_str()
            .unwrap()
            .to_string()
    };
    // The РК is dated before the ПН it adjusts.
    let mut doc = adjustment(&mut w, "2026-03-12", &invoice, "DECREASE", "9", "1");
    doc["header"]["supplierDate"] = json!("2026-03-02");
    assert_eq!(field(&mut w, doc), "supplierDate");
    // Registered after the document date.
    let mut doc = adjustment(&mut w, "2026-03-12", &invoice, "DECREASE", "9", "1");
    doc["header"]["registrationDate"] = json!("2026-03-13");
    assert_eq!(field(&mut w, doc), "registrationDate");
    // Another supplier (the contract of the ПН is filled in and does not match either).
    let other = common::vat_payer(&mut w.t, "ТОВ «Інший»", "40000303", "400003030003");
    let mut doc = adjustment(&mut w, "2026-03-12", &invoice, "DECREASE", "9", "1");
    doc["header"]["counterparty"] = json!(other);
    doc["header"]["contract"] = Value::Null;
    let err = w.t.err("doc.save", json!({"doc": doc, "post": true}));
    let fields: Vec<&str> = err.data["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["field"].as_str().unwrap())
        .collect();
    assert_eq!(fields, vec!["taxInvoice", "contract"], "{}", err.message);
    assert!(
        err.message.contains("отримано від іншого постачальника"),
        "{}",
        err.message
    );
    // Not an incoming tax invoice.
    let sale_invoice = w.invoice("2026-03-05", &[(w.sugar, "1", "100")]);
    let doc = adjustment(&mut w, "2026-03-12", &sale_invoice, "DECREASE", "9", "1");
    assert_eq!(field(&mut w, doc), "taxInvoice");
}

#[test]
fn draft_based_on_a_supplier_return_takes_its_invoice_and_amounts() {
    let mut w = World::on("2026-04-10");
    let (receipt, invoice) = purchase_with_invoice(&mut w);
    let ret = w.return_to_supplier("2026-03-10", receipt, &[(w.sugar, "2", "120")]);
    let org = w.org;
    let draft = w.t.write(|ctx| {
        let src = ctx.document(&ret)?;
        let mut doc = Document::new("vat.incoming_tax_adjustment", org, src.date);
        // The «на підставі» factory from a return to the supplier (the test type has no capability,
        // so its base document is read directly through the core view).
        let read = ctx.read();
        let basis = <ByCap<SupplyReturnSupplierDeal> as Basis>::read(&read, &src)?;
        <IncomingTaxAdjustment as FromBasis<ByCap<SupplyReturnSupplierDeal>>>::from_basis(
            &basis,
            &Taken::default(),
            &read,
            &mut doc,
        )?;
        Ok(doc)
    });
    assert_eq!(
        draft.header.get_id("taxInvoice").unwrap(),
        Some(id(&invoice["id"]))
    );
    assert_eq!(draft.header.get_str("kind").unwrap(), "DECREASE");
    assert_eq!(draft.header.get_str("reason").unwrap(), "RETURN");
    assert_eq!(draft.header.get_id("sourceDocument").unwrap(), Some(ret));
    assert_eq!(
        draft.header.get_id("counterparty").unwrap(),
        Some(w.supplier)
    );
    // 2 × 120 = 240 with VAT 40 → net 200
    let rows = draft.rows("goods");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].get_amount("amount").unwrap(), amount("200"));
    assert_eq!(rows[0].get_amount("vat").unwrap(), amount("40"));
    assert_eq!(rows[0].get_id("item").unwrap(), Some(w.sugar));
}

#[test]
fn imports_and_non_payers_give_no_credit_at_risk() {
    let mut w = World::on("2026-04-10");
    // Import from a non-resident: no VAT in the event (the credit comes from the customs
    // declaration), and a purchase from a resident that is not a VAT payer.
    let nonresident = w.t.catalog(
        "counterparty",
        "Saigon Coffee Co.",
        json!({"kind": "NONRESIDENT"}),
    );
    let import =
        w.t.contract(w.org, engine::typed::Ref::new(nonresident), "PURCHASE");
    w.t.post_doc(
        "test_purchase",
        w.org,
        "2026-03-05",
        json!({"counterparty": nonresident, "contract": import}),
        json!({"goods": [{"item": w.coffee, "qty": "100", "price": "500", "vatRate": "NON_PAYER"}]}),
    );
    let fop = w.t.catalog(
        "counterparty",
        "ФОП Петренко",
        json!({"kind": "FOP", "edrpou": "3012345678"}),
    );
    let fop_contract =
        w.t.contract(w.org, engine::typed::Ref::new(fop), "PURCHASE");
    w.t.post_doc(
        "test_purchase",
        w.org,
        "2026-03-06",
        json!({"counterparty": fop, "contract": fop_contract}),
        json!({"goods": [{"item": w.sugar, "qty": "1", "price": "120"}]}),
    );
    // A purchase from a VAT payer without its ПН is at risk.
    w.buy("2026-03-07", &[(w.sugar, "1", "120")]);
    let out = run_step(&mut w, "2026-03");
    let risks: Vec<&Diagnostic> = out
        .diagnostics
        .iter()
        .filter(|d| d.code() == "vat.credit_at_risk")
        .collect();
    assert_eq!(risks.len(), 1, "{:?}", out.diagnostics);
    // The supplier's name keeps its own quotes, no second pair of «».
    assert!(
        risks[0]
            .message
            .contains("за ТОВ «Постачальник», договір №"),
        "{}",
        risks[0].message
    );
    assert!(
        risks[0]
            .message
            .contains("перша подія закупівель 120,00\u{a0}грн")
    );
    // The import alone: the step is not even active for purchases without VAT.
    let mut w = World::on("2026-04-10");
    let nonresident = w.t.catalog(
        "counterparty",
        "Saigon Coffee Co.",
        json!({"kind": "NONRESIDENT"}),
    );
    w.t.post_doc(
        "test_purchase",
        w.org,
        "2026-03-05",
        json!({"counterparty": nonresident}),
        json!({"goods": [{"item": w.coffee, "qty": "100", "price": "500", "vatRate": "NON_PAYER"}]}),
    );
    let out = run_step(&mut w, "2026-03");
    assert!(!has(&out, "vat.credit_at_risk"), "{:?}", out.diagnostics);
}
