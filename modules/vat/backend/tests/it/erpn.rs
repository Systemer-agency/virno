//! ERPN simulator through RPC: submission rules, suspension and explanation, buyer registration
//! of decreasing adjustments, deadlines and penalties, statuses, data table.

use crate::common;

use common::{World, amt, id, vat_payer};
use engine::prelude::*;
use engine::testing::amount;
use pretty_assertions::assert_eq;

#[test]
fn registration_with_deadline() {
    let mut w = World::new();
    let ti = w.invoice("2026-03-10", &[(w.sugar, "10", "100")]); // VAT 200
    w.fund_sea("2026-03-15", "200");
    let r = w.submit(&ti, "2026-03-20");
    assert_eq!(r["status"], "REGISTERED");
    assert_eq!(r["statusLabel"], "Зареєстровано");
    assert_eq!(r["regNumber"], "9000000001");
    assert_eq!(r["registeredAt"], "2026-03-20");
    // 10.03 is in the first half of the month → deadline 05.04 (martial regime)
    assert_eq!(r["deadline"], "2026-04-05");
    assert_eq!(r["daysLate"], 0);
    assert_eq!(r["penalty"], "0.00");
    assert_eq!(r["warnings"], json!([]));
    assert!(r.get("seaShortage").is_none());
    // ΣНакл 200 − 200 = 0
    let sea = w.t.ok(
        "vat.registrationLimit.get",
        json!({"org": w.org, "date": "2026-03-20"}),
    );
    assert_eq!(sea["balance"], "0.00");
    // The second submission is refused.
    let err = w.t.err(
        "vat.erpn.submit",
        json!({"id": ti["id"], "date": "2026-03-21"}),
    );
    assert_eq!(err.code, 1006);
    assert_eq!(
        err.message,
        "Податкова накладна ПН-000001: документ уже зареєстровано в ЄРПН (№ 9000000001)"
    );
}

#[test]
fn insufficient_sea_limit_rejects_until_top_up() {
    let mut w = World::new();
    // ΣНакл: top-up 150 on 12.03; the invoice has VAT 200 → 50.00 short
    let ti = w.invoice("2026-03-10", &[(w.sugar, "10", "100")]);
    w.fund_sea("2026-03-12", "150");
    let r = w.submit(&ti, "2026-03-13");
    assert_eq!(r["status"], "REJECTED");
    assert_eq!(r["statusLabel"], "Не прийнято");
    assert_eq!(r["seaShortage"], "50.00");
    assert_eq!(
        r["reason"],
        "Недостатня сума ліміту реєстрації в СЕА ПДВ: ΣНакл 150,00\u{a0}грн на 13.03.2026, ПДВ документа 200,00\u{a0}грн, не вистачає 50,00\u{a0}грн. Поповніть електронний рахунок ПДВ і подайте документ повторно"
    );
    assert!(r.get("regNumber").is_none());
    // Nothing was registered: the limit is untouched.
    let sea = w.t.ok(
        "vat.registrationLimit.get",
        json!({"org": w.org, "date": "2026-03-13"}),
    );
    assert_eq!(sea["balance"], "150.00");
    // A top-up dated after the submission does not help that submission date.
    w.fund_sea("2026-03-14", "50");
    let r = w.submit(&ti, "2026-03-13");
    assert_eq!(r["status"], "REJECTED");
    assert_eq!(r["seaShortage"], "50.00");
    // Submitted again after the top-up: 150 + 50 = 200 ≥ 200 → registered.
    let r = w.submit(&ti, "2026-03-14");
    assert_eq!(r["status"], "REGISTERED");
    assert_eq!(r["registeredAt"], "2026-03-14");
    let sea = w.t.ok(
        "vat.registrationLimit.get",
        json!({"org": w.org, "date": "2026-03-14"}),
    );
    assert_eq!(sea["balance"], "0.00");
    let history = w.t.ok("vat.erpnReceipt.list", json!({"id": ti["id"]}));
    let statuses: Vec<&str> = history
        .as_array()
        .unwrap()
        .iter()
        .map(|h| h["status"].as_str().unwrap())
        .collect();
    assert_eq!(statuses, vec!["REJECTED", "REJECTED", "REGISTERED"]);
    // A decreasing adjustment needs no limit (it releases it).
    let rk = w.t.save_doc(
        w.t.doc_json(
            "vat.tax_adjustment",
            w.org,
            "2026-03-20",
            json!({"taxInvoice": ti["id"], "kind": "DECREASE", "reason": "PRICE"}),
            json!({"goods": [{"item": w.sugar, "qty": "1", "price": "100"}]}),
        ),
        true,
    );
    assert_eq!(w.submit(&rk, "2026-03-20")["status"], "AWAITING_BUYER");
    // An increasing one is limited like a tax invoice: VAT 20 with ΣНакл 0.
    let inc = w.t.save_doc(
        w.t.doc_json(
            "vat.tax_adjustment",
            w.org,
            "2026-03-21",
            json!({"taxInvoice": ti["id"], "kind": "INCREASE", "reason": "PRICE"}),
            json!({"goods": [{"item": w.sugar, "qty": "1", "price": "100"}]}),
        ),
        true,
    );
    let r = w.submit(&inc, "2026-03-21");
    assert_eq!(r["status"], "REJECTED");
    assert_eq!(r["seaShortage"], "20.00");
}

#[test]
fn late_registration_penalties_martial_schedule() {
    let mut w = World::on("2026-06-30");
    w.fund_sea("2026-03-01", "4000");
    // 20.03 → deadline 18.04; submitted 25.04 → 7 days → 2% × 1000 = 20.00
    let a = w.invoice("2026-03-20", &[(w.sugar, "1", "5000")]);
    let r = w.submit(&a, "2026-04-25");
    assert_eq!(r["deadline"], "2026-04-18");
    assert_eq!(r["daysLate"], 7);
    assert_eq!(r["penalty"], "20.00");
    assert!(
        r["warnings"][0]["message"]
            .as_str()
            .unwrap()
            .starts_with("Порушено строк реєстрації (18.04.2026) на 7 дн.: штраф 20,00\u{a0}грн")
    );
    // 02.03 → deadline 05.04; submitted 10.05 → 35 days → 10% × 1000 = 100.00
    let b = w.invoice("2026-03-02", &[(w.sugar, "1", "5000")]);
    let r = w.submit(&b, "2026-05-10");
    assert_eq!(r["daysLate"], 35);
    assert_eq!(r["penalty"], "100.00");
    // 16.03 → deadline 18.04; submitted 08.05 → 20 days → 5% × 1000 = 50.00
    let c = w.invoice("2026-03-16", &[(w.sugar, "1", "5000")]);
    let r = w.submit(&c, "2026-05-08");
    assert_eq!(r["daysLate"], 20);
    assert_eq!(r["penalty"], "50.00");
    // 01.03 → 05.04; submitted 20.06 → 76 days → 15% × 1000 = 150.00
    let d = w.invoice("2026-03-01", &[(w.sugar, "1", "5000")]);
    let r = w.submit(&d, "2026-06-20");
    assert_eq!(r["daysLate"], 76);
    assert_eq!(r["penalty"], "150.00");
}

#[test]
fn general_regime_deadlines_and_penalties_by_parameter() {
    let mut w = World::on("2026-04-30");
    w.t.ok(
        "norms.versions.set",
        json!({"code": "vat.reg_deadline_regime", "validFrom": "2026-01-01", "value": "GENERAL",
               "status": "ENACTED", "legalRef": "Тест: загальний режим"}),
    );
    w.fund_sea("2026-03-01", "220");
    // 10.03 → last day of March; submitted 02.04 → 2 days → 10% × 200 = 20.00
    let ti = w.invoice("2026-03-10", &[(w.sugar, "10", "100")]);
    let r = w.submit(&ti, "2026-04-02");
    assert_eq!(r["deadline"], "2026-03-31");
    assert_eq!(r["daysLate"], 2);
    assert_eq!(r["penalty"], "20.00");
    // 20.03 → 15.04 in the general regime
    let ti = w.invoice("2026-03-20", &[(w.sugar, "1", "100")]);
    let r = w.submit(&ti, "2026-04-15");
    assert_eq!(r["deadline"], "2026-04-15");
    assert_eq!(r["penalty"], "0.00");
}

#[test]
fn missing_code_is_rejected_and_can_be_fixed() {
    let mut w = World::new();
    let doc = w.t.doc_json(
        "vat.tax_invoice",
        w.org,
        "2026-03-10",
        json!({"counterparty": w.buyer, "contract": w.sale}),
        json!({"goods": [
            {"item": w.sugar, "qty": "1", "price": "100"},
            {"description": "Доставка", "amount": "50", "vatRate": "20"}
        ]}),
    );
    let ti = w.t.save_doc(doc, true);
    w.fund_sea("2026-03-10", "30");
    let r = w.submit(&ti, "2026-03-12");
    assert_eq!(r["status"], "REJECTED");
    assert_eq!(
        r["reason"],
        "Не зазначено код УКТЗЕД / ДКПП (рядки 2). Заповніть коди та подайте документ повторно"
    );
    assert!(r.get("regNumber").is_none());
    // A rejected document may be corrected.
    let mut doc = w.t.ok("doc.get", json!({"id": ti["id"]}));
    doc["tables"]["goods"][1]["uktzed"] = json!("49.41");
    w.t.save_doc(doc, true);
    let r = w.submit(&ti, "2026-03-13");
    assert_eq!(r["status"], "REGISTERED");
    let history = w.t.ok("vat.erpnReceipt.list", json!({"id": ti["id"]}));
    assert_eq!(history.as_array().unwrap().len(), 2);
    assert_eq!(history[0]["status"], "REJECTED");
    assert_eq!(history[0]["date"], "2026-03-12");
    assert_eq!(history[1]["status"], "REGISTERED");
    assert_eq!(history[1]["statusLabel"], "Зареєстровано");
}

#[test]
fn registration_is_impossible_after_1095_days() {
    let mut w = World::on("2026-03-01");
    let ti = w.invoice("2023-03-01", &[(w.sugar, "1", "100")]);
    // 01.03.2023 + 1095 days = 28.02.2026 (2024 is a leap year)
    let r = w.submit(&ti, "2026-03-01");
    assert_eq!(r["status"], "REJECTED");
    assert_eq!(
        r["reason"],
        "Пропущено граничний строк реєстрації: 1095 днів з дати складання (останній день — 28.02.2026)"
    );
    // Forecast for an unregistered document: deadline 05.04.2023 → 1061 days → 25% × 20 = 5.00.
    assert_eq!(r["daysLate"], 1061);
    assert_eq!(r["penalty"], "5.00");
}

#[test]
fn transitional_period_of_2022_has_no_computed_penalty() {
    // ПН drawn up from 01.02.2022 to 31.05.2022 carry no liability until 15.07.2022 (пп. 69.1
    // підрозд. 10 розд. XX ПКУ); the program calculates no penalty, only a note.
    let mut w = World::on("2022-08-01");
    let ti = w.invoice("2022-03-10", &[(w.sugar, "1", "100")]);
    let r = w.submit(&ti, "2022-07-16");
    assert_eq!(r["penalty"], "0.00");
    assert!(
        r["warnings"][0]["message"]
            .as_str()
            .unwrap()
            .contains("з 01.02.2022 по 31.05.2022"),
        "{r:#}"
    );
}

#[test]
fn risky_counterparty_is_suspended_until_explanation() {
    let mut w = World::on("2026-05-01");
    let risky = w.t.catalog(
        "counterparty",
        "ТОВ «Ризик»",
        json!({"kind": "LEGAL", "edrpou": "40000909", "ipn": "400009090009", "vatPayer": true, "risky": true}),
    );
    let doc = w.t.doc_json(
        "vat.tax_invoice",
        w.org,
        "2026-03-02",
        json!({"counterparty": risky}),
        json!({"goods": [{"item": w.sugar, "qty": "1", "price": "1000"}]}),
    );
    let ti = w.t.save_doc(doc, true);
    w.fund_sea("2026-03-02", "200");
    let r = w.submit(&ti, "2026-03-04");
    assert_eq!(r["status"], "SUSPENDED");
    assert!(
        r["reason"]
            .as_str()
            .unwrap()
            .contains("«ТОВ «Ризик»» має ознаку ризиковості")
    );
    // frozen while suspended
    let mut doc = w.t.ok("doc.get", json!({"id": ti["id"]}));
    doc["tables"]["goods"][0]["qty"] = json!("2");
    let err = w.t.err("doc.save", json!({"doc": doc, "post": true}));
    assert_eq!(err.code, 1006);
    assert!(err.message.contains("реєстрацію зупинено"));
    let err = w.t.err("vat.erpn.submit", json!({"id": ti["id"]}));
    assert!(err.message.contains("подайте пояснення"));
    let err = w.t.err(
        "vat.erpn.explain",
        json!({"id": ti["id"], "text": "коротко"}),
    );
    assert_eq!(err.code, 1001);
    assert_eq!(err.data["messages"][0]["field"], "text");
    // Explanation after the deadline (05.04): timeliness is judged by the submission (04.03).
    let r = w.t.ok(
        "vat.erpn.explain",
        json!({"id": ti["id"], "text": "Договір поставки, видаткова накладна і ТТН додано", "date": "2026-04-20"}),
    );
    assert_eq!(r["status"], "REGISTERED");
    assert_eq!(r["registeredAt"], "2026-04-20");
    assert_eq!(r["regNumber"], "9000000001");
    assert_eq!(r["daysLate"], 0);
    assert_eq!(r["penalty"], "0.00");
    let err = w.t.err(
        "vat.erpn.explain",
        json!({"id": ti["id"], "text": "Ще одне пояснення до ПН"}),
    );
    assert_eq!(err.code, 1006);
}

/// Registers a tax invoice of `price` (net, 1 × Цукор) dated `on` and submitted the next day.
/// The СЕА limit is topped up by the invoice's VAT first.
fn registered(w: &mut World, on: &str, submit: &str, price: &str) -> Value {
    let ti = w.invoice(on, &[(w.sugar, "1", price)]);
    let vat = ti["totals"]["vat"].as_str().unwrap().to_string();
    w.fund_sea(on, &vat);
    let r = w.submit(&ti, submit);
    assert_eq!(r["status"], "REGISTERED", "{r}");
    ti
}

#[test]
fn volume_criterion_uses_history_and_data_table() {
    let mut w = World::on("2026-03-31");
    // history: three registered invoices of 1 000 + 200 = 1 200.00 each in Dec, Jan, Feb
    registered(&mut w, "2025-12-10", "2025-12-11", "1000");
    registered(&mut w, "2026-01-10", "2026-01-11", "1000");
    registered(&mut w, "2026-02-10", "2026-02-11", "1000");
    // threshold: 1.5 × 1 200 = 1 800; exactly 1 800 is not above it
    registered(&mut w, "2026-03-05", "2026-03-06", "1500");
    // 2 000 + 400 = 2 400 > 1 800, code 1701 is not in the data table → suspended
    let big = w.invoice("2026-03-10", &[(w.sugar, "1", "2000")]);
    w.fund_sea("2026-03-10", "400");
    let r = w.submit(&big, "2026-03-11");
    assert_eq!(r["status"], "SUSPENDED");
    assert_eq!(
        r["reason"],
        "Реєстрацію зупинено: сума 2\u{a0}400,00\u{a0}грн перевищує 1.5 × середню суму зареєстрованих ПН за 3 попередні місяці (1\u{a0}200,00\u{a0}грн), а коди 1701 відсутні в таблиці даних платника. Подайте пояснення або оновіть таблицю даних"
    );
    // With the code in the data table the same volume is registered.
    w.t.ok(
        "vat.dataTable.set",
        json!({"org": w.org, "codes": [{"kind": "UKTZED", "code": "1701"}, {"kind": "KVED", "code": "46.36"}]}),
    );
    // The suspended invoice takes none of the limit in the simulator: the 400 topped up is still
    // there.
    let big2 = w.invoice("2026-03-12", &[(w.sugar, "1", "2000")]);
    assert_eq!(w.submit(&big2, "2026-03-13")["status"], "REGISTERED");
}

#[test]
fn decreasing_adjustment_waits_for_the_buyer() {
    let mut w = World::new();
    // The ПН keyed in by hand books nothing; its shipment books Дт 702 Кт 641 1 × 1 000,00 × 20 % =
    // 200,00.
    w.shipment_vat("2026-03-02", "200");
    let ti = registered(&mut w, "2026-03-02", "2026-03-03", "1000");
    let rk = w.t.save_doc(
        w.t.doc_json(
            "vat.tax_adjustment",
            w.org,
            "2026-03-10",
            json!({"taxInvoice": ti["id"], "kind": "DECREASE", "reason": "RETURN"}),
            // A tenth of a unit at the price of the invoice row (Порядок № 1307 п. 23).
            json!({"goods": [{"item": w.sugar, "qty": "0.1", "price": "1000"}]}),
        ),
        true,
    );
    let r = w.submit(&rk, "2026-03-11");
    assert_eq!(r["status"], "AWAITING_BUYER");
    assert_eq!(r["statusLabel"], "Очікує реєстрації покупцем");
    assert_eq!(r["penalty"], "0.00");
    // The liability is not reduced yet: 641 = −200 (the shipment), the РК books nothing.
    assert_eq!(w.net("641", "2026-03-31"), amount("-200"));
    assert_eq!(common::triples(&w.t, common::id(&rk["id"])), vec![]);
    let err = w.t.err("vat.erpn.submit", json!({"id": rk["id"]}));
    assert_eq!(err.message, "Документ РК-000001 очікує реєстрації покупцем");
    let r = w.t.ok(
        "vat.erpn.registerByBuyer",
        json!({"id": rk["id"], "date": "2026-03-14"}),
    );
    assert_eq!(r["status"], "REGISTERED");
    assert_eq!(r["registeredAt"], "2026-03-14");
    // Registered on 14.03: Dt 641 Ct 643 20.00 dated 14.03 → 641 = −180 from that day.
    assert_eq!(
        common::triples(&w.t, common::id(&rk["id"])),
        vec![("641".to_string(), "643".to_string(), amount("20"))]
    );
    assert_eq!(w.net("641", "2026-03-13"), amount("-200"));
    assert_eq!(w.net("641", "2026-03-14"), amount("-180"));
    let err = w.t.err("vat.erpn.registerByBuyer", json!({"id": rk["id"]}));
    assert_eq!(err.code, 1006);
    let err = w.t.err("vat.erpn.registerByBuyer", json!({"id": ti["id"]}));
    assert_eq!(
        err.message,
        "Документ ПН-000001 не очікує реєстрації покупцем"
    );
}

#[test]
fn decreasing_adjustment_to_a_non_payer_is_registered_by_the_supplier() {
    let mut w = World::new();
    let person = w.t.catalog(
        "counterparty",
        "Іваненко Іван",
        json!({"kind": "PERSON", "edrpou": "1234567890"}),
    );
    let ti = w.t.save_doc(
        w.t.doc_json(
            "vat.tax_invoice",
            w.org,
            "2026-03-02",
            json!({"counterparty": person, "reasonType": "02"}),
            json!({"goods": [{"item": w.sugar, "qty": "1", "price": "100"}]}),
        ),
        true,
    );
    // The ПН keyed in by hand books nothing; its shipment books Дт 702 Кт 641 1 × 100,00 × 20 % =
    // 20,00.
    w.shipment_vat("2026-03-02", "20");
    let rk = w.t.save_doc(
        w.t.doc_json(
            "vat.tax_adjustment",
            w.org,
            "2026-03-05",
            json!({"taxInvoice": ti["id"], "kind": "DECREASE", "reason": "RETURN"}),
            // Half a unit at the price of the invoice row (Порядок № 1307 п. 23).
            json!({"goods": [{"item": w.sugar, "qty": "0.5", "price": "100"}]}),
        ),
        true,
    );
    w.register(&ti, "2026-03-02");
    assert_eq!(w.submit(&rk, "2026-03-06")["status"], "REGISTERED");
    // Registered by the supplier on 06.03: Dt 641 Ct 643 10.00 dated 06.03.
    assert_eq!(
        common::triples(&w.t, common::id(&rk["id"])),
        vec![("641".to_string(), "643".to_string(), amount("10"))]
    );
    // 641: −20 (the shipment) until 05.03, −20 + 10 = −10 from 06.03
    assert_eq!(w.net("641", "2026-03-05"), amount("-20"));
    assert_eq!(w.net("641", "2026-03-06"), amount("-10"));
}

#[test]
fn submission_errors() {
    let mut w = World::new();
    let draft = w.t.save_doc(
        w.t.doc_json(
            "vat.tax_invoice",
            w.org,
            "2026-03-10",
            json!({"counterparty": w.buyer}),
            json!({"goods": [{"item": w.sugar, "qty": "1", "price": "1"}]}),
        ),
        false,
    );
    let err = w.t.err("vat.erpn.submit", json!({"id": draft["id"]}));
    assert_eq!(err.code, 1006);
    assert_eq!(
        err.message,
        "Податкова накладна ПН-000001: перед реєстрацією в ЄРПН проведіть документ"
    );
    w.t.ok("doc.markDeleted", json!({"id": draft["id"], "mark": true}));
    let err = w.t.err("vat.erpn.submit", json!({"id": draft["id"]}));
    assert!(err.message.contains("позначено на вилучення"));
    let sale = w.sell("2026-03-05", &[(w.sugar, "1", "12")]);
    let err = w.t.err("vat.erpn.submit", json!({"id": sale}));
    assert_eq!(err.code, 1001);
    let err = w.t.err("vat.erpn.submit", json!({"id": Id::new()}));
    assert_eq!(err.code, 1004);
    let ti = w.invoice("2026-03-10", &[(w.sugar, "1", "1")]);
    let err = w.t.err(
        "vat.erpn.submit",
        json!({"id": ti["id"], "date": "2026-03-09"}),
    );
    assert_eq!(err.data["messages"][0]["field"], "date");
    let err = w.t.err("vat.erpn.submit", json!({"id": "not-an-id"}));
    assert_eq!(err.code, 1001);
    assert_eq!(err.data["messages"][0]["field"], "id");
    let err = w.t.err(
        "vat.erpn.explain",
        json!({"id": ti["id"], "text": "Пояснення до накладної"}),
    );
    assert_eq!(err.code, 1006);
    assert!(err.message.contains("не подано на реєстрацію"));
}

#[test]
fn status_list_with_penalty_forecast() {
    let mut w = World::on("2026-05-01");
    let a = w.invoice("2026-03-10", &[(w.sugar, "10", "100")]); // VAT 200, not submitted
    let b = registered(&mut w, "2026-03-12", "2026-03-13", "100");
    // outside the period
    w.invoice("2026-04-01", &[(w.sugar, "1", "100")]);
    let list = w.t.ok(
        "vat.erpnStatus.list",
        json!({"org": w.org, "period": "2026-03"}),
    );
    let list = list.as_array().unwrap();
    assert_eq!(list.len(), 2);
    let first = &list[0];
    assert_eq!(first["docId"], a["id"]);
    assert_eq!(first["number"], "ПН-000001");
    assert_eq!(first["counterparty$"], "ТОВ «Покупець»");
    assert_eq!(first["status"], "NOT_SUBMITTED");
    assert_eq!(first["deadline"], "2026-04-05");
    // Today 01.05: 26 days after 05.04 → 5% × 200 = 10.00.
    assert_eq!(first["daysLeft"], -26);
    assert_eq!(first["daysLate"], 26);
    assert_eq!(first["penalty"], "10.00");
    assert_eq!(amt(&first["total"]), amount("1200"));
    assert_eq!(first["type"], "vat.tax_invoice");
    assert!(first.get("kind").is_none());
    let second = &list[1];
    assert_eq!(second["docId"], b["id"]);
    assert_eq!(second["status"], "REGISTERED");
    assert!(second["daysLeft"].is_null());
    assert_eq!(second["penalty"], "0.00");
    // An adjustment carries its kind.
    let rk = w.t.save_doc(
        w.t.doc_json(
            "vat.tax_adjustment",
            w.org,
            "2026-03-20",
            json!({"taxInvoice": b["id"], "kind": "DECREASE", "reason": "PRICE"}),
            json!({"goods": [{"item": w.sugar, "qty": "1", "price": "10"}]}),
        ),
        true,
    );
    let list = w.t.ok(
        "vat.erpnStatus.list",
        json!({"org": w.org, "period": "2026-03"}),
    );
    let line = list
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["docId"] == rk["id"])
        .unwrap();
    assert_eq!(line["type"], "vat.tax_adjustment");
    assert_eq!(line["typeLabel"], "Розрахунок коригування");
    assert_eq!(line["kind"], "DECREASE");
}

#[test]
fn deadlines_are_sorted() {
    let mut w = World::on("2026-04-10");
    let d1 = w.invoice("2026-03-31", &[(w.sugar, "1", "100")]); // → 18.04
    let d2 = w.invoice("2026-03-01", &[(w.sugar, "1", "100")]); // → 05.04
    let d3 = w.invoice("2026-04-15", &[(w.sugar, "1", "100")]); // → 05.05
    let d4 = w.invoice("2026-03-16", &[(w.sugar, "1", "100")]); // → 18.04
    let list = w.t.ok(
        "vat.deadline.list",
        json!({"org": w.org, "from": "2026-03-01", "to": "2026-04-30"}),
    );
    let got: Vec<(Value, Value)> = list
        .as_array()
        .unwrap()
        .iter()
        .map(|l| (l["docId"].clone(), l["deadline"].clone()))
        .collect();
    assert_eq!(
        got,
        vec![
            (d2["id"].clone(), json!("2026-04-05")),
            (d4["id"].clone(), json!("2026-04-18")),
            (d1["id"].clone(), json!("2026-04-18")),
            (d3["id"].clone(), json!("2026-05-05")),
        ]
    );
    // 10.04 → 05.04 is 5 days ago, 18.04 in 8 days
    assert_eq!(list[0]["daysLeft"], -5);
    assert_eq!(list[1]["daysLeft"], 8);
    let err = w.t.err(
        "vat.deadline.list",
        json!({"org": w.org, "from": "2026-04-30", "to": "2026-03-01"}),
    );
    assert_eq!(err.data["messages"][0]["field"], "from");
}

#[test]
fn data_table_get_and_set() {
    let mut w = World::new();
    let empty = w.t.ok("vat.dataTable.get", json!({"org": w.org}));
    assert_eq!(empty["codes"], json!([]));
    assert!(empty["updatedAt"].is_null());
    let err = w.t.err(
        "vat.dataTable.set",
        json!({"org": w.org, "codes": [
            {"kind": "UKTZED", "code": "1701"},
            {"kind": "UKTZED", "code": "17"},
            {"kind": "KVED", "code": "4636"},
            {"kind": "okpd", "code": "1"}
        ]}),
    );
    assert_eq!(err.code, 1001);
    let fields: Vec<&str> = err.data["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["field"].as_str().unwrap())
        .collect();
    assert_eq!(
        fields,
        vec!["codes[1].code", "codes[2].code", "codes[3].kind"]
    );
    let saved = w.t.ok(
        "vat.dataTable.set",
        json!({"org": w.org, "codes": [
            {"kind": "KVED", "code": "46.36"},
            {"kind": "UKTZED", "code": " 1701 "},
            {"kind": "UKTZED", "code": "1701"},
            {"kind": "UKTZED", "code": "0901"}
        ]}),
    );
    assert_eq!(
        saved["codes"],
        json!([
            {"kind": "UKTZED", "code": "0901"},
            {"kind": "UKTZED", "code": "1701"},
            {"kind": "KVED", "code": "46.36"}
        ])
    );
    assert!(saved["updatedAt"].is_string());
    assert_eq!(
        w.t.ok("vat.dataTable.get", json!({"org": w.org}))["codes"],
        saved["codes"]
    );
    let err = w.t.err("vat.dataTable.get", json!({"org": Id::new()}));
    assert_eq!(err.code, 1004);
    let _ = vat_payer;
}

/// Breaks an amount in the stored body of a document, as a damaged database or a third-party
/// edit of the file would.
fn break_stored_amount(w: &mut World, doc: &Value, path: &str) {
    let changed = engine::testing::unguarded(|| {
        w.t.conn.execute(
            "UPDATE pri_core_documents SET body = json_set(body, ?2, 'зламано') WHERE id = ?1",
            rusqlite::params![doc["id"].as_str().unwrap(), path],
        )
    })
    .unwrap();
    assert_eq!(changed, 1);
}

#[track_caller]
fn assert_reports_broken_amount(message: &str) {
    assert!(
        message.contains("«зламано»"),
        "a broken amount must be reported, got: {message}"
    );
}

/// A broken total must stop the simulator: read as zero it would lower the average and suspend
/// an invoice that should be registered.
#[test]
fn volume_criterion_reports_a_broken_stored_total() {
    let mut w = World::on("2026-03-31");
    let old = registered(&mut w, "2026-02-10", "2026-02-11", "1000");
    let ti = w.invoice("2026-03-10", &[(w.sugar, "1", "1000")]);
    w.fund_sea("2026-03-10", "200");
    break_stored_amount(&mut w, &old, "$.totals.total");
    let err = w.t.err(
        "vat.erpn.submit",
        json!({"id": ti["id"], "date": "2026-03-11"}),
    );
    assert_reports_broken_amount(&err.message);
}

/// ΣНакл decides whether an invoice can be registered: a broken VAT amount must not silently
/// count as zero in any of its components.
#[test]
fn sea_balance_reports_broken_stored_amounts() {
    // outgoing registered invoice
    let mut w = World::on("2026-03-31");
    let ti = registered(&mut w, "2026-03-10", "2026-03-11", "1000");
    break_stored_amount(&mut w, &ti, "$.totals.vat");
    let params = json!({"org": w.org, "date": "2026-03-31"});
    assert_reports_broken_amount(&w.t.err("vat.registrationLimit.get", params).message);

    // Invoice not registered in time (ΣПеревищ).
    let mut w = World::on("2026-05-31");
    let late = w.invoice("2026-03-10", &[(w.sugar, "1", "1000")]);
    break_stored_amount(&mut w, &late, "$.totals.vat");
    let params = json!({"org": w.org, "date": "2026-05-31"});
    assert_reports_broken_amount(&w.t.err("vat.registrationLimit.get", params).message);

    // Incoming invoice registered in ЄРПН.
    let mut w = World::on("2026-03-31");
    w.buy("2026-03-03", &[(w.sugar, "12", "120")]);
    let doc = w.t.doc_json(
        "vat.incoming_tax_invoice",
        w.org,
        "2026-03-06",
        json!({"counterparty": w.supplier, "contract": w.purchase, "supplierNumber": "5",
               "supplierDate": "2026-03-03", "registrationDate": "2026-03-04"}),
        json!({"goods": [{"item": w.sugar, "qty": "12", "price": "100"}]}),
    );
    let incoming = w.t.save_doc(doc, true);
    break_stored_amount(&mut w, &incoming, "$.totals.vat");
    let params = json!({"org": w.org, "date": "2026-03-31"});
    assert_reports_broken_amount(&w.t.err("vat.registrationLimit.get", params).message);
}

/// `vat.sea_limit_nonnegative` (Т4 on the registration days): the simulator rejects a registration
/// beyond ΣНакл, so a document registered beyond it can only come from a defect (here the state is
/// written past the simulator), and the full check finds the day.
#[test]
fn sea_limit_rule_finds_a_registration_beyond_the_limit() {
    let mut w = World::new();
    // ΣНакл: top-up 200 on 12.03; ПН 10 × 100 (ПДВ 200) registered 13.03 → ΣНакл 0
    let ti = w.invoice("2026-03-10", &[(w.sugar, "10", "100")]);
    w.fund_sea("2026-03-12", "200");
    assert_eq!(w.submit(&ti, "2026-03-13")["status"], "REGISTERED");
    let clean = w.t.ok("integrity.start", json!({}));
    assert!(
        !clean.to_string().contains("vat.sea_limit_nonnegative"),
        "{clean:#}"
    );
    // One more ПН (ПДВ 20) marked registered on 13.03 behind the simulator → ΣНакл −20.
    let more = w.invoice("2026-03-11", &[(w.sugar, "1", "100")]);
    let more_id = id(&more["id"]);
    let org = w.org;
    engine::testing::unguarded(|| {
        // The posting wrote «не подано»: the state is moved past the simulator.
        w.t.conn.execute(
            "UPDATE pri_vat_erpn_statuses SET status = 'REGISTERED', submitted_at = '2026-03-13',
                    registered_at = '2026-03-13', reg_number = '9000000999', snapshot = '{}'
              WHERE doc_id = ?1 AND org_id = ?2 AND status = 'NOT_SUBMITTED'",
            rusqlite::params![more_id, org],
        )
    })
    .unwrap();
    let found = w.t.ok("integrity.start", json!({}));
    // A program defect (`BUG`): a violation in the full check.
    assert_eq!(found["ok"], false, "{found:#}");
    let f = found["violations"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["code"] == "vat.sea_limit_nonnegative")
        .unwrap_or_else(|| panic!("{found:#}"))
        .clone();
    assert!(
        f["message"]
            .as_str()
            .unwrap()
            .contains("ΣНакл на 13.03.2026 після реєстрації документів дня — -20,00"),
        "{f:#}"
    );
}

/// A tax invoice moved to another organization takes its ЄРПН row with it (`erpn::keep_in_step`,
/// `ON CONFLICT … SET org_id`). The row leaves one organization and enters the other, so the write
/// is marked in the scope of both (`WriteCtx::write_own`), and a reader of the module tables of the
/// organization it left sees the change too.
#[test]
fn a_tax_invoice_moved_to_another_organization_marks_both() {
    let mut w = World::new();
    let ti = w.invoice("2026-03-10", &[(w.sugar, "10", "100")]);
    let first = w.org;
    let second = w.t.org("ТОВ «Друга»");
    let sale =
        w.t.contract(second, engine::typed::Ref::new(w.buyer), "SALE");
    let mark = |w: &World, org: Id| -> Option<i64> {
        w.t.conn
            .query_row(
                "SELECT MAX(seq) FROM drv_core_change_marks WHERE org_id = ?1 AND class = 'Module:vat'",
                [org],
                |r| r.get(0),
            )
            .expect("the mark")
    };
    let before = mark(&w, first).expect("the posting marks its organization");
    assert_eq!(mark(&w, second), None);

    let mut moved = ti.clone();
    moved["org"] = json!(second);
    moved["header"]["contract"] = json!(sale);
    w.t.save_doc(moved, true);
    let row_org: Id =
        w.t.conn
            .query_row(
                "SELECT org_id FROM pri_vat_erpn_statuses WHERE doc_id = ?1",
                [ti["id"].as_str().expect("an id")],
                |r| r.get(0),
            )
            .expect("the row");
    assert_eq!(row_org, second, "the row moved with the document");
    assert!(mark(&w, second).is_some(), "the organization it entered");
    assert!(
        mark(&w, first) > Some(before),
        "the organization it left is marked too"
    );

    // Saved to the other organization without posting: the «не подано» row of the first one goes,
    // and the first one is marked as well.
    let ti2 = w.invoice("2026-03-11", &[(w.sugar, "5", "100")]);
    let before = mark(&w, first).expect("the posting marks its organization");
    let mut moved = ti2.clone();
    moved["org"] = json!(second);
    moved["header"]["contract"] = json!(sale);
    w.t.save_doc(moved, false);
    assert!(
        mark(&w, first) > Some(before),
        "saved unposted: the organization it left is marked too"
    );
}

/// The stored ЄРПН state of a document (`None`: no row).
fn stored_status(conn: &rusqlite::Connection, doc: &Value) -> Option<String> {
    use rusqlite::OptionalExtension;
    conn.query_row(
        "SELECT status FROM pri_vat_erpn_statuses WHERE doc_id = ?1",
        [doc["id"].as_str().expect("an id")],
        |r| r.get(0),
    )
    .optional()
    .expect("the state")
}

/// The violations of `vat.erpn_state_follows_posting` of `integrity.start`.
fn state_findings(w: &mut World) -> Vec<String> {
    let r = w.t.ok("integrity.start", json!({}));
    r["violations"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|f| f["code"] == "vat.erpn_state_follows_posting")
        .map(|f| f["message"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// Posting writes the state «не подано» in its transaction; unposting and the deletion mark remove
/// it, a submission moves it on, and a repost keeps the submission. Posting writes no receipt. The
/// rule `vat.erpn_state_follows_posting` finds a row lost, or left over, through a write that
/// bypasses the write API (`Integrity · Bug`).
#[test]
fn a_lost_or_stale_state_of_erpn_is_a_defect() {
    let mut w = World::new();
    let ti = w.invoice("2026-03-10", &[(w.sugar, "10", "100")]);
    assert_eq!(
        stored_status(&w.t.conn, &ti).as_deref(),
        Some("NOT_SUBMITTED")
    );
    // The registry shows it as not submitted; no receipt.
    let receipts = w.t.ok("vat.erpnReceipt.list", json!({"id": ti["id"]}));
    assert_eq!(receipts, json!([]), "{receipts:#}");
    assert_eq!(state_findings(&mut w), Vec::<String>::new());
    // Unposted: no state. Posted again: «не подано» again.
    w.t.ok("doc.unpost", json!({"id": ti["id"]}));
    assert_eq!(stored_status(&w.t.conn, &ti), None);
    w.post_json(&ti["id"]);
    assert_eq!(
        stored_status(&w.t.conn, &ti).as_deref(),
        Some("NOT_SUBMITTED")
    );
    // submitted: the repost of the unchanged document keeps the registration
    w.fund_sea("2026-03-12", "200");
    assert_eq!(w.submit(&ti, "2026-03-13")["status"], "REGISTERED");
    w.post_json(&ti["id"]);
    assert_eq!(stored_status(&w.t.conn, &ti).as_deref(), Some("REGISTERED"));
    let receipts = w.t.ok("vat.erpnReceipt.list", json!({"id": ti["id"]}));
    assert_eq!(receipts.as_array().map(Vec::len), Some(1), "{receipts:#}");
    assert_eq!(state_findings(&mut w), Vec::<String>::new());

    // A posted document whose state was lost by bypassing the write API.
    let other = w.invoice("2026-03-11", &[(w.sugar, "1", "100")]);
    let lost = other["id"].as_str().unwrap().to_string();
    engine::testing::unguarded(|| {
        w.t.conn.execute(
            "DELETE FROM pri_vat_erpn_statuses WHERE doc_id = ?1",
            [&lost],
        )
    })
    .unwrap();
    let found = state_findings(&mut w);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        found[0].contains("проведено, але стану в ЄРПН («не подано») немає"),
        "{found:?}"
    );
    // The repost writes it again.
    w.post_json(&other["id"]);
    assert_eq!(state_findings(&mut w), Vec::<String>::new());

    // «не подано» left on an unposted document
    w.t.ok("doc.unpost", json!({"id": other["id"]}));
    let org = w.org;
    engine::testing::unguarded(|| {
        w.t.conn.execute(
            "INSERT INTO pri_vat_erpn_statuses(doc_id, org_id, status, updated_at)
             VALUES (?1, ?2, 'NOT_SUBMITTED', '')",
            rusqlite::params![lost, org],
        )
    })
    .unwrap();
    let found = state_findings(&mut w);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        found[0].contains("не проведено, а стан у ЄРПН — «не подано»"),
        "{found:?}"
    );
    // A state of a submission is no «не подано»: the schema keeps the date of a submission from it,
    // and «не подано» from the data of a receipt.
    let bad = engine::testing::unguarded(|| {
        w.t.conn.execute(
            "UPDATE pri_vat_erpn_statuses SET submitted_at = '2026-03-13' WHERE doc_id = ?1",
            [&lost],
        )
    });
    assert!(bad.is_err(), "{bad:?}");
    let bad = engine::testing::unguarded(|| {
        w.t.conn.execute(
            "UPDATE pri_vat_erpn_statuses SET status = 'SUSPENDED' WHERE doc_id = ?1",
            [&lost],
        )
    });
    assert!(bad.is_err(), "{bad:?}");
}

/// Concurrency: the server writes a database from several connections, each call under the file's
/// write lock (`BEGIN IMMEDIATE`). Two postings, and a posting against a submission of the same
/// document, on two connections at once, lose no state: both postings leave «не подано», a repost
/// never takes a registration back, and an unposting against a submission ends in exactly one of
/// the two (the other is rejected), with a state that agrees.
#[test]
fn two_connections_lose_no_state_of_erpn() {
    let mut w = World::new();
    w.fund_sea("2026-03-10", "10000");
    let reposted = w.invoice("2026-03-10", &[(w.sugar, "1", "100")]);
    let unposted = w.invoice("2026-03-10", &[(w.sugar, "2", "100")]);
    let draft = |w: &mut World, qty: &str| {
        let doc = w.t.doc_json(
            "vat.tax_invoice",
            w.org,
            "2026-03-11",
            json!({"counterparty": w.buyer, "contract": w.sale, "firstEvent": "SHIPMENT"}),
            json!({"goods": [{"item": w.sugar, "qty": qty, "price": "100"}]}),
        );
        w.t.save_doc(doc, false)
    };
    let first = draft(&mut w, "3");
    let second = draft(&mut w, "4");
    let dir = tempfile::tempdir().expect("a temp dir in $TMPDIR");
    let path = dir.path().join("base.db");
    w.t.conn
        .execute("VACUUM INTO ?1", [path.to_str().expect("a path")])
        .expect("the base in a file");
    let app = w.t.app.clone();
    let mut a = app.open(&path).expect("the first connection");
    let mut b = app.open(&path).expect("the second connection");
    let call = |conn: &mut rusqlite::Connection, method: &str, params: Value| {
        app.call(conn, method, params).map(|(v, _)| v)
    };
    let barrier = std::sync::Barrier::new(2);
    let both = |a: &mut rusqlite::Connection,
                b: &mut rusqlite::Connection,
                fa: &(dyn Fn(&mut rusqlite::Connection) -> bool + Sync),
                fb: &(dyn Fn(&mut rusqlite::Connection) -> bool + Sync)| {
        std::thread::scope(|s| {
            let ta = s.spawn(|| {
                barrier.wait();
                fa(a)
            });
            let tb = s.spawn(|| {
                barrier.wait();
                fb(b)
            });
            (ta.join().unwrap(), tb.join().unwrap())
        })
    };
    // Two postings at once: both documents «не подано».
    let (pa, pb) = both(
        &mut a,
        &mut b,
        &|c| call(c, "doc.post", json!({"id": first["id"]})).is_ok(),
        &|c| call(c, "doc.post", json!({"id": second["id"]})).is_ok(),
    );
    assert!(pa && pb, "both postings: {pa} {pb}");
    // Reposts against the submission of the same document: the registration stays.
    let (_, submitted) = both(
        &mut a,
        &mut b,
        &|c| (0..3).all(|_| call(c, "doc.post", json!({"id": reposted["id"]})).is_ok()),
        &|c| {
            call(
                c,
                "vat.erpn.submit",
                json!({"id": reposted["id"], "date": "2026-03-12"}),
            )
            .is_ok_and(|r| r["status"] == "REGISTERED")
        },
    );
    assert!(submitted, "the submission");
    // An unposting against a submission: exactly one of them.
    let (unposted_ok, submitted_ok) = both(
        &mut a,
        &mut b,
        &|c| call(c, "doc.unpost", json!({"id": unposted["id"]})).is_ok(),
        &|c| {
            call(
                c,
                "vat.erpn.submit",
                json!({"id": unposted["id"], "date": "2026-03-12"}),
            )
            .is_ok()
        },
    );
    assert!(
        unposted_ok != submitted_ok,
        "unposted {unposted_ok}, submitted {submitted_ok}"
    );
    let raw = rusqlite::Connection::open(&path).expect("a raw connection");
    assert_eq!(
        stored_status(&raw, &first).as_deref(),
        Some("NOT_SUBMITTED")
    );
    assert_eq!(
        stored_status(&raw, &second).as_deref(),
        Some("NOT_SUBMITTED")
    );
    assert_eq!(
        stored_status(&raw, &reposted).as_deref(),
        Some("REGISTERED")
    );
    assert_eq!(
        stored_status(&raw, &unposted).as_deref(),
        if unposted_ok {
            None
        } else {
            Some("REGISTERED")
        }
    );
    // And the row rule agrees over the whole database.
    let found = call(&mut a, "integrity.start", json!({})).expect("integrity.start");
    assert!(
        !found.to_string().contains("vat.erpn_state_follows_posting"),
        "{found:#}"
    );
}

/// What organization A gets from reading its registered documents: the simulator's verdict on a
/// large tax invoice (the average of the registered ones in the earlier months, `history_average`)
/// and ΣНакл (`registered_by`), in a database with or without another VAT payer B that has large
/// registered tax invoices in the same months.
fn verdict_and_limit_of_a(with_other: bool) -> (Value, Value, Value) {
    let mut w = World::new();
    if with_other {
        let (a, a_sale) = (w.org, w.sale);
        let b = w.t.org("ТОВ «Інший платник»");
        w.sale = w.t.contract(b, engine::typed::Ref::new(w.buyer), "SALE");
        w.org = b;
        w.fund_sea("2026-01-05", "100000");
        for on in ["2026-01-12", "2026-02-12", "2026-03-02"] {
            let ti = w.invoice(on, &[(w.sugar, "100", "1000")]);
            assert_eq!(w.submit(&ti, on)["status"], "REGISTERED");
        }
        (w.org, w.sale) = (a, a_sale);
    }
    w.fund_sea("2026-01-05", "1000");
    let small = w.invoice("2026-02-10", &[(w.sugar, "1", "100")]);
    assert_eq!(w.submit(&small, "2026-02-11")["status"], "REGISTERED");
    let large = w.invoice("2026-03-10", &[(w.sugar, "10", "100")]);
    let r = w.submit(&large, "2026-03-11");
    let limit = w.t.ok(
        "vat.registrationLimit.get",
        json!({"org": w.org, "date": "2026-03-15"}),
    );
    (r["status"].clone(), r["reason"].clone(), limit)
}

/// Reads of registered documents are scoped to the organization (by the index of its states, not
/// every registered document of the database), and another organization's registered documents
/// change nothing in A's verdict or ΣНакл.
#[test]
fn the_registered_documents_of_another_organization_change_nothing() {
    let alone = verdict_and_limit_of_a(false);
    let with_other = verdict_and_limit_of_a(true);
    assert_eq!(alone, with_other);
}
