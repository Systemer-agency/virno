//! `vat.declaration.get` (lines of наказ № 21 у ред. наказу № 400, carry-over of the negative value,
//! the view of the lines) and `vat.registrationLimit.get`.

use crate::common;

use common::{World, amt};
use engine::prelude::*;
use engine::testing::amount;
use pretty_assertions::assert_eq;

fn line<'a>(decl: &'a Value, code: &str) -> &'a Value {
    decl["lines"]
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["code"] == code)
        .unwrap_or_else(|| panic!("line {code}"))
}

fn base_vat(decl: &Value, code: &str) -> (Amount, Amount) {
    let l = line(decl, code);
    (amt(&l["base"]), amt(&l["vat"]))
}

/// Posts a tax invoice with one row `(item, qty, net price, rate)`.
fn invoice(w: &mut World, on: &str, item: Id, qty: &str, price: &str, rate: &str) -> Value {
    let doc = w.t.doc_json(
        "vat.tax_invoice",
        w.org,
        on,
        json!({"counterparty": w.buyer, "contract": w.sale}),
        json!({"goods": [{"item": item, "qty": qty, "price": price, "vatRate": rate}]}),
    );
    w.t.save_doc(doc, true)
}

fn adjustment(w: &mut World, on: &str, ti: &Value, kind: &str, qty: &str, price: &str) -> Value {
    let doc = w.t.doc_json(
        "vat.tax_adjustment",
        w.org,
        on,
        json!({"taxInvoice": ti["id"], "kind": kind, "reason": "PRICE"}),
        json!({"goods": [{"item": w.sugar, "qty": qty, "price": price}]}),
    );
    w.t.save_doc(doc, true)
}

fn incoming(w: &mut World, on: &str, number: &str, qty: &str, price: &str) -> Value {
    let doc = w.t.doc_json(
        "vat.incoming_tax_invoice",
        w.org,
        on,
        json!({"counterparty": w.supplier, "contract": w.purchase,
               "supplierNumber": number, "supplierDate": on, "registrationDate": on}),
        json!({"goods": [{"item": w.sugar, "qty": qty, "price": price}]}),
    );
    w.t.save_doc(doc, true)
}

fn declaration(w: &mut World, period: &str) -> Value {
    w.t.ok(
        "vat.declaration.get",
        json!({"org": w.org, "period": period}),
    )
}

#[test]
fn declaration_lines_carry_over_and_xml() {
    let mut w = World::on("2026-05-10");
    let (sugar, coffee, service) = (w.sugar, w.coffee, w.service);
    // liabilities of March
    let ti1 = invoice(&mut w, "2026-03-05", sugar, "10", "100", "20"); // 1000 / 200
    invoice(&mut w, "2026-03-06", coffee, "1", "100", "7"); // 100 / 7
    invoice(&mut w, "2026-03-07", sugar, "5", "100", "0_domestic"); // 500 / 0
    invoice(&mut w, "2026-03-08", service, "3", "100", "EXEMPT"); // 300 / —
    adjustment(&mut w, "2026-03-10", &ti1, "INCREASE", "1", "100"); // +100 / +20
    let dec = adjustment(&mut w, "2026-03-12", &ti1, "DECREASE", "2", "100"); // −200 / −40
    // Tax credit of March: purchase 12 × 120 = 1440 (VAT 240) and its registration.
    w.buy("2026-03-03", &[(w.sugar, "12", "120")]);
    incoming(&mut w, "2026-03-04", "77", "12", "100"); // 1200 / 240
    // customs VAT 50.00
    w.t.manual(w.org, "2026-03-05", &[("641", "377", "50")]);
    // An adjustment is accepted only to a registered tax invoice (Порядок ведення ЄРПН № 1246):
    // ПН-1 (VAT 200) is registered within ΣНакл 240 + 50 = 290.
    assert_eq!(w.submit(&ti1, "2026-03-13")["status"], "REGISTERED");
    assert_eq!(w.submit(&dec, "2026-03-13")["status"], "AWAITING_BUYER");

    let d = declaration(&mut w, "2026-03");
    assert_eq!(d["period"], "2026-03");
    assert_eq!(base_vat(&d, "1.1"), (amount("1000"), amount("200")));
    assert_eq!(base_vat(&d, "1.2"), (amount("100"), amount("7")));
    assert_eq!(base_vat(&d, "1.3"), (Amount::ZERO, Amount::ZERO));
    // The zero rate of a domestic supply → line 3 (код 902), exempt → line 5.
    assert_eq!(base_vat(&d, "2.1"), (Amount::ZERO, Amount::ZERO));
    assert_eq!(base_vat(&d, "3"), (amount("500"), Amount::ZERO));
    assert_eq!(base_vat(&d, "5"), (amount("300"), Amount::ZERO));
    // The decrease waits for the buyer: only the increase is in line 7.1.
    assert_eq!(base_vat(&d, "7.1"), (amount("100"), amount("20")));
    // 200 + 7 + 20 = 227
    assert_eq!(base_vat(&d, "9").1, amount("227"));
    assert_eq!(base_vat(&d, "10.1"), (amount("1200"), amount("240")));
    assert_eq!(base_vat(&d, "11.1").1, amount("50"));
    // 240 + 50 = 290
    assert_eq!(base_vat(&d, "17").1, amount("290"));
    // 227 − 290 = −63 → negative value carried forward
    assert_eq!(base_vat(&d, "18").1, Amount::ZERO);
    assert_eq!(base_vat(&d, "19").1, amount("63"));
    // The amount of п. 200¹.3 on the filing day (20.04): ΣНаклОтр 240 + ΣМитн 50 − ΣНаклВид (ПН-1
    // registered: 200) − ΣПеревищ (the March liabilities declared without registered ПН: 7 + 20
    // = 27) = 63 ≥ 63 — all of line 19 is within it (line 20, 20.3); line 21 = 19.1 + 20.3.
    assert_eq!(
        base_vat(&d, "19.1"),
        (amount("63"), Amount::ZERO),
        "{:#}",
        line(&d, "19.1")
    );
    assert_eq!(base_vat(&d, "20.3").1, amount("63"));
    assert_eq!(base_vat(&d, "21").1, amount("63"));
    assert_eq!(d["annexes"], json!(["D1", "D2", "D4"]));
    assert_eq!(d["payable"], "0.00");
    assert_eq!(d["refundable"], "63.00");
    assert_eq!(d["liabilities"], "227.00");
    assert_eq!(d["credit"], "290.00");
    let notes = d["notes"].as_array().unwrap();
    // Registered in time, the decrease belongs to the return of March.
    assert_eq!(notes[0]["code"], "vat.decrease_not_registered");
    assert_eq!(
        notes[0]["message"],
        "Розрахунок коригування РК-000002 від 12.03.2026 не зареєстровано покупцем: зменшення податкових зобов'язань не включено до декларації. Якщо його зареєструють до 31.03.2026 (граничний строк), воно належить до декларації за березень 2026: подайте декларацію після реєстрації або виправте її уточнюючим розрахунком (п. 50.1 ПКУ)"
    );
    let xml = d["xml"].as_str().unwrap();
    assert!(xml.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?>"));
    assert!(xml.contains("не для подання до ДПС"));
    assert!(xml.contains("<HZM>3</HZM>"));
    assert!(xml.contains("<HZY>2026</HZY>"));
    assert!(xml.contains("<HNAME>ТОВ «Приклад»</HNAME>"));
    assert!(xml.contains("<R011G3>1000.00</R011G3>"));
    assert!(xml.contains("<R011G4>200.00</R011G4>"));
    assert!(xml.contains("<R190G4>63.00</R190G4>"));
    assert!(!xml.contains("R250G4"), "zero lines are omitted");

    // Once the buyer registers the decrease it enters line 7.1: 20 − 40 = −20.
    w.t.ok(
        "vat.erpn.registerByBuyer",
        json!({"id": dec["id"], "date": "2026-03-20"}),
    );
    let d = declaration(&mut w, "2026-03");
    assert_eq!(base_vat(&d, "7.1"), (amount("-100"), amount("-20")));
    // 200 + 7 − 20 = 187; 187 − 290 = −103
    assert_eq!(base_vat(&d, "9").1, amount("187"));
    assert_eq!(d["refundable"], "103.00");
    // The unregistered tax invoices are listed first (Д1 т. 1.1), the carry-forward last.
    let notes = d["notes"].as_array().unwrap();
    assert!(
        notes
            .last()
            .and_then(|n| n["message"].as_str())
            .unwrap()
            .contains("переноситься до складу податкового кредиту наступного періоду"),
        "{notes:#?}"
    );

    // April: 1000 / 200 of liabilities, the 103 carried in (line 16.1) → 97 payable
    invoice(&mut w, "2026-04-02", sugar, "10", "100", "20");
    let d = declaration(&mut w, "2026-04");
    assert_eq!(base_vat(&d, "16.1").1, amount("103"));
    assert_eq!(base_vat(&d, "16").1, amount("103"));
    assert_eq!(base_vat(&d, "9").1, amount("200"));
    assert_eq!(base_vat(&d, "17").1, amount("103"));
    assert_eq!(base_vat(&d, "18").1, amount("97"));
    assert_eq!(d["carriedIn"], "103.00");
    assert_eq!(d["payable"], "97.00");
    assert_eq!(d["refundable"], "0.00");
    assert!(
        d["xml"]
            .as_str()
            .unwrap()
            .contains("<R180G4>97.00</R180G4>")
    );
    // May: nothing happens and nothing is carried
    let d = declaration(&mut w, "2026-05");
    assert_eq!(d["carriedIn"], "0.00");
    assert_eq!(d["payable"], "0.00");
    assert_eq!(base_vat(&d, "9").1, Amount::ZERO);
}

#[test]
fn declaration_of_an_organization_without_vat_data_is_empty() {
    let mut w = World::new();
    let d = declaration(&mut w, "2026-03");
    assert_eq!(d["payable"], "0.00");
    assert_eq!(d["refundable"], "0.00");
    assert_eq!(
        d["lines"].as_array().unwrap().len(),
        mod_vat::vat_return::queries::declaration::LINES.len()
    );
    assert_eq!(d["annexes"], json!([]));
    assert_eq!(d["notes"], json!([]));
    let err = w.t.err(
        "vat.declaration.get",
        json!({"org": Id::new(), "period": "2026-03"}),
    );
    assert_eq!(err.code, 1004);
}

#[test]
fn sea_balance_components() {
    let mut w = World::on("2026-04-30");
    let current =
        w.t.bank_account(w.org, "Поточний", "UAH", json!({"kind": "CURRENT"}));
    let sea =
        w.t.bank_account(w.org, "СЕА ПДВ", "UAH", json!({"kind": "VAT"}));
    // incoming: 12 × 100 + 20% → VAT 240, registered in the ERPN on 04.03
    w.buy("2026-03-03", &[(w.sugar, "12", "120")]);
    let mut doc = w.t.doc_json(
        "vat.incoming_tax_invoice",
        w.org,
        "2026-03-06",
        json!({"counterparty": w.supplier, "contract": w.purchase, "supplierNumber": "5",
               "supplierDate": "2026-03-03", "registrationDate": "2026-03-04"}),
        json!({"goods": [{"item": w.sugar, "qty": "12", "price": "100"}]}),
    );
    doc["comment"] = json!("");
    w.t.save_doc(doc, true);
    // customs 50.00
    w.t.manual(w.org, "2026-03-05", &[("641", "377", "50")]);
    // Top-up of the СЕА account from the current account: 1000.00; a transfer between two
    // current-type entries and a payment from the СЕА account do not count.
    let mut op = w.t.doc_json(
        "manual_operation",
        w.org,
        "2026-03-07",
        json!({}),
        // The current account gets the money first (the core register `cash` is controlled);
        // debiting the current account is no СЕА top-up.
        json!({"entries": [
            {"dr": "311", "drSub1": current, "cr": "401", "amount": "1000"},
            {"dr": "311", "drSub1": sea, "cr": "311", "crSub1": current, "amount": "1000"},
            {"dr": "641", "cr": "311", "crSub1": sea, "amount": "300"}
        ]}),
    );
    op["comment"] = json!("Поповнення СЕА і сплата ПДВ");
    w.t.save_doc(op, true);
    // outgoing: invoice VAT 200 registered 10.03, increase 20 registered 11.03, decrease 40
    // registered by the buyer 14.03
    let ti = w.invoice("2026-03-08", &[(w.sugar, "10", "100")]);
    w.submit(&ti, "2026-03-10");
    let inc = adjustment(&mut w, "2026-03-09", &ti, "INCREASE", "1", "100");
    w.submit(&inc, "2026-03-11");
    let dec = adjustment(&mut w, "2026-03-09", &ti, "DECREASE", "2", "100");
    w.submit(&dec, "2026-03-12");
    w.t.ok(
        "vat.erpn.registerByBuyer",
        json!({"id": dec["id"], "date": "2026-03-14"}),
    );

    let at = |w: &mut World, date: &str| {
        w.t.ok(
            "vat.registrationLimit.get",
            json!({"org": w.org, "date": date}),
        )
    };
    // 03.03: nothing yet
    assert_eq!(
        at(&mut w, "2026-03-03"),
        json!({"balance": "0.00", "components": {"opening": "0.00", "incoming": "0.00", "customs": "0.00", "topups": "0.00", "overdraft": "0.00", "outgoing": "0.00", "refund": "0.00", "excess": "0.00"}})
    );
    // 05.03: 240 + 50 = 290
    assert_eq!(at(&mut w, "2026-03-05")["balance"], "290.00");
    // 10.03: 290 + 1000 − 200 = 1090
    assert_eq!(at(&mut w, "2026-03-10")["balance"], "1090.00");
    // 31.03: 240 + 50 + 1000 − (200 + 20 − 40) = 1110
    let r = at(&mut w, "2026-03-31");
    assert_eq!(
        r,
        json!({"balance": "1110.00", "components": {"opening": "0.00", "incoming": "240.00", "customs": "50.00", "topups": "1000.00", "overdraft": "0.00", "outgoing": "180.00", "refund": "0.00", "excess": "0.00"}})
    );
    let err = w.t.err(
        "vat.registrationLimit.get",
        json!({"org": Id::new(), "date": "2026-03-31"}),
    );
    assert_eq!(err.code, 1004);
}

/// A decreasing adjustment that the buyer registers in the next month but in time (sent 21.03, 18
/// days: through 08.04) reduces the liabilities in the return of the month it is drawn up in, not
/// April's; the entry Дт 641 Кт 643 is still dated with the registration.
#[test]
fn decrease_registered_in_time_next_month_reduces_the_month_of_the_adjustment() {
    let mut w = World::on("2026-05-10");
    let sugar = w.sugar;
    // The ПН and РК keyed in by hand book nothing; the accountant books their events: the shipment
    // Дт 702 Кт 641 (10 × 100,00 × 20 % = 200,00) and the price reduction (2 × 100,00 × 20 % =
    // 40,00), whose VAT waits on Дт 643 Кт 702 until the buyer registers the РК (пп. 192.1.1 ПКУ,
    // the last paragraph).
    w.shipment_vat("2026-03-05", "200");
    let (buyer, sale) = (w.buyer, w.sale);
    w.manual(
        "2026-03-20",
        "ПДВ зменшення ціни ТОВ «Покупець»",
        json!([{"dr": "643", "drSub1": buyer, "drSub2": sale, "cr": "702", "amount": "40"}]),
    );
    let ti = invoice(&mut w, "2026-03-05", sugar, "10", "100", "20"); // 1000 / 200
    let dec = adjustment(&mut w, "2026-03-20", &ti, "DECREASE", "2", "100"); // −200 / −40
    // The adjustment is accepted only to a registered tax invoice.
    w.fund_sea("2026-03-05", "200");
    assert_eq!(w.submit(&ti, "2026-03-06")["status"], "REGISTERED");
    assert_eq!(w.submit(&dec, "2026-03-21")["status"], "AWAITING_BUYER");
    // March is closed; the buyer registers the РК only on 03.04
    w.t.ok(
        "period.lock.set",
        json!({"org": w.org, "date": "2026-03-31"}),
    );
    let err = w.t.err(
        "vat.erpn.registerByBuyer",
        json!({"id": dec["id"], "date": "2026-03-28"}),
    );
    assert_eq!(err.code, 1002, "{}", err.message);
    assert!(err.message.starts_with("Період закрито"), "{}", err.message);
    let r = w.t.ok(
        "vat.erpn.registerByBuyer",
        json!({"id": dec["id"], "date": "2026-04-03"}),
    );
    assert_eq!(r["registeredAt"], "2026-04-03");
    // GL: 641 keeps the liability 200 through March, 200 − 40 = 160 from 03.04; 643 holds the
    // 40 of the price reduction until then, 40 − 40 = 0 after the registration (Дт 641 Кт 643)
    assert_eq!(w.net("641", "2026-03-31"), amount("-200"));
    assert_eq!(w.net("641", "2026-04-03"), amount("-160"));
    assert_eq!(w.net("643", "2026-03-31"), amount("40"));
    assert_eq!(w.net("643", "2026-04-30"), Amount::ZERO);
    // March: the decrease is included (registered 03.04 ≤ 08.04), and the entry stays in April.
    let d = declaration(&mut w, "2026-03");
    assert_eq!(base_vat(&d, "7.1"), (amount("-200"), amount("-40")));
    assert_eq!(d["liabilities"], "160.00");
    assert_eq!(d["payable"], "160.00");
    // April: line 7.1 is empty, because the decrease is in March.
    let d = declaration(&mut w, "2026-04");
    assert_eq!(base_vat(&d, "7.1"), (Amount::ZERO, Amount::ZERO));
    assert_eq!(d["liabilities"], "0.00");
    assert_eq!(d["refundable"], "0.00");
}

/// Line 10.4 finds the supplier of another module's purchase by the role of its field
/// (`party(…, settles)`), not by any other party of the document. The double `test_supplier_act`
/// has its supplier, the deal party, in `counterparty` (the view `DealView` of `Cap::Supply` reads
/// the deal party from it, and `App::build` requires the type to declare it so: a supplier in
/// another field with a blank `counterparty` beside it does not build, `engine`
/// `platform::declare::cap_view`, `the_deal_party_of_the_view_is_the_deal_party_of_the_type`) and
/// an additional party, a carrier, in `carrier`: the nonresident for the purchase from the ФОП and
/// the ФОП for the purchase from the nonresident, so a reader that took another party would swap
/// them. A purchase from a ФОП who is not a VAT payer goes to line 10.4; a purchase from a
/// nonresident does not (imported goods go to line 11, its services to the tax invoice of type 14).
///
/// Порядок № 21, розд. V п. 4 пп. 1 («до розділу II … включаються обсяги придбання … без податку на
/// додану вартість (рядок 10.4) товарів/послуг … на митній території України»); п. 201.1 ПКУ (a
/// non-payer draws up no tax invoice, so the source is the purchase itself).
///
/// By hand: 12 000,00 from the ФОП (no VAT, the debt Кт 631 12 000,00) goes to line 10.4, column A
/// 12 000; the nonresident's 7 000,00 is not in 10.4; no tax: line 17 = 0.
#[test]
fn line_10_4_finds_the_supplier_of_a_purchase_by_the_role_of_its_field() {
    use engine::testing::FnDocument;
    let t = crate::common::app_with("2026-03-31", |app| {
        app.document(FnDocument::new(
            DocumentTypeMeta::new(
                "test_supplier_act",
                "Акт постачальника (тест)",
                "Акти",
                "test",
            )
            .capability(Cap::Supply(engine::settlements::Side::Supplier))
            .field(
                FieldMeta::reference("counterparty", "Постачальник", "counterparty")
                    .party(engine::meta::PartyMeta::default().settles())
                    .required(),
            )
            .field(
                FieldMeta::reference("carrier", "Перевізник", "counterparty")
                    .party(engine::meta::PartyMeta::default().extra()),
            )
            .field(FieldMeta::reference("contract", "Договір", "contract"))
            .field(FieldMeta::amount("amount", "Сума")),
            |_ctx, doc| {
                let cp = doc.header.req_id("counterparty", "Постачальник")?;
                let contract = doc.header.get_id("contract")?;
                let sum = doc.header.get_amount("amount")?;
                let subs = [
                    cp.to_string(),
                    contract.map(|c| c.to_string()).unwrap_or_default(),
                ];
                let mut set = MovementSet::new();
                set.entry(GlEntry::new("92", "631", sum).cr_subs(subs));
                set.movement(
                    RegMovement::receipt("settlements")
                        .dim("counterparty", cp)
                        .dim_opt("contract", contract)
                        .dim("side", "SUPPLIER")
                        .amount("amount", sum)
                        .amount("curAmount", sum)
                        .amount("vatAmount", Amount::ZERO),
                );
                Ok(set)
            },
        ));
    });
    let mut w = World::with_app(t);
    let fop = w.t.catalog(
        "counterparty",
        "ФОП Коваль Ірина Петрівна",
        json!({"kind": "FOP", "edrpou": "3100000015", "vatPayer": false}),
    );
    let fop_contract =
        w.t.contract(w.org, engine::typed::Ref::new(fop), "PURCHASE");
    let foreign = w.t.catalog(
        "counterparty",
        "Acme Software GmbH",
        json!({"kind": "NONRESIDENT", "edrpou": "DE811000000", "country": "DE"}),
    );
    let foreign_contract =
        w.t.contract(w.org, engine::typed::Ref::new(foreign), "PURCHASE");
    w.t.post_doc(
        "test_supplier_act",
        w.org,
        "2026-03-10",
        json!({"counterparty": fop, "carrier": foreign, "contract": fop_contract, "amount": "12000"}),
        json!({}),
    );
    w.t.post_doc(
        "test_supplier_act",
        w.org,
        "2026-03-12",
        json!({"counterparty": foreign, "carrier": fop, "contract": foreign_contract, "amount": "7000"}),
        json!({}),
    );
    let d = declaration(&mut w, "2026-03");
    assert_eq!(base_vat(&d, "10.4"), (amount("12000"), Amount::ZERO));
    assert_eq!(base_vat(&d, "17"), (Amount::ZERO, Amount::ZERO));
}
