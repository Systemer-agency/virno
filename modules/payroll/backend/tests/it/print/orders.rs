//! HR orders: П-1 (hire), П-3 (vacation with the calculation of the vacation pay), П-4
//! (dismissal with the compensation of unused vacation).

use engine::prelude::*;
use pretty_assertions::assert_eq;
use print::testing::{assert_text, document_source, overlapping_texts, render_document};

use super::common::*;

fn rows(v: &Value) -> Vec<Vec<String>> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|r| {
            r.as_array()
                .unwrap()
                .iter()
                .map(|c| c.as_str().unwrap().to_string())
                .collect()
        })
        .collect()
}

fn strs(v: &[&[&str]]) -> Vec<Vec<String>> {
    v.iter()
        .map(|r| r.iter().map(|c| c.to_string()).collect())
        .collect()
}

/// A long name, a position on two lines and a long enterprise name move the lines under them down,
/// and no caption is written over the next line.
#[test]
fn long_values_of_an_order_move_the_lines_under_them() {
    let mut t = app();
    let org = t.catalog(
        "organization",
        "ТОВ «Приклад Довга Назва»",
        json!({
            "fullName": "Товариство з обмеженою відповідальністю «Науково-виробниче \
                         об'єднання Приклад Довга Назва Підприємства»",
            "edrpou": EDRPOU,
            "taxSystem": "GENERAL",
            "director": "Нечай-Приклад-Довгопрізвищенко Олександра-Вікторія Костянтинівна",
        }),
    );
    let pos = position(
        &mut t,
        "Начальник відділу (комерційно-виробничого, з постачання та збуту продукції власного \
         виробництва й супутніх товарів)",
        "1210.1",
    );
    let emp = employee(
        &mut t,
        org,
        "0005",
        "Приклад-Довгопрізвищенко Олександра-Вікторія Костянтинівна",
        "3010000005",
        "12000",
        json!({}),
    );
    let doc = t.doc_json(
        "hr.hire",
        org,
        "2026-03-06",
        json!({"employee": emp, "startDate": "2026-03-09", "position": pos, "salary": "12000",
               "workRate": "1"}),
        json!({}),
    );
    let id = id_of(&t.save_doc(doc, true));
    let form = render_document(&t, id, None);
    assert_eq!(form.pages, 1);
    assert_text(
        &form.text,
        &["Приклад-Довгопрізвищенко", "прізвище, ім'я, по батькові"],
    );
    let overlapping = overlapping_texts(&form.pdf);
    assert!(overlapping.is_empty(), "{overlapping:#?}");
}

#[test]
fn hire_order_p1_has_requisites_terms_and_signatures() {
    let mut t = app();
    let org = org(&mut t);
    let pos = position(&mut t, "Водій автотранспортних засобів", "8322");
    let emp = employee(
        &mut t,
        org,
        "0005",
        "Кравчук Денис Олегович",
        "3010000005",
        "12000",
        json!({}),
    );
    let mut doc = t.doc_json(
        "hr.hire",
        org,
        "2026-03-06",
        json!({"employee": emp, "startDate": "2026-03-09", "position": pos, "salary": "12000",
               "workRate": "1"}),
        json!({}),
    );
    doc["comment"] = json!("Заява Кравчука Д. О. від 05.03.2026");
    let id = id_of(&t.save_doc(doc, true));

    let src = document_source(&t, id, None);
    assert_eq!(
        src.file_name,
        "Наказ про прийняття на роботу ПР-000001 від 06.03.2026.pdf"
    );
    let d = &src.data;
    // The reworked order is «after the sample of the standard form».
    assert_eq!(d["formRef"][0], "Форма № П-1");
    assert_eq!(d["formRef"][1], "(за зразком типової форми,");
    assert_eq!(d["formRef"][3], "від 05.12.2008 № 489)");
    assert_eq!(d["org"]["name"], ORG_FULL);
    assert_eq!(d["org"]["code"], EDRPOU);
    assert_eq!(d["number"], "ПР-000001");
    assert_eq!(d["date"], "06.03.2026");
    assert_eq!(d["employee"]["name"], "Кравчук Денис Олегович");
    assert_eq!(d["employee"]["tabNumber"], "0005");
    assert_eq!(d["employee"]["position"], "Водій автотранспортних засобів");
    assert_eq!(d["employee"]["positionCode"], "8322");
    assert_eq!(d["rnokpp"], "3010000005");
    assert_eq!(d["startDate"], "«09» березня 2026 р.");
    assert_eq!(d["employment"], "повна зайнятість");
    assert_eq!(d["salary"], "12 000,00 грн");
    assert_eq!(d["basis"], "Заява Кравчука Д. О. від 05.03.2026");
    assert_eq!(
        d["head"],
        json!({"position": "Директор", "name": "Олег БОНДАРЕНКО"})
    );
    assert_eq!(d["frame"]["watermark"], Value::Null);
    assert_eq!(
        d["frame"]["footer"],
        "Наказ про прийняття на роботу № ПР-000001 від 06.03.2026"
    );

    let form = render_document(&t, id, None);
    assert_eq!(form.pages, 1);
    assert_text(
        &form.text,
        &[
            "Форма № П-1",
            "(за зразком типової форми,",
            "наказ Держкомстату",
            "Код за ЄДРПОУ",
            EDRPOU,
            "ПР-000001",
            "06.03.2026",
            "НАКАЗ (РОЗПОРЯДЖЕННЯ)",
            "про прийняття на роботу",
            "Прийняти на роботу",
            "«09» березня 2026 р.",
            "Кравчук Денис Олегович",
            "Водій автотранспортних засобів, код за КП 8322",
            "повна зайнятість",
            "12 000,00 грн",
            "Керівник підприємства",
            "Директор",
            "Олег БОНДАРЕНКО",
            "З наказом (розпорядженням)",
            "підпис працівника",
            "Сторінка 1 з 1",
        ],
    );
    assert_eq!(form.pdf, render_document(&t, id, None).pdf);
}

#[test]
fn draft_hire_order_has_the_watermark_and_part_time_terms() {
    let mut t = app();
    let org = org(&mut t);
    let emp = employee(
        &mut t,
        org,
        "0006",
        "Савчук Ніна Іванівна",
        "3010000006",
        "10000",
        json!({}),
    );
    let doc = t.doc_json(
        "hr.hire",
        org,
        "2026-03-06",
        json!({"employee": emp, "startDate": "2026-03-10", "salary": "10000", "workRate": "0.5"}),
        json!({}),
    );
    let id = id_of(&t.save_doc(doc, false));
    let form = render_document(&t, id, Some("hr.hire_order"));
    assert_eq!(form.data()["frame"]["watermark"], "НЕ ПРОВЕДЕНО");
    assert_eq!(form.data()["employment"], "неповна зайнятість (0,5 ставки)");
    assert_text(
        &form.text,
        &["НЕ ПРОВЕДЕНО", "неповна зайнятість (0,5 ставки)"],
    );
}

/// Коваленко Ірина Петрівна, salary 20 000 since 01.01.2025, initial earnings of 20 000 for
/// each month 03.2025–02.2026.
fn veteran(t: &mut TestApp, org: Id, tab: &str, name: &str, salary: &str) -> Id {
    let emp = employee(
        t,
        org,
        tab,
        name,
        &format!("30100000{tab:0>2}"),
        salary,
        json!({"hireDate": "2025-01-01"}),
    );
    history(t, org, emp, "2025-03", "2026-02", salary);
    emp
}

#[test]
fn vacation_order_p3_with_the_average_and_the_accrual_by_months() {
    let mut t = app();
    let org = org(&mut t);
    let emp = veteran(&mut t, org, "01", "Коваленко Ірина Петрівна", "20000");
    let id = t.post_doc(
        "hr.vacation",
        org,
        "2026-03-25",
        json!({"employee": emp, "vacationKind": "ANNUAL", "startDate": "2026-03-30",
               "endDate": "2026-04-12"}),
        json!({}),
    );
    let src = document_source(&t, id, None);
    assert_eq!(
        src.file_name,
        "Наказ про надання відпустки ВД-000001 від 25.03.2026.pdf"
    );
    let d = &src.data;
    // The reworked order is «after the sample of the standard form».
    assert_eq!(d["formRef"][0], "Форма № П-3");
    assert_eq!(d["formRef"][1], "(за зразком типової форми,");
    assert_eq!(d["kind"], "щорічну основну відпустку");
    assert_eq!(d["forWorkYear"], true);
    // Employed since 01.01.2025, no vacation in 2025: the document takes the 14 days off the oldest
    // working year with a balance, 01.01.2025–31.12.2025 (24 days), and П-3 prints that year, not
    // the one that contains the start
    assert_eq!(d["workYear"], "з «01» січня 2025 р. по «31» грудня 2025 р.");
    assert_eq!(d["workYears"], json!([]));
    assert_eq!(d["days"], "14");
    assert_eq!(d["from"], "«30» березня 2026 р.");
    assert_eq!(d["to"], "«12» квітня 2026 р.");
    let c = &d["calc"];
    // Base period: the 12 months before March 2026; under martial law no holidays are excluded.
    assert_eq!(c["basePeriod"], "з 01.03.2025 по 28.02.2026");
    let months = rows(&c["months"]["rows"]);
    assert_eq!(months.len(), 13);
    assert_eq!(
        months[0],
        strs(&[&[
            "березень 2025 р.",
            "31",
            "0",
            "0",
            "31",
            "20 000,00",
            "20 000,00"
        ]])[0]
    );
    assert_eq!(
        months[11],
        strs(&[&[
            "лютий 2026 р.",
            "28",
            "0",
            "0",
            "28",
            "20 000,00",
            "20 000,00"
        ]])[0]
    );
    // 12 × 20 000 = 240 000 over 365 days (earned and counted: no bonuses counted in part)
    assert_eq!(
        months[12],
        strs(&[&["Разом", "365", "0", "0", "365", "240 000,00", "240 000,00"]])[0]
    );
    // 240 000 / 365 = 657,534… → 657,53 in the document; the sum comes from the unrounded value,
    // and the note says so with six digits, as the sick leave form does
    assert!(
        c["text"]
            .as_str()
            .unwrap_or_default()
            .contains("без округлення до копійки (657,534246…); у документі її показано як 657,53"),
        "{}",
        c["text"]
    );
    assert_eq!(
        c["lines"],
        json!([
            ["Заробіток за розрахунковий період", "240 000,00 грн"],
            ["Кількість днів розрахункового періоду", "365"],
            [
                "Середньоденна заробітна плата: 240 000,00 : 365",
                "657,53 грн"
            ],
        ])
    );
    // 240 000 / 365 × 14 = 9 205,479… → 9 205,48 in all (rounding the average first would give
    // 657,53 × 14 = 9 205,42); 30–31 March: 240 000 / 365 × 2 = 1 315,068… → 1 315,07; 1–12 April:
    // the rest 9 205,48 − 1 315,07 = 7 890,41 (rounding the average first would give 657,53 × 2 =
    // 1 315,06 and × 12 = 7 890,36). The daily average column shows the unrounded average of the
    // stored explanation: 657,534246 × 2 = 1 315,07, × 12 = 7 890,41, so the days multiplied by it
    // give the sum of the month
    let accruals = strs(&[
        &[
            "березень 2026 р.",
            "30.03.2026 – 31.03.2026",
            "2",
            "657,534246…",
            "1 315,07",
        ],
        &[
            "квітень 2026 р.",
            "01.04.2026 – 12.04.2026",
            "12",
            "657,534246…",
            "7 890,41",
        ],
        &["Разом", "", "14", "", "9 205,48"],
    ]);
    assert_eq!(rows(&c["accruals"]["rows"]), accruals);
    // PDFO 18% of 9 205,48 = 1 656,9864 → 1 656,99; military levy 5% = 460,274 → 460,27; to pay
    // 7 088,22
    assert_eq!(
        c["totals"],
        json!([
            ["Нарахована оплата відпустки", "9 205,48 грн"],
            ["Утримано ПДФО", "1 656,99 грн"],
            ["Утримано військовий збір", "460,27 грн"],
            ["До виплати", "7 088,22 грн"],
        ])
    );
    assert_eq!(c["signatures"][1]["name"], "Марія ШЕВЧЕНКО");

    let form = render_document(&t, id, None);
    assert_text(
        &form.text,
        &[
            "Форма № П-3",
            "(за зразком типової форми,",
            EDRPOU,
            "НАКАЗ (РОЗПОРЯДЖЕННЯ)",
            "про надання відпустки",
            "ВД-000001",
            "Коваленко Ірина Петрівна",
            "щорічну основну відпустку",
            "«30» березня 2026 р.",
            "«12» квітня 2026 р.",
            "Розрахунок заробітної плати за час відпустки",
            "240 000,00",
            "657,53 грн",
            "9 205,48",
            "7 088,22 грн",
            "Олег БОНДАРЕНКО",
            "Марія ШЕВЧЕНКО",
        ],
    );
    assert_eq!(form.pdf, render_document(&t, id, None).pdf);
    // A version saved before the program kept the explanations: the average is computed again, and
    // the column shows its unrounded value too, not the field rounded to the kopeck.
    let old = without_explanation(&t, id, "hr.vacation_order");
    assert_eq!(
        old.data["calc"]["recomputed"]
            .as_str()
            .is_some_and(|r| r.starts_with("Розрахунок відтворено на дату друку")),
        true
    );
    assert_eq!(rows(&old.data["calc"]["accruals"]["rows"]), accruals);
}

/// The source of a print form for the document `id` as a version that has no set of explanations
/// (saved before the program kept them).
fn without_explanation(t: &TestApp, id: Id, form: &str) -> PrintSource {
    t.read(|ctx: &ReadCtx<'_>| {
        let mut doc = ctx.document(&id)?;
        doc.version += 1000;
        let form = ctx.app().print_form_impl(form)?;
        form.build(&PrintCtx::new(*ctx), PrintInput::Document(&doc))
    })
}

#[test]
fn unpaid_vacation_order_has_no_calculation() {
    let mut t = app();
    let org = org(&mut t);
    let emp = veteran(&mut t, org, "02", "Гончар Петро Ілліч", "15000");
    let id = t.post_doc(
        "hr.vacation",
        org,
        "2026-03-10",
        json!({"employee": emp, "vacationKind": "UNPAID", "startDate": "2026-03-16",
               "endDate": "2026-03-18"}),
        json!({}),
    );
    let form = render_document(&t, id, None);
    let d = form.data();
    assert_eq!(
        d["kind"],
        "відпустку без збереження заробітної плати за згодою сторін (ст. 26 Закону України «Про відпустки»)"
    );
    // Not an annual vacation: no line «за період роботи» (ст. 6 ч. 1, ст. 10).
    assert_eq!(d["forWorkYear"], false);
    assert_eq!(d["workYear"], "");
    assert_eq!(d["days"], "3");
    assert_eq!(d["calc"], Value::Null);
    assert_eq!(form.pages, 1);
    assert!(!form.text.contains("Розрахунок заробітної плати"));
}

#[test]
fn dismissal_order_p4_with_the_compensation_of_unused_vacation() {
    let mut t = app();
    let org = org(&mut t);
    let emp = veteran(&mut t, org, "04", "Мельник Ольга Сергіївна", "16000");
    let id = t.post_doc(
        "hr.dismissal",
        org,
        "2026-03-31",
        json!({"employee": emp, "dismissalDate": "2026-03-31",
               "reason": "За власним бажанням, ст. 38 КЗпП України", "unusedVacationDays": 18}),
        json!({}),
    );
    let src = document_source(&t, id, None);
    assert_eq!(
        src.file_name,
        "Наказ про припинення трудового договору ЗВЛ-000001 від 31.03.2026.pdf"
    );
    let d = &src.data;
    // The reworked order is «after the sample of the standard form».
    assert_eq!(d["formRef"][0], "Форма № П-4");
    assert_eq!(d["formRef"][1], "(за зразком типової форми,");
    assert_eq!(d["dismissalDate"], "«31» березня 2026 р.");
    assert_eq!(d["reason"], "За власним бажанням, ст. 38 КЗпП України");
    assert_eq!(
        d["compensation"],
        "за 18 календарних днів невикористаної щорічної відпустки"
    );
    // No severance: the line of П-4 is empty, no section of its calculation.
    assert_eq!(d["severance"], "");
    let c = &d["calc"];
    assert_eq!(c["severance"], Value::Null);
    // 12 × 16 000 = 192 000 / 365 = 526,027… → 526,03
    assert_eq!(c["compensation"]["lines"][2][1], "526,03 грн");
    // 192 000 / 365 × 18 = 9 468,493… → 9 468,49 (rounding the average first would give 526,03 × 18
    // = 9 468,54); the formula shows the unrounded average of the stored explanation: 526,027397 ×
    // 18 = 9 468,493… → 9 468,49, so the product gives the compensation
    let result = json!([[
        "Компенсація за 18 календарних днів невикористаної відпустки: 526,027397… × 18",
        "9 468,49 грн"
    ]]);
    assert_eq!(c["compensation"]["result"], result);
    // Document totals: PDFO 18% = 1 704,3282 → 1 704,33; military levy 5% = 473,4245 → 473,42; to
    // pay 9 468,49 − 1 704,33 − 473,42 = 7 290,74
    assert_eq!(
        c["totals"],
        json!([
            ["Разом нараховано", "9 468,49 грн"],
            ["Утримано ПДФО", "1 704,33 грн"],
            ["Утримано військовий збір", "473,42 грн"],
            ["До виплати", "7 290,74 грн"],
        ])
    );
    let form = render_document(&t, id, None);
    assert_text(
        &form.text,
        &[
            "Форма № П-4",
            "(за зразком типової форми,",
            "про припинення трудового договору (контракту)",
            "ЗВЛ-000001",
            "Мельник Ольга Сергіївна",
            "За власним бажанням, ст. 38 КЗпП України",
            "Розрахунок компенсації за невикористану відпустку",
            "192 000,00",
            "9 468,49 грн",
            "7 290,74 грн",
            "Олег БОНДАРЕНКО",
        ],
    );
    assert_eq!(form.pdf, render_document(&t, id, None).pdf);
    // A version without the explanations: the average is computed again, with the same formula.
    let old = without_explanation(&t, id, "hr.dismissal_order");
    assert_eq!(old.data["calc"]["compensation"]["result"], result);
}
