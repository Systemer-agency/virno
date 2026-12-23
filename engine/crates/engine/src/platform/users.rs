//! Users of a database: people who log in; the journal of changes says who did what.
//!
//! * **Roles** (`platform::access::roles`): the first person of a database (its creator) gets the
//!   role with every permission, «Адміністратор»; another one is made with the roles named in the
//!   call (`user.create`, none is given in silence), changed by `access.userRoles.set`. The
//!   dispatcher checks the permissions of the roles before every method (`platform::api::access`).
//!   Every write of a user raises the version of the permissions of the database and gives a row
//!   `access` of the feed of changes. A person cannot disable the last enabled person with
//!   «Користувачі й ролі».
//!
//! * A user lives in the database (`users`), so a copy of the database is self-contained.
//! * One field `name` (unique ignoring case and extra spaces) is both the login and the display
//!   name; a password is stored as an argon2id PHC string. A person is created with a password
//!   (nobody takes over a person without one), except the demo people of the seed, who get the
//!   known one right after; «попросити змінити пароль під час першого входу»
//!   (`users.password_change`, [`User::must_change_password`]) — the administrator gave the first
//!   password, the person sets his own at the first login.
//! * Users are never deleted, only disabled (a trigger forbids `DELETE`).
//! * The built-in user «Система» owns everything done before users existed, by CLI commands,
//!   seeders and requests without a session.
//! * **Agent tokens**: a user issues a token to **himself** (`user.agentToken.create`), and an LLM
//!   agent or a script calls the API with it **on behalf of that user, with that user's access** —
//!   it sees everything the user sees. The journal names the user, marked «через ШІ-агента»
//!   (`actor_kind = AGENT`); `user.disable` stops every token of the user at once. An agent is not
//!   a user: the kinds of a user are `SYSTEM` and `PERSON`.
//!
//! **Agent tokens.** A token is `agt_<id>_<secret>` (the server puts `<baseId>.` in front, like the
//! login tokens): `id` — the public id of the token (a UUID) as 32 hex digits; `secret` — 32 random
//! bytes as 64 hex digits. The database keeps only `sha256(secret)`, so the token is shown once and
//! a copy of the database gives no working token; the check finds the row by `id` and compares the
//! hashes in constant time (`subtle`). A token is never deleted, only revoked. Its grant
//! ([`AgentGrant`]): the access (`READ` — only methods that change nothing, `WRITE` — also data and
//! the books, never administration); the dispatcher checks every call against it in one place
//! (`platform::api::access`).

use std::time::Duration;

use argon2::Argon2;
use argon2::password_hash::phc::PasswordHash;
use argon2::password_hash::{PasswordHasher, PasswordVerifier};
use kernel::Id;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

use crate::audit::AuditEntry;
use crate::codes::CodeEnum;
use crate::ctx::{ReadCtx, WriteCtx, now_ts};
use crate::error::{AuthErrorKind, Error, Result};

/// The id of the built-in user «Система».
pub const SYSTEM_USER: Id = Id::from_u128(0x0000_0000_0000_8000_8000_0000_0000_0001);
/// Its name.
pub const SYSTEM_USER_NAME: &str = "Система";
/// Password length: no complexity rules.
pub const PASSWORD_MIN: usize = 6;
pub const PASSWORD_MAX: usize = 128;

/// The uniqueness key of a name: trimmed, inner spaces collapsed, Unicode lowercase.
pub fn name_key(name: &str) -> String {
    name.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// A name as shown: trimmed, inner spaces collapsed.
pub fn clean_name(name: &str) -> String {
    name.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Hashes `password` with argon2id, using the crate's default parameters (m = 19 MiB, t = 2, p = 1,
/// the OWASP recommendation (unverified)), into a PHC string.
pub fn hash_password(password: &str) -> Result<String> {
    Argon2::default()
        .hash_password(password.as_bytes())
        .map(|h| h.to_string())
        .map_err(|e| Error::internal(format!("не вдалося обчислити хеш пароля: {e}")))
}

/// Whether `password` matches the PHC string (`false` for a malformed hash).
pub fn verify_password(password: &str, phc: &str) -> bool {
    PasswordHash::new(phc).is_ok_and(|h| {
        Argon2::default()
            .verify_password(password.as_bytes(), &h)
            .is_ok()
    })
}

/// Which users a list includes besides the enabled people and agents: two named switches, so a call
/// cannot swap them (clippy-bools).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct UserFilter {
    /// The disabled users too.
    pub include_disabled: bool,
    /// The built-in system user too.
    pub include_system: bool,
}

impl UserFilter {
    /// The enabled users without the system one (the login screen, a list by default).
    pub const ENABLED: UserFilter = UserFilter {
        include_disabled: false,
        include_system: false,
    };
    /// Every user, including disabled ones and the system one.
    pub const ALL: UserFilter = UserFilter {
        include_disabled: true,
        include_system: true,
    };
}

/// A user as the API shows it (never the hash).
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct User {
    pub id: Id,
    pub name: String,
    /// The kind of the user ([`UserKind`]).
    #[schemars(with = "UserKind")]
    pub kind: String,
    pub position: String,
    pub has_password: bool,
    /// The administrator set the password and asked the user to change it at first login: logging
    /// in with it returns 1006 `PASSWORD_CHANGE_REQUIRED` until the user sets their own
    /// (`auth.password.set {currentPassword}`).
    pub must_change_password: bool,
    pub disabled: bool,
    pub version: i64,
    pub created_at: String,
    pub last_login_at: Option<String>,
}

/// The kind of a user (`pri_core_users.kind`, [`User::kind`]).
///
/// An open list: its column has no `CHECK`, because SQLite does not change a `CHECK` with `ALTER`,
/// and new kinds of actors and token accesses will appear after the launch (an integration user, a
/// token of a role). The writer takes the enum, so only its values are written; any other code is a
/// read error.
#[derive(Debug, Clone, Copy, PartialEq, Eq, crate::CodeEnum)]
pub enum UserKind {
    /// «Система» ([`SYSTEM_USER`]).
    #[value(code = "SYSTEM", label = "Система")]
    System,
    /// A person who logs in with a password.
    #[value(code = "PERSON", label = "Людина")]
    Person,
}

crate::labelled_codes!(UserKind, "UserKind");

impl User {
    pub fn is_system(&self) -> bool {
        self.kind == UserKind::System.code()
    }

    /// Whether the user is a person: the only kind that logs in with a password and is listed on
    /// the login screen. This is an allow-list: any other value of `kind` (never written by this
    /// version) cannot log in.
    pub fn is_person(&self) -> bool {
        self.kind == UserKind::Person.code()
    }

    /// `{before, after}` of the audit: only what the user sees, never the hash.
    fn audit_view(&self) -> Value {
        json!({"name": self.name, "kind": self.kind, "position": self.position,
               "disabled": self.disabled, "hasPassword": self.has_password})
    }
}

const USER_COLS: &str = "id, name, kind, position, password_hash IS NOT NULL, disabled, version, created_at, last_login_at, password_change";

fn row_to_user(r: &rusqlite::Row<'_>) -> rusqlite::Result<User> {
    Ok(User {
        id: r.get(0)?,
        name: r.get(1)?,
        kind: r.get(2)?,
        position: r.get(3)?,
        has_password: r.get(4)?,
        disabled: r.get(5)?,
        version: r.get(6)?,
        created_at: r.get(7)?,
        last_login_at: r.get(8)?,
        must_change_password: r.get(9)?,
    })
}

fn not_found(id: &Id) -> Error {
    Error::not_found("user", id, "Користувача не знайдено")
}

impl ReadCtx<'_> {
    /// A user by id.
    pub fn user_opt(&self, id: &Id) -> Result<Option<User>> {
        Ok(self
            .conn()
            .prepare_cached(&format!(
                "SELECT {USER_COLS} FROM pri_core_users WHERE id = ?1"
            ))?
            .query_row([id], row_to_user)
            .optional()?)
    }

    pub fn user(&self, id: &Id) -> Result<User> {
        self.user_opt(id)?.ok_or_else(|| not_found(id))
    }

    /// Users ordered by name; the built-in one and disabled ones only on request.
    pub fn users(&self, filter: UserFilter) -> Result<Vec<User>> {
        let UserFilter {
            include_disabled,
            include_system,
        } = filter;
        let mut stmt = self.conn().prepare_cached(&format!(
            "SELECT {USER_COLS} FROM pri_core_users
             WHERE (?1 OR disabled = 0) AND (?2 OR kind <> ?3)
             ORDER BY name_key"
        ))?;
        let rows = stmt.query_map(
            params![include_disabled, include_system, UserKind::System.sql()],
            row_to_user,
        )?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The PHC hash of a user's password (`None` if there is no password).
    pub fn user_password_hash(&self, id: &Id) -> Result<Option<String>> {
        Ok(self
            .conn()
            .prepare_cached("SELECT password_hash FROM pri_core_users WHERE id = ?1")?
            .query_row([id], |r| r.get::<_, Option<String>>(0))
            .optional()?
            .flatten())
    }

    /// Whether nobody can administer the database: there are no people yet, or none of the enabled
    /// ones may manage users (`admin_users`), as with the demo people of a demo database before its
    /// creator (the creator enters a name and password and becomes «Адміністратор», the seeding
    /// adds the demo people). The client shows «Перший користувач».
    pub fn needs_first_user(&self) -> Result<bool> {
        let n: i64 = self
            .conn()
            .prepare_cached("SELECT COUNT(*) FROM pri_core_users WHERE kind = ?1")?
            .query_row([UserKind::Person.sql()], |r| r.get(0))?;
        if n == 0 {
            return Ok(true);
        }
        // In an application without the permission «Користувачі й ролі» (no accounting core) every
        // person is «Адміністратор», so a database with people has its administrator.
        match crate::platform::access::roles::nobody_administers(self)? {
            Some(nobody) => Ok(nobody),
            None => Ok(false),
        }
    }

    /// The name of a user for the journal and the versions (`«Система»` for unknown ids and
    /// legacy rows without an author).
    pub fn user_name(&self, id: Option<&Id>) -> Result<String> {
        let Some(id) = id else {
            return Ok(SYSTEM_USER_NAME.to_string());
        };
        Ok(self
            .conn()
            .prepare_cached("SELECT name FROM pri_core_users WHERE id = ?1")?
            .query_row([id], |r| r.get(0))
            .optional()?
            .unwrap_or_else(|| SYSTEM_USER_NAME.to_string()))
    }

    fn name_taken(&self, key: &str, except: Option<&Id>) -> Result<bool> {
        Ok(self
            .conn()
            .prepare_cached(
                "SELECT 1 FROM pri_core_users WHERE name_key = ?1 AND (?2 IS NULL OR id <> ?2)",
            )?
            .query_row(params![key, except], |_| Ok(()))
            .optional()?
            .is_some())
    }
}

/// What `user.create` / `auth.firstUser.create` / `infobase.create {firstUser}` create.
#[derive(Debug, Clone, Default)]
pub struct NewUser {
    pub name: String,
    pub position: String,
    pub password: Option<String>,
    /// «Попросити змінити пароль під час першого входу» (`user.create {mustChangePassword}`).
    pub must_change_password: bool,
    /// The codes of his roles (`access.userRoles.set`), `Some([])` — explicitly none. `None`: only
    /// for the first person of a database, who is «Адміністратор»; for anyone else it is an error
    /// (1001), never a role nobody chose.
    pub roles: Option<Vec<String>>,
}

fn check_password(field: &str, password: &str) -> Result<()> {
    let n = password.chars().count();
    if n < PASSWORD_MIN {
        return Err(Error::field(
            field,
            format!("Пароль має бути щонайменше {PASSWORD_MIN} символів"),
        ));
    }
    if n > PASSWORD_MAX {
        return Err(Error::field(
            field,
            format!("Пароль має бути не довшим за {PASSWORD_MAX} символів"),
        ));
    }
    Ok(())
}

impl WriteCtx<'_> {
    fn user_entry(&mut self, action: &str, user: &User, details: Value) -> Result<()> {
        self.audit_entry(AuditEntry {
            action,
            entity: crate::audit::AuditEntity::User.into(),
            entity_id: user.id.to_string(),
            object_type: "user".into(),
            label: user.name.clone(),
            org: None,
            version: Some(user.version),
            details,
        })
    }

    /// Creates a user (`user.create`, `auth.firstUser.create`). Internal, because a module's use
    /// case calling it would create a user without the rights check and the journal of
    /// `user.create`. The password is required: otherwise whoever first picked the person's name on
    /// the login screen would choose their password.
    pub(crate) fn create_user(&mut self, input: NewUser) -> Result<User> {
        self.insert_person(input, true)
    }

    /// [`WriteCtx::create_user`]; `password_required: false` — only a demo person, whose known
    /// password [`WriteCtx::create_demo_person`] writes right after.
    fn insert_person(&mut self, input: NewUser, password_required: bool) -> Result<User> {
        let name = clean_name(&input.name);
        if name.is_empty() {
            return Err(Error::field("name", "Не заповнено поле «Ім'я»"));
        }
        let key = name_key(&name);
        let mut errors = Vec::new();
        if key == name_key(SYSTEM_USER_NAME) || self.name_taken(&key, None)? {
            errors.push(crate::error::FieldError::new(
                "name",
                format!("Користувач з іменем «{name}» уже є"),
            ));
        }
        let password = input.password.as_deref().filter(|p| !p.is_empty());
        if let Some(p) = password
            && let Err(Error::Validation { mut messages }) = check_password("password", p)
        {
            errors.append(&mut messages);
        }
        if password.is_none() && password_required {
            errors.push(crate::error::FieldError::new(
                "password",
                "Введіть пароль: без пароля людина не ввійде",
            ));
        }
        let first = self.needs_first_user()?;
        if input.roles.is_none() && !first {
            errors.push(
                crate::error::FieldError::new(
                    "roles",
                    "Вкажіть ролі нового користувача; порожній перелік створить людину без прав",
                )
                .with_code("REQUIRED"),
            );
        }
        Error::check(errors)?;
        let hash = match input.password.as_deref().filter(|p| !p.is_empty()) {
            Some(p) => Some(hash_password(p)?),
            None => None,
        };
        let id = Id::new();
        let now = now_ts();
        let by = self.actor().user_id;
        crate::platform::write_guard::platform_write(|| {
            self.conn().execute(
            "INSERT INTO pri_core_users(id, name, name_key, kind, position, password_hash, created_at, created_by, updated_at, password_change)
             VALUES (?1, ?2, ?3, ?9, ?4, ?5, ?6, ?7, ?6, ?8)",
            params![id, name, key, input.position.trim(), hash, now, by, input.must_change_password && hash.is_some(), UserKind::Person.sql()],
        )
        })?;
        let user = self.user(&id)?;
        let mut details = json!({"before": null, "after": user.audit_view()});
        if user.must_change_password {
            details["mustChangePassword"] = json!(true);
        }
        self.user_entry("USER_CREATE", &user, details)?;
        match &input.roles {
            // Only the first person of a database comes here without roles (checked above).
            None => self.make_administrator(&user)?,
            Some(codes) => {
                self.set_access_user_roles(&user.id, codes)?;
            }
        }
        self.notify(crate::audit::AuditEntity::User, user.id, "SAVED");
        self.access_changed()?;
        Ok(user)
    }

    /// A demo person of a demo database (`engine::demo::DemoPerson`): a user with the seed role
    /// `role` and the known password of the demo people (`engine::demo::DEMO_PASSWORD`, `demo`). It
    /// is shorter than [`PASSWORD_MIN`] by design: a demo database is not for real data, and its
    /// login screen names the password. Only the demo seeding creates such a user; the journal
    /// records that.
    pub(crate) fn create_demo_person(
        &mut self,
        name: &str,
        position: &str,
        role: &str,
        password_hash: &str,
    ) -> Result<User> {
        let user = self.insert_person(
            NewUser {
                name: name.to_string(),
                position: position.to_string(),
                password: None,
                must_change_password: false,
                roles: Some(vec![role.to_string()]),
            },
            false,
        )?;
        crate::platform::write_guard::platform_write(|| {
            self.conn().execute(
                "UPDATE pri_core_users SET password_hash = ?2, version = version + 1, updated_at = ?3 WHERE id = ?1",
                params![user.id, password_hash, now_ts()],
            )
        })?;
        let after = self.user(&user.id)?;
        self.user_entry(
            "PASSWORD_SET",
            &after,
            json!({"before": {"hasPassword": false},
                   "after": {"hasPassword": true},
                   "byOther": true,
                   "reason": "Демо-користувач: пароль demo"}),
        )?;
        self.notify(crate::audit::AuditEntity::User, user.id, "SAVED");
        self.access_changed()?;
        Ok(after)
    }

    /// Renames a user or changes the position (`user.update`), with the optimistic version.
    pub fn update_user(
        &mut self,
        id: &Id,
        version: i64,
        name: Option<&str>,
        position: Option<&str>,
    ) -> Result<User> {
        let before = self.user(id)?;
        if before.is_system() {
            return Err(Error::business("Службового користувача не можна змінити"));
        }
        if before.version != version {
            return Err(Error::conflict_with(
                format!(
                    "Поки ви редагували користувача «{}», його змінено (версія {}, у вашій формі — {version}). Оновіть дані й повторіть зміни",
                    before.name, before.version
                ),
                json!({"kind": "CONFLICT", "entity": "user", "id": id,
                       "currentVersion": before.version, "yourVersion": version}),
            ));
        }
        let new_name = match name {
            Some(n) => {
                let n = clean_name(n);
                if n.is_empty() {
                    return Err(Error::field("name", "Не заповнено поле «Ім'я»"));
                }
                let key = name_key(&n);
                if key == name_key(SYSTEM_USER_NAME) || self.name_taken(&key, Some(id))? {
                    return Err(Error::field(
                        "name",
                        format!("Користувач з іменем «{n}» уже є"),
                    ));
                }
                n
            }
            None => before.name.clone(),
        };
        // saturate: an optional parameter: the position stays unchanged if not given
        let new_position = position.map_or(before.position.clone(), |p| p.trim().to_string());
        crate::platform::write_guard::platform_write(|| {
            self.conn().execute(
                "UPDATE pri_core_users SET name = ?2, name_key = ?3, position = ?4, version = version + 1,
             updated_at = ?5 WHERE id = ?1",
                params![id, new_name, name_key(&new_name), new_position, now_ts()],
            )
        })?;
        let after = self.user(id)?;
        self.user_entry(
            "USER_UPDATE",
            &after,
            json!({"before": before.audit_view(), "after": after.audit_view()}),
        )?;
        self.notify(crate::audit::AuditEntity::User, *id, "SAVED");
        self.access_changed()?;
        Ok(after)
    }

    /// The first person of a database gets the role with every permission («Адміністратор»), when
    /// the database has it: somebody must give the roles to the others.
    fn make_administrator(&mut self, user: &User) -> Result<()> {
        let catalog = self.app().access_catalog();
        let Some(code) = crate::platform::access::store::everything_role(&catalog) else {
            return Ok(());
        };
        let Some(role) = crate::platform::access::store::live_role_id(self.conn(), &code)? else {
            return Ok(());
        };
        crate::platform::access::store::set_user_roles(self.conn(), &user.id, &[role])?;
        self.user_roles_entry(
            user,
            json!({"before": [], "after": [code],
                   "reason": "Перший користувач бази отримує роль «Адміністратор»"}),
        )
    }

    /// Sets a password (`user.setPassword`). Changing one's own existing password needs the current
    /// one; changing another user's password needs `admin_users` (the method's access), and the
    /// journal records it. A password cannot be cleared: without one a user cannot log in, so an
    /// empty one is 1001. `must_change` is «попросити змінити пароль під час першого входу» for
    /// another user's password; one's own password never asks for it (and clears it).
    pub fn set_user_password(
        &mut self,
        id: &Id,
        password: Option<&str>,
        current: Option<&str>,
        must_change: bool,
    ) -> Result<User> {
        let user = self.user(id)?;
        if user.is_system() {
            return Err(Error::business(
                "Службовому користувачу не можна задати пароль",
            ));
        }
        let Some(password) = password.filter(|p| !p.is_empty()) else {
            return Err(Error::field(
                "password",
                "Введіть пароль: без пароля увійти не можна, тож прибрати його не можна",
            ));
        };
        check_password("password", password)?;
        let password = Some(password);
        if self.actor().user_id == *id
            && let Some(hash) = self.user_password_hash(id)?
            && !current.is_some_and(|c| verify_password(c, &hash))
        {
            return Err(Error::field(
                "currentPassword",
                "Неправильний поточний пароль",
            ));
        }
        let hash = match password {
            Some(p) => Some(hash_password(p)?),
            None => None,
        };
        let by_other = self.actor().user_id != *id;
        let must_change = must_change && by_other;
        crate::platform::write_guard::platform_write(|| {
            self.conn().execute(
            "UPDATE pri_core_users SET password_hash = ?2, password_change = ?4, version = version + 1, updated_at = ?3 WHERE id = ?1",
            params![id, hash, now_ts(), must_change],
        )
        })?;
        let after = self.user(id)?;
        let mut details = json!({"before": {"hasPassword": user.has_password},
               "after": {"hasPassword": after.has_password},
               "byOther": by_other});
        if must_change {
            details["mustChangePassword"] = json!(true);
        }
        self.user_entry(
            if password.is_some() {
                "PASSWORD_SET"
            } else {
                "PASSWORD_CLEAR"
            },
            &after,
            details,
        )?;
        self.notify(crate::audit::AuditEntity::User, *id, "SAVED");
        self.access_changed()?;
        Ok(after)
    }

    /// Sets the password of person `id` outside `user.setPassword`, with `reason` in the journal.
    /// Used for the first password a user without one enters at login («Задано пароль під час
    /// входу», `only_unset`: rejected if the user already has one, so nobody can take over an
    /// account that has a password) and for one the operator sets on the machine
    /// (`ledgerd user set-password`, «Задано пароль з консолі»).
    pub fn set_password_with_reason(
        &mut self,
        id: &Id,
        password: &str,
        reason: &str,
        only_unset: bool,
    ) -> Result<User> {
        let user = self.user(id)?;
        if !user.is_person() {
            return Err(Error::business(
                "Службовому користувачу не можна задати пароль",
            ));
        }
        check_password("password", password)?;
        if only_unset && self.user_password_hash(id)?.is_some() {
            return Err(Error::refused(
                "Пароль уже задано: увійдіть із ним",
                json!({"kind": "PASSWORD_ALREADY_SET"}),
            ));
        }
        let hash = hash_password(password)?;
        // The user's own password (at login) or the operator's: no change is requested.
        crate::platform::write_guard::platform_write(|| {
            self.conn().execute(
                "UPDATE pri_core_users SET password_hash = ?2, password_change = 0, version = version + 1, updated_at = ?3 WHERE id = ?1",
                params![id, hash, now_ts()],
            )
        })?;
        let after = self.user(id)?;
        self.user_entry(
            "PASSWORD_SET",
            &after,
            json!({"before": {"hasPassword": user.has_password},
                   "after": {"hasPassword": true},
                   "byOther": self.actor().user_id != *id,
                   "reason": reason}),
        )?;
        self.notify(crate::audit::AuditEntity::User, *id, "SAVED");
        self.access_changed()?;
        Ok(after)
    }

    /// Disables or enables a user (`user.disable` / `user.enable`). The last active person and
    /// the built-in user cannot be disabled.
    pub fn set_user_disabled(&mut self, id: &Id, disabled: bool) -> Result<User> {
        let before = self.user(id)?;
        if before.is_system() {
            return Err(Error::business("Службового користувача не можна вимкнути"));
        }
        if before.disabled == disabled {
            return Ok(before);
        }
        if disabled {
            let active: i64 = self.conn().prepare_cached("SELECT COUNT(*) FROM pri_core_users WHERE kind = ?2 AND disabled = 0 AND id <> ?1")?
                .query_row(params![id, UserKind::Person.sql()],
                |r| r.get(0),
            )?;
            if active == 0 {
                return Err(Error::business(
                    "Не можна вимкнути останнього активного користувача",
                ));
            }
            self.guard_disable(id)?;
        }
        crate::platform::write_guard::platform_write(|| {
            self.conn().execute(
            "UPDATE pri_core_users SET disabled = ?2, version = version + 1, updated_at = ?3 WHERE id = ?1",
            params![id, disabled, now_ts()],
        )
        })?;
        let after = self.user(id)?;
        self.user_entry(
            if disabled {
                "USER_DISABLE"
            } else {
                "USER_ENABLE"
            },
            &after,
            json!({"before": before.audit_view(), "after": after.audit_view()}),
        )?;
        self.notify(crate::audit::AuditEntity::User, *id, "SAVED");
        self.access_changed()?;
        Ok(after)
    }

    /// Records a server login, logout or ended session in the database journal (entity `user`), and
    /// the time of the last login.
    pub fn record_session_event(
        &mut self,
        user_id: &Id,
        action: &str,
        details: Value,
    ) -> Result<()> {
        if action == "LOGIN" {
            crate::platform::write_guard::platform_write(|| {
                self.conn().execute(
                    "UPDATE pri_core_users SET last_login_at = ?2 WHERE id = ?1",
                    params![user_id, now_ts()],
                )
            })?;
        }
        let user = self.user(user_id)?;
        self.user_entry(action, &user, details)
    }
}

/// The access level of an agent token.
///
/// An open list: its column has no `CHECK`, because SQLite does not change a `CHECK` with `ALTER`,
/// and new kinds of actors and token accesses will appear after the launch (an integration user, a
/// token of a role). The writer takes the enum, so only its values are written; any other code is a
/// read error.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema, crate::CodeEnum,
)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TokenAccess {
    /// Only methods that change nothing (`x-effect: NONE`).
    #[value(code = "READ")]
    Read,
    /// Also the data and the books (`PREFERENCES`, `DATA`, `LEDGER`, `REPORTING`); never the
    /// administration (`ADMIN`) nor actions outside the program (`EXTERNAL`).
    #[value(code = "WRITE")]
    Write,
}

/// What a call with an agent token may do: carried by its [`crate::Actor`] and checked by the
/// dispatcher ([`crate::platform::api::access`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentGrant {
    /// The token's access level, read by [`crate::platform::api::access::authorize`] and the strict
    /// params: the same limits for any source.
    pub access: TokenAccess,
    /// Where the grant comes from: a row of `pri_core_agent_tokens` or a delegated token of a login
    /// session. Exhaustive on purpose: a new source does not compile until every
    /// place that tells them apart (the use of a stored token, the log) handles it.
    pub source: GrantSource,
}

/// The source of an [`AgentGrant`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE", tag = "kind")]
pub enum GrantSource {
    /// A row of `pri_core_agent_tokens`: its public id.
    #[serde(rename_all = "camelCase")]
    Stored { token_id: String },
    /// A delegated token: the login session it was issued from, its label and its expiry time
    /// (seconds of the Unix epoch). It has no row anywhere, so nothing records its use.
    #[serde(rename_all = "camelCase")]
    Delegated {
        session_id: String,
        label: String,
        expires_at: u64,
    },
}

impl AgentGrant {
    /// The grant of the stored token `token_id`.
    pub fn stored(token_id: impl Into<String>, access: TokenAccess) -> AgentGrant {
        AgentGrant {
            access,
            source: GrantSource::Stored {
                token_id: token_id.into(),
            },
        }
    }
}

/// The prefix of the part of an agent token that the database checks.
pub const AGENT_TOKEN_PREFIX: &str = "agt_";

/// An agent token as the API shows it (never the secret or its hash).
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AgentToken {
    pub id: String,
    /// The user the token belongs to: the agent acts on this user's behalf.
    pub user: AgentTokenUser,
    /// What the token is for («Claude Desktop на ноутбуці бухгалтера»).
    pub label: String,
    /// The last 4 characters of the token: to recognise it.
    pub token_hint: String,
    pub access: TokenAccess,
    /// UTC moment of the issue.
    pub created_at: String,
    /// Who issued it.
    pub created_by: String,
    pub last_used_at: Option<String>,
    pub revoked_at: Option<String>,
    pub revoked_by: Option<String>,
    /// Not revoked and the user is enabled.
    pub active: bool,
}

/// The user of a token.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AgentTokenUser {
    pub id: Id,
    pub name: String,
    pub disabled: bool,
}

// No `PartialEq`: a secret is compared only where a check does it in constant time.
/// What `user.agentToken.create` issues: the token itself, shown only in this answer.
#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct IssuedAgentToken {
    // A `Secret`: serializing it marks the response, which is never compressed.
    /// The value of `Authorization: Bearer`: shown once; the database keeps only its hash.
    pub token: crate::usecase::Secret<String>,
    #[serde(flatten)]
    pub info: AgentToken,
}

/// The request of `user.agentToken.create`: the token belongs to the user who issues it.
#[derive(Debug, Clone)]
pub struct NewAgentToken {
    pub label: String,
    pub access: TokenAccess,
}

/// `last_used_at` of a token is written at most this often.
pub const TOKEN_SEEN_WRITE: Duration = Duration::from_secs(5 * 60);

fn sha256_hex(s: &str) -> String {
    hex::encode(Sha256::digest(s.as_bytes()))
}

/// `(id, secret)` of the part `agt_<32 hex>_<64 hex>` of an agent token (the server's
/// `<baseId>.` in front is ignored); `None` for anything else.
pub fn parse_agent_token(token: &str) -> Option<(&str, &str)> {
    let token = token.trim();
    // saturate: a token without a dot is its own tail
    let tail = token.rsplit_once('.').map_or(token, |(_, t)| t);
    let rest = tail.strip_prefix(AGENT_TOKEN_PREFIX)?;
    let (id, secret) = rest.split_once('_')?;
    let hex = |s: &str, n: usize| s.len() == n && s.bytes().all(|b| b.is_ascii_hexdigit());
    (hex(id, 32) && hex(secret, 64)).then_some((id, secret))
}

/// The public id of a token (a UUID, hyphenated, in lower case) from its 32 hex digits in the
/// token; 1007 for anything else.
fn token_id(simple: &str) -> Result<String> {
    uuid::Uuid::try_parse(simple)
        .map(|id| id.hyphenated().to_string())
        .map_err(|_| invalid_token())
}

/// Whether a bearer token is an agent token (as opposed to a login session).
pub fn is_agent_token(token: &str) -> bool {
    parse_agent_token(token).is_some()
}

/// The error for a stored agent token that opens no session (unknown, a wrong secret). The server
/// also returns it for a token of a nonexistent database, so the response reveals nothing about
/// databases.
pub fn invalid_agent_token() -> Error {
    invalid_token()
}

fn invalid_token() -> Error {
    Error::auth(
        AuthErrorKind::NotLoggedIn,
        "Токен агента недійсний. Попросіть людину видати новий: Адміністрування → Користувачі → Токени агентів",
    )
}

type TokenRow = (
    String,
    String,
    String,
    String,
    String,
    String,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
);

/// `(secret_hash, access, user_id, revoked_at, user name, user kind, disabled)`, read to check a
/// token.
type GrantRow = (String, String, String, Option<String>, String, String, bool);

const TOKEN_COLS: &str = "t.id, t.user_id, t.label, t.hint, t.access, t.created_at,
     t.created_by, t.last_used_at, t.revoked_at, t.revoked_by";

fn token_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<TokenRow> {
    Ok((
        r.get(0)?,
        r.get(1)?,
        r.get(2)?,
        r.get(3)?,
        r.get(4)?,
        r.get(5)?,
        r.get(6)?,
        r.get(7)?,
        r.get(8)?,
        r.get(9)?,
    ))
}

impl ReadCtx<'_> {
    fn agent_token_of(&self, row: TokenRow) -> Result<AgentToken> {
        let (id, user_id, label, hint, access, created_at, created_by, used, revoked, by) = row;
        let user_id = Id::parse(&user_id)
            .map_err(|_| Error::internal("некоректний id користувача токена"))?;
        let user = self.user(&user_id)?;
        let name_of = |s: &str| -> Result<String> {
            // saturate(own_value): the server writes the author itself: a user id or the system
            // marker, which has no name
            let id = Id::parse(s).ok();
            self.user_name(id.as_ref())
        };
        Ok(AgentToken {
            active: revoked.is_none() && !user.disabled,
            id,
            user: AgentTokenUser {
                id: user.id,
                name: user.name,
                disabled: user.disabled,
            },
            label,
            token_hint: hint,
            // The platform writes the access itself: an unknown one is a damaged row, not a token
            // with less access.
            access: TokenAccess::parse(&access)
                .ok_or_else(|| Error::internal(format!("невідомий доступ токена «{access}»")))?,
            created_at,
            created_by: name_of(&created_by)?,
            last_used_at: used,
            revoked_at: revoked,
            revoked_by: by.as_deref().map(name_of).transpose()?,
        })
    }

    /// The agent tokens of all users (or of one, with `user`), newest first; revoked ones only on
    /// request. Tokens issued in the same second are ordered by order of issue (`rowid`), not by
    /// their random id, so the list is the same on every run.
    pub fn agent_tokens(
        &self,
        user: Option<&Id>,
        include_revoked: bool,
    ) -> Result<Vec<AgentToken>> {
        let mut stmt = self.conn().prepare_cached(&format!(
            "SELECT {TOKEN_COLS} FROM pri_core_agent_tokens t
             WHERE (?1 IS NULL OR t.user_id = ?1) AND (?2 OR t.revoked_at IS NULL)
             ORDER BY t.created_at DESC, t.rowid DESC"
        ))?;
        let rows = stmt
            .query_map(params![user, include_revoked], token_row)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows.into_iter().map(|r| self.agent_token_of(r)).collect()
    }

    /// A token by its public id (1004 when unknown).
    pub fn agent_token(&self, id: &str) -> Result<AgentToken> {
        let row = self
            .conn()
            .prepare_cached(&format!(
                "SELECT {TOKEN_COLS} FROM pri_core_agent_tokens t WHERE t.id = ?1"
            ))?
            .query_row([id], token_row)
            .optional()?
            .ok_or_else(|| Error::not_found("agentToken", id, "Токен агента не знайдено"))?;
        self.agent_token_of(row)
    }

    /// The actor of a call with an agent token (`agt_<id>_<secret>`; a leading `<baseId>.` is
    /// ignored): the token's user (a person, or an agent user of a database of 0.10.0) with the
    /// grant of the token. Returns 1007 for a malformed, unknown or revoked token and for a
    /// disabled user. The secret is checked by its SHA-256 in constant time, and the row is found
    /// by the public id, so the timing does not depend on the secret.
    pub fn agent_actor(&self, token: &str, client: &str) -> Result<crate::ctx::Actor> {
        let (simple, secret) = parse_agent_token(token).ok_or_else(invalid_token)?;
        let id = token_id(simple)?;
        let row: Option<GrantRow> = self
            .conn()
            .prepare_cached(
                "SELECT t.secret_hash, t.access, t.user_id, t.revoked_at,
                            u.name, u.kind, u.disabled
                     FROM pri_core_agent_tokens t JOIN pri_core_users u ON u.id = t.user_id WHERE t.id = ?1",
            )?
            .query_row([&id], |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                ))
            })
            .optional()?;
        // An unknown id is compared with a dummy hash: the same work as for a known one.
        let stored = row.as_ref().map_or_else(|| "0".repeat(64), |r| r.0.clone());
        let given = sha256_hex(&secret.to_ascii_lowercase());
        let equal: bool = given.as_bytes().ct_eq(stored.as_bytes()).into();
        let Some((_, access, user_id, revoked, name, kind, disabled)) = row.filter(|_| equal)
        else {
            return Err(invalid_token());
        };
        if revoked.is_some() {
            return Err(Error::Auth {
                kind: AuthErrorKind::SessionEnded,
                message: "Токен агента відкликано. Попросіть людину видати новий".into(),
                data: Some(json!({"reason": "TOKEN_REVOKED"})),
            });
        }
        // «Система» never owns a token: an agent acts on behalf of a person
        if kind == "SYSTEM" {
            return Err(invalid_token());
        }
        if disabled {
            return Err(Error::auth(
                AuthErrorKind::UserDisabled,
                format!("Користувача «{name}» вимкнено: його токени агента не діють"),
            ));
        }
        let user_id = Id::parse(&user_id).map_err(|_| invalid_token())?;
        Ok(crate::ctx::Actor {
            user_id,
            user_name: name,
            session_id: Some(format!("agent-token:{id}")),
            client: client.to_string(),
            agent: Some(AgentGrant::stored(
                id.clone(),
                TokenAccess::parse(&access).ok_or_else(invalid_token)?,
            )),
        })
    }
}

/// Records the use of a token (`last_used_at`), at most once in [`TOKEN_SEEN_WRITE`]: the
/// server calls it after the check, outside the transaction of the call.
pub fn touch_agent_token(conn: &rusqlite::Connection, token_id: &str) -> Result<()> {
    let now = crate::Stamp::now().moment();
    // saturate: a constant duration always converts
    let since = now - chrono::Duration::from_std(TOKEN_SEEN_WRITE).unwrap_or_default();
    let stamp = |t: chrono::DateTime<chrono::Utc>| crate::Stamp::at(t).to_string();
    crate::platform::write_guard::platform_write(|| {
        conn.execute(
            "UPDATE pri_core_agent_tokens SET last_used_at = ?2
             WHERE id = ?1 AND (last_used_at IS NULL OR last_used_at < ?3)",
            params![token_id, stamp(now), stamp(since)],
        )
    })?;
    Ok(())
}

fn random_hex(bytes: usize) -> Result<String> {
    let mut buf = vec![0u8; bytes];
    getrandom::fill(&mut buf)
        .map_err(|e| Error::internal(format!("генератор випадкових чисел недоступний: {e}")))?;
    Ok(hex::encode(buf))
}

impl WriteCtx<'_> {
    /// Creates an agent token (`user.agentToken.create`) of the user who calls: the agent acts on
    /// that user's behalf. «Система» issues none (1006); the token is returned once.
    pub fn create_agent_token(&mut self, input: NewAgentToken) -> Result<IssuedAgentToken> {
        let actor = self.actor().clone();
        if actor.is_system() || actor.agent.is_some() {
            return Err(Error::business(
                "Токен ШІ-агента видає користувач, що увійшов у програму: агент діятиме від його імені",
            ));
        }
        let user = self.user(&actor.user_id)?;
        if user.is_system() {
            return Err(Error::business(format!(
                "Токен ШІ-агента видає користувач, що увійшов у програму: «{}» — не людина",
                user.name
            )));
        }
        let id = Id::new().to_string();
        let secret = random_hex(32)?;
        let token = format!("{AGENT_TOKEN_PREFIX}{}_{secret}", id.replace('-', ""));
        // The last four characters of the token: of its secret.
        let hint: String = secret
            .chars()
            .skip(secret.chars().count().saturating_sub(4))
            .collect();
        let label = clean_name(&input.label);
        crate::platform::write_guard::platform_write(|| {
            self.conn().execute(
                "INSERT INTO pri_core_agent_tokens(id, user_id, label, secret_hash, hint, access,
                                          created_at, created_by)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?2)",
                params![
                    id,
                    user.id,
                    label,
                    sha256_hex(&secret),
                    hint,
                    input.access.code(),
                    now_ts()
                ],
            )
        })?;
        let info = self.agent_token(&id)?;
        self.user_entry(
            "AGENT_TOKEN_CREATE",
            &user,
            json!({"before": null, "after": token_view(&info)}),
        )?;
        self.notify(crate::audit::AuditEntity::User, user.id, "SAVED");
        Ok(IssuedAgentToken {
            token: crate::usecase::Secret::new(token),
            info,
        })
    }

    /// Revokes a token (`user.agentToken.revoke`): its next request gets 1007. A revoked token
    /// stays in the journal and in the list (revoked ones on request).
    pub fn revoke_agent_token(&mut self, id: &str) -> Result<AgentToken> {
        let before = self.agent_token(id)?;
        if before.revoked_at.is_some() {
            return Err(Error::business(format!(
                "Токен «{}» користувача «{}» уже відкликано",
                before.label_or_hint(),
                before.user.name
            )));
        }
        let by = self.actor().user_id;
        // The token stops being live.
        crate::platform::token_life::note(self.conn())?;
        crate::platform::write_guard::platform_write(|| {
            self.conn().execute(
                "UPDATE pri_core_agent_tokens SET revoked_at = ?2, revoked_by = ?3
                 WHERE id = ?1 AND revoked_at IS NULL",
                params![id, now_ts(), by],
            )
        })?;
        let after = self.agent_token(id)?;
        let user = self.user(&after.user.id)?;
        self.user_entry(
            "AGENT_TOKEN_REVOKE",
            &user,
            json!({"before": token_view(&before), "after": token_view(&after)}),
        )?;
        self.notify(crate::audit::AuditEntity::User, user.id, "SAVED");
        Ok(after)
    }
}

impl AgentToken {
    /// The label, or `…<hint>` for a token without one.
    pub fn label_or_hint(&self) -> String {
        if self.label.is_empty() {
            format!("…{}", self.token_hint)
        } else {
            self.label.clone()
        }
    }
}

/// `{before, after}` of a token in the journal: never the secret.
fn token_view(t: &AgentToken) -> Value {
    json!({"id": t.id, "label": t.label, "tokenHint": t.token_hint, "access": t.access,
           "revoked": t.revoked_at.is_some()})
}

/// A `users` row copied into a rebuilt database (reset, restore).
#[derive(Debug, Clone)]
pub struct UserRow {
    pub id: Id,
    pub name: String,
    pub name_key: String,
    pub position: String,
    pub password_hash: Option<String>,
    pub password_change: bool,
    pub disabled: bool,
    pub version: i64,
    pub created_at: String,
    pub created_by: Option<String>,
    pub updated_at: String,
    pub last_login_at: Option<String>,
    /// The agent tokens of the user (revoked ones too: the journal names them).
    pub tokens: Vec<AgentTokenRow>,
}

/// A `pri_core_agent_tokens` row copied into a rebuilt database together with its user.
#[derive(Debug, Clone)]
pub struct AgentTokenRow {
    pub id: String,
    pub label: String,
    pub secret_hash: String,
    pub hint: String,
    pub access: String,
    pub created_at: String,
    pub created_by: String,
    pub last_used_at: Option<String>,
    pub revoked_at: Option<String>,
    pub revoked_by: Option<String>,
}

fn table_exists(
    conn: &rusqlite::Connection,
    table: crate::platform::storage::Table,
) -> Result<bool> {
    Ok(store::table_exists(conn, table)?)
}

fn export_tokens(conn: &rusqlite::Connection, user: &Id) -> Result<Vec<AgentTokenRow>> {
    if !table_exists(conn, crate::platform::storage::tables::AGENT_TOKENS)? {
        return Ok(Vec::new());
    }
    let mut stmt = conn.prepare_cached(
        "SELECT id, label, secret_hash, hint, access, created_at, created_by,
                last_used_at, revoked_at, revoked_by
         FROM pri_core_agent_tokens WHERE user_id = ?1 ORDER BY created_at",
    )?;
    let rows = stmt.query_map([user], |r| {
        Ok(AgentTokenRow {
            id: r.get(0)?,
            label: r.get(1)?,
            secret_hash: r.get(2)?,
            hint: r.get(3)?,
            access: r.get(4)?,
            created_at: r.get(5)?,
            created_by: r.get(6)?,
            last_used_at: r.get(7)?,
            revoked_at: r.get(8)?,
            revoked_by: r.get(9)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// All people of a database (except the built-in user), with their agent tokens.
pub fn export_users(conn: &rusqlite::Connection) -> Result<Vec<UserRow>> {
    if !table_exists(conn, crate::platform::storage::tables::USERS)? {
        return Ok(Vec::new());
    }
    let mut stmt = conn.prepare_cached(
        "SELECT id, name, name_key, position, password_hash, disabled, version, created_at,
                created_by, updated_at, last_login_at, password_change
         FROM pri_core_users WHERE kind = ?1 ORDER BY created_at",
    )?;
    let rows = stmt.query_map([UserKind::Person.sql()], |r| {
        Ok(UserRow {
            id: r.get(0)?,
            name: r.get(1)?,
            name_key: r.get(2)?,
            position: r.get(3)?,
            password_hash: r.get(4)?,
            disabled: r.get(5)?,
            version: r.get(6)?,
            created_at: r.get(7)?,
            created_by: r.get(8)?,
            updated_at: r.get(9)?,
            last_login_at: r.get(10)?,
            password_change: r.get(11)?,
            tokens: Vec::new(),
        })
    })?;
    let mut users: Vec<UserRow> = rows.collect::<rusqlite::Result<_>>()?;
    for u in &mut users {
        u.tokens = export_tokens(conn, &u.id)?;
    }
    Ok(users)
}

/// Inserts users exported from another copy of the database; rows whose id already exists are left
/// as they are.
pub fn import_users(conn: &rusqlite::Connection, rows: &[UserRow]) -> Result<()> {
    for u in rows {
        crate::platform::write_guard::platform_write(|| {
            conn.execute(
            "INSERT INTO pri_core_users(id, name, name_key, kind, position, password_hash, disabled, version,
                               created_at, created_by, updated_at, last_login_at, password_change)
             SELECT ?1, ?2, ?3, ?13, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12
             WHERE NOT EXISTS (SELECT 1 FROM pri_core_users WHERE id = ?1 OR name_key = ?3)",
            params![
                u.id,
                u.name,
                u.name_key,
                u.position,
                u.password_hash,
                u.disabled,
                u.version,
                u.created_at,
                u.created_by,
                u.updated_at,
                u.last_login_at,
                u.password_change,
                UserKind::Person.sql()
            ],
        )
        })?;
        for t in &u.tokens {
            // The token of a user that was not imported (a name taken by another user) is left out:
            // it would act for somebody else.
            crate::platform::write_guard::platform_write(|| {
                conn.execute(
                    "INSERT INTO pri_core_agent_tokens(id, user_id, label, secret_hash, hint, access,
                                              created_at, created_by, last_used_at,
                                              revoked_at, revoked_by)
                     SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11
                     WHERE EXISTS (SELECT 1 FROM pri_core_users WHERE id = ?2 AND kind = ?12)
                       AND NOT EXISTS (SELECT 1 FROM pri_core_agent_tokens WHERE id = ?1)",
                    params![
                        t.id,
                        u.id,
                        t.label,
                        t.secret_hash,
                        t.hint,
                        t.access,
                        t.created_at,
                        t.created_by,
                        t.last_used_at,
                        t.revoked_at,
                        t.revoked_by,
                        UserKind::Person.sql()
                    ],
                )
            })?;
        }
    }
    Ok(())
}

/// What [`keep_withdrawn`] took away again.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Withdrawn {
    /// Agent tokens revoked.
    pub tokens: usize,
    /// People disabled.
    pub people: usize,
    /// People given their roles of today in place of those of the copy.
    pub roles: usize,
}

/// Revokes the agent tokens of the database except `live`, in the name of `by`. A database made of
/// a copy (`infobase.copy`, `infobase.restore`) must not take the tokens of the database it was
/// copied from: their owners revoke them there. Returns how many were revoked.
pub fn revoke_agent_tokens_except(
    conn: &rusqlite::Connection,
    live: &std::collections::BTreeSet<&str>,
    by: &Id,
) -> Result<usize> {
    if !table_exists(conn, crate::platform::storage::tables::AGENT_TOKENS)? {
        return Ok(0);
    }
    let open: Vec<String> = conn
        .prepare_cached("SELECT id FROM pri_core_agent_tokens WHERE revoked_at IS NULL")?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let mut n = 0;
    for id in open.iter().filter(|id| !live.contains(id.as_str())) {
        crate::platform::token_life::note(conn)?;
        let revoked = crate::platform::write_guard::platform_write(|| {
            conn.execute(
                "UPDATE pri_core_agent_tokens SET revoked_at = ?2, revoked_by = ?3 WHERE id = ?1",
                params![id, now_ts(), by],
            )
        })?;
        n += revoked;
    }
    Ok(n)
}

/// Keeps, in a copy of the database put in its place (`infobase.restore`), the rights of the people
/// as the database has them now: `now` — its people right before ([`export_users`]), `access` —
/// their roles ([`Exported`]; `None`: they could not be read, and the copy keeps its own). An agent
/// token lives on only if it lives there; a person of the database has his roles of today, those of
/// them the copy knows; a person disabled there is disabled here. Of the people it leaves whoever
/// is needed to manage them ([`crate::access::ADMIN_USERS`]): a database nobody may manage would be
/// no use to anyone. The passwords and the contents of the roles are those of the copy.
///
/// [`Exported`]: crate::platform::access::store::Exported
pub fn keep_withdrawn(
    app: &crate::app::App,
    conn: &rusqlite::Connection,
    now: &[UserRow],
    access: Option<&crate::platform::access::store::Exported>,
    by: &Id,
) -> Result<Withdrawn> {
    use crate::platform::access::store;
    let live = now
        .iter()
        .flat_map(|u| &u.tokens)
        .filter(|t| t.revoked_at.is_none())
        .map(|t| t.id.as_str())
        .collect();
    let tokens = revoke_agent_tokens_except(conn, &live, by)?;
    let people_here: Vec<(Id, bool)> = conn
        .prepare_cached("SELECT id, disabled FROM pri_core_users WHERE kind = ?1")?
        .query_map([UserKind::Person.sql()], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let enabled: Vec<Id> = people_here
        .iter()
        .filter(|(_, disabled)| !disabled)
        .map(|(id, _)| *id)
        .collect();
    let catalog = app.access_catalog();
    let manages = |id: &Id| -> Result<bool> {
        let view = store::view_uncached(conn, std::sync::Arc::clone(&catalog), id)?;
        Ok(view.can(crate::access::Perm::special(&crate::access::ADMIN_USERS)))
    };
    let managed = |people: &[Id]| -> Result<bool> {
        for id in people {
            if manages(id)? {
                return Ok(true);
            }
        }
        Ok(false)
    };

    let mut changed: Vec<(Id, Vec<Id>)> = Vec::new();
    if let Some(access) = access {
        let all = store::roles(conn)?;
        for u in now
            .iter()
            .filter(|u| people_here.iter().any(|(id, _)| *id == u.id))
        {
            let held = store::user_roles(conn, &u.id)?;
            let today: Vec<Id> = access
                .codes_of(&u.id)
                .filter_map(|code| all.iter().find(|r| r.code == code && !r.deleted))
                .map(|r| r.id)
                .collect();
            if today != held {
                store::set_user_roles(conn, &u.id, &today)?;
                changed.push((u.id, held));
            }
        }
    }
    if !changed.is_empty() && !managed(&enabled)? {
        for (id, held) in changed.drain(..) {
            store::set_user_roles(conn, &id, &held)?;
        }
    }

    let (gone, stay): (Vec<Id>, Vec<Id>) = enabled
        .into_iter()
        .partition(|id| id != by && now.iter().any(|u| u.id == *id && u.disabled));
    let managed = managed(&stay)?;
    let mut people = 0;
    for id in &gone {
        if !managed && manages(id)? {
            continue;
        }
        crate::platform::token_life::note(conn)?;
        let disabled = crate::platform::write_guard::platform_write(|| {
            conn.execute(
                "UPDATE pri_core_users SET disabled = 1, version = version + 1, updated_at = ?2
                 WHERE id = ?1",
                params![id, now_ts()],
            )
        })?;
        people += disabled;
    }
    if people > 0 || !changed.is_empty() {
        store::bump(conn)?;
    }
    Ok(Withdrawn {
        tokens,
        people,
        roles: changed.len(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn name_keys_ignore_case_and_spaces() {
        assert_eq!(name_key("  Анна   Коваль "), "анна коваль");
        assert_eq!(name_key("АННА КОВАЛЬ"), name_key("анна коваль"));
        assert_eq!(clean_name(" Анна  Коваль"), "Анна Коваль");
        assert_eq!(
            SYSTEM_USER.to_string(),
            "00000000-0000-8000-8000-000000000001"
        );
    }

    #[test]
    fn agent_tokens_parse_only_their_own_shape() {
        let id = "0123456789abcdef0123456789abcdef";
        let secret = "ab".repeat(32);
        let token = format!("agt_{id}_{secret}");
        assert_eq!(parse_agent_token(&token), Some((id, secret.as_str())));
        assert_eq!(
            parse_agent_token(&format!("base-1.{token}")),
            Some((id, secret.as_str()))
        );
        assert!(is_agent_token(&format!(" local.{token} ")));
        assert_eq!(
            token_id(id).unwrap(),
            "01234567-89ab-cdef-0123-456789abcdef"
        );
        assert_eq!(
            token_id(&id.to_ascii_uppercase()).unwrap(),
            "01234567-89ab-cdef-0123-456789abcdef"
        );
        // A login token, a short secret, a non-hex id.
        assert_eq!(parse_agent_token("base-1.QmFzZTY0c2VjcmV0"), None);
        assert_eq!(parse_agent_token(&format!("agt_{id}_abcd")), None);
        assert_eq!(
            parse_agent_token(&format!("agt_{}_{secret}", "z".repeat(32))),
            None
        );
    }

    #[test]
    fn passwords_are_hashed_with_argon2id() {
        let h = hash_password("секрет-123").unwrap();
        assert!(h.starts_with("$argon2id$"));
        assert!(verify_password("секрет-123", &h));
        assert!(!verify_password("секрет-124", &h));
        assert!(!verify_password("x", "not a hash"));
    }
}
