//! Checks of the [`crate::ModuleBuilder`] verbs: what a verb or a handle says about an object of
//! the module must be about that object. The API is new and has no existing violations, so every
//! finding here is [`Mode::Error`] from the start.
//!
//! * `.typed::<K>()` on a handle: the marker names the type of the handle (D02);
//! * `.print(f)` on a handle: the form has that one target (D05);
//! * `.mirror(m)` on a register: the mirror is of that register (D05);
//! * `.legal_path_of(rule, cap)` on a register: the rule is a rule of that register's mirror (D05);
//! * `m.print_form(f)`: every target is a type or a report of the module or of the core (a module's
//!   form may print a core document: «Довідка про закриття місяця» of closing, or the act of
//!   payroll's vacation reserve inventory on `month_closing`); a target of another module is D06,
//!   `Any*` is D05 (the generic forms of every document or report are the core's,
//!   `CoreBuilder::print_form`);
//! * `m.menu(Menu::place(..))`: the placed object is the module's. A type of the core is D05 (its
//!   place in a section of the module is an attribute of the module's extension of it), an object
//!   of another module is D06.
//!
//! `build` checks the last two once every module has registered.

use super::{CORE_MODULES, Check, Finding, Mode, finding, push};
use crate::app::AppBuilder;
use crate::platform::meta::sections::ItemKind;
use crate::platform::print::{PrintFormMeta, PrintTarget};

/// Every finding of the verbs fails `build`.
pub(crate) const MODE: Mode = Mode::Error;

/// How a target of a print form is named in a finding.
fn target_text(t: &PrintTarget) -> String {
    match t {
        PrintTarget::Document(d) => format!("тип документа «{d}»"),
        PrintTarget::Report(r) => format!("звіт «{r}»"),
        PrintTarget::Catalog(c) => format!("довідник «{c}»"),
        PrintTarget::AnyDocument => "усі документи".to_string(),
        PrintTarget::AnyReport => "усі звіти".to_string(),
    }
}

/// Checks `.typed::<K>()` on the handle of the type `code` (`kind` is «тип документа» or
/// «довідник»). Returns `false` and adds a D02 finding if the marker belongs to another code.
pub(crate) fn marker<K: crate::typed::Kind>(b: &mut AppBuilder, code: &str, kind: &str) -> bool {
    if K::CODE == code {
        return true;
    }
    let marker = std::any::type_name::<K>();
    push(
        b,
        Check::D02,
        MODE,
        format!("marker:{code}"),
        format!("{kind} «{code}»: маркер «{marker}» має код «{}»", K::CODE),
    );
    false
}

/// `.print(f)` on the handle of `target`: `false` with a finding D05 when the form has other
/// targets (a form of several targets is declared with `m.print_form(f)`).
pub(crate) fn single_target(
    b: &mut AppBuilder,
    meta: &PrintFormMeta,
    target: &PrintTarget,
) -> bool {
    if meta.targets.len() == 1 && meta.targets.first() == Some(target) {
        return true;
    }
    let targets: Vec<String> = meta.targets.iter().map(target_text).collect();
    push(
        b,
        Check::D05,
        MODE,
        format!("print_form:{}:target", meta.code),
        format!(
            "друкована форма «{}»: `.print` оголошує форму лише для «{}», а цілі форми — {}",
            meta.code,
            target_text(target),
            targets.join(", ")
        ),
    );
    false
}

/// `.mirror(m)` on the handle of the register `code`: `false` with a finding D05 when the mirror
/// is of the register `register`.
pub(crate) fn mirror_of(b: &mut AppBuilder, code: &str, register: &str) -> bool {
    if code == register {
        return true;
    }
    push(
        b,
        Check::D05,
        MODE,
        format!("mirror:{code}"),
        format!("регістр «{code}»: дзеркало оголошено для регістру «{register}»"),
    );
    false
}

/// `.legal_path_of(rule, ..)` on the handle of the register `code`: `false` with a finding D05
/// when `rule` is not a rule of the mirror declared for that register.
pub(crate) fn rule_of_mirror(b: &mut AppBuilder, code: &str, rule: &str) -> bool {
    use crate::platform::integrity::Invariant;
    let of_mirror = b
        .mirrors
        .iter()
        .filter(|m| m.register == code)
        .any(|m| m.rules().iter().any(|r| r.code() == rule));
    if of_mirror {
        return true;
    }
    push(
        b,
        Check::D05,
        MODE,
        format!("legal_path_of:{code}:{rule}"),
        format!("регістр «{code}»: правило «{rule}» не є правилом його дзеркала"),
    );
    false
}

/// The print forms declared with `m.print_form(f)`: `(form, module)`.
#[derive(Default)]
pub(crate) struct OwnForms(pub Vec<(String, String)>);

/// `m.print_form(f)` registered the form `form`: `build` checks its targets ([`check`]).
pub(crate) fn own_targets(b: &mut AppBuilder, form: &str) {
    let module = b.current_module.clone();
    b.slot_mut::<OwnForms>().0.push((form.to_string(), module));
}

/// The places declared with `m.menu(Menu::place(..))`: `(kind, code, module)`.
#[derive(Default)]
pub(crate) struct OwnPlaces(pub Vec<(ItemKind, String, String)>);

/// `m.menu(Menu::place(item, ..))` placed `item`: `build` checks it is the module's ([`check`]).
pub(crate) fn own_place(b: &mut AppBuilder, kind: ItemKind, code: &str) {
    let module = b.current_module.clone();
    b.slot_mut::<OwnPlaces>()
        .0
        .push((kind, code.to_string(), module));
}

/// The module that registered the item `code` of `kind`, if the build has it.
fn owner_of<'a>(b: &'a AppBuilder, kind: ItemKind, code: &str) -> Option<&'a str> {
    match kind {
        ItemKind::Document => b.documents.get(code).map(|e| e.meta.module.as_str()),
        ItemKind::Catalog => b.catalogs.get(code).map(|e| e.meta.module.as_str()),
        ItemKind::Report => b.reports.get(code).map(|e| e.meta.module.as_str()),
    }
}

/// Checks that the targets of `m.print_form(f)` are the module's own or the core's, never `Any*`,
/// and that `Menu::place` places only the module's own objects.
pub(crate) fn check(b: &AppBuilder, out: &mut Vec<Finding>) {
    if let Some(forms) = b.slot_ref::<OwnForms>() {
        for (form, module) in &forms.0 {
            let Some(entry) = b.print_forms.get(form) else {
                continue;
            };
            for t in &entry.meta.targets {
                let subject = format!("print_form:{form}:target");
                let owner = match t {
                    PrintTarget::Document(d) => owner_of(b, ItemKind::Document, d),
                    PrintTarget::Report(r) => owner_of(b, ItemKind::Report, r),
                    PrintTarget::Catalog(c) => owner_of(b, ItemKind::Catalog, c),
                    PrintTarget::AnyDocument | PrintTarget::AnyReport => {
                        out.push(finding(
                            Check::D05,
                            MODE,
                            module,
                            subject,
                            format!(
                                "друкована форма «{form}»: ціль «{}» — форма всіх документів чи \
                                 звітів належить ядру (`CoreBuilder::print_form`)",
                                target_text(t)
                            ),
                        ));
                        continue;
                    }
                };
                // `build` reports a missing target as a separate error («… is not registered»)
                let Some(owner) = owner else { continue };
                // The module's own object, or an object of the core that it may name.
                if owner == module || CORE_MODULES.contains(&owner) {
                    continue;
                }
                out.push(finding(
                    Check::D06,
                    MODE,
                    module,
                    subject,
                    format!(
                        "друкована форма «{form}» посилається на «{}» модуля «{owner}»: лише \
                         через Cap чи точку",
                        target_text(t)
                    ),
                ));
            }
        }
    }
    if let Some(places) = b.slot_ref::<OwnPlaces>() {
        for (kind, code, module) in &places.0 {
            // A missing object is a finding D05 of the placements already.
            let Some(owner) = owner_of(b, *kind, code) else {
                continue;
            };
            if owner == module {
                continue;
            }
            let what = match kind {
                ItemKind::Document => format!("тип документа «{code}»"),
                ItemKind::Catalog => format!("довідник «{code}»"),
                ItemKind::Report => format!("звіт «{code}»"),
            };
            let subject = format!("menu_place:{code}");
            if CORE_MODULES.contains(&owner) {
                out.push(finding(
                    Check::D05,
                    MODE,
                    module,
                    subject,
                    format!(
                        "розміщення в меню: {what} — не об'єкт модуля; місце об'єкта ядра в \
                         розділі модуля оголошує розширення модуля (`Extension::declare`)"
                    ),
                ));
            } else {
                out.push(finding(
                    Check::D06,
                    MODE,
                    module,
                    subject,
                    format!("розміщення в меню: {what} модуля «{owner}» — лише свої об'єкти"),
                ));
            }
        }
    }
}
