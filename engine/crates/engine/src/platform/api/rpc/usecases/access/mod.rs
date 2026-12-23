//! `access.*`: the roles of the database and of its users (domain: `platform::access::roles`): the
//! list and card of a role, a user's roles, their effective permissions with the reason for each,
//! and the permission catalog as a tree. The role writes (saving a database role, copying it with
//! F9, marking it for deletion) are methods of the Enterprise roles module (`roles`) over the same
//! domain. Without it (the open version) a database role cannot be created, and `userRoles.set`
//! gives a user only the seeded roles (such as «Адміністратор») besides the ones they already have
//! (`access::RoleSets`).
//!
//! A system role is read-only. Every write is a journal record (group «Користувачі і вхід»), raises
//! the database's permissions version and adds an `access` row to the change feed. Who may call
//! them (`ACCESS`, checked by the dispatcher):
//! * the write `userRoles.set` and the database roles with their users (`role.list`, `role.get`):
//!   «Користувачі й ролі» (`admin_users`), since the role screens are administration;
//! * `effective.get`: anybody for their own permissions, `admin_users` for another user's
//!   (`self_or`, like `user.setPassword`);
//! * `permissionTree.get`: anybody who has logged in (`public`), because the permission catalog is
//!   part of the program, not data of the database (like `meta.*`).

mod effective_get;
mod permission_tree_get;
mod role_get;
mod role_list;
mod user_roles_set;

pub use effective_get::{AccessEffectiveGet, AccessEffectiveGetInput};
pub use permission_tree_get::{AccessPermissionTreeGet, AccessPermissionTreeGetInput};
pub use role_get::{AccessRoleGet, AccessRoleGetInput};
pub use role_list::{AccessRoleList, AccessRoleListInput};
pub use user_roles_set::{AccessUserRolesSet, AccessUserRolesSetInput};

use crate::app::CoreBuilder;

pub(crate) const LABELS: &[(&str, &str)] = &[
    ("id", "Роль"),
    ("code", "Код ролі"),
    ("role", "Роль"),
    ("role.id", "Роль"),
    ("role.version", "Версія"),
    ("role.code", "Код ролі"),
    ("role.name", "Назва"),
    ("role.description", "Опис"),
    ("role.includes", "Цеглинки й ролі"),
    ("role.grants", "Окремі права"),
    ("role.startSection", "Стартовий розділ"),
    ("newCode", "Код копії"),
    ("newName", "Назва копії"),
    ("mark", "Позначка на вилучення"),
    ("includeDeleted", "Показати позначені на вилучення"),
    ("user", "Користувач"),
    ("roles", "Ролі"),
    ("permission", "Право"),
    ("brick", "Цеглинка"),
    ("brief", "Лише ролі й кількість прав"),
];

pub(crate) fn register(app: &mut CoreBuilder<'_>) {
    // The store of the roles is the role source of the dispatcher: the roles of the people bite.
    app.role_source(std::sync::Arc::new(
        crate::platform::access::store::StoreSource,
    ));
    app.usecase(AccessRoleList)
        .usecase(AccessRoleGet)
        .usecase(AccessUserRolesSet)
        .usecase(AccessEffectiveGet)
        .usecase(AccessPermissionTreeGet);
}
