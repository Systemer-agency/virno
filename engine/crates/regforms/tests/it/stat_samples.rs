//! The Derzhstat format: the serializer must rebuild every `S…` sample in
//! `engine/crates/regforms/xsd` byte for byte, a package is assembled with the 37-position file
//! name and the territory from КАТОТТГ, and the journal numbers corrections as «звітний новий» only
//! (п. 3.8 Порядку подання електронної звітності до органів державної статистики).

use std::path::{Path, PathBuf};

use base64::Engine as _;
use chrono::NaiveDate;
use engine::Module;
use engine::testing::{TestApp, date};
use kernel::Id;
use pretty_assertions::assert_eq;
use regforms::assemble::{Numbering, assemble};
use regforms::derzhstat::StatFileName;
use regforms::document::{self, DocState, FormData, Head};
use regforms::forms::{self, Dec0, Dec1, Int, S0220104, S0301016};
use regforms::period::ReportPeriod;
use regforms::taxpayer::{Taxpayer, TaxpayerKind};
use regforms::values::{FieldType, FieldValue};
use regforms::{
    FillRequest, Filled, FormPackage, RegformsModule, TaxPeriodKind, Term, XmlFormat, cp1251,
    schemas, xml,
};
use rust_decimal::Decimal;
use rust_decimal_macros::dec;
use serde_json::json;

/// The Derzhstat forms that have a sample in `engine/crates/regforms/xsd`.
const STAT_SAMPLES: [&str; 5] = ["S0220104", "S0301016", "S0301121", "S0400124", "S0500913"];

fn sample_path(code: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("xsd")
        .join(code)
        .join("sample.xml")
}

fn sample_text(code: &str) -> String {
    xml::decode(&std::fs::read(sample_path(code)).unwrap())
        .unwrap()
        .0
}

fn num(n: &xml::Node, tag: &str) -> u32 {
    n.child(tag).unwrap().text.parse().unwrap()
}

/// Head and body values of a sample.
fn decompose(code: &str) -> (Head, FormData) {
    let doc = xml::parse(&sample_text(code)).unwrap();
    let schema = schemas::schema(code).unwrap();
    let h = doc.root.child("DECLARHEAD").unwrap();
    // The head of Derzhstat has neither C_STI_ORIG nor C_DOC_STAN nor LINKED_DOCS.
    for absent in ["C_STI_ORIG", "C_DOC_STAN", "LINKED_DOCS"] {
        assert!(h.child(absent).is_none(), "{code}: {absent}");
    }
    let head = Head {
        tin: h.child("TIN").unwrap().text.clone(),
        c_doc_type: num(h, "C_DOC_TYPE"),
        c_doc_cnt: num(h, "C_DOC_CNT"),
        c_reg: num(h, "C_REG"),
        c_raj: num(h, "C_RAJ"),
        period: ReportPeriod::from_codes(
            num(h, "PERIOD_TYPE") as u8,
            num(h, "PERIOD_MONTH"),
            num(h, "PERIOD_YEAR") as i32,
        )
        .unwrap(),
        c_sti_orig: 0,
        state: DocState::Original,
        linked: Vec::new(),
        d_fill: NaiveDate::parse_from_str(&h.child("D_FILL").unwrap().text, "%d%m%Y").unwrap(),
        software: h.child("SOFTWARE").map(|s| s.text.clone()),
    };
    let body_decl = schema.decl_at(&["DECLAR", "DECLARBODY"]).unwrap();
    let mut data = FormData::new(code);
    for c in &doc.root.child("DECLARBODY").unwrap().children {
        let decl = schema.child_decl(body_decl, &c.name).unwrap();
        let value: FieldValue = match document::field_type(&schema, decl, None) {
            FieldType::Text | FieldType::Integer | FieldType::Date => c.text.clone().into(),
            _ => c.text.parse::<Decimal>().unwrap().into(),
        };
        match c.attr("ROWNUM") {
            Some(r) => data.cell(&c.name, r.parse().unwrap(), value),
            None => data.set(&c.name, value),
        };
    }
    (head, data)
}

#[test]
fn every_stat_sample_is_rebuilt_byte_for_byte() {
    for code in STAT_SAMPLES {
        assert_eq!(schemas::format_of(code), XmlFormat::Derzhstat, "{code}");
        let (head, data) = decompose(code);
        let schema = schemas::schema(code).unwrap();
        let text = document::render(&schema, &head, &data, &[])
            .unwrap_or_else(|e| panic!("{code}: {e:#?}"));
        assert_eq!(text, sample_text(code), "{code}");
        // The same values through the structure of the form generated from the XSD.
        let typed = forms::retype(&data)
            .unwrap_or_else(|| panic!("{code}: no structure"))
            .unwrap_or_else(|e| panic!("{code}: {e:#?}"));
        let again = document::render(&schema, &head, &typed, &[])
            .unwrap_or_else(|e| panic!("{code}: {e:#?}"));
        assert_eq!(again, text, "{code}: through the structure");
        assert_eq!(
            cp1251::encode(&text),
            std::fs::read(sample_path(code)).unwrap(),
            "{code}: bytes"
        );
        let name = head.file_name_text(&schema).unwrap();
        assert_eq!(name.chars().count(), 41, "{code}: {name}");
        let parsed = StatFileName::parse(&name).unwrap();
        assert_eq!(parsed.form_code(), code);
        assert_eq!((parsed.c_reg, parsed.c_raj), (80, 7));
        assert_eq!(parsed.c_doc_stan, 1);
    }
}

// ---- a package through `assemble` -----------------------------------------------------------

/// «Код-Приклад» of the samples: Подільський район м. Києва, no tax office needed.
fn taxpayer(katottg: &str) -> Taxpayer {
    Taxpayer {
        org: Id::new(),
        kind: TaxpayerKind::Legal,
        tin: "12345678".into(),
        name: "ТОВАРИСТВО З ОБМЕЖЕНОЮ ВІДПОВІДАЛЬНІСТЮ \"КОД-ПРИКЛАД\"".into(),
        ipn: String::new(),
        address: String::new(),
        zip: "04070".into(),
        phone: "+380441234567".into(),
        email: "buh@example.com".into(),
        kved: "62.01".into(),
        kved_name: String::new(),
        katottg: katottg.into(),
        koatuu: String::new(),
        territory: String::new(),
        kopfg: String::new(),
        legal_form: String::new(),
        employees: None,
        director_name: kernel::SignatoryName::of("Олег БОНДАРЕНКО"),
        director_rnokpp: String::new(),
        accountant_name: kernel::SignatoryName::BLANK,
        accountant_rnokpp: String::new(),
        tax_office: regforms::tax_office::TaxOffice {
            c_sti: 0,
            c_reg: 0,
            c_raj: 0,
            name: String::new(),
            district: String::new(),
            region: String::new(),
        },
    }
}

fn request(t: Taxpayer, state: DocState) -> FillRequest {
    FillRequest {
        org: t.org,
        form: "S0301016".into(),
        period: ReportPeriod::parse("2026-10").unwrap(),
        state,
        doc_id: None,
        params: Default::default(),
        taxpayer: t,
        today: NaiveDate::from_ymd_opt(2026, 11, 5).unwrap(),
        sequence: 1,
        submission_key: None,
        previous: None,
        linked_to: None,
    }
}

fn pv_package() -> FormPackage {
    FormPackage::new("S0301016")
        .norm("наказ Держстату від 15.04.2024 № 117")
        .periods(&[regforms::InYear::Month])
        .deadline(&[TaxPeriodKind::Month], Term::DayOfNextMonth(DUE_DAY), "")
}

/// The day on the official form as a test norm (the payroll forms read `payroll.stat_1pv_due_day`).
const DUE_DAY: engine::norms::Norm<u32> = engine::norms::Norm::whole(engine::norms::keys::def(
    "statforms.stat_due_day",
    "День подання форми",
    engine::norms::NormKind::Integer,
    None,
));

/// The values of 1-ПВ (місячна) for October 2026: the same numbers as in the report with line
/// codes.
fn pv_values() -> FormData {
    let mut d = S0301016::new();
    d.A1020 = Dec1::exact(dec!(263.6));
    d.A1030 = Dec1::exact(dec!(14.7));
    d.A1040 = Some(Int::from(4u32));
    d.A1060 = Some(Int::from(592u32));
    d.A1070 = Dec1::exact(dec!(181.6));
    d.into()
}

#[test]
fn a_report_is_assembled_as_the_sample() {
    let pkg = pv_package();
    assert!(pkg.problems().is_empty(), "{:?}", pkg.problems());
    assert_eq!(pkg.format, XmlFormat::Derzhstat);
    let req = request(taxpayer("UA80000000000719633"), DocState::Original);
    let a = assemble(
        &pkg,
        &req,
        Numbering { c_doc_type: 0 },
        Some("chekchek (sample)".into()),
        Filled::new(pv_values()),
        Vec::new(),
    );
    assert!(a.passed(), "{:#?}", a.issues);
    let f = &a.files[0];
    assert_eq!(f.file_name, "800070012345678S030101610000001102026.xml");
    // The body header comes from the organization card, and the territory from КАТОТТГ.
    assert_eq!(f.xml, sample_text("S0301016"));
    assert_eq!(f.bytes, std::fs::read(sample_path("S0301016")).unwrap());
}

#[test]
fn a_corrected_report_keeps_the_state_one_in_the_name() {
    let req = request(taxpayer("UA80000000000719633"), DocState::New);
    let a = assemble(
        &pv_package(),
        &req,
        Numbering { c_doc_type: 1 },
        None,
        Filled::new(pv_values()),
        Vec::new(),
    );
    assert!(a.passed(), "{:#?}", a.issues);
    // Position 24 is «1 — звітний документ», positions 25–26 the number of the correction.
    assert_eq!(
        a.files[0].file_name,
        "800070012345678S030101610100001102026.xml"
    );
    assert!(a.files[0].xml.contains("<C_DOC_TYPE>1</C_DOC_TYPE>"));
}

#[test]
fn a_clarifying_report_does_not_exist_in_statistics() {
    let req = request(taxpayer("UA80000000000719633"), DocState::Clarifying);
    let a = assemble(
        &pv_package(),
        &req,
        Numbering { c_doc_type: 1 },
        None,
        Filled::new(pv_values()),
        Vec::new(),
    );
    assert!(!a.passed());
    assert!(
        a.errors().any(|i| i.message.contains("п. 3.8")),
        "{:#?}",
        a.issues
    );
}

#[test]
fn the_whole_city_of_kyiv_is_not_a_district() {
    let req = request(taxpayer("UA80000000000093317"), DocState::Original);
    let a = assemble(
        &pv_package(),
        &req,
        Numbering { c_doc_type: 0 },
        None,
        Filled::new(pv_values()),
        Vec::new(),
    );
    let e: Vec<_> = a.errors().collect();
    assert_eq!(e.len(), 1, "{e:#?}");
    assert_eq!(e[0].field.as_deref(), Some("organization.katottg"));
    assert!(e[0].message.contains("району міста"), "{}", e[0].message);
}

#[test]
fn zeros_of_a_statistical_report_are_written() {
    // «Якщо значення показника дорівнює нулю, то воно записується як 0 або 0.00» (п. 14 формату)
    let mut d = S0220104::new();
    d.A2010_1 = Some(Dec1::from(0));
    d.A2030_1 = Some(Dec0::from(0));
    let mut req = request(taxpayer("UA80000000000719633"), DocState::Original);
    req.form = "S0220104".into();
    let pkg = FormPackage::new("S0220104")
        .periods(&[regforms::InYear::Month])
        .deadline(&[TaxPeriodKind::Month], Term::DayOfNextMonth(DUE_DAY), "");
    let a = assemble(
        &pkg,
        &req,
        Numbering { c_doc_type: 0 },
        None,
        Filled::new(d),
        Vec::new(),
    );
    assert!(a.passed(), "{:#?}", a.issues);
    let x = &a.files[0].xml;
    assert!(x.contains("<A2010_1>0.0</A2010_1>"), "{x}");
    assert!(x.contains("<A2030_1>0</A2030_1>"), "{x}");
    assert!(x.contains("<C_REG>80</C_REG><C_RAJ>007</C_RAJ>"), "{x}");
}

#[test]
fn a_statistical_package_needs_its_own_deadline_and_no_annexes() {
    let p = FormPackage::new("S0301016").periods(&[regforms::InYear::Month]);
    assert!(
        p.problems().iter().any(|m| m.contains("строк подання")),
        "{:?}",
        p.problems()
    );
    let p = pv_package().linked("S0301121");
    assert!(
        p.problems().iter().any(|m| m.contains("одним файлом")),
        "{:?}",
        p.problems()
    );
}

// ---- through the JSON-RPC dispatcher --------------------------------------------------------

struct StatForms;

impl Module for StatForms {
    fn manifest(&self) -> engine::Manifest {
        engine::Manifest::new("statforms", "Тестова статистика")
            .applies_to_all("тестова реєстрація")
            .version("0.1.0")
    }
    fn register(&self, m: &mut engine::ModuleBuilder<'_>) {
        // The day on the official form is a versioned norm of the form's owner.
        const DEFS: &[engine::norms::NormDef] = &[DUE_DAY.def()];
        m.norms(DEFS);
        m.norm_data(engine::norms::NormData {
            file: "regforms/tests/stat_samples",
            text: "statforms.stat_due_day:\n  - from: 2025-01-01\n    value: \"7\"\n    act: \"Наказ Держстату від 15.04.2024 № 117\"\n    actDate: 2024-04-15\n    article: \"бланк\"\n    redaction: 2024-04-15\n    verifiedOn: 2026-11-23\n",
        });
        m.contribute::<regforms::RegForms>(regforms::registry::form(pv_package(), |_ctx, _req| {
            Ok(Filled::new(pv_values()))
        }));
    }
}

fn app() -> TestApp {
    TestApp::builder()
        .platform(RegformsModule)
        .module(StatForms)
        .today(date("2026-11-05"))
        .build()
}

/// An organization without a tax office: a statistical report does not need one.
fn org(t: &mut TestApp, katottg: &str) -> String {
    t.catalog(
        "organization",
        "ТОВ «Код-Приклад»",
        json!({
            "kind": "LEGAL",
            "fullName": "ТОВАРИСТВО З ОБМЕЖЕНОЮ ВІДПОВІДАЛЬНІСТЮ \"КОД-ПРИКЛАД\"",
            "edrpou": "12345678", "zip": "04070", "katottg": katottg,
            "phone": "+380441234567", "email": "buh@example.com",
            "directorName": "Олег БОНДАРЕНКО",
        }),
    )
    .to_string()
}

#[test]
fn statistical_report_through_the_journal() {
    let mut t = app();
    let org = org(&mut t, "UA80000000000719633");
    let forms = t.ok("regforms.form.list", json!({}));
    assert_eq!(forms[0]["format"], "DERZHSTAT");
    assert_eq!(forms[0]["states"], json!(["ORIGINAL", "NEW"]));
    let req = json!({"org": org, "form": "S0301016", "period": "2026-10"});
    let e = t.ok("regforms.export", req.clone());
    assert_eq!(e["fileName"], "800070012345678S030101610000001102026.xml");
    assert_eq!(e["contentType"], "application/xml");
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(e["base64"].as_str().unwrap())
        .unwrap();
    let (text, _, _) = encoding_rs::WINDOWS_1251.decode(&bytes);
    let v = env!("CARGO_PKG_VERSION");
    // The organization card has no КВЕД here: FIRM_KVED is left out.
    let expected = sample_text("S0301016").replace("<FIRM_KVED>62.01</FIRM_KVED>", "");
    assert_eq!(
        text.replace(&format!("chekchek {v}"), "chekchek (sample)"),
        expected
    );
    // A second «звітний» is refused: a correction is «звітний новий» (п. 3.8 Порядку).
    let err = t.err("regforms.export", req.clone());
    assert_eq!(err.code, 1006, "{err:?}");
    assert!(err.message.contains("п. 3.8"), "{}", err.message);
    let mut new = req.clone();
    new["state"] = json!("NEW");
    let n = t.ok("regforms.export", new);
    assert_eq!(n["fileName"], "800070012345678S030101610100001102026.xml");
    let mut clar = req;
    clar["state"] = json!("CLARIFYING");
    let err = t.err("regforms.export", clar);
    assert_eq!(err.code, 1001, "{err:?}");
    // The file passes the check against its own format, file name included.
    let v = t.ok(
        "regforms.validate",
        json!({"base64": e["base64"], "fileName": e["fileName"]}),
    );
    assert_eq!(v["valid"], true, "{v:#}");
    assert_eq!(v["form"], "S0301016");
}

#[test]
fn statistical_report_needs_the_district_of_kyiv() {
    let mut t = app();
    let org = org(&mut t, "UA80000000000093317");
    let err = t.err(
        "regforms.preview",
        json!({"org": org, "form": "S0301016", "period": "2026-10"}),
    );
    assert_eq!(err.code, 1001, "{err:?}");
    let fields: Vec<&str> = err.data["messages"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|m| m["field"].as_str())
        .collect();
    assert_eq!(fields, ["organization.katottg"], "{err:?}");
}

#[test]
fn an_individual_entrepreneur_does_not_file_a_statistical_form() {
    // «Подають: юридичні особи…» (бланки № 1-ПВ, № 3-борг, № 9-ЗЕЗ, № 1-підприємництво)
    let mut t = app();
    let fop = t
        .catalog(
            "organization",
            "ФОП Коваленко",
            json!({"kind": "FOP", "edrpou": "3456789012", "katottg": "UA80000000000719633"}),
        )
        .to_string();
    let err = t.err(
        "regforms.preview",
        json!({"org": fop, "form": "S0301016", "period": "2026-10"}),
    );
    assert_eq!(err.code, 1001, "{err:?}");
    assert!(err.message.contains("юридичні особи"), "{}", err.message);
}
