//! Model relations: `owner` and `related` of document and catalog types, `searchBy` /
//! `presentation` of catalog types, `facet`, and `currencyOf` / `unitOf` of fields. `App::build`
//! checks them and fills in the defaults:
//!
//! * `searchBy`: `["code", "name"]`; `presentation`: `"{name}"` (the server's `field$`);
//! * a catalog with an `owner` becomes a `CATALOG` related object of each owner type («Договори» on
//!   the counterparty card);
//! * a report parameter that references a catalog type (other than the organization) makes the
//!   report a `REPORT` related object of that type; a parameter that references documents makes it
//!   a `REPORT` related object of every postable document type; a parameter whose type follows a
//!   subconto kind parameter (`refTypeOf`) makes it a `REPORT` related object of every catalog type
//!   of a subconto kind (the kind is passed with the item: `refType` of `meta.subcontoKinds`);
//! * documents that refer to a document type are not its `related` but its `links.incoming`
//!   ([`crate::platform::links::meta`]): every field with the link kind;
//! * empty labels take the label of the register, the report or the plural of the type.
//!
//! A module adds related objects to a type of another module (or of the core) with an extension of
//! that type (`d.related(..)` in its `Extension::declare`), just like `d.choice`.

use std::collections::{HashMap, HashSet};

use crate::app::AppBuilder;
use crate::meta::capabilities::Capability;
use crate::meta::{FieldKind, FieldMeta, OwnerMeta, RefKind, RelatedKind, RelatedMeta, TableMeta};

/// Organization: every org-scoped type references it, so it is never a «this object» link.
const ORGANIZATION: &str = "organization";

/// Related objects a module adds to types it does not define (an extension slot of the
/// builder).
#[derive(Default)]
struct PendingRelated(Vec<Pending>);

struct Pending {
    module: String,
    document: bool,
    target: String,
    /// If set, the related object goes to every document type with this capability instead of to
    /// the type `target` ([`AppBuilder::document_related_with`]).
    capability: Option<Capability>,
    related: RelatedMeta,
}

impl AppBuilder {
    /// Adds a related object to the catalog type `catalog_type` of another module or of the
    /// core: `app.catalog_related("fixed_asset", RelatedMeta::catalog("land_plot", "asset",
    /// "Земельні ділянки"))`.
    pub(crate) fn catalog_related(
        &mut self,
        catalog_type: &str,
        related: RelatedMeta,
    ) -> &mut Self {
        let module = self.current_module().to_string();
        self.slot_mut::<PendingRelated>().0.push(Pending {
            module,
            document: false,
            target: catalog_type.to_string(),
            capability: None,
            related,
        });
        self
    }

    /// Adds a related object to every document type that declares the capability (of any
    /// module, in registration order; none — nothing), e.g. the registers a module writes on
    /// behalf of the money documents ([`AppBuilder::document_moves`]).
    pub(crate) fn document_related_with(
        &mut self,
        cap: impl Into<Capability>,
        related: RelatedMeta,
    ) -> &mut Self {
        let module = self.current_module().to_string();
        let capability = Some(cap.into());
        self.slot_mut::<PendingRelated>().0.push(Pending {
            module,
            document: true,
            target: String::new(),
            capability,
            related,
        });
        self
    }
}

fn same(a: &RelatedMeta, b: &RelatedMeta) -> bool {
    a.kind == b.kind
        && a.type_code == b.type_code
        && a.field == b.field
        && a.code == b.code
        && a.param == b.param
}

fn push_unique(list: &mut Vec<RelatedMeta>, r: RelatedMeta) {
    if !list.iter().any(|o| same(o, &r)) {
        list.push(r);
    }
}

/// Checks and completes the relations of all registered types (called by `App::build`).
pub(crate) fn resolve(app: &mut AppBuilder, errors: &mut Vec<String>) {
    pending(app, errors);
    // A document moves registers of other modules through their hooks (FOP income on a bank
    // receipt): registers of modules outside the build are dropped, like `based_on_optional`.
    // Accounting scenarios catch a misspelt code: they check that every register a document moved
    // is declared.
    let registered: HashSet<String> = app.registers.keys().cloned().collect();
    for e in app.documents.values_mut() {
        e.meta.related.retain(|r| {
            r.kind != RelatedKind::Register
                || r.code.as_ref().is_some_and(|c| registered.contains(c))
        });
    }
    derive(app);
    for (code, e) in app.catalogs.iter_mut() {
        for f in std::mem::take(&mut e.meta.unknown_facet_fields) {
            errors.push(format!("catalog `{code}`: facet of unknown field `{f}`"));
        }
        if e.meta.search_by.is_empty() {
            e.meta.search_by = vec!["code".into(), "name".into()];
        }
        if e.meta.presentation.is_none() {
            e.meta.presentation = Some(crate::catalog::NAME_ONLY.into());
        }
    }
    // The side decision of every «на підставі» source (after `based_on` is resolved).
    let caps: HashMap<String, Vec<Capability>> = app
        .documents
        .iter()
        .map(|(code, e)| (code.clone(), e.meta.capabilities.clone()))
        .collect();
    for (code, e) in app.documents.iter_mut() {
        for f in std::mem::take(&mut e.meta.unknown_facet_fields) {
            errors.push(format!(
                "document `{code}`: facet of unknown header field `{f}`"
            ));
        }
        errors.extend(crate::platform::meta::base_side::meta_errors(&e.meta));
        errors.extend(crate::platform::meta::base_side::decision_errors(
            &e.meta, &caps,
        ));
        // The date decision of every «на підставі» source.
        errors.extend(crate::platform::meta::base_date::meta_errors(&e.meta));
        errors.extend(crate::platform::meta::base_date::decision_errors(
            &e.meta, &caps,
        ));
    }
    labels(app);
    check(app, errors);
}

/// Moves the related objects added by other modules into their types.
fn pending(app: &mut AppBuilder, errors: &mut Vec<String>) {
    let list = std::mem::take(&mut app.slot_mut::<PendingRelated>().0);
    for p in list {
        if let Some(cap) = &p.capability {
            for e in app.documents.values_mut() {
                if e.meta.capabilities.contains(cap) {
                    push_unique(&mut e.meta.related, p.related.clone());
                }
            }
            continue;
        }
        let target = if p.document {
            app.documents
                .get_mut(&p.target)
                .map(|e| &mut e.meta.related)
        } else {
            app.catalogs.get_mut(&p.target).map(|e| &mut e.meta.related)
        };
        match target {
            Some(list) => push_unique(list, p.related),
            None => errors.push(format!(
                "module `{}`: related object of unknown {} type `{}`",
                p.module,
                if p.document { "document" } else { "catalog" },
                p.target
            )),
        }
    }
}

/// The derived related objects (see the module docs).
fn derive(app: &mut AppBuilder) {
    // Owners: «Договори» of a counterparty.
    let owned: Vec<(String, OwnerMeta, String)> = app
        .catalogs
        .iter()
        .filter_map(|(code, e)| {
            e.meta
                .owner
                .clone()
                .map(|o| (code.clone(), o, e.meta.label_plural.clone()))
        })
        .collect();
    for (code, owner, label) in owned {
        for t in &owner.types {
            if let Some(e) = app.catalogs.get_mut(t) {
                push_unique(
                    &mut e.meta.related,
                    RelatedMeta::catalog(&code, &owner.field, &label),
                );
            }
        }
    }
    // Reports about «this object».
    let postable: Vec<String> = app
        .documents
        .iter()
        .filter(|(_, e)| e.meta.postable && !e.meta.system)
        .map(|(c, _)| c.clone())
        .collect();
    // Catalogs used as analytics (`meta.subcontoKinds` with a catalog): a report about a value of a
    // kind chosen in another parameter («Картка аналітики», «Аналіз аналітики») is about an item of
    // each of them.
    let analytics: Vec<String> = app
        .subconto_kinds
        .values()
        .filter_map(|k| k.ref_type.clone())
        .filter(|t| app.catalogs.contains_key(t))
        .collect();
    // A report about a value of an analytic type of R is about an object of the analytics too.
    let objects: Vec<String> = ["analytic_object"]
        .into_iter()
        .filter(|t| app.catalogs.contains_key(*t))
        .map(str::to_string)
        .collect();
    let mut by_report: Vec<(String, String, String)> = Vec::new();
    for (code, e) in &app.reports {
        for p in &e.meta.params {
            if p.kind != FieldKind::Ref {
                continue;
            }
            if let Some(t) = &p.ref_type
                && t != ORGANIZATION
            {
                by_report.push((code.clone(), p.name.clone(), t.clone()));
            }
            let of_kind = p.ref_type_of.as_ref().is_some_and(|k| {
                e.meta
                    .params
                    .iter()
                    .any(|o| &o.name == k && o.subconto_kinds)
            });
            if p.ref_type.is_none() && of_kind {
                for t in &analytics {
                    by_report.push((code.clone(), p.name.clone(), t.clone()));
                }
                let of_types = p.ref_type_of.as_ref().is_some_and(|k| {
                    e.meta
                        .params
                        .iter()
                        .any(|o| &o.name == k && o.analytic_types)
                });
                if of_types {
                    for t in &objects {
                        by_report.push((code.clone(), p.name.clone(), t.clone()));
                    }
                }
            }
        }
    }
    for (report, param, target) in by_report {
        let r = RelatedMeta::report(&report, &param, "");
        if target == "document" {
            for d in &postable {
                if let Some(e) = app.documents.get_mut(d) {
                    push_unique(&mut e.meta.related, r.clone());
                }
            }
        } else if let Some(e) = app.catalogs.get_mut(&target) {
            push_unique(&mut e.meta.related, r);
        } else if let Some(e) = app.documents.get_mut(&target) {
            push_unique(&mut e.meta.related, r);
        }
    }
    // Documents that refer to a document type go into its `links.incoming`
    // (`platform::links::meta`): every referring field of the header and the table parts, with the
    // link kind, not as a reverse `related` reference.
}

/// Empty labels take the register label, the report or the plural of the type.
fn labels(app: &mut AppBuilder) {
    let label_of = |app: &AppBuilder, r: &RelatedMeta| -> Option<String> {
        match r.kind {
            RelatedKind::Register => r
                .code
                .as_ref()
                .and_then(|c| app.registers.get(c))
                .map(|d| d.label.clone()),
            RelatedKind::Report => r
                .code
                .as_ref()
                .and_then(|c| app.reports.get(c))
                .map(|e| e.meta.label.clone()),
            RelatedKind::Catalog => r
                .type_code
                .as_ref()
                .and_then(|c| app.catalogs.get(c))
                .map(|e| e.meta.label_plural.clone()),
            RelatedKind::Document => r
                .type_code
                .as_ref()
                .and_then(|c| app.documents.get(c))
                .map(|e| e.meta.label_plural.clone()),
        }
    };
    let mut fills: Vec<(bool, String, usize, String)> = Vec::new();
    for (code, e) in &app.catalogs {
        for (i, r) in e.meta.related.iter().enumerate() {
            if r.label.is_empty()
                && let Some(l) = label_of(app, r)
            {
                fills.push((false, code.clone(), i, l));
            }
        }
    }
    for (code, e) in &app.documents {
        for (i, r) in e.meta.related.iter().enumerate() {
            if r.label.is_empty()
                && let Some(l) = label_of(app, r)
            {
                fills.push((true, code.clone(), i, l));
            }
        }
    }
    for (doc, code, i, label) in fills {
        let list = if doc {
            app.documents.get_mut(&code).map(|e| &mut e.meta.related)
        } else {
            app.catalogs.get_mut(&code).map(|e| &mut e.meta.related)
        };
        if let Some(r) = list.and_then(|l| l.get_mut(i)) {
            r.label = label;
        }
    }
}

/// Whether `f` references objects of type `target` (`document` means any document).
fn references(f: &FieldMeta, target: &str, target_is_document: bool) -> bool {
    if f.kind != FieldKind::Ref {
        return false;
    }
    match f.ref_type.as_deref() {
        Some(t) if t == target => true,
        Some("document") => target_is_document,
        Some(_) => false,
        // A subconto-like field whose type follows another field.
        None => f.ref_type_of.is_some() || f.subconto_of.is_some(),
    }
}

/// Placeholders `{name}` of a presentation template.
fn placeholders(template: &str) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    let mut rest = template;
    while let Some((_, after)) = rest.split_once('{') {
        let Some((name, tail)) = after.split_once('}') else {
            return Err(format!("unclosed `{{` in `{template}`"));
        };
        if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric()) {
            return Err(format!("bad placeholder `{{{name}}}` in `{template}`"));
        }
        out.push(name.to_string());
        rest = tail;
    }
    if rest.contains('}') {
        return Err(format!("unopened `}}` in `{template}`"));
    }
    Ok(out)
}

/// Checks that `currencyOf` names a currency field and `unitOf` a unit field of the same form (the
/// row, then the header).
fn quantity_links(what: &str, fields: &[FieldMeta], outer: &[FieldMeta], errors: &mut Vec<String>) {
    let find = |name: &str| fields.iter().chain(outer).find(|o| o.name == name);
    for f in fields {
        if let Some(c) = &f.currency_of {
            if !matches!(
                f.kind,
                FieldKind::Amount | FieldKind::Price | FieldKind::Rate | FieldKind::Decimal
            ) {
                errors.push(format!(
                    "{what}: `currencyOf` on `{}` that is not an amount",
                    f.name
                ));
            }
            match find(c) {
                Some(cf)
                    if cf.kind == FieldKind::Ref && cf.ref_type.as_deref() == Some("currency") => {}
                Some(_) => errors.push(format!(
                    "{what}: `{}` has `currencyOf` `{c}` that is not a currency reference",
                    f.name
                )),
                None => errors.push(format!(
                    "{what}: `{}` has `currencyOf` unknown field `{c}`",
                    f.name
                )),
            }
        }
        if let Some(u) = &f.unit_of {
            if !matches!(f.kind, FieldKind::Qty | FieldKind::Decimal | FieldKind::Int) {
                errors.push(format!(
                    "{what}: `unitOf` on `{}` that is not a quantity",
                    f.name
                ));
            }
            match find(u) {
                Some(uf) if uf.kind == FieldKind::Ref && uf.ref_type.as_deref() == Some("unit") => {
                }
                Some(_) => errors.push(format!(
                    "{what}: `{}` has `unitOf` `{u}` that is not a unit reference",
                    f.name
                )),
                None => errors.push(format!(
                    "{what}: `{}` has `unitOf` unknown field `{u}`",
                    f.name
                )),
            }
        }
        if let Some(facet) = &f.facet
            && facet.trim().is_empty()
        {
            errors.push(format!("{what}: empty facet of `{}`", f.name));
        }
    }
}

fn tables_links(what: &str, header: &[FieldMeta], tables: &[TableMeta], errors: &mut Vec<String>) {
    quantity_links(what, header, &[], errors);
    for t in tables {
        quantity_links(
            &format!("{what}, table `{}`", t.name),
            &t.fields,
            header,
            errors,
        );
    }
}

fn check(app: &AppBuilder, errors: &mut Vec<String>) {
    let catalog_field = |ty: &str, field: &str| {
        app.catalogs
            .get(ty)
            .and_then(|e| e.meta.fields.iter().find(|f| f.name == field))
    };
    let header_field = |ty: &str, field: &str| {
        app.documents
            .get(ty)
            .and_then(|e| e.meta.fields.iter().find(|f| f.name == field))
    };
    let check_related = |who: &str,
                         me: &str,
                         is_doc: bool,
                         r: &RelatedMeta,
                         errors: &mut Vec<String>| {
        if r.label.trim().is_empty() {
            errors.push(format!("{who}: related object without a label"));
        }
        // saturate: a relation without a type or field is checked by the build (an empty name otherwise)
        let ty = r.type_code.as_deref().unwrap_or("");
        // saturate: a relation without a type or field is checked by the build (an empty name otherwise)
        let field = r.field.as_deref().unwrap_or("");
        match r.kind {
            RelatedKind::Catalog => match catalog_field(ty, field) {
                Some(f) if references(f, me, is_doc) => {}
                Some(_) => errors.push(format!(
                    "{who}: related catalog `{ty}`: field `{field}` does not reference `{me}`"
                )),
                None => errors.push(format!(
                    "{who}: related catalog `{ty}` has no field `{field}`"
                )),
            },
            RelatedKind::Document => match header_field(ty, field) {
                Some(f) if references(f, me, is_doc) => {}
                Some(_) => errors.push(format!(
                    "{who}: related document `{ty}`: header field `{field}` does not reference `{me}`"
                )),
                None => errors.push(format!(
                    "{who}: related document `{ty}` has no header field `{field}`"
                )),
            },
            RelatedKind::Register => {
                // saturate: a relation without a code is checked by the build (an empty one otherwise)
                let code = r.code.as_deref().unwrap_or("");
                if !is_doc {
                    errors.push(format!(
                        "{who}: related register `{code}` of a catalog (only documents move registers)"
                    ));
                } else if !app.registers.contains_key(code) {
                    errors.push(format!("{who}: related register `{code}` is not registered"));
                }
            }
            RelatedKind::Report => {
                // saturate: a relation without a code is checked by the build (an empty one otherwise)
                let code = r.code.as_deref().unwrap_or("");
                // saturate: a relation without a param is checked by the build (an empty one otherwise)
                let param = r.param.as_deref().unwrap_or("");
                match app.reports.get(code) {
                    None => errors.push(format!("{who}: related report `{code}` is not registered")),
                    Some(e) => match e.meta.params.iter().find(|p| p.name == param) {
                        Some(p) if references(p, me, is_doc) => {}
                        Some(_) => errors.push(format!(
                            "{who}: related report `{code}`: parameter `{param}` does not reference `{me}`"
                        )),
                        None => errors.push(format!(
                            "{who}: related report `{code}` has no parameter `{param}`"
                        )),
                    },
                }
            }
        }
    };
    for (code, e) in &app.catalogs {
        let who = format!("catalog `{code}`");
        let m = &e.meta;
        let names: HashSet<&str> = m
            .fields
            .iter()
            .map(|f| f.name.as_str())
            .chain(["code", "name"])
            .collect();
        for s in &m.search_by {
            let ok = s == "code"
                || s == "name"
                || m.fields.iter().any(|f| {
                    f.name == *s
                        && matches!(
                            f.kind,
                            // A composite value (an address) is searched by its presentation.
                            FieldKind::String
                                | FieldKind::Text
                                | FieldKind::Ref
                                | FieldKind::Composite
                        )
                });
            if !ok {
                errors.push(format!(
                    "{who}: searchBy `{s}` is not `code`, `name`, a text field, a composite or a reference"
                ));
            }
        }
        if let Some(p) = &m.presentation {
            match placeholders(p) {
                Ok(list) => {
                    if list.is_empty() {
                        errors.push(format!("{who}: presentation `{p}` names no field"));
                    }
                    for n in list {
                        if !names.contains(n.as_str()) {
                            errors.push(format!("{who}: presentation names unknown field `{n}`"));
                        }
                    }
                }
                Err(e) => errors.push(format!("{who}: presentation: {e}")),
            }
        }
        if let Some(o) = &m.owner {
            if o.types.is_empty() {
                errors.push(format!("{who}: owner without types"));
            }
            for t in &o.types {
                if !app.catalogs.contains_key(t) {
                    errors.push(format!("{who}: owner type `{t}` is not registered"));
                }
            }
            match m.fields.iter().find(|f| f.name == o.field) {
                Some(f)
                    if f.kind == FieldKind::Ref
                        && f.ref_kind != Some(RefKind::Document)
                        && f.ref_type.as_ref().is_some_and(|t| o.types.contains(t)) => {}
                Some(_) => errors.push(format!(
                    "{who}: owner field `{}` does not reference the owner types",
                    o.field
                )),
                None => errors.push(format!("{who}: owner field `{}` is unknown", o.field)),
            }
        }
        for r in &m.related {
            check_related(&who, code, false, r, errors);
        }
        tables_links(&who, &m.fields, &m.tables, errors);
    }
    for (code, e) in &app.documents {
        let who = format!("document `{code}`");
        for r in &e.meta.related {
            check_related(&who, code, true, r, errors);
        }
        tables_links(&who, &e.meta.fields, &e.meta.tables, errors);
    }
}

#[cfg(test)]
mod tests {
    use super::placeholders;

    #[test]
    fn placeholders_of_a_template() {
        assert_eq!(
            placeholders("{code} {name}").unwrap(),
            vec!["code".to_string(), "name".to_string()]
        );
        assert_eq!(
            placeholders("{name} ({edrpou})").unwrap(),
            vec!["name".to_string(), "edrpou".to_string()]
        );
        assert!(placeholders("{name").is_err());
        assert!(placeholders("name}").is_err());
        assert!(placeholders("{}").is_err());
    }
}
