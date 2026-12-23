//! «Прибутковий касовий ордер» (КО-1) and «Видатковий касовий ордер» (КО-2): data, rendering,
//! determinism, watermarks of drafts. Expected values are computed by hand in the comments.

use crate::common::*;
use engine::prelude::*;
use pretty_assertions::assert_eq;
use print::testing::{assert_text, count, document_source, render_document, run_of, text_runs};

/// A customer payment of 1 500,00 in cash against a sale of 1 200,00.
fn customer_payment(f: &mut Fx, post: bool) -> Id {
    f.sale("2026-03-02", "1200.00");
    let doc = f.money(
        "cash.receipt",
        "2026-03-10",
        json!({"operation": "CUSTOMER_PAYMENT", "counterparty": f.customer, "contract": f.sale,
               "amount": "1500.00", "receivedFrom": "Петренко Петро Петрович",
               "basis": "Оплата згідно з рахунком № РП-000005 від 02.03.2026",
               "attachment": "Рахунок № РП-000005"}),
    );
    let v = f.t.save_doc(doc, post);
    id(&v["id"])
}

#[test]
fn receipt_order_data() {
    let mut f = Fx::print();
    let doc = customer_payment(&mut f, true);
    let src = document_source(&f.t, doc, None);
    assert_eq!(
        src.file_name,
        "Прибутковий касовий ордер ПКО-000001 від 10.03.2026.pdf"
    );
    let d = &src.data;
    assert_eq!(d["formCode"], "Типова форма № КО-1");
    assert_eq!(d["formRef"][0], "Додаток 2");
    assert_eq!(
        d["orgName"],
        "Товариство з обмеженою відповідальністю «Тест»"
    );
    assert_eq!(d["orgCode"], ORG_EDRPOU);
    assert_eq!(d["number"], "ПКО-000001");
    assert_eq!(d["date"], "«10» березня 2026 року");
    // The debt of the sale 1 200,00 is closed (Дт 301 Кт 361), the rest 1 500,00 − 1 200,00 =
    // 300,00 is an advance received (Дт 301 Кт 681).
    assert_eq!(
        d["lines"],
        json!([
            ["1", "361", "", "1 200,00", "", ""],
            ["2", "681", "", "300,00", "", ""],
        ])
    );
    assert_eq!(d["receivedFrom"], "Петренко Петро Петрович");
    assert_eq!(
        d["basis"],
        "Оплата згідно з рахунком № РП-000005 від 02.03.2026"
    );
    assert_eq!(d["attachment"], "Рахунок № РП-000005");
    assert_eq!(d["words"], "Одна тисяча п'ятсот гривень 00 копійок");
    // VAT 20 % inside the gross amount: 1 500,00 × 20 / 120 = 250,00
    assert_eq!(
        d["vatWords"],
        "у т. ч. ПДВ: двісті п'ятдесят гривень 00 копійок"
    );
    assert_eq!(d["figures"], "1 500 грн 00 коп.");
    assert_eq!(d["accountant"], "Шевченко М. П.");
    assert_eq!(d["cashier"], "Коваль І. П.");
    assert_eq!(d["frame"]["landscape"], true);
    assert_eq!(d["frame"]["watermark"], Value::Null);
}

#[test]
fn receipt_order_pdf_has_the_order_and_the_receipt() {
    let mut f = Fx::print();
    let doc = customer_payment(&mut f, true);
    let form = render_document(&f.t, doc, Some("cash.receipt_order"));
    assert_eq!(form.pages, 1);
    assert_text(
        &form.text,
        &[
            "Типова форма № КО-1",
            "Прибутковий касовий ордер № ПКО-000001",
            "від «10» березня 2026 року",
            "Ідентифікаційний код в Єдиному державному реєстрі",
            ORG_EDRPOU,
            "Кореспондуючий рахунок, субрахунок",
            "Код аналітичного рахунку",
            "Код цільового призначення",
            "361",
            "681",
            "1 200,00",
            "Квитанція",
            "до прибуткового касового ордера № ПКО-000001",
            "Петренко Петро Петрович",
            "1 500 грн 00 коп.",
            "Головний бухгалтер",
            "Одержав касир",
            "Шевченко М. П.",
            "Коваль І. П.",
            "ЛІНІЯ ВІДРІЗУ",
        ],
    );
    // The amount in words is printed on the order and on the receipt.
    assert_eq!(
        count(&form.text, "Одна тисяча п'ятсот гривень 00 копійок"),
        2
    );
    assert_eq!(count(&form.text, "Петренко Петро Петрович"), 2);
    // The default form of the type is КО-1, rendering is deterministic.
    assert_eq!(form.pdf, render_document(&f.t, doc, None).pdf);
}

#[test]
fn draft_orders_carry_the_watermark_and_planned_correspondence() {
    let mut f = Fx::print();
    let doc = customer_payment(&mut f, false);
    let form = render_document(&f.t, doc, None);
    assert_eq!(form.data()["frame"]["watermark"], "НЕ ПРОВЕДЕНО");
    assert_text(&form.text, &["НЕ ПРОВЕДЕНО"]);
    // The draft prints the correspondence its posting would make.
    assert_eq!(form.data()["lines"][0][1], "361");
    assert_eq!(form.data()["lines"][1][1], "681");
}

#[test]
fn receipt_without_a_person_prints_the_employee() {
    // A return of an accountable sum names the employee.
    let mut f = Fx::print();
    f.open_money("0", "5000.00");
    let issue = f.post(
        "cash.expense",
        "2026-03-03",
        json!({"operation": "ACCOUNTABLE_ISSUE", "employee": f.employee, "amount": "2000.00"}),
    );
    let ret = f.post(
        "cash.receipt",
        "2026-03-12",
        json!({"operation": "ACCOUNTABLE_RETURN", "employee": f.employee, "amount": "350.50"}),
    );
    let d = document_source(&f.t, ret, None).data;
    assert_eq!(d["receivedFrom"], "Іваненко Іван Іванович");
    // No basis entered: the operation.
    assert_eq!(d["basis"], "Повернення підзвітної суми");
    assert_eq!(d["lines"], json!([["1", "372", "", "350,50", "", ""]]));
    assert_eq!(d["words"], "Триста п'ятдесят гривень 50 копійок");
    assert_eq!(d["vatWords"], "");
    assert_eq!(d["figures"], "350 грн 50 коп.");

    // КО-2 of the issue
    let src = document_source(&f.t, issue, None);
    assert_eq!(
        src.file_name,
        "Видатковий касовий ордер ВКО-000001 від 03.03.2026.pdf"
    );
    assert_eq!(src.data["issuedTo"], "Іваненко Іван Іванович");
    assert_eq!(src.data["basis"], "Видача під звіт");
}

/// A payment order for office supplies: 1 800,00 in cash, Дт 92.
fn supplies(f: &mut Fx, post: bool) -> Id {
    f.open_money("0", "5000.00");
    let item = f.id_of("expense_item", "other");
    let doc = f.money(
        "cash.expense",
        "2026-03-11",
        json!({"operation": "OTHER", "amount": "1800.00", "corrAccount": "92", "corrSub1": item,
               "vatRate": "EXEMPT", "issuedTo": "Мельник Андрій Васильович",
               "basis": "Чек № 4471 ФОП Іваненко П. П. (канцтовари)",
               "attachment": "Чек № 4471 від 11.03.2026",
               "idDocument": "Паспорт громадянина України № 001234567, виданий 8012 12.05.2019, м. Київ"}),
    );
    let v = f.t.save_doc(doc, post);
    id(&v["id"])
}

#[test]
fn payment_order_data() {
    let mut f = Fx::print();
    let doc = supplies(&mut f, true);
    let d = document_source(&f.t, doc, None).data;
    assert_eq!(d["formCode"], "Типова форма № КО-2");
    assert_eq!(d["formRef"][0], "Додаток 3");
    assert_eq!(d["number"], "ВКО-000001");
    assert_eq!(d["date"], "«11» березня 2026 року");
    // № з/п | номер документа | дата складання | кор. рахунок | код аналітичного рахунку |
    // сума | код цільового призначення
    assert_eq!(
        d["lines"],
        json!([["1", "ВКО-000001", "11.03.2026", "92", "", "1 800,00", ""]])
    );
    assert_eq!(d["issuedTo"], "Мельник Андрій Васильович");
    assert_eq!(d["basis"], "Чек № 4471 ФОП Іваненко П. П. (канцтовари)");
    assert_eq!(d["words"], "Одна тисяча вісімсот гривень 00 копійок");
    // VAT-exempt: no VAT line
    assert_eq!(d["vatWords"], "");
    assert_eq!(d["director"], "Бондаренко О. І.");
    assert_eq!(d["accountant"], "Шевченко М. П.");
    assert_eq!(d["cashier"], "Коваль І. П.");
    assert_eq!(
        d["idDocument"],
        "Паспорт громадянина України № 001234567, виданий 8012 12.05.2019, м. Київ"
    );
    assert_eq!(d["frame"]["landscape"], false);
}

#[test]
fn payment_order_pdf() {
    let mut f = Fx::print();
    let doc = supplies(&mut f, true);
    let form = render_document(&f.t, doc, Some("cash.payment_order"));
    assert_eq!(form.pages, 1);
    assert_text(
        &form.text,
        &[
            "Типова форма № КО-2",
            "Видатковий касовий ордер № ВКО-000001",
            "від «11» березня 2026 року",
            ORG_EDRPOU,
            "Номер документа",
            "Дата складання",
            "1 800,00",
            "Видати",
            "Мельник Андрій Васильович",
            "Одна тисяча вісімсот гривень 00 копійок",
            "Керівник",
            "Бондаренко О. І.",
            "Головний бухгалтер",
            "Шевченко М. П.",
            "Підпис одержувача",
            "який засвідчує особу одержувача",
            "Видав касир",
            "Коваль І. П.",
        ],
    );
    assert_eq!(form.pdf, render_document(&f.t, doc, None).pdf);
}

#[test]
fn draft_payment_order_has_the_watermark() {
    let mut f = Fx::print();
    let doc = supplies(&mut f, false);
    let form = render_document(&f.t, doc, None);
    assert_eq!(form.data()["frame"]["watermark"], "НЕ ПРОВЕДЕНО");
    assert_text(&form.text, &["НЕ ПРОВЕДЕНО", "Видатковий касовий ордер"]);
}

#[test]
fn orders_are_the_default_forms_of_their_types() {
    let mut f = Fx::print();
    let receipt = customer_payment(&mut f, true);
    let forms = f.t.ok("print.form.list", json!({"document": receipt}));
    let defaults: Vec<&str> = forms
        .as_array()
        .unwrap()
        .iter()
        .filter(|x| x["default"] == true)
        .map(|x| x["code"].as_str().unwrap())
        .collect();
    assert_eq!(defaults, vec!["cash.receipt_order"]);
    let types = f.t.ok("meta.documentTypes", json!({}));
    let default_of = |code: &str| -> String {
        let ty = types
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["code"] == code)
            .unwrap();
        ty["printForms"]
            .as_array()
            .unwrap()
            .iter()
            .find(|x| x["default"] == true)
            .unwrap()["code"]
            .as_str()
            .unwrap()
            .to_string()
    };
    assert_eq!(default_of("cash.receipt"), "cash.receipt_order");
    assert_eq!(default_of("cash.expense"), "cash.payment_order");
    assert_eq!(default_of("cash.bank_payment"), "cash.payment_instruction");
    assert_eq!(default_of("cash.advance_report"), "cash.advance_report");
    assert_eq!(
        default_of("cash.currency_purchase"),
        "cash.currency_application"
    );
    assert_eq!(
        default_of("cash.currency_sale"),
        "cash.currency_application"
    );
    // Documents without their own form print the generic one.
    assert_eq!(default_of("cash.bank_receipt"), "generic_document");
    let reports = f.t.ok("meta.reports", json!({}));
    let book = reports
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["code"] == "cash.book")
        .unwrap();
    let book_default: Vec<&Value> = book["printForms"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|x| x["default"] == true)
        .collect();
    assert_eq!(book_default.len(), 1);
    assert_eq!(book_default[0]["code"], "cash.book_sheet");
}

#[test]
fn payment_order_prints_a_long_name_on_one_line_above_its_caption() {
    let mut f = Fx::print();
    // 57 characters: too long for a half-width cell next to the code box
    let long = "Товариство з обмеженою відповідальністю «Приклад» «Трейд»";
    let org = f.org;
    f.t.write(|ctx| {
        let mut data = ctx.catalog_item(&org)?.data;
        data.put("fullName", long);
        ctx.save_catalog_item(
            "organization",
            CatalogItemInput {
                id: Some(org),
                data: Some(data),
                ..Default::default()
            },
        )
    });
    let doc = supplies(&mut f, true);
    let form = render_document(&f.t, doc, Some("cash.payment_order"));
    assert_eq!(form.pages, 1);
    let runs = &text_runs(&form.pdf)[0];
    // The whole name is one run (one line), its caption is under it and the code box follows.
    let name = run_of(runs, long);
    let caption = run_of(runs, "(найменування підприємства/установи/організації)");
    let code = run_of(runs, ORG_EDRPOU);
    assert!(caption.y > name.y, "{caption:?} {name:?}");
    assert!(code.y > caption.y, "{code:?} {caption:?}");
}
