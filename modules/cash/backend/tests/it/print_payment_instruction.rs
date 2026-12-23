//! «Платіжна інструкція» (`cash.payment_instruction`): payer and payee by operation, codes, IBANs,
//! banks, the amount in words, the purpose with the VAT clause, currency payments, drafts.
//! Expected values are computed by hand in the comments.

use crate::common::*;
use engine::prelude::*;
use pretty_assertions::assert_eq;
use print::testing::{assert_text, document_source, render_document};

/// The supplier's IBAN as entered in the document: МФО 322313 is АТ «Укрексімбанк».
const PAYEE_IBAN: &str = "UA213223130000026007233566001";

fn supplier_payment(f: &mut Fx, post: bool) -> Id {
    f.open_money("50000.00", "0");
    f.purchase("2026-03-02", "1200.00");
    let doc = f.money(
        "cash.bank_payment",
        "2026-03-10",
        json!({"operation": "SUPPLIER_PAYMENT", "counterparty": f.supplier,
               "contract": f.purchase, "amount": "1200.00", "extNumber": "157",
               "counterpartyIban": PAYEE_IBAN,
               "purpose": "Оплата за товар згідно з рахунком № 15 від 01.03.2026"}),
    );
    let v = f.t.save_doc(doc, post);
    id(&v["id"])
}

#[test]
fn supplier_payment_data() {
    let mut f = Fx::print();
    let doc = supplier_payment(&mut f, true);
    let src = document_source(&f.t, doc, None);
    // The number of the payment document, as entered in the document.
    assert_eq!(src.file_name, "Платіжна інструкція 157 від 10.03.2026.pdf");
    let d = &src.data;
    assert_eq!(d["number"], "157");
    assert_eq!(d["date"], "10.03.2026");
    assert_eq!(
        d["payer"],
        json!({"name": "Товариство з обмеженою відповідальністю «Тест»", "code": ORG_EDRPOU,
               "iban": ORG_IBAN, "bank": "АТ «Демо Банк»"})
    );
    assert_eq!(
        d["payee"],
        json!({"name": "ТОВ «Постачальник»", "code": "42000001", "iban": PAYEE_IBAN,
               "bank": "АТ «Укрексімбанк»"})
    );
    assert_eq!(d["amount"], "1 200,00");
    assert_eq!(d["words"], "Одна тисяча двісті гривень 00 копійок");
    // VAT 20 % inside 1 200,00: 1 200 × 20 / 120 = 200,00
    assert_eq!(
        d["purpose"],
        "Оплата за товар згідно з рахунком № 15 від 01.03.2026, у т. ч. ПДВ 20 % — 200,00 грн"
    );
    assert_eq!(
        d["signatures"],
        json!([
            ["Керівник", "Олег БОНДАРЕНКО"],
            ["Головний бухгалтер", "Марія ШЕВЧЕНКО"]
        ])
    );
    assert_eq!(d["frame"]["watermark"], Value::Null);
    assert_eq!(
        d["frame"]["footer"],
        "Платіжна інструкція № 157 від 10.03.2026"
    );
}

#[test]
fn supplier_payment_pdf() {
    let mut f = Fx::print();
    let doc = supplier_payment(&mut f, true);
    let form = render_document(&f.t, doc, Some("cash.payment_instruction"));
    assert_eq!(form.pages, 1);
    assert_text(
        &form.text,
        &[
            "ПЛАТІЖНА ІНСТРУКЦІЯ № 157",
            "Дата складання",
            "10.03.2026",
            "Дата валютування",
            "Платник",
            "Товариство з обмеженою відповідальністю «Тест»",
            "Код платника",
            ORG_EDRPOU,
            "Рахунок платника",
            ORG_IBAN,
            "Надавач платіжних послуг платника",
            "АТ «Демо Банк»",
            "1 200,00",
            "Отримувач",
            "ТОВ «Постачальник»",
            "Код отримувача",
            "42000001",
            "Рахунок отримувача",
            PAYEE_IBAN,
            "Надавач платіжних послуг отримувача",
            "АТ «Укрексімбанк»",
            "Сума словами",
            "Одна тисяча двісті гривень 00 копійок",
            "Призначення платежу",
            "у т. ч. ПДВ 20 % — 200,00 грн",
            "Підписи платника",
            "Олег БОНДАРЕНКО",
            "Марія ШЕВЧЕНКО",
            "М. П.",
            "Відмітки надавача платіжних послуг платника",
        ],
    );
    assert_eq!(form.pdf, render_document(&f.t, doc, None).pdf);
}

#[test]
fn draft_instruction_has_the_watermark() {
    let mut f = Fx::print();
    let doc = supplier_payment(&mut f, false);
    let form = render_document(&f.t, doc, None);
    assert_eq!(form.data()["frame"]["watermark"], "НЕ ПРОВЕДЕНО");
    // The entered number of the payment document.
    assert_eq!(form.data()["number"], "157");
    assert_text(&form.text, &["НЕ ПРОВЕДЕНО"]);
}

#[test]
fn payees_by_operation() {
    let mut f = Fx::print();
    f.open_money("50000.00", "0");
    // Salary to the employee's card account: the РНОКПП is the payee code.
    let salary = f.post(
        "cash.bank_payment",
        "2026-03-05",
        json!({"operation": "SALARY_PAYMENT", "employee": f.employee, "amount": "8000.00",
               "counterpartyIban": PAYEE_IBAN, "purpose": "Заробітна плата за лютий 2026 р."}),
    );
    let d = document_source(&f.t, salary, None).data;
    assert_eq!(
        d["payee"],
        json!({"name": "Іваненко Іван Іванович", "code": EMPLOYEE_RNOKPP, "iban": PAYEE_IBAN,
               "bank": "АТ «Укрексімбанк»"})
    );
    assert_eq!(d["number"], "СР-000001");
    // No VAT on salary: the purpose is printed as entered.
    assert_eq!(d["purpose"], "Заробітна плата за лютий 2026 р.");
    assert_eq!(d["words"], "Вісім тисяч гривень 00 копійок");

    // VAT account top-up: the organization pays into its own СЕА account.
    let topup = f.post(
        "cash.bank_payment",
        "2026-03-06",
        json!({"operation": "VAT_ACCOUNT_TOPUP", "targetBankAccount": f.sea,
               "amount": "3000.00", "purpose": "Поповнення рахунку в системі електронного адміністрування ПДВ"}),
    );
    let d = document_source(&f.t, topup, None).data;
    assert_eq!(
        d["payee"],
        json!({"name": "Товариство з обмеженою відповідальністю «Тест»", "code": ORG_EDRPOU,
               "iban": SEA_IBAN, "bank": ""})
    );
    assert_eq!(d["payer"]["iban"], ORG_IBAN);
}

#[test]
fn currency_payment_to_a_nonresident() {
    let mut f = Fx::print();
    let usd = f.t.currency("USD");
    let usd_acc = f.t.catalog(
        "bank_account",
        "Валютний рахунок USD",
        json!({"org": f.org, "iban": USD_IBAN, "bankName": "АТ «Демо Банк»", "currency": usd}),
    );
    f.t.set_rate("USD", "2026-03-01", "41.0000");
    let vendor = f.t.catalog(
        "counterparty",
        "Saigon Coffee Export Co., Ltd",
        json!({"kind": "NONRESIDENT"}),
    );
    let doc = f.money(
        "cash.bank_payment",
        "2026-03-12",
        json!({"bankAccount": usd_acc, "operation": "OTHER", "counterparty": vendor,
               "amount": "2500.00", "counterpartyIban": "VN81ABCD0000000123456789", "vatRate": "EXEMPT",
               "purpose": "50% prepayment under contract No. IMP-2026/01"}),
    );
    let v = f.t.save_doc(doc, false);
    let d = document_source(&f.t, id(&v["id"]), None).data;
    assert_eq!(d["currency"], "USD");
    assert_eq!(d["amount"], "2 500,00 USD");
    assert_eq!(d["words"], "Дві тисячі п'ятсот доларів США 00 центів");
    assert_eq!(d["payer"]["iban"], USD_IBAN);
    // A non-resident without a code: nine zeros.
    assert_eq!(d["payee"]["code"], "000000000");
    assert_eq!(d["payee"]["iban"], "VN81ABCD0000000123456789");
    assert_eq!(d["payee"]["bank"], "");
    // Not a settlement with a counterparty side: no VAT clause.
    assert_eq!(
        d["purpose"],
        "50% prepayment under contract No. IMP-2026/01"
    );
}

/// The Treasury account that receives the VAT for м. Київ as a whole, as seeded into the `tax`
/// catalog (`cash.tax_payees`; the list of ГУ ДПС у м. Києві, row «М.КИЇВ / 14060100»).
const VAT_PAYEE: &str = "ГУК у м.Києві/м.Київ/14060100";
const VAT_IBAN: &str = "UA208999980313050029000026001";
const TREASURY_KYIV_CODE: &str = "37993783";

#[test]
fn tax_payment_prints_the_treasury_payee_and_the_budget_purpose() {
    let mut f = Fx::print();
    f.open_money("50000.00", "0");
    let vat = f.id_of("tax", "vat");
    // With no counterparty and no purpose entered, the payee comes from the tax and the purpose is
    // generated.
    let doc = f.post_json(
        "cash.bank_payment",
        "2026-03-05",
        json!({"operation": "TAX_PAYMENT", "tax": vat, "amount": "1584.00"}),
    );
    // The VAT purpose names the previous month.
    let purpose = "101;ПДВ за лютий 2026 р.".to_string();
    assert_eq!(doc["header"]["purpose"], json!(purpose));
    let src = document_source(&f.t, id(&doc["id"]), None);
    let d = &src.data;
    assert_eq!(
        d["payee"],
        json!({"name": VAT_PAYEE, "code": TREASURY_KYIV_CODE, "iban": VAT_IBAN,
               "bank": "Казначейство України (ел. адм. подат.)"})
    );
    // A tax: no VAT clause.
    assert_eq!(d["purpose"], json!(purpose));
    assert_eq!(
        d["words"],
        "Одна тисяча п'ятсот вісімдесят чотири гривні 00 копійок"
    );
    let form = render_document(&f.t, id(&doc["id"]), None);
    assert_eq!(form.pages, 1);
    assert_text(
        &form.text,
        &[
            "ПЛАТІЖНА ІНСТРУКЦІЯ № СР-000001",
            "Отримувач",
            VAT_PAYEE,
            "Код отримувача",
            TREASURY_KYIV_CODE,
            "Рахунок отримувача",
            VAT_IBAN,
            "Надавач платіжних послуг отримувача",
            "Казначейство України (ел. адм. подат.)",
            "1 584,00",
            "Призначення платежу",
            &purpose,
        ],
    );
}

#[test]
fn tax_payment_to_a_counterparty_prints_the_counterparty() {
    let mut f = Fx::print();
    f.open_money("50000.00", "0");
    let authority = f.t.catalog(
        "counterparty",
        "ГУК у Київ.обл/Бучанська тг/11010100",
        json!({"kind": "LEGAL", "edrpou": "37955989", "iban": "UA328999980333169340000010786"}),
    );
    let pdfo = f.id_of("tax", "pdfo");
    let doc = f.post(
        "cash.bank_payment",
        "2026-03-20",
        json!({"operation": "TAX_PAYMENT", "tax": pdfo, "counterparty": authority,
               "amount": "100.00"}),
    );
    let d = document_source(&f.t, doc, None).data;
    assert_eq!(
        d["payee"],
        json!({"name": "ГУК у Київ.обл/Бучанська тг/11010100", "code": "37955989",
               "iban": "UA328999980333169340000010786",
               "bank": "Казначейство України (ел. адм. подат.)"})
    );
    // With no wage payment on the date, the PDFO, the military levy and the ESV all take the
    // previous month (with a wage payment that day, its month).
    assert_eq!(d["purpose"], json!("101;ПДФО за лютий 2026 р."));
}

/// The payee IBAN comes from the counterparty card and follows it until the accountant enters
/// another one.
#[test]
fn payee_iban_follows_the_counterparty_until_entered() {
    let mut f = Fx::print();
    let doc = f.money(
        "cash.bank_payment",
        "2026-01-15",
        json!({"operation": "CUSTOMER_REFUND", "counterparty": f.customer,
               "contract": f.sale, "amount": "100"}),
    );
    let mut r = f.t.ok("doc.recalculate", json!({"doc": doc}));
    assert_eq!(r["header"]["counterpartyIban"], CUSTOMER_IBAN);
    // another counterparty: its IBAN
    r["header"]["operation"] = json!("SUPPLIER_PAYMENT");
    r["header"]["counterparty"] = json!(f.supplier);
    r["header"]["contract"] = json!(f.purchase);
    let mut r = f.t.ok("doc.recalculate", json!({"doc": r}));
    assert_eq!(r["header"]["counterpartyIban"], SUPPLIER_IBAN);
    // An entered IBAN is kept.
    r["header"]["counterpartyIban"] = json!(PAYEE_IBAN);
    r["header"]["counterparty"] = json!(f.customer);
    r["header"]["operation"] = json!("CUSTOMER_REFUND");
    r["header"]["contract"] = json!(f.sale);
    let r = f.t.ok("doc.recalculate", json!({"doc": r}));
    assert_eq!(r["header"]["counterpartyIban"], PAYEE_IBAN);
    assert!(r["header"].get("counterpartyIbanAuto").is_none());
}

#[test]
fn generated_purpose_follows_the_document_until_edited() {
    let mut f = Fx::print();
    let pdfo = f.id_of("tax", "pdfo");
    let esv = f.id_of("tax", "esv");
    let doc = f.money(
        "cash.bank_payment",
        "2026-01-15",
        json!({"operation": "TAX_PAYMENT", "tax": pdfo, "amount": "10"}),
    );
    let mut r = f.t.ok("doc.recalculate", json!({"doc": doc}));
    // No payment of wages on 15.01: the previous month.
    assert_eq!(r["header"]["purpose"], json!("101;ПДФО за грудень 2025 р."));
    // With another tax, the generated text changes with it (ЄСВ: for the previous month).
    r["header"]["tax"] = json!(esv);
    let mut r = f.t.ok("doc.recalculate", json!({"doc": r}));
    assert_eq!(r["header"]["purpose"], json!("101;ЄСВ за грудень 2025 р."));
    // An edited purpose is kept.
    r["header"]["purpose"] = json!("101;ЄСВ за грудень 2025 р. (доплата)");
    r["header"]["tax"] = json!(pdfo);
    let r = f.t.ok("doc.recalculate", json!({"doc": r}));
    assert_eq!(
        r["header"]["purpose"],
        "101;ЄСВ за грудень 2025 р. (доплата)"
    );
    assert!(r["header"].get("purposeAuto").is_none());

    // Supplier payment: by the contract.
    let mut f = Fx::print();
    f.open_money("50000.00", "0");
    f.purchase("2026-03-02", "1200.00");
    let contract = f.t.catalog(
        "contract",
        "Постачання 2026",
        json!({"org": f.org, "counterparty": f.supplier, "kind": "PURCHASE",
               "number": "П-12", "date": "2025-12-15"}),
    );
    let pay = f.post_json(
        "cash.bank_payment",
        "2026-03-10",
        json!({"operation": "SUPPLIER_PAYMENT", "counterparty": f.supplier,
               "contract": contract, "amount": "1200.00"}),
    );
    // The generated purpose names the VAT in the amount as the print does: 1 200,00 × 20 / 120 =
    // 200,00.
    assert_eq!(
        pay["header"]["purpose"],
        "Оплата за товари (роботи, послуги) згідно з договором № П-12 від 15.12.2025, у т. ч. ПДВ 20 % — 200,00 грн"
    );
    // The payee IBAN comes from the counterparty card.
    assert_eq!(pay["header"]["counterpartyIban"], SUPPLIER_IBAN);
    let d = document_source(&f.t, id(&pay["id"]), None).data;
    // The print keeps a single VAT clause.
    assert_eq!(
        d["purpose"],
        "Оплата за товари (роботи, послуги) згідно з договором № П-12 від 15.12.2025, у т. ч. ПДВ 20 % — 200,00 грн"
    );
}

#[test]
fn payments_without_a_purpose_or_a_tax_payee_are_rejected() {
    let mut f = Fx::print();
    f.open_money("50000.00", "0");
    // «Інше списання» has no default purpose
    let err = f.post_err(
        "cash.bank_payment",
        "2026-03-10",
        json!({"operation": "OTHER", "corrAccount": "949", "amount": "10"}),
    );
    assert_eq!(err.data["messages"][0]["field"], "purpose");
    // A tax with no payee details and no counterparty.
    let local = f.t.catalog(
        "tax",
        "Податок на нерухоме майно",
        json!({"account": "641", "budgetCode": "18010100"}),
    );
    let err = f.post_err(
        "cash.bank_payment",
        "2026-03-10",
        json!({"operation": "TAX_PAYMENT", "tax": local, "amount": "10"}),
    );
    let messages = err.data["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 1, "{messages:?}");
    assert_eq!(messages[0]["field"], "counterparty");
    // A counterparty without an account is not enough either.
    let authority = f.t.catalog(
        "counterparty",
        "ГУК у м.Києві/м.Київ/18010100",
        json!({"kind": "LEGAL", "edrpou": "37993783"}),
    );
    let err = f.post_err(
        "cash.bank_payment",
        "2026-03-10",
        json!({"operation": "TAX_PAYMENT", "tax": local, "counterparty": authority,
               "amount": "10"}),
    );
    assert_eq!(err.data["messages"][0]["field"], "counterparty");
    // … with the account entered in the document it is
    f.post(
        "cash.bank_payment",
        "2026-03-10",
        json!({"operation": "TAX_PAYMENT", "tax": local, "counterparty": authority,
               "counterpartyIban": "UA108999980333119340000026001", "amount": "10"}),
    );
}
