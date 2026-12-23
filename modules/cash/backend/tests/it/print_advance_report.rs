//! «Звіт про використання коштів, наданих на відрядження або під звіт» (`cash.advance_report` form,
//! Наказ Мінфіну № 841): the advance (previous remainder, sums received), spent, remainder or
//! overspending with the settling cash order, entries, the back side with the expenses, long
//! reports, drafts. Expected values are computed by hand in the comments.

use crate::common::*;
use engine::prelude::*;
use pretty_assertions::assert_eq;
use print::testing::{assert_text, count, document_source, render_document};

/// The trip of 02–04.03.2026: 6 000,00 issued, 5 100,00 spent, 900,00 returned.
fn trip(f: &mut Fx, post: bool) -> Id {
    f.open_money("0", "10000.00");
    f.post(
        "cash.expense",
        "2026-03-01",
        json!({"operation": "ACCOUNTABLE_ISSUE", "employee": f.employee, "amount": "6000.00"}),
    );
    let doc = f.t.doc_json(
        "cash.advance_report",
        f.org,
        "2026-03-06",
        json!({"employee": f.employee,
               "purpose": "Відрядження до м. Львова: переговори з торговими мережами",
               "tripFrom": "2026-03-02", "tripTo": "2026-03-04", "perDiemRate": "500"}),
        json!({"expenses": [
            {"description": "Проживання в готелі «Львів» (2 ночі)", "docNumber": "Р-118",
             "docDate": "2026-03-04", "expense": {"account": "92"}, "amount": "2400.00"},
            {"description": "Пальне А-95, 20 л", "docNumber": "ФН-77", "docDate": "2026-03-03",
             "expense": {"account": "92"}, "counterparty": f.supplier, "amount": "1200.00",
             "vatAmount": "200.00"},
        ]}),
    );
    let v = f.t.save_doc(doc, post);
    let rid = id(&v["id"]);
    if post {
        // The unspent 900,00 are returned to the cash desk on the same day.
        f.post(
            "cash.receipt",
            "2026-03-06",
            json!({"operation": "ACCOUNTABLE_RETURN", "employee": f.employee, "amount": "900.00"}),
        );
    }
    rid
}

#[test]
fn advance_report_data() {
    let mut f = Fx::print();
    let doc = trip(&mut f, true);
    let src = document_source(&f.t, doc, None);
    assert_eq!(src.file_name, "Авансовий звіт АЗ-000001 від 06.03.2026.pdf");
    let d = &src.data;
    assert_eq!(d["formRef"][2], "28 вересня 2015 року № 841");
    assert_eq!(d["number"], "АЗ-000001");
    assert_eq!(d["date"], "«06» березня 2026 року");
    assert_eq!(
        d["orgName"],
        "Товариство з обмеженою відповідальністю «Тест»"
    );
    assert_eq!(d["orgCode"], ORG_EDRPOU);
    assert_eq!(d["person"], "Іваненко Іван Іванович");
    assert_eq!(d["personCode"], EMPLOYEE_RNOKPP);
    // The back of the form (наказ Мінфіну № 841) has only the signature, no name line.
    assert!(d.get("personShort").is_none());
    // There is no earlier advance; 6 000,00 were received under ВКО-000001.
    assert_eq!(d["previous"], "");
    assert_eq!(d["previousOverspent"], "");
    assert_eq!(
        d["received"],
        json!([
            [
                "з каси, видатковий касовий ордер № ВКО-000001 від 01.03.2026",
                "6 000,00"
            ],
            ["", ""],
            ["", ""],
        ])
    );
    assert_eq!(d["receivedTotal"], "6 000,00");
    // spent: hotel 2 400,00 + fuel 1 200,00 + per diem 3 days × 500,00 = 1 500,00 → 5 100,00
    assert_eq!(d["spent"], "5 100,00");
    // Remainder 6 000,00 − 5 100,00 = 900,00.
    assert_eq!(d["remainder"], "900,00");
    assert_eq!(d["overspent"], "");
    assert_eq!(d["approved"], "5 100,00");
    assert_eq!(d["approvedWords"], "П'ять тисяч сто гривень 00 копійок");
    // Entries: 92 takes 2 400,00 + (1 200,00 − 200,00) + 1 500,00 = 4 900,00; VAT 200,00 goes to
    // 644.
    assert_eq!(
        d["entries"],
        json!([["92", "372", "4 900,00"], ["644", "372", "200,00"]])
    );
    assert_eq!(d["attachments"], "2 документи");
    assert_eq!(
        d["settle"],
        json!({"kind": "remainder", "amount": "900,00", "document": "касовий ордер",
               "number": "ПКО-000001", "date": "06.03.2026"})
    );
    assert_eq!(
        d["lines"],
        json!([
            [
                "1",
                "04.03.2026",
                "Проживання в готелі «Львів» (2 ночі); документ № Р-118",
                "2 400,00",
                "92"
            ],
            [
                "2",
                "03.03.2026",
                "Пальне А-95, 20 л; ТОВ «Постачальник»; документ № ФН-77; у т. ч. ПДВ 200,00",
                "1 200,00",
                "92"
            ],
            [
                "3",
                "04.03.2026",
                "Добові за період 02.03.2026 – 04.03.2026: 3 дн. × 500,00 грн",
                "1 500,00",
                "92"
            ],
        ])
    );
    assert_eq!(d["total"], "5 100,00");
    // The front of the form (наказ Мінфіну № 841) asks for «(прізвище, ім'я, по батькові (за
    // наявності))», that is, full names (a requirement of the form); the back has no name line.
    assert_eq!(d["director"], "Бондаренко Олег Іванович");
    assert_eq!(d["accountant"], ACCOUNTANT);
    assert!(d.get("personShort").is_none());
}

#[test]
fn advance_report_pdf_has_both_sides() {
    let mut f = Fx::print();
    let doc = trip(&mut f, true);
    let form = render_document(&f.t, doc, Some("cash.advance_report"));
    // лицьовий і зворотний бік
    assert_eq!(form.pages, 2);
    assert_text(
        &form.page_texts[0],
        &[
            "Наказ Міністерства фінансів України",
            "28 вересня 2015 року № 841",
            "Звіт про використання коштів / електронних грошей, виданих на відрядження або під звіт",
            "№ АЗ-000001 від «06» березня 2026 року",
            "Найменування податкового агента",
            ORG_EDRPOU,
            "Іваненко Іван Іванович",
            EMPLOYEE_RNOKPP,
            "Призначення авансу",
            "Відрядження до м. Львова",
            "Залишок попереднього авансу",
            "Одержано (від кого, № та дата)",
            "з каси, видатковий касовий ордер № ВКО-000001 від 01.03.2026",
            "Усього отримано",
            "Витрачено",
            "5 100,00",
            "900,00",
            "4 900,00",
            "Звіт затверджено в сумі:",
            "П'ять тисяч сто гривень 00 копійок",
            "2 документи",
            "Залишок унесений",
            "ПКО-000001",
            "Сума податку",
            "Головний бухгалтер (особа, відповідальна за ведення бухгалтерського обліку)",
            "Шевченко Марія Петрівна",
            "З розрахунком ознайомлений:",
        ],
    );
    // The signature captions match the printed names: full names on the front side, the the back
    // side: the signature alone (наказ Мінфіну № 841).
    let front = &form.page_texts[0];
    assert!(!front.contains("Шевченко М. П."), "{front}");
    assert_eq!(
        front.matches("Іваненко Іван Іванович").count(),
        2,
        "{front}"
    );
    assert!(!form.page_texts[1].contains("Іваненко Іван Іванович"));
    assert!(!form.page_texts[1].contains("Іваненко І. І."));
    assert_text(
        &form.page_texts[1],
        &[
            "Зворотний бік",
            "Дата документа",
            "Кому, за що і на підставі якого документа понесено витрати",
            "Дебет рахунка",
            "Проживання в готелі «Львів» (2 ночі); документ № Р-118",
            "Добові за період 02.03.2026 – 04.03.2026: 3 дн. × 500,00 грн",
            "Усього",
            "5 100,00",
        ],
    );
    assert_eq!(form.pdf, render_document(&f.t, doc, None).pdf);
}

#[test]
fn draft_report_has_the_watermark() {
    let mut f = Fx::print();
    let doc = trip(&mut f, false);
    let form = render_document(&f.t, doc, None);
    assert_eq!(form.data()["frame"]["watermark"], "НЕ ПРОВЕДЕНО");
    // The draft sees the issue, the entries are the planned ones.
    assert_eq!(form.data()["receivedTotal"], "6 000,00");
    assert_eq!(form.data()["entries"][0][2], "4 900,00");
    // Nothing is returned yet, so the settling document is left blank.
    assert_eq!(form.data()["settle"]["number"], "");
    assert_text(&form.text, &["НЕ ПРОВЕДЕНО"]);
}

#[test]
fn long_report_with_a_previous_remainder_and_overspending() {
    let mut f = Fx::print();
    f.open_money("0", "10000.00");
    f.post(
        "cash.expense",
        "2026-03-01",
        json!({"operation": "ACCOUNTABLE_ISSUE", "employee": f.employee, "amount": "1000.00"}),
    );
    // The first report spends 400,00, and the remaining 600,00 stay with the employee.
    f.t.post_doc(
        "cash.advance_report",
        f.org,
        "2026-03-02",
        json!({"employee": f.employee}),
        json!({"expenses": [{"description": "Поштові марки", "expense": {"account": "92"}, "amount": "400.00"}]}),
    );
    f.post(
        "cash.expense",
        "2026-03-03",
        json!({"operation": "ACCOUNTABLE_ISSUE", "employee": f.employee, "amount": "2000.00"}),
    );
    // 80 receipts × 37,50 = 3 000,00 (two pages of the back side)
    let rows: Vec<Value> = (1..=80)
        .map(|i| {
            json!({"description": format!("Канцелярські товари, чек № {i}"),
                   "docNumber": format!("Ч-{i:03}"), "docDate": "2026-03-09",
                   "expense": {"account": "92"}, "amount": "37.50"})
        })
        .collect();
    let report = f.t.post_doc(
        "cash.advance_report",
        f.org,
        "2026-03-10",
        json!({"employee": f.employee, "purpose": "Господарські потреби офісу"}),
        json!({"expenses": rows}),
    );
    // The overspending, 600,00 + 2 000,00 − 3 000,00 = −400,00, is paid out on the same day.
    f.post(
        "cash.expense",
        "2026-03-10",
        json!({"operation": "ACCOUNTABLE_ISSUE", "employee": f.employee, "amount": "400.00"}),
    );
    let form = render_document(&f.t, report, None);
    let d = form.data();
    assert_eq!(d["previous"], "600,00");
    assert_eq!(
        d["received"][0],
        json!([
            "з каси, видатковий касовий ордер № ВКО-000002 від 03.03.2026",
            "2 000,00"
        ])
    );
    assert_eq!(d["receivedTotal"], "2 000,00");
    assert_eq!(d["spent"], "3 000,00");
    assert_eq!(d["remainder"], "");
    assert_eq!(d["overspent"], "400,00");
    assert_eq!(d["attachments"], "80 документів");
    assert_eq!(
        d["settle"],
        json!({"kind": "overspent", "amount": "400,00", "document": "касовий ордер",
               "number": "ВКО-000003", "date": "10.03.2026"})
    );
    assert_eq!(d["approvedWords"], "Три тисячі гривень 00 копійок");
    assert_text(&form.page_texts[0], &["Перевитрата видана", "ВКО-000003"]);
    // The front page and at least two pages of the back side.
    assert!(form.pages >= 3, "pages: {}", form.pages);
    let header = "Кому, за що і на підставі якого документа понесено витрати";
    assert_eq!(count(&form.page_texts[0], header), 0);
    for (i, page) in form.page_texts.iter().enumerate().skip(1) {
        assert_eq!(
            count(page, header),
            1,
            "the header is repeated on page {}",
            i + 1
        );
        assert_text(page, &[&format!("Сторінка {} з {}", i + 1, form.pages)]);
    }
    assert_text(&form.text, &["Канцелярські товари, чек № 80", "3 000,00"]);
}
