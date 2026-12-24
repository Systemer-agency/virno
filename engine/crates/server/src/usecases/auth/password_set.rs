//! `auth.password.set {baseId, userId, password, currentPassword?, serverPassword?}`: a user sets a
//! password at login and is logged in immediately. There is no login without a password:
//! `auth.login` by a user without one gets 1006 `PASSWORD_NOT_SET`, and by a user asked to change
//! the password that the administrator issued, 1006 `PASSWORD_CHANGE_REQUIRED`.
//!
//! There are two cases, each in one database transaction (the check and the write):
//!
//! * **«Задайте пароль, щоб увійти»**: a user without a password (added before passwords became
//!   required). Whoever picked the name first would take the user over, so only this computer of
//!   `ledgerd app`, the server administrator (`serverPassword`) or a database session with
//!   «Користувачі й ролі» may set it (`ServerAccess::FirstPassword`,
//!   `Ctx::may_set_first_password`); an anonymous network caller gets 1007 `ADMIN_SETS_PASSWORD`
//!   «Пароль цій людині задає адміністратор бази». The database journal records «Задано пароль під
//!   час входу».
//! * **«Задайте свій пароль»**: the administrator issued the password and asked for it to be
//!   changed at the first login (`user.create {mustChangePassword}`). `currentPassword` is the
//!   issued password, checked and counted like a login (with the `auth.login` pauses); the new
//!   password must differ from it. The journal records «Задано свій пароль під час першого входу».
//!
//! A user with their own password gets 1006 `PASSWORD_ALREADY_SET`: nobody can take them over.

use engine::{AuthErrorKind, Error};

use super::LoginOutput;
use crate::usecases::{Ctx, ServerUseCase};

engine::input! {
    pub struct PasswordSetInput {
        baseId: ["trim", "required", "string"],
        userId: ["required", "uuid"],
        password: ["required", "string", {"max_length": 128}],
        currentPassword: ["string", {"max_length": 128}],
    }
}

/// The reason recorded in the database journal when a user without a password sets their first one.
pub const REASON: &str = "Задано пароль під час входу";

/// The reason recorded in the database journal when a user sets their own password in place of the
/// one the administrator issued.
pub const REASON_OWN: &str = "Задано свій пароль під час першого входу";

/// What password the user has, read under the database mutex.
enum Has {
    /// No password: «Задайте пароль, щоб увійти».
    Nothing,
    /// The password the administrator gave, to be changed: its hash.
    GivenToChange(String),
    /// The user's own password.
    Own,
}

#[derive(Default)]
pub struct AuthPasswordSet;

impl ServerUseCase for AuthPasswordSet {
    const NAME: &'static str = "auth.password.set";
    /// Who can sign in to the database (`x-effect: ACCESS`).
    const EFFECT: engine::usecase::Effect = engine::usecase::Effect::Access;
    const SECRET_PARAMS: &'static [&'static str] = &["password", "currentPassword"];
    const ACCESS: crate::usecases::ServerAccess =
        crate::usecases::ServerAccess::FirstPassword(&engine::access::ADMIN_USERS);
    const ERRORS: &'static [engine::usecase::ErrorCode] =
        &[engine::usecase::ErrorCode::Refused("PASSWORD_ALREADY_SET")];
    const DESCRIPTION: &'static str =
        "Пароль людини під час входу — перший або свій замість пароля від адміністратора — і вхід";
    const DETAILS: &'static str = "Людина без пароля: лише на цьому комп'ютері (ledgerd app), з паролем адміністратора програми або в сеансі адміністратора бази (право «Користувачі й ролі»); з мережі без них — 1007 ADMIN_SETS_PASSWORD. Людина, якій адміністратор задав пароль із позначкою «попросити змінити» (auth.login — 1006 PASSWORD_CHANGE_REQUIRED): поточний пароль — той, що дав адміністратор, новий — інший. Людина зі своїм паролем — 1006 PASSWORD_ALREADY_SET.";
    const WORKFLOW: engine::usecase::Workflow = engine::usecase::Workflow {
        requires: &["auth.user.list"],
        ..engine::usecase::Workflow::NONE
    };
    const LABELS: &'static [(&'static str, &'static str)] = super::LABELS;
    const APP_MODE_ONLY: bool = false;
    type Input = PasswordSetInput;
    const RECEIPT: Option<crate::usecases::ServerReceipt> =
        Some(crate::usecases::ServerReceipt::Credential);
    type Output = LoginOutput;

    fn result_schema() -> Option<serde_json::Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, input: PasswordSetInput, ctx: &mut Ctx<'_>) -> Result<LoginOutput, Error> {
        crate::server_admin::check_length("password", &input.password)?;
        let app = ctx.app();
        let base = input.base_id.clone();
        super::keep_unknown_base_secret(ctx, &base).map_err(super::login::LoginRefusal::refuse)?;
        let (user, has) = ctx.with_base(&base, |conn| {
            let read = engine::ReadCtx::new(app, conn);
            let user = person(read.user_opt(&input.user_id)?)?;
            let has = match read.user_password_hash(&user.id)? {
                None => Has::Nothing,
                Some(hash) if user.must_change_password => Has::GivenToChange(hash),
                Some(_) => Has::Own,
            };
            Ok((user, has))
        })?;
        match has {
            Has::Own => Err(already_set()),
            Has::Nothing => first(ctx, &input, &base),
            Has::GivenToChange(hash) => own(ctx, &input, &base, &user, &hash),
        }
    }
}

/// A person in the database who is not disabled.
fn person(user: Option<engine::users::User>) -> Result<engine::users::User, Error> {
    let user = match user {
        Some(u) if u.is_person() => u,
        _ => {
            return Err(Error::auth(
                AuthErrorKind::UnknownUser,
                "Користувача не знайдено в цій базі",
            ));
        }
    };
    if user.disabled {
        return Err(Error::auth(
            AuthErrorKind::UserDisabled,
            format!(
                "Користувача «{}» вимкнено. Зверніться до колеги, щоб увімкнути його",
                user.name
            ),
        ));
    }
    Ok(user)
}

fn already_set() -> Error {
    Error::refused(
        "Пароль уже задано: увійдіть із ним",
        serde_json::json!({"kind": "PASSWORD_ALREADY_SET"}),
    )
}

/// «Задайте пароль, щоб увійти»: the permission check, re-reading the user, setting the password
/// and opening the session happen in one acquisition of the database mutex, so two simultaneous
/// calls cannot both set it.
fn first(ctx: &mut Ctx<'_>, input: &PasswordSetInput, base: &str) -> Result<LoginOutput, Error> {
    let (app, services) = (ctx.app(), ctx.services());
    let caller = ctx.caller().clone();
    let params = serde_json::json!({"baseId": base, "userId": input.user_id});
    let by_admin_of_server = ctx.server_admin();
    let (token, info) = ctx.with_base(base, |conn| {
        ctx.may_set_first_password(
            conn,
            base,
            AuthPasswordSet::NAME,
            &engine::access::ADMIN_USERS,
            &params,
        )?;
        let user = person(engine::ReadCtx::new(app, conn).user_opt(&input.user_id)?)?;
        // The database administrator sets it under their own name; the server administrator and the
        // user at this computer act under the target user's name.
        let actor = match ctx.who().filter(|s| s.base == base) {
            Some(s) if !by_admin_of_server && !ctx.is_this_computer() => s.actor(),
            _ => engine::Actor {
                client: caller.peer.clone(),
                ..engine::Actor::user(user.id, &user.name)
            },
        };
        set_and_open(
            app, services, conn, base, &actor, &user, &caller, input, REASON, true,
        )
    })?;
    if by_admin_of_server && let Ok(dir) = services.bases() {
        let name = services.base_name(base);
        dir.record(&crate::usecases::infobase::event(
            ctx,
            crate::catalog::journal::Action::UserPasswordSet,
            base,
            &name,
            serde_json::json!({"userId": info.user_id.to_string()}),
        ));
    }
    Ok(super::logged_in(app, services, base, token, &info))
}

/// «Задайте свій пароль»: the password the administrator issued is checked the way `auth.login`
/// checks one (the attempt is counted before the check, with the address and user pauses). Then the
/// user, the hash and «попросити змінити» are read again in the same database acquisition as the
/// write and the new session.
fn own(
    ctx: &mut Ctx<'_>,
    input: &PasswordSetInput,
    base: &str,
    user: &engine::users::User,
    hash: &str,
) -> Result<LoginOutput, Error> {
    let Some(given) = input.current_password.as_deref().filter(|g| !g.is_empty()) else {
        return Err(Error::field(
            "currentPassword",
            "Введіть пароль, який дав адміністратор",
        ));
    };
    let peer = ctx.caller().peer.clone();
    let network = crate::auth::peer_network(&peer);
    let auth = &ctx.services().auth;
    auth.check_peer(&peer)?;
    ctx.with_base(base, |conn| auth.check_user(conn, &user.id, &network))?;
    let peer_attempt = auth.reserve_peer(&peer)?;
    let failures = match ctx.with_base(base, |conn| auth.reserve_user(conn, &user.id, &network)) {
        Ok(n) => n,
        Err(e) => {
            auth.release_peer(&peer, peer_attempt);
            return Err(e);
        }
    };
    if !engine::users::verify_password(given, hash) {
        auth.failed(base, &user.id, &peer, failures);
        return Err(Error::field("currentPassword", "Неправильний пароль"));
    }
    auth.release_peer(&peer, peer_attempt);
    ctx.with_base(base, |conn| auth.succeeded(conn, &user.id, &network))?;
    if input.password == given {
        return Err(Error::field(
            "password",
            "Новий пароль має відрізнятися від пароля, який дав адміністратор",
        ));
    }
    let (app, services) = (ctx.app(), ctx.services());
    let caller = ctx.caller().clone();
    let (token, info) = ctx.with_base(base, |conn| {
        let read = engine::ReadCtx::new(app, conn);
        let now = person(read.user_opt(&user.id)?)?;
        if read.user_password_hash(&user.id)?.as_deref() != Some(hash) {
            return Err(Error::field(
                "currentPassword",
                "Пароль користувача щойно змінено. Введіть пароль ще раз",
            ));
        }
        if !now.must_change_password {
            return Err(already_set());
        }
        let actor = engine::Actor {
            client: caller.peer.clone(),
            ..engine::Actor::user(now.id, &now.name)
        };
        set_and_open(
            app, services, conn, base, &actor, &now, &caller, input, REASON_OWN, false,
        )
    })?;
    Ok(super::logged_in(app, services, base, token, &info))
}

/// Sets the password of `user`, ends all of their existing sessions (a password change ends the
/// user's other sessions, and here the call itself opens the one that remains) and opens the new
/// session, all in **one transaction** on `conn` (with the `base` mutex held). So no old session
/// can make a call after the new password takes effect, and if ending or opening a session fails,
/// the password stays unchanged.
#[expect(
    clippy::too_many_arguments,
    reason = "the application, the services, the connection, the base, who, whose, from where, the input, why and whether only a first one"
)]
fn set_and_open(
    app: &engine::App,
    services: &crate::services::Services,
    conn: &mut rusqlite::Connection,
    base: &str,
    actor: &engine::Actor,
    user: &engine::users::User,
    caller: &crate::auth::Caller,
    input: &PasswordSetInput,
    reason: &str,
    only_unset: bool,
) -> Result<(String, crate::auth::SessionInfo), Error> {
    // The writer of the sessions owns the transaction: the memory of the live tokens learns the new
    // password and the ends after their commit.
    services.auth.write(conn, |tx| {
        let conn = tx.conn();
        let user = app.set_user_password_as(
            conn,
            actor,
            AuthPasswordSet::NAME,
            &user.id,
            &input.password,
            reason,
            only_unset,
        )?;
        crate::usecases::session::end_user_sessions_on(
            app,
            &services.auth,
            conn,
            base,
            &user.id,
            None,
            crate::usecases::session::PASSWORD_CHANGED,
            actor,
        )?;
        super::open_session_on(
            app,
            services,
            conn,
            base,
            &user,
            caller,
            super::Verified::Created,
        )
    })
}
