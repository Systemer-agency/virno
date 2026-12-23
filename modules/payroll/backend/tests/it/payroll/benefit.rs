//! Per diem above the norm from advance reports (mod-cash) as an additional benefit.

use engine::prelude::*;
use engine::testing::{FnDocument, date};
use mod_payroll::PayrollModule;
use pretty_assertions::assert_eq;

use super::common::*;

/// Payroll plus a test-only `cash.advance_report` with the fields mod-cash fills for payroll.
fn app_with_advance_reports() -> TestApp {
    TestApp::builder()
        .module(PayrollModule)
        .configure(|app| {
            app.document(FnDocument::new(
                DocumentTypeMeta::new(
                    "cash.advance_report",
                    "Авансовий звіт",
                    "Авансові звіти",
                    "test",
                )
                .capability(Cap::AdvanceReport)
                .number_prefix("АЗ-")
                .field(FieldMeta::reference("employee", "Підзвітна особа", "employee").required())
                .field(FieldMeta::amount(
                    "excessPerDiem",
                    "Перевищення норми добових",
                )),
                |_ctx, _doc| Ok(MovementSet::new()),
            ));
        })
        .today(date("2026-03-15"))
        .build()
}

#[test]
fn excess_per_diem_is_taxed_with_the_natural_coefficient() {
    let mut t = app_with_advance_reports();
    let org = t.org("ТОВ «Відрядження»");
    let emp = veteran(&mut t, org, "Мандрівник М.", "20000");
    let report = t.post_doc(
        "cash.advance_report",
        org,
        "2026-03-20",
        json!({"employee": emp, "excessPerDiem": "1000"}),
        json!({}),
    );
    // Another month's report is not taken.
    t.post_doc(
        "cash.advance_report",
        org,
        "2026-04-02",
        json!({"employee": emp, "excessPerDiem": "500"}),
        json!({}),
    );
    let doc = calculate_post(&mut t, org, "2026-03");
    let benefit = rows(&doc, emp, Some(kind(&t, "per_diem_excess")));
    assert_eq!(benefit.len(), 1);
    assert_eq!(benefit[0]["amount"], "1000.00");
    assert_eq!(benefit[0]["sourceDoc"], json!(report));
    let tx = taxes(&doc, emp);
    assert_eq!(tx["accrued"], "20000.00");
    assert_eq!(tx["benefit"], "1000.00");
    // PDFO base: 20 000 + 1 000 × 100/82 (1 219.51) = 21 219.51
    assert_eq!(tx["pdfoBase"], "21219.51");
    // PDFO 21 219.51 × 18% = 3 819.5118 → 3 819.51; the military levy is charged on the
    // benefit itself (no natural coefficient, ЗІР 126.05): (20 000 + 1 000) × 5% = 1 050.00
    assert_eq!(tx["pdfo"], "3819.51");
    assert_eq!(tx["militaryLevy"], "1050.00");
    // No ESV on the benefit: 20 000 × 22% = 4 400.
    assert_eq!(tx["esv"], "4400.00");
    // To pay: 20 000 − 3 819.51 − 1 050.00 = 15 130.49.
    assert_eq!(tx["toPay"], "15130.49");
    assert_eq!(doc["totals"]["benefit"], "1000.00");
    // No accrual entry for the benefit (already received with the advance).
    assert_eq!(
        sorted_entries(&t, doc_id(&doc)),
        vec![
            ("661".into(), "641".into(), a("3819.51")),
            ("661".into(), "642".into(), a("1050.00")),
            ("92".into(), "651".into(), a("4400.00")),
            ("92".into(), "661".into(), a("20000.00")),
        ]
    );
    assert_eq!(t.net(org, "661", "2026-03-31"), a("-15130.49"));
    // reports: the sheet shows the benefit separately; the payslip still balances
    let sheet = t.report(
        "payroll.sheet",
        json!({"org": org, "from": "2026-03-01", "to": "2026-03-31"}),
    );
    assert_eq!(sheet.total("accrued"), a("20000.00"));
    assert_eq!(sheet.total("benefit"), a("1000.00"));
    assert_eq!(sheet.total("toPay"), a("15130.49"));
    let slip = t.report(
        "payroll.payslip",
        json!({"org": org, "period": "2026-03", "employee": emp}),
    );
    assert_eq!(slip.totals.get_amount("accrued").unwrap(), a("20000.00"));
    // 3 819.51 + 1 050.00 = 4 869.51
    assert_eq!(slip.totals.get_amount("withheld").unwrap(), a("4869.51"));
    assert_eq!(slip.totals.get_amount("closing").unwrap(), a("15130.49"));
    let tax = t.report(
        "payroll.tax_report",
        json!({"org": org, "from": "2026-03-01", "to": "2026-03-31"}),
    );
    // 4ДФ: one row per income code; PDFO 3 819.51 split by the bases 20 000 / 1 219.51 →
    // 3 600.00 / 219.51; ВЗ 1 050 by 20 000 / 1 000 → 1 000.00 / 50.00
    let df = &tax.rows[0].children;
    assert_eq!(df.len(), 2);
    assert_eq!(df[0].cells["incomeCode"], "101");
    assert_eq!(df[0].amount_of("income"), a("20000.00"));
    assert_eq!(df[0].amount_of("pdfo"), a("3600.00"));
    assert_eq!(df[0].amount_of("militaryLevy"), a("1000.00"));
    // Per diem above the norm is reported with income code 118 (not 128, which is maternity)
    assert_eq!(df[1].cells["incomeCode"], "118");
    assert_eq!(df[1].amount_of("income"), a("1219.51"));
    assert_eq!(df[1].amount_of("pdfo"), a("219.51"));
    assert_eq!(df[1].amount_of("militaryLevy"), a("50.00"));
    assert_eq!(tax.total("income"), a("21219.51"));
    // Payment based on the payroll pays the net only.
    let pay = t.ok(
        "doc.new",
        json!({"type": "payroll.salary_payment", "org": org, "basedOn": doc["id"]}),
    );
    assert_eq!(pay["tables"]["payments"][0]["amount"], "15130.49");
}

#[test]
fn military_levy_natural_coefficient_is_a_dated_parameter() {
    let mut t = app_with_advance_reports();
    let org = t.org("ТОВ «Спірна позиція»");
    let emp = veteran(&mut t, org, "Мандрівник Д.", "20000");
    // The seeded rule: no natural coefficient for the military levy.
    let p = t.ok(
        "norms.versions.list",
        json!({"code": "payroll.military_levy_natural"}),
    );
    assert!(p.to_string().contains("126.05"), "{p}");
    t.post_doc(
        "cash.advance_report",
        org,
        "2026-03-20",
        json!({"employee": emp, "excessPerDiem": "1000"}),
        json!({}),
    );
    let before = calculate(&mut t, org, "2026-03");
    // (20 000 + 1 000) × 5% = 1 050.00
    assert_eq!(taxes(&before, emp)["militaryLevy"], "1050.00");
    // An organization following the opposite position switches it on from a date.
    t.ok(
        "norms.versions.set",
        json!({"code": "payroll.military_levy_natural", "validFrom": "2026-03-01", "value": "1",
               "status": "ENACTED"}),
    );
    let after = calculate(&mut t, org, "2026-03");
    // (20 000 + 1 219.51) × 5% = 1 060.9755 → 1 060.98; PDFO stays 3 819.51
    assert_eq!(taxes(&after, emp)["militaryLevy"], "1060.98");
    assert_eq!(taxes(&after, emp)["pdfo"], "3819.51");
    // February is still under the old value
    let feb = calculate(&mut t, org, "2026-02");
    assert_eq!(taxes(&feb, emp)["militaryLevy"], "1000.00");
}

#[test]
fn psp_ignores_the_benefit_income() {
    let mut t = app_with_advance_reports();
    let org = t.org("ТОВ «Пільга і добові»");
    let emp = employee(
        &mut t,
        org,
        "Пільговий П.",
        "9000",
        json!({"hireDate": "2025-01-01", "workRate": "0.5", "psp": true}),
    );
    t.post_doc(
        "cash.advance_report",
        org,
        "2026-03-10",
        json!({"employee": emp, "excessPerDiem": "820"}),
        json!({}),
    );
    let doc = calculate(&mut t, org, "2026-03");
    let tx = taxes(&doc, emp);
    // A wage of 4 500 ≤ 4 660 gets PSP 1 664, although the benefit raises the base to 4 500 + 1 000
    // = 5 500.
    assert_eq!(tx["psp"], "1664.00");
    assert_eq!(tx["pdfoBase"], "5500.00");
    // (5 500 − 1 664) × 18% = 690.48; ВЗ on the benefit itself (4 500 + 820) × 5% = 266.00
    assert_eq!(tx["pdfo"], "690.48");
    assert_eq!(tx["militaryLevy"], "266.00");
}
