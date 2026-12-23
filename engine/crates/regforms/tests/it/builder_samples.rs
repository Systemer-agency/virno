//! The generic serializer must reproduce every sample in `engine/crates/regforms/xsd` byte for byte
//! from its field values (order of elements from the XSD, one line, windows-1251, escaping,
//! `LINKED_DOCS`), and `assemble` must give the sample packages their file names and two-way links.

use std::path::{Path, PathBuf};

use chrono::NaiveDate;
use kernel::{Amount, Id, Price, Qty};
use pretty_assertions::assert_eq;
use regforms::assemble::{Numbering, Role, assemble};
use regforms::document::{self, DocState, FieldSpec, FormData, Head, LinkedDoc};
use regforms::forms::{
    self, Dec0, Dec2, Int, J0200126, J0200126Code, J0200526, J0200526Code, J1201016, J1201016Code,
    J1201016Required,
};
use regforms::period::ReportPeriod;
use regforms::tax_office::TaxOffice;
use regforms::taxpayer::{Taxpayer, TaxpayerKind};
use regforms::values::{FieldType, FieldValue};
use regforms::{Check, FillRequest, Filled, FormPackage, TaxPeriodKind, cp1251, schemas, xml};
use rust_decimal::Decimal;
use rust_decimal_macros::dec;

fn xsd_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("xsd")
}

fn sample_path(code: &str) -> PathBuf {
    let pkg = schemas::embedded(code).unwrap().package;
    let f = if pkg == code {
        "sample.xml".to_string()
    } else {
        format!("sample-{code}.xml")
    };
    xsd_dir().join(pkg).join(f)
}

fn sample_text(code: &str) -> String {
    xml::decode(&std::fs::read(sample_path(code)).unwrap())
        .unwrap()
        .0
}

const SAMPLES: [&str; 19] = [
    "F0103309", "J0100130", "J0200126", "J0200526", "J0500110", "J0510110", "J0510410", "J0500111",
    "J0510111", "J0510411", "J0900108", "J0900207", "J0900904", "J0901005", "J0901107", "J0901205",
    "J1201016", "J1201216", "J3001005",
];

fn num(n: &xml::Node, tag: &str) -> u32 {
    n.child(tag).unwrap().text.parse().unwrap()
}

/// Reads head and body values back from a sample.
fn decompose(code: &str) -> (Head, FormData, Vec<FieldSpec>) {
    let doc = xml::parse(&sample_text(code)).unwrap();
    let schema = schemas::schema(code).unwrap();
    let h = doc.root.child("DECLARHEAD").unwrap();
    let mut linked = Vec::new();
    if let Some(l) = h.child("LINKED_DOCS") {
        for d in l.children_named("DOC") {
            let ver: u32 = d.child("C_DOC_VER").unwrap().text.parse().unwrap();
            linked.push(LinkedDoc {
                num: d.attr("NUM").unwrap().parse().unwrap(),
                link_type: d.attr("TYPE").unwrap().parse().unwrap(),
                code: format!(
                    "{}{}{ver:02}",
                    d.child("C_DOC").unwrap().text,
                    d.child("C_DOC_SUB").unwrap().text
                ),
                c_doc_type: num(d, "C_DOC_TYPE"),
                c_doc_cnt: num(d, "C_DOC_CNT"),
                c_doc_stan: num(d, "C_DOC_STAN"),
                file_name: d.child("FILENAME").unwrap().text.clone(),
            });
        }
    }
    let d_fill = &h.child("D_FILL").unwrap().text;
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
        c_sti_orig: num(h, "C_STI_ORIG"),
        state: DocState::from_code(num(h, "C_DOC_STAN")).unwrap(),
        linked,
        d_fill: NaiveDate::parse_from_str(d_fill, "%d%m%Y").unwrap(),
        software: h.child("SOFTWARE").map(|s| s.text.clone()),
    };
    let body_decl = schema.decl_at(&["DECLAR", "DECLARBODY"]).unwrap();
    let mut data = FormData::new(code);
    let mut specs = Vec::new();
    for c in &doc.root.child("DECLARBODY").unwrap().children {
        let decl = schema.child_decl(body_decl, &c.name).unwrap();
        let ty = document::field_type(&schema, decl, None);
        let value: FieldValue = match ty {
            FieldType::Chk => true.into(),
            FieldType::Date | FieldType::Text | FieldType::Integer => c.text.clone().into(),
            _ => {
                let d: Decimal = c.text.parse().unwrap();
                if let FieldType::Decimal { max_scale, .. } = ty
                    && !specs.iter().any(|s: &FieldSpec| s.tag == c.name)
                {
                    specs.push(
                        FieldSpec::column(&c.name, "1", "Графа").ty(FieldType::Decimal {
                            min_scale: d.scale(),
                            max_scale,
                        }),
                    );
                }
                d.into()
            }
        };
        match c.attr("ROWNUM") {
            Some(r) => data.cell(&c.name, r.parse().unwrap(), value),
            None => data.set(&c.name, value),
        };
    }
    (head, data, specs)
}

#[test]
fn every_sample_is_rebuilt_byte_for_byte() {
    for code in SAMPLES {
        let (head, data, specs) = decompose(code);
        let schema = schemas::schema(code).unwrap();
        let text = document::render(&schema, &head, &data, &specs)
            .unwrap_or_else(|e| panic!("{code}: {e:#?}"));
        assert_eq!(text, sample_text(code), "{code}");
        assert_eq!(
            cp1251::encode(&text),
            std::fs::read(sample_path(code)).unwrap(),
            "{code}: bytes"
        );
        // The same values through the structure of the form generated from the XSD.
        let typed = forms::retype(&data)
            .unwrap_or_else(|| panic!("{code}: no structure"))
            .unwrap_or_else(|e| panic!("{code}: {e:#?}"));
        let again = document::render(&schema, &head, &typed, &specs)
            .unwrap_or_else(|e| panic!("{code}: {e:#?}"));
        assert_eq!(again, text, "{code}: through the structure");
        // The file name of the head is valid and parses back.
        let name = head.file_name(&schema).unwrap().render().unwrap();
        let parsed = regforms::filename::FileName::parse(&name).unwrap();
        assert_eq!(parsed.form_code(), code);
    }
}

#[test]
fn data_errors_are_reported_per_field() {
    let (head, mut data, specs) = decompose("J0200126");
    let schema = schemas::schema("J0200126").unwrap();
    data.set("R11GB", dec!(20024.69)); // kopecks in a whole-hryvnia line
    data.set("HNAME", "ТОВ «Кафе» Café"); // é is not in windows-1251
    data.set("R999GB", 1); // not in the schema
    data.cell("R90GB", 1, 1); // not a column
    let e = document::render(&schema, &head, &data, &specs).unwrap_err();
    let fields: Vec<&str> = e.iter().filter_map(|i| i.field.as_deref()).collect();
    assert_eq!(e.len(), 4, "{e:#?}");
    for f in ["R11GB", "HNAME", "R999GB", "R90GB"] {
        assert!(fields.contains(&f), "{f}: {e:#?}");
    }
    let kop = e
        .iter()
        .find(|i| i.field.as_deref() == Some("R11GB"))
        .unwrap();
    assert!(
        kop.message.contains("ціле число гривень без копійок"),
        "{}",
        kop.message
    );
    let enc = e
        .iter()
        .find(|i| i.field.as_deref() == Some("HNAME"))
        .unwrap();
    assert!(
        enc.message.contains("«é» (U+00E9)") && enc.message.contains("windows-1251"),
        "{}",
        enc.message
    );
}

#[test]
fn zero_amounts_of_optional_lines_are_not_written() {
    // Empty lines instead of zeros, except lines the rules require.
    let (head, mut data, specs) = decompose("J0200126");
    let schema = schemas::schema("J0200126").unwrap();
    data.set("R12GB", 0);
    let text = document::render(&schema, &head, &data, &specs).unwrap();
    assert!(!text.contains("<R12GB>"));
    let keep = [
        specs.clone(),
        vec![FieldSpec::new("R12GB", "1.2", "Операції за ставкою 7 %").keep_zero()],
    ]
    .concat();
    let text = document::render(&schema, &head, &data, &keep).unwrap();
    assert!(text.contains("<R12GB>0</R12GB>"));
}

// ---- packages through `assemble` (no database) ---------------------------------------------

/// The Kyiv tax offices of the samples, as the set `engine.tax_offices` gives them (SPR_STI).
fn kyiv_office(c_sti: u32) -> TaxOffice {
    let (name, district) = match c_sti {
        2650 => (
            "ГОЛОВНЕ УПРАВЛІННЯ ДПС У М.КИЄВІ, ЦЕНТРАЛЬНА ДЕРЖАВНА ПОДАТКОВА ІНСПЕКЦІЯ",
            "ГОЛОСІЇВСЬКИЙ Р-Н М.КИЄВА",
        ),
        _ => (
            "ГОЛОВНЕ УПРАВЛІННЯ ДПС У М.КИЄВІ, ЛІВОБЕРЕЖНА ДЕРЖАВНА ПОДАТКОВА ІНСПЕКЦІЯ",
            "ДАРНИЦЬКИЙ Р-Н М.КИЄВА",
        ),
    };
    TaxOffice {
        c_sti,
        c_reg: c_sti / 100,
        c_raj: c_sti % 100,
        name: name.into(),
        district: district.into(),
        region: "М.КИЇВ".into(),
    }
}

fn taxpayer(kind: TaxpayerKind) -> Taxpayer {
    let (tin, name, office) = match kind {
        TaxpayerKind::Legal => (
            "12345678",
            "ТОВАРИСТВО З ОБМЕЖЕНОЮ ВІДПОВІДАЛЬНІСТЮ \"ПРИКЛАД ТРЕЙД\"",
            2650,
        ),
        TaxpayerKind::Fop => ("3456789012", "Коваленко Андрій Петрович", 2651),
    };
    Taxpayer {
        org: Id::new(),
        kind,
        tin: tin.into(),
        name: name.into(),
        ipn: "123456789012".into(),
        address: "м. Київ, вул. Прикладна, буд. 1".into(),
        zip: "01001".into(),
        phone: String::new(),
        email: String::new(),
        kved: String::new(),
        kved_name: String::new(),
        katottg: String::new(),
        koatuu: String::new(),
        territory: String::new(),
        kopfg: String::new(),
        legal_form: String::new(),
        employees: None,
        director_name: kernel::SignatoryName::of("Іван ПЕТРЕНКО"),
        director_rnokpp: "1234567890".into(),
        accountant_name: kernel::SignatoryName::of("Олена ШЕВЧУК"),
        accountant_rnokpp: "2345678901".into(),
        tax_office: kyiv_office(office),
    }
}

fn request(t: Taxpayer, form: &str, period: ReportPeriod, today: &str) -> FillRequest {
    FillRequest {
        org: t.org,
        form: form.into(),
        period,
        state: DocState::Original,
        doc_id: None,
        params: Default::default(),
        taxpayer: t,
        today: NaiveDate::parse_from_str(today, "%Y-%m-%d").unwrap(),
        sequence: 1,
        submission_key: None,
        previous: None,
        linked_to: None,
    }
}

fn software() -> Option<String> {
    Some("chekchek (sample)".into())
}

#[test]
fn xml1_tax_invoice_from_typed_values() {
    // ПН № 15 від 15.10.2026, 10 × 120,00 + 500,00, ПДВ 20 %
    let pkg = FormPackage::new("J1201016")
        .periods(&[regforms::InYear::Month])
        .per_document("vat.tax_invoice")
        .table(
            regforms::TableSpec::new("Б", "Розділ Б")
                .column(
                    FieldSpec::column("RXXXXG6", "7", "Ціна").ty(FieldType::Decimal {
                        min_scale: 2,
                        max_scale: 12,
                    }),
                )
                .column(
                    FieldSpec::column("RXXXXG5", "6", "Кількість").ty(FieldType::Decimal {
                        min_scale: 0,
                        max_scale: 12,
                    }),
                )
                // ПДВ рядка: 2 знаки, до 6 дозволено
                .column(FieldSpec::column("RXXXXG11_10", "11", "Сума ПДВ").ty(
                    FieldType::Decimal {
                        min_scale: 2,
                        max_scale: 6,
                    },
                )),
        )
        .check(Check::new(
            "R04G11 = R03G11 + R01G7 + R01G109 + R01G14 + R01G9 + R01G8 + R01G10",
            "Загальна сума з ПДВ (розділ I) = ПДВ + обсяги за ставками (п. 7 Порядку № 1307)",
        ))
        .check(Check::new(
            "R03G11 = R03G7 + R03G109 + R03G14",
            "Загальна сума ПДВ = сума ПДВ за ставками",
        ))
        .check(Check::new(
            "R01G7 = sum(RXXXXG010)",
            "Обсяг за основною ставкою = сума рядків розділу Б",
        ));
    let fill = NaiveDate::from_ymd_opt(2026, 10, 15).unwrap();
    let mut d = J1201016::new(J1201016Required {
        HNUM: Int::from(15u32),
        HNAMESEL: "ТОВАРИСТВО З ОБМЕЖЕНОЮ ВІДПОВІДАЛЬНІСТЮ \"ПРИКЛАД ТРЕЙД\"".into(),
        HNAMEBUY: "ТОВ \"ПОКУПЕЦЬ ПЛЮС\"".into(),
        HKSEL: Int::code("123456789012"),
        HKBUY: "987654321098".into(),
    });
    d.HFILL = Some(fill);
    d.HTINSEL = Some("12345678".into());
    d.HKS = Some(Int::from(1u32));
    d.HTINBUY = Some("87654321".into());
    d.HKB = Some(Int::from(1u32));
    // 10 × 120,00 = 1 200,00 (ПДВ 240,00); 500,00 (ПДВ 100,00) → 1 700,00 + 340,00 = 2 040,00
    d.R04G11 = Some(Amount::new(dec!(2040)).into());
    d.R03G11 = Some(Amount::new(dec!(340)).into());
    d.R03G7 = Some(Amount::new(dec!(340)).into());
    d.R01G7 = Some(Amount::new(dec!(1700)).into());
    let rows = [
        (
            "Папір офісний А4, 500 арк.",
            Some("4802569000"),
            None,
            "шт",
            Some("2009"),
            dec!(10),
            dec!(120),
            dec!(1200),
            dec!(240),
        ),
        (
            "Послуги з доставки товару",
            None,
            Some("49.41.1"),
            "послуга",
            None,
            dec!(1),
            dec!(500),
            dec!(500),
            dec!(100),
        ),
    ];
    for (i, (desc, uktzed, dkpp, unit, kspovo, qty, price, base, vat)) in
        rows.into_iter().enumerate()
    {
        let r = i as u32 + 1;
        d.RXXXXG3S.set(r, desc);
        if let Some(u) = uktzed {
            d.RXXXXG4.set(r, u);
        }
        if let Some(k) = dkpp {
            d.RXXXXG33.set(r, k);
        }
        d.RXXXXG4S.set(r, unit);
        // КСПОВО has no «послуга»: графа 5 stays blank (Порядок № 1307 п. 16 пп. 3)
        if let Some(k) = kspovo {
            d.RXXXXG105_2S.set(r, k);
        }
        d.RXXXXG5.set(r, Qty::new(qty));
        d.RXXXXG6.set(r, Price::new(price));
        d.RXXXXG008.set(r, Int::code("20"));
        d.RXXXXG010.set(r, Amount::new(base));
        d.RXXXXG11_10.set(r, Amount::new(vat));
    }
    let d = d.into_data(J1201016Code::J1201016).with_doc_count(15);
    let req = request(
        taxpayer(TaxpayerKind::Legal),
        "J1201016",
        ReportPeriod::parse("2026-10").unwrap(),
        "2026-10-15",
    );
    let a = assemble(
        &pkg,
        &req,
        Numbering { c_doc_type: 0 },
        software(),
        Filled::new(d),
        vec![],
    );
    assert!(a.passed(), "{:#?}", a.issues);
    assert_eq!(a.files.len(), 1);
    let f = &a.files[0];
    assert_eq!(
        f.file_name,
        "26500012345678J1201016100000001511020262650.xml"
    );
    assert_eq!(f.xml, sample_text("J1201016"));
    assert_eq!(f.bytes, std::fs::read(sample_path("J1201016")).unwrap());
}

fn vat_package() -> FormPackage {
    FormPackage::new("J0200126")
        .periods(&[regforms::InYear::Month])
        .annex("J0200526")
        .field(FieldSpec::new("R11GB", "1.1", "Операції за основною ставкою, ПДВ"))
        .check(Check::new(
            "R90GB = R11GB + R12GB + R13GB + R231GB + R232GB + R233GB + R41GB + R411GB + R42GB + R421GB + R43GB + R431GB + R61GB + R62GB + R71GB + R722GB + R723GB + R80GB",
            "Рядок 9 = сума рядків податкових зобов'язань",
        ))
        .check(Check::new(
            "R170GB = R101GB + R102GB + R103GB + R111GB + R112GB + R113GB + R120GB + R131GB + R132GB + R140GB + R150GB + R160GB",
            "Рядок 17 = сума рядків податкового кредиту",
        ))
        .check(Check::new("R180GB = max(0, R90GB - R170GB)", "Рядок 18 = рядок 9 − рядок 17, якщо більше нуля"))
        .check(Check::new(
            "J0200526.R021G6 = R101GA + R102GA + R103GA",
            "Підсумок т. 2.1 Д1 (обсяг) = рядки 10.1–10.3 колонка А",
        ))
}

fn vat_filled() -> Filled {
    // приклад 3 (жовтень 2026)
    let mut d = J0200126::new();
    d.R11GA = Some(Dec0::from(100123));
    d.R11GB = Some(Dec0::from(20025));
    d.R71GA = Some(Dec0::from(-240));
    d.R71GB = Some(Dec0::from(-48));
    d.R90GB = Some(Dec0::from(19977));
    d.R101GA = Some(Dec0::from(60000));
    d.R101GB = Some(Dec0::from(12000));
    d.R111GA = Some(Dec0::from(10000));
    d.R111GB = Some(Dec0::from(2000));
    d.R160GB = Some(Dec0::from(1500));
    d.R161GB = Some(Dec0::from(1500));
    d.R170GB = Some(Dec0::from(15500));
    d.R180GB = Some(Dec0::from(4477));
    d.HD1 = true;
    let mut d1 = J0200526::new();
    for (r, (ipn, m, base, vat)) in [
        ("111111111111", 10, dec!(45000.30), dec!(9000.06)),
        ("222222222222", 9, dec!(15000.10), dec!(3000.02)),
    ]
    .into_iter()
    .enumerate()
    {
        let r = r as u32 + 1;
        let (base, vat) = (Dec2::exact(base).unwrap(), Dec2::exact(vat).unwrap());
        d1.T21RXXXXG2.set(r, Int::code(ipn));
        d1.T21RXXXXG31.set(r, m);
        d1.T21RXXXXG32.set(r, 2026);
        d1.T21RXXXXG6.set(r, base);
        d1.T21RXXXXG7.set(r, vat);
        d1.T21RXXXXG10.set(r, vat);
    }
    d1.R021G6 = Some(Dec0::from(60000));
    d1.R021G7 = Some(Dec0::from(12000));
    d1.R021G10 = Some(Dec0::from(12000));
    Filled::new(d.into_data(J0200126Code::J0200126)).annex(d1.into_data(J0200526Code::J0200526))
}

#[test]
fn xml3_vat_declaration_with_annex_d1() {
    let pkg = vat_package();
    assert_eq!(pkg.problems(), Vec::<String>::new());
    let req = request(
        taxpayer(TaxpayerKind::Legal),
        "J0200126",
        ReportPeriod::parse("2026-10").unwrap(),
        "2026-11-10",
    );
    let a = assemble(
        &pkg,
        &req,
        Numbering { c_doc_type: 0 },
        software(),
        vat_filled(),
        vec![],
    );
    assert!(a.passed(), "{:#?}", a.issues);
    let names: Vec<&str> = a.files.iter().map(|f| f.file_name.as_str()).collect();
    assert_eq!(
        names,
        [
            "26500012345678J0200126100000000111020262650.xml",
            "26500012345678J0200526100000000111020262650.xml"
        ]
    );
    assert_eq!(a.files[0].role, Role::Main);
    assert_eq!(a.files[1].role, Role::Annex);
    assert_eq!(a.files[0].xml, sample_text("J0200126"));
    assert_eq!(a.files[1].xml, sample_text("J0200526"));
}

#[test]
fn controls_and_states_are_checked() {
    let pkg = vat_package();
    let mut filled = vat_filled();
    filled.main.set("R180GB", 4478);
    let mut req = request(
        taxpayer(TaxpayerKind::Legal),
        "J0200126",
        ReportPeriod::parse("2026-10").unwrap(),
        "2026-11-10",
    );
    let a = assemble(
        &pkg,
        &req,
        Numbering { c_doc_type: 0 },
        software(),
        filled,
        vec![],
    );
    assert!(!a.passed());
    let e: Vec<_> = a.errors().collect();
    assert_eq!(e.len(), 1, "{e:#?}");
    assert_eq!(e[0].field.as_deref(), Some("R180GB"));
    assert!(e[0].message.contains("4478 ≠ 4477"), "{}", e[0].message);
    // The VAT return has no HZU: a clarifying return is the separate form J0217026.
    req.state = DocState::Clarifying;
    let a = assemble(
        &pkg,
        &req,
        Numbering { c_doc_type: 1 },
        software(),
        vat_filled(),
        vec![],
    );
    assert!(
        a.errors().any(|i| i.message.contains("J0217026")),
        "{:#?}",
        a.issues
    );
    // «звітний новий»: HZN, C_DOC_STAN 2, C_DOC_TYPE 1 in the head, the name and the links
    req.state = DocState::New;
    let a = assemble(
        &pkg,
        &req,
        Numbering { c_doc_type: 1 },
        software(),
        vat_filled(),
        vec![],
    );
    assert!(a.passed(), "{:#?}", a.issues);
    assert_eq!(
        a.files[0].file_name,
        "26500012345678J0200126201000000111020262650.xml"
    );
    assert!(a.files[0].xml.contains("<HZN>1</HZN>") && !a.files[0].xml.contains("<HZ>"));
    assert!(
        a.files[0]
            .xml
            .contains("<C_DOC_TYPE>1</C_DOC_TYPE><C_DOC_CNT>1</C_DOC_CNT>")
    );
    assert!(
        a.files[1]
            .xml
            .contains("<FILENAME>26500012345678J0200126201000000111020262650.xml</FILENAME>")
    );
}

#[test]
fn annex_of_another_package_is_refused() {
    let pkg = vat_package();
    let mut f = vat_filled();
    f.annexes.push(FormData::new("J0510111"));
    let req = request(
        taxpayer(TaxpayerKind::Legal),
        "J0200126",
        ReportPeriod::parse("2026-10").unwrap(),
        "2026-11-10",
    );
    let a = assemble(
        &pkg,
        &req,
        Numbering { c_doc_type: 0 },
        software(),
        f,
        vec![],
    );
    assert!(a.errors().any(|i| i.form == "J0510111"), "{:#?}", a.issues);
}

#[test]
fn xml6_profit_tax_return_links_financial_statements() {
    // приклади 5, 6: J0100130 за 2026 рік + J0901107
    let profit = FormPackage::new("J0100130")
        .from_year_start(
            &[TaxPeriodKind::Year],
            regforms::PreStart::Warn, /* a test form */
        )
        .linked("J0901107");
    let fs = FormPackage::new("J0901107").from_year_start(
        &[TaxPeriodKind::Year],
        regforms::PreStart::Warn, /* a test form */
    );
    let (_, sample_profit, _) = decompose("J0100130");
    let (_, sample_fs, _) = decompose("J0901107");
    let req = request(
        taxpayer(TaxpayerKind::Legal),
        "J0100130",
        ReportPeriod::parse("2026-Y").unwrap(),
        "2027-02-20",
    );
    let a = assemble(
        &profit,
        &req,
        Numbering { c_doc_type: 0 },
        software(),
        Filled::new(sample_profit),
        vec![(&fs, Filled::new(sample_fs))],
    );
    assert!(a.passed(), "{:#?}", a.issues);
    assert_eq!(
        a.files[0].file_name,
        "26500012345678J0100130100000000151220262650.xml"
    );
    assert_eq!(
        a.files[1].file_name,
        "26500012345678J0901107100000000151220262650.xml"
    );
    assert_eq!(a.files[1].role, Role::Linked);
    assert_eq!(a.files[0].xml, sample_text("J0100130"));
    // The statements refer back to the return (TYPE 2).
    assert!(a.files[1].xml.contains("<DOC NUM=\"1\" TYPE=\"2\"><C_DOC>J01</C_DOC><C_DOC_SUB>001</C_DOC_SUB><C_DOC_VER>30</C_DOC_VER>"));
}

#[test]
fn xml7_fop_declaration_file_name() {
    // приклад 7: ФОП 3 група 5 %, рік 2026, ДПІ 2651
    let pkg = FormPackage::new("F0103309")
        .from_year_start(
            &[
                TaxPeriodKind::Quarter,
                TaxPeriodKind::HalfYear,
                TaxPeriodKind::NineMonths,
                TaxPeriodKind::Year,
            ],
            regforms::PreStart::Warn, /* a test form */
        )
        .check(Check::new(
            "R011G3 = round(R006G3 * 0.05, 2)",
            "Рядок 11 = рядок 06 × 5 %",
        ))
        .check(Check::new(
            "R0141G3 = R012G3 - R013G3",
            "Рядок 14.1 = рядок 12 − рядок 13",
        ))
        // Line 14 is required by the official form (blank-required.tsv), so it is described.
        .field(FieldSpec::new(
            "R014G3",
            "14",
            "Загальна сума єдиного податку",
        ));
    let (_, mut data, _) = decompose("F0103309");
    // Standard fields come from the card: remove them from the sample values.
    for t in ["HZ", "HY", "HZY", "HSTI", "HNAME", "HLOC", "HTIN"] {
        data.values.remove(t);
    }
    let mut t = taxpayer(TaxpayerKind::Fop);
    t.address = "м. Київ, вул. Прикладна, буд. 2, кв. 3".into();
    t.director_rnokpp.clear();
    t.accountant_name = kernel::SignatoryName::BLANK;
    t.accountant_rnokpp.clear();
    t.ipn.clear();
    t.zip.clear();
    t.director_name = kernel::SignatoryName::of("Андрій КОВАЛЕНКО");
    let req = request(
        t,
        "F0103309",
        ReportPeriod::parse("2026-Y").unwrap(),
        "2027-02-05",
    );
    let a = assemble(
        &pkg,
        &req,
        Numbering { c_doc_type: 0 },
        software(),
        Filled::new(data),
        vec![],
    );
    assert!(a.passed(), "{:#?}", a.issues);
    assert_eq!(
        a.files[0].file_name,
        "26513456789012F0103309100000000151220262651.xml"
    );
    assert_eq!(a.files[0].xml, sample_text("F0103309"));
}

#[test]
fn period_of_the_form_is_checked() {
    let pkg = FormPackage::new("J0500111")
        .periods(&[regforms::InYear::Month])
        .valid_from(kernel::period!(2026, 7));
    assert!(
        pkg.applies_to(&ReportPeriod::parse("2026-10").unwrap())
            .is_ok()
    );
    let e = pkg
        .applies_to(&ReportPeriod::parse("2026-06").unwrap())
        .unwrap_err();
    assert!(e.contains("липень 2026"), "{e}");
    let e = pkg
        .applies_to(&ReportPeriod::parse("2026-Q3").unwrap())
        .unwrap_err();
    assert!(e.contains("місяць"), "{e}");
}

#[test]
fn package_definition_problems_are_found() {
    let pkg = FormPackage::new("J0200126")
        .annex("J0510111")
        .field(FieldSpec::new("R999GB", "99", "Немає такого рядка"))
        .check(Check::new("R90GB = ", "x"));
    let p = pkg.problems();
    assert_eq!(p.len(), 4, "{p:#?}"); // annex, field, check, no period kinds
}

/// Builds the VAT return of example 3 for the card `t`.
fn vat_with(t: Taxpayer, filled: Filled) -> regforms::Assembled {
    let req = request(
        t,
        "J0200126",
        ReportPeriod::parse("2026-10").unwrap(),
        "2026-11-10",
    );
    assemble(
        &vat_package(),
        &req,
        Numbering { c_doc_type: 0 },
        software(),
        filled,
        vec![],
    )
}

#[test]
fn missing_director_rnokpp_is_reported_as_a_card_requisite() {
    // Порядок заповнення декларації з ПДВ (наказ МФУ № 21): підпис керівника з РНОКПП; HKBOS
    // обов'язковий у XSD J0200126 і J0200526
    let mut t = taxpayer(TaxpayerKind::Legal);
    t.director_rnokpp.clear();
    let a = vat_with(t, vat_filled());
    assert!(!a.passed());
    let e: Vec<_> = a.errors().collect();
    // One problem for the return and Д1 together, no XSD message about HKBOS.
    assert_eq!(e.len(), 1, "{e:#?}");
    assert_eq!(e[0].field.as_deref(), Some("organization.directorRnokpp"));
    assert_eq!(e[0].source, regforms::IssueSource::Data);
    assert!(
        e[0].message
            .starts_with("У картці організації не заповнено РНОКПП керівника"),
        "{}",
        e[0].message
    );
    assert!(!a.issues.iter().any(|i| i.message.contains("бракує")));
    // The files are still built for preview.
    assert_eq!(a.files.len(), 2);
}

#[test]
fn missing_director_name_and_invalid_rnokpp_point_at_the_card() {
    let mut t = taxpayer(TaxpayerKind::Legal);
    t.director_name = kernel::SignatoryName::BLANK;
    t.director_rnokpp = "12345".into();
    let a = vat_with(t, vat_filled());
    let fields: Vec<_> = a.errors().map(|i| i.field.as_deref()).collect();
    assert_eq!(
        fields,
        [
            Some("organization.directorName"),
            Some("organization.directorRnokpp")
        ],
        "{:#?}",
        a.issues
    );
    let rnokpp = a.errors().nth(1).unwrap();
    assert!(
        rnokpp.message.contains("«12345»") && rnokpp.message.contains("10 цифр"),
        "{}",
        rnokpp.message
    );
}

#[test]
fn chief_accountant_rnokpp_is_optional() {
    // HKBUH: minOccurs="0", the return is valid without it; since the card names an accountant, the
    // accountant is warned
    let mut t = taxpayer(TaxpayerKind::Legal);
    t.accountant_rnokpp.clear();
    let a = vat_with(t, vat_filled());
    assert!(a.passed(), "{:#?}", a.issues);
    let w: Vec<_> = a
        .issues
        .iter()
        .filter(|i| i.severity == regforms::Severity::Warning)
        .collect();
    assert_eq!(w.len(), 1, "{w:#?}");
    assert_eq!(w[0].field.as_deref(), Some("organization.accountantRnokpp"));
    assert!(!a.files[0].xml.contains("<HKBUH>"));
    // No chief accountant at all (the director keeps the books): no warning.
    let mut t = taxpayer(TaxpayerKind::Legal);
    t.accountant_name = kernel::SignatoryName::BLANK;
    t.accountant_rnokpp.clear();
    let a = vat_with(t, vat_filled());
    assert!(a.passed() && a.issues.is_empty(), "{:#?}", a.issues);
}

#[test]
fn signature_set_by_the_module_is_not_taken_from_the_card() {
    let mut t = taxpayer(TaxpayerKind::Legal);
    t.director_rnokpp.clear();
    let mut filled = vat_filled();
    filled.main.set("HKBOS", "3456789012");
    filled.annexes[0].set("HKBOS", "3456789012");
    let a = vat_with(t, filled);
    assert!(a.passed(), "{:#?}", a.issues);
    assert!(a.files[0].xml.contains("<HKBOS>3456789012</HKBOS>"));
}

#[test]
fn fop_without_name_for_signature() {
    let pkg = FormPackage::new("F0103309")
        .from_year_start(
            &[TaxPeriodKind::Year],
            regforms::PreStart::Warn, /* a test form */
        )
        // Line 14 is required by the official form (blank-required.tsv), so it is described.
        .field(FieldSpec::new(
            "R014G3",
            "14",
            "Загальна сума єдиного податку",
        ));
    let (_, mut data, _) = decompose("F0103309");
    for t in ["HZ", "HY", "HZY", "HSTI", "HNAME", "HLOC", "HTIN", "HBOS"] {
        data.values.remove(t);
    }
    let mut t = taxpayer(TaxpayerKind::Fop);
    t.director_name = kernel::SignatoryName::BLANK;
    t.director_rnokpp.clear();
    t.accountant_name = kernel::SignatoryName::BLANK;
    t.accountant_rnokpp.clear();
    let req = request(
        t,
        "F0103309",
        ReportPeriod::parse("2026-Y").unwrap(),
        "2027-02-05",
    );
    let a = assemble(
        &pkg,
        &req,
        Numbering { c_doc_type: 0 },
        software(),
        Filled::new(data),
        vec![],
    );
    let e: Vec<_> = a.errors().collect();
    assert_eq!(e.len(), 1, "{e:#?}");
    assert_eq!(e[0].field.as_deref(), Some("organization.directorName"));
    assert!(e[0].message.contains("підприємця"), "{}", e[0].message);
}
