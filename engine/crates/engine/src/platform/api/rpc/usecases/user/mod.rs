//! `user.*` — the database users. Creating, renaming and disabling them requires the permission to
//! manage users, and so does setting the password of another user; the journal records who did it
//! (group `users`).
//!
//! `user.agentToken.*` — agent tokens: a user issues a token to themselves, and the agent acts on
//! that user's behalf. Only a person manages them (`x-agent: NEVER`; the dispatcher rejects agent
//! tokens).

mod agent_token_create;
mod agent_token_list;
mod agent_token_revoke;
mod create;
mod disable;
mod enable;
mod list;
mod set_password;
mod update;

pub use agent_token_create::{AgentTokenCreate, AgentTokenCreateInput};
pub use agent_token_list::{AgentTokenList, AgentTokenListInput};
pub use agent_token_revoke::{AgentTokenRevoke, AgentTokenRevokeInput};
pub use create::{UserCreate, UserCreateInput};
pub use disable::UserDisable;
pub use enable::UserEnable;
pub use list::{UserList, UserListInput};
pub use set_password::{UserSetPassword, UserSetPasswordInput};
pub use update::{UserUpdate, UserUpdateInput};

use crate::app::CoreBuilder;

crate::input! {
    /// `{id}` of a user.
    #[derive(Debug)]
    pub struct UserIdInput {
        id: ["required", "uuid"],
    }
}

pub(crate) const LABELS: &[(&str, &str)] = &[
    ("id", "Користувач"),
    ("name", "Ім'я"),
    ("position", "Посада"),
    ("password", "Пароль"),
    ("currentPassword", "Поточний пароль"),
    (
        "mustChangePassword",
        "Попросити змінити пароль під час першого входу",
    ),
    ("version", "Версія"),
    ("includeDisabled", "Показати вимкнених"),
    ("includeSystem", "Показати службового"),
    ("kind", "Вид користувача"),
    ("roles", "Ролі"),
    ("user", "Користувач"),
    ("label", "Призначення токена"),
    ("access", "Доступ"),
    ("includeRevoked", "Показати відкликані"),
];

pub(crate) fn register(app: &mut CoreBuilder<'_>) {
    app.usecase(UserList)
        .usecase(UserCreate)
        .usecase(UserUpdate)
        .usecase(UserSetPassword)
        .usecase(UserDisable)
        .usecase(UserEnable)
        .usecase(AgentTokenList)
        .usecase(AgentTokenCreate)
        .usecase(AgentTokenRevoke);
}
