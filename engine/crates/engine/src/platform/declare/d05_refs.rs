//! D05: every reference by a string resolves to an object of its kind. Without the check a
//! processor with an unregistered method would be silently dropped, and a placement of an unknown
//! code, an unknown rule of `legal_path` or a choice condition on an unregistered form silently
//! skipped.
//!
//! **The mode follows the target**:
//! * [`OWN`] (an error of `build`): by its namespace, the target is the module's own or the core's
//!   (`engine`, `print`, `regforms`); a placement and a legal path name the module's own types by
//!   their contract («each module places its own types»), and a field reference without a type
//!   names nothing;
//! * [`FOREIGN`] (a report): the target is under the prefix of another module, or is the code of a
//!   type this build does not have. A module's tests build it alone, and references into the
//!   missing modules are skipped on purpose (a rule of localtax in the legal paths of cash). On the
//!   full application `server/tests/it/declarations.rs` accepts no such report, so a typo is caught
//!   there; a reference into a foreign module is D06. A contribution to a point of contribution
//!   whose owner is not in the build (a test of a module without `print` or `regforms`) is treated
//!   the same way: [`FOREIGN`], and the contribution is dropped (`AppBuilder::settle_points`,
//!   `platform/app/point.rs`).
//!
//! `build` rejects these separately, with their own texts: `basedOn`, the methods of the form
//! commands, the targets of the print forms, the registers of the calculators, the closing steps
//! and the relations, the anchors of the catalog extensions, the mirrors.

use std::collections::BTreeSet;

use super::spaces::{Spaces, mode_for};
use super::{Check, Finding, Mode, State, finding};
use crate::app::AppBuilder;
use crate::meta::{FieldKind, FieldMeta, RefKind};
use crate::platform::ledger::registers::{ANY_CATALOG, ANY_DOCUMENT};
use crate::platform::meta::choice::ChoiceForm;
use crate::platform::meta::sections::ItemKind;

/// An unresolved reference to the module's own object or to the core is an error of `build`.
pub(crate) const OWN: Mode = Mode::Error;
/// A reference into another module, or to a type this build lacks: a report.
pub(crate) const FOREIGN: Mode = Mode::Report;

/// The Ukrainian name and the key of a kind of items.
fn kind_of(kind: ItemKind) -> (&'static str, &'static str) {
    match kind {
        ItemKind::Document => ("тип документа", "document"),
        ItemKind::Catalog => ("довідник", "catalog"),
        ItemKind::Report => ("звіт", "report"),
    }
}

/// Records the module that registers a default placement (the registration keeps only the
/// kind, the code and the placement).
pub(crate) fn placement(b: &mut AppBuilder, kind: ItemKind, code: &str) {
    let module = b.current_module.clone();
    b.slot_mut::<State>()
        .placements
        .push((kind, code.to_string(), module));
}

/// Whether the build has the item `code` of `kind`.
pub(crate) fn has(b: &AppBuilder, kind: ItemKind, code: &str) -> bool {
    match kind {
        ItemKind::Document => b.documents.contains_key(code),
        ItemKind::Catalog => b.catalogs.contains_key(code),
        ItemKind::Report => b.reports.contains_key(code),
    }
}

/// The declarations `build` consumes while it resolves: the choice conditions on the fields of
/// other forms, the default placements, the processors.
pub(crate) fn early(b: &AppBuilder, spaces: &Spaces, out: &mut Vec<Finding>) {
    for fc in &b.field_choices {
        let known = match ChoiceForm::parse(&fc.form) {
            // An unparsable form is an error of `build` already («unknown form»).
            None => true,
            Some(ChoiceForm::Document(t)) => b.documents.contains_key(&t),
            Some(ChoiceForm::Catalog(t)) => b.catalogs.contains_key(&t),
            Some(ChoiceForm::Report(c)) => b.reports.contains_key(&c),
            Some(ChoiceForm::Policy(m)) => b.policy_options.iter().any(|o| o.module == m),
            Some(ChoiceForm::Register(c)) => b.info_registers.contains_key(&c),
        };
        if !known {
            out.push(finding(
                Check::D05,
                FOREIGN,
                &fc.module,
                format!("field_choice:{}:{}", fc.form, fc.field),
                format!(
                    "умова вибору поля «{}»: форма «{}» не існує",
                    fc.field, fc.form
                ),
            ));
        }
    }
    if let Some(state) = b.slot_ref::<State>() {
        for (kind, code, module) in &state.placements {
            if !has(b, *kind, code) {
                let (label, key) = kind_of(*kind);
                out.push(finding(
                    Check::D05,
                    OWN,
                    module,
                    format!("placement:{key}:{code}"),
                    format!("розміщення в меню: {label} «{code}» не існує"),
                ));
            }
        }
    }
    for (code, p) in &b.processors {
        let Some(method) = &p.method else { continue };
        if !b.rpc.contains(method) {
            out.push(finding(
                Check::D05,
                mode_for(&p.module, &spaces.rpc_owners(method)),
                &p.module,
                format!("processor:{code}:method"),
                format!("обробка «{code}»: метод «{method}» не існує"),
            ));
        }
    }
}

/// A form with fields: `(Ukrainian kind, key, code, module)`.
pub(crate) struct Form<'a> {
    pub kind: &'static str,
    pub key: &'static str,
    pub code: &'a str,
    pub module: &'a str,
}

/// Every field of every form with its path (`goods.qty`).
pub(crate) fn fields(b: &AppBuilder) -> Vec<(Form<'_>, String, &FieldMeta)> {
    let mut out = Vec::new();
    for (code, e) in &b.documents {
        let form = || Form {
            kind: "тип документа",
            key: "document",
            code,
            module: &e.meta.module,
        };
        for f in e.meta.standard_fields.iter().chain(&e.meta.fields) {
            out.push((form(), f.name.clone(), f));
        }
        for t in &e.meta.tables {
            for f in &t.fields {
                out.push((form(), format!("{}.{}", t.name, f.name), f));
            }
        }
    }
    for (code, e) in &b.catalogs {
        let form = || Form {
            kind: "довідник",
            key: "catalog",
            code,
            module: &e.meta.module,
        };
        for f in &e.meta.fields {
            out.push((form(), f.name.clone(), f));
        }
        for t in &e.meta.tables {
            for f in &t.fields {
                out.push((form(), format!("{}.{}", t.name, f.name), f));
            }
        }
    }
    for (code, e) in &b.reports {
        for f in &e.meta.params {
            let form = Form {
                kind: "звіт",
                key: "report",
                code,
                module: &e.meta.module,
            };
            out.push((form, f.name.clone(), f));
        }
    }
    let owners = b.slot_ref::<State>().map(|s| &s.policy_owners);
    for o in &b.policy_options {
        let owner = owners.and_then(|list| {
            list.iter()
                .find(|p| p.section == o.module && p.name == o.field.name)
        });
        let module = match owner {
            Some(p) => p.module.as_str(),
            None => o.module.as_str(),
        };
        let form = Form {
            kind: "розділ політики",
            key: "policy",
            code: &o.module,
            module,
        };
        out.push((form, o.field.name.clone(), &o.field));
    }
    out
}

/// Checks the reference of a field: `Some((key, text, mode))` if it does not resolve.
fn field_problem(b: &AppBuilder, path: &str, f: &FieldMeta) -> Option<(String, String, Mode)> {
    if f.kind != FieldKind::Ref {
        return None;
    }
    match f.ref_type.as_deref() {
        // The type follows the account or the kind chosen in another field.
        None if f.subconto_of.is_some() || f.ref_type_of.is_some() => None,
        None => Some((
            "refType".to_string(),
            format!("поле «{path}» — посилання без типу (refType)"),
            OWN,
        )),
        Some("document") => (f.ref_kind != Some(RefKind::Document)).then(|| {
            (
                "refKind".to_string(),
                format!("поле «{path}»: «document» без refKind DOCUMENT"),
                OWN,
            )
        }),
        Some(t) if b.documents.contains_key(t) => {
            (f.ref_kind != Some(RefKind::Document)).then(|| {
                (
                    "refKind".to_string(),
                    format!("поле «{path}»: тип документа «{t}» без refKind DOCUMENT"),
                    OWN,
                )
            })
        }
        Some(t) if b.catalogs.contains_key(t) => None,
        Some(t) => Some((
            "refType".to_string(),
            format!("тип «{t}» поля «{path}» не існує"),
            FOREIGN,
        )),
    }
}

/// The mode of the finding when a dimension of `module` has values of a type `t` that does not
/// resolve. `None` if `t` is a document or catalog type of the build, or «any» ([`ANY_DOCUMENT`],
/// [`ANY_CATALOG`]). A type without a prefix is the core's (an error); a type under a prefix
/// follows the owner of the prefix ([`mode_for`]).
fn dim_type_problem(b: &AppBuilder, spaces: &Spaces, module: &str, t: &str) -> Option<Mode> {
    if t == ANY_DOCUMENT
        || t == ANY_CATALOG
        || b.documents.contains_key(t)
        || b.catalogs.contains_key(t)
    {
        return None;
    }
    Some(match super::spaces::prefix_of(t) {
        None => OWN,
        Some(_) => mode_for(module, &spaces.own_owners(t)),
    })
}

/// The checks over the resolved metadata.
pub(crate) fn check(b: &AppBuilder, spaces: &Spaces, out: &mut Vec<Finding>) {
    // The references of the fields (from `metadata_lint`,
    // `every_reference_points_to_a_registered_type`).
    let state = b.slot_ref::<State>();
    for (form, path, f) in fields(b) {
        if let Some((what, text, mode)) = field_problem(b, &path, f) {
            let module = match state {
                Some(s) => s.field_owner(form.key, form.code, &path, form.module),
                None => form.module,
            };
            out.push(finding(
                Check::D05,
                mode,
                module,
                format!("field:{}:{}:{path}:{what}", form.key, form.code),
                format!("{} «{}»: {text}", form.kind, form.code),
            ));
        }
    }
    // The value type of a register dimension is a type of this build or an explicit «any»;
    // otherwise the panel of the movements would open a card of a catalog that does not exist
    // («Довідник не знайдено»).
    let registers = b
        .registers
        .values()
        .map(|r| ("регістр", &r.code, &r.dims, b.register_modules.get(&r.code)));
    let info = b.info_registers.values().map(|r| {
        (
            "регістр відомостей",
            &r.code,
            &r.dims,
            b.info_register_modules.get(&r.code),
        )
    });
    for (kind, code, dims, module) in registers.chain(info) {
        // saturate: every register records its module on registration (`register_modules`); one
        // without it would still be checked, only its finding would name no module
        let module = module.map(String::as_str).unwrap_or_default();
        for d in dims {
            let Some(t) = d.ref_type.as_deref() else {
                continue;
            };
            if let Some(mode) = dim_type_problem(b, spaces, module, t) {
                out.push(finding(
                    Check::D05,
                    mode,
                    module,
                    format!("register:{code}:{}:refType", d.name),
                    format!(
                        "{kind} «{code}»: тип «{t}» виміру «{}» не існує (будь-який документ — «{ANY_DOCUMENT}», будь-який довідник — «{ANY_CATALOG}»)",
                        d.name
                    ),
                ));
            }
        }
    }
    // The catalog that holds the values of a subconto kind.
    for k in b.subconto_kinds.values() {
        let Some(t) = &k.ref_type else { continue };
        if !b.catalogs.contains_key(t) && !b.documents.contains_key(t) {
            // Every subconto kind claims its code (`AppBuilder::subconto_kind`).
            let Some(module) = super::d02_unique::claimant(b, "subconto", &k.code) else {
                continue;
            };
            out.push(finding(
                Check::D05,
                FOREIGN,
                module,
                format!("subconto:{}:refType", k.code),
                format!("вид аналітики «{}»: довідник «{t}» не існує", k.code),
            ));
        }
    }
    // The methods of the commands (from `metadata_lint`, `commands_are_complete_and_callable`); the
    // form commands of a document have their check of `build` already.
    let mut actions = Vec::new();
    for (code, e) in &b.documents {
        let commands: BTreeSet<&str> = e.meta.commands.iter().map(|c| c.method.as_str()).collect();
        for a in e
            .meta
            .actions
            .iter()
            .filter(|a| !commands.contains(a.method.as_str()))
        {
            actions.push(("тип документа", "document", code, &e.meta.module, a));
        }
    }
    for (code, e) in &b.catalogs {
        for a in &e.meta.actions {
            actions.push(("довідник", "catalog", code, &e.meta.module, a));
        }
    }
    for (code, p) in &b.processors {
        for a in &p.actions {
            actions.push(("обробка", "processor", code, &p.module, a));
        }
    }
    for (kind, key, code, module, a) in actions {
        if !b.rpc.contains(&a.method) {
            out.push(finding(
                Check::D05,
                mode_for(module, &spaces.rpc_owners(&a.method)),
                module,
                format!("action:{key}:{code}:{}", a.id),
                format!(
                    "{kind} «{code}»: метод «{}» команди «{}» не існує",
                    a.method, a.id
                ),
            ));
        }
    }
    // The legal paths: the rule and the documents (`integrity::Registry` skipped an unknown rule).
    let rules: BTreeSet<&str> = b.invariants.iter().map(|(r, _)| r.code()).collect();
    for (rule, docs, module) in &b.legal_paths {
        if !rules.contains(rule.as_str()) {
            out.push(finding(
                Check::D05,
                mode_for(module, &spaces.rule_owners(rule)),
                module,
                format!("legal_path:{rule}"),
                format!(
                    "законний шлях документів «{}»: правило «{rule}» не існує",
                    docs.join(", ")
                ),
            ));
        }
        for d in docs
            .iter()
            .filter(|d| !b.documents.contains_key(d.as_str()))
        {
            out.push(finding(
                Check::D05,
                OWN,
                module,
                format!("legal_path:{rule}:document:{d}"),
                format!("законний шлях правила «{rule}»: тип документа «{d}» не існує"),
            ));
        }
    }
    // The sets of reference data the seeders read (`Seed::reading`).
    for s in &b.seeders {
        // saturate: every seeder records its module on registration (`declare::seeder`); one
        // without it would still be checked, only its finding would name no module
        let module = super::d02_unique::claimant(b, "seeder", &s.name).unwrap_or_default();
        for code in s.reads_sets {
            if !b.hooks.reference_sets.iter().any(|(d, _)| d.code == *code) {
                out.push(finding(
                    Check::D05,
                    mode_for(module, &spaces.own_owners(code)),
                    module,
                    format!("seeder:{}:set:{code}", s.name),
                    format!(
                        "початкове заповнення «{}»: набір довідкових даних «{code}» не існує",
                        s.name
                    ),
                ));
            }
        }
    }
    // The calculation rules of the use cases (`Command::RULES`).
    let calc_rules = b.slot_ref::<crate::platform::explain::rules::CalcRuleRegistry>();
    for r in b.rpc.iter() {
        for code in &r.ext().calc_rules {
            if calc_rules.and_then(|c| c.get(code)).is_none() {
                out.push(finding(
                    Check::D05,
                    mode_for(&r.ext().module, &spaces.own_owners(code)),
                    &r.ext().module,
                    format!("method:{}:rule:{code}", r.name()),
                    format!("метод «{}»: правило розрахунку «{code}» не існує", r.name()),
                ));
            }
        }
    }
}

/// Checks the references of the extensions: the target catalog, the owner's fields in `GUARDS` and
/// `FILLS` (fields of the card, or of the capability's view, which every type with the capability
/// has), and the registers in `MOVES` (they belong to the extension's module: another module's
/// register is D06). Every extension target is the core's or a capability, so an unresolved
/// reference is an error ([`OWN`]). Anchors and field names are checked where they are merged
/// («placed next to unknown field»).
pub(crate) fn extensions(b: &AppBuilder, out: &mut Vec<Finding>) {
    use crate::platform::extension::{ExtensionBook, ExtensionTarget};
    let Some(book) = b.slot_ref::<ExtensionBook>() else {
        return;
    };
    for e in &book.list {
        let subject = format!("extension:{}", e.name);
        let mut refuse = |what: String| {
            out.push(finding(
                Check::D05,
                OWN,
                &e.module,
                subject.clone(),
                format!("розширення «{}» ({}): {what}", e.short_name(), e.target),
            ));
        };
        // The owner's fields that the extension may name.
        let owner_fields: Option<Vec<String>> = match &e.target {
            ExtensionTarget::Catalog(code) => b.catalogs.get(*code).map(|c| {
                c.meta
                    .fields
                    .iter()
                    .map(|f| f.name.clone())
                    .filter(|n| !e.fields.contains(&n.as_str()))
                    .collect()
            }),
            ExtensionTarget::Capability(_) => {
                e.view.map(|v| v().into_iter().map(|f| f.name).collect())
            }
        };
        let Some(owner_fields) = owner_fields else {
            refuse("довідник-ціль не існує".to_string());
            continue;
        };
        let card = matches!(e.target, ExtensionTarget::Catalog(_));
        for g in &e.guards {
            if !owner_fields.iter().any(|f| f == g) {
                refuse(format!("поле власника «{g}» з GUARDS не існує"));
            }
        }
        for f in &e.fills {
            if e.fields.contains(f) {
                refuse(format!("поле «{f}» з FILLS — власне поле розширення"));
            } else if !(owner_fields.iter().any(|o| o == f) || (card && *f == "code")) {
                refuse(format!("поле власника «{f}» з FILLS не існує"));
            }
        }
        for r in &e.moves {
            if card {
                refuse(format!(
                    "регістр «{r}» з MOVES: картку не проводять, рухів у неї немає"
                ));
            } else if !b.registers.contains_key(*r) && !b.info_registers.contains_key(*r) {
                refuse(format!("регістр «{r}» з MOVES не існує"));
            }
        }
    }
}
