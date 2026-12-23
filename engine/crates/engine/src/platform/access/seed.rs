//! The seed of the roles: the core's seeder [`ROLES_SEEDER`] (`engine.access_roles`). It is a
//! revised seeder whose revision is the version of the seed ([`AccessCatalog::seed_version`]: the
//! hash of the seed roles in their written form). It writes the system roles of the seed into a new
//! database. When a release changes the seed, it updates them in an existing database the next time
//! the database opens, matching them by code: the composition, name, description and start section.
//! Each change is a journal record of the operation «Оновлено дані бази» by «Система» («Оновлено
//! системну роль»). A new seed role is added. A role the seed no longer has stops being a system
//! role and stays an ordinary one with the same permissions, so nobody silently loses a permission.
//! A database role that took the code of a new seed role gets a free code (`<код>_own`). The
//! applied version is kept in `sys_core_base_meta` (`access.seed_version`).
//!
//! **A system role of a module the build lacks** (the open version): each system role records the
//! module whose presence it depends on (`seed_owner`: the core for its open roles, the module of
//! the set of roles, `access::RoleSets`, for the others). A build without that module (Community
//! opening a database of Enterprise) leaves the role unchanged: a system role with its permissions
//! and its users. The dispatcher enforces it, and nothing in that build changes it. Back in a build
//! with the module, the seed finds the role by its code as before: no `<код>_own`, no copy. A
//! system role written before the column existed (no owner) that the build declares but does not
//! seed is kept the same way.
//!
//! A database has no users when it is seeded. Its creator gets «Адміністратор» (the seed role with
//! `*`) as its first user (`platform::users`), and a reset keeps the users with their roles.

use serde_json::json;

use super::catalog::{AccessCatalog, SeedInfo};
use super::store::{self, RoleWrite, StoredRole};
use crate::app::App;
use crate::ctx::WriteCtx;
use crate::error::{Error, Result};
use crate::platform::base_meta;

/// Proof that a write of a system role comes from the release seed. Its constructor is private to
/// this module, the role seeder, so no other code (a role method, a module, a migration) writes a
/// system role: [`store::insert_role`] and [`store::update_role`] reject one without this proof
/// (the compile test `system_role_without_seed` of `engine-seal`).
pub struct ReleaseSeed(());

impl ReleaseSeed {
    fn new() -> Self {
        ReleaseSeed(())
    }

    /// The seed of an older release, for tests that set up a database as that release left it
    /// (`engine::testing::older_release_seed`). Product builds do not include it.
    #[cfg(any(test, feature = "test-stubs"))]
    pub(crate) fn older_release() -> Self {
        ReleaseSeed(())
    }
}

/// The name of the revised seeder of the system roles (`sys_core_seeders` keeps
/// `engine.access_roles@<version of the seed>`).
pub const ROLES_SEEDER: &str = "engine.access_roles";

/// The revision of [`ROLES_SEEDER`]: the application's seed version.
pub fn revision(app: &App) -> String {
    app.access_catalog().seed_version().to_string()
}

/// The seeder [`ROLES_SEEDER`].
pub fn sync_roles(ctx: &mut WriteCtx<'_>) -> Result<()> {
    let catalog = ctx.app().access_catalog();
    let first = base_meta::access_seed_version(ctx.conn())?.is_none();
    let by = ctx.actor().clone();
    let release = ReleaseSeed::new();
    let mut changed = false;
    // A system role the seed no longer has becomes an ordinary role with the same permissions,
    // unless the module it depends on is not in the build (see the module documentation).
    for r in store::roles(ctx.conn())? {
        if !r.system || catalog.seeds().any(|s| s.code == r.code) || kept(ctx.app(), &catalog, &r) {
            continue;
        }
        let w = RoleWrite {
            code: &r.code,
            name: &r.name,
            description: &r.description,
            system: false,
            seed: r.seed.as_deref(),
            seed_owner: None,
            start_section: r.start_section.as_deref(),
            includes: &r.includes,
            grants: &r.grants,
        };
        store::update_role(ctx.conn(), &r.id, &w, &by, Some(&release))?;
        let after = role(ctx, &r.id)?;
        ctx.role_entry(
            "ROLE_SEED_DROP",
            &after,
            json!({"revision": catalog.seed_version(),
                   "reason": format!("Роль «{}» більше не системна: її немає серед системних ролей цієї версії програми; права ті самі", r.name)}),
        )?;
        changed = true;
    }
    for seed in catalog.seeds() {
        let found = store::role_by_code(ctx.conn(), &seed.code)?;
        match found {
            Some(r) if r.system => {
                let changes = differences(&catalog, &r, seed);
                if changes.is_empty() {
                    if r.seed_owner.as_deref() != Some(seed.owner.as_str()) {
                        // Only the owner differs (a role seeded before the column existed, or a set
                        // of roles from another module). It is a fact about the program, not a
                        // change to the role: no journal record, no new permissions version.
                        store::update_role(
                            ctx.conn(),
                            &r.id,
                            &write_of(seed, true),
                            &by,
                            Some(&release),
                        )?;
                    }
                    continue;
                }
                free_name(ctx, &seed.label, Some(&r.id), &release)?;
                store::update_role(
                    ctx.conn(),
                    &r.id,
                    &write_of(seed, true),
                    &by,
                    Some(&release),
                )?;
                let after = role(ctx, &r.id)?;
                ctx.role_entry(
                    "ROLE_SEED",
                    &after,
                    json!({"changes": changes, "revision": catalog.seed_version(),
                           "reason": format!("Оновлено системну роль «{}»: {}", seed.label, changes.join("; "))}),
                )?;
                changed = true;
            }
            other => {
                if let Some(own) = other {
                    // A database role took the code of a new seed role.
                    free_code(ctx, &own, &release)?;
                }
                free_name(ctx, &seed.label, None, &release)?;
                let id =
                    store::insert_role(ctx.conn(), &write_of(seed, true), &by, Some(&release))?;
                if !first {
                    let after = role(ctx, &id)?;
                    ctx.role_entry(
                        "ROLE_SEED_ADD",
                        &after,
                        json!({"revision": catalog.seed_version(),
                               "reason": format!("Додано системну роль «{}»", seed.label)}),
                    )?;
                }
                changed = true;
            }
        }
    }
    base_meta::set_access_seed_version(ctx.conn(), catalog.seed_version())?;
    if changed {
        ctx.access_changed()?;
    }
    Ok(())
}

/// What the seed writes of a role of the seed.
fn write_of(seed: &SeedInfo, system: bool) -> RoleWrite<'_> {
    RoleWrite {
        code: &seed.code,
        name: &seed.label,
        description: &seed.description,
        system,
        seed: Some(&seed.code),
        seed_owner: Some(&seed.owner),
        start_section: seed.start_section.as_deref(),
        includes: &seed.includes,
        grants: &seed.grants,
    }
}

/// Whether the system role `r`, which the build does not seed, stays as it is. It does if its owner
/// module is not in the build, or if it has no owner (seeded before the column existed) and the
/// build declares the role but does not seed it (a build without the set of roles).
fn kept(app: &App, catalog: &AccessCatalog, r: &StoredRole) -> bool {
    match r.seed_owner.as_deref() {
        Some(owner) => app.manifest(owner).is_none(),
        None => catalog.declared_seeds().any(|s| s.code == r.code),
    }
}

fn role(ctx: &WriteCtx<'_>, id: &kernel::Id) -> Result<StoredRole> {
    store::role(ctx.conn(), id)?
        .ok_or_else(|| Error::internal(format!("у базі немає щойно записаної ролі {id}")))
}

/// How a system role in the database differs from its seed role, for the journal.
fn differences(catalog: &AccessCatalog, r: &StoredRole, seed: &SeedInfo) -> Vec<String> {
    let mut out = Vec::new();
    if r.name != seed.label {
        out.push(format!("назва «{}» → «{}»", r.name, seed.label));
    }
    if r.description != seed.description {
        out.push("змінено опис".to_string());
    }
    if r.start_section != seed.start_section {
        let shown = |s: &Option<String>| match s {
            Some(s) => s.clone(),
            None => "—".to_string(),
        };
        out.push(format!(
            "стартовий розділ: {} → {}",
            shown(&r.start_section),
            shown(&seed.start_section)
        ));
    }
    let brick = |code: &str| {
        catalog
            .brick(code)
            .map_or_else(|| code.to_string(), |b| b.label.clone())
    };
    for inc in seed.includes.iter().filter(|i| !r.includes.contains(i)) {
        out.push(format!("додано «{}»", brick(inc)));
    }
    for inc in r.includes.iter().filter(|i| !seed.includes.contains(i)) {
        out.push(format!("прибрано «{}»", brick(inc)));
    }
    for g in seed.grants.iter().filter(|g| !r.grants.contains(g)) {
        out.push(format!("додано право «{g}»"));
    }
    for g in r.grants.iter().filter(|g| !seed.grants.contains(g)) {
        out.push(format!("прибрано право «{g}»"));
    }
    out
}

/// Renames the role that has the name `name` (other than `except`) to a free name
/// (`<назва> (до оновлення)`, `… (до оновлення 2)`) and records it in the journal, because a seed
/// role takes the name.
fn free_name(
    ctx: &mut WriteCtx<'_>,
    name: &str,
    except: Option<&kernel::Id>,
    release: &ReleaseSeed,
) -> Result<()> {
    let roles = store::roles(ctx.conn())?;
    let key = crate::users::name_key(name);
    let Some(holder) = roles
        .iter()
        .find(|r| Some(&r.id) != except && crate::users::name_key(&r.name) == key)
        .cloned()
    else {
        return Ok(());
    };
    let taken = |n: &str| {
        roles
            .iter()
            .any(|r| crate::users::name_key(&r.name) == crate::users::name_key(n))
    };
    let new_name = (1..)
        .map(|n: u32| {
            if n == 1 {
                format!("{} (до оновлення)", holder.name)
            } else {
                format!("{} (до оновлення {n})", holder.name)
            }
        })
        .find(|n| !taken(n))
        .ok_or_else(|| Error::internal("немає вільної назви ролі"))?;
    let w = RoleWrite {
        code: &holder.code,
        name: &new_name,
        description: &holder.description,
        system: holder.system,
        seed: holder.seed.as_deref(),
        seed_owner: holder.seed_owner.as_deref(),
        start_section: holder.start_section.as_deref(),
        includes: &holder.includes,
        grants: &holder.grants,
    };
    let by = ctx.actor().clone();
    store::update_role(ctx.conn(), &holder.id, &w, &by, Some(release))?;
    let after = role(ctx, &holder.id)?;
    ctx.role_entry(
        "ROLE_SAVE",
        &after,
        json!({"before": {"name": holder.name}, "after": {"name": new_name},
               "reason": format!("Назву «{}» узяла системна роль; роль перейменовано на «{new_name}»", holder.name)}),
    )
}

/// Gives a free code (`<код>_own`, `<код>_own2`, …) to a database role that took the code of a new
/// seed role, and records it in the journal.
fn free_code(ctx: &mut WriteCtx<'_>, own: &StoredRole, release: &ReleaseSeed) -> Result<()> {
    let roles = store::roles(ctx.conn())?;
    let code = (1..)
        .map(|n: u32| {
            if n == 1 {
                format!("{}_own", own.code)
            } else {
                format!("{}_own{n}", own.code)
            }
        })
        .find(|c| !roles.iter().any(|r| &r.code == c))
        .ok_or_else(|| Error::internal("немає вільного коду ролі"))?;
    let w = RoleWrite {
        code: &code,
        name: &own.name,
        description: &own.description,
        system: false,
        seed: own.seed.as_deref(),
        seed_owner: None,
        start_section: own.start_section.as_deref(),
        includes: &own.includes,
        grants: &own.grants,
    };
    let by = ctx.actor().clone();
    store::update_role(ctx.conn(), &own.id, &w, &by, Some(release))?;
    let after = role(ctx, &own.id)?;
    ctx.role_entry(
        "ROLE_SAVE",
        &after,
        json!({"before": {"code": own.code}, "after": {"code": code},
               "reason": format!("Код «{}» узяла нова системна роль; роль отримала код «{code}»", own.code)}),
    )
}
