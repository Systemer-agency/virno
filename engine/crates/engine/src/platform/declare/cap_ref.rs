//! D05: a reference by a capability names one type. A `FieldMeta::document_ref_with` / `CapRef<C>`
//! field gets the `refType` of one document type. If two types in the build had the capability, the
//! reference would be the one registered first, and the field's type, its `related` and the data a
//! module writes into it would follow the order of the modules. So `build` rejects this with an
//! error that names the types, the same in every order. The way out is a narrower capability that
//! only the wanted type declares (`Cap::GoodsReceipt`, `Cap::StoreReceipt`).
//!
//! A reference to a catalog of another module by its capability (`FieldMeta::catalog_ref_with`,
//! `CapRef<C>` of a catalog marker; the natural-loss norm of a retail write-off names the catalog
//! of `mod-inventory`) follows the same rule and has no «any catalog» to fall back to: a capability
//! that no catalog type of the application declares is also a D05 error.
//!
//! **A link to a document by a capability** (`Link<K, ByCap<C>>`) is not such a reference: it names
//! every document type with the capability (`refTypes`, `App::build`), so two types are not an
//! error. «Документ надходження» of an incoming tax invoice accepts every purchase.
//!
//! Consumers that want every type of a capability (a query with `documents_with`, «на підставі»
//! with `based_on_capability`, a writer's registers with `document_moves`, a document extension)
//! take a list, not a single reference, and stay as they are.

use super::{Check, Mode, State, finding};
use crate::app::AppBuilder;

/// The reference would follow the order of the modules: an error of `build`.
pub(crate) const MODE: Mode = Mode::Error;

/// `build` calls this before it resolves the references by a capability
/// (`AppBuilder::resolve_capability_refs`), once every type and extension field is registered.
pub(crate) fn check(b: &mut AppBuilder) {
    let mut out = Vec::new();
    let state = b.slot_ref::<State>();
    for (form, path, f) in super::d05_refs::fields(b) {
        let Some(cap) = &f.ref_capability else {
            continue;
        };
        // A link by a capability names every type that has it.
        if f.link.is_some() && f.ref_kind == Some(crate::meta::RefKind::Document) {
            continue;
        }
        let module = match state {
            Some(s) => s.field_owner(form.key, form.code, &path, form.module),
            None => form.module,
        };
        let catalog = match f.ref_kind {
            Some(crate::meta::RefKind::Document) => false,
            Some(crate::meta::RefKind::Catalog) | None => true,
        };
        let mut types = if catalog {
            b.catalogs_with(cap.clone())
        } else {
            b.documents_with(cap.clone())
        };
        if catalog && types.is_empty() {
            // A catalog reference has no «any catalog» to fall back to.
            out.push(finding(
                Check::D05,
                MODE,
                module,
                format!("field:{}:{}:{path}:refCapability", form.key, form.code),
                format!(
                    "{} «{}»: поле «{path}» — посилання за можливістю «{cap}»: її не має жоден \
                     довідник застосунку",
                    form.kind, form.code
                ),
            ));
            continue;
        }
        if types.len() < 2 {
            continue;
        }
        // So the text is the same whatever the order of the modules.
        types.sort();
        let list = types
            .iter()
            .map(|t| format!("«{t}»"))
            .collect::<Vec<_>>()
            .join(", ");
        let what = if catalog {
            "довідників"
        } else {
            "документів"
        };
        out.push(finding(
            Check::D05,
            MODE,
            module,
            format!("field:{}:{}:{path}:refCapability", form.key, form.code),
            format!(
                "{} «{}»: поле «{path}» — посилання за можливістю «{cap}» неоднозначне: її мають \
                 типи {what} {list}, а посилання веде на один тип; оголосіть вужчу \
                 можливість, яку має лише потрібний тип",
                form.kind, form.code
            ),
        ));
    }
    let state = b.slot_mut::<State>();
    for f in out {
        state.findings.push(f);
    }
}
