//! Generates the structures of the DPS and Derzhstat forms from the official XSDs in
//! `engine/crates/regforms/xsd` (into `$OUT_DIR/forms.rs`, included by `src/forms/mod.rs`).
//!
//! The crate's own loader reads the schemas (`src/xml.rs`, `src/xsd/{model,load,pattern}.rs`),
//! `src/xsd/body.rs` flattens the fields and `src/xsd/kind.rs` types them. The same code serializes
//! and validates the forms at run time, so a generated structure has exactly the fields, order,
//! flags and formats the serializer uses. A schema the loader cannot read, a body the generator
//! does not understand, or a standard field typed differently in two schemas stops the build.

#![allow(
    clippy::expect_used,
    clippy::panic,
    clippy::let_underscore_must_use,
    reason = "a build script: a schema it cannot read must stop the build with the message (panic \
              is how a build script fails), and `write!` into a `String` cannot fail"
)]
#![allow(
    dead_code,
    reason = "the loader modules are shared with the library; the build script uses a part of them"
)]

#[path = "src/xml.rs"]
mod xml;

#[path = "src/xsd/model.rs"]
mod model;

#[path = "src/xsd/load.rs"]
mod load;

#[path = "src/xsd/pattern.rs"]
mod pattern;

#[path = "src/xsd/kind.rs"]
mod kind;

#[path = "src/xsd/body.rs"]
mod body;

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use kind::FieldKind;

/// The standard fields of a form body that `src/autofill.rs` fills from the organization card and
/// the request (see the table in its module docs). The generator types each of them by the XSD
/// (`forms::standard::<TAG>`) and checks that every schema with the tag agrees. In the form
/// structures they are always optional, whatever the XSD says, because autofill fills them if the
/// module did not.
const STANDARD: &[&str] = &[
    "HZ",
    "HZN",
    "HZU",
    "HZY",
    "HZM",
    "HZKV",
    "H1KV",
    "HHY",
    "H3KV",
    "HY",
    "HNAME",
    "HTIN",
    "HNPDV",
    "HLOC",
    "HZIP",
    "HTEL",
    "HEMAIL",
    "HSTI",
    "HKVED",
    "HKVED_S",
    "HKATOTTG",
    "HKOATUU",
    "HKOATUU_S",
    "HKOPFG",
    "HKOPFG_S",
    "HKIL",
    "HBOS",
    "HKBOS",
    "HBUH",
    "HKBUH",
    "HFILL",
    "FIRM_EDRPOU",
    "FIRM_NAME",
    "FIRM_KVED",
    "FIRM_ZIP",
    "OBL",
    "RAY",
    "KATOTTG_FACT",
    "RUK",
    "VIK_TEL",
    "VIK_EMAIL",
];

/// A body field as the generator sees it.
#[derive(Clone)]
struct Field {
    tag: String,
    kind: FieldKind,
    required: bool,
    column: bool,
    /// The most derived named XSD type, for the docs.
    xsd_type: String,
    /// The note on the official form that makes the field required whatever the XSD says (the
    /// overlay `engine/crates/regforms/xsd/<package>/blank-required.tsv`): the field is set through
    /// `<Form>Required`, like a field the XSD requires.
    blank_note: Option<String>,
}

impl Field {
    /// Whether `other` is the same field in another schema: same tag, format and flags. XSD type
    /// names differ between the J… and F… editions (`DGHTINJ` / `DGHTINF`), which affects only the
    /// docs.
    fn same(&self, other: &Field) -> bool {
        self.tag == other.tag
            && self.kind == other.kind
            && self.required == other.required
            && self.column == other.column
            && self.blank_note == other.blank_note
    }

    fn standard(&self) -> bool {
        STANDARD.contains(&self.tag.as_str())
    }

    /// The value set through `<Form>Required`.
    fn in_required(&self) -> bool {
        (self.required || self.blank_note.is_some())
            && !self.column
            && !self.standard()
            && self.kind != FieldKind::Chk
    }

    fn rust_type(&self) -> String {
        let v = value_type(self.kind);
        if self.column {
            format!("Column<{v}>")
        } else if self.kind == FieldKind::Chk || self.in_required() {
            v
        } else {
            format!("Option<{v}>")
        }
    }

    fn doc(&self) -> String {
        let mut s = format!(
            "`{}` — {} ({})",
            self.tag,
            describe(self.kind),
            self.xsd_type
        );
        if self.column {
            s.push_str(", колонка таблиці");
        }
        if self.required {
            s.push_str(", обов'язкове");
        }
        if let Some(note) = &self.blank_note {
            let _ = write!(s, ", обов'язкове за бланком ({note})");
        }
        if self.standard() {
            s.push_str("; якщо не задано — з картки організації або запиту (autofill)");
        }
        s
    }
}

fn value_type(kind: FieldKind) -> String {
    match kind {
        FieldKind::Decimal0 => "Dec0".into(),
        FieldKind::Decimal1 => "Dec1".into(),
        FieldKind::Decimal2 => "Dec2".into(),
        FieldKind::Fixed(n) => format!("Fixed<{n}>"),
        FieldKind::Decimal => "Number".into(),
        FieldKind::Integer => "Int".into(),
        FieldKind::Date => "NaiveDate".into(),
        FieldKind::Chk => "bool".into(),
        FieldKind::Text => "String".into(),
    }
}

fn kind_expr(kind: FieldKind) -> String {
    match kind {
        FieldKind::Fixed(n) => format!("FieldKind::Fixed({n})"),
        FieldKind::Decimal0
        | FieldKind::Decimal1
        | FieldKind::Decimal2
        | FieldKind::Decimal
        | FieldKind::Integer
        | FieldKind::Date
        | FieldKind::Chk
        | FieldKind::Text => format!("FieldKind::{kind:?}"),
    }
}

fn describe(kind: FieldKind) -> String {
    match kind {
        FieldKind::Decimal0 => "ціле число".into(),
        FieldKind::Decimal1 => "число з одним десятковим знаком".into(),
        FieldKind::Decimal2 => "сума в гривнях з копійками".into(),
        FieldKind::Fixed(n) => format!("число з {n} десятковими знаками"),
        FieldKind::Decimal => "число".into(),
        FieldKind::Integer => "ціле число або код з цифр".into(),
        FieldKind::Date => "дата".into(),
        FieldKind::Chk => "відмітка".into(),
        FieldKind::Text => "текст".into(),
    }
}

/// One schema file.
struct FormSchema {
    code: String,
    /// `xs:documentation` of the schema: the name and the order of the form.
    title: Option<String>,
    fields: Vec<Field>,
}

fn read_dir_sorted(dir: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .map(|e| e.expect("read_dir").path())
        .collect();
    out.sort();
    out
}

/// The annotation of the schema root (`xs:schema/xs:annotation/xs:documentation`).
fn schema_title(bytes: &[u8]) -> Option<String> {
    let (text, _) = xml::decode(bytes).ok()?;
    let doc = xml::parse(&text).ok()?;
    let d = doc.root.child("annotation")?.child("documentation")?;
    let t = d.text.split_whitespace().collect::<Vec<_>>().join(" ");
    (!t.is_empty()).then_some(t)
}

fn load_form(code: &str, bytes: &[u8], common: &'static [u8]) -> FormSchema {
    let include = move |loc: &str| (loc == "common_types.xsd").then_some(common);
    let schema = load::load(code, bytes, &include).unwrap_or_else(|e| panic!("{code}: {e}"));
    let slots = body::slots(&schema, "DECLARBODY").unwrap_or_else(|e| panic!("{code}: {e}"));
    let mut fields = Vec::with_capacity(slots.len());
    for s in slots {
        let tag = &s.decl.name;
        assert!(
            schema.particle_of(s.decl).is_none(),
            "{code}: поле {tag} має вкладені елементи — генератор форм їх не підтримує"
        );
        assert!(
            !tag.is_empty()
                && tag.starts_with(|c: char| c.is_ascii_uppercase())
                && tag
                    .chars()
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_'),
            "{code}: тег «{tag}» не годиться для імені поля Rust"
        );
        assert!(
            !fields.iter().any(|f: &Field| &f.tag == tag),
            "{code}: тег {tag} повторюється в тілі"
        );
        fields.push(Field {
            tag: tag.clone(),
            kind: FieldKind::of_element(&schema, s.decl),
            required: s.required,
            column: s.column,
            xsd_type: schema
                .simple_type_name(&s.decl.ty)
                .or_else(|| match schema.resolve(&s.decl.ty) {
                    Some(model::Resolved::Complex(c)) => match &c.content {
                        model::Content::Simple(t) => schema.simple_type_name(t),
                        model::Content::Elements(_) => None,
                    },
                    _ => None,
                })
                .unwrap_or("?")
                .to_string(),
            blank_note: None,
        });
    }
    FormSchema {
        code: code.to_string(),
        title: schema_title(bytes),
        fields,
    }
}

/// Loads every form schema `engine/crates/regforms/xsd/<package>/<code>.xsd` with the
/// `common_types.xsd` of its folder (the copies from one publisher are identical; `schemas.rs`
/// checks this).
fn load_all(xsd_dir: &Path) -> Vec<FormSchema> {
    let mut out = Vec::new();
    for dir in read_dir_sorted(xsd_dir) {
        if !dir.is_dir() {
            continue;
        }
        let common = std::fs::read(dir.join("common_types.xsd"))
            .unwrap_or_else(|e| panic!("{}: common_types.xsd: {e}", dir.display()));
        let common: &'static [u8] = Box::leak(common.into_boxed_slice());
        let start = out.len();
        for f in read_dir_sorted(&dir) {
            let Some(code) = f
                .extension()
                .filter(|e| *e == "xsd")
                .and_then(|_| f.file_stem())
                .and_then(|s| s.to_str())
            else {
                continue;
            };
            if code == "common_types" {
                continue;
            }
            let bytes = std::fs::read(&f).unwrap_or_else(|e| panic!("{}: {e}", f.display()));
            out.push(load_form(code, &bytes, common));
        }
        apply_blank_required(&dir, &mut out[start..]);
    }
    out.sort_by(|a, b| a.code.cmp(&b.code));
    out
}

/// Applies the overlay of the official form's requirements: the file `blank-required.tsv` in a
/// schema folder, one line per field, `<form>\t<tag>\t<the note of the form>` (`#` starts a
/// comment). The ДПС schemas mark nearly every element `minOccurs="0"`. A field that a note on the
/// form requires in every document becomes a field of `<Form>Required` (a module that leaves it out
/// does not compile), is written even when zero, and is checked by the package
/// ([`crate::blank::required_issues`]). A requirement that depends on the document stays in the
/// module's `FieldSpec::required_with`.
fn apply_blank_required(dir: &Path, forms: &mut [FormSchema]) {
    let path = dir.join("blank-required.tsv");
    let Ok(text) = std::fs::read_to_string(&path) else {
        return;
    };
    for (n, line) in text.lines().enumerate() {
        let line = line.trim_end();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let at = format!("{}:{}", path.display(), n + 1);
        let mut parts = line.splitn(3, '\t');
        let (Some(code), Some(tag), Some(note)) = (parts.next(), parts.next(), parts.next()) else {
            panic!("{at}: очікується «форма<TAB>тег<TAB>примітка бланка»");
        };
        assert!(!note.trim().is_empty(), "{at}: немає примітки бланка");
        let form = forms
            .iter_mut()
            .find(|f| f.code == code)
            .unwrap_or_else(|| panic!("{at}: форми {code} немає серед схем теки"));
        let field = form
            .fields
            .iter_mut()
            .find(|f| f.tag == tag)
            .unwrap_or_else(|| panic!("{at}: у тілі {code} немає тегу {tag}"));
        assert!(
            !field.column && field.kind != FieldKind::Chk && !field.standard(),
            "{at}: {code}.{tag} — колонка таблиці, відмітка чи реквізит шапки: обов'язковість за бланком \
             описує поле зі значенням"
        );
        assert!(field.blank_note.is_none(), "{at}: {code}.{tag} уже описано");
        field.blank_note = Some(note.trim().to_string());
    }
}

/// Forms with the same body share a structure, named after the newest legal-entity code (`J…`), or
/// else after the newest code (the greatest, since the last two digits are the edition).
struct Group<'a> {
    name: String,
    forms: Vec<&'a FormSchema>,
    /// The fields with the XSD type names of all the forms (for the docs).
    fields: Vec<Field>,
}

fn same_body(a: &[Field], b: &[Field]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.same(y))
}

fn groups(forms: &[FormSchema]) -> Vec<Group<'_>> {
    let mut by_body: Vec<Group<'_>> = Vec::new();
    for f in forms {
        match by_body
            .iter_mut()
            .find(|g| same_body(&g.forms[0].fields, &f.fields))
        {
            Some(g) => g.forms.push(f),
            None => by_body.push(Group {
                name: String::new(),
                forms: vec![f],
                fields: Vec::new(),
            }),
        }
    }
    for g in &mut by_body {
        let j: Vec<&&FormSchema> = g.forms.iter().filter(|f| f.code.starts_with('J')).collect();
        let pick = if j.is_empty() {
            g.forms.iter().max_by(|a, b| a.code.cmp(&b.code))
        } else {
            j.into_iter().max_by(|a, b| a.code.cmp(&b.code))
        };
        g.name = pick.expect("a group has a form").code.clone();
        g.fields = g.forms[0].fields.clone();
        for (i, field) in g.fields.iter_mut().enumerate() {
            let mut names: Vec<String> = Vec::new();
            for f in &g.forms {
                let n = format!("`{}`", f.fields[i].xsd_type);
                if !names.contains(&n) {
                    names.push(n);
                }
            }
            field.xsd_type = names.join(" / ");
        }
    }
    by_body.sort_by(|a, b| a.name.cmp(&b.name));
    by_body
}

fn doc_lines(out: &mut String, indent: &str, text: &str) {
    for line in text.lines() {
        if line.is_empty() {
            let _ = writeln!(out, "{indent}///");
        } else {
            let _ = writeln!(out, "{indent}/// {line}");
        }
    }
}

fn gen_group(out: &mut String, g: &Group<'_>) {
    let name = &g.name;
    let fields = &g.fields;
    let codes: Vec<&str> = g.forms.iter().map(|f| f.code.as_str()).collect();
    let required: Vec<&Field> = fields.iter().filter(|f| f.in_required()).collect();

    // the structure
    let mut doc = String::new();
    for f in &g.forms {
        let _ = writeln!(
            doc,
            "{} — {}",
            f.code,
            f.title.as_deref().unwrap_or("(без опису в XSD)")
        );
        doc.push('\n');
    }
    let _ = write!(
        doc,
        "Тіло `DECLARBODY` з XSD `engine/crates/regforms/xsd` ({} полів).",
        fields.len()
    );
    doc_lines(out, "", &doc);
    let derive = if required.is_empty() {
        "Debug, Clone, PartialEq, Default"
    } else {
        "Debug, Clone, PartialEq"
    };
    let _ = writeln!(out, "#[derive({derive})]\npub struct {name} {{");
    for f in fields {
        doc_lines(out, "    ", &f.doc());
        let _ = writeln!(out, "    pub {}: {},", f.tag, f.rust_type());
    }
    out.push_str("}\n\n");

    // the required fields
    if !required.is_empty() {
        let _ = writeln!(
            out,
            "/// The required fields of [`{name}`] (`minOccurs ≥ 1` in the XSD), for [`{name}::new`].\n#[derive(Debug, Clone, PartialEq)]\npub struct {name}Required {{"
        );
        for f in &required {
            doc_lines(out, "    ", &f.doc());
            let _ = writeln!(out, "    pub {}: {},", f.tag, f.rust_type());
        }
        out.push_str("}\n\n");
        let _ = writeln!(
            out,
            "impl {name} {{\n    /// The form with its required fields; the rest is empty.\n    pub fn new(required: {name}Required) -> Self {{\n        {name} {{"
        );
        for f in fields {
            if f.in_required() {
                let _ = writeln!(out, "            {0}: required.{0},", f.tag);
            } else {
                let _ = writeln!(out, "            {}: Default::default(),", f.tag);
            }
        }
        out.push_str("        }\n    }\n}\n\n");
    } else {
        let _ = writeln!(
            out,
            "impl {name} {{\n    /// The empty form (the XSD requires no field of the body that a module fills).\n    pub fn new() -> Self {{\n        Self::default()\n    }}\n}}\n"
        );
    }

    // The typed tags of the fields (for `FieldSpec::of`, reading `FormData` by tag).
    let _ = writeln!(
        out,
        "/// The XSD tags of the fields of [`{name}`], typed by their values.\nimpl {name} {{"
    );
    for f in fields {
        let v = value_type(f.kind);
        let ty = if f.column { format!("Column<{v}>") } else { v };
        let _ = writeln!(
            out,
            "    /// The tag of the field [`{name}::{0}`](struct@{name}).\n    pub const {0}: Tag<{ty}> = Tag::new(\"{0}\");",
            f.tag
        );
    }
    out.push_str("}\n\n");

    let _ = writeln!(
        out,
        "impl {name} {{\n    /// The data of the form `code` ([`Form::into_data`]).\n    pub fn into_data(self, code: {name}Code) -> FormData {{\n        Form::into_data(self, code)\n    }}\n}}\n"
    );

    // the codes
    let _ = writeln!(
        out,
        "/// The codes of the forms with the body of [`{name}`].\n#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]\npub enum {name}Code {{"
    );
    for c in &codes {
        let _ = writeln!(out, "    {c},");
    }
    out.push_str("}\n\n");
    let _ = writeln!(
        out,
        "impl FormCode for {name}Code {{\n    const ALL: &'static [Self] = &[{}];\n\n    fn as_str(self) -> &'static str {{\n        match self {{",
        codes
            .iter()
            .map(|c| format!("{name}Code::{c}"))
            .collect::<Vec<_>>()
            .join(", ")
    );
    for c in &codes {
        let _ = writeln!(out, "            {name}Code::{c} => \"{c}\",");
    }
    out.push_str("        }\n    }\n}\n\n");

    // Aliases for the other codes.
    for c in codes.iter().filter(|c| **c != name) {
        let _ = writeln!(
            out,
            "/// The form {c}: the same body as [`{name}`] (write it with `into_data({name}Code::{c})`).\npub type {c} = {name};\n"
        );
    }

    // Form
    let _ = writeln!(
        out,
        "impl Form for {name} {{\n    type Code = {name}Code;\n    const FIELDS: &'static [FieldDesc] = &["
    );
    for f in fields {
        let _ = writeln!(
            out,
            "        FieldDesc {{ tag: \"{}\", kind: {}, required: {}, column: {} }},",
            f.tag,
            kind_expr(f.kind),
            f.required,
            f.column
        );
    }
    out.push_str("    ];\n\n    fn write(&self, data: &mut FormData) {\n");
    for f in fields {
        let _ = writeln!(out, "        Slot::write(&self.{0}, data, \"{0}\");", f.tag);
    }
    out.push_str(
        "    }\n\n    fn read(data: &FormData) -> Result<Self, Vec<Issue>> {\n        let mut r = value::Reader::new::<Self::Code>(data, Self::FIELDS);\n",
    );
    let _ = writeln!(out, "        let form = {name} {{");
    for f in fields {
        let _ = writeln!(out, "            {0}: r.field(\"{0}\"),", f.tag);
    }
    out.push_str("        };\n        r.finish(form)\n    }\n}\n\n");

    if codes.len() == 1 {
        let _ = writeln!(
            out,
            "impl From<{name}> for FormData {{\n    fn from(form: {name}) -> Self {{\n        form.into_data({name}Code::{name})\n    }}\n}}\n"
        );
    }
}

fn gen_standard(out: &mut String, forms: &[FormSchema]) {
    out.push_str(
        "/// The standard fields of the form bodies that [`crate::autofill`] fills from the card\n/// and the request, typed by the XSD: every schema that has the tag gives it this type.\npub mod standard {\n    use super::*;\n\n",
    );
    for tag in STANDARD {
        let mut kinds: BTreeMap<String, Vec<&str>> = BTreeMap::new();
        for f in forms {
            if let Some(field) = f.fields.iter().find(|x| x.tag == *tag) {
                assert!(
                    !field.column,
                    "{}: стандартне поле {tag} — колонка таблиці",
                    f.code
                );
                kinds
                    .entry(value_type(field.kind))
                    .or_default()
                    .push(f.code.as_str());
            }
        }
        // A code the older editions type as a number (`HKOPFG`, `DGHKOPFG` of J0103507 / J0103508)
        // and the newer as text: autofill writes the code as text, which both accept.
        if kinds.len() == 2 && kinds.contains_key("Int") && kinds.contains_key("String") {
            let ints = kinds.remove("Int").unwrap_or_default();
            kinds.entry("String".to_string()).or_default().extend(ints);
        }
        assert!(
            kinds.len() == 1,
            "стандартне поле {tag}: різні типи в XSD {kinds:?} (або поля немає в жодній формі)"
        );
        let (ty, codes) = kinds.into_iter().next().expect("one type");
        let _ = writeln!(
            out,
            "    /// `{tag}` ({ty}): {} форм.\n    pub const {tag}: Tag<{ty}> = Tag::new(\"{tag}\");\n",
            codes.len()
        );
    }
    let _ = writeln!(
        out,
        "    /// Every standard field: the requisites of the header the program fills itself — not\n    /// described on the blank of a form ([`crate::blank::is_header_requisite`]).\n    pub const ALL: &[&str] = &[{}];",
        STANDARD
            .iter()
            .map(|t| format!("\"{t}\""))
            .collect::<Vec<_>>()
            .join(", ")
    );
    out.push_str("}\n\n");
}

fn generate(forms: &[FormSchema]) -> String {
    let mut out = String::with_capacity(4 << 20);
    out.push_str(
        "// @generated by regforms/build.rs from engine/crates/regforms/xsd — do not edit.\n\n",
    );
    let groups = groups(forms);
    for g in &groups {
        gen_group(&mut out, g);
    }
    gen_standard(&mut out, forms);

    // The codes and the dispatch by code.
    out.push_str("/// Every form code that has a generated structure (all embedded schemas).\npub const CODES: &[&str] = &[\n");
    for f in forms {
        let _ = writeln!(out, "    \"{}\",", f.code);
    }
    out.push_str("];\n\n");
    let struct_of = |code: &str| -> &str {
        groups
            .iter()
            .find(|g| g.forms.iter().any(|f| f.code == code))
            .map(|g| g.name.as_str())
            .expect("group")
    };
    out.push_str(
        "/// The body of the form `code` in XSD order, as its structure describes it.\npub fn fields(code: &str) -> Option<&'static [FieldDesc]> {\n    Some(match code {\n",
    );
    for f in forms {
        let _ = writeln!(
            out,
            "        \"{}\" => <{} as Form>::FIELDS,",
            f.code,
            struct_of(&f.code)
        );
    }
    out.push_str("        _ => return None,\n    })\n}\n\n");
    out.push_str(
        "/// The fields the blank makes required in every document (the overlay\n/// `engine/crates/regforms/xsd/<package>/blank-required.tsv`): `(form, tag, the note of the blank)`.\npub const BLANK_REQUIRED: &[(&str, &str, &str)] = &[\n",
    );
    for f in forms {
        for field in &f.fields {
            if let Some(note) = &field.blank_note {
                let _ = writeln!(out, "    ({:?}, {:?}, {:?}),", f.code, field.tag, note);
            }
        }
    }
    out.push_str("];\n\n");
    out.push_str(
        "/// Reads `data` into the structure of its form and writes it back: the typed check of data\n/// filled by tag. `None` — no structure for the code. The values come back as the structure\n/// writes them (a number given as text in a numeric field comes back as a number).\npub fn retype(data: &FormData) -> Option<Result<FormData, Vec<Issue>>> {\n    fn again<F: Form>(data: &FormData) -> Result<FormData, Vec<Issue>> {\n        let form = F::read(data)?;\n        let mut out = FormData::new(data.code.clone());\n        out.doc_count = data.doc_count;\n        form.write(&mut out);\n        Ok(out)\n    }\n    Some(match data.code.as_str() {\n",
    );
    for f in forms {
        let _ = writeln!(
            out,
            "        \"{}\" => again::<{}>(data),",
            f.code,
            struct_of(&f.code)
        );
    }
    out.push_str("        _ => return None,\n    })\n}\n");
    out
}

fn main() {
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let xsd_dir = manifest.join("xsd");
    println!("cargo::rerun-if-changed={}", xsd_dir.display());
    for src in [
        "build.rs",
        "src/xml.rs",
        "src/xsd/model.rs",
        "src/xsd/load.rs",
        "src/xsd/pattern.rs",
        "src/xsd/kind.rs",
        "src/xsd/body.rs",
    ] {
        println!("cargo::rerun-if-changed={src}");
    }
    let forms = load_all(&xsd_dir);
    assert!(!forms.is_empty(), "{}: немає XSD форм", xsd_dir.display());
    let code = generate(&forms);
    let dest = Path::new(&std::env::var("OUT_DIR").expect("OUT_DIR")).join("forms.rs");
    std::fs::write(&dest, code).unwrap_or_else(|e| panic!("{}: {e}", dest.display()));
}
