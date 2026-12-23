//! The form structures generated from the XSD (`regforms::forms`, `build.rs`) must describe every
//! embedded schema exactly as the serializer sees it at run time, read every sample in
//! `engine/crates/regforms/xsd` and report data that does not fit them.

use std::collections::BTreeSet;
use std::path::Path;

use pretty_assertions::assert_eq;
use regforms::document::{self, FormData};
use regforms::forms::{
    self, Column, Dec0, Dec2, Form, FormCode, Int, J0200126, J0200126Code, J1201016, J1201016Code,
    J1201016Required,
};
use regforms::values::{FieldType, FieldValue};
use regforms::xsd::body;
use regforms::{filed, schemas};
use rust_decimal_macros::dec;

#[test]
fn every_embedded_schema_has_its_structure() {
    let embedded: BTreeSet<&str> = schemas::SCHEMAS.iter().map(|s| s.code).collect();
    let generated: BTreeSet<&str> = forms::CODES.iter().copied().collect();
    assert_eq!(generated, embedded);
}

#[test]
fn the_structures_follow_the_runtime_model_of_the_schemas() {
    for e in schemas::SCHEMAS {
        let schema = schemas::schema(e.code).unwrap();
        let slots = body::slots(&schema, "DECLARBODY").unwrap();
        let fields = forms::fields(e.code).unwrap_or_else(|| panic!("{}", e.code));
        let runtime: Vec<(String, FieldType, bool, bool)> = slots
            .iter()
            .map(|s| {
                (
                    s.decl.name.clone(),
                    document::field_type(&schema, s.decl, None),
                    s.required,
                    s.column,
                )
            })
            .collect();
        let generated: Vec<(String, FieldType, bool, bool)> = fields
            .iter()
            .map(|f| {
                (
                    f.tag.to_string(),
                    FieldType::from(f.kind),
                    f.required,
                    f.column,
                )
            })
            .collect();
        assert_eq!(generated, runtime, "{}", e.code);
    }
}

#[test]
fn the_editions_of_one_body_share_a_structure() {
    // The tax invoice of a legal entity and of an individual VAT payer (наказ № 1307).
    assert_eq!(
        J1201016Code::ALL
            .iter()
            .map(|c| c.as_str())
            .collect::<Vec<_>>(),
        ["F1201016", "J1201016"]
    );
    assert_eq!(
        J1201016Code::parse("F1201016"),
        Some(J1201016Code::F1201016)
    );
    assert_eq!(J1201016Code::parse("J1201216"), None);
    let f: forms::F1201016 = J1201016::new(J1201016Required {
        HNUM: Int::from(1u32),
        HNAMESEL: "ПРОДАВЕЦЬ".into(),
        HNAMEBUY: "ПОКУПЕЦЬ".into(),
        HKSEL: Int::code("123456789012"),
        HKBUY: "987654321098".into(),
    });
    assert_eq!(f.into_data(J1201016Code::F1201016).code, "F1201016");
}

/// The file names of the samples in `engine/crates/regforms/xsd`: `sample.xml` for a folder's main
/// form, `sample-<code>.xml` for the others.
fn samples() -> Vec<(String, std::path::PathBuf)> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("xsd");
    let mut out = Vec::new();
    for e in schemas::SCHEMAS {
        let name = if e.package == e.code {
            "sample.xml".to_string()
        } else {
            format!("sample-{}.xml", e.code)
        };
        let path = dir.join(e.package).join(name);
        if path.exists() {
            out.push((e.code.to_string(), path));
        }
    }
    out
}

#[test]
fn every_sample_reads_into_its_structure() {
    let samples = samples();
    assert!(samples.len() >= 40, "{}", samples.len());
    for (code, path) in samples {
        // A filed file: every value is text, as in the file.
        let data = filed::read_form(&code, &std::fs::read(&path).unwrap()).unwrap();
        let typed = forms::retype(&data)
            .unwrap_or_else(|| panic!("{code}: no structure"))
            .unwrap_or_else(|e| panic!("{code}: {e:#?}"));
        let tags = |d: &FormData| -> BTreeSet<String> {
            d.values.keys().chain(d.rows.keys()).cloned().collect()
        };
        assert_eq!(tags(&typed), tags(&data), "{code}");
        // The cells of the columns keep their rows.
        for (tag, rows) in &data.rows {
            let keys: Vec<&u32> = rows.keys().collect();
            let back: Vec<&u32> = typed.rows[tag].keys().collect();
            assert_eq!(back, keys, "{code} {tag}");
        }
    }
}

#[test]
fn a_filed_return_reads_typed() {
    // The clarifying VAT calculation takes column 4 from the filed return (Порядок № 21 розд. VI
    // п. 2): the values are typed by the form's XSD.
    let xml = "<?xml version=\"1.0\" encoding=\"windows-1251\"?><DECLAR><DECLARHEAD><TIN>1</TIN></DECLARHEAD><DECLARBODY><HZY>2026</HZY><HZM>10</HZM><R11GA>100123</R11GA><R11GB>-20</R11GB><HD1>1</HD1></DECLARBODY></DECLAR>";
    let data = filed::read_form("J0200126", &regforms::cp1251::encode(xml)).unwrap();
    let r = J0200126::read(&data).unwrap();
    assert_eq!(r.R11GB, Some(Dec0::from(-20)));
    assert_eq!(r.R11GA, Some(Dec0::from(100123)));
    assert!(r.HD1);
    assert_eq!(r.HZY, Some(Int::code("2026")));
    assert_eq!(r.R12GB, None);
}

#[test]
fn data_that_does_not_fit_the_structure_is_reported_per_field() {
    let mut d = FormData::new("J0200126");
    d.set("R11GB", dec!(20024.69)) // kopecks in a whole-hryvnia line
        .set("R999GB", 1) // not in the schema
        .set("HFILL", "31022026"); // no such date
    d.cell("R90GB", 1, 1); // not a column
    let e = J0200126::read(&d).unwrap_err();
    let fields: Vec<&str> = e.iter().filter_map(|i| i.field.as_deref()).collect();
    assert_eq!(fields, ["R999GB", "R11GB", "R90GB", "HFILL"], "{e:#?}");
    assert!(e[1].message.contains("20024.69"), "{}", e[1].message);
    // The data of another form.
    let e = J0200126::read(&FormData::new("J0200526")).unwrap_err();
    assert!(
        e[0].message.contains("F0200126, J0200126"),
        "{}",
        e[0].message
    );
    // A required field of the tax invoice.
    let mut pn = FormData::new("J1201016");
    pn.set("HNUM", 1).set("HNAMESEL", "А").set("HNAMEBUY", "Б");
    pn.set("HKSEL", "1").set("HKBUY", "2");
    let e = J1201016::read(&pn).unwrap_err();
    assert_eq!(e.len(), 1, "{e:#?}");
    assert_eq!(e[0].field.as_deref(), Some("RXXXXG3S"), "{e:#?}");
}

#[test]
fn a_structure_writes_what_the_tags_wrote() {
    // The same values put by tag and by field give the same data.
    let mut by_tag = FormData::new("J0200126");
    by_tag
        .set("R11GA", 100123)
        .set("R11GB", 20025)
        .flag("HD1", true)
        .flag("HD2", false);
    let mut f = J0200126::new();
    f.R11GA = Some(Dec0::from(100123));
    f.R11GB = Some(Dec0::round_uah(dec!(20024.69)));
    f.HD1 = true;
    assert_eq!(f.into_data(J0200126Code::J0200126), by_tag);
    // a column
    let mut col: Column<Dec2> = Column::new();
    col.set(2, kernel::Amount::new(dec!(5)))
        .set(1, Dec2::exact(dec!(1.5)).unwrap());
    let cells: Vec<(u32, FieldValue)> = col
        .iter()
        .map(|(r, v)| (r, FieldValue::Number(v.decimal())))
        .collect();
    assert_eq!(
        cells,
        [
            (1, FieldValue::Number(dec!(1.5))),
            (2, FieldValue::Number(dec!(5.00)))
        ]
    );
    assert_eq!(Dec2::exact(dec!(1.005)), None);
}
