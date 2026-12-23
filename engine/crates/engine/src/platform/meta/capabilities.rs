//! Capabilities of document types («Відкриті переліки й можливості»): what a document means in
//! accounting terms, declared by the module that owns the type (`DocumentTypeMeta::capability`).
//! Another module finds the documents it needs by meaning («the first event of VAT of a sale», «a
//! money receipt of a bank account») and never spells out the type codes of another module:
//!
//! ```ignore
//! DocumentTypeMeta::new("sales_invoice", …).capability(Cap::Supply(Side::Customer))   // owner
//! .based_on_capability(Cap::Supply(Side::Customer))                                   // «на підставі»
//! ctx.app().documents_with(Cap::RetailDailyReport)                                    // a query
//! ctx.app().document_has(&src.doc_type, Cap::InvoiceForPayment)                       // a check
//! app.document_moves(Cap::MoneyPayment(HolderKind::Bank), &["fop_expense"])           // a writer
//! app.document_extension_after(Cap::MoneyPayment(HolderKind::Bank), "tax", field)      // a field
//! FieldMeta::document_ref_with("invoice", "Рахунок на оплату", Cap::InvoiceForPayment)  // a field
//! ```
//!
//! The platform stores a capability as an open code ([`Capability`], `UPPER_SNAKE`, the class of
//! enum values), shown in `meta.documentTypes[].capabilities`. The meanings used by the Ukrainian
//! accounting core, with their norms, are the typed `engine::caps::Cap` of the accounting layer; a
//! module may add its own codes the same way. Every query keeps the registration order of the
//! document types, so a list built from capabilities is the same as the hand-written list it
//! replaces.

use std::borrow::Cow;

use serde::{Deserialize, Serialize};

use crate::app::{App, AppBuilder};

/// A capability of a document type: an `UPPER_SNAKE` code (`VAT_FIRST_EVENT_CUSTOMER`).
#[derive(
    Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(transparent)]
pub struct Capability(Cow<'static, str>);

impl Capability {
    /// A capability with a static code.
    pub const fn new(code: &'static str) -> Self {
        Capability(Cow::Borrowed(code))
    }

    /// The code (`meta.documentTypes[].capabilities`).
    pub fn code(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for Capability {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// An optional «на підставі» source of a document type (`DocumentTypeMeta::based_on_optional`,
/// `DocumentTypeMeta::based_on_capability`), resolved by `App::build` in the order given: a type
/// joins `based_on` when it is registered, a capability adds every registered type that declares
/// it, in registration order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OptionalSource {
    Type(String),
    Capability(Capability),
}

/// A header field a module adds to the document types with a capability
/// ([`AppBuilder::document_extension_after`]).
struct DocumentExtension {
    cap: Capability,
    place: Place,
    field: crate::meta::FieldMeta,
    module: String,
}

/// Where a field of a document extension goes in the header.
enum Place {
    After(String),
    Before(String),
    End,
}

/// The pending document extensions of the build (`engine::extension`): the fields, then the table
/// parts as (capability, table, module).
#[derive(Default)]
struct DocumentExtensions(
    Vec<DocumentExtension>,
    Vec<(Capability, crate::meta::TableMeta, String)>,
);

/// The document types that declare `cap`, in registration order.
fn types_with<'a>(
    metas: impl Iterator<Item = &'a crate::meta::DocumentTypeMeta>,
    cap: &Capability,
) -> Vec<String> {
    metas
        .filter(|m| m.capabilities.contains(cap))
        .map(|m| m.code.clone())
        .collect()
}

impl App {
    /// The document types that declare the capability, in registration order (empty when no
    /// module of the application registers one).
    pub fn documents_with(&self, cap: impl Into<Capability>) -> Vec<String> {
        types_with(self.document_metas(), &cap.into())
    }

    /// The document types that declare any of the capabilities, in registration order.
    pub fn documents_with_any(&self, caps: &[Capability]) -> Vec<String> {
        self.document_metas()
            .filter(|m| caps.iter().any(|c| m.capabilities.contains(c)))
            .map(|m| m.code.clone())
            .collect()
    }

    /// Whether the document type `doc_type` declares the capability (`false` for an unknown
    /// type).
    pub fn document_has(&self, doc_type: &str, cap: impl Into<Capability>) -> bool {
        let cap = cap.into();
        self.document_meta(doc_type)
            .is_some_and(|m| m.capabilities.contains(&cap))
    }

    /// Whether the document type `doc_type` declares any of the capabilities.
    pub fn document_has_any(&self, doc_type: &str, caps: &[Capability]) -> bool {
        self.document_meta(doc_type)
            .is_some_and(|m| caps.iter().any(|c| m.capabilities.contains(c)))
    }
}

impl AppBuilder {
    /// The document types registered so far that declare the capability, in registration
    /// order.
    pub(crate) fn documents_with(&self, cap: impl Into<Capability>) -> Vec<String> {
        types_with(self.documents.values().map(|e| &e.meta), &cap.into())
    }

    /// The catalog types registered so far that declare the capability
    /// (`CatalogTypeMeta::capability`), in registration order.
    pub(crate) fn catalogs_with(&self, cap: impl Into<Capability>) -> Vec<String> {
        let cap = cap.into();
        self.catalogs
            .values()
            .filter(|e| e.meta.capabilities.contains(&cap))
            .map(|e| e.meta.code.clone())
            .collect()
    }

    /// The registers that the current module writes on behalf of every document type that declares
    /// the capability (through a posting hook, a port, or a calculator that follows the document).
    /// They join the `related` registers of those types after each type's own `moves`, in the order
    /// of these calls («Чужі регістри більше не перелічуються в `moves`»). A type of a module
    /// outside the build simply gets nothing.
    pub(crate) fn document_moves(
        &mut self,
        cap: impl Into<Capability>,
        registers: &[&str],
    ) -> &mut Self {
        let cap = cap.into();
        for register in registers {
            self.document_related_with(cap.clone(), crate::meta::RelatedMeta::register(register));
        }
        self
    }

    /// Adds the fields of an extension to the documents with `cap` (`engine::extension`), in their
    /// order, at `anchor`: the first goes after or before the anchor field (or at the end), and
    /// each following one right after the previous.
    pub(crate) fn document_extension_at(
        &mut self,
        cap: Capability,
        anchor: crate::platform::extension::Anchor,
        fields: Vec<crate::meta::FieldMeta>,
    ) -> &mut Self {
        use crate::platform::extension::Anchor;
        let module = self.current_module().to_string();
        let mut place = match anchor {
            Anchor::End => Place::End,
            Anchor::After(f) => Place::After(f.to_string()),
            Anchor::Before(f) => Place::Before(f.to_string()),
        };
        for field in fields {
            let next = match place {
                Place::End => Place::End,
                Place::After(_) | Place::Before(_) => Place::After(field.name.clone()),
            };
            self.slot_mut::<DocumentExtensions>()
                .0
                .push(DocumentExtension {
                    cap: cap.clone(),
                    place,
                    field,
                    module: module.clone(),
                });
            place = next;
        }
        self
    }

    /// The table parts of an extension of the documents with `cap`, after those of the type.
    pub(crate) fn document_extension_tables(
        &mut self,
        cap: Capability,
        tables: Vec<crate::meta::TableMeta>,
    ) -> &mut Self {
        let module = self.current_module().to_string();
        let list = &mut self.slot_mut::<DocumentExtensions>().1;
        for t in tables {
            list.push((cap.clone(), t, module.clone()));
        }
        self
    }

    /// `(document type, field, module)` of the fields that document extensions are going to add.
    /// The declaration checks read it before `build` applies them, because the field belongs to the
    /// module, not to the type.
    pub(crate) fn pending_document_extension_fields(&self) -> Vec<(String, String, String)> {
        let Some(pending) = self.slot_ref::<DocumentExtensions>() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for ext in &pending.0 {
            for ty in self.documents_with(ext.cap.clone()) {
                out.push((ty, ext.field.name.clone(), ext.module.clone()));
            }
        }
        for (cap, table, module) in &pending.1 {
            for ty in self.documents_with(cap.clone()) {
                for f in &table.fields {
                    out.push((
                        ty.clone(),
                        format!("{}.{}", table.name, f.name),
                        module.clone(),
                    ));
                }
            }
        }
        out
    }

    /// Applies [`AppBuilder::document_extension_after`]. `build` calls it before the fields are
    /// resolved, so an added field gets states, choices and conditions like any of the type's own.
    pub(crate) fn apply_document_extensions(&mut self, errors: &mut Vec<String>) {
        let pending = std::mem::take(&mut self.slot_mut::<DocumentExtensions>().0);
        for mut ext in pending {
            // A module's field takes the module's applicability.
            if let Some(when) = self.module_condition(&ext.module) {
                ext.field.inherit_applies(&when);
            }
            for e in self.documents.values_mut() {
                if !e.meta.capabilities.contains(&ext.cap) {
                    continue;
                }
                let ty = &e.meta.code;
                let taken = e.meta.fields.iter().any(|f| f.name == ext.field.name)
                    || e.meta.tables.iter().any(|t| t.name == ext.field.name);
                if taken {
                    errors.push(format!(
                        "module `{}`: document extension of `{ty}` adds field `{}` that the type already has",
                        ext.module, ext.field.name
                    ));
                    continue;
                }
                let (next_to, offset) = match &ext.place {
                    Place::End => {
                        e.meta.fields.push(ext.field.clone());
                        continue;
                    }
                    Place::After(name) => (name, 1),
                    Place::Before(name) => (name, 0),
                };
                match e.meta.fields.iter().position(|f| &f.name == next_to) {
                    Some(i) => e.meta.fields.insert(i + offset, ext.field.clone()),
                    None => errors.push(format!(
                        "module `{}`: document extension of `{ty}` is placed next to unknown field `{next_to}`",
                        ext.module
                    )),
                }
            }
        }
        let tables = std::mem::take(&mut self.slot_mut::<DocumentExtensions>().1);
        for (cap, table, module) in tables {
            for e in self.documents.values_mut() {
                if !e.meta.capabilities.contains(&cap) {
                    continue;
                }
                let ty = &e.meta.code;
                let taken = e.meta.fields.iter().any(|f| f.name == table.name)
                    || e.meta.tables.iter().any(|t| t.name == table.name);
                if taken {
                    errors.push(format!(
                        "module `{module}`: document extension of `{ty}` adds table `{}` that the type already has",
                        table.name
                    ));
                    continue;
                }
                e.meta.tables.push(table.clone());
            }
        }
    }

    /// Resolves the `ref_capability` of the fields (`FieldMeta::document_ref_with`,
    /// `FieldMeta::catalog_ref_with`): the only document type with the capability, or a reference
    /// to any document if no type has it; the only catalog type with it for a catalog reference.
    /// Two or more types are error D05 of `build` (`declare::cap_ref`), except for a document link
    /// field, which accepts all of them: taking the first registered one would make the reference,
    /// and the data written into it, depend on the order of the modules. A catalog reference that
    /// no catalog type answers is the same error (there is no «any catalog»).
    pub(crate) fn resolve_capability_refs(&mut self) {
        crate::platform::declare::cap_ref::check(self);
        let first_of = |metas: Vec<(&Vec<Capability>, &String)>| {
            let mut caps: Vec<(Capability, String)> = Vec::new();
            for (list, code) in metas {
                for c in list {
                    if !caps.iter().any(|(k, _)| k == c) {
                        caps.push((c.clone(), code.clone()));
                    }
                }
            }
            caps
        };
        let documents: Vec<(Capability, String)> = first_of(
            self.documents
                .values()
                .map(|e| (&e.meta.capabilities, &e.meta.code))
                .collect(),
        );
        let catalogs: Vec<(Capability, String)> = first_of(
            self.catalogs
                .values()
                .map(|e| (&e.meta.capabilities, &e.meta.code))
                .collect(),
        );
        let mut document_types: Vec<(Capability, Vec<String>)> = Vec::new();
        for e in self.documents.values() {
            for c in &e.meta.capabilities {
                match document_types.iter_mut().find(|(k, _)| k == c) {
                    Some((_, list)) => list.push(e.meta.code.clone()),
                    None => document_types.push((c.clone(), vec![e.meta.code.clone()])),
                }
            }
        }
        for (_, list) in &mut document_types {
            list.sort();
        }
        let resolve = |fields: &mut Vec<crate::meta::FieldMeta>| {
            for f in fields.iter_mut() {
                // A link by a capability takes every document type with it: one type becomes
                // `refType`, several become `refType: document` with `refTypes`.
                if f.link.is_some()
                    && f.ref_kind == Some(crate::meta::RefKind::Document)
                    && let Some(cap) = f.ref_capability.take()
                {
                    let types = document_types
                        .iter()
                        .find(|(c, _)| *c == cap)
                        .map(|(_, t)| t.as_slice());
                    let ty = match types {
                        Some([one]) => one.clone(),
                        Some(several) => {
                            f.ref_types = several.to_vec();
                            "document".to_string()
                        }
                        // A capability no document type declares: any document.
                        None => "document".to_string(),
                    };
                    f.ref_type = Some(ty);
                    continue;
                }
                if let Some(cap) = f.ref_capability.take() {
                    let (first, any) = match f.ref_kind {
                        Some(crate::meta::RefKind::Document) => (&documents, "document"),
                        // If no type declares the capability, a catalog reference stays `catalog`
                        // (D05 of `build`).
                        Some(crate::meta::RefKind::Catalog) | None => (&catalogs, "catalog"),
                    };
                    let ty = match first.iter().find(|(c, _)| *c == cap) {
                        Some((_, t)) => t.clone(),
                        None => any.to_string(),
                    };
                    f.ref_type = Some(ty);
                }
            }
        };
        for e in self.documents.values_mut() {
            resolve(&mut e.meta.fields);
            for t in &mut e.meta.tables {
                resolve(&mut t.fields);
            }
        }
        for e in self.catalogs.values_mut() {
            resolve(&mut e.meta.fields);
            for t in &mut e.meta.tables {
                resolve(&mut t.fields);
            }
        }
        for e in self.reports.values_mut() {
            resolve(&mut e.meta.params);
        }
    }

    /// Resolves the optional «на підставі» sources of every document type ([`OptionalSource`]).
    pub(crate) fn resolve_optional_sources(&mut self) {
        let types: Vec<(String, Vec<Capability>)> = self
            .documents
            .values()
            .map(|e| (e.meta.code.clone(), e.meta.capabilities.clone()))
            .collect();
        for e in self.documents.values_mut() {
            let meta = &mut e.meta;
            for src in std::mem::take(&mut meta.based_on_optional) {
                let found: Vec<&String> = match &src {
                    OptionalSource::Type(t) => types
                        .iter()
                        .filter(|(c, _)| c == t)
                        .map(|(c, _)| c)
                        .collect(),
                    OptionalSource::Capability(cap) => types
                        .iter()
                        .filter(|(_, caps)| caps.contains(cap))
                        .map(|(c, _)| c)
                        .collect(),
                };
                for t in found {
                    if !meta.based_on.contains(t) {
                        meta.based_on.push(t.clone());
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::meta::DocumentTypeMeta;

    const SALE: Capability = Capability::new("TEST_SALE");

    #[test]
    fn a_capability_is_its_code() {
        assert_eq!(SALE.code(), "TEST_SALE");
        assert_eq!(
            serde_json::to_value(&SALE).unwrap(),
            serde_json::json!("TEST_SALE")
        );
        let m = DocumentTypeMeta::new("a", "A", "A", "test").capability(SALE);
        let v = serde_json::to_value(&m).unwrap();
        assert_eq!(v["capabilities"], serde_json::json!(["TEST_SALE"]));
        let plain = serde_json::to_value(DocumentTypeMeta::new("b", "B", "B", "test")).unwrap();
        assert!(
            plain.get("capabilities").is_none(),
            "no capabilities — no key"
        );
    }
}
