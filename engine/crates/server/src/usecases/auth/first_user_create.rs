//! `auth.firstUser.create {baseId, name, position?, password, serverPassword}`: creates the first
//! user of a database that has no users yet (a database made by the console, adopted from a copy,
//! or created without `firstUser`) and logs them in immediately.
//!
//! It is a server action. Whoever creates the first user becomes the administrator of the database,
//! so the call requires the password of the server administrator (`ServerAccess::ServerAdmin`,
//! checked by the dispatcher); otherwise the first one to reach the server would become
//! «Адміністратор» of somebody else's database. The user gets a password right away, because there
//! is no login without one.

use engine::Error;
use serde_json::json;

use super::LoginOutput;
use crate::usecases::{Ctx, ServerUseCase};

engine::input! {
    pub struct SetupInput {
        baseId: ["trim", "required", "string"],
        name: ["trim", "required", "string", {"max_length": 100}],
        position: ["trim", "string", {"max_length": 100}],
        password: ["required", "string", {"max_length": 128}],
    }
}

#[derive(Default)]
pub struct AuthFirstUserCreate;

impl ServerUseCase for AuthFirstUserCreate {
    const NAME: &'static str = "auth.firstUser.create";
    /// Who can sign in to the database (`x-effect: ACCESS`).
    const EFFECT: engine::usecase::Effect = engine::usecase::Effect::Access;
    const SECRET_PARAMS: &'static [&'static str] = &["password"];
    const ACCESS: crate::usecases::ServerAccess =
        crate::usecases::ServerAccess::ServerAdmin(crate::usecases::Origin::Any);
    const DESCRIPTION: &'static str =
        "Перший користувач бази без користувачів і вхід від його імені";
    const LABELS: &'static [(&'static str, &'static str)] = super::LABELS;
    const APP_MODE_ONLY: bool = false;
    type Input = SetupInput;
    const RECEIPT: Option<crate::usecases::ServerReceipt> =
        Some(crate::usecases::ServerReceipt::Credential);
    type Output = LoginOutput;

    fn result_schema() -> Option<serde_json::Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, input: SetupInput, ctx: &mut Ctx<'_>) -> Result<LoginOutput, Error> {
        crate::server_admin::check_length("password", &input.password)?;
        let (app, services) = (ctx.app(), ctx.services());
        let caller = ctx.caller().clone();
        let base = input.base_id.as_str();
        // The «no users yet» check, the new user and the session happen under one acquisition of
        // the database mutex, so two simultaneous anonymous calls cannot both become the first
        // user.
        let (token, info) = ctx.with_base(base, |conn| {
            let user = create_first_on(
                app,
                conn,
                &input.name,
                input.position.as_deref(),
                &input.password,
            )?;
            super::open_session_on(
                app,
                services,
                conn,
                base,
                &user,
                &caller,
                super::Verified::Created,
            )
        })?;
        if let Ok(dir) = services.bases() {
            dir.record(
                &crate::catalog::journal::Event::of_call(
                    crate::catalog::journal::Action::FirstUserCreated,
                    &caller,
                    ctx.who(),
                )
                .base(base, &services.base_name(base))
                .details(json!({"userId": info.user_id.to_string(), "serverAdmin": true})),
            );
        }
        Ok(super::logged_in(app, services, base, token, &info))
    }
}

/// Creates the first user of the database of `conn` on behalf of «Система»
/// (`auth.firstUser.create`, `infobase.create {firstUser}`). Rejected if the database already has
/// users. The check and the creation use the same connection, under the database mutex that the
/// caller holds.
pub(crate) fn create_first_on(
    app: &engine::App,
    conn: &mut rusqlite::Connection,
    name: &str,
    position: Option<&str>,
    password: &str,
) -> Result<engine::users::User, Error> {
    if !engine::ReadCtx::new(app, conn).needs_first_user()? {
        return Err(Error::business(
            "У базі вже є користувачі — увійдіть або попросіть колегу додати вас",
        ));
    }
    let (v, _) = app.call(
        conn,
        "user.create",
        // The user's own password: they are not asked to change it.
        json!({"name": name, "position": position, "password": password, "mustChangePassword": false}),
    )?;
    let id = v["id"]
        .as_str()
        // saturate(own_value): the server's own response (user.create); a response without an id is
        // reported just below (ok_or_else)
        .and_then(|i| engine::kernel::Id::parse(i).ok())
        .ok_or_else(|| Error::internal("user.create без id"))?;
    engine::ReadCtx::new(app, conn).user(&id)
}
