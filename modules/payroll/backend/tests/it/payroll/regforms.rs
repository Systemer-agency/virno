//! The payroll forms filled from the posted documents and assembled by `regforms` are byte for byte
//! the samples of `engine/crates/regforms/xsd/J0500111` and `engine/crates/regforms/xsd/J0500110`
//! and valid by the XSD of `engine/crates/regforms/xsd/J3001005`.

use std::path::{Path, PathBuf};

use chrono::NaiveDate;
use engine::prelude::*;
use pretty_assertions::assert_eq;
use regforms::assemble::{Numbering, assemble};
use regforms::document::DocState;
use regforms::period::ReportPeriod;
use regforms::tax_office::TaxOffice;
use regforms::taxpayer::{Taxpayer, TaxpayerKind};
use regforms::{FillRequest, xml};

use super::common::*;

fn sample(dir: &str, file: &str) -> String {
    let path: PathBuf = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../engine/crates/regforms/xsd")
        .join(dir)
        .join(file);
    xml::decode(&std::fs::read(path).unwrap()).unwrap().0
}

/// The taxpayer of the samples: ТОВ «ПРИКЛАД ТРЕЙД», ДПІ 2650.
fn taxpayer(org: Id) -> Taxpayer {
    Taxpayer {
        org,
        kind: TaxpayerKind::Legal,
        tin: "12345678".into(),
        name: "ТОВАРИСТВО З ОБМЕЖЕНОЮ ВІДПОВІДАЛЬНІСТЮ \"ПРИКЛАД ТРЕЙД\"".into(),
        ipn: "123456789012".into(),
        address: "м. Київ, вул. Прикладна, буд. 1".into(),
        zip: "01001".into(),
        phone: String::new(),
        email: String::new(),
        kved: "46.69".into(),
        kved_name: String::new(),
        katottg: "UA80000000000093317".into(),
        koatuu: String::new(),
        territory: String::new(),
        kopfg: String::new(),
        legal_form: String::new(),
        employees: None,
        director_name: engine::kernel::SignatoryName::of("Іван ПЕТРЕНКО"),
        director_rnokpp: "1234567890".into(),
        accountant_name: engine::kernel::SignatoryName::of("Олена ШЕВЧУК"),
        accountant_rnokpp: "2345678901".into(),
        // The office of Kyiv as the set `engine.tax_offices` gives it (SPR_STI).
        tax_office: TaxOffice {
            c_sti: 2650,
            c_reg: 26,
            c_raj: 50,
            name: "ГОЛОВНЕ УПРАВЛІННЯ ДПС У М.КИЄВІ, ЦЕНТРАЛЬНА ДЕРЖАВНА ПОДАТКОВА ІНСПЕКЦІЯ"
                .into(),
            district: "ГОЛОСІЇВСЬКИЙ Р-Н М.КИЄВА".into(),
            region: "М.КИЇВ".into(),
        },
    }
}

fn request(org: Id, form: &str, month: u32, today: &str, doc_id: Option<Id>) -> FillRequest {
    FillRequest {
        org,
        form: form.into(),
        period: ReportPeriod::from_codes(1, month, 2026).unwrap(),
        state: DocState::Original,
        doc_id,
        params: Default::default(),
        taxpayer: taxpayer(org),
        today: NaiveDate::parse_from_str(today, "%Y-%m-%d").unwrap(),
        sequence: 1,
        submission_key: None,
        previous: None,
        linked_to: None,
    }
}

fn regforms_app(today: &str) -> TestApp {
    TestApp::builder()
        .platform(regforms::RegformsModule)
        .module(mod_payroll::PayrollModule)
        .today(date(today))
        .build()
}

/// The person card of the samples' employee with the sex filled in: the samples' РНОКПП
/// `3456789012` fails the check digit, and without the sex on the card the return is not exported.
fn male_person(t: &mut TestApp) -> Id {
    t.catalog(
        "person",
        "",
        json!({"lastName": "Коваленко", "firstName": "Андрій", "middleName": "Петрович",
               "rnokpp": "3456789012", "sex": "MALE"}),
    )
}

#[test]
fn xml4_j0500111_with_d1_and_4df_equals_the_samples() {
    let mut t = regforms_app("2026-11-10");
    let org = t.org("ТОВ «Приклад Трейд»");
    let bank = funded_bank_account(&mut t, org, "100000");
    let person = male_person(&mut t);
    employee(
        &mut t,
        org,
        "Коваленко Андрій Петрович",
        "20000",
        // The indexation base month is April 2026 (a salary raise), so there is no indexation in
        // October.
        json!({"rnokpp": "3456789012", "expense": {"account": "93"}, "hireDate": "2025-01-01",
               "indexationBaseMonth": "2026-04", "person": person}),
    );
    // October 2026: 20 000 → ЄСВ 4 400,00, ПДФО 3 600,00, ВЗ 1 000,00; paid on 31.10.2026
    let payroll = calculate_post(&mut t, org, "2026-10");
    let pay = t.ok(
        "doc.new",
        json!({"type": "payroll.salary_payment", "org": org, "date": "2026-10-31", "basedOn": payroll["id"]}),
    );
    let mut pay = pay;
    pay["header"]["bankAccount"] = json!(bank);
    t.save_doc(pay, true);
    // The taxes transferred on the day of the payment (графи 4, 5).
    taxes_transferred(&mut t, org, bank, "2026-10-31", "3600", "1000");
    let req = request(org, "J0500111", 10, "2026-11-10", None);
    let filled = t.read(|ctx| mod_payroll::payroll::regforms::j0500111::fill_j0500111(ctx, &req));
    let a = assemble(
        &mod_payroll::payroll::regforms::j0500111::j0500111_package(),
        &req,
        Numbering { c_doc_type: 0 },
        Some("chekchek (sample)".into()),
        filled,
        vec![],
    );
    assert!(a.passed(), "{:?}", a.issues);
    assert_eq!(a.files.len(), 3);
    assert_eq!(a.files[0].xml, sample("J0500111", "sample.xml"));
    assert_eq!(a.files[1].xml, sample("J0500111", "sample-J0510111.xml"));
    assert_eq!(a.files[2].xml, sample("J0500111", "sample-J0510411.xml"));
    assert_eq!(
        a.files[0].file_name,
        "26500012345678J0500111100000000111020262650.xml"
    );
    // The files are the windows-1251 bytes of the samples.
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../engine/crates/regforms/xsd/J0500111/sample.xml");
    assert_eq!(a.files[0].bytes, std::fs::read(path).unwrap());
}

/// The previous edition J0500110 (наказ № 39) for June 2026, the last month it applies to, with the
/// same employee and amounts as the J0500111 test above and the header lines of that edition (рядок
/// 09 — ознака платника, рядок 10 — чисельність). It matches the samples of
/// `engine/crates/regforms/xsd/J0500110` byte for byte.
#[test]
fn xml4_j0500110_for_june_2026_equals_the_samples() {
    let mut t = regforms_app("2026-07-10");
    let org = t.org("ТОВ «Приклад Трейд»");
    let bank = funded_bank_account(&mut t, org, "100000");
    let person = male_person(&mut t);
    employee(
        &mut t,
        org,
        "Коваленко Андрій Петрович",
        "20000",
        // The indexation base month is April 2026; the May index is published in June, so there is
        // no indexation in June.
        json!({"rnokpp": "3456789012", "expense": {"account": "93"}, "hireDate": "2025-01-01",
               "indexationBaseMonth": "2026-04", "person": person}),
    );
    // June 2026: 20 000 → ЄСВ 4 400,00, ПДФО 3 600,00, ВЗ 1 000,00; paid on 30.06.2026
    let payroll = calculate_post(&mut t, org, "2026-06");
    let mut pay = t.ok(
        "doc.new",
        json!({"type": "payroll.salary_payment", "org": org, "date": "2026-06-30", "basedOn": payroll["id"]}),
    );
    pay["header"]["bankAccount"] = json!(bank);
    t.save_doc(pay, true);
    taxes_transferred(&mut t, org, bank, "2026-06-30", "3600", "1000");
    let req = request(org, "J0500110", 6, "2026-07-10", None);
    let filled = t.read(|ctx| mod_payroll::payroll::regforms::j0500111::fill_j0500110(ctx, &req));
    let a = assemble(
        &mod_payroll::payroll::regforms::j0500111::j0500110_package(),
        &req,
        Numbering { c_doc_type: 0 },
        Some("chekchek (sample)".into()),
        filled,
        vec![],
    );
    assert!(a.passed(), "{:?}", a.issues);
    assert_eq!(a.files.len(), 3);
    assert_eq!(a.files[0].xml, sample("J0500110", "sample.xml"));
    assert_eq!(a.files[1].xml, sample("J0500110", "sample-J0510110.xml"));
    assert_eq!(a.files[2].xml, sample("J0500110", "sample-J0510410.xml"));
    assert_eq!(
        a.files[0].file_name,
        "26500012345678J0500110100000000110620262650.xml"
    );
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../engine/crates/regforms/xsd/J0500110/sample.xml");
    assert_eq!(a.files[0].bytes, std::fs::read(path).unwrap());
}

#[test]
fn xml_j3_hire_notice_is_valid_by_the_xsd() {
    let mut t = regforms_app("2026-11-02");
    let org = t.org("ТОВ «Приклад Трейд»");
    let emp = t.catalog(
        "employee",
        "Коваленко Андрій Петрович",
        json!({"org": org, "rnokpp": "3456789012", "expense": {"account": "92"}}),
    );
    let mut hire = t.doc_json(
        "hr.hire",
        org,
        "2026-11-02",
        json!({"employee": emp, "startDate": "2026-11-03", "salary": "20000", "workRate": "1"}),
        json!({}),
    );
    hire["number"] = json!("12-к");
    let hire = t.save_doc(hire, true);
    let req = request(org, "J3001005", 11, "2026-11-02", Some(doc_id(&hire)));
    let filled = t.read(|ctx| mod_payroll::hr::regforms::j3001005::fill_j3001005(ctx, &req));
    assert!(filled.notices.is_empty(), "{:?}", filled.notices);
    let a = assemble(
        &mod_payroll::hr::regforms::j3001005::j3001005_package(),
        &req,
        Numbering { c_doc_type: 0 },
        Some("chekchek (sample)".into()),
        filled,
        vec![],
    );
    assert!(a.passed(), "{:?}", a.issues);
    // The body equals the sample (the head differs only by the count and the date of filling).
    let body = |x: &str| x[x.find("<DECLARBODY>").unwrap()..].to_string();
    assert_eq!(
        body(&a.files[0].xml),
        body(&sample("J3001005", "sample.xml"))
    );
    // A notice made on the day the work starts is late (постанова КМУ № 413).
    let late = request(org, "J3001005", 11, "2026-11-03", Some(doc_id(&hire)));
    let filled = t.read(|ctx| mod_payroll::hr::regforms::j3001005::fill_j3001005(ctx, &late));
    assert!(
        filled.notices[0].message().contains("із запізненням"),
        "{:?}",
        filled.notices
    );
}
