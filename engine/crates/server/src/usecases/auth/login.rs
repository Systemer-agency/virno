//! `auth.login {baseId, userId, password}`: logs a user into a database and returns
//! `{token, session}`. Failed attempts are limited (1006): per user and network in the database
//! (`sys_core_auth_failures`), and per address in the process (`crate::auth`). A disabled user gets
//! 1007. A password is always required: a user without one gets 1006 `PASSWORD_NOT_SET` and sets it
//! with `auth.password.set`. A correct password that the administrator issued with «попросити
//! змінити пароль під час першого входу» opens no session: the user gets 1006
//! `PASSWORD_CHANGE_REQUIRED` and sets their own with `auth.password.set {currentPassword}`.
//!
//! Every login rejection is a [`LoginRefusal`]. One value provides both the response to the user
//! and the code in the request log line (`refusal`, `crate::logging`), so the stand analytics can
//! tell «Введіть пароль» from «Неправильний пароль» and from a user without a password, without the
//! name, the password or any other value of the request.

use engine::{AuthErrorKind, Error};

use super::LoginOutput;
use crate::usecases::{Ctx, ServerUseCase};

engine::input! {
    pub struct LoginInput {
        baseId: ["trim", "required", "string"],
        userId: ["required", "uuid"],
        password: "string",
    }
}

#[derive(Default)]
pub struct Login;

impl ServerUseCase for Login {
    const NAME: &'static str = "auth.login";
    /// Who can sign in to the database (`x-effect: ACCESS`).
    const EFFECT: engine::usecase::Effect = engine::usecase::Effect::Access;
    const SECRET_PARAMS: &'static [&'static str] = &["password"];
    const ACCESS: crate::usecases::ServerAccess = crate::usecases::ServerAccess::Anonymous;
    const ERRORS: &'static [engine::usecase::ErrorCode] = &[
        engine::usecase::ErrorCode::NotFound,
        engine::usecase::ErrorCode::Business,
        engine::usecase::ErrorCode::Refused("PASSWORD_NOT_SET"),
        engine::usecase::ErrorCode::Refused("PASSWORD_CHANGE_REQUIRED"),
    ];
    const DESCRIPTION: &'static str = "Вхід у базу від імені користувача";
    const WORKFLOW: engine::usecase::Workflow = engine::usecase::Workflow {
        requires: &["auth.user.list"],
        inverse: Some("auth.logout"),
        ..engine::usecase::Workflow::NONE
    };
    const LABELS: &'static [(&'static str, &'static str)] = super::LABELS;
    const APP_MODE_ONLY: bool = false;
    type Input = LoginInput;
    const RECEIPT: Option<crate::usecases::ServerReceipt> =
        Some(crate::usecases::ServerReceipt::Credential);
    type Output = LoginOutput;

    fn result_schema() -> Option<serde_json::Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, input: LoginInput, ctx: &mut Ctx<'_>) -> Result<LoginOutput, Error> {
        // saturate: a login without a password yields an empty one, which is rejected
        let given = input.password.as_deref().unwrap_or_default();
        attempt(ctx, &input.base_id, &input.user_id, given).map_err(NotIn::into_error)
    }
}

/// Why an attempt opened no session: the login was rejected, or something failed on the way (the
/// database cannot be read).
#[derive(Debug)]
pub(crate) enum NotIn {
    Refused(LoginRefusal),
    Failed(Error),
}

impl NotIn {
    /// The answer of `auth.login`: the rejection as it is.
    pub(crate) fn into_error(self) -> Error {
        match self {
            NotIn::Refused(r) => r.refuse(),
            NotIn::Failed(e) => e,
        }
    }
}

impl From<Error> for NotIn {
    fn from(e: Error) -> Self {
        NotIn::Failed(e)
    }
}

impl From<LoginRefusal> for NotIn {
    fn from(r: LoginRefusal) -> Self {
        NotIn::Refused(r)
    }
}

/// One attempt to sign in as user `user_id` of `base` with the password `given`: the pauses, the
/// user, the password, then the session. `auth.login` and `auth.name.login` share it.
pub(crate) fn attempt(
    ctx: &mut Ctx<'_>,
    base: &str,
    user_id: &engine::kernel::Id,
    given: &str,
) -> Result<LoginOutput, NotIn> {
    let peer = ctx.caller().peer.clone();
    let network = crate::auth::peer_network(&peer);
    let auth = &ctx.services().auth;
    // The per-address limit is kept in this process, the per-user limit in the database.
    auth.check_peer(&peer)
        .map_err(|e| paused_or(e, LoginRefusal::AddressPaused))?;
    super::keep_unknown_base_secret(ctx, base)?;
    let app = ctx.app();
    let (user, hash) = ctx.with_base(base, |conn| {
        if let Err(e) = auth.check_user(conn, user_id, &network) {
            return Ok(Err(paused_or(e, LoginRefusal::UserPaused)));
        }
        let read = engine::ReadCtx::new(app, conn);
        Ok(match read.user_opt(user_id)? {
            // An allow-list: only a person logs in with a password.
            Some(u) if u.is_person() => Ok((u, read.user_password_hash(user_id)?)),
            _ => Err(LoginRefusal::UnknownUser.into()),
        })
    })??;
    if user.disabled {
        return Err(LoginRefusal::UserDisabled { name: user.name }.into());
    }
    // A password is always required: a user without one sets it first (`auth.password.set`,
    // «Задайте пароль, щоб увійти»).
    let Some(hash) = &hash else {
        return Err(LoginRefusal::PasswordNotSet.into());
    };
    if given.is_empty() {
        return Err(LoginRefusal::EmptyPassword.into());
    }
    // The attempt is counted before the password is checked, atomically with the pause check,
    // so parallel attempts cannot all pass the check before one of them fails (the address
    // count under the cache lock, the user count in one database statement). A correct password
    // returns the attempt.
    let peer_attempt = auth
        .reserve_peer(&peer)
        .map_err(|e| paused_or(e, LoginRefusal::AddressPaused))?;
    let failures = match ctx.with_base(base, |conn| auth.reserve_user(conn, &user.id, &network)) {
        Ok(n) => n,
        Err(e) => {
            auth.release_peer(&peer, peer_attempt);
            return Err(paused_or(e, LoginRefusal::UserPaused));
        }
    };
    if !engine::users::verify_password(given, hash) {
        auth.failed(base, &user.id, &peer, failures);
        return Err(LoginRefusal::WrongPassword.into());
    }
    auth.release_peer(&peer, peer_attempt);
    ctx.with_base(base, |conn| auth.succeeded(conn, &user.id, &network))?;
    // The administrator issued this password: the user sets their own before working.
    if user.must_change_password {
        return Err(LoginRefusal::PasswordChangeRequired.into());
    }
    // The user and the hash are checked again where the session is opened, because the reads
    // above used earlier acquisitions of the database.
    let verified = super::Verified::Login {
        password_hash: Some(hash.as_str()),
    };
    Ok(super::login(ctx, base, &user, verified)?)
}

/// Why `auth.login` rejected the attempt: both the response to the user ([`LoginRefusal::refuse`])
/// and the code in the log line ([`LoginRefusal::code`]) come from this one value. The code is a
/// `&'static str` from this closed list, so the user's name (used in the message of
/// [`LoginRefusal::UserDisabled`]) and the password never reach the log.
#[derive(Debug)]
pub enum LoginRefusal {
    /// No such user in the database: the id matches nobody, or something that is not a person (1007
    /// `UNKNOWN_USER`).
    UnknownUser,
    /// The user is disabled (1007 `USER_DISABLED`); the name is used only in the message.
    UserDisabled { name: String },
    /// The user has no password yet (1006 `PASSWORD_NOT_SET`).
    PasswordNotSet,
    /// No password typed (1001 under «Пароль»).
    EmptyPassword,
    /// The password is wrong (1001 under «Пароль»).
    WrongPassword,
    /// A correct password that the administrator issued: the user sets their own first (1006
    /// `PASSWORD_CHANGE_REQUIRED`, no session).
    PasswordChangeRequired,
    /// The address is paused after failed attempts (1006): the answer of the limit as it is.
    AddressPaused(Error),
    /// The user is paused in the database after failed attempts (1006): the error is returned as it
    /// is.
    UserPaused(Error),
}

impl LoginRefusal {
    /// The code in the request log line (`refusal`).
    pub fn code(&self) -> &'static str {
        match self {
            LoginRefusal::UnknownUser => "UNKNOWN_USER",
            LoginRefusal::UserDisabled { .. } => "USER_DISABLED",
            LoginRefusal::PasswordNotSet => "PASSWORD_NOT_SET",
            LoginRefusal::EmptyPassword => "EMPTY_PASSWORD",
            LoginRefusal::WrongPassword => "WRONG_PASSWORD",
            LoginRefusal::PasswordChangeRequired => "PASSWORD_CHANGE_REQUIRED",
            LoginRefusal::AddressPaused(_) => "ADDRESS_PAUSED",
            LoginRefusal::UserPaused(_) => "USER_PAUSED",
        }
    }

    /// The error returned to the user; the code is noted for the call's log line
    /// (`crate::logging::note_refusal`).
    pub fn refuse(self) -> Error {
        crate::logging::note_refusal(self.code());
        match self {
            LoginRefusal::UnknownUser => Error::auth(
                AuthErrorKind::UnknownUser,
                "Користувача не знайдено в цій базі",
            ),
            LoginRefusal::UserDisabled { name } => Error::auth(
                AuthErrorKind::UserDisabled,
                format!("Користувача «{name}» вимкнено. Зверніться до колеги, щоб увімкнути його"),
            ),
            LoginRefusal::PasswordNotSet => password_not_set(),
            LoginRefusal::EmptyPassword => Error::field("password", "Введіть пароль"),
            LoginRefusal::WrongPassword => Error::field("password", "Неправильний пароль"),
            LoginRefusal::PasswordChangeRequired => password_change_required(),
            LoginRefusal::AddressPaused(e) | LoginRefusal::UserPaused(e) => e,
        }
    }
}

/// Converts an error from a pause check (`AuthService::check_peer`, `reserve_peer`, `check_user`,
/// `reserve_user`): the pause itself (1006, the only business error they return) becomes the
/// rejection `pause`; anything else (the database cannot be read) passes through unchanged.
pub(crate) fn paused_or(e: Error, pause: fn(Error) -> LoginRefusal) -> NotIn {
    if matches!(e, Error::Business(_)) {
        NotIn::Refused(pause(e))
    } else {
        NotIn::Failed(e)
    }
}

/// 1006 `PASSWORD_CHANGE_REQUIRED`: a correct password that the administrator issued with
/// «попросити змінити пароль під час першого входу» (the user sets their own with
/// `auth.password.set {currentPassword}`).
pub(crate) fn password_change_required() -> Error {
    Error::refused(
        "Адміністратор бази просить задати свій пароль: введіть новий пароль двічі",
        serde_json::json!({"kind": "PASSWORD_CHANGE_REQUIRED"}),
    )
}

/// 1006 `PASSWORD_NOT_SET`: the user has no password yet (in a database of epoch 8 made before
/// passwords became required, or a user added without one).
pub(crate) fn password_not_set() -> Error {
    Error::refused(
        "Пароль ще не задано. Задайте пароль, щоб увійти",
        serde_json::json!({"kind": "PASSWORD_NOT_SET"}),
    )
}
