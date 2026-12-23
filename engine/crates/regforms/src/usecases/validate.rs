//! `regforms.validate {base64 | xml, fileName?, form?}`: checks any DPS or Derzhstat file (made
//! here or by other software) against the embedded official XSD and the format of its publisher
//! (наказ № 729; формат Держстату): the encoding, no whitespace between elements, the schema
//! reference, the file name against `DECLARHEAD`.

use base64::Engine as _;
use engine::usecase::Query;
use engine::{Error, Result};
use serde::Serialize;

use crate::cp1251::forbidden_in_xml;
use crate::derzhstat::StatFileName;
use crate::filename::FileName;
use crate::format::XmlFormat;
use crate::xml::{self, XSI_NS};
use crate::xsd::{self, Violation};
use crate::{filename, schemas};

engine::input! {
    pub struct ValidateInput {
        base64: "string",
        xml: "string",
        fileName: ["trim", "string", {"max_length": 255}],
        form: ["trim", "to_uc", {"like": "^[JFS][0-9]{7}$"}],
    }
}

/// `regforms.validate`.
pub struct RegformsValidate;

/// A format problem (not an XSD one).
#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "RegformFormatProblem")]
pub struct FormatProblem {
    pub code: String,
    pub message: String,
}

/// Result of a check.
#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "RegformValidation")]
pub struct Validation {
    /// No XSD violations and no format problems.
    pub valid: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub form: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub violations: Vec<Violation>,
    pub format: Vec<FormatProblem>,
}

fn problem(code: &str, message: impl Into<String>) -> FormatProblem {
    FormatProblem {
        code: code.to_string(),
        message: message.into(),
    }
}

fn head_value<'a>(root: &'a xml::Node, tag: &str) -> Option<&'a str> {
    root.child("DECLARHEAD")?.child(tag).map(|n| n.text.trim())
}

/// Form code from `DECLARHEAD` (`C_DOC` + `C_DOC_SUB` + `C_DOC_VER` padded to 2).
fn code_of_head(root: &xml::Node) -> Option<String> {
    let ver: u32 = head_value(root, "C_DOC_VER")?.parse().ok()?;
    Some(format!(
        "{}{}{ver:02}",
        head_value(root, "C_DOC")?,
        head_value(root, "C_DOC_SUB")?
    ))
}

/// Compares the file name with the head of the document (наказ № 729).
fn name_vs_head(name: &FileName, root: &xml::Node, out: &mut Vec<FormatProblem>) {
    // saturate: a value of the head that is not a number differs from the name and is reported below
    let num = |t: &str| head_value(root, t).and_then(|v| v.parse::<i64>().ok());
    let pairs: [(&str, i64); 10] = [
        ("C_REG", name.c_reg.into()),
        ("C_RAJ", name.c_raj.into()),
        ("C_DOC_VER", name.c_doc_ver.into()),
        ("C_DOC_STAN", name.c_doc_stan.into()),
        ("C_DOC_TYPE", name.c_doc_type.into()),
        ("C_DOC_CNT", name.c_doc_cnt.into()),
        ("PERIOD_TYPE", name.period_type.into()),
        ("PERIOD_MONTH", name.period_month.into()),
        ("PERIOD_YEAR", name.period_year.into()),
        ("C_STI_ORIG", name.c_sti_orig.into()),
    ];
    for (tag, v) in pairs {
        if num(tag) != Some(v) {
            out.push(problem(
                "fileName",
                format!(
                    "Ім'я файлу не відповідає заголовку: {tag} у файлі — {}, в імені — {v}",
                    // saturate: a message of a mismatch shows «(немає)» for a tag the head lacks
                    head_value(root, tag).unwrap_or("(немає)")
                ),
            ));
        }
    }
    for (tag, v) in [("C_DOC", &name.c_doc), ("C_DOC_SUB", &name.c_doc_sub)] {
        if head_value(root, tag) != Some(v.as_str()) {
            out.push(problem(
                "fileName",
                format!("Ім'я файлу не відповідає заголовку: {tag} в імені — {v}"),
            ));
        }
    }
    if let Some(tin) = head_value(root, "TIN")
        // saturate: a TIN that is not one compares as absent: both sides are reported by the checks of the name
        && filename::tin_field(tin).ok().as_deref()
            // saturate: a TIN that is not one compares as absent: both sides are reported by the checks of the name
            != filename::tin_field(&name.tin).ok().as_deref()
    {
        out.push(problem(
            "fileName",
            format!(
                "Ім'я файлу не відповідає заголовку: TIN у файлі — {tin}, в імені — {}",
                name.tin
            ),
        ));
    }
}

/// Compares a Derzhstat file name with the head of the document (п. 2 формату Держстату).
fn stat_name_vs_head(name: &StatFileName, root: &xml::Node, out: &mut Vec<FormatProblem>) {
    // saturate: a value of the head that is not a number differs from the name and is reported below
    let num = |t: &str| head_value(root, t).and_then(|v| v.parse::<i64>().ok());
    let pairs: [(&str, i64); 7] = [
        ("C_REG", name.c_reg.into()),
        ("C_RAJ", name.c_raj.into()),
        ("C_DOC_VER", name.c_doc_ver.into()),
        ("C_DOC_TYPE", name.c_doc_type.into()),
        ("C_DOC_CNT", name.c_doc_cnt.into()),
        ("PERIOD_MONTH", name.period_month.into()),
        ("PERIOD_YEAR", name.period_year.into()),
    ];
    for (tag, v) in pairs {
        if num(tag) != Some(v) {
            out.push(problem(
                "fileName",
                format!(
                    "Ім'я файлу не відповідає заголовку: {tag} у файлі — {}, в імені — {v}",
                    // saturate: a message of a mismatch shows «(немає)» for a tag the head lacks
                    head_value(root, tag).unwrap_or("(немає)")
                ),
            ));
        }
    }
    for (tag, v) in [("C_DOC", &name.c_doc), ("C_DOC_SUB", &name.c_doc_sub)] {
        if head_value(root, tag) != Some(v.as_str()) {
            out.push(problem(
                "fileName",
                format!("Ім'я файлу не відповідає заголовку: {tag} в імені — {v}"),
            ));
        }
    }
    if let Some(tin) = head_value(root, "TIN")
        // saturate: a TIN that is not one compares as absent: both sides are reported by the checks of the name
        && filename::tin_field(tin).ok().as_deref()
            // saturate: a TIN that is not one compares as absent: both sides are reported by the checks of the name
            != filename::tin_field(&name.tin).ok().as_deref()
    {
        out.push(problem(
            "fileName",
            format!(
                "Ім'я файлу не відповідає заголовку: TIN у файлі — {tin}, в імені — {}",
                name.tin
            ),
        ));
    }
}

impl Query for RegformsValidate {
    const NAME: &'static str = "regforms.validate";
    /// Any signed-in user: checking a file against its XSD reads no data from the database (the
    /// baseline).
    const ACCESS: engine::usecase::Access = engine::usecase::Access::Public;
    const DESCRIPTION: &'static str = "Перевірити файл звітності ДПС або Держстату за офіційною XSD і форматом (наказ № 729, формат Держстату)";
    const LABELS: &'static [(&'static str, &'static str)] = super::LABELS;
    type Speed = engine::usecase::Fast;
    type Input = ValidateInput;
    type Output = Validation;

    fn result_schema() -> Option<serde_json::Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: ValidateInput,
        _ctx: &dyn engine::InteractiveReads,
    ) -> Result<Validation> {
        match (&input.base64, &input.xml) {
            (Some(b), None) => {
                let bytes = base64::engine::general_purpose::STANDARD
                    .decode(b.trim())
                    .map_err(|_| {
                        Error::field("base64", "Вміст файлу має бути закодовано в Base64")
                    })?;
                Ok(check_bytes(
                    &bytes,
                    input.file_name.as_deref(),
                    input.form.as_deref(),
                ))
            }
            (None, Some(x)) => Ok(check_text(
                x,
                Vec::new(),
                input.file_name.as_deref(),
                input.form.as_deref(),
            )),
            (None, None) | (Some(_), Some(_)) => Err(Error::field(
                "base64",
                "Передайте вміст файлу: або base64 (байти файлу), або xml (текст)",
            )),
        }
    }
}

/// Checks the bytes of a DPS file: the encoding of наказ № 729 (windows-1251, no BOM), then
/// [`check_text`]. Also used by the import of the tax invoices of suppliers (`mod-vat`).
pub fn check_bytes(bytes: &[u8], file_name: Option<&str>, form: Option<&str>) -> Validation {
    let mut format = Vec::new();
    if bytes.starts_with(crate::xml::UTF8_BOM) {
        format.push(problem(
            "encoding",
            "Файл починається з BOM: для ДПС потрібне кодування windows-1251 без BOM",
        ));
    }
    let (text, enc) = match xml::decode(bytes) {
        Ok(v) => v,
        Err(e) => {
            format.push(problem("encoding", e.message));
            return Validation {
                valid: false,
                form: None,
                title: None,
                violations: Vec::new(),
                format,
            };
        }
    };
    if !enc
        .as_deref()
        .is_some_and(|e| e.eq_ignore_ascii_case("windows-1251"))
    {
        format.push(problem(
            "encoding",
            "У директиві XML має бути encoding=\"windows-1251\" (наказ № 729)",
        ));
    }
    check_text(&text, format, file_name, form)
}

/// How many characters without a place in windows-1251 a problem names.
const NAMED_CHARACTERS: usize = 10;

/// Checks the text of a DPS file against the наказ № 729 format (the windows-1251 characters, the
/// declaration, no whitespace between elements, the schema reference, the file name against
/// `DECLARHEAD`) and the embedded XSD of its form.
pub fn check_text(
    text: &str,
    mut format: Vec<FormatProblem>,
    file_name: Option<&str>,
    form: Option<&str>,
) -> Validation {
    // Every character must exist in windows-1251 (наказ № 729). The first that do not are named;
    // the rest of the text is not read for more.
    let bad: Vec<String> = {
        let mut seen = Vec::new();
        for c in text.chars() {
            let mut buf = [0u8; 4];
            let (_, _, err) = encoding_rs::WINDOWS_1251.encode(c.encode_utf8(&mut buf));
            if (err || c == '\u{FFFD}' || forbidden_in_xml(c)) && !seen.contains(&c) {
                seen.push(c);
                if seen.len() == NAMED_CHARACTERS {
                    break;
                }
            }
        }
        seen.iter()
            .map(|c| format!("«{c}» (U+{:04X})", u32::from(*c)))
            .collect()
    };
    if !bad.is_empty() {
        format.push(problem(
            "charset",
            format!(
                "Текст містить символи, яких немає в кодуванні windows-1251: {} — такий файл ДПС не прийме",
                bad.join(", ")
            ),
        ));
    }
    let doc = match xml::parse(text) {
        Ok(d) => d,
        Err(e) => {
            format.push(problem("xml", e.message));
            return Validation {
                valid: false,
                form: None,
                title: None,
                violations: Vec::new(),
                format,
            };
        }
    };
    if !doc.has_declaration {
        format.push(problem(
            "declaration",
            "Файл має починатися з <?xml version=\"1.0\" encoding=\"windows-1251\"?>",
        ));
    }
    // наказ № 729: «між елементами не допускаються знаки пробілів, табуляцій тощо»
    let body = text.trim_end();
    let gap = body.as_bytes().windows(2).enumerate().any(|(i, w)| {
        w[0] == b'>'
            && char::from(w[1]).is_ascii_whitespace()
            && body
                .get(i + 1..)
                .is_some_and(|rest| rest.trim_start().starts_with('<'))
    });
    if gap {
        format.push(problem(
            "whitespace",
            "Між елементами є пробіли або переноси рядків: за наказом № 729 документ записується без них",
        ));
    }
    let declared = doc
        .root
        .attr_ns(XSI_NS, "noNamespaceSchemaLocation")
        .map(|s| s.trim().trim_end_matches(".xsd").to_ascii_uppercase());
    let code = form
        .map(str::to_string)
        .or_else(|| declared.clone())
        .or_else(|| code_of_head(&doc.root));
    let Some(code) = code else {
        format.push(problem(
            "form",
            "Не вдалося визначити форму: немає xsi:noNamespaceSchemaLocation і кодів у DECLARHEAD",
        ));
        return Validation {
            valid: false,
            form: None,
            title: None,
            violations: Vec::new(),
            format,
        };
    };
    match &declared {
        None => format.push(problem(
            "schemaLocation",
            format!("Бракує атрибута xsi:noNamespaceSchemaLocation=\"{code}.xsd\""),
        )),
        Some(d) if *d != code => format.push(problem(
            "schemaLocation",
            format!("Файл посилається на схему {d}.xsd, а перевіряється за {code}"),
        )),
        _ => {}
    }
    let Some(embedded) = schemas::embedded(&code) else {
        format.push(problem(
            "form",
            format!("Схеми форми {code} немає серед вбудованих (реєстр ДПС від 01.10.2026)"),
        ));
        return Validation {
            valid: false,
            form: Some(code),
            title: None,
            violations: Vec::new(),
            format,
        };
    };
    let violations = match schemas::schema(&code) {
        Ok(schema) => xsd::validate(&schema, &doc.root),
        Err(e) => {
            format.push(problem("form", format!("Схему {code} не завантажено: {e}")));
            Vec::new()
        }
    };
    if let Some(name) = file_name.filter(|n| !n.is_empty()) {
        match embedded.format {
            XmlFormat::Dps => match FileName::parse(name) {
                Ok(f) => name_vs_head(&f, &doc.root, &mut format),
                Err(e) => format.push(problem("fileName", e.0)),
            },
            XmlFormat::Derzhstat => match StatFileName::parse(name) {
                Ok(f) => stat_name_vs_head(&f, &doc.root, &mut format),
                Err(e) => format.push(problem("fileName", e.0)),
            },
        }
    }
    Validation {
        valid: violations.is_empty() && format.is_empty(),
        form: Some(code),
        title: Some(embedded.title.to_string()),
        violations,
        format,
    }
}
