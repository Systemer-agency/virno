//! The roles of a database and the roles of its users: what the `access.*` methods do (the list and
//! the card of a role; saving, copying (F9) or marking a database role for deletion; setting the
//! roles of a user; the effective permissions of a user with the reason for each; the tree of the
//! catalog for the role editor).
//!
//! * **System roles** (`system`) are written only by the seed ([`super::seed`]): changing or
//!   marking one is rejected with the way out, «Створіть копію (F9) і змініть її». They are
//!   assigned to users like any role.
//! * **A database role** is a copy of a system role (`seed` is the code of its source; its card
//!   shows what the source gives that it does not, [`RoleView::source_adds`]) or a role created
//!   from scratch. Its `includes` name bricks of the catalog and other database roles (by code in
//!   the API, by `id` in the database), without cycles; its `grants` are codes of the catalog or
//!   `*`. A code that the catalog lacks (a renamed type, a module out of the build) is kept when
//!   the role already had it (it gives nothing and the card shows it as unknown), but a new one is
//!   a field error.
//! * **Lock-out protection** ([`ADMIN_USERS`]): a change made by a person (not by «Система»: the
//!   console, the seed, the runner of the cases) must leave at least one enabled user who has
//!   «Користувачі й ролі», if somebody had it before. The same rule guards `user.disable`
//!   (`platform::users`).
//! * **The journal and the feed.** Every change is recorded in the change journal (the entity
//!   `role`, or `user` for the roles of a user, before and after), raises the permission version of
//!   the database and adds an `access` row to the change feed ([`WriteCtx::access_changed`]).

use std::collections::{BTreeSet, HashMap, VecDeque};
use std::sync::Arc;

use kernel::Id;
use serde::Serialize;
use serde_json::{Value, json};

use super::catalog::{AccessCatalog, PermInfo};
use super::perm::{PermCode, Special};
use super::store::{self, RoleWrite, StoredRole};
use super::view::AccessView;
use crate::audit::AuditEntry;
use crate::codes::CodeEnum;
use crate::ctx::{ReadCtx, WriteCtx};
use crate::error::{Error, FieldError, Result};

/// The users and roles of the database: the permission that lock-out protection keeps with at least
/// one user. The core puts it into its brick «Користувачі й ролі» (`engine::access::ADMIN_USERS`).
pub const ADMIN_USERS: Special = Special::new("admin_users", "Користувачі й ролі");

/// The longest code of a role.
const CODE_MAX: usize = 64;

/// A user, as a role and a refusal name him.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RoleUser {
    pub id: Id,
    pub name: String,
}

/// A role, by its code and name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RoleName {
    pub code: String,
    pub name: String,
}

/// A permission, by its code and label.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PermRef {
    pub code: String,
    pub label: String,
}

/// What a part of a role is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PartKind {
    // A brick of the catalog (`cash_work`, `admin_users`).
    Brick,
    // Another role in the database.
    Role,
    // An explicit permission.
    Permission,
}

/// A part of a role: a brick, a role it includes or an explicit permission.
//
// `known: false` if the catalog of the build (for a role, the database) has no such brick, role or
// permission: it gives nothing (a renamed type, a module left out of the build).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RolePart {
    pub kind: PartKind,
    pub code: String,
    pub label: String,
    pub known: bool,
}

/// A role in the list of roles.
//
// `system` marks a role of the seed, which is read-only. `seed` is the code of the system role that
// this role is or was copied from. `users` is the number of users who have the role.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RoleSummary {
    pub id: Id,
    pub code: String,
    pub name: String,
    pub description: String,
    pub system: bool,
    pub seed: Option<String>,
    pub start_section: Option<String>,
    pub deleted: bool,
    pub version: i64,
    pub users: usize,
}

/// The card of a role.
//
// `permissions` is the number of permissions the role gives, counting its bricks, the roles it
// includes and the closure. `assigned` lists its users. For a copy, `sourceAdds` lists what the
// source system role gives and the copy does not («Додати ці права»).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RoleView {
    #[serde(flatten)]
    pub role: RoleSummary,
    pub includes: Vec<RolePart>,
    pub grants: Vec<RolePart>,
    pub permissions: usize,
    pub assigned: Vec<RoleUser>,
    pub source_adds: Vec<PermRef>,
}

/// What `access.role.save` saves.
#[derive(Debug, Clone, Default)]
pub struct RoleInput {
    /// The role to change, or `None` for a new role.
    pub id: Option<Id>,
    /// The role version that the form shows (only when changing a role).
    pub version: Option<i64>,
    pub code: String,
    pub name: String,
    pub description: String,
    /// Codes of bricks and of roles in the database.
    pub includes: Vec<String>,
    pub grants: Vec<String>,
    pub start_section: Option<String>,
}

/// One step in the reason for a permission (`access.effective.get`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum StepKind {
    // A role assigned to the user, or a role that another role includes.
    Role,
    // A brick of a role.
    Brick,
    // Every permission of the catalog (`*`).
    All,
    // A permission that implies this one.
    Implied,
}

/// A step of the reason.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Step {
    pub kind: StepKind,
    pub code: String,
    pub label: String,
}

/// A permission of `access.effective.get`: whether the user has it and why.
//
// `reason` is `via` as text for the accountant: «через роль «Казначей» → «Банк і каса: робота»»,
// «тягне «Проведення: Списання з рахунку»».
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct EffectivePerm {
    pub code: String,
    pub label: String,
    pub granted: bool,
    pub reason: String,
    pub via: Vec<Step>,
}

/// The effective permissions of a user.
//
// `all` is true when the user has every permission (a role with `*`). `count` is the number of
// permissions the user has. `permissions` lists them, or only the requested one. `givenBy` lists
// the database roles that give the requested permission when the user lacks it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Effective {
    pub user: RoleUser,
    pub roles: Vec<RoleName>,
    pub all: bool,
    pub count: usize,
    pub permissions: Vec<EffectivePerm>,
    pub given_by: Vec<RoleName>,
}

/// An action on an object in the catalog tree.
//
// `implies` lists the permissions the action implies directly («Проведення» → «Зміна», «Перегляд» →
// «Вибір» of the catalogs named by its fields). So the role form shows what a checkbox «тягне»
// without computing the closure itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TreeAction {
    pub code: String,
    pub action: Option<String>,
    pub label: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub implies: Vec<String>,
}

/// An object of the tree: a document type, a catalog, a report, a processor, a form, a special
/// permission.
//
// `sections` lists the menu sections the object appears in, its home section first («розділ → вид →
// об'єкт»). A special permission and an object without a placement have none.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TreeObject {
    pub object: String,
    pub label: String,
    pub module: String,
    pub sections: Vec<String>,
    pub actions: Vec<TreeAction>,
}

/// A menu section in the tree, in menu order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TreeSection {
    pub code: String,
    pub label: String,
}

/// A kind in the tree.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TreeKind {
    pub kind: String,
    pub label: String,
    pub objects: Vec<TreeObject>,
}

/// A brick in the tree. `permissions` is filled only for the requested brick.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TreeBrick {
    pub code: String,
    pub label: String,
    pub module: String,
    pub count: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub permissions: Option<Vec<PermRef>>,
}

/// The permission catalog as a tree for the role editor.
//
// `sections` lists the menu sections that hold the objects, in menu order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PermissionTree {
    pub count: usize,
    pub sections: Vec<TreeSection>,
    pub kinds: Vec<TreeKind>,
    pub bricks: Vec<TreeBrick>,
}

/// The label of a catalog permission, such as «Проведення: Списання з рахунку»; a special
/// permission has its own label.
pub fn perm_label(p: &PermInfo) -> String {
    if p.action.is_none() || p.action_label.is_empty() {
        p.object_label.clone()
    } else {
        format!("{}: {}", p.action_label, p.object_label)
    }
}

/// The catalog index of a permission code written as text (a role row, a form field). `None` if the
/// text does not match the code grammar or the build's catalog lacks the code: such a code gives
/// nothing.
fn index_of(catalog: &AccessCatalog, code: &str) -> Option<usize> {
    // saturate: a text that is not a code of the grammar names no permission of the catalog
    let code = PermCode::parse(code).ok()?;
    catalog.index(&code)
}

/// The label of a code of a permission (of a role): of the catalog, `*`, or «невідоме право».
fn code_label(catalog: &AccessCatalog, code: &str) -> (String, bool) {
    if code == "*" {
        return ("Усі права".to_string(), true);
    }
    let info = index_of(catalog, code).and_then(|i| catalog.perm(i));
    match info {
        Some(p) => (perm_label(p), true),
        None => (format!("Невідоме право «{code}»"), false),
    }
}

/// The label of a catalog kind.
fn kind_label(kind: &str) -> String {
    match kind {
        "document" => "Документи".to_string(),
        "catalog" => "Довідники".to_string(),
        "report" => "Звіти".to_string(),
        "processor" => "Обробки".to_string(),
        "regform" => "Форми звітності".to_string(),
        "special" => "Спеціальні права".to_string(),
        other => other.to_string(),
    }
}

/// What is wrong with a role code, or `None` if nothing is. A code is `name` or `space.name` made
/// of small Latin letters, digits and `_`.
fn code_problem(code: &str) -> Option<String> {
    let part = |p: &str| {
        p.chars().next().is_some_and(|c| c.is_ascii_lowercase())
            && p.chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
    };
    let mut parts = code.split('.');
    let ok = match (parts.next(), parts.next(), parts.next()) {
        (Some(a), None, _) => part(a),
        (Some(a), Some(b), None) => part(a) && part(b),
        _ => false,
    };
    if !ok {
        return Some(
            "Код ролі — малі латинські літери, цифри й «_», починається з літери (простір модуля — через крапку)"
                .to_string(),
        );
    }
    (code.len() > CODE_MAX).then(|| format!("Код ролі — не довший за {CODE_MAX} символи"))
}

/// The ids of the enabled people who have [`ADMIN_USERS`] with these roles and assignments.
fn admins(
    catalog: &Arc<AccessCatalog>,
    roles: &[StoredRole],
    assignments: &[(Id, Id)],
    people: &[Id],
) -> BTreeSet<Id> {
    let perm = PermCode::from(super::perm::Perm::special(&ADMIN_USERS));
    if catalog.index(&perm).is_none() {
        return BTreeSet::new();
    }
    let rows = store::rows(roles);
    let mut out = BTreeSet::new();
    for user in people {
        let assigned: Vec<String> = assignments
            .iter()
            .filter(|(u, _)| u == user)
            .map(|(_, r)| r.to_string())
            .collect();
        if AccessView::of_rows(Arc::clone(catalog), &rows, &assigned).can_code(&perm) {
            out.insert(*user);
        }
    }
    out
}

/// Whether no enabled user of the database may manage its users and roles ([`ADMIN_USERS`]).
/// Returns `None` when the application catalog has no such permission (an application without the
/// accounting core, where every user is «Адміністратор»). A database from a demo template has its
/// demo users, none of whom administers it, before it has its creator (`needs_first_user`).
pub(crate) fn nobody_administers(r: &ReadCtx<'_>) -> Result<Option<bool>> {
    let catalog = r.app().access_catalog();
    if catalog
        .index(&PermCode::from(super::perm::Perm::special(&ADMIN_USERS)))
        .is_none()
    {
        return Ok(None);
    }
    let people = enabled_people(r)?;
    let roles = store::roles(r.conn())?;
    let assignments = store::assignments(r.conn())?;
    Ok(Some(
        admins(&catalog, &roles, &assignments, &people).is_empty(),
    ))
}

/// The enabled users of the database.
fn enabled_people(r: &ReadCtx<'_>) -> Result<Vec<Id>> {
    Ok(r.conn()
        .prepare_cached("SELECT id FROM pri_core_users WHERE kind = ?1 AND disabled = 0")?
        .query_map([crate::platform::users::UserKind::Person.sql()], |row| {
            row.get(0)
        })?
        .collect::<rusqlite::Result<_>>()?)
}

/// The error that rejects a change that would lock everyone out.
fn lockout() -> Error {
    Error::business(format!(
        "Після цієї зміни в базі не лишиться жодного увімкненого користувача з правом «{}». Спершу надайте це право іншому користувачеві (наприклад, роль «Адміністратор»)",
        ADMIN_USERS.label()
    ))
}

impl ReadCtx<'_> {
    /// The database roles sorted by name in Ukrainian alphabetical order, then by code. The list
    /// «Ролі» is ordered the way the accountant names the roles, not by service codes: «Бухгалтер з
    /// ОЗ» is not placed under «Адміністратор» just because its code is `assets_accountant`. Roles
    /// marked for deletion are included only with `include_deleted`.
    pub fn access_roles(&self, include_deleted: bool) -> Result<Vec<RoleSummary>> {
        let roles = store::roles(self.conn())?;
        let assignments = store::assignments(self.conn())?;
        let mut shown: Vec<&StoredRole> = roles
            .iter()
            .filter(|r| include_deleted || !r.deleted)
            .collect();
        shown.sort_by_cached_key(|r| {
            (
                crate::platform::catalog::uk_sort_key(&r.name),
                r.code.clone(),
            )
        });
        Ok(shown
            .into_iter()
            .map(|r| summary(r, &assignments))
            .collect())
    }

    /// The role with the given id or code; pass one of the two.
    pub fn access_role_ref(&self, id: Option<&Id>, code: Option<&str>) -> Result<StoredRole> {
        let found = match (id, code) {
            (Some(id), _) => store::role(self.conn(), id)?,
            (None, Some(code)) => store::role_by_code(self.conn(), code)?,
            (None, None) => return Err(Error::field("id", "Вкажіть роль: id або code")),
        };
        found.ok_or_else(|| {
            let shown = match (id, code) {
                (Some(id), _) => id.to_string(),
                (None, Some(code)) => code.to_string(),
                (None, None) => String::new(),
            };
            Error::not_found("role", shown, "Роль не знайдено")
        })
    }

    /// The card of a role.
    pub fn access_role_view(&self, role: &StoredRole) -> Result<RoleView> {
        let catalog = self.app().access_catalog();
        let roles = store::roles(self.conn())?;
        let assignments = store::assignments(self.conn())?;
        let by_id: HashMap<String, &StoredRole> =
            roles.iter().map(|r| (r.id.to_string(), r)).collect();
        let includes = role
            .includes
            .iter()
            .map(|inc| match catalog.brick(inc) {
                Some(b) => RolePart {
                    kind: PartKind::Brick,
                    code: b.code.clone(),
                    label: b.label.clone(),
                    known: true,
                },
                None => match by_id.get(inc) {
                    Some(r) => RolePart {
                        kind: PartKind::Role,
                        code: r.code.clone(),
                        label: r.name.clone(),
                        known: !r.deleted,
                    },
                    None => RolePart {
                        kind: PartKind::Brick,
                        code: inc.clone(),
                        label: format!("Невідома цеглинка «{inc}»"),
                        known: false,
                    },
                },
            })
            .collect();
        let grants = role
            .grants
            .iter()
            .map(|g| {
                let (label, known) = code_label(&catalog, g);
                RolePart {
                    kind: PartKind::Permission,
                    code: g.clone(),
                    label,
                    known,
                }
            })
            .collect();
        let rows = store::rows(&roles);
        let own = AccessView::of_rows(Arc::clone(&catalog), &rows, &[role.id.to_string()]);
        let mut assigned = Vec::new();
        for (user, r) in &assignments {
            if *r == role.id {
                assigned.push(RoleUser {
                    id: *user,
                    name: self.user_name(Some(user))?,
                });
            }
        }
        let mut source_adds = Vec::new();
        if !role.system
            && let Some(seed) = &role.seed
            && let Some(source) = roles
                .iter()
                .find(|r| r.system && !r.deleted && &r.code == seed)
        {
            let source = AccessView::of_rows(Arc::clone(&catalog), &rows, &[source.id.to_string()]);
            for p in source.perms() {
                if !own.can_code(p) {
                    let (label, _) = code_label(&catalog, p.as_str());
                    source_adds.push(PermRef {
                        code: p.as_str().to_string(),
                        label,
                    });
                }
            }
        }
        Ok(RoleView {
            role: summary(role, &assignments),
            includes,
            grants,
            permissions: own.count(),
            assigned,
            source_adds,
        })
    }

    /// The effective permissions of `user`, each with its reason: all the permissions the user has,
    /// or only `permission`, granted or not, with the database roles that give it.
    pub fn access_effective(&self, user: &Id, permission: Option<&str>) -> Result<Effective> {
        let who = self.user(user)?;
        let catalog = self.app().access_catalog();
        let wanted = match permission {
            Some(p) => {
                let code = index_of(&catalog, p).and_then(|i| catalog.perm(i));
                match code {
                    Some(c) => Some(c.code.clone()),
                    None => {
                        return Err(Error::field(
                            "permission",
                            format!("У каталозі прав немає права «{p}»"),
                        ));
                    }
                }
            }
            None => None,
        };
        let roles = store::roles(self.conn())?;
        let rows = store::rows(&roles);
        let assigned: Vec<String> = if who.is_system() {
            Vec::new()
        } else {
            store::user_roles(self.conn(), user)?
                .iter()
                .map(Id::to_string)
                .collect()
        };
        let view = if who.is_system() {
            AccessView::system(Arc::clone(&catalog))
        } else {
            AccessView::of_rows(Arc::clone(&catalog), &rows, &assigned)
        };
        let reasons = reasons(&catalog, &roles, &assigned, who.is_system());
        let entry = |i: usize| -> Option<EffectivePerm> {
            let p = catalog.perm(i)?;
            let (granted, reason, via) = match reasons.get(&i) {
                Some(via) => (true, reason_text(via), via.clone()),
                None => (false, String::new(), Vec::new()),
            };
            Some(EffectivePerm {
                code: p.code.as_str().to_string(),
                label: perm_label(p),
                granted,
                reason,
                via,
            })
        };
        let mut permissions = Vec::new();
        let mut given_by = Vec::new();
        match &wanted {
            Some(code) => {
                if let Some(i) = catalog.index(code) {
                    permissions.extend(entry(i));
                    if !view.can_code(code) {
                        for r in roles.iter().filter(|r| !r.deleted) {
                            let own = AccessView::of_rows(
                                Arc::clone(&catalog),
                                &rows,
                                &[r.id.to_string()],
                            );
                            if own.can_code(code) {
                                given_by.push(RoleName {
                                    code: r.code.clone(),
                                    name: r.name.clone(),
                                });
                            }
                        }
                    }
                }
            }
            None => {
                for i in 0..catalog.len() {
                    if reasons.contains_key(&i) {
                        permissions.extend(entry(i));
                    }
                }
            }
        }
        Ok(Effective {
            user: RoleUser {
                id: who.id,
                name: who.name.clone(),
            },
            roles: view
                .roles()
                .iter()
                .map(|r| RoleName {
                    code: r.code.clone(),
                    name: r.label.clone(),
                })
                .collect(),
            all: view.is_all(),
            count: view.count(),
            permissions,
            given_by,
        })
    }

    /// The permission catalog as a tree: kinds → objects → actions with what each implies, the menu
    /// sections of each object, and the bricks (with the permissions of `brick` only).
    pub fn access_tree(&self, brick: Option<&str>) -> Result<PermissionTree> {
        let catalog = self.app().access_catalog();
        if let Some(b) = brick
            && catalog.brick(b).is_none()
        {
            return Err(Error::field("brick", format!("Цеглинки «{b}» немає")));
        }
        let mut kinds: Vec<TreeKind> = Vec::new();
        for p in catalog.perms() {
            let kind = match kinds.iter_mut().find(|k| k.kind == p.kind) {
                Some(k) => k,
                None => {
                    kinds.push(TreeKind {
                        kind: p.kind.clone(),
                        label: kind_label(&p.kind),
                        objects: Vec::new(),
                    });
                    let last = kinds.len() - 1;
                    &mut kinds[last]
                }
            };
            let action = TreeAction {
                code: p.code.as_str().to_string(),
                action: p.action.clone(),
                label: if p.action_label.is_empty() {
                    p.object_label.clone()
                } else {
                    p.action_label.clone()
                },
                implies: catalog
                    .implied(&p.code)
                    .iter()
                    .map(|q| q.as_str().to_string())
                    .collect(),
            };
            match kind.objects.iter_mut().rev().find(|o| o.object == p.object) {
                Some(o) => o.actions.push(action),
                None => kind.objects.push(TreeObject {
                    object: p.object.clone(),
                    label: p.object_label.clone(),
                    module: p.module.clone(),
                    sections: catalog.sections_of(&p.kind, &p.object).to_vec(),
                    actions: vec![action],
                }),
            }
        }
        // The menu sections that hold the objects, in menu order.
        let sections = self
            .app()
            .sections()
            .into_iter()
            .filter(|s| {
                kinds
                    .iter()
                    .flat_map(|k| &k.objects)
                    .any(|o| o.sections.contains(&s.code))
            })
            .map(|s| TreeSection {
                code: s.code.clone(),
                label: s.label.clone(),
            })
            .collect();
        let bricks = catalog
            .bricks()
            .map(|b| TreeBrick {
                code: b.code.clone(),
                label: b.label.clone(),
                module: b.module.clone(),
                count: catalog.brick_perms(b).count(),
                permissions: (brick == Some(b.code.as_str())).then(|| {
                    catalog
                        .brick_perms(b)
                        .map(|p| PermRef {
                            code: p.code.as_str().to_string(),
                            label: perm_label(p),
                        })
                        .collect()
                }),
            })
            .collect();
        Ok(PermissionTree {
            count: catalog.len(),
            sections,
            kinds,
            bricks,
        })
    }
}

fn summary(r: &StoredRole, assignments: &[(Id, Id)]) -> RoleSummary {
    RoleSummary {
        id: r.id,
        code: r.code.clone(),
        name: r.name.clone(),
        description: r.description.clone(),
        system: r.system,
        seed: r.seed.clone(),
        start_section: r.start_section.clone(),
        deleted: r.deleted,
        version: r.version,
        users: assignments.iter().filter(|(_, role)| *role == r.id).count(),
    }
}

/// The reason for each permission the assigned roles give (catalog index → steps): the first path
/// found from one of the user's roles, then «тягне» for the closure.
fn reasons(
    catalog: &AccessCatalog,
    roles: &[StoredRole],
    assigned: &[String],
    system: bool,
) -> HashMap<usize, Vec<Step>> {
    let mut out: HashMap<usize, Vec<Step>> = HashMap::new();
    if system {
        let step = vec![Step {
            kind: StepKind::All,
            code: "*".to_string(),
            label: "«Система»: усі права".to_string(),
        }];
        for i in 0..catalog.len() {
            out.insert(i, step.clone());
        }
        return out;
    }
    let by_key: HashMap<String, &StoredRole> = roles
        .iter()
        .filter(|r| !r.deleted)
        .map(|r| (r.id.to_string(), r))
        .collect();
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut queue: VecDeque<(String, Vec<Step>)> =
        assigned.iter().map(|k| (k.clone(), Vec::new())).collect();
    while let Some((key, path)) = queue.pop_front() {
        if !seen.insert(key.clone()) {
            continue;
        }
        let Some(role) = by_key.get(&key) else {
            continue;
        };
        let mut path = path;
        path.push(Step {
            kind: StepKind::Role,
            code: role.code.clone(),
            label: role.name.clone(),
        });
        for g in &role.grants {
            if g == "*" {
                let mut via = path.clone();
                via.push(Step {
                    kind: StepKind::All,
                    code: "*".to_string(),
                    label: "Усі права".to_string(),
                });
                for i in 0..catalog.len() {
                    out.entry(i).or_insert_with(|| via.clone());
                }
            } else if let Some(i) = index_of(catalog, g) {
                out.entry(i).or_insert_with(|| path.clone());
            }
        }
        for inc in &role.includes {
            match catalog.brick(inc) {
                Some(b) => {
                    let mut via = path.clone();
                    via.push(Step {
                        kind: StepKind::Brick,
                        code: b.code.clone(),
                        label: b.label.clone(),
                    });
                    for p in catalog.brick_perms(b) {
                        if let Some(i) = catalog.index(&p.code) {
                            out.entry(i).or_insert_with(|| via.clone());
                        }
                    }
                }
                None => queue.push_back((inc.clone(), path.clone())),
            }
        }
    }
    // The brick every user has, regardless of their roles (`view::EVERYONE`).
    if let Some(b) = catalog.brick(super::view::EVERYONE) {
        let via = vec![Step {
            kind: StepKind::Brick,
            code: b.code.clone(),
            label: b.label.clone(),
        }];
        for p in catalog.brick_perms(b) {
            if let Some(i) = catalog.index(&p.code) {
                out.entry(i).or_insert_with(|| via.clone());
            }
        }
    }
    // The closure: what the permissions found imply.
    let mut stack: Vec<usize> = out.keys().copied().collect();
    stack.sort_unstable();
    while let Some(i) = stack.pop() {
        let Some(p) = catalog.perm(i) else { continue };
        let Some(base) = out.get(&i).cloned() else {
            continue;
        };
        for q in catalog.implied(&p.code) {
            let Some(j) = catalog.index(q) else { continue };
            if out.contains_key(&j) {
                continue;
            }
            let mut via = base.clone();
            via.push(Step {
                kind: StepKind::Implied,
                code: p.code.as_str().to_string(),
                label: perm_label(p),
            });
            out.insert(j, via);
            stack.push(j);
        }
    }
    out
}

/// The text of a reason: «через роль «Казначей» → «Банк і каса: робота»», «… → тягне
/// «Проведення: Списання з рахунку»».
fn reason_text(via: &[Step]) -> String {
    let mut parts: Vec<String> = Vec::new();
    for (n, s) in via.iter().enumerate() {
        parts.push(match (n, s.kind) {
            (0, StepKind::Role) => format!("через роль «{}»", s.label),
            (_, StepKind::Role | StepKind::Brick) => format!("«{}»", s.label),
            (_, StepKind::All) => s.label.clone(),
            (_, StepKind::Implied) => format!("тягне «{}»", s.label),
        });
    }
    parts.join(" → ")
}

impl WriteCtx<'_> {
    /// Saves a database role (`access.role.save`): a new one (no `id`) or a change to an existing
    /// one (its `id` and the `version` from the form). Reports all field errors together.
    pub fn save_access_role(&mut self, input: RoleInput) -> Result<RoleView> {
        let catalog = self.app().access_catalog();
        let roles = store::roles(self.conn())?;
        let before = match &input.id {
            Some(id) => Some(
                roles
                    .iter()
                    .find(|r| r.id == *id)
                    .cloned()
                    .ok_or_else(|| Error::not_found("role", id, "Роль не знайдено"))?,
            ),
            None => None,
        };
        if let Some(b) = &before {
            if b.system {
                return Err(system_role(&b.name));
            }
            if let Some(v) = input.version
                && v != b.version
            {
                return Err(Error::conflict_with(
                    format!(
                        "Поки ви редагували роль «{}», її змінено (версія {}, у вашій формі — {v}). Оновіть дані й повторіть зміни",
                        b.name, b.version
                    ),
                    json!({"kind": "CONFLICT", "entity": "role", "id": b.id,
                           "currentVersion": b.version, "yourVersion": v}),
                ));
            }
        }
        let code = input.code.trim().to_string();
        let name = crate::users::clean_name(&input.name);
        let mut errors: Vec<FieldError> = Vec::new();
        if let Some(p) = code_problem(&code) {
            errors.push(FieldError::new("role.code", p));
        } else if catalog.brick(&code).is_some() {
            errors.push(FieldError::new(
                "role.code",
                format!("«{code}» — код цеглинки, а не ролі"),
            ));
        } else if roles
            .iter()
            .any(|r| r.code == code && Some(r.id) != input.id)
            || (before.as_ref().is_none_or(|b| b.code != code)
                && catalog.declared_seeds().any(|s| s.code == code))
        {
            errors.push(FieldError::new(
                "role.code",
                format!("Роль з кодом «{code}» уже є"),
            ));
        }
        if name.is_empty() {
            errors.push(FieldError::new("role.name", "Не заповнено назву ролі"));
        } else if roles.iter().any(|r| {
            Some(r.id) != input.id
                && crate::users::name_key(&r.name) == crate::users::name_key(&name)
        }) {
            errors.push(FieldError::new(
                "role.name",
                format!("Роль з назвою «{name}» уже є"),
            ));
        }
        // The includes: bricks by code, roles by code → id.
        let self_id = input.id.unwrap_or_else(Id::new);
        let mut includes: Vec<String> = Vec::new();
        for inc in &input.includes {
            let inc = inc.trim();
            if catalog.brick(inc).is_some() {
                includes.push(inc.to_string());
            } else if let Some(r) = roles.iter().find(|r| r.code == inc && !r.deleted) {
                if r.id == self_id {
                    errors.push(FieldError::new(
                        "role.includes",
                        "Роль не може входити сама до себе",
                    ));
                } else {
                    includes.push(r.id.to_string());
                }
            } else if before
                .as_ref()
                .is_some_and(|b| b.includes.iter().any(|old| old == inc))
            {
                // An unknown brick the role already had: kept, gives nothing.
                includes.push(inc.to_string());
            } else {
                errors.push(FieldError::new(
                    "role.includes",
                    format!("«{inc}» — не цеглинка й не роль цієї бази"),
                ));
            }
        }
        includes.sort();
        includes.dedup();
        if let Some(cycle) = cycle_through(&roles, self_id, &includes) {
            errors.push(FieldError::new(
                "role.includes",
                format!("Цикл у складі ролей: {}", cycle.join(" → ")),
            ));
        }
        let mut grants: Vec<String> = Vec::new();
        for g in &input.grants {
            let g = g.trim();
            let known = g == "*" || index_of(&catalog, g).is_some();
            let kept = before
                .as_ref()
                .is_some_and(|b| b.grants.iter().any(|old| old == g));
            if known || kept {
                grants.push(g.to_string());
            } else {
                errors.push(FieldError::new(
                    "role.grants",
                    format!("У каталозі прав немає права «{g}»"),
                ));
            }
        }
        grants.sort();
        grants.dedup();
        let start = input
            .start_section
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        if let Some(s) = start
            && !self.app().sections().iter().any(|m| m.code == s)
        {
            errors.push(FieldError::new(
                "role.startSection",
                format!("Розділу «{s}» немає"),
            ));
        }
        Error::check(errors)?;
        let description = input.description.trim().to_string();
        let write = RoleWrite {
            code: &code,
            name: &name,
            description: &description,
            system: false,
            seed: before.as_ref().and_then(|b| b.seed.as_deref()),
            seed_owner: None,
            start_section: start,
            includes: &includes,
            grants: &grants,
        };
        let assignments_before = store::assignments(self.conn())?;
        let by = self.actor().clone();
        let id = match &before {
            Some(b) => {
                store::update_role(self.conn(), &b.id, &write, &by, None)?;
                b.id
            }
            None => store::insert_role(self.conn(), &write, &by, None)?,
        };
        self.guard_lockout(&roles, &assignments_before)?;
        let after = self.access_role_ref(Some(&id), None)?;
        let roles_after = store::roles(self.conn())?;
        let action = if before.is_some() {
            "ROLE_SAVE"
        } else {
            "ROLE_CREATE"
        };
        let details = json!({
            "before": before.as_ref().map(|b| role_audit(b, &roles)),
            "after": role_audit(&after, &roles_after),
        });
        self.role_entry(action, &after, details)?;
        self.access_changed()?;
        self.access_role_view(&after)
    }

    /// Copies a role (F9, `access.role.copy`): the same bricks, roles and permissions under a new
    /// code and name; the copy of a system role remembers it as its source (`seed`).
    pub fn copy_access_role(
        &mut self,
        source: &StoredRole,
        code: Option<&str>,
        name: Option<&str>,
    ) -> Result<RoleView> {
        let roles = store::roles(self.conn())?;
        let catalog = self.app().access_catalog();
        let taken_code = |c: &str| {
            roles.iter().any(|r| r.code == c) || catalog.declared_seeds().any(|s| s.code == c)
        };
        let taken_name = |n: &str| {
            roles
                .iter()
                .any(|r| crate::users::name_key(&r.name) == crate::users::name_key(n))
        };
        let code = match code.map(str::trim).filter(|c| !c.is_empty()) {
            Some(c) => c.to_string(),
            None => (1..)
                .map(|n: u32| {
                    if n == 1 {
                        format!("{}_copy", source.code)
                    } else {
                        format!("{}_copy{n}", source.code)
                    }
                })
                .find(|c| !taken_code(c))
                .ok_or_else(|| Error::internal("немає вільного коду копії ролі"))?,
        };
        let name = match name.map(crate::users::clean_name).filter(|n| !n.is_empty()) {
            Some(n) => n,
            None => (1..)
                .map(|n: u32| {
                    if n == 1 {
                        format!("{} (копія)", source.name)
                    } else {
                        format!("{} (копія {n})", source.name)
                    }
                })
                .find(|n| !taken_name(n))
                .ok_or_else(|| Error::internal("немає вільної назви копії ролі"))?,
        };
        let mut errors = Vec::new();
        if let Some(p) = code_problem(&code) {
            errors.push(FieldError::new("newCode", p));
        } else if taken_code(&code) || catalog.brick(&code).is_some() {
            errors.push(FieldError::new(
                "newCode",
                format!("Роль з кодом «{code}» уже є"),
            ));
        }
        if taken_name(&name) {
            errors.push(FieldError::new(
                "newName",
                format!("Роль з назвою «{name}» уже є"),
            ));
        }
        Error::check(errors)?;
        let seed = if source.system {
            Some(source.code.clone())
        } else {
            source.seed.clone()
        };
        let write = RoleWrite {
            code: &code,
            name: &name,
            description: &source.description,
            system: false,
            seed: seed.as_deref(),
            seed_owner: None,
            start_section: source.start_section.as_deref(),
            includes: &source.includes,
            grants: &source.grants,
        };
        let by = self.actor().clone();
        let id = store::insert_role(self.conn(), &write, &by, None)?;
        let after = self.access_role_ref(Some(&id), None)?;
        let details = json!({"source": source.code, "before": null,
                             "after": role_audit(&after, &roles)});
        self.role_entry("ROLE_COPY", &after, details)?;
        self.access_changed()?;
        self.access_role_view(&after)
    }

    /// Marks a database role for deletion or clears the mark (`access.role.markDeleted`). A marked
    /// role gives nothing to its users or to the roles that include it.
    pub fn mark_access_role(&mut self, role: &StoredRole, mark: bool) -> Result<RoleView> {
        if role.system {
            return Err(system_role(&role.name));
        }
        if role.deleted == mark {
            return self.access_role_view(role);
        }
        let roles = store::roles(self.conn())?;
        let assignments_before = store::assignments(self.conn())?;
        store::set_role_deleted(self.conn(), &role.id, mark, self.actor())?;
        self.guard_lockout(&roles, &assignments_before)?;
        let after = self.access_role_ref(Some(&role.id), None)?;
        self.role_entry(
            if mark {
                "ROLE_MARK_DELETED"
            } else {
                "ROLE_UNMARK_DELETED"
            },
            &after,
            json!({"before": {"deleted": role.deleted}, "after": {"deleted": after.deleted}}),
        )?;
        self.access_changed()?;
        self.access_role_view(&after)
    }

    /// Gives a user exactly these roles (`access.userRoles.set`: codes, in this order) and returns
    /// their effective permissions. A build without the set of roles (the open version,
    /// `access::RoleSets`) gives a user only the roles it seeds («Адміністратор», «Бухгалтер»,
    /// «Лише перегляд») besides the roles they already have: they keep those, may lose them, and
    /// get no other.
    pub fn set_access_user_roles(&mut self, user: &Id, codes: &[String]) -> Result<Effective> {
        let who = self.user(user)?;
        if !who.is_person() {
            return Err(Error::business(
                "Ролі надають лише людям: службовий користувач має всі права",
            ));
        }
        let roles = store::roles(self.conn())?;
        let catalog = self.app().access_catalog();
        let held = store::user_roles(self.conn(), user)?;
        let given = |r: &StoredRole| {
            catalog.role_set().is_some()
                || held.contains(&r.id)
                || catalog.seeds().any(|s| s.code == r.code)
        };
        let mut ids: Vec<Id> = Vec::new();
        let mut errors = Vec::new();
        for code in codes {
            let code = code.trim();
            match roles.iter().find(|r| r.code == code) {
                Some(r) if !given(r) => errors.push(FieldError::new(
                    "roles",
                    format!(
                        "Роль «{}» не можна призначити: у цій редакції програми людям дають лише ролі {}; інші ролі — у редакції Enterprise",
                        r.name,
                        catalog
                            .seeds()
                            .map(|s| format!("«{}»", s.label))
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                )),
                Some(r) if r.deleted => errors.push(FieldError::new(
                    "roles",
                    format!("Роль «{}» позначено на вилучення", r.name),
                )),
                Some(r) if ids.contains(&r.id) => {
                    errors.push(FieldError::new("roles", format!("Роль «{}» двічі", r.name)));
                }
                Some(r) => ids.push(r.id),
                None => errors.push(FieldError::new(
                    "roles",
                    format!("Ролі «{code}» у базі немає"),
                )),
            }
        }
        Error::check(errors)?;
        let before = held;
        if before == ids {
            return self.access_effective(user, None);
        }
        let assignments_before = store::assignments(self.conn())?;
        store::set_user_roles(self.conn(), user, &ids)?;
        self.guard_lockout(&roles, &assignments_before)?;
        let code_of = |id: &Id| -> String {
            roles
                .iter()
                .find(|r| r.id == *id)
                .map(|r| r.code.clone())
                .unwrap_or_else(|| id.to_string())
        };
        let details = json!({
            "before": before.iter().map(code_of).collect::<Vec<_>>(),
            "after": ids.iter().map(code_of).collect::<Vec<_>>(),
        });
        self.user_roles_entry(&who, details)?;
        self.access_changed()?;
        self.access_effective(user, None)
    }

    /// Lockout protection after this transaction changes roles (`roles_before` and
    /// `assignments_before` are the state before the change). If a user rather than the system made
    /// the change and some enabled user had «Користувачі й ролі» before it, some enabled user must
    /// still have it after it.
    fn guard_lockout(
        &self,
        roles_before: &[StoredRole],
        assignments_before: &[(Id, Id)],
    ) -> Result<()> {
        if self.actor().is_system() {
            return Ok(());
        }
        let catalog = self.app().access_catalog();
        let people = enabled_people(self)?;
        let roles_after = store::roles(self.conn())?;
        let assignments_after = store::assignments(self.conn())?;
        if !admins(&catalog, &roles_after, &assignments_after, &people).is_empty()
            || admins(&catalog, roles_before, assignments_before, &people).is_empty()
        {
            return Ok(());
        }
        Err(lockout())
    }

    /// Rejects disabling `user` (`user.disable`) when they are the last enabled user with
    /// «Користувачі й ролі» and a user rather than the system makes the change.
    pub(crate) fn guard_disable(&self, user: &Id) -> Result<()> {
        if self.actor().is_system() {
            return Ok(());
        }
        let catalog = self.app().access_catalog();
        let people = enabled_people(self)?;
        let roles = store::roles(self.conn())?;
        let assignments = store::assignments(self.conn())?;
        let holders = admins(&catalog, &roles, &assignments, &people);
        if holders.len() == 1 && holders.contains(user) {
            return Err(Error::business(format!(
                "Не можна вимкнути останнього користувача з правом «{}». Спершу надайте це право іншому користувачеві",
                ADMIN_USERS.label()
            )));
        }
        Ok(())
    }

    pub(crate) fn role_entry(
        &mut self,
        action: &str,
        r: &StoredRole,
        details: Value,
    ) -> Result<()> {
        self.audit_entry(AuditEntry {
            action,
            entity: crate::audit::AuditEntity::Role.into(),
            entity_id: r.id.to_string(),
            object_type: "role".into(),
            label: r.name.clone(),
            org: None,
            version: Some(r.version),
            details,
        })
    }

    pub(crate) fn user_roles_entry(
        &mut self,
        who: &crate::users::User,
        details: Value,
    ) -> Result<()> {
        self.audit_entry(AuditEntry {
            action: "ROLES_SET",
            entity: crate::audit::AuditEntity::User.into(),
            entity_id: who.id.to_string(),
            object_type: "user".into(),
            label: who.name.clone(),
            org: None,
            version: Some(who.version),
            details,
        })
    }
}

/// A role in the journal of changes: the codes of its parts (the roles it includes by code).
fn role_audit(r: &StoredRole, roles: &[StoredRole]) -> Value {
    let includes: Vec<String> = r
        .includes
        .iter()
        .map(|inc| {
            roles
                .iter()
                .find(|o| o.id.to_string() == *inc)
                .map_or_else(|| inc.clone(), |o| o.code.clone())
        })
        .collect();
    json!({"code": r.code, "name": r.name, "description": r.description,
           "includes": includes, "grants": r.grants, "startSection": r.start_section,
           "deleted": r.deleted, "seed": r.seed})
}

/// The refusal to change a system role.
fn system_role(name: &str) -> Error {
    Error::business(format!(
        "Системну роль «{name}» змінити не можна. Створіть копію (F9) і змініть її"
    ))
}

/// The cycle that giving role `id` these `includes` would close through the database roles, as the
/// codes along it.
fn cycle_through(roles: &[StoredRole], id: Id, includes: &[String]) -> Option<Vec<String>> {
    let edges: HashMap<String, Vec<String>> = roles
        .iter()
        .filter(|r| r.id != id)
        .map(|r| (r.id.to_string(), r.includes.clone()))
        .chain(std::iter::once((id.to_string(), includes.to_vec())))
        .collect();
    let code_of = |key: &str| -> String {
        roles
            .iter()
            .find(|r| r.id.to_string() == key)
            .map_or_else(|| "ця роль".to_string(), |r| r.code.clone())
    };
    let start = id.to_string();
    // Depth-first from the role: a path back to it is the cycle.
    let mut stack: Vec<(String, Vec<String>)> = vec![(start.clone(), vec![start.clone()])];
    let mut seen: BTreeSet<String> = BTreeSet::new();
    while let Some((key, path)) = stack.pop() {
        let Some(nexts) = edges.get(&key) else {
            continue;
        };
        for next in nexts {
            if *next == start {
                let mut c: Vec<String> = path.iter().map(|k| code_of(k)).collect();
                c.push(code_of(&start));
                return Some(c);
            }
            if edges.contains_key(next) && seen.insert(next.clone()) {
                let mut p = path.clone();
                p.push(next.clone());
                stack.push((next.clone(), p));
            }
        }
    }
    None
}
