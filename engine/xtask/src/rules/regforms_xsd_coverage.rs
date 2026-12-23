//! `regforms-xsd-coverage`: every tag in the body of the XSD of a registered DPS form
//! (`ce/engine/crates/regforms/xsd/<form>/<form>.xsd`, the element `DECLARBODY`) is described by
//! the form, so that the review of a declaration shows each line with its number and name. A
//! description is a header detail (a tag `H…`, filled by the common header of `regforms`), a column
//! of a described table or a `FieldSpec(line, label)`. A form is registered when its code is a
//! string literal in the product code. The violation belongs to the crate that describes the form
//! (a module that names it, otherwise `regforms`), at the place where it names the code, so the
//! pending places are the zones of those crates. A tag is described by a `FieldSpec::new("TAG")` of
//! a crate that names the form, or is a header detail (`H…`); a literal that only fills the XML is
//! not a description. The target is a build error; until the forms are described, this rule reports
//! by form.

use std::collections::{BTreeMap, BTreeSet};

use super::{Gate, Pending, Rule, Violation};
use crate::lexer::Tok;
use crate::workspace::Input;

pub const RULE: Rule = Rule {
    name: "regforms-xsd-coverage",
    guarantee: "T-FORMS",
    about: "A tag of DECLARBODY of the XSD of a registered DPS form (its code a literal of the \
            product code) that the form does not describe: no FieldSpec::new of it in a crate \
            that names the form, and not a requisite of the header (H…).",
    run,
    gate: Gate::AllBut(PENDING),
};

/// The descriptions of the forms.
const D4: &str = "the descriptions of the forms of the modules";

const PENDING: &[Pending] = &[
    Pending::zone("modules/closing/backend/", D4),
    Pending::zone("modules/fop/backend/", D4),
    Pending::zone("modules/localtax/backend/", D4),
    Pending::zone("modules/payroll/backend/", D4),
    Pending::zone("modules/statements/backend/", D4),
    Pending::zone("modules/trade/backend/", D4),
    Pending::zone("modules/vat/backend/", D4),
];

/// The names of the elements inside `DECLARBODY` in an XSD text: declared inline or through a named
/// `complexType` (`<xs:element name="DECLARBODY" type="DBody">`), including the elements of the
/// named complex types that they use in turn (the rows of a table).
pub fn body_tags(xsd: &str) -> Vec<String> {
    let Some(start) = xsd.find("name=\"DECLARBODY\"") else {
        return Vec::new();
    };
    let open = xsd[..start].rfind('<').unwrap_or(start);
    let tag_end = xsd[start..].find('>').map_or(xsd.len(), |e| start + e + 1);
    let opening = &xsd[open..tag_end];
    let mut out = Vec::new();
    let mut visited = BTreeSet::new();
    if let Some(ty) = attr(opening, "type") {
        complex_type(xsd, ty, &mut out, &mut visited);
    }
    if !opening.ends_with("/>") {
        let inner = element_block(xsd, tag_end);
        collect(xsd, inner, &mut out, &mut visited);
    }
    out
}

/// The value of an attribute of a tag.
fn attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let key = format!(" {name}=\"");
    let at = tag.find(&key)? + key.len();
    tag[at..].split('"').next()
}

/// The text of the element whose opening tag ends at `from`, up to its closing tag.
fn element_block(xsd: &str, from: usize) -> &str {
    let rest = &xsd[from..];
    let mut depth = 1i32;
    let mut i = 0;
    while let Some(pos) = rest[i..].find('<') {
        let at = i + pos;
        let tail = &rest[at..];
        let end = tail.find('>').map_or(tail.len(), |e| e + 1);
        let tag = &tail[..end];
        if (tag.starts_with("<xs:element") || tag.starts_with("<xsd:element"))
            && !tag.ends_with("/>")
        {
            depth += 1;
        } else if tag.starts_with("</xs:element") || tag.starts_with("</xsd:element") {
            depth -= 1;
            if depth == 0 {
                return &rest[..at];
            }
        }
        i = at + end;
    }
    rest
}

/// The elements of the named complex type, recursively.
fn complex_type(xsd: &str, name: &str, out: &mut Vec<String>, visited: &mut BTreeSet<String>) {
    if !visited.insert(name.to_string()) {
        return;
    }
    let key = format!("complexType name=\"{name}\"");
    let Some(at) = xsd.find(&key) else { return };
    let rest = &xsd[at..];
    let close = ["</xs:complexType>", "</xsd:complexType>"]
        .iter()
        .filter_map(|c| rest.find(c))
        .min()
        .unwrap_or(rest.len());
    collect(xsd, &rest[..close], out, visited);
}

/// The names of the `xs:element`s of a block, and the elements of their named types.
fn collect(xsd: &str, block: &str, out: &mut Vec<String>, visited: &mut BTreeSet<String>) {
    let mut i = 0;
    while let Some(pos) = block[i..].find('<') {
        let at = i + pos;
        let tail = &block[at..];
        let end = tail.find('>').map_or(tail.len(), |e| e + 1);
        let tag = &tail[..end];
        if tag.starts_with("<xs:element") || tag.starts_with("<xsd:element") {
            if let Some(n) = attr(tag, "name") {
                out.push(n.to_string());
            }
            if let Some(ty) = attr(tag, "type")
                && !ty.contains(':')
            {
                complex_type(xsd, ty, out, visited);
            }
        }
        i = at + end;
    }
}

/// The code of a DPS form or a statistical form as written in the code (`F0103309`, `J0500111`,
/// `S0400124`).
fn is_form_code(s: &str) -> bool {
    s.len() == 8 && s.starts_with(['F', 'J', 'S']) && s.bytes().skip(1).all(|b| b.is_ascii_digit())
}

pub fn run(input: &Input) -> Vec<Violation> {
    // By crate: the tags of `FieldSpec::new("…")` (the description of a line) and, for each form
    // code, the first place the crate names it.
    let mut specs: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    let mut named: BTreeMap<&str, BTreeMap<&str, (&str, u32)>> = BTreeMap::new();
    for (krate, u) in super::units(input, super::is_product) {
        let toks = &u.code;
        let described = specs.entry(krate).or_default();
        let forms = named.entry(krate).or_default();
        for (i, t) in toks.iter().enumerate() {
            if let Tok::Str(s) = &t.tok {
                let spec = i >= 5
                    && toks[i - 1].is_punct('(')
                    && toks[i - 2].is_ident("new")
                    && super::is_path_sep(toks, i - 4)
                    && toks[i - 5].is_ident("FieldSpec");
                if spec {
                    described.insert(s.as_str());
                }
                if is_form_code(s) {
                    forms.entry(s.as_str()).or_insert((u.path.as_str(), t.line));
                }
            }
        }
    }
    let mut out = Vec::new();
    for (path, text) in &input.xsds {
        let Some(file) = path.rsplit('/').next() else {
            continue;
        };
        let Some(form) = file.strip_suffix(".xsd") else {
            continue;
        };
        if path.rsplit('/').nth(1) != Some(form) {
            continue;
        }
        // The crates that name the form. The one that describes it is a module, or `regforms` when
        // no module names it.
        let owners: Vec<&str> = named
            .iter()
            .filter(|(_, forms)| forms.contains_key(form))
            .map(|(k, _)| *k)
            .collect();
        let Some(describer) = owners
            .iter()
            .find(|k| **k != "regforms")
            .or_else(|| owners.first())
        else {
            continue;
        };
        let Some((at, line)) = named.get(describer).and_then(|f| f.get(form)).copied() else {
            continue;
        };
        // A header detail is filled by the common header of `regforms`.
        let described = |tag: &str| {
            tag.starts_with('H')
                || owners
                    .iter()
                    .any(|k| specs.get(k).is_some_and(|s| s.contains(tag)))
        };
        let mut seen = BTreeSet::new();
        for tag in body_tags(text) {
            if !seen.insert(tag.clone()) || described(&tag) {
                continue;
            }
            out.push(Violation::new(
                at,
                line,
                format!("{form}: {tag} not described"),
            ));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::fake::input;

    const XSD: &str = r#"<xs:schema>
      <xs:element name="DECLAR"><xs:complexType><xs:sequence>
        <xs:element name="DECLARHEAD" type="DHead"/>
        <xs:element name="DECLARBODY">
          <xs:complexType><xs:sequence>
            <xs:element name="HNAME" type="x"/>
            <xs:element name="R01G3" type="DGdecimal2" minOccurs="0"/>
            <xs:element name="R02G3"><xs:simpleType><xs:restriction base="x"/></xs:simpleType></xs:element>
          </xs:sequence></xs:complexType>
        </xs:element>
      </xs:sequence></xs:complexType></xs:element>
    </xs:schema>"#;

    #[test]
    fn the_body_tags_of_a_form() {
        assert_eq!(body_tags(XSD), vec!["HNAME", "R01G3", "R02G3"]);
        let typed = r#"<xs:schema>
          <xs:complexType name="DeclarContent"><xs:sequence>
            <xs:element name="DECLARBODY" type="DBody"><xs:annotation/></xs:element>
          </xs:sequence></xs:complexType>
          <xs:complexType name="DBody"><xs:sequence>
            <xs:element name="R0101G3" type="DGdecimal2"/>
            <xs:element name="T1" type="Row" maxOccurs="99"/>
          </xs:sequence></xs:complexType>
          <xs:complexType name="Row"><xs:sequence><xs:element name="T1G2" type="xs:string"/></xs:sequence></xs:complexType>
        </xs:schema>"#;
        assert_eq!(body_tags(typed), vec!["R0101G3", "T1", "T1G2"]);
    }

    #[test]
    fn undescribed_tags_of_a_registered_form() {
        let mut inp = input(&[
            (
                "mod-x",
                "modules/x/backend/src/regforms/f.rs",
                r#"const CODE: &str = "F0000001"; fn s() { FieldSpec::new("R01G3"); }"#,
            ),
            (
                "regforms",
                "engine/crates/regforms/src/taxpayer.rs",
                r#"fn h() { set("HNAME"); }"#,
            ),
        ]);
        inp.xsds = vec![
            (
                "ce/engine/crates/regforms/xsd/F0000001/F0000001.xsd".into(),
                XSD.into(),
            ),
            (
                "ce/engine/crates/regforms/xsd/F0000002/F0000002.xsd".into(),
                XSD.into(),
            ),
        ];
        let got: Vec<String> = run(&inp)
            .into_iter()
            .map(|v| format!("{}:{} {}", v.path, v.line, v.what))
            .collect();
        // The violation is of the crate that describes the form, at the place it names it.
        assert_eq!(
            got,
            vec!["modules/x/backend/src/regforms/f.rs:1 F0000001: R02G3 not described"]
        );
    }
}
