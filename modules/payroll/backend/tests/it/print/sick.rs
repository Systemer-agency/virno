//! «Розрахунок допомоги по тимчасовій непрацездатності».

use engine::prelude::*;
use pretty_assertions::assert_eq;
use print::testing::{assert_text, document_source, render_checked, render_document};

use super::common::*;

#[test]
fn sick_leave_calc_has_the_average_and_the_payments_by_payer() {
    let mut t = app();
    let org = org(&mut t);
    let emp = employee(
        &mut t,
        org,
        "0003",
        "Ткаченко Андрій Васильович",
        "3010000003",
        "20000",
        json!({"hireDate": "2025-01-01"}),
    );
    history(&mut t, org, emp, "2025-03", "2026-02", "20000");
    let id = t.post_doc(
        "payroll.sick_leave",
        org,
        "2026-03-18",
        json!({"employee": emp, "certificate": "ЕЛН № 2603090001", "cause": "ILLNESS",
               "startDate": "2026-03-09", "endDate": "2026-03-18", "percent": "100"}),
        json!({}),
    );
    let src = document_source(&t, id, None);
    assert_eq!(
        src.file_name,
        "Розрахунок допомоги по тимчасовій непрацездатності ЛН-000001 від 18.03.2026.pdf"
    );
    let d = &src.data;
    assert_eq!(d["org"]["code"], EDRPOU);
    assert_eq!(
        d["info"],
        json!([
            ["Працівник", "Ткаченко Андрій Васильович, табельний № 0003"],
            ["Посада", ""],
            ["Листок непрацездатності", "ЕЛН № 2603090001"],
            ["Причина непрацездатності", "Загальне захворювання"],
            [
                "Період непрацездатності",
                "з 09.03.2026 по 18.03.2026 (10 календарних днів)"
            ],
            // ч. 3, 4 ст. 15 Закону № 1105-XIV: лише для догляду понад межу
            ["Днів без оплати", ""],
            [
                "Оплата за страховим стажем",
                "100 % (стаж понад 8 років та пільгові категорії)"
            ],
            ["Страховий стаж", ""],
        ])
    );
    let a = &d["average"];
    assert_eq!(a["basePeriod"], "з 01.03.2025 по 28.02.2026");
    // Each month within the maximum ESV base: 20 × 8 000 = 160 000 (2025), 20 × 8 647 = 172 940
    // (2026).
    assert_eq!(
        a["months"]["rows"][0],
        json!([
            "березень 2025 р.",
            "31",
            "0",
            "31",
            "20 000,00",
            "160 000,00",
            "20 000,00"
        ])
    );
    assert_eq!(
        a["months"]["rows"][11],
        json!([
            "лютий 2026 р.",
            "28",
            "0",
            "28",
            "20 000,00",
            "172 940,00",
            "20 000,00"
        ])
    );
    assert_eq!(
        a["months"]["rows"][12],
        json!(["Разом", "365", "0", "365", "240 000,00", "", "240 000,00"])
    );
    // 240 000 / 365 = 657,53 (below the cap 172 940 / 30,44 = 5 681,34)
    assert_eq!(a["lines"][2][1], "657,53 грн");
    // 5 days by the employer and 5 by the PFU from the unrounded daily average:
    // 240 000 / 365 × 5 = 3 287,67 each, 6 575,34 in all
    assert_eq!(
        d["payments"]["rows"],
        json!([
            [
                "За рахунок роботодавця",
                "09.03.2026 – 13.03.2026",
                "5",
                "657,53",
                "100%",
                "3 287,67"
            ],
            [
                "За рахунок коштів Пенсійного фонду України",
                "14.03.2026 – 18.03.2026",
                "5",
                "657,53",
                "100%",
                "3 287,67"
            ],
            ["Разом", "", "10", "", "", "6 575,34"],
        ])
    );
    assert_eq!(d["total"], "6 575,34 грн");
    // The employer accrues both parts; the PFU part is the sum of the application to the Fund.
    assert_eq!(d["employerTotal"], "3 287,67 грн");
    assert_eq!(d["pfuTotal"], "3 287,67 грн");
    assert_eq!(
        d["words"],
        "Шість тисяч п'ятсот сімдесят п'ять гривень 34 копійки"
    );
    let form = render_document(&t, id, None);
    assert_eq!(form.pages, 1);
    assert_text(
        &form.text,
        &[
            "Розрахунок допомоги по тимчасовій непрацездатності",
            "№ ЛН-000001 від 18 березня 2026 р.",
            ORG_FULL,
            "ЕЛН № 2603090001",
            "Порядок № 1266",
            "240 000,00",
            "За рахунок коштів Пенсійного фонду України",
            "6 575,34 грн",
            "заяви-розрахунку",
            "Шість тисяч п'ятсот сімдесят п'ять гривень 34 копійки",
            "Марія ШЕВЧЕНКО",
        ],
    );
    assert_eq!(form.pdf, render_document(&t, id, None).pdf);
}

/// A version saved by an earlier program version, without explanations, has no calculation trace:
/// the form computes it again and says so; a version with the trace prints it as stored, without
/// that mark.
#[test]
fn a_version_without_the_explanation_is_computed_again_with_the_mark() {
    let mut t = app();
    let org = org(&mut t);
    let emp = employee(
        &mut t,
        org,
        "0003",
        "Ткаченко Андрій Васильович",
        "3010000003",
        "20000",
        json!({"hireDate": "2025-01-01"}),
    );
    history(&mut t, org, emp, "2025-03", "2026-02", "20000");
    let id = t.post_doc(
        "payroll.sick_leave",
        org,
        "2026-03-18",
        json!({"employee": emp, "certificate": "ЕЛН № 2603090001", "cause": "ILLNESS",
               "startDate": "2026-03-09", "endDate": "2026-03-18", "percent": "100"}),
        json!({}),
    );
    let with_trace = document_source(&t, id, None);
    assert_eq!(with_trace.data["average"]["recomputed"], "");
    assert!(
        with_trace.data["average"]["norms"]
            .as_str()
            .is_some_and(|n| n.starts_with("Норми: Порядок № 1266")),
        "{}",
        with_trace.data["average"]["norms"]
    );
    // The same document as a version without a set of explanations (saved before they existed)
    let old = t.read(|ctx: &ReadCtx<'_>| {
        let mut doc = ctx.document(&id)?;
        doc.version += 1000;
        let form = ctx.app().print_form_impl("payroll.sick_leave_calc")?;
        form.build(&PrintCtx::new(*ctx), PrintInput::Document(&doc))
    });
    let a = &old.data["average"];
    assert_eq!(
        a["recomputed"],
        "Розрахунок відтворено на дату друку: документ записано до того, як програма почала зберігати розрахунок разом із документом, тому числа розрахунку обчислено наново за даними на дату друку."
    );
    assert_eq!(a["norms"], "");
    assert_eq!(old.data["payNorms"], "");
    // The same numbers, computed again (the trace table gives the excluded days column a shorter
    // name).
    assert_eq!(
        a["months"]["rows"],
        with_trace.data["average"]["months"]["rows"]
    );
    assert_eq!(old.data["payments"], with_trace.data["payments"]);
    let form = render_checked(old);
    assert_text(
        &form.text,
        &["Розрахунок відтворено на дату друку", "6 575,34 грн"],
    );
}
