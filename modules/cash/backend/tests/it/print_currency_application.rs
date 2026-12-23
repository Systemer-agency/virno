//! «Заява на купівлю (продаж) іноземної валюти» (`cash.currency_application`), the form for
//! «Купівля валюти» and «Продаж валюти»: the applicant, the currency, amounts in figures and words,
//! rates, the accounts to debit and credit, the commission, drafts. Expected values are computed by
//! hand.

use crate::common::*;
use engine::prelude::*;
use pretty_assertions::assert_eq;
use print::testing::{assert_text, document_source, render_document};

struct Cx {
    f: Fx,
    usd_acc: Id,
}

fn setup() -> Cx {
    let mut f = Fx::print();
    let usd = f.t.currency("USD");
    let usd_acc = f.t.catalog(
        "bank_account",
        "Валютний рахунок USD",
        json!({"org": f.org, "iban": USD_IBAN, "bankName": "АТ «Демо Банк»", "currency": usd}),
    );
    f.t.set_rate("USD", "2026-03-01", "41.0000");
    f.open_money("50000.00", "0");
    Cx { f, usd_acc }
}

fn purchase(cx: &mut Cx, post: bool) -> Id {
    let doc = cx.f.t.doc_json(
        "cash.currency_purchase",
        cx.f.org,
        "2026-03-10",
        json!({"bankAccount": cx.f.bank, "currencyAccount": cx.usd_acc,
               "currencyAmount": "1000", "commercialRate": "41.5", "commission": "100",
               "purpose": "Оплата за імпортним контрактом № IMP-2026/01 від 15.01.2026"}),
        json!({}),
    );
    let v = cx.f.t.save_doc(doc, post);
    id(&v["id"])
}

#[test]
fn purchase_application_data() {
    let mut cx = setup();
    let doc = purchase(&mut cx, true);
    let src = document_source(&cx.f.t, doc, None);
    assert_eq!(
        src.file_name,
        "Заява на купівлю іноземної валюти КВ-000001 від 10.03.2026.pdf"
    );
    let d = &src.data;
    assert_eq!(d["purchase"], true);
    assert_eq!(d["title"], "Заява на купівлю іноземної валюти");
    assert_eq!(d["number"], "КВ-000001");
    assert_eq!(d["date"], "«10» березня 2026 року");
    assert_eq!(d["bank"], "АТ «Демо Банк»");
    assert_eq!(d["applicant"]["code"], ORG_EDRPOU);
    assert_eq!(
        d["applicant"]["fullName"],
        "Товариство з обмеженою відповідальністю «Тест»"
    );
    assert_eq!(d["currencyCode"], "USD");
    assert_eq!(d["currencyNumeric"], "840");
    assert_eq!(d["currencyName"], "Долар США");
    assert_eq!(d["amount"], "1 000,00");
    assert_eq!(d["words"], "Одна тисяча доларів США 00 центів");
    assert_eq!(d["rate"], "41,5000");
    // 1 000,00 × 41,5000 = 41 500,00
    assert_eq!(d["uahAmount"], "41 500,00");
    assert_eq!(
        d["uahWords"],
        "Сорок одна тисяча п'ятсот гривень 00 копійок"
    );
    assert_eq!(d["commission"], "100,00");
    // Hryvnias are debited from the current account (МФО 300001 from the IBAN), the currency is
    // credited to the USD account; the commission is debited from the hryvnia account.
    assert_eq!(d["debitIban"], ORG_IBAN);
    assert_eq!(d["debitBank"], "АТ «Демо Банк», МФО 300001");
    assert_eq!(d["creditIban"], USD_IBAN);
    assert_eq!(d["feeIban"], ORG_IBAN);
    assert_eq!(
        d["purpose"],
        "Оплата за імпортним контрактом № IMP-2026/01 від 15.01.2026"
    );
    assert_eq!(
        d["signatures"],
        json!([
            ["Керівник", "Олег БОНДАРЕНКО"],
            ["Головний бухгалтер", "Марія ШЕВЧЕНКО"]
        ])
    );
}

#[test]
fn purchase_application_pdf() {
    let mut cx = setup();
    let doc = purchase(&mut cx, true);
    let form = render_document(&cx.f.t, doc, Some("cash.currency_application"));
    assert_eq!(form.pages, 1);
    assert_text(
        &form.text,
        &[
            "ЗАЯВА НА КУПІВЛЮ ІНОЗЕМНОЇ ВАЛЮТИ № КВ-000001",
            "від «10» березня 2026 року",
            "АТ «Демо Банк»",
            "Заявник",
            "Товариство з обмеженою відповідальністю «Тест»",
            "код за ЄДРПОУ 34554322",
            "Просимо купити іноземну валюту",
            "USD (840) — Долар США",
            "1 000,00 USD",
            "Одна тисяча доларів США 00 центів",
            "Курс купівлі, не вище",
            "41,5000",
            "41 500,00 грн",
            "Сорок одна тисяча п'ятсот гривень 00 копійок",
            "Оплата за імпортним контрактом",
            ORG_IBAN,
            USD_IBAN,
            "100,00 грн",
            "Керівник",
            "Олег БОНДАРЕНКО",
            "Головний бухгалтер",
            "Марія ШЕВЧЕНКО",
            "Відмітки банку",
        ],
    );
    assert_eq!(form.pdf, render_document(&cx.f.t, doc, None).pdf);
}

#[test]
fn sale_application_swaps_the_accounts() {
    let mut cx = setup();
    purchase(&mut cx, true);
    let doc = cx.f.t.doc_json(
        "cash.currency_sale",
        cx.f.org,
        "2026-03-20",
        json!({"currencyAccount": cx.usd_acc, "bankAccount": cx.f.bank,
               "currencyAmount": "500", "commercialRate": "41.8",
               "purpose": "Продаж залишку валюти після розрахунків за контрактом"}),
        json!({}),
    );
    let v = cx.f.t.save_doc(doc, true);
    let form = render_document(&cx.f.t, id(&v["id"]), None);
    let d = form.data();
    assert_eq!(d["purchase"], false);
    assert_eq!(d["number"], "ПРВ-000001");
    assert_eq!(d["words"], "П'ятсот доларів США 00 центів");
    // 500,00 × 41,8000 = 20 900,00
    assert_eq!(d["uahAmount"], "20 900,00");
    assert_eq!(d["debitIban"], USD_IBAN);
    assert_eq!(d["creditIban"], ORG_IBAN);
    assert_eq!(d["commission"], "");
    assert_text(
        &form.text,
        &[
            "ЗАЯВА НА ПРОДАЖ ІНОЗЕМНОЇ ВАЛЮТИ № ПРВ-000001",
            "Просимо продати іноземну валюту",
            "Курс продажу, не нижче",
            "41,8000",
            "20 900,00 грн",
            "згідно з тарифами банку",
        ],
    );
}

#[test]
fn draft_application_has_the_watermark() {
    let mut cx = setup();
    let doc = purchase(&mut cx, false);
    let form = render_document(&cx.f.t, doc, None);
    assert_eq!(form.data()["frame"]["watermark"], "НЕ ПРОВЕДЕНО");
    assert_text(&form.text, &["НЕ ПРОВЕДЕНО"]);
}
