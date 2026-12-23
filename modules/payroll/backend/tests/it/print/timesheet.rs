//! «Табель обліку використання робочого часу» (типова форма № П-5).

use engine::prelude::*;
use pretty_assertions::assert_eq;
use print::testing::{assert_text, count, document_source, render_document};

use super::common::*;

fn days(cells: &[(&str, &str)]) -> Value {
    Value::Array(cells.iter().map(|(c, h)| json!([c, h])).collect())
}

fn repeat(cell: (&'static str, &'static str), n: usize) -> Vec<(&'static str, &'static str)> {
    vec![cell; n]
}

#[test]
fn timesheet_p5_marks_every_day_with_its_code() {
    let mut t = app();
    let org = org(&mut t);
    let manager = position(&mut t, "Менеджер з постачання", "1224");
    let a = employee(
        &mut t,
        org,
        "0001",
        "Коваленко Ірина Петрівна",
        "3010000001",
        "20000",
        json!({"hireDate": "2025-01-01", "position": manager, "sickPayPercent": "100"}),
    );
    let b = employee(
        &mut t,
        org,
        "0002",
        "Петренко Андрій Васильович",
        "3010000002",
        "15000",
        json!({}),
    );
    t.post_doc(
        "hr.hire",
        org,
        "2026-03-06",
        json!({"employee": b, "startDate": "2026-03-09", "salary": "15000", "workRate": "1"}),
        json!({}),
    );
    t.post_doc(
        "payroll.sick_leave",
        org,
        "2026-03-25",
        json!({"employee": a, "startDate": "2026-03-23", "endDate": "2026-03-25"}),
        json!({}),
    );
    // March 2026 (martial law): 22 working days; Коваленко is sick 23–25 March (19 worked),
    // Петренко works from 9 March (17 scheduled) and was absent one day (16 worked)
    let id = t.post_doc(
        "hr.time_sheet",
        org,
        "2026-03-31",
        json!({"period": "2026-03"}),
        json!({"rows": [
            {"employee": a, "workedDays": 19},
            {"employee": b, "workedDays": 16, "note": "31.03 — неявка з дозволу керівника"},
        ]}),
    );
    let src = document_source(&t, id, None);
    assert_eq!(
        src.file_name,
        "Табель обліку використання робочого часу ТБ-000001 від 31.03.2026.pdf"
    );
    let d = &src.data;
    assert_eq!(d["frame"]["landscape"], true);
    assert_eq!(d["formRef"][0], "Типова форма № П-5");
    assert_eq!(d["org"]["code"], EDRPOU);
    assert_eq!(d["from"], "01.03.2026");
    assert_eq!(d["to"], "31.03.2026");
    assert_eq!(d["norm"], "Норма робочого часу: 22 робочі дні (176 год.)");

    let r = &d["rows"][0];
    assert_eq!(r["tabNumber"], "0001");
    // The column «П.І.Б.» of the form П-5: the full name.
    assert_eq!(r["name"], "Коваленко Ірина Петрівна");
    assert_eq!(r["position"], "Менеджер з постачання");
    // 1 March is a Sunday; a day off is an empty cell (П-5 has no code for it)
    let w = ("Р", "8");
    let off = ("", "");
    let mut first = vec![off];
    first.extend(repeat(w, 5));
    first.extend([off, off]);
    first.extend(repeat(w, 5));
    first.extend([off, off, ("Х", "")]);
    assert_eq!(r["first"], days(&first));
    let mut second = repeat(w, 5);
    second.extend([off, off]);
    second.extend(repeat(("ТН", ""), 3));
    second.extend([w, w, off, off, w, w]);
    assert_eq!(r["second"], days(&second));
    assert_eq!(r["half1"], json!({"days": "10", "hours": "80"}));
    assert_eq!(r["half2"], json!({"days": "9", "hours": "72"}));
    assert_eq!(r["days"], "19");
    assert_eq!(r["hours"], "152");
    assert_eq!(r["absent"], "ТН – 3");

    let r = &d["rows"][1];
    let mut first = repeat(("", ""), 8);
    first.extend(repeat(w, 5));
    first.extend([off, off, ("Х", "")]);
    assert_eq!(r["first"], days(&first));
    // The 17th scheduled day (31 March) was not worked: «І», the reason is in the note.
    let mut second = repeat(w, 5);
    second.extend([off, off]);
    second.extend(repeat(w, 5));
    second.extend([off, off, w, ("І", "")]);
    assert_eq!(r["second"], days(&second));
    assert_eq!(r["days"], "16");
    assert_eq!(r["hours"], "128");
    assert_eq!(r["absent"], "І – 1");
    assert_eq!(r["note"], "31.03 — неявка з дозволу керівника");
    assert_eq!(d["totalDays"], "35");
    assert_eq!(d["totalHours"], "280");
    assert_eq!(
        d["legend"],
        json!([
            "Р (01) — години роботи, передбачені правилами внутрішнього трудового розпорядку (графіком)",
            "ТН (26) — оплачувана тимчасова непрацездатність",
            "І (30) — інші причини неявок",
        ])
    );

    let form = render_document(&t, id, None);
    assert_eq!(form.pages, 1);
    assert_text(
        &form.text,
        &[
            "Типова форма № П-5",
            "Код за ЄДРПОУ",
            EDRPOU,
            "ТАБЕЛЬ",
            "обліку використання робочого часу за березень 2026 р.",
            "ТБ-000001",
            "Коваленко Ірина Петрівна",
            "ТН – 3",
            "Відповідальна особа",
            "Керівник структурного підрозділу",
            "Працівник кадрової служби",
            "оплачувана тимчасова непрацездатність",
        ],
    );
    assert_eq!(form.pdf, render_document(&t, id, None).pdf);
}

#[test]
fn long_timesheet_repeats_the_header_and_a_draft_has_the_watermark() {
    let mut t = app();
    let org = org(&mut t);
    let mut rows = Vec::new();
    for i in 0..60u64 {
        let e = employee(
            &mut t,
            org,
            &format!("{:04}", i + 1),
            &format!("Працівник{i:02} Тестовий Іванович"),
            &format!("{:010}", 3_200_000_000u64 + i),
            "10000",
            json!({"hireDate": "2025-01-01"}),
        );
        rows.push(json!({"employee": e, "workedDays": 22}));
    }
    let doc = t.doc_json(
        "hr.time_sheet",
        org,
        "2026-03-31",
        json!({"period": "2026-03"}),
        json!({"rows": rows}),
    );
    let id = id_of(&t.save_doc(doc, false));
    let form = render_document(&t, id, None);
    assert!(form.pages >= 3, "pages: {}", form.pages);
    for (i, page) in form.page_texts.iter().enumerate() {
        assert_text(page, &[&format!("Сторінка {} з {}", i + 1, form.pages)]);
        if page.contains("Тестовий") || page.contains("Працівник") {
            assert_eq!(
                count(page, "Відмітки про явки та неявки"),
                1,
                "page {}",
                i + 1
            );
        }
    }
    assert_eq!(form.data()["frame"]["watermark"], "НЕ ПРОВЕДЕНО");
    assert_eq!(form.data()["totalDays"], "1320");
    assert_text(&form.text, &["НЕ ПРОВЕДЕНО"]);
}
