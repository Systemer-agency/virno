//! `auth.user.list {baseId}`: lists a database's users for the login screen (opens the database,
//! running the migrations and the backup before them). A server with `OBLIK_LOGIN_BY_NAME` answers
//! only a session in that database ([`super::lists_hidden`]).

use engine::Error;
use schemars::JsonSchema;
use serde::Serialize;
use serde_json::Value;

use crate::usecases::{Ctx, ServerUseCase};

engine::input! {
    pub struct UsersInput {
        baseId: ["trim", "required", "string"],
    }
}

/// A user shown on the login screen.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LoginUser {
    pub id: engine::kernel::Id,
    pub name: String,
    pub position: String,
    pub has_password: bool,
}

/// The users of a database for the login screen.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LoginUsers {
    pub base: crate::auth::BaseRef,
    /// The database has no users yet: `auth.firstUser.create`.
    pub needs_first_user: bool,
    /// A user without a password may set it here themselves («Задайте пароль, щоб увійти»): only on
    /// this computer of `ledgerd app`. Elsewhere the database administrator issues it
    /// (`auth.password.set` returns 1007 `ADMIN_SETS_PASSWORD`).
    pub can_set_first_password: bool,
    pub users: Vec<LoginUser>,
}

#[derive(Default)]
pub struct AuthUserList;

impl ServerUseCase for AuthUserList {
    const NAME: &'static str = "auth.user.list";
    const ACCESS: crate::usecases::ServerAccess = crate::usecases::ServerAccess::Anonymous;
    const DESCRIPTION: &'static str =
        "Користувачі бази для екрана входу і чи потрібен перший користувач";
    const WORKFLOW: engine::usecase::Workflow = engine::usecase::Workflow {
        next: &["auth.login", "auth.firstUser.create"],
        ..engine::usecase::Workflow::NONE
    };
    const LABELS: &'static [(&'static str, &'static str)] = super::LABELS;
    const APP_MODE_ONLY: bool = false;
    const READ_ONLY: bool = true;
    type Input = UsersInput;
    type Output = LoginUsers;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, input: UsersInput, ctx: &mut Ctx<'_>) -> Result<LoginUsers, Error> {
        if super::lists_hidden(ctx.services())? && ctx.who().is_none_or(|s| s.base != input.base_id)
        {
            return Err(super::hidden_before_login(Self::NAME));
        }
        let (users, needs_first_user) = super::people(ctx, &input.base_id)?;
        let users = users
            .iter()
            .map(|u| LoginUser {
                id: u.id,
                name: u.name.clone(),
                position: u.position.clone(),
                has_password: u.has_password,
            })
            .collect();
        Ok(LoginUsers {
            base: crate::auth::BaseRef {
                name: ctx.services().base_name(&input.base_id),
                id: input.base_id,
            },
            needs_first_user,
            can_set_first_password: ctx.is_this_computer(),
            users,
        })
    }
}
