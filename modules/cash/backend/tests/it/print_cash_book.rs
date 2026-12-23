//! «Вкладний аркуш касової книги» (`cash.book_sheet`, КО-4) printed from the report «Касова
//! книга»: a sheet per day with the opening balance, the documents, the day totals and the
//! closing balance, both parts (the sheet and «Звіт касира»), page numbers from the start of the
//! year, the sheet count of the month, long days, an empty period. Expected values are computed
//! by hand in the comments.

use crate::common::*;
use engine::prelude::*;
use pretty_assertions::assert_eq;
use print::testing::{assert_text, count, render_report, report_source};

/// Opening balance 5 000,00 on 28.02; 02.03: +10 000,00 from the bank, −1 800,00 supplies;
/// 05.03: −2 000,00 issued to the employee; 10.03: +350,50 returned.
fn march(f: &mut Fx) {
    f.open_money("0", "5000.00");
    f.post(
        "cash.receipt",
        "2026-03-02",
        json!({"operation": "BANK_WITHDRAWAL", "amount": "10000.00",
               "receivedFrom": "Шевченко Марія Петрівна",
               "basis": "Отримання готівки з поточного рахунку"}),
    );
    let item = f.id_of("expense_item", "other");
    f.post(
        "cash.expense",
        "2026-03-02",
        json!({"operation": "OTHER", "amount": "1800.00", "corrAccount": "92", "corrSub1": item,
               "vatRate": "EXEMPT", "issuedTo": "Мельник Андрій Васильович"}),
    );
    f.post(
        "cash.expense",
        "2026-03-05",
        json!({"operation": "ACCOUNTABLE_ISSUE", "employee": f.employee, "amount": "2000.00"}),
    );
    f.post(
        "cash.receipt",
        "2026-03-10",
        json!({"operation": "ACCOUNTABLE_RETURN", "employee": f.employee, "amount": "350.50"}),
    );
}

fn params(f: &Fx, from: &str, to: &str) -> Value {
    json!({"org": f.org, "cashDesk": f.cash, "from": from, "to": to})
}

#[test]
fn sheets_per_day_data() {
    let mut f = Fx::print();
    march(&mut f);
    let src = report_source(
        &f.t,
        "cash.book",
        params(&f, "2026-03-01", "2026-03-31"),
        None,
    );
    assert_eq!(
        src.file_name,
        "Касова книга Основна каса, 01.03.2026 – 31.03.2026.pdf"
    );
    let d = &src.data;
    assert_eq!(d["formCode"], "Типова форма № КО-4");
    assert_eq!(d["formRef"][0], "Додаток 5");
    assert_eq!(d["orgCode"], ORG_EDRPOU);
    assert_eq!(d["desk"], "Основна каса");
    assert_eq!(d["cashier"], "Коваль І. П.");
    assert_eq!(d["receiptTitle"], "Надходження");
    let days = d["days"].as_array().unwrap();
    assert_eq!(days.len(), 3);
    // 02.03: 5 000,00 + 10 000,00 − 1 800,00 = 13 200,00; the first sheet of the year (the
    // opening balance of 28.02 is not a cash operation)
    assert_eq!(
        days[0],
        json!({
            "date": "«02» березня 2026 року",
            "page": "1",
            "opening": "5 000,00",
            "rows": [
                ["ПКО-000001", "Шевченко Марія Петрівна", "333", "10 000,00", ""],
                ["ВКО-000001", "Мельник Андрій Васильович", "92", "", "1 800,00"],
            ],
            "receipt": "10 000,00",
            "expense": "1 800,00",
            "closing": "13 200,00",
            "receiptDocs": "1 (один)",
            "expenseDocs": "1 (один)",
            "separate": false,
            "notes": [],
        })
    );
    // 05.03: 13 200,00 − 2 000,00 = 11 200,00
    assert_eq!(days[1]["page"], "2");
    assert_eq!(days[1]["opening"], "13 200,00");
    assert_eq!(
        days[1]["rows"],
        json!([[
            "ВКО-000002",
            "Іваненко Іван Іванович",
            "372",
            "",
            "2 000,00"
        ]])
    );
    assert_eq!(days[1]["receipt"], "0,00");
    assert_eq!(days[1]["closing"], "11 200,00");
    assert_eq!(days[1]["receiptDocs"], "0 (нуль)");
    // 10.03: 11 200,00 + 350,50 = 11 550,50; the last sheet of March: 3 sheets
    assert_eq!(days[2]["page"], "3");
    assert_eq!(days[2]["closing"], "11 550,50");
    assert_eq!(
        days[2]["notes"],
        json!(["Кількість аркушів касової книги за березень 2026 р.: 3 (три)"])
    );
}

#[test]
fn page_numbers_count_from_the_start_of_the_year() {
    let mut f = Fx::print();
    march(&mut f);
    // The period starts after the first sheet: 05.03 is still the 2nd page.
    let d = report_source(
        &f.t,
        "cash.book",
        params(&f, "2026-03-05", "2026-03-20"),
        None,
    )
    .data;
    let days = d["days"].as_array().unwrap();
    assert_eq!(days.len(), 2);
    assert_eq!(days[0]["page"], "2");
    assert_eq!(days[0]["opening"], "13 200,00");
    assert_eq!(days[1]["page"], "3");
    // The period ends before the end of March: no sheet count yet.
    assert_eq!(days[1]["notes"], json!([]));
}

#[test]
fn sheets_pdf() {
    let mut f = Fx::print();
    march(&mut f);
    let p = params(&f, "2026-03-01", "2026-03-31");
    let form = render_report(&f.t, "cash.book", p.clone(), Some("cash.book_sheet"));
    // a page per day
    assert_eq!(form.pages, 3);
    let first = &form.page_texts[0];
    assert_text(
        first,
        &[
            "Типова форма № КО-4",
            ORG_EDRPOU,
            "Каса за «02» березня 2026 року",
            "Сторінка 1",
            "ВКЛАДНИЙ АРКУШ КАСОВОЇ КНИГИ",
            "ЗВІТ КАСИРА",
            "ЛІНІЯ ВІДРІЗУ",
            "Номер документа",
            "Від кого отримано чи кому видано",
            "Номер кореспондуючого рахунку, субрахунку",
            "Залишок на початок дня",
            "Разом за день",
            "Залишок на кінець дня",
            "у тому числі на зарплату",
            "Шевченко Марія Петрівна",
            "13 200,00",
            "Касир",
            "Коваль І. П.",
            "Записи в касовій книзі перевірив і документи в кількості 1 (один) прибуткових та 1 (один) видаткових одержав.",
            "Бухгалтер",
        ],
    );
    // Every sheet shows the approval reference of the form, as КО-1 and КО-2 do.
    for page in &form.page_texts {
        assert_text(
            page,
            &[
                "Додаток 5",
                "до Положення про ведення касових операцій",
                "у національній валюті в Україні",
                "(пункт 39 розділу IV)",
                "Типова форма № КО-4",
            ],
        );
    }
    // Both parts of the sheet show the same data.
    assert_eq!(count(first, "Каса за «02» березня 2026 року"), 2);
    assert_eq!(count(first, "Мельник Андрій Васильович"), 2);
    assert_text(
        &form.page_texts[2],
        &["Кількість аркушів касової книги за березень 2026 р.: 3 (три)"],
    );
    // The default form of the report; deterministic.
    assert_eq!(form.pdf, render_report(&f.t, "cash.book", p, None).pdf);
}

#[test]
fn long_day_spans_pages_with_the_header_repeated() {
    let mut f = Fx::print();
    f.open_money("0", "1000.00");
    // 60 receipts of 10,00 on one day
    for i in 1..=60 {
        f.post(
            "cash.receipt",
            "2026-03-16",
            json!({"operation": "OTHER", "amount": "10.00", "corrAccount": "703",
                   "vatRate": "EXEMPT", "receivedFrom": format!("Покупець № {i}")}),
        );
    }
    let form = render_report(
        &f.t,
        "cash.book",
        params(&f, "2026-03-16", "2026-03-16"),
        None,
    );
    let day = &form.data()["days"][0];
    // 1 000,00 + 60 × 10,00 = 1 600,00
    assert_eq!(day["receipt"], "600,00");
    assert_eq!(day["closing"], "1 600,00");
    assert_eq!(day["receiptDocs"], "60 (шістдесят)");
    // «Звіт касира» of a long day starts on a new page
    assert_eq!(day["separate"], true);
    assert!(form.pages >= 3, "pages: {}", form.pages);
    for (i, page) in form.page_texts.iter().enumerate() {
        assert!(
            count(page, "Від кого отримано чи кому видано") >= 1,
            "the table header is repeated on page {}",
            i + 1
        );
        assert_text(page, &[&format!("Сторінка {} з {}", i + 1, form.pages)]);
    }
    assert_eq!(count(&form.text, "Покупець № 60"), 2);
}

#[test]
fn empty_period_prints_a_note() {
    let mut f = Fx::print();
    march(&mut f);
    let form = render_report(
        &f.t,
        "cash.book",
        params(&f, "2026-04-01", "2026-04-30"),
        None,
    );
    assert_eq!(form.pages, 1);
    assert_text(
        &form.text,
        &["За період 01.04.2026 – 30.04.2026 касових операцій у касі «Основна каса» не було."],
    );
}

#[test]
fn a_day_of_ten_documents_fits_one_sheet_with_the_approval_reference() {
    let mut f = Fx::print();
    f.open_money("0", "1000.00");
    for i in 1..=10 {
        f.post(
            "cash.receipt",
            "2026-03-16",
            json!({"operation": "OTHER", "amount": "10.00", "corrAccount": "703",
                   "vatRate": "EXEMPT", "receivedFrom": format!("Покупець № {i}")}),
        );
    }
    // The whole month: the sheet also shows the number of sheets in March.
    let form = render_report(
        &f.t,
        "cash.book",
        params(&f, "2026-03-01", "2026-03-31"),
        None,
    );
    let day = &form.data()["days"][0];
    assert_eq!(day["separate"], false);
    // Both parts and the reference on one A4 page.
    assert_eq!(form.pages, 1);
    assert_text(
        &form.text,
        &[
            "(пункт 39 розділу IV)",
            "Кількість аркушів касової книги за березень 2026 р.: 1 (один)",
            "ВКЛАДНИЙ АРКУШ КАСОВОЇ КНИГИ",
            "ЗВІТ КАСИРА",
        ],
    );
    assert_eq!(count(&form.text, "Покупець № 10"), 2);
}
