//! D02: a code is unique in its namespace. Without the check a second subconto kind with the same
//! code would silently replace the first.
//!
//! Most registrations check for a repeat themselves (the verbs of `platform/app/builder.rs`, the
//! aggregates of the typed types, the specs of report variants) and report it with [`twice`], in
//! the template of the check. Those that do not (subconto kinds, negative floors of registers,
//! typed bodies of documents) [`claim`] the code: a second claim is a finding, and the first
//! registration stays.

use super::{Check, Mode, State, push};
use crate::app::AppBuilder;

/// A code declared twice is an error of `build`.
pub(crate) const MODE: Mode = Mode::Error;

/// The Ukrainian name of a kind of codes, in the accusative of «… оголошено двічі».
fn kind_of(key: &str) -> &'static str {
    match key {
        "subconto" => "вид аналітики",
        "negative_floor" => "нижню межу залишку регістру",
        "typed_document" => "типізоване тіло документа",
        "migration_id" => "ідентифікатор міграції",
        "point" => "точку внеску",
        "extension" => "розширення",
        "access_kind" => "вид об'єкта прав",
        _ => "код",
    }
}

/// The `build` error for a registration that checks repeats itself (D02): `module` registered
/// `code` of `kind` a second time. `kind` is in the accusative, as «… оголошено двічі» needs («тип
/// документа»). `first` is the module of the first registration, if the registration keeps it.
pub(crate) fn twice(module: &str, kind: &str, code: &str, first: Option<&str>) -> String {
    match first {
        Some(first) => format!(
            "{} [{module}] {kind} «{code}» оголошено двічі: модулями «{first}» і «{module}»",
            Check::D02.code()
        ),
        None => format!(
            "{} [{module}] {kind} «{code}» оголошено двічі",
            Check::D02.code()
        ),
    }
}

/// Claims `code` of the kind `key` (`subconto`) for the module being registered; `false` with a
/// finding when a registration has claimed it already.
pub(crate) fn claim(b: &mut AppBuilder, key: &'static str, code: &str) -> bool {
    let kind = kind_of(key);
    let module = b.current_module.clone();
    let claims = &mut b.slot_mut::<State>().claims;
    let first = match claims.get(&(key, code.to_string())) {
        Some(first) => first.clone(),
        None => {
            claims.insert((key, code.to_string()), module);
            return true;
        }
    };
    push(
        b,
        Check::D02,
        MODE,
        format!("{key}:{code}"),
        format!("{kind} «{code}» оголошено двічі: модулями «{first}» і «{module}»"),
    );
    false
}

/// Records that the module being registered owns `code` of the kind `key`, for a registration that
/// checks repeats itself (a seeder). The other checks read the owner through [`claimant`].
pub(crate) fn owner(b: &mut AppBuilder, key: &'static str, code: &str) {
    let module = b.current_module.clone();
    b.slot_mut::<State>()
        .claims
        .entry((key, code.to_string()))
        .or_insert(module);
}

/// The module that claimed `code` of the kind `key`.
pub(crate) fn claimant<'a>(b: &'a AppBuilder, key: &'static str, code: &str) -> Option<&'a str> {
    b.slot_ref::<State>()?
        .claims
        .get(&(key, code.to_string()))
        .map(String::as_str)
}

/// Object kinds of the journal of changes ([`crate::Manifest::audit_entities`]). Declaring again a
/// code of the core's ([`crate::audit::AuditEntity`]) or of another module's is a `build` error:
/// the journal and the feed could not tell whose objects a record names.
pub(crate) fn audit_entities(b: &AppBuilder, out: &mut Vec<super::Finding>) {
    let mut seen: Vec<(&'static str, &'static str)> = crate::audit::AuditEntity::ALL
        .iter()
        .map(|e| (e.code(), "engine"))
        .collect();
    for m in &b.manifests {
        for e in &m.audit_entities {
            match seen.iter().find(|(code, _)| *code == e.code()) {
                Some((_, first)) => out.push(super::finding(
                    Check::D02,
                    MODE,
                    m.code,
                    format!("audit_entity:{}", e.code()),
                    format!(
                        "вид об'єкта журналу змін «{}» оголошено двічі: модулями «{first}» і «{}»",
                        e.code(),
                        m.code
                    ),
                )),
                None => seen.push((e.code(), m.code)),
            }
        }
    }
}

/// Two extensions that fill the same field of the same type (`FILLS`) are a `build` error: which
/// one fills it first must not depend on the order of the modules.
pub(crate) fn extensions(b: &AppBuilder, out: &mut Vec<super::Finding>) {
    use crate::platform::extension::{ExtensionBook, ExtensionTarget};
    let Some(book) = b.slot_ref::<ExtensionBook>() else {
        return;
    };
    // (type, field) → the first extension that fills it
    let mut seen: std::collections::HashMap<(String, &'static str), (&str, &str)> =
        std::collections::HashMap::new();
    for e in &book.list {
        let types: Vec<String> = match &e.target {
            ExtensionTarget::Catalog(code) => vec![(*code).to_string()],
            ExtensionTarget::Capability(cap) => b.documents_with(cap.clone()),
        };
        for t in types {
            for f in &e.fills {
                match seen.get(&(t.clone(), *f)) {
                    None => {
                        seen.insert((t.clone(), *f), (e.short_name(), e.module.as_str()));
                    }
                    Some((first, _)) => out.push(super::finding(
                        Check::D02,
                        MODE,
                        &e.module,
                        format!("fills:{t}:{f}"),
                        format!(
                            "поле «{f}» типу «{t}» заповнюють розширення «{first}» і «{}»",
                            e.short_name()
                        ),
                    )),
                }
            }
        }
    }
}

/// Whether one code is the other or under it (an account and its sub-accounts, a prefix of codes
/// and a longer one).
fn nested(a: &str, b: &str) -> bool {
    a.starts_with(b) || b.starts_with(a)
}

/// D02: two modules patch one account of the standard chart (the account itself or one under it).
/// Patches apply in the order of the contributions, so the order of the account's subconto would
/// follow the order of the modules. The patches of one module apply in its own order.
pub(crate) fn chart_patches(
    items: &[crate::platform::app::Contribution<crate::platform::ledger::accounts::ChartPatch>],
    out: &mut super::Findings,
) {
    for (i, c) in items.iter().enumerate() {
        let account = c.item().account();
        let Some(first) = items[..i]
            .iter()
            .find(|x| x.module() != c.module() && nested(x.item().account(), account))
        else {
            continue;
        };
        let other = first.item().account();
        let whose = if other == account {
            String::new()
        } else {
            format!(" (рахунок «{other}»)")
        };
        out.add(
            Check::D02,
            c.module(),
            format!("chart_patch:{account}"),
            format!(
                "латку плану рахунків на рахунок «{account}» оголошено двічі: модулями «{}»{whose} \
                 і «{}»: порядок аналітики рахунку залежав би від порядку модулів",
                first.module(),
                c.module()
            ),
        );
    }
}

/// D02: two families of parameter codes with nested prefixes (`NormFamilies`). A code under both
/// would be described by the family of whichever module registered first. A family describes only
/// the codes under its prefix (`NormFamily::describe`).
pub(crate) fn norm_families(
    items: &[crate::platform::app::Contribution<crate::platform::app::NormFamily>],
    out: &mut super::Findings,
) {
    for (i, c) in items.iter().enumerate() {
        let prefix = c.item().prefix;
        let Some(first) = items[..i].iter().find(|x| nested(x.item().prefix, prefix)) else {
            continue;
        };
        out.add(
            Check::D02,
            c.module(),
            format!("norm_family:{prefix}"),
            format!(
                "сімейство кодів норм «{prefix}…» оголошено двічі: модулями «{}» («{}…») і \
                 «{}»: код під обома префіксами впізнають два сімейства",
                first.module(),
                first.item().prefix,
                c.module()
            ),
        );
    }
}
