//! `auth.name.login {base, user, password}`: logs a user in by the names they type, of the database
//! and their own, instead of the ids that `infobase.list` and `auth.user.list` give. This is the
//! login of a server open to the internet (`OBLIK_LOGIN_BY_NAME`, [`super::lists_hidden`]), where
//! those lists are shown to nobody before the login.
//!
//! A stranger learns nothing from a rejection: an unknown database, an unknown user, a user without
//! a password and a wrong password all get the same 1001 under «Пароль», after the same work (a
//! dummy hash is checked where there is none) and with the attempt counted against the address. The
//! real reason is only in the request log. What a person needs to act on is told as in
//! `auth.login`: a pause after failed attempts, and, once the password proved right, 1006
//! `PASSWORD_CHANGE_REQUIRED`, here with the ids that `auth.password.set` asks for.
//!
//! Names are compared as people type them: letter case, spaces, quotation marks, apostrophes and
//! hyphens do not matter («ТОВ «Ромашка»» and «тов ромашка» are one name), but if several names
//! differ only in these, only the exact one is taken.

use std::sync::LazyLock;

use engine::{Error, kernel::Id};

use super::LoginOutput;
use super::login::{LoginRefusal, NotIn, attempt, paused_or};
use crate::usecases::{Ctx, ServerUseCase};

engine::input! {
    pub struct NameLoginInput {
        base: ["trim", "required", "string", {"max_length": 200}],
        user: ["trim", "required", "string", {"max_length": 200}],
        password: "string",
    }
}

/// The one answer to wrong names and to a wrong password.
pub const WRONG: &str = "Неправильна назва бази, ім'я або пароль";

/// The hash of a password nobody has.
static NOBODY: LazyLock<Option<String>> =
    // saturate: without the hash an unknown name is still refused, only faster
    LazyLock::new(|| engine::users::hash_password("немає такої людини").ok());

#[derive(Default)]
pub struct NameLogin;

impl ServerUseCase for NameLogin {
    const NAME: &'static str = "auth.name.login";
    /// Who can sign in to the database (`x-effect: ACCESS`).
    const EFFECT: engine::usecase::Effect = engine::usecase::Effect::Access;
    const SECRET_PARAMS: &'static [&'static str] = &["password"];
    const ACCESS: crate::usecases::ServerAccess = crate::usecases::ServerAccess::Anonymous;
    const ERRORS: &'static [engine::usecase::ErrorCode] = &[
        engine::usecase::ErrorCode::Business,
        engine::usecase::ErrorCode::Refused("PASSWORD_CHANGE_REQUIRED"),
    ];
    const DESCRIPTION: &'static str = "Вхід у базу за її назвою та ім'ям користувача";
    const DETAILS: &'static str = "Для сервера, який не показує переліку баз і людей до входу (auth.status.get → loginByName). Регістр літер, пробіли, лапки, апострофи й дефіси в назвах не мають значення. Невідома база, невідоме ім'я й неправильний пароль мають одну відповідь — 1001 на полі password. 1006 PASSWORD_CHANGE_REQUIRED містить baseId і userId для auth.password.set.";
    const WORKFLOW: engine::usecase::Workflow = engine::usecase::Workflow {
        requires: &["auth.status.get"],
        ..engine::usecase::Workflow::NONE
    };
    const LABELS: &'static [(&'static str, &'static str)] = &[
        ("base", "Назва бази"),
        ("user", "Ваше ім'я"),
        ("password", "Пароль"),
    ];
    type Input = NameLoginInput;
    const RECEIPT: Option<crate::usecases::ServerReceipt> =
        Some(crate::usecases::ServerReceipt::Credential);
    type Output = LoginOutput;

    fn result_schema() -> Option<serde_json::Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, input: NameLoginInput, ctx: &mut Ctx<'_>) -> Result<LoginOutput, Error> {
        // saturate: a login without a password yields an empty one, which is rejected here
        let given = input.password.as_deref().unwrap_or_default();
        if given.is_empty() {
            return Err(LoginRefusal::EmptyPassword.refuse());
        }
        let peer = ctx.caller().peer.clone();
        ctx.services()
            .auth
            .check_peer(&peer)
            .map_err(|e| paused_or(e, LoginRefusal::AddressPaused).into_error())?;
        let Some((base, user)) = find(ctx, &input.base, &input.user)? else {
            return Err(unknown(ctx, &peer, given, &LoginRefusal::UnknownUser));
        };
        match attempt(ctx, &base, &user, given) {
            Ok(session) => Ok(session),
            Err(NotIn::Refused(LoginRefusal::WrongPassword)) => {
                Err(wrong(&LoginRefusal::WrongPassword))
            }
            // The password was right: the ids tell nothing new to whoever knows it.
            Err(NotIn::Refused(r @ LoginRefusal::PasswordChangeRequired)) => {
                Err(with_ids(r.refuse(), &base, &user))
            }
            Err(NotIn::Refused(
                r @ (LoginRefusal::UnknownUser
                | LoginRefusal::UserDisabled { .. }
                | LoginRefusal::PasswordNotSet),
            )) => Err(unknown(ctx, &peer, given, &r)),
            Err(e) => Err(e.into_error()),
        }
    }
}

/// The rejection `e` with the ids of the database and the user it is about.
fn with_ids(mut e: Error, base: &str, user: &Id) -> Error {
    if let Error::Refused { data, .. } = &mut e {
        data["baseId"] = base.into();
        data["userId"] = user.to_string().into();
    }
    e
}

/// The answer [`WRONG`]; the log line gets the real reason.
fn wrong(why: &LoginRefusal) -> Error {
    crate::logging::note_refusal(why.code());
    Error::field("password", WRONG)
}

/// [`wrong`] where no password was checked: the attempt still counts against the address and takes
/// the time of a check, so neither the answer nor its delay tells that the name does not exist.
fn unknown(ctx: &Ctx<'_>, peer: &str, given: &str, why: &LoginRefusal) -> Error {
    if let Err(e) = ctx.services().auth.reserve_peer(peer) {
        return paused_or(e, LoginRefusal::AddressPaused).into_error();
    }
    if let Some(hash) = NOBODY.as_deref() {
        engine::users::verify_password(given, hash);
    }
    wrong(why)
}

/// The database and the user with the typed names, if there is exactly one of each.
fn find(ctx: &mut Ctx<'_>, base: &str, user: &str) -> Result<Option<(String, Id)>, Error> {
    let registry = ctx.services().bases()?.registry()?;
    let Some(found) = by_name(
        registry.bases.iter().map(|b| (b.name.as_str(), &b.id)),
        base,
    ) else {
        return Ok(None);
    };
    let (people, _) = super::people(ctx, found)?;
    Ok(
        by_name(people.iter().map(|u| (u.name.as_str(), &u.id)), user)
            .map(|id| (found.clone(), *id)),
    )
}

/// What `name` names among `names`: the exact name (as the uniqueness of names compares them), else
/// the only one with the same [`letters`].
fn by_name<'a, T>(names: impl Iterator<Item = (&'a str, T)> + Clone, name: &str) -> Option<T> {
    let exact = engine::users::name_key(name);
    if let Some((_, found)) = names
        .clone()
        .find(|(n, _)| engine::users::name_key(n) == exact)
    {
        return Some(found);
    }
    let typed = letters(name);
    if typed.is_empty() {
        return None;
    }
    let mut alike = names.filter(|(n, _)| letters(n) == typed);
    let (_, found) = alike.next()?;
    alike.next().is_none().then_some(found)
}

/// The words of a name in lowercase: letters and digits only, an apostrophe dropped inside its word.
fn letters(name: &str) -> String {
    name.to_lowercase()
        .replace(['\'', '’', 'ʼ', '`', '‘'], "")
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_found_as_people_type_it() {
        let names = ["ТОВ «Ромашка-Плюс»", "ФОП Мар’яна Ткач", "Архів", "«Архів»"];
        let find = |typed: &str| by_name(names.iter().enumerate().map(|(i, n)| (*n, i)), typed);
        for typed in [
            "ТОВ «Ромашка-Плюс»",
            "тов ромашка плюс",
            " ТОВ  \"Ромашка-Плюс\" ",
        ] {
            assert_eq!(find(typed), Some(0), "{typed}");
        }
        assert_eq!(find("фоп мар'яна ткач"), Some(1));
        // Two names that differ only in the quotation marks: only the exact one.
        assert_eq!(find("архів"), Some(2));
        assert_eq!(find("«архів»"), Some(3));
        assert_eq!(find("\"Архів\""), None);
        for typed in ["ромашка", "", "«»", "ТОВ"] {
            assert_eq!(find(typed), None, "{typed}");
        }
    }
}
