//! `auth.*`: the server's login methods (listing a database's users, creating its first user,
//! setting the first password of a user without one, login and logout).

pub mod first_user_create;
pub mod login;
pub mod logout;
pub mod name_login;
pub mod password_set;
pub mod status_get;
pub mod user_list;

use engine::Error;
use engine::users::User;
use serde::Serialize;
use serde_json::json;

use super::Ctx;
use crate::auth::{SessionInfo, SessionView};

pub(crate) const LABELS: &[(&str, &str)] = &[
    ("baseId", "База"),
    ("userId", "Користувач"),
    ("name", "Ім'я"),
    ("position", "Посада"),
    ("password", "Пароль"),
    ("currentPassword", "Пароль від адміністратора"),
    ("serverPassword", "Пароль адміністратора програми"),
    ("token", "Токен сеансу"),
];

/// `{token, session}` of a new login.
/// The token of a new session and the session.
#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct LoginOutput {
    // A `Secret`: serializing it marks the response, so it is never compressed.
    /// The bearer token of the session (the `Authorization` header of every request).
    pub token: engine::usecase::Secret<String>,
    pub session: SessionView,
    /// The fingerprint of the metadata for this user (`engine::artifacts`): the client caches the
    /// metadata under it between sessions. `None` if the database could not be read for it just
    /// now.
    #[serde(rename = "metaHash", skip_serializing_if = "Option::is_none")]
    pub meta_hash: Option<String>,
}

/// Opens a session for `user` in `base` and writes «Увійшов» to the database journal. The login
/// counts as opening the database (`lastOpenedAt` in `infobase.list`).
pub(crate) fn login(
    ctx: &mut Ctx<'_>,
    base: &str,
    user: &User,
    verified: Verified<'_>,
) -> Result<LoginOutput, Error> {
    let caller = ctx.caller().clone();
    let (app, services) = (ctx.app(), ctx.services());
    let (token, info) = ctx.with_base(base, |conn| {
        open_session_on(app, services, conn, base, user, &caller, verified)
    })?;
    Ok(logged_in(app, services, base, token, &info))
}

/// A passwordless login for a use case of a server extension (`crate::extension`): opens a session
/// for user `user` of `base` (who must be a person, not disabled, the one the extension names) and
/// writes «Увійшов» to the database journal, as `auth.login` does. `check` is the extension's own
/// reason to let the user in; it is asked again in the session transaction (the database may have
/// been replaced meanwhile), and its error rejects the login. Only a use case calls this, with the
/// access its method declares; the program has no such method.
pub fn login_trusted(
    ctx: &mut Ctx<'_>,
    base: &str,
    user: &User,
    check: &dyn Fn() -> Result<(), Error>,
) -> Result<LoginOutput, Error> {
    if !user.is_person() || user.disabled {
        return Err(Error::auth(
            engine::AuthErrorKind::UnknownUser,
            "Користувача не знайдено в цій базі",
        ));
    }
    login(ctx, base, user, Verified::Trusted(check))
}

/// What was checked of the user before the session is opened.
#[derive(Clone, Copy)]
pub(crate) enum Verified<'a> {
    /// The user was created on the same connection in the same acquisition (the first user).
    Created,
    /// `auth.login`: the user was read in an earlier acquisition of the database, and the password
    /// (if any) was checked against this hash. Both are checked again in the session transaction,
    /// so a user who was disabled or given another password meanwhile gets no token.
    Login { password_hash: Option<&'a str> },
    /// A use case of a server extension (`crate::extension`) that logs in a user it names without a
    /// password ([`login_trusted`]): in the session transaction its own check must pass again, and
    /// the user must still exist, be a person and not be disabled.
    Trusted(&'a dyn Fn() -> Result<(), Error>),
}

/// Opens a session for `user` on `conn` of `base` (with its mutex held), writes «Увійшов» to its
/// journal and adds a `session` change to the database feed (so other users' «Сеанси» screen
/// re-reads the list), all in one transaction.
pub(crate) fn open_session_on(
    app: &engine::App,
    services: &crate::services::Services,
    conn: &mut rusqlite::Connection,
    base: &str,
    user: &User,
    caller: &crate::auth::Caller,
    verified: Verified<'_>,
) -> Result<(String, SessionInfo), Error> {
    services.auth.write(conn, |tx| {
        match verified {
            Verified::Login { password_hash } => recheck(app, tx.conn(), user, password_hash)?,
            Verified::Trusted(check) => recheck_trusted(app, tx.conn(), user, check)?,
            Verified::Created => {}
        }
        let (token, info) = tx.open(base, user, caller)?;
        let conn = tx.conn();
        app.write_user_event(
            conn,
            &info.actor(),
            "auth.login",
            &user.id,
            "LOGIN",
            json!({"sessionId": info.id, "peer": info.peer, "agent": info.agent}),
        )?;
        crate::usecases::session::record_change(app, conn, &info.actor(), &info.id, "LOGIN")?;
        Ok((token, info))
    })
}

/// Re-reads the login's user in the session transaction: they must still exist, not be disabled,
/// and have the password that was checked.
fn recheck(
    app: &engine::App,
    conn: &rusqlite::Connection,
    user: &User,
    password_hash: Option<&str>,
) -> Result<(), Error> {
    let read = engine::ReadCtx::new(app, conn);
    let Some(now) = read.user_opt(&user.id)? else {
        return Err(Error::auth(
            engine::AuthErrorKind::UnknownUser,
            "Користувача не знайдено в цій базі",
        ));
    };
    if now.disabled {
        return Err(Error::auth(
            engine::AuthErrorKind::UserDisabled,
            format!(
                "Користувача «{}» вимкнено. Зверніться до колеги, щоб увімкнути його",
                now.name
            ),
        ));
    }
    if read.user_password_hash(&user.id)?.as_deref() != password_hash {
        return Err(Error::field(
            "password",
            "Пароль користувача щойно змінено. Введіть пароль ще раз",
        ));
    }
    Ok(())
}

/// Re-checks a passwordless login (`Verified::Trusted`): first the extension's check, then the
/// user.
fn recheck_trusted(
    app: &engine::App,
    conn: &rusqlite::Connection,
    user: &User,
    check: &dyn Fn() -> Result<(), Error>,
) -> Result<(), Error> {
    check()?;
    match engine::ReadCtx::new(app, conn).user_opt(&user.id)? {
        Some(now) if now.is_person() && !now.disabled => Ok(()),
        _ => Err(Error::auth(
            engine::AuthErrorKind::UnknownUser,
            "Користувача не знайдено в цій базі",
        )),
    }
}

/// The login response; also records the login as the database's last opening.
pub(crate) fn logged_in(
    app: &engine::App,
    services: &crate::services::Services,
    base: &str,
    token: String,
    info: &SessionInfo,
) -> LoginOutput {
    // Log the user id, not the name: server logs go to a log collector, and a name is personal data
    // (the session journal in the database has the name).
    tracing::info!(base, user = %info.user_id, session = %info.id, peer = %info.peer, "вхід у базу");
    if let Ok(dir) = services.bases() {
        dir.touch_opened(base);
    }
    let name = services.base_name(base);
    // Reads the user's permissions after the session is opened and the database released.
    let meta_hash = services
        .with_base_read(app, base, |conn| {
            app.meta_hash_for_user(conn, &info.user_id)
        })
        .inspect_err(|e| tracing::warn!(base, "відбиток метаданих входу не прочитано: {e}"))
        // saturate: the session is already open and stays: the login does not fail because of the
        // optional fingerprint (`LoginOutput::meta_hash`, absent if the database could not be read
        // for it); the failure is logged, and the client gets the fingerprint with its first
        // `changes.since`
        .ok()
        .flatten();
    LoginOutput {
        token: engine::usecase::Secret::new(token),
        session: info.view(&name),
        meta_hash,
    }
}

/// Whether this server keeps its databases and their users to itself until the login
/// (`OBLIK_LOGIN_BY_NAME`): then `infobase.list` and `auth.user.list` answer only within a session,
/// and people sign in with typed names (`auth.name.login`). An empty server hides nothing: the first
/// start shows its steps as on any other.
pub(crate) fn lists_hidden(services: &crate::services::Services) -> Result<bool, Error> {
    if !names_are_typed(services) {
        return Ok(false);
    }
    Ok(!services.bases()?.registry()?.bases.is_empty())
}

/// Whether people type the names of their database and their own (`OBLIK_LOGIN_BY_NAME`); only a
/// server over a data directory has names to hide.
fn names_are_typed(services: &crate::services::Services) -> bool {
    services.is_app_mode() && services.server().login_names == crate::profile::LoginNames::Typed
}

/// Rejects an unknown database exactly as an unknown user of a known one, where the databases are
/// hidden ([`lists_hidden`]): their ids are made from their names, so «no such database» would
/// confirm a guessed name.
pub(crate) fn keep_unknown_base_secret(
    ctx: &Ctx<'_>,
    base: &str,
) -> Result<(), login::LoginRefusal> {
    let unknown = |dir: &crate::directory::CatalogDirectory| {
        dir.registry()
            .is_ok_and(|r| r.bases.iter().all(|b| b.id != base))
    };
    match ctx.services().bases() {
        Ok(dir) if names_are_typed(ctx.services()) && unknown(dir) => {
            Err(login::LoginRefusal::UnknownUser)
        }
        _ => Ok(()),
    }
}

/// 1007 `FORBIDDEN`, `reason: LOGIN_BY_NAME`: a list this server shows to nobody before the login
/// ([`lists_hidden`]).
pub(crate) fn hidden_before_login(method: &str) -> Error {
    Error::Auth {
        kind: engine::AuthErrorKind::Forbidden,
        message: "Цей сервер не показує баз і людей до входу: увійдіть за назвою бази, своїм ім'ям і паролем".into(),
        data: Some(json!({"method": method, "reason": "LOGIN_BY_NAME"})),
    }
}

/// The active users of a database, plus `true` if it has none yet.
pub(crate) fn people(ctx: &mut Ctx<'_>, base: &str) -> Result<(Vec<User>, bool), Error> {
    let app = ctx.app();
    ctx.with_base(base, |conn| {
        let read = engine::ReadCtx::new(app, conn);
        // The login screen lists people only (an allow-list of the kind).
        let people = read
            .users(engine::users::UserFilter::ENABLED)?
            .into_iter()
            .filter(engine::users::User::is_person)
            .collect();
        Ok((people, read.needs_first_user()?))
    })
}

/// The session view for `auth.status.get`.
pub(crate) fn session_view(ctx: &Ctx<'_>, s: &SessionInfo) -> SessionView {
    s.view(&ctx.services().base_name(&s.base))
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::kernel::Id;

    fn sessions(conn: &rusqlite::Connection) -> i64 {
        conn.query_row("SELECT count(*) FROM sys_core_auth_sessions", [], |r| {
            r.get(0)
        })
        .unwrap()
    }

    /// `auth.login` reads the user and checks the password in acquisitions of the database that
    /// precede the one opening the session. A user disabled or given another password in between
    /// gets no token, because both are read again in the session transaction.
    #[test]
    fn a_session_is_not_opened_for_a_user_changed_since_the_check() {
        let app = crate::build_app_of(&crate::Edition::BARE, None).expect("app");
        let mut conn = app.open_in_memory().expect("base");
        let call = |conn: &mut rusqlite::Connection, method: &str, params: serde_json::Value| {
            app.call(conn, method, params).expect(method).0
        };
        // A colleague: the last active user cannot be disabled.
        call(
            &mut conn,
            "user.create",
            serde_json::json!({"name": "Олег Петренко", "password": "пароль-олега"}),
        );
        let v = call(
            &mut conn,
            "user.create",
            serde_json::json!({"name": "Анна Коваль", "password": "пароль-анни",
                               "mustChangePassword": false, "roles": ["administrator"]}),
        );
        let id = Id::parse(v["id"].as_str().unwrap()).unwrap();
        // The user as `auth.login` read it: enabled, with this password.
        let user = engine::ReadCtx::new(&app, &conn).user(&id).unwrap();
        let read_hash = engine::ReadCtx::new(&app, &conn)
            .user_password_hash(&id)
            .unwrap();
        let services = crate::services::Services::single(app.open_in_memory().unwrap());
        let caller = crate::auth::Caller::local();
        let checked = Verified::Login {
            password_hash: read_hash.as_deref(),
        };
        // disabled meanwhile
        call(&mut conn, "user.disable", serde_json::json!({"id": id}));
        let e =
            open_session_on(&app, &services, &mut conn, "b", &user, &caller, checked).unwrap_err();
        assert!(e.to_string().contains("вимкнено"), "{e}");
        // Enabled again, but another password was set meanwhile.
        call(&mut conn, "user.enable", serde_json::json!({"id": id}));
        call(
            &mut conn,
            "user.setPassword",
            serde_json::json!({"id": id, "password": "Другий-пароль-1"}),
        );
        let e =
            open_session_on(&app, &services, &mut conn, "b", &user, &caller, checked).unwrap_err();
        assert!(e.to_string().contains("Пароль"), "{e}");
        assert_eq!(sessions(&conn), 0, "no session of the refused logins");
        // The user as it is now.
        let hash = engine::ReadCtx::new(&app, &conn)
            .user_password_hash(&id)
            .unwrap();
        let now = Verified::Login {
            password_hash: hash.as_deref(),
        };
        open_session_on(&app, &services, &mut conn, "b", &user, &caller, now).unwrap();
        assert_eq!(sessions(&conn), 1);
    }
}
