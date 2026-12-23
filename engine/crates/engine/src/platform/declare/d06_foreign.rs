//! D06 covers a reference by a string to an object of a foreign module other than the core: a
//! module names another module's objects only through a capability (`Cap`) or an extension point.
//! It is an error of `build`, the counterpart in `build` of `cargo xtask check-deps coupling`. The
//! core here is `engine`, `print` and `regforms`, the crates a module may depend on.
//!
//! It reads the forms of the choice conditions (`field_choice`), the types of the default
//! placements, the catalogs of the catalog extensions, the documents and rules of the legal paths,
//! the types of the reference fields and the methods of the processors. The hooks on foreign
//! catalogs (`catalog_warnings`, `catalog_before_save` …) do not record their module; they are
//! extensions, which check their targets themselves.

use std::collections::BTreeSet;

use super::spaces::is_foreign;
use super::{Check, Finding, Mode, State, finding};
use crate::app::AppBuilder;
use crate::meta::FieldKind;
use crate::platform::meta::choice::ChoiceForm;
use crate::platform::meta::sections::ItemKind;

/// A reference into a foreign module: an error of `build`.
pub(crate) const MODE: Mode = Mode::Error;

/// The module path of the core's extensions (`src/accounting/extensions/`): the only place where
/// one area of the core extends a card that another area declares.
pub(crate) const CORE_EXTENSIONS: &str = "engine::accounting::extensions::";

/// The module of the type `code` (a document, a catalog or a report).
fn type_owner<'a>(b: &'a AppBuilder, code: &str) -> Option<&'a str> {
    if let Some(e) = b.documents.get(code) {
        return Some(&e.meta.module);
    }
    if let Some(e) = b.catalogs.get(code) {
        return Some(&e.meta.module);
    }
    b.reports.get(code).map(|e| e.meta.module.as_str())
}

fn item_owner<'a>(b: &'a AppBuilder, kind: ItemKind, code: &str) -> Option<&'a str> {
    match kind {
        ItemKind::Document => b.documents.get(code).map(|e| e.meta.module.as_str()),
        ItemKind::Catalog => b.catalogs.get(code).map(|e| e.meta.module.as_str()),
        ItemKind::Report => b.reports.get(code).map(|e| e.meta.module.as_str()),
    }
}

fn foreign(
    module: &str,
    kind: &str,
    code: &str,
    target: &str,
    owner: &str,
    key: String,
) -> Finding {
    finding(
        Check::D06,
        MODE,
        module,
        key,
        format!(
            "{kind} «{code}» посилається на «{target}» модуля «{owner}»: лише через Cap чи точку"
        ),
    )
}

/// The declarations `build` consumes: the choice conditions, the default placements, the
/// catalog extensions.
pub(crate) fn early(b: &AppBuilder, out: &mut Vec<Finding>) {
    for fc in &b.field_choices {
        // A condition of an extension of the documents with a capability names no type.
        if fc.by_capability {
            continue;
        }
        let owner = match ChoiceForm::parse(&fc.form) {
            None => None,
            Some(ChoiceForm::Document(t) | ChoiceForm::Catalog(t) | ChoiceForm::Report(t)) => {
                type_owner(b, &t)
            }
            // The module that registered the section of the policy.
            Some(ChoiceForm::Policy(m)) => b.slot_ref::<State>().and_then(|s| {
                s.policy_owners
                    .iter()
                    .find(|p| p.section == m)
                    .map(|p| p.module.as_str())
            }),
            Some(ChoiceForm::Register(c)) => b.info_register_modules.get(&c).map(String::as_str),
        };
        if let Some(owner) = owner
            && is_foreign(&fc.module, owner)
        {
            out.push(foreign(
                &fc.module,
                "умова вибору поля",
                &fc.field,
                &fc.form,
                owner,
                format!("field_choice:{}:{}", fc.form, fc.field),
            ));
        }
    }
    if let Some(state) = b.slot_ref::<State>() {
        for (kind, code, module) in &state.placements {
            if let Some(owner) = item_owner(b, *kind, code)
                && is_foreign(module, owner)
            {
                out.push(foreign(
                    module,
                    "розміщення в меню",
                    code,
                    code,
                    owner,
                    format!("placement:{code}"),
                ));
            }
        }
    }
    for p in &b.catalog_extensions {
        if let Some(owner) = b
            .catalogs
            .get(&p.catalog_type)
            .map(|e| e.meta.module.as_str())
            && is_foreign(&p.ext.module, owner)
        {
            out.push(foreign(
                &p.ext.module,
                "розширення довідника",
                &p.catalog_type,
                &p.catalog_type,
                owner,
                format!("catalog_extension:{}", p.catalog_type),
            ));
        }
    }
}

/// The checks over the resolved metadata.
pub(crate) fn check(b: &AppBuilder, out: &mut Vec<Finding>) {
    for (rule, docs, module) in &b.legal_paths {
        if let Some((_, owner)) = b.invariants.iter().find(|(r, _)| r.code() == rule)
            && is_foreign(module, owner)
        {
            out.push(foreign(
                module,
                "законний шлях документів",
                &docs.join(", "),
                rule,
                owner,
                format!("legal_path:{rule}"),
            ));
        }
        for d in docs {
            if let Some(owner) = b.documents.get(d).map(|e| e.meta.module.as_str())
                && is_foreign(module, owner)
            {
                out.push(foreign(
                    module,
                    "законний шлях правила",
                    rule,
                    d,
                    owner,
                    format!("legal_path:{rule}:document:{d}"),
                ));
            }
        }
    }
    // The types of the reference fields (of the form, or of the extension that added the field),
    // once per form and target.
    let state = b.slot_ref::<State>();
    let mut seen: BTreeSet<(String, String, String)> = BTreeSet::new();
    for (form, path, f) in super::d05_refs::fields(b) {
        if f.kind != FieldKind::Ref {
            continue;
        }
        let Some(t) = &f.ref_type else { continue };
        let form_key = format!("{}:{}", form.key, form.code);
        if state.is_some_and(|s| s.by_capability.contains(&(form_key, path.clone()))) {
            continue;
        }
        let module = match state {
            Some(s) => s.field_owner(form.key, form.code, &path, form.module),
            None => form.module,
        };
        if let Some(owner) = type_owner(b, t)
            && is_foreign(module, owner)
            && seen.insert((
                module.to_string(),
                format!("{}:{}", form.key, form.code),
                t.clone(),
            ))
        {
            out.push(foreign(
                module,
                form.kind,
                form.code,
                t,
                owner,
                format!("ref:{}:{}:{t}", form.key, form.code),
            ));
        }
    }
    for (code, p) in &b.processors {
        let Some(method) = &p.method else { continue };
        if let Some(r) = b.rpc.get(method)
            && is_foreign(&p.module, &r.ext().module)
        {
            out.push(foreign(
                &p.module,
                "обробка",
                code,
                method,
                &r.ext().module,
                format!("processor:{code}:method"),
            ));
        }
    }
}

/// Checks the extensions. Extending a type of the extension's own module is an error (the type
/// declares its fields and behaviour itself), and so is naming in `MOVES` a register of another
/// module than the extension's. Both are errors of `build`: the API is new and has no existing
/// violations.
///
/// The core is the exception to the first rule, but only for the extensions of
/// `src/accounting/extensions/` ([`CORE_EXTENSIONS`], the module path of the extension's type, as
/// `cargo xtask check-deps layout` enforces it). The core is one module of many areas, and an area
/// extends a card that another area declares: the tax status on the card of an organization
/// (`tax_profile`) and the typical policy of a new one (`policy`) extend the card of
/// `accounting/catalogs`, which knows neither (if the type declared them, the catalogs would depend
/// on the services above them). An extension of the core outside that folder is a finding, as for
/// any module, so new «behaviour of a card of the core from another area» can appear only there.
/// `MOVES` of the core is checked like any other.
pub(crate) fn extensions(b: &AppBuilder, out: &mut Vec<Finding>) {
    use crate::platform::extension::{ExtensionBook, ExtensionTarget};
    let Some(book) = b.slot_ref::<ExtensionBook>() else {
        return;
    };
    for e in &book.list {
        let subject = format!("extension:{}", e.name);
        if let ExtensionTarget::Catalog(code) = &e.target
            && !(e.module == super::ENGINE && e.name.starts_with(CORE_EXTENSIONS))
        {
            let own_marker = e.owner.is_some_and(|path| {
                b.module_crates
                    .get(&e.module)
                    .is_some_and(|c| crate::typed::origin::crate_of(path) == *c)
            });
            let own_type = b
                .catalogs
                .get(*code)
                .is_some_and(|c| c.meta.module == e.module);
            if own_marker || own_type {
                out.push(finding(
                    Check::D06,
                    Mode::Error,
                    &e.module,
                    subject.clone(),
                    format!(
                        "розширення «{}» розширює свій довідник «{code}»: свій тип не розширюють, \
                         його поля й поведінку оголошує сам тип",
                        e.short_name()
                    ),
                ));
            }
        }
        for r in &e.moves {
            let owner = b
                .register_modules
                .get(*r)
                .or_else(|| b.info_register_modules.get(*r));
            if let Some(owner) = owner
                && owner != &e.module
            {
                out.push(finding(
                    Check::D06,
                    Mode::Error,
                    &e.module,
                    subject.clone(),
                    format!(
                        "розширення «{}» рухає регістр «{r}» модуля «{owner}»: MOVES — лише свої \
                         регістри",
                        e.short_name()
                    ),
                ));
            }
        }
    }
}
