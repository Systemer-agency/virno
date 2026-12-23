//! `user.list {includeDisabled?, includeSystem?}` — the database users by name.
//!
//! Anyone who has logged in can read names and positions, as in «Хто працює» (`session.list`) and
//! in the «Користувачі» filter of the journal of changes (the chief accountant has `audit` without
//! `admin_users`). What only the user administrator needs (whether a password is set, the last
//! login, the creation time and the row version) comes only with `admin_users`.

use schemars::JsonSchema;
use serde::Serialize;

use crate::error::Result;
use crate::platform::access::{ADMIN_USERS, Perm};
use crate::usecase::Query;
use crate::users::User;

crate::input! {
    #[derive(Debug)]
    pub struct UserListInput {
        includeDisabled: "boolean",
        includeSystem: "boolean",
    }
}

/// A user of the list. The fields of the administration (`hasPassword`, `mustChangePassword`,
/// `version`, `createdAt`, `lastLoginAt`) are absent for a caller without the permission «Користувачі й ролі».
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct UserListItem {
    pub id: kernel::Id,
    pub name: String,
    /// `SYSTEM` or `PERSON`.
    #[schemars(extend("enum" = <crate::users::UserKind as crate::codes::CodeEnum>::CODES))]
    pub kind: String,
    pub position: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub has_password: Option<bool>,
    /// «Попросити змінити пароль під час першого входу»: the user has not set their own password
    /// yet.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub must_change_password: Option<bool>,
    pub disabled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    /// `null` if never logged in.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_login_at: Option<Option<String>>,
}

impl UserListItem {
    fn of(u: User, admin: bool) -> UserListItem {
        UserListItem {
            id: u.id,
            name: u.name,
            kind: u.kind,
            position: u.position,
            has_password: admin.then_some(u.has_password),
            must_change_password: admin.then_some(u.must_change_password),
            disabled: u.disabled,
            version: admin.then_some(u.version),
            created_at: admin.then_some(u.created_at),
            last_login_at: admin.then_some(u.last_login_at),
        }
    }
}

pub struct UserList;

impl Query for UserList {
    const NAME: &'static str = "user.list";
    /// Anyone who has logged in; the administration fields need `admin_users`.
    const ACCESS: crate::usecase::Access = crate::usecase::Access::Public;
    const DESCRIPTION: &'static str = "Користувачі бази";
    const DETAILS: &'static str =
        "hasPassword, version, createdAt, lastLoginAt — лише з правом «Користувачі й ролі».";
    const LABELS: &'static [(&'static str, &'static str)] = super::LABELS;
    type Speed = crate::usecase::Fast;
    type Input = UserListInput;
    type Output = Vec<UserListItem>;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: UserListInput,
        ctx: &dyn crate::InteractiveReads,
    ) -> Result<Vec<UserListItem>> {
        let admin = ctx.access().can(Perm::special(&ADMIN_USERS));
        Ok(ctx
            .users(crate::platform::users::UserFilter {
                // saturate: an optional parameter: disabled and system users are hidden unless asked
                include_disabled: input.include_disabled.unwrap_or(false),
                // saturate: an optional parameter: disabled and system users are hidden unless asked
                include_system: input.include_system.unwrap_or(false),
            })?
            .into_iter()
            .map(|u| UserListItem::of(u, admin))
            .collect())
    }
}
