//! The links of a document type in its metadata, `meta.documentTypes[].links`: `outgoing` lists the
//! fields of the type that refer to a document, and `incoming` lists the fields of other types that
//! refer to it. The core derives both from the declarations of every module and extension
//! ([`crate::typed::FieldSet::links`], [`crate::meta::FieldMeta::link`]); they replace the reverse
//! references `RelatedMeta::document` of the document types. The link index ([`super::index`])
//! reads `outgoing` of the document's type.
//!
//! `App::build` rejects a field of a document, of its table part or of an extension that refers to
//! a document without a kind of link (D21). A form built by hand (`FieldMeta::document_ref`) states
//! it with `.link(kind)`; a typed field gets it from its type.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{LinkDecl, LinkKind, LinkTo};
use crate::app::AppBuilder;
use crate::meta::{FieldMeta, RefKind};
use crate::platform::declare::{Check, Mode, State, finding};
use crate::platform::typed::bodies::TypedBodies;

/// D21 runs in error mode: a finding fails `build`.
pub(crate) const MODE: Mode = Mode::Error;

// The links of a document type (`meta.documentTypes[].links`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DocLinks {
    // The type's fields that refer to a document, hidden ones included.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub outgoing: Vec<OutgoingLink>,
    // The fields of other types that refer to a document of this type, by type or by capability. A
    // field that accepts any document is not listed here, since it may name every type.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub incoming: Vec<IncomingLink>,
}

impl DocLinks {
    pub fn is_empty(&self) -> bool {
        self.outgoing.is_empty() && self.incoming.is_empty()
    }
}

// A field of the type that refers to a document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct OutgoingLink {
    // The table part; absent for a header field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub table: Option<String>,
    pub field: String,
    // The field label; absent for a field the form does not show.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[schemars(with = "String")]
    pub kind: LinkKind,
    // The document types the field may name.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub types: Vec<String>,
    // The field may name a document of any type.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub any: bool,
}

impl OutgoingLink {
    // The path of the field in the body: `invoice`, `payments.act`.
    pub fn path(&self) -> String {
        match &self.table {
            Some(t) => format!("{t}.{}", self.field),
            None => self.field.clone(),
        }
    }
}

// A field of another type that refers to a document of this type.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct IncomingLink {
    // The type that refers.
    #[serde(rename = "type")]
    pub type_code: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub table: Option<String>,
    pub field: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[schemars(with = "String")]
    pub kind: LinkKind,
}

// The links of the typed document types, by code (`TypedBodies::links`).
type TypedLinks = std::collections::HashMap<String, Vec<LinkDecl>>;
// The links the extensions add to the documents of a capability.
type ExtensionLinks = Vec<(crate::meta::capabilities::Capability, Vec<LinkDecl>)>;

/// The field `field` of the header or of the table `table` of the metadata.
fn field_of<'a>(
    meta: &'a crate::meta::DocumentTypeMeta,
    table: Option<&str>,
    field: &str,
) -> Option<&'a FieldMeta> {
    match table {
        None => meta.fields.iter().find(|f| f.name == field),
        Some(t) => meta
            .tables
            .iter()
            .find(|x| x.name == t)
            .and_then(|x| x.fields.iter().find(|f| f.name == field)),
    }
}

/// Runs D21, fills the links of every document type (`outgoing`, then `incoming`) and drops the
/// reverse references of the documents from `related`. `build` calls it after resolving the
/// references (`resolve_capability_refs`, `resolve_document_links`).
pub(crate) fn resolve(b: &mut AppBuilder) {
    d21(b);
    let doc_codes: std::collections::HashSet<String> = b.documents.keys().cloned().collect();
    let (typed, ext): (TypedLinks, ExtensionLinks) = match b.slot_ref::<TypedBodies>() {
        Some(t) => (t.links.clone(), t.extension_links.clone()),
        None => Default::default(),
    };
    let mut outgoing: Vec<(String, Vec<OutgoingLink>)> = Vec::new();
    for (code, e) in &b.documents {
        let meta = &e.meta;
        // saturate: a type with no typed link fields (or not typed) has none (an empty list)
        let mut decls: Vec<LinkDecl> = typed.get(code).cloned().unwrap_or_default();
        for (cap, list) in &ext {
            if meta.capabilities.contains(cap) {
                decls.extend(list.iter().cloned());
            }
        }
        let mut out: Vec<OutgoingLink> = Vec::new();
        for d in &decls {
            let f = field_of(meta, d.table.as_deref(), &d.field);
            let (types, any) = match &d.to {
                LinkTo::Type(t) => (vec![(*t).to_string()], false),
                LinkTo::Capability(cap) => {
                    let mut t = b.documents_with(cap.clone());
                    t.sort();
                    (t, false)
                }
                LinkTo::Any => (Vec::new(), true),
            };
            out.push(OutgoingLink {
                table: d.table.clone(),
                field: d.field.clone(),
                label: f.filter(|f| !f.hidden).map(|f| f.label.clone()),
                kind: d.kind,
                types,
                any,
            });
        }
        // Forms built by hand: the fields with a kind of link that the structures did not declare.
        let mut by_hand = |table: Option<&str>, fields: &[FieldMeta]| {
            for f in fields {
                let Some(kind) = f.link else { continue };
                if out
                    .iter()
                    .any(|o| o.table.as_deref() == table && o.field == f.name)
                {
                    continue;
                }
                let (types, any) = if !f.ref_types.is_empty() {
                    (f.ref_types.clone(), false)
                } else {
                    match f.ref_type.as_deref() {
                        Some(t) if doc_codes.contains(t) => (vec![t.to_string()], false),
                        _ => (Vec::new(), true),
                    }
                };
                out.push(OutgoingLink {
                    table: table.map(str::to_string),
                    field: f.name.clone(),
                    label: (!f.hidden).then(|| f.label.clone()),
                    kind,
                    types,
                    any,
                });
            }
        };
        by_hand(None, &meta.fields);
        for t in &meta.tables {
            by_hand(Some(&t.name), &t.fields);
        }
        outgoing.push((code.clone(), out));
    }
    let mut incoming: Vec<(String, IncomingLink)> = Vec::new();
    for (code, out) in &outgoing {
        for o in out {
            for t in &o.types {
                incoming.push((
                    t.clone(),
                    IncomingLink {
                        type_code: code.clone(),
                        table: o.table.clone(),
                        field: o.field.clone(),
                        label: o.label.clone(),
                        kind: o.kind,
                    },
                ));
            }
        }
    }
    for (code, out) in outgoing {
        if let Some(e) = b.documents.get_mut(&code) {
            e.meta.links.outgoing = out;
        }
    }
    // The incoming links are ordered by referring type (by code), so the order does not depend on
    // the module order (D12).
    incoming.sort_by(|a, b| {
        (&a.0, &a.1.type_code, &a.1.table, &a.1.field).cmp(&(
            &b.0,
            &b.1.type_code,
            &b.1.table,
            &b.1.field,
        ))
    });
    for (target, link) in incoming {
        if let Some(e) = b.documents.get_mut(&target)
            && !e.meta.links.incoming.contains(&link)
        {
            e.meta.links.incoming.push(link);
        }
    }
}

/// D21: a field of a document, of its table part or of an extension that refers to a document
/// (`refKind: DOCUMENT`) states the kind of the link: `Link<K, T>` in a structure, `.link(kind)` on
/// a `FieldMeta` built by hand.
fn d21(b: &mut AppBuilder) {
    let mut out = Vec::new();
    let state = b.slot_ref::<State>();
    for (code, e) in &b.documents {
        let meta = &e.meta;
        let mut check = |path: String, f: &FieldMeta| {
            if f.ref_kind == Some(RefKind::Document) && f.link.is_none() {
                let module = match state {
                    Some(s) => s.field_owner("document", code, &path, &meta.module),
                    None => &meta.module,
                };
                out.push(finding(
                    Check::D21,
                    MODE,
                    module,
                    format!("field:document:{code}:{path}:link"),
                    format!(
                        "тип документа «{code}»: поле «{path}» посилається на документ без виду \
                         зв'язку: `Link<вид, …>` у структурі чи `.link(LinkKind::…)` у метаданих"
                    ),
                ));
            }
        };
        for f in &meta.fields {
            check(f.name.clone(), f);
        }
        for t in &meta.tables {
            for f in &t.fields {
                check(format!("{}.{}", t.name, f.name), f);
            }
        }
    }
    let state = b.slot_mut::<State>();
    for f in out {
        state.findings.push(f);
    }
}
