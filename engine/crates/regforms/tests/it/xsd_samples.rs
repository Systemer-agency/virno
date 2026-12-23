//! Every sample in `engine/crates/regforms/xsd` must pass our validator, and `xmllint` (if
//! installed) must agree on every sample and on every negative case.

use std::path::{Path, PathBuf};

use regforms::xsd::{ViolationKind, validate};
use regforms::{schemas, xml};

fn xsd_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("xsd")
}

/// `(form code, path)` of every `sample*.xml`.
fn samples() -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    for dir in std::fs::read_dir(xsd_dir()).unwrap() {
        let dir = dir.unwrap().path();
        if !dir.is_dir() {
            continue;
        }
        let pkg = dir.file_name().unwrap().to_str().unwrap().to_string();
        for f in std::fs::read_dir(&dir).unwrap() {
            let f = f.unwrap().path();
            let name = f.file_name().unwrap().to_str().unwrap().to_string();
            if let Some(stem) = name
                .strip_prefix("sample")
                .and_then(|s| s.strip_suffix(".xml"))
            {
                let code = stem.strip_prefix('-').unwrap_or(&pkg).to_string();
                out.push((code, f));
            }
        }
    }
    out.sort();
    out
}

fn violations(code: &str, bytes: &[u8]) -> Vec<regforms::xsd::Violation> {
    let schema = schemas::schema(code).unwrap();
    let (text, _) = xml::decode(bytes).unwrap();
    let doc = xml::parse(&text).unwrap();
    validate(&schema, &doc.root)
}

#[test]
fn all_samples_are_valid() {
    let samples = samples();
    assert_eq!(
        samples.len(),
        48,
        "engine/crates/regforms/xsd has 48 samples"
    );
    for (code, path) in &samples {
        let bytes = std::fs::read(path).unwrap();
        let v = violations(code, &bytes);
        assert!(v.is_empty(), "{}: {v:#?}", path.display());
    }
}

#[test]
fn every_embedded_schema_loads_and_its_patterns_compile() {
    for e in schemas::SCHEMAS {
        let s = schemas::schema(e.code).unwrap_or_else(|err| panic!("{}: {err}", e.code));
        assert_eq!(s.root().unwrap().name, "DECLAR", "{}", e.code);
        for (name, st) in &s.simple_types {
            for p in &st.facets.patterns {
                regforms::xsd::pattern::compile(p)
                    .unwrap_or_else(|err| panic!("{}: {name}: {err}", e.code));
            }
        }
        // C_DOC/C_DOC_SUB/C_DOC_VER are fixed and spell the code
        let c = format!(
            "{}{}{:0>2}",
            s.head_fixed("C_DOC").unwrap(),
            s.head_fixed("C_DOC_SUB").unwrap(),
            s.head_fixed("C_DOC_VER").unwrap()
        );
        assert_eq!(c, e.code);
    }
}

#[test]
fn common_types_copies_are_identical() {
    // One copy of the DPS in every J…/F… folder, one of Derzhstat in every S… folder.
    for dir in std::fs::read_dir(xsd_dir()).unwrap() {
        let dir = dir.unwrap().path();
        let ct = dir.join("common_types.xsd");
        if ct.exists() {
            let pkg = dir.file_name().unwrap().to_str().unwrap();
            let format = schemas::format_of(pkg);
            assert_eq!(
                format == regforms::XmlFormat::Derzhstat,
                pkg.starts_with('S'),
                "{pkg}"
            );
            assert_eq!(
                std::fs::read(&ct).unwrap(),
                schemas::common_types(format),
                "{}",
                ct.display()
            );
        }
    }
}

#[test]
fn every_xsd_file_is_embedded() {
    for dir in std::fs::read_dir(xsd_dir()).unwrap() {
        let dir = dir.unwrap().path();
        if !dir.is_dir() {
            continue;
        }
        for f in std::fs::read_dir(&dir).unwrap() {
            let f = f.unwrap().path();
            let name = f.file_name().unwrap().to_str().unwrap();
            if let Some(code) = name.strip_suffix(".xsd")
                && code != "common_types"
            {
                let e = schemas::embedded(code).unwrap_or_else(|| panic!("{code} not embedded"));
                assert_eq!(std::fs::read(&f).unwrap(), e.bytes);
            }
        }
    }
}

// ---- negative tests (XML-N) ----------------------------------

fn sample(code: &str) -> String {
    let pkg = schemas::embedded(code).unwrap().package;
    let file = if pkg == code {
        "sample.xml".to_string()
    } else {
        format!("sample-{code}.xml")
    };
    let bytes = std::fs::read(xsd_dir().join(pkg).join(file)).unwrap();
    xml::decode(&bytes).unwrap().0
}

fn check(code: &str, text: &str) -> Vec<regforms::xsd::Violation> {
    let doc = xml::parse(text).unwrap();
    validate(&schemas::schema(code).unwrap(), &doc.root)
}

#[test]
fn kopecks_in_dgdecimal0_are_rejected() {
    // Declaration on VAT: amounts in whole hryvnias (п. 4 розд. III Порядку № 21).
    let text = sample("J0200126").replace("<R11GB>20025</R11GB>", "<R11GB>20024.69</R11GB>");
    let v = check("J0200126", &text);
    assert_eq!(v.len(), 1, "{v:#?}");
    assert_eq!(v[0].kind, ViolationKind::Value);
    assert_eq!(v[0].field, "R11GB");
    assert!(
        v[0].message
            .starts_with("Поле R11GB: ціле число без копійок"),
        "{}",
        v[0].message
    );
    // 12.00 is a valid DGdecimal0
    let ok = sample("J0200126").replace("<R11GB>20025</R11GB>", "<R11GB>20025.00</R11GB>");
    assert!(check("J0200126", &ok).is_empty());
}

#[test]
fn integer_in_dgdecimal1_is_rejected() {
    // Small enterprise statements: thousands with one decimal (НП(С)БО 25).
    let text = sample("J0901107").replace("<R1100G4>850.5</R1100G4>", "<R1100G4>850</R1100G4>");
    let v = check("J0901107", &text);
    assert_eq!(v.len(), 1, "{v:#?}");
    assert_eq!(v[0].field, "R1100G4");
    assert!(
        v[0].message.contains("одним або двома знаками"),
        "{}",
        v[0].message
    );
}

#[test]
fn empty_required_koatuu_is_rejected() {
    let text = sample("J0901107").replace("<HKOATUU>8000000000</HKOATUU>", "<HKOATUU></HKOATUU>");
    let v = check("J0901107", &text);
    assert!(
        v.iter()
            .any(|v| v.field == "HKOATUU" && v.kind == ViolationKind::Value),
        "{v:#?}"
    );
    let missing = sample("J0901107").replace("<HKOATUU>8000000000</HKOATUU>", "");
    let v = check("J0901107", &missing);
    assert!(
        v.iter()
            .any(|v| v.kind == ViolationKind::Missing && v.message.contains("HKOATUU")),
        "{v:#?}"
    );
}

#[test]
fn wrong_element_order_is_rejected() {
    let text = sample("J0200126").replace(
        "<R11GA>100123</R11GA><R11GB>20025</R11GB>",
        "<R11GB>20025</R11GB><R11GA>100123</R11GA>",
    );
    let v = check("J0200126", &text);
    assert_eq!(v.len(), 1, "{v:#?}");
    assert_eq!(v[0].kind, ViolationKind::Order);
    assert!(v[0].message.contains("порядок"), "{}", v[0].message);
}

#[test]
fn unknown_element_and_attribute_are_rejected() {
    let text = sample("J0200126").replace("<HZ>1</HZ>", "<HZ>1</HZ><R999GB>1</R999GB>");
    let v = check("J0200126", &text);
    assert!(
        v.iter()
            .any(|v| v.kind == ViolationKind::Unexpected && v.field == "R999GB"),
        "{v:#?}"
    );
    let text = sample("J0200126").replace("<DECLAR ", "<DECLAR demo=\"true\" ");
    let v = check("J0200126", &text);
    assert!(
        v.iter().any(|v| v.kind == ViolationKind::Attribute),
        "{v:#?}"
    );
}

#[test]
fn choice_alternatives_are_exclusive() {
    let text = sample("J0200126").replace("<HZ>1</HZ>", "<HZ>1</HZ><HZN>1</HZN>");
    let v = check("J0200126", &text);
    assert!(v.iter().any(|v| v.kind == ViolationKind::Choice), "{v:#?}");
}

#[test]
fn fixed_version_and_duplicate_rownum_are_rejected() {
    let text = sample("J0900108").replace("<C_DOC_VER>8</C_DOC_VER>", "<C_DOC_VER>08</C_DOC_VER>");
    let v = check("J0900108", &text);
    assert!(
        v.iter()
            .any(|v| v.kind == ViolationKind::Fixed && v.field == "C_DOC_VER"),
        "{v:#?}"
    );
    let text = sample("J1201016").replace("<RXXXXG3S ROWNUM=\"2\">", "<RXXXXG3S ROWNUM=\"1\">");
    let v = check("J1201016", &text);
    assert!(v.iter().any(|v| v.kind == ViolationKind::Unique), "{v:#?}");
}

#[test]
fn bad_date_and_missing_rownum_are_rejected() {
    let text = sample("J1201016").replace("<HFILL>15102026</HFILL>", "<HFILL>31022026</HFILL>");
    let v = check("J1201016", &text);
    assert!(
        v.iter()
            .any(|v| v.field == "HFILL" && v.message.contains("ддммрррр")),
        "{v:#?}"
    );
    let text = sample("J1201016").replace("<RXXXXG4 ROWNUM=\"1\">", "<RXXXXG4>");
    let v = check("J1201016", &text);
    assert!(
        v.iter()
            .any(|v| v.kind == ViolationKind::Attribute && v.field == "RXXXXG4"),
        "{v:#?}"
    );
}

#[test]
fn several_errors_are_reported_at_once() {
    let text = sample("J0200126")
        .replace("<R11GB>20025</R11GB>", "<R11GB>20024.69</R11GB>")
        .replace("<R90GB>19977</R90GB>", "<R90GB>abc</R90GB>")
        .replace("<HSTI>", "<HSTIX>")
        .replace("</HSTI>", "</HSTIX>");
    let v = check("J0200126", &text);
    assert!(v.len() >= 3, "{v:#?}");
}

// ---- xmllint as an oracle -----------------------------------------------------------------

fn xmllint() -> bool {
    std::process::Command::new("xmllint")
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
}

/// Writes `text` (as windows-1251) next to a copy of the schema folder and runs xmllint.
fn xmllint_accepts(code: &str, text: &str) -> bool {
    let pkg = schemas::embedded(code).unwrap().package;
    let tmp =
        std::env::var("TMPDIR").unwrap_or_else(|_| std::env::temp_dir().display().to_string());
    let dir = Path::new(&tmp).join(format!("regforms-xmllint-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join(format!(
        "{code}-{:x}.xml",
        text.len() * 31 + text.bytes().map(usize::from).sum::<usize>()
    ));
    let (bytes, _, _) = encoding_rs::WINDOWS_1251.encode(text);
    std::fs::write(&file, &bytes).unwrap();
    let schema = xsd_dir().join(pkg).join(format!("{code}.xsd"));
    let out = std::process::Command::new("xmllint")
        .arg("--noout")
        .arg("--schema")
        .arg(&schema)
        .arg(&file)
        .output()
        .unwrap();
    let _ = std::fs::remove_file(&file);
    out.status.success()
}

#[test]
fn xmllint_agrees_with_our_validator() {
    if !xmllint() {
        eprintln!("xmllint не встановлено: перевірку оракулом пропущено");
        return;
    }
    let mut cases: Vec<(String, String)> = Vec::new();
    for (code, path) in samples() {
        let text = xml::decode(&std::fs::read(path).unwrap()).unwrap().0;
        cases.push((code, text));
    }
    let neg = [
        (
            "J0200126",
            "<R11GB>20025</R11GB>",
            "<R11GB>20024.69</R11GB>",
        ),
        (
            "J0901107",
            "<R1100G4>850.5</R1100G4>",
            "<R1100G4>850</R1100G4>",
        ),
        (
            "J0901107",
            "<HKOATUU>8000000000</HKOATUU>",
            "<HKOATUU></HKOATUU>",
        ),
        (
            "J0200126",
            "<R11GA>100123</R11GA><R11GB>20025</R11GB>",
            "<R11GB>20025</R11GB><R11GA>100123</R11GA>",
        ),
        ("J0200126", "<HZ>1</HZ>", "<HZ>1</HZ><HZN>1</HZN>"),
        (
            "J0900108",
            "<C_DOC_VER>8</C_DOC_VER>",
            "<C_DOC_VER>08</C_DOC_VER>",
        ),
        (
            "J1201016",
            "<RXXXXG3S ROWNUM=\"2\">",
            "<RXXXXG3S ROWNUM=\"1\">",
        ),
        (
            "J1201016",
            "<HFILL>15102026</HFILL>",
            "<HFILL>31022026</HFILL>",
        ),
        (
            "J1201016",
            "<R04G11>2040.00</R04G11>",
            "<R04G11>2040</R04G11>",
        ),
        ("J1201216", "<HERPN>1</HERPN>", ""),
        ("J0500111", "<HZM>10</HZM>", "<HZM>13</HZM>"),
        // The previous edition has the payer kind in рядок 09, not in рядок 08 of J0500111.
        ("J0500110", "<R091G3>1</R091G3>", "<R081G3>1</R081G3>"),
        // And the headcount in рядок 10 (R092G3 of J0500111 is «бюджетна установа» here).
        ("J0500110", "<R103G3>1</R103G3>", "<R092G3>1</R092G3>"),
        (
            "F0103309",
            "<R006G3>1000000.00</R006G3>",
            "<R006G3>1000000</R006G3>",
        ),
        ("J0100130", "<R006G1>18.00</R006G1>", "<R006G1>18</R006G1>"),
        (
            "J3001005",
            "<T1RXXXXG9 ROWNUM=\"1\">1</T1RXXXXG9>",
            "<T1RXXXXG9 ROWNUM=\"1\">7</T1RXXXXG9>",
        ),
        ("J0200126", "<TIN>12345678</TIN>", "<TIN>1234</TIN>"),
    ];
    for (code, from, to) in neg {
        let base = sample(code);
        assert!(base.contains(from), "{code}: {from}");
        cases.push((code.to_string(), base.replace(from, to)));
    }
    for (code, text) in cases {
        let ours = check(&code, &text).is_empty();
        let theirs = xmllint_accepts(&code, &text);
        assert_eq!(
            ours,
            theirs,
            "{code}: ours={ours} xmllint={theirs}\n{text}\n{:#?}",
            check(&code, &text)
        );
    }
}
