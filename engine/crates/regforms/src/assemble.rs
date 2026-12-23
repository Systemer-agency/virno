//! Turns filled data into the files of a package: standard fields, numbering, file names,
//! `LINKED_DOCS` in both directions, serialization in XSD order, XSD validation of every generated
//! file and arithmetic controls. It is pure (no database), so every step is unit-tested.

use std::collections::BTreeMap;

use serde::Serialize;

use crate::checks::Scope;
use crate::document::{
    self, DocState, FieldSpec, FormData, Head, Issue, IssueSource, LinkedDoc, Severity, field_title,
};
use crate::package::{FillRequest, Filled, FormPackage};
use crate::{autofill, cp1251, schemas, xml, xsd};

/// Role of a file in the package.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, schemars::JsonSchema, engine::CodeEnum)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[schemars(rename = "RegformRole")]
pub enum Role {
    #[value(code = "MAIN")]
    Main,
    #[value(code = "ANNEX")]
    Annex,
    /// A registered form filed together with the main one (financial statements with the profit
    /// tax return).
    #[value(code = "LINKED")]
    Linked,
}

/// A generated file.
#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "RegformBuiltFile")]
pub struct BuiltFile {
    pub form: String,
    pub title: String,
    pub role: Role,
    pub file_name: String,
    pub c_doc_type: u32,
    pub c_doc_cnt: u32,
    pub state: DocState,
    /// The XML (Unicode text; the file is its windows-1251 encoding).
    pub xml: String,
    #[serde(skip)]
    pub bytes: Vec<u8>,
    /// Values of the fields after the standard ones were added.
    pub data: FormData,
    /// The type of every field of [`Self::data`] from the XSD (and the module's overrides). It
    /// tells the client how to show a value: a code typed as text (`TEXT`, `INTEGER`) as is, a sum
    /// (`KOP`, `INT_UAH`…) with thousands separators.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub field_types: BTreeMap<String, crate::values::FieldType>,
    /// The fields of [`BuiltFile::data`] that are header details the program fills from the card
    /// and the request ([`crate::blank::is_header_requisite`]), each with its name: «Показники»
    /// shows them apart from the lines of the official form.
    pub requisites: Vec<crate::blank::Requisite>,
}

/// Result of assembling: files (even when there are problems, for preview) and problems.
#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "RegformAssembled")]
pub struct Assembled {
    pub files: Vec<BuiltFile>,
    pub issues: Vec<Issue>,
}

impl Assembled {
    /// Whether the package passed: files and no error among the issues.
    pub fn passed(&self) -> bool {
        !self.issues.iter().any(Issue::is_error) && !self.files.is_empty()
    }

    pub fn errors(&self) -> impl Iterator<Item = &Issue> {
        self.issues.iter().filter(|i| i.is_error())
    }
}

/// Numbering decided by the journal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Numbering {
    /// `C_DOC_TYPE` of the documents of this package.
    pub c_doc_type: u32,
}

/// Validates generated XML text against the schema of `code`; violations become issues.
pub fn xsd_issues(code: &str, text: &str, specs: &[FieldSpec]) -> Vec<Issue> {
    xsd_issues_except(code, text, specs, &[])
}

/// As [`xsd_issues`], without the violations about the tags `explained`: a missing or invalid
/// field already reported in terms of its source (`organization.directorRnokpp` instead of «У
/// DECLARBODY бракує обов'язкового елемента HKBOS»).
fn xsd_issues_except(
    code: &str,
    text: &str,
    specs: &[FieldSpec],
    explained: &[&str],
) -> Vec<Issue> {
    let schema = match schemas::schema(code) {
        Ok(s) => s,
        Err(e) => return vec![Issue::error(IssueSource::Xsd, code, e.to_string())],
    };
    let doc = match xml::parse(text) {
        Ok(d) => d,
        Err(e) => return vec![Issue::error(IssueSource::Xsd, code, e.message)],
    };
    xsd::validate(&schema, &doc.root)
        .into_iter()
        .filter(|v| {
            let about = |t: &str| explained.contains(&t);
            !(about(&v.field) && v.kind == xsd::ViolationKind::Value
                || v.kind == xsd::ViolationKind::Missing && v.expected.iter().any(|e| about(e)))
        })
        .map(|v| {
            let spec = specs.iter().find(|s| s.tag == v.field);
            let mut i = Issue::error(IssueSource::Xsd, code, v.message.clone())
                .at(&v.field)
                .row(v.row.clone());
            if let Some(s) = spec {
                i.line = Some(s.issue_line());
                if let Some(rest) = v.message.strip_prefix(&format!("Поле {}", v.field)) {
                    i.message = format!("{}{rest}", field_title(&v.field, None, Some(s)));
                }
            }
            i
        })
        .collect()
}

struct Doc<'a> {
    data: FormData,
    role: Role,
    package: &'a FormPackage,
    /// Index of the main document this one belongs to (for annexes of linked forms).
    parent: usize,
    file_name: String,
    head: Option<Head>,
}

fn push_group<'a>(docs: &mut Vec<Doc<'a>>, p: &'a FormPackage, f: Filled, role: Role) {
    let parent = docs.len();
    let mut main = f.main;
    if main.code.is_empty() {
        main.code = p.code.clone();
    }
    let doc = |data, role| Doc {
        data,
        role,
        package: p,
        parent,
        file_name: String::new(),
        head: None,
    };
    docs.push(doc(main, role));
    for a in f.annexes {
        docs.push(doc(a, Role::Annex));
    }
}

/// Assembles the package `pkg` from the filled data. `linked` is the filled data of the linked
/// registered forms (same request).
pub fn assemble(
    pkg: &FormPackage,
    req: &FillRequest,
    numbering: Numbering,
    software: Option<String>,
    filled: Filled,
    linked: Vec<(&FormPackage, Filled)>,
) -> Assembled {
    let mut issues: Vec<Issue> = Vec::new();
    // A notice is about the data: an error notice blocks the export like a data error, but the
    // files are still built for preview («Стать невідома» of an individual in Д1).
    let mut data_errors: Vec<Issue> = Vec::new();
    for n in &filled.notices {
        let issue = Issue::notice(&pkg.code, n.clone());
        if issue.is_error() {
            data_errors.push(issue);
        } else {
            issues.push(issue);
        }
    }
    // A finding of a rule of integrity at the gate of the filing, with the rule code.
    for f in &filled.findings {
        let issue = Issue {
            code: Some(f.code.to_string()),
            ..if f.blocks {
                Issue::error(IssueSource::Data, &pkg.code, f.message.clone())
            } else {
                Issue::of(
                    Severity::Warning,
                    IssueSource::Check,
                    &pkg.code,
                    f.message.clone(),
                )
            }
        };
        if f.blocks {
            data_errors.push(issue);
        } else {
            issues.push(issue);
        }
    }
    data_errors.extend(filled.errors.iter().map(|(field, message)| {
        let issue = Issue::error(IssueSource::Data, &pkg.code, message.clone());
        if field.is_empty() {
            issue
        } else {
            issue.at(field)
        }
    }));
    for p in pkg.problems() {
        issues.push(Issue::error(
            IssueSource::Data,
            &pkg.code,
            format!("Опис форми {} у модулі некоректний: {p}", pkg.code),
        ));
    }
    // Documents in file order: main, its annexes, then each linked form and its annexes.
    let mut docs: Vec<Doc<'_>> = Vec::new();
    push_group(&mut docs, pkg, filled, Role::Main);
    for (lp, lf) in linked {
        for n in &lf.notices {
            let issue = Issue::notice(&lp.code, n.clone());
            if issue.is_error() {
                data_errors.push(issue);
            } else {
                issues.push(issue);
            }
        }
        push_group(&mut docs, lp, lf, Role::Linked);
    }
    // Code checks: main code, annex codes.
    for d in &docs {
        let expected_ok = match d.role {
            Role::Main | Role::Linked => d.data.code == d.package.code,
            Role::Annex => d.package.annexes.iter().any(|a| a == &d.data.code),
        };
        if !expected_ok {
            issues.push(Issue::error(
                IssueSource::Data,
                &d.data.code,
                format!(
                    "Модуль повернув документ форми {}, яку пакет {} не передбачає",
                    d.data.code, d.package.code
                ),
            ));
        }
    }
    if issues.iter().any(Issue::is_error) {
        return Assembled {
            files: Vec::new(),
            issues,
        };
    }
    // Schemas, standard fields, state; problems with the signature details of the card are reported
    // with the XSD results (the files are still built for preview).
    let mut schemas_of = Vec::new();
    let mut card_issues: Vec<Issue> = Vec::new();
    let mut explained: Vec<Vec<&'static str>> = Vec::new();
    for d in &mut docs {
        match schemas::schema(&d.data.code) {
            Ok(s) => {
                // An annex without state marks follows its main document (J0312208 of the
                // clarifying J0302108: the state is in the main form only).
                let marks = DocState::MARKS
                    .iter()
                    .any(|t| document::has_body_tag(&s, t.name()));
                if (d.role != Role::Annex || marks)
                    && let Some(p) = autofill::state_problem(&s, req.state)
                {
                    issues.push(Issue::error(IssueSource::Data, &d.data.code, p));
                }
                let mut covered = Vec::new();
                if d.package.auto_fill {
                    let preset = autofill::preset_requisites(&d.data);
                    autofill::apply(&s, &mut d.data, req, d.package.per_document.is_some());
                    let (found, tags) = autofill::card_issues(&s, &preset, &req.taxpayer);
                    // One problem of the card per package, not per form.
                    for i in found {
                        let seen = card_issues
                            .iter()
                            .any(|c| c.field == i.field && c.severity == i.severity);
                        if !seen {
                            card_issues.push(i);
                        }
                    }
                    covered = tags;
                }
                explained.push(covered);
                schemas_of.push(s);
            }
            Err(e) => {
                issues.push(Issue::error(IssueSource::Data, &d.data.code, e.to_string()));
                return Assembled {
                    files: Vec::new(),
                    issues,
                };
            }
        }
    }
    // C_DOC_CNT: as given, or the ordinal among documents of the same form
    let mut counts: Vec<u32> = Vec::with_capacity(docs.len());
    for (i, d) in docs.iter().enumerate() {
        let n = match d.data.doc_count {
            Some(n) => n,
            // 1 + the number of documents of the same form before it, counted as `u32` (a package
            // has few documents, so it never saturates)
            None => docs
                .iter()
                .take(i)
                .filter(|o| o.data.code == d.data.code)
                .fold(1u32, |n, _| n.saturating_add(1)),
        };
        counts.push(n);
    }
    // Heads and file names; a DPS document takes `C_REG` and `C_RAJ` from the tax office, a
    // Derzhstat report from the organization's territory by КАТОТТГ.
    let t = &req.taxpayer;
    let stat_territory = crate::derzhstat::territory(&t.katottg);
    for (i, d) in docs.iter_mut().enumerate() {
        let (c_reg, c_raj) = match crate::schemas::format_of(&d.data.code) {
            crate::XmlFormat::Dps => (t.tax_office.c_reg, t.tax_office.c_raj),
            crate::XmlFormat::Derzhstat => match &stat_territory {
                Ok(ter) => (ter.c_reg, ter.c_raj),
                Err(m) => {
                    issues.push(
                        Issue::error(IssueSource::Data, &d.data.code, m.clone())
                            .at("organization.katottg"),
                    );
                    continue;
                }
            },
        };
        let head = Head {
            tin: t.tin.clone(),
            c_doc_type: numbering.c_doc_type,
            c_doc_cnt: counts[i],
            c_reg,
            c_raj,
            period: req.period,
            c_sti_orig: t.tax_office.c_sti,
            // saturate: a package without its own head state takes the state the request asks for
            state: d.package.head_state.unwrap_or(req.state),
            linked: Vec::new(),
            d_fill: req.today,
            software: software.clone(),
        };
        match head.file_name_text(&schemas_of[i]) {
            Ok(name) => d.file_name = name,
            Err(e) => issues.push(Issue::error(IssueSource::Data, &d.data.code, e)),
        }
        d.head = Some(head);
    }
    if issues.iter().any(Issue::is_error) {
        return Assembled {
            files: Vec::new(),
            issues,
        };
    }
    // LINKED_DOCS: a main document → each of its annexes and (for the package main) each linked
    // main (TYPE 1); an annex or a linked main → its main (TYPE 2)
    let snapshot: Vec<(String, u32, String, Role, usize, u32)> = docs
        .iter()
        .enumerate()
        .map(|(i, d)| {
            (
                d.data.code.clone(),
                counts[i],
                d.file_name.clone(),
                d.role,
                d.parent,
                // saturate: a package without its own head state takes the state the request asks
                // for
                d.package.head_state.unwrap_or(req.state).code(),
            )
        })
        .collect();
    let link = |j: usize, link_type: u32, num: u32| LinkedDoc {
        num,
        link_type,
        code: snapshot[j].0.clone(),
        c_doc_type: numbering.c_doc_type,
        c_doc_cnt: snapshot[j].1,
        c_doc_stan: snapshot[j].5,
        file_name: snapshot[j].2.clone(),
    };
    for (i, d) in docs.iter_mut().enumerate() {
        let mut links = Vec::new();
        let (_, _, _, role, parent, _) = snapshot[i];
        match role {
            Role::Main | Role::Linked => {
                // Link numbers: 1, 2, … in link order.
                let mut num: u32 = 0;
                // A linked form refers to the package main first.
                if role == Role::Linked {
                    num += 1;
                    links.push(link(0, 2, num));
                }
                for (j, s) in snapshot.iter().enumerate() {
                    let child = (s.3 == Role::Annex && s.4 == i)
                        || (role == Role::Main && s.3 == Role::Linked);
                    if j != i && child {
                        num += 1;
                        links.push(link(j, 1, num));
                    }
                }
            }
            Role::Annex => links.push(link(parent, 2, 1)),
        }
        if let Some(h) = &mut d.head {
            h.linked = links;
        }
    }
    // render and validate
    let mut files = Vec::new();
    for (i, d) in docs.iter().enumerate() {
        let schema = &schemas_of[i];
        let specs = d.package.specs(&d.data.code);
        // Requirements of the official form that the XSD lacks.
        issues.extend(crate::blank::required_issues(d.package, &d.data));
        let Some(head) = &d.head else { continue };
        match document::render(schema, head, &d.data, specs) {
            Ok(text) => {
                issues.extend(xsd_issues_except(&d.data.code, &text, specs, &explained[i]));
                let title = schemas::embedded(&d.data.code)
                    .map(|e| {
                        if d.role == Role::Annex {
                            e.title.to_string()
                        } else {
                            d.package.title.clone()
                        }
                    })
                    // saturate: a package without linked forms links none
                    .unwrap_or_default();
                files.push(BuiltFile {
                    form: d.data.code.clone(),
                    title,
                    role: d.role,
                    file_name: d.file_name.clone(),
                    c_doc_type: head.c_doc_type,
                    c_doc_cnt: head.c_doc_cnt,
                    state: head.state,
                    bytes: cp1251::encode(&text),
                    xml: text,
                    field_types: document::field_types(schema, &d.data, specs),
                    requisites: d
                        .data
                        .values
                        .keys()
                        .filter(|t| crate::blank::is_header_requisite(t))
                        .map(|t| crate::blank::Requisite::of(t))
                        .collect(),
                    data: d.data.clone(),
                });
            }
            Err(e) => issues.extend(e),
        }
    }
    issues.extend(card_issues);
    issues.extend(data_errors);
    // Controls of every package in the build, each over its own documents.
    let groups: Vec<usize> = docs
        .iter()
        .enumerate()
        .filter(|(_, d)| d.role != Role::Annex)
        .map(|(i, _)| i)
        .collect();
    for g in groups {
        let p = docs[g].package;
        let mut scope = Scope::new(&docs[g].data);
        for d in docs
            .iter()
            .filter(|d| d.role == Role::Annex && d.parent == g)
        {
            scope = scope.with(&d.data);
        }
        if g == 0 {
            for d in docs.iter().filter(|d| d.role == Role::Linked) {
                scope = scope.with(&d.data);
            }
        }
        for c in &p.checks {
            match c.run(&scope) {
                Ok(None) => {}
                Ok(Some(f)) => {
                    let form = f.form.clone().unwrap_or_else(|| p.code.clone());
                    let spec = f
                        .field
                        .as_deref()
                        .and_then(|t| p.specs(&form).iter().find(|s| s.tag == t));
                    let mut issue = Issue::error(IssueSource::Check, &form, f.message);
                    issue.severity = f.severity;
                    issue.field = f.field.clone();
                    issue.line = spec.map(FieldSpec::issue_line);
                    issues.push(issue);
                }
                Err(e) => issues.push(Issue::error(IssueSource::Check, &p.code, e)),
            }
        }
    }
    // Stable order: errors first, by form as in the package.
    issues.sort_by_key(|i| i.severity == Severity::Warning);
    Assembled { files, issues }
}
