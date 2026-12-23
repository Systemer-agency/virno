//! `user.create {name, position?, password, mustChangePassword?, kind?, roles?}` — a new user of
//! the base, a person (`kind: PERSON`, the only value). The password is required
//! (a person without one would be taken over by whoever chooses his name first
//! on the login screen of a server); `mustChangePassword` (default `false`; the form of the client
//! asks it by default) — «попросити змінити пароль під час першого входу». `roles` — the codes of his roles
//! (`[]` — explicitly none), required but for the first person of a base, who is «Адміністратор»:
//! nobody becomes one because a caller forgot the field. An AI agent is not a user:
//! it acts on behalf of the person who issued it a token
//! (`user.agentToken.create`).

use crate::ctx::WriteCtx;
use crate::error::Result;
use crate::usecase::Command;
use crate::users::{NewUser, User, UserKind};

/// The kinds of a user `user.create` makes: a person only (the system user is the base's own).
#[derive(Debug, Clone, Copy, PartialEq, Eq, crate::CodeEnum)]
enum NewUserKind {
    #[value(code = UserKind::Person.code())]
    Person,
}

crate::input! {
    #[derive(Debug)]
    pub struct UserCreateInput {
        name: ["trim", "required", "string", {"max_length": 100}],
        position: ["trim", "string", {"max_length": 100}],
        password: ["string", {"max_length": 128}],
        mustChangePassword: "boolean",
        kind: {"one_of": NewUserKind},
        roles: [{"list_of": ["required", "string"]}],
    }
}

pub struct UserCreate;

impl Command for UserCreate {
    const EFFECT: crate::usecase::WriteEffect = crate::usecase::WriteEffect::Access;
    const NAME: &'static str = "user.create";
    /// The users of the base (`admin_users`).
    const ACCESS: crate::usecase::Access =
        crate::usecase::Access::special(&crate::platform::access::ADMIN_USERS);
    const DESCRIPTION: &'static str = "Створення користувача";
    const DETAILS: &'static str = "password — обов'язковий (6–128 символів); mustChangePassword (типово false; форма «Новий користувач» — так) — людина задасть свій пароль під час першого входу (auth.login відповідає 1006 PASSWORD_CHANGE_REQUIRED, далі auth.password.set з currentPassword). roles — коди ролей бази (access.role.list), [] — без ролей; обов'язкове для всіх, крім першого користувача бази: він «Адміністратор». Змінює ролі access.userRoles.set.";
    const LABELS: &'static [(&'static str, &'static str)] = super::LABELS;
    const AUDIT_KIND: Option<crate::audit::AuditKind> = Some(crate::audit::AuditKind::Users);
    const SECRET_PARAMS: &'static [&'static str] = &["password"];
    type Input = UserCreateInput;
    type Output = kernel::Id;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<User>()
    }

    fn respond(
        &self,
        done: &kernel::Id,
        ctx: &dyn crate::InteractiveReads,
    ) -> Result<serde_json::Value> {
        Ok(serde_json::to_value(ctx.user(done)?)?)
    }

    fn execute(&self, input: UserCreateInput, ctx: &mut WriteCtx<'_>) -> Result<kernel::Id> {
        ctx.create_user(NewUser {
            name: input.name,
            // saturate: an optional parameter: a user without a position has an empty one
            position: input.position.unwrap_or_default(),
            password: input.password,
            // without it — no (the tools log in as the people they make); the form asks it by default
            must_change_password: input.must_change_password == Some(true),
            roles: input.roles,
        })
        .map(|u| u.id)
    }
}
