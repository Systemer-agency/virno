//! The permission parts of checks D02, D03, D05, D06 and D13, in one file because they all read one
//! result: the catalog of permissions ([`crate::platform::access::catalog`]). The step that builds
//! it finds what does not resolve while resolving it; the finding texts are here ([`twice`],
//! [`cycle`], [`unresolved`], [`foreign`]).
//!
//! * **D02**: codes of special permissions, bricks and seed roles are unique, bricks form no cycle,
//!   and no kind of object is declared twice (`CoreBuilder::access_kind`).
//! * **D03**: a module's codes of special permissions, bricks and roles are in the module's
//!   namespace (`cash.limit`, `production.accountant`); the core's codes have none.
//! * **D05**: a part names a registered object, an action from its exact catalog, and a declared
//!   special permission, brick, role or section; `restricted_run` only on a processor with `RUN`.
//!   The mode follows the target, as in [`super::d05_refs`]: a section or object of a module
//!   missing from the build is only reported.
//! * **D06**: a module's part names another module's object only through a capability or a section
//!   of the core; a [`crate::platform::access::Grant`] adds what is not the module's own.
//! * **D13**: every object in the catalog is given by some brick (a restricted one, by a brick that
//!   a contribution names); every standard command of a type has the permission for its action;
//!   every menu item has a permission; the brick `base` has no action that writes the books.
//!   Findings on the core's objects are reports, not errors, because a test application without the
//!   modules lacks the placements the modules give the core's cards; on the full application
//!   `server/tests/it/declarations.rs` accepts none.

use std::collections::{BTreeMap, HashSet};

use super::spaces::{Spaces, list};
use super::{CORE_MODULES, Check, Finding, Mode, finding};
use crate::app::AppBuilder;
use crate::meta::{CommandMeta, StandardCommand};
use crate::platform::access::catalog::Built;
use crate::platform::access::points::{Bricks, RoleSeeds, Specials};
use crate::platform::access::{CatAction, DocAction, PermCode};
use crate::platform::meta::sections::ProcessorGrant;

/// A code declared twice, a cycle: an error of `build`.
pub(crate) const UNIQUE: Mode = Mode::Error;
/// A code outside the namespace of the module: an error of `build`.
pub(crate) const NAMESPACE: Mode = Mode::Error;
/// A foreign object in a part of a module: an error of `build`.
pub(crate) const FOREIGN: Mode = Mode::Error;
/// An unmet obligation of a module is a `build` error.
pub(crate) const OBLIGATION: Mode = Mode::Error;
/// An unmet obligation of the core is only a report (see the module doc).
pub(crate) const CORE_OBLIGATION: Mode = Mode::Report;

/// D02: `module` declared `code` of `kind` («цеглинку», in the accusative) a second time.
pub(crate) fn twice(module: &str, kind: &str, code: &str, first: &str) -> Finding {
    finding(
        Check::D02,
        UNIQUE,
        module,
        format!("access:{code}"),
        format!("{kind} «{code}» оголошено двічі: модулями «{first}» і «{module}»"),
    )
}

/// D02: a cycle of `what` («цеглинок»): `path` ends where it starts.
pub(crate) fn cycle(module: &str, what: &str, path: &[String]) -> Finding {
    finding(
        Check::D02,
        UNIQUE,
        module,
        format!("access:cycle:{}", path.join(":")),
        format!("цикл {what}: {}", path.join(" → ")),
    )
}

/// D05: `what` of `module` names `reference`, which does not resolve: `why`.
pub(crate) fn unresolved(
    module: &str,
    what: &str,
    reference: &str,
    why: &str,
    mode: Mode,
) -> Finding {
    finding(
        Check::D05,
        mode,
        module,
        format!("access:{what}:{reference}"),
        format!("{what}: «{reference}» — {why}"),
    )
}

/// D06: `what` of `module` names `reference` of the module `other`.
pub(crate) fn foreign(
    module: &str,
    what: &str,
    reference: &str,
    other: &str,
    own_only: bool,
) -> Finding {
    let body = if own_only {
        if other.is_empty() {
            format!("{what} додає «{reference}», а внесок додає лише свої об'єкти")
        } else {
            format!("{what} додає «{reference}» модуля «{other}»: внесок додає лише свої об'єкти")
        }
    } else {
        format!(
            "{what} посилається на «{reference}» модуля «{other}»: чужий документ — лише за \
             можливістю (Cap), розділ — лише розділ ядра"
        )
    };
    finding(
        Check::D06,
        FOREIGN,
        module,
        format!("access:{what}:{reference}"),
        body,
    )
}

/// The Ukrainian name of a kind of the catalog.
fn kind_label(kind: &str) -> &str {
    match kind {
        "document" => "тип документа",
        "catalog" => "довідник",
        "report" => "звіт",
        "processor" => "обробка",
        "special" => "спеціальне право",
        other => other,
    }
}

/// The permission action that a standard command requires.
fn action_of(c: StandardCommand) -> &'static str {
    match c {
        StandardCommand::Create | StandardCommand::Copy => "CREATE",
        StandardCommand::Edit => "EDIT",
        StandardCommand::MarkDeletion => "MARK_DELETION",
        StandardCommand::Post => "POST",
        StandardCommand::Unpost => "UNPOST",
        StandardCommand::Print => "PRINT",
    }
}

/// The action on a document type a standard command needs.
fn doc_action(c: StandardCommand) -> DocAction {
    match c {
        StandardCommand::Create | StandardCommand::Copy => DocAction::Create,
        StandardCommand::Edit => DocAction::Edit,
        StandardCommand::MarkDeletion => DocAction::MarkDeletion,
        StandardCommand::Post => DocAction::Post,
        StandardCommand::Unpost => DocAction::Unpost,
        StandardCommand::Print => DocAction::Print,
    }
}

/// The action on a catalog type that a standard command requires. `None` for posting, which
/// catalogs do not have.
fn cat_action(c: StandardCommand) -> Option<CatAction> {
    match c {
        StandardCommand::Create | StandardCommand::Copy => Some(CatAction::Create),
        StandardCommand::Edit => Some(CatAction::Edit),
        StandardCommand::MarkDeletion => Some(CatAction::MarkDeletion),
        StandardCommand::Print => Some(CatAction::Print),
        StandardCommand::Post | StandardCommand::Unpost => None,
    }
}

/// The checks over the built catalog (D03, D05 of `restricted_run`, D13).
pub(crate) fn check(b: &AppBuilder, spaces: &Spaces, out: &mut Vec<Finding>) {
    namespaces(b, spaces, out);
    let Some(built) = b.slot_ref::<Built>() else {
        return;
    };
    let catalog = &built.0;
    let of_tests = |module: &str| b.manifests.iter().any(|m| m.code == module && m.of_tests);
    // D05: restricted_run on a processor without RUN
    for p in b.processors.values() {
        if p.grant() == ProcessorGrant::RestrictedRun
            && catalog
                .index(&PermCode::processor(
                    &p.code,
                    crate::platform::access::ProcAction::Run,
                ))
                .is_none()
        {
            out.push(finding(
                Check::D05,
                super::d05_refs::OWN,
                p.module(),
                format!("access:processor:{}:restricted_run", p.code),
                format!(
                    "обробка «{}»: закритий запуск, але в неї немає дії RUN (жоден метод обробки \
                     не записує)",
                    p.code
                ),
            ));
        }
    }
    // D13: every object is given by some brick
    let mut given: HashSet<usize> = HashSet::new();
    for brick in catalog.bricks() {
        given.extend(catalog.brick_indices(brick).iter().copied());
    }
    let restricted = |kind: &str, code: &str| -> bool {
        let marks = b.slot_ref::<crate::platform::access::catalog::Marks>();
        let item = match kind {
            "document" => Some(crate::platform::meta::sections::ItemKind::Document),
            "catalog" => Some(crate::platform::meta::sections::ItemKind::Catalog),
            "report" => Some(crate::platform::meta::sections::ItemKind::Report),
            _ => None,
        };
        match (kind, item) {
            ("processor", _) => b
                .processors
                .get(code)
                .is_some_and(|p| p.grant() == ProcessorGrant::Restricted),
            (_, Some(item)) => {
                marks.is_some_and(|m| m.restricted.contains(&(item, code.to_string())))
            }
            _ => false,
        }
    };
    let mut objects: BTreeMap<(&str, &str), (bool, &str)> = BTreeMap::new();
    for (i, p) in catalog.perms().enumerate() {
        let e = objects
            .entry((p.kind.as_str(), p.object.as_str()))
            .or_insert((false, p.module.as_str()));
        e.0 |= given.contains(&i);
    }
    for ((kind, code), (reached, module)) in objects {
        if reached || of_tests(module) || module.is_empty() {
            continue;
        }
        let mode = if CORE_MODULES.contains(&module) {
            CORE_OBLIGATION
        } else {
            OBLIGATION
        };
        let body = if restricted(kind, code) {
            format!(
                "{} «{code}»: закритий, але жодна цеглинка його не дає — внесок у access::Grants",
                kind_label(kind)
            )
        } else {
            format!(
                "{} «{code}»: жодна цеглинка не дає прав на нього — розмістіть його в розділі \
                 меню або дайте внеском у access::Grants",
                kind_label(kind)
            )
        };
        out.push(finding(
            Check::D13,
            mode,
            module,
            format!("access:{kind}:{code}"),
            body,
        ));
    }
    // D13: every standard command has the permission action it needs
    let commands = |kind: &'static str,
                    code: &str,
                    module: &str,
                    actions: &[CommandMeta],
                    out: &mut Vec<Finding>| {
        if of_tests(module) {
            return;
        }
        for c in actions {
            let Some(standard) = c.standard else {
                continue;
            };
            let action = action_of(standard);
            let perm = match kind {
                "document" => Some(PermCode::document(code, doc_action(standard))),
                // A catalog is not posted: such a command has no permission at all.
                _ => cat_action(standard).map(|a| PermCode::catalog(code, a)),
            };
            let missing = perm.is_none_or(|p| catalog.index(&p).is_none());
            if missing {
                out.push(finding(
                    Check::D13,
                    if CORE_MODULES.contains(&module) {
                        CORE_OBLIGATION
                    } else {
                        OBLIGATION
                    },
                    module,
                    format!("access:{kind}:{code}:command:{}", c.id),
                    format!(
                        "{} «{code}»: команда «{}» потребує права {action}, якого в типу немає \
                         (точний каталог)",
                        kind_label(kind),
                        c.id
                    ),
                ));
            }
        }
    };
    // A system type (`month_closing`) still has the standard commands of every type, but its use
    // cases refuse them (`ensure_user_editable`), so its catalog of permissions holds only reading
    // and printing.
    for e in b.documents.values().filter(|e| !e.meta.is_system()) {
        commands(
            "document",
            &e.meta.code,
            e.meta.module(),
            &e.meta.actions,
            out,
        );
    }
    for e in b.catalogs.values() {
        commands(
            "catalog",
            &e.meta.code,
            e.meta.module(),
            &e.meta.actions,
            out,
        );
    }
    // D13: every menu item has a permission
    for e in b.reports.values() {
        if !e.meta.placements().is_empty()
            && catalog.index(&PermCode::report(&e.meta.code)).is_none()
            && !of_tests(e.meta.module())
        {
            out.push(finding(
                Check::D13,
                OBLIGATION,
                e.meta.module(),
                format!("access:report:{}:placed", e.meta.code),
                format!(
                    "звіт «{}» стоїть у меню, але права на нього немає (звіт лише розшифровки)",
                    e.meta.code
                ),
            ));
        }
    }
    // D13: the brick `base` writes nothing
    if let Some(base) = catalog.brick("base") {
        for p in catalog.brick_perms(base) {
            let writes = match p.action.as_deref() {
                Some("CREATE" | "EDIT" | "POST" | "UNPOST" | "MARK_DELETION") => true,
                Some("RUN") => p.kind == "processor",
                Some(a) => {
                    p.kind != "document"
                        && p.kind != "catalog"
                        && p.kind != "report"
                        && p.kind != "processor"
                        && catalog_kind_level_work(b, &p.kind, a)
                }
                None => false,
            };
            if writes {
                out.push(finding(
                    Check::D13,
                    OBLIGATION,
                    &base.module,
                    format!("access:base:{}", p.code),
                    format!(
                        "цеглинка «base» (є в кожного) дає право запису «{}»: базовий доступ лише \
                         читає",
                        p.code
                    ),
                ));
            }
        }
    }
    // D13: every seed role says what it is for, because the list «Ролі» shows the description next
    // to the name
    for c in b.contributed::<RoleSeeds>() {
        let module = c.module().as_str();
        if of_tests(module) || !c.item().description_text().trim().is_empty() {
            continue;
        }
        out.push(finding(
            Check::D13,
            OBLIGATION,
            module,
            format!("access:role:{}:description", c.item().code()),
            format!(
                "системна роль «{}» без опису: у списку ролей поруч із назвою — що вона дає \
                 (`RoleSeed::description`)",
                c.item().code()
            ),
        ));
    }
}

/// Whether `action` of the platform kind `kind` has the level «робота».
fn catalog_kind_level_work(b: &AppBuilder, kind: &str, action: &str) -> bool {
    b.slot_ref::<crate::platform::access::kind::AccessKinds>()
        .and_then(|k| k.0.iter().find(|(x, _)| x.code() == kind))
        .and_then(|(k, _)| k.action(action))
        .is_some_and(|a| a.level == crate::platform::access::Level::Work)
}

/// D03: the codes a module declares in the points of permissions are in its namespace.
fn namespaces(b: &AppBuilder, spaces: &Spaces, out: &mut Vec<Finding>) {
    let of_tests = |module: &str| b.manifests.iter().any(|m| m.code == module && m.of_tests);
    let mut codes: Vec<(&str, &str, &str)> = Vec::new();
    for c in b.contributed::<Specials>() {
        codes.push(("спеціальне право", c.item().code(), c.module().as_str()));
    }
    for c in b.contributed::<Bricks>() {
        codes.push(("цеглинка", c.item().code(), c.module().as_str()));
    }
    for c in b.contributed::<RoleSeeds>() {
        codes.push(("системна роль", c.item().code(), c.module().as_str()));
    }
    for (what, code, module) in codes {
        if module.is_empty() || CORE_MODULES.contains(&module) || of_tests(module) {
            continue;
        }
        let Some(own) = spaces.own_of(module) else {
            continue;
        };
        if super::d03_objects::inside(code, own) {
            continue;
        }
        out.push(finding(
            Check::D03,
            NAMESPACE,
            module,
            format!("access:{code}"),
            format!(
                "{what} «{code}» поза простором модуля ({}): код — «<простір>.<назва>»",
                list(Some(own))
            ),
        ));
    }
}
