//! Golden tests of the VAT module's side of the VAT legal audit: export, minimum base (with the
//! trade module's event), conditional supply, the penalty for a zero-rate invoice, ΣОвердрафт,
//! services of a nonresident, the term of an incoming decrease. The documents of other modules are
//! the test doubles of `tests/common`, which write the events in the agreed format; the same
//! stories with the real modules are accounting scenarios.

use crate::common;

use common::{World, amt, id, triples};
use engine::prelude::*;
use engine::testing::amount;
use pretty_assertions::assert_eq;

fn line(decl: &Value, code: &str) -> (Amount, Amount) {
    let l = decl["lines"]
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["code"] == code)
        .unwrap_or_else(|| panic!("line {code}"));
    (amt(&l["base"]), amt(&l["vat"]))
}

fn nonresident(w: &mut World, name: &str) -> Id {
    w.t.catalog(
        "counterparty",
        name,
        json!({"kind": "NONRESIDENT", "vatPayer": false}),
    )
}

#[test]
fn g1_export_prepayment_is_no_first_event_invoice_at_customs_rate() {
    let mut w = World::on("2027-02-05");
    let buyer = nonresident(&mut w, "Coffee Export Trading Co.");
    let usd = w.t.currency("USD");
    let contract = w.t.catalog(
        "contract",
        "Контракт E-1",
        json!({"org": w.org, "counterparty": buyer, "kind": "SALE", "currency": usd,
               "vatMode": "EXPORT", "number": "E-1", "date": "2026-12-01"}),
    );
    w.t.set_rate("USD", "2027-01-10", "42.00");
    w.t.set_rate("USD", "2027-01-20", "42.50");
    // 10.01.2027: an advance of 1 000 USD × 42,00 = 42 000,00 (Дт 312 Кт 681). The double writes a
    // payment event at 20 %, which is not a first event.
    w.t.post_doc(
        "test_receipt",
        w.org,
        "2027-01-10",
        json!({"counterparty": buyer, "contract": contract, "amount": "42000"}),
        json!({}),
    );
    let r = w.generate("2027-01");
    assert_eq!(r["created"], json!([]), "{r:#}");
    // 20.01.2027: відвантаження 1 000 USD, МД того ж дня, курс 42,50; дохід за курсом авансу
    // 42 000,00 (П(С)БО 21 п. 5)
    w.t.post_doc(
        "test_export_sale",
        w.org,
        "2027-01-20",
        json!({"counterparty": buyer, "contract": contract, "amountUah": "42000",
               "customsDeclarationNumber": "26UA100026000123A1", "customsDeclarationDate": "2027-01-20"}),
        json!({"goods": [{"item": w.coffee, "qty": "1", "price": "1000"}]}),
    );
    let r = w.generate_posted("2027-01");
    let created = r["created"].as_array().unwrap();
    assert_eq!(created.len(), 1, "{r:#}");
    let ti = &created[0];
    // ПН тип 07, ставка 0 % (код 901), база 1 000 × 42,50 = 42 500,00, ПДВ 0,00
    assert_eq!(ti["header"]["reasonType"], "07");
    assert_eq!(ti["date"], "2027-01-20");
    assert_eq!(ti["tables"]["goods"][0]["vatRate"], "0_export");
    assert_eq!(ti["totals"]["amount"], "42500.00");
    assert_eq!(ti["totals"]["vat"], "0.00");
    assert_eq!(
        ti["header"]["customsDeclarationNumber"],
        "26UA100026000123A1"
    );
    assert!(
        triples(&w.t, id(&ti["id"]))
            .iter()
            .all(|(_, _, a)| a.is_zero())
    );
    // декларація за січень 2027: р. 2.1 = 42 500; р. 1.1 і 9 без змін
    let d = w.t.ok(
        "vat.declaration.get",
        json!({"org": w.org, "period": "2027-01"}),
    );
    assert_eq!(line(&d, "2.1"), (amount("42500"), Amount::ZERO));
    assert_eq!(line(&d, "1.1"), (Amount::ZERO, Amount::ZERO));
    assert_eq!(line(&d, "9").1, Amount::ZERO);
    // The control: the first event of the export contract is covered.
    let c = w.t.report(
        "vat.control",
        json!({"org": w.org, "from": "2027-01-01", "to": "2027-01-31"}),
    );
    let rows = serde_json::to_value(&c.rows).unwrap();
    assert!(
        !rows.to_string().contains("vat.invoices_cover_first_event"),
        "{rows:#}"
    );
}

/// The advance rate is not an option: the base is valued at the NBU rate of the customs
/// declaration.
#[test]
fn g1_the_base_of_an_export_is_at_the_customs_rate() {
    let mut w = World::on("2027-02-05");
    let buyer = nonresident(&mut w, "Coffee Export Trading Co.");
    let usd = w.t.currency("USD");
    let contract = w.t.catalog(
        "contract",
        "Контракт E-2",
        json!({"org": w.org, "counterparty": buyer, "kind": "SALE", "currency": usd, "vatMode": "EXPORT"}),
    );
    w.t.set_rate("USD", "2027-01-01", "42.50");
    w.t.post_doc(
        "test_export_sale",
        w.org,
        "2027-01-20",
        json!({"counterparty": buyer, "contract": contract, "amountUah": "42000"}),
        json!({"goods": [{"item": w.coffee, "qty": "1", "price": "1000"}]}),
    );
    let r = w.generate("2027-01");
    // 1 000 USD × 42,50 = 42 500,00, not the revenue of 42 000,00
    assert_eq!(r["created"][0]["totals"]["amount"], "42500.00");
}

#[test]
fn g3_minimum_base_gives_type_15_invoice() {
    let mut w = World::on("2026-04-10");
    w.t.ok(
        "vat.dataTable.set",
        json!({"org": w.org, "codes": [{"kind": "UKTZED", "code": "1701"}]}),
    );
    // продано 10 кг × 120,00 + ПДВ 24,00 = 1 440,00 з ПДВ
    w.sell("2026-03-10", &[(w.sugar, "10", "144")]);
    // Bought at 150,00: the base difference is 1 500,00 − 1 200,00 = 300,00 (п. 188.1 ПКУ), a
    // `min_base` event of trade with the entry Дт 949 Кт 641 (ПДВ) 60,00 (not offset against an
    // advance).
    let ev = w.t.post_doc(
        "test_special",
        w.org,
        "2026-03-10",
        json!({"counterparty": w.buyer, "contract": w.sale, "event": "MIN_BASE", "base": "300"}),
        json!({"goods": [{"item": w.sugar, "qty": "10", "price": "144"}]}),
    );
    assert_eq!(
        triples(&w.t, ev),
        vec![("949".into(), "641".into(), amount("60"))]
    );
    let r = w.generate_posted("2026-03");
    let created = r["created"].as_array().unwrap();
    assert_eq!(created.len(), 2, "{r:#}");
    let main = created
        .iter()
        .find(|d| d["header"]["reasonType"].is_null())
        .unwrap();
    // ПН-1: база 1 200,00, ПДВ 240,00
    assert_eq!(main["totals"]["amount"], "1200.00");
    assert_eq!(main["totals"]["vat"], "240.00");
    let extra = created
        .iter()
        .find(|d| d["header"]["reasonType"] == "15")
        .unwrap();
    // ПН-2, type 15: base 300,00, VAT 60,00; no entries, because the ПЗ is already on 641 from the
    // event.
    assert_eq!(extra["totals"]["amount"], "300.00");
    assert_eq!(extra["totals"]["vat"], "60.00");
    assert_eq!(triples(&w.t, id(&extra["id"])), vec![]);
    // повторна генерація нічого не дублює
    let again = w.generate("2026-03");
    assert_eq!(again["created"], json!([]), "{again:#}");
    // декларація: р. 1.1 база 1 500,00, ПДВ 300,00
    let d = w.t.ok(
        "vat.declaration.get",
        json!({"org": w.org, "period": "2026-03"}),
    );
    assert_eq!(line(&d, "1.1"), (amount("1500"), amount("300")));
    // 643 не задіяно (авансу немає); 641 (ПДВ): Кт 240 (реалізація) + 60 (мінімальна база) = Кт 300
    assert_eq!(w.net("643", "2026-03-31"), amount("0"));
    assert_eq!(w.net("641", "2026-03-31"), amount("-300"));
}

#[test]
fn d4_conditional_supply_gives_consolidated_type_13() {
    let mut w = World::on("2026-04-10");
    // нестача цукру понад норми 20 кг × 30,00 = 600,00 → ПЗ 120,00 (Дт 947 Кт 641)
    w.t.post_doc(
        "test_special",
        w.org,
        "2026-03-12",
        json!({"event": "CONDITIONAL", "base": "600"}),
        json!({"goods": [{"item": w.sugar, "qty": "20", "price": "36"}]}),
    );
    let r = w.generate_posted("2026-03");
    let created = r["created"].as_array().unwrap();
    assert_eq!(created.len(), 1, "{r:#}");
    let ti = &created[0];
    // A consolidated ПН under п. 198.5 ПКУ on the last day of the month; the recipient is the payer
    // itself.
    assert_eq!(ti["date"], "2026-03-31");
    assert_eq!(ti["header"]["reasonType"], "13");
    assert_eq!(ti["header"]["consolidated"], "1");
    assert!(ti["header"]["counterparty"].is_null());
    assert_eq!(ti["totals"]["amount"], "600.00");
    assert_eq!(ti["totals"]["vat"], "120.00");
    // The ПЗ is already on 641 from the conditional supply event, so the consolidated ПН makes no
    // entries.
    assert_eq!(triples(&w.t, id(&ti["id"])), vec![]);
    // декларація: р. 4.1 (п. 198.5 ПКУ), не 1.1
    let d = w.t.ok(
        "vat.declaration.get",
        json!({"org": w.org, "period": "2026-03"}),
    );
    assert_eq!(line(&d, "4.1"), (amount("600"), amount("120")));
    assert_eq!(line(&d, "1.1"), (Amount::ZERO, Amount::ZERO));
    assert_eq!(line(&d, "9").1, amount("120"));
}

#[test]
fn g6_late_zero_rate_invoice_is_fined_two_percent_capped() {
    let mut w = World::on("2026-04-08");
    let buyer = nonresident(&mut w, "Coffee Export Trading Co.");
    // ПН тип 07, 0 %, база 100 000,00 від 10.03.2026; строк 05.04, реєстрація 08.04
    let doc = w.t.doc_json(
        "vat.tax_invoice",
        w.org,
        "2026-03-10",
        json!({"counterparty": buyer, "reasonType": "07", "firstEvent": "SHIPMENT"}),
        json!({"goods": [{"item": w.coffee, "amount": "100000", "vatRate": "0_export"}]}),
    );
    let ti = w.t.save_doc(doc, true);
    let r = w.submit(&ti, "2026-04-08");
    assert_eq!(r["status"], "REGISTERED", "{r:#}");
    assert_eq!(r["deadline"], "2026-04-05");
    assert_eq!(r["daysLate"], 3);
    // min(2 % × 100 000 = 2 000,00; 1 020,00) = 1 020,00 (п. 120-1.1 ПКУ)
    assert_eq!(r["penalty"], "1020.00");
}

#[test]
fn g7_overdraft_adds_to_the_registration_limit() {
    let mut w = World::on("2027-01-05");
    // УКТЗЕД цукру в таблиці даних платника: ризик-критерій суми не зупиняє реєстрацію
    w.t.ok(
        "vat.dataTable.set",
        json!({"org": w.org, "codes": [{"kind": "UKTZED", "code": "1701"}]}),
    );
    // Declared as payable and paid for June–December 2026: 25 420 + 33 000 + 34 600 + 33 300 +
    // 73 000 + 33 000 + 33 000 = 265 320,00 (the VAT on the month's ПН = the amount payable; the
    // registration limit comes from topping up СЕА with the same amount, and the payment goes from
    // the СЕА account).
    let months = [
        ("2026-06", "25420"),
        ("2026-07", "33000"),
        ("2026-08", "34600"),
        ("2026-09", "33300"),
        ("2026-10", "73000"),
        ("2026-11", "33000"),
        ("2026-12", "33000"),
    ];
    let current =
        w.t.bank_account(w.org, "Поточний", "UAH", json!({"kind": "CURRENT"}));
    let sea =
        w.t.bank_account(w.org, "СЕА ПДВ", "UAH", json!({"kind": "VAT"}));
    for (m, vat) in months {
        let vat: Amount = vat.parse().unwrap();
        let base = vat.mul_dec(Decimal::from(5));
        let on = format!("{m}-05");
        let mut top = w.t.doc_json(
            "manual_operation",
            w.org,
            &on,
            json!({}),
            // The current account gets the money first (the core register `cash`).
            json!({"entries": [
                {"dr": "311", "drSub1": current, "cr": "401", "amount": vat.to_string()},
                {"dr": "311", "drSub1": sea, "cr": "311", "crSub1": current, "amount": vat.to_string()}
            ]}),
        );
        top["comment"] = json!("Поповнення СЕА");
        w.t.save_doc(top, true);
        let doc = w.t.doc_json(
            "vat.tax_invoice",
            w.org,
            &on,
            json!({"counterparty": w.buyer, "contract": w.sale, "firstEvent": "SHIPMENT"}),
            json!({"goods": [{"item": w.sugar, "amount": base.to_string(), "vatRate": "20"}]}),
        );
        let ti = w.t.save_doc(doc, true);
        assert_eq!(w.submit(&ti, &on)["status"], "REGISTERED");
        // Payment to the budget in the following month (December's on 04.01.2027).
        let period: Period = m.parse().unwrap();
        let pay_on = period.next().first_day() + chrono::Duration::days(3);
        let mut pay = w.t.doc_json(
            "manual_operation",
            w.org,
            &pay_on.to_string(),
            json!({}),
            json!({"entries": [{"dr": "641", "drSub1": w.t.by_code("tax", "vat"), "cr": "311", "crSub1": sea, "amount": vat.to_string()}]}),
        );
        pay["comment"] = json!("Сплата ПДВ");
        w.t.save_doc(pay, true);
    }
    let s = w.t.ok(
        "vat.registrationLimit.get",
        json!({"org": w.org, "date": "2027-01-05"}),
    );
    // ΣОвердрафт is recalculated once a quarter, here as of 01.01.2027 (п. 200¹.3 ПКУ):
    // June–November are declared by this date and 232 320,00 paid (December is declared and paid on
    // 04.01, so it counts only from quarter 2): 232 320 / 12 = 19 360,00; ΣНакл without the
    // overdraft = 0,00
    assert_eq!(s["components"]["overdraft"], "19360.00", "{s:#}");
    assert_eq!(s["balance"], "19360.00", "{s:#}");
    // ПН від 05.01.2027 з ПДВ 18 000,00 ≤ 19 360,00 → «зареєстровано» без поповнення
    let doc = w.t.doc_json(
        "vat.tax_invoice",
        w.org,
        "2027-01-05",
        json!({"counterparty": w.buyer, "contract": w.sale, "firstEvent": "SHIPMENT"}),
        json!({"goods": [{"item": w.sugar, "amount": "90000", "vatRate": "20"}]}),
    );
    let ti = w.t.save_doc(doc, true);
    let r = w.submit(&ti, "2027-01-05");
    assert_eq!(r["status"], "REGISTERED", "{r:#}");
}

#[test]
fn g8_services_of_a_nonresident_reverse_charge() {
    let mut w = World::on("2026-06-10");
    let vendor = nonresident(&mut w, "Example Software Ltd");
    let usd = w.t.currency("USD");
    let contract = w.t.catalog(
        "contract",
        "Договір IT-1",
        json!({"org": w.org, "counterparty": vendor, "kind": "PURCHASE", "currency": usd, "vatMode": "NONE"}),
    );
    w.t.set_rate("USD", "2026-05-01", "42.00");
    let it = w.t.catalog(
        "item",
        "Послуги з розроблення програмного забезпечення",
        json!({"kind": "SERVICE", "vatRate": "20", "dkpp": "62.01"}),
    );
    // акт IT-послуг нерезидента 1 000 USD × 42,00 = 42 000,00: Дт 92 Кт 632
    let act = w.t.post_doc(
        "trade.purchase_receipt",
        w.org,
        "2026-05-15",
        json!({"counterparty": vendor, "contract": contract}),
        json!({"services": [{"item": it, "qty": "1", "price": "1000"}]}),
    );
    assert_eq!(
        triples(&w.t, act),
        vec![("92".into(), "632".into(), amount("42000"))]
    );
    // ПН тип 14 «на підставі» акта: база 42 000,00, ПДВ 8 400,00 (п. 208.2 ПКУ)
    let draft = w.t.ok(
        "doc.new",
        json!({"type": "vat.tax_invoice", "org": w.org, "basedOn": act}),
    );
    assert_eq!(draft["header"]["reasonType"], "14");
    assert_eq!(draft["date"], "2026-05-15");
    assert_eq!(draft["totals"]["amount"], "42000.00");
    assert_eq!(draft["totals"]["vat"], "8400.00");
    let ti = w.t.save_doc(draft, true);
    // The ПЗ goes to Кт 641; until registration the ПК waits on the debit of 644 (п. 198.6 ПКУ);
    // 643 is not used.
    assert_eq!(
        triples(&w.t, id(&ti["id"])),
        vec![("644".into(), "641".into(), amount("8400"))]
    );
    // реєстрація ПН у ЄРПН (без ліміту СЕА) → податковий кредит
    let r = w.submit(&ti, "2026-05-20");
    assert_eq!(r["status"], "REGISTERED", "{r:#}");
    let mut t = triples(&w.t, id(&ti["id"]));
    t.sort();
    assert_eq!(
        t,
        vec![
            ("641".into(), "644".into(), amount("8400")),
            ("644".into(), "641".into(), amount("8400")),
        ]
    );
    assert_eq!(w.net("643", "2026-05-31"), Amount::ZERO);
    assert_eq!(w.net("644", "2026-05-31"), Amount::ZERO);
    // декларація: ПЗ +8 400 (р. 6.1), ПК +8 400 (р. 13.1), до сплати 0
    let d = w.t.ok(
        "vat.declaration.get",
        json!({"org": w.org, "period": "2026-05"}),
    );
    assert_eq!(line(&d, "6.1"), (amount("42000"), amount("8400")));
    assert_eq!(line(&d, "13.1"), (amount("42000"), amount("8400")));
    assert_eq!(d["payable"], "0.00");
    // A supplier that is not a nonresident cannot be the seller of type 14.
    let resident_purchase = w.t.post_doc(
        "trade.purchase_receipt",
        w.org,
        "2026-05-16",
        json!({"counterparty": w.supplier, "contract": w.purchase}),
        json!({"services": [{"item": it, "qty": "1", "price": "1000"}]}),
    );
    let e = w.t.err(
        "doc.new",
        json!({"type": "vat.tax_invoice", "org": w.org, "basedOn": resident_purchase}),
    );
    assert_eq!(e.code, 1006, "{}", e.message);
}

#[test]
fn d13_incoming_decrease_registered_late_is_fined() {
    let mut w = World::on("2026-10-01");
    let purchase = w.buy("2026-09-01", &[(w.sugar, "10", "180")]);
    let doc = w.t.doc_json(
        "vat.incoming_tax_invoice",
        w.org,
        "2026-09-01",
        json!({"counterparty": w.supplier, "contract": w.purchase, "supplierNumber": "7",
               "supplierDate": "2026-09-01", "registrationDate": "2026-09-01"}),
        json!({"goods": [{"item": w.sugar, "qty": "10", "price": "150"}]}),
    );
    let ti = w.t.save_doc(doc, true);
    // повернення постачальнику → його РК на зменшення: обсяг 1 500,00, ПДВ 300,00
    w.return_to_supplier("2026-09-02", purchase, &[(w.sugar, "10", "180")]);
    let doc = w.t.doc_json(
        "vat.incoming_tax_adjustment",
        w.org,
        "2026-09-25",
        json!({"taxInvoice": ti["id"], "kind": "DECREASE", "reason": "RETURN",
               "counterparty": w.supplier, "contract": w.purchase, "supplierNumber": "8",
               "supplierDate": "2026-09-02", "receivedDate": "2026-09-03",
               "registrationDate": "2026-09-25"}),
        json!({"goods": [{"item": w.sugar, "qty": "10", "price": "150"}]}),
    );
    let rk = w.t.save_doc(doc, true);
    // Received on 03.09.2026: the term is 03.09 + 18 = 21.09.2026; registered on 25.09, so 4 days
    // late, with a penalty of 2 % × 300,00 = 6,00 (ст. 120-1, п. 201.10, п. 89 підрозд. 2 розд. XX
    // ПКУ).
    let e = &rk["extra"]["erpn"];
    assert_eq!(e["deadline"], "2026-09-21", "{rk:#}");
    assert_eq!(e["daysLate"], 4);
    assert_eq!(e["penalty"], "6.00");
}
