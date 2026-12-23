//! Tests of the print forms of the accounting registers, «Регістр обліку (наказ № 356)» and
//! «Головна книга»: titles in capitals, the month, the two-tier header, signatures, «ЖУРНАЛ
//! ЗАКІНЧЕНО» for journals, Журнал 1 with its statements, a page per account in the book.

use engine::prelude::*;
use engine::testing::TestApp;
use print::PrintModule;
use print::testing::{assert_numbers_whole, assert_text, count, render_report, report_source};

pub(crate) fn app() -> (TestApp, Id) {
    let mut t = TestApp::builder().platform(PrintModule).build();
    let org = t.catalog(
        "organization",
        "ТОВ «Регістри»",
        json!({"fullName": "Товариство з обмеженою відповідальністю «Регістри»", "edrpou": "12345678",
               "director": "Петренко Петро Петрович", "accountant": "Коваль Ганна Іванівна"}),
    );
    let alfa = t.counterparty("Альфа");
    for (date, entries) in [
        (
            "2026-03-03",
            json!([{"dr": "361", "drSub1": alfa, "cr": "701", "amount": "12000"}]),
        ),
        (
            "2026-03-05",
            json!([{"dr": "311", "cr": "361", "crSub1": alfa, "amount": "10000"}]),
        ),
        (
            "2026-03-10",
            json!([{"dr": "301", "cr": "311", "amount": "1000"}]),
        ),
        (
            "2026-03-12",
            json!([{"dr": "301", "cr": "401", "amount": "500"}]),
        ),
    ] {
        let mut doc = t.doc_json(
            "manual_operation",
            org,
            date,
            json!({}),
            json!({"entries": entries}),
        );
        doc["comment"] = json!("Тестова операція");
        t.save_doc(doc, true);
    }
    (t, org)
}

#[test]
fn journal_3_prints_the_form_with_signatures_and_the_closing_lines() {
    let (t, org) = app();
    let params = json!({"org": org, "from": "2026-03-01", "to": "2026-03-31", "form": "ZH3_1"});
    let src = report_source(&t, "register_356", params.clone(), None);
    assert_eq!(src.data["title"], "ЖУРНАЛ 3, розділ I");
    assert_eq!(src.data["period"], "за березень 2026 р.");
    assert_eq!(src.file_name, "Журнал 3, розділ I за березень 2026 р.pdf");
    // Three columns of accounts fit a portrait page, but the official form of a journal is
    // landscape.
    assert_eq!(src.data["frame"]["landscape"], true);
    assert!(src.data["frame"].get("paper").is_none());
    let form = render_report(&t, "register_356", params, None);
    assert_text(
        &form.text,
        &[
            "Товариство з обмеженою відповідальністю «Регістри», ЄДРПОУ 12345678",
            "ЖУРНАЛ 3, розділ I",
            "за березень 2026 р.",
            "Наказ Мінфіну № 356, п. 27",
            "Кредит рахунків",
            "10 000,00",
            "ЖУРНАЛ ЗАКІНЧЕНО",
            "Виконавець",
            "Головний бухгалтер",
            "Ганна КОВАЛЬ",
        ],
    );
    assert_numbers_whole(&form.pdf);
}

#[test]
fn journal_1_includes_its_statements_and_statements_have_no_closing_lines() {
    let (t, org) = app();
    let params = json!({"org": org, "from": "2026-03-01", "to": "2026-03-31", "form": "ZH1"});
    let form = render_report(&t, "register_356", params, None);
    // Ж1 (кредит 31 → Дт 30: 1 000,00) + В 1.1 (Дт 30: 1 500,00) + В 1.2 (Дт 31: 10 000,00)
    assert_text(
        &form.text,
        &["ЖУРНАЛ 1", "ВІДОМІСТЬ 1.1", "ВІДОМІСТЬ 1.2", "1 500,00"],
    );
    assert_eq!(count(&form.text, "ВІДОМІСТЬ 1.3"), 0);
    let v = render_report(
        &t,
        "register_356",
        json!({"org": org, "from": "2026-03-01", "to": "2026-03-31", "form": "V3_1"}),
        None,
    );
    assert_text(&v.text, &["ВІДОМІСТЬ 3.1", "Альфа", "Сальдо на кінець"]);
    assert_eq!(count(&v.text, "ЖУРНАЛ ЗАКІНЧЕНО"), 0);
}

#[test]
fn general_ledger_book_prints_a_page_per_account() {
    let (t, org) = app();
    let one = render_report(
        &t,
        "general_ledger",
        json!({"org": org, "from": "2026-01-01", "to": "2026-12-31", "account": "36"}),
        None,
    );
    assert_text(
        &one.text,
        &[
            "ГОЛОВНА КНИГА",
            "РАХУНОК 36",
            "за 2026 р.",
            "12 000,00",
            "Залишок",
        ],
    );
    let all = render_report(
        &t,
        "general_ledger",
        json!({"org": org, "from": "2026-01-01", "to": "2026-12-31"}),
        None,
    );
    // 30, 31, 36, 40, 70 — five accounts with turnovers, a page each
    for a in [
        "РАХУНОК 30",
        "РАХУНОК 31",
        "РАХУНОК 36",
        "РАХУНОК 40",
        "РАХУНОК 70",
    ] {
        assert_eq!(count(&all.text, a), 1, "{a}");
    }
    assert!(all.page_texts.len() >= 5);
}
