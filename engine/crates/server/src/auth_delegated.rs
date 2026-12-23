//! Delegated agent tokens: a claim valid for minutes, sealed with the keys of the server and bound
//! to a user's login session, with no row in any database.
//!
//! * A token is `<baseId>.agd_v2~<kid>~<payload>~<tag>` ([`crate::auth::Bearer::Delegated`]): the
//!   seal of `channel::Signer` with a separate key for every database
//!   (`channel::Domain::DelegatedToken`), with `~` in place of the seal's dots so that the database
//!   id is the part before the first dot. The payload is the claim
//!   `{f, b, g, u, s, q, a, l, r, p, k}`: the format, the database, its generation, the user, the
//!   login session, the id of the binding secret, the level, the label, the fingerprints of the
//!   rights and of the password, and `k`, an authentication code of the whole claim and its term
//!   under a session key ([`code`]: the binding secret and `sys_core_auth_sessions.token_hash`).
//!   The server key together with a previously seen token yields nothing new, even with a copy of
//!   the database as well: the binding secret lives in the memory of the process
//!   ([`BindingSecret`]).
//! * **Step 0** ([`verify`], no database, no queue): the grammar, the key, the seal in the
//!   database's domain, the fields, the claim's database, the binding secret, the term and its
//!   upper bound as this process sees it. Only this step makes a [`Verified`] (no other
//!   constructor, no `Default`, no `Deserialize`), so every way to a session takes one.
//! * **Step 1** ([`resolve`], on the connection to the call's database, nothing written): the
//!   session row with its user; `k` before anything about the session state (so it is no oracle of
//!   that state); the session not ended, the user enabled, not idle; the generation, the rights,
//!   the password; the term again.
//! * The token dies at the next call once its session ends, the user is disabled, the rights or the
//!   password change, or the database is restored or reset. It also dies when the process restarts
//!   (a new binding secret: `TOKEN_STALE`). Nothing revokes a single token: it has no row
//!   (requirement 7).
//!
//! Issued by `session.agentToken.create` (`crate::usecases::session::agent_token_create`).

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

use channel::{Domain, Signer, Ttl, hmac_sha256};
use engine::kernel::Id;
use engine::users::{AgentGrant, GrantSource, TokenAccess};
use engine::{Actor, App, AuthErrorKind, Error};
use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

use crate::auth::{Bearer, SessionInfo};
use crate::secrets::ServerKeys;

/// The prefix of a delegated token after the database id («agent, delegated»).
pub const PREFIX: &str = "agd_";
/// The format of the claim this version reads and writes (`f`).
pub const FORMAT: u64 = 1;
/// The clock skew allowed to the issuing process: on the process that checks, a token's term is
/// never more than [`MAX_TTL`] + this ahead.
pub const SKEW: u64 = 60;
/// The shortest term of a token, seconds.
pub const MIN_TTL: u64 = 60;
/// The longest term of a token, seconds (`channel::MAX_STATE_TTL`).
pub const MAX_TTL: u64 = 600;
/// The default term of a token (when none is asked for), in seconds.
pub const DEFAULT_TTL: u64 = 300;
/// The grammar of a delegation label (`assistant`), a code that goes into the journal.
pub const LABEL_PATTERN: &str = "^[a-z][a-z0-9-]{0,31}$";
/// The prefix of the id of a delegated call in the change journal and in the log
/// (`delegated:<label>:<session>`).
pub const SESSION_PREFIX: &str = "delegated:";
/// The environment variable with the binding secret that several processes of one database share.
pub const DELEGATION_SECRET_ENV: &str = "OBLIK_DELEGATION_SECRET";
/// The binding secret is exactly this many bytes, no fewer and no more: an HMAC-SHA-256 key as long
/// as its output (RFC 2104 §3: a shorter key weakens it) and as long as the signing keys of the
/// server (`crate::secrets::SigningKey`, 32 bytes).
pub const SECRET_BYTES: usize = 32;
/// The minimum number of distinct bytes in a binding secret: 32 random bytes have ≈ 30 (fewer than
/// 8 happens by chance less than once in 10³⁰), so fewer means a value typed by hand.
pub const SECRET_MIN_DISTINCT: usize = 8;

/// The binding secret: 32 bytes that, together with the hash of the session token, key the code `k`
/// of every token. By default it is a random secret of this process, kept only in its memory (not
/// in `secrets.json`, a log or a copy; `Debug` never shows it), so a restart makes the tokens it
/// issued stale. Several processes of one database share one through [`DELEGATION_SECRET_ENV`] (a
/// secret of the orchestrator, never kept beside the databases).
#[derive(Clone, PartialEq, Eq)]
pub struct BindingSecret {
    /// The bytes. `None` means there was no source of randomness: nothing is issued and nothing
    /// passes (fail closed).
    bytes: Option<[u8; 32]>,
    /// `q` of the tokens it binds: the first 8 bytes of `sha256("oblik/delegated/secret-id\0" ‖
    /// secret)`, lower hex.
    id: String,
    /// It came from [`DELEGATION_SECRET_ENV`].
    shared: bool,
}

impl std::fmt::Debug for BindingSecret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("BindingSecret(***)")
    }
}

impl BindingSecret {
    fn of(bytes: [u8; 32], shared: bool) -> BindingSecret {
        let mut h = Sha256::new();
        h.update(b"oblik/delegated/secret-id\0");
        h.update(bytes);
        BindingSecret {
            bytes: Some(bytes),
            id: hex::encode(&h.finalize()[..8]),
            shared,
        }
    }

    /// A random secret of this process.
    pub fn process() -> BindingSecret {
        let mut bytes = [0u8; 32];
        match getrandom::fill(&mut bytes) {
            Ok(()) => BindingSecret::of(bytes, false),
            Err(e) => {
                tracing::error!(
                    "секрет прив'язки делегованих токенів не створено ({e}): делеговані токени не видаватимуться"
                );
                BindingSecret {
                    bytes: None,
                    id: String::new(),
                    shared: false,
                }
            }
        }
    }

    /// A secret of known bytes shared by several processes (the variable, tests).
    pub fn shared(bytes: [u8; 32]) -> BindingSecret {
        BindingSecret::of(bytes, true)
    }

    /// Parses the secret of [`DELEGATION_SECRET_ENV`]: exactly [`SECRET_BYTES`] bytes in base64
    /// (standard or URL-safe, with or without padding), with nothing around them. Rejects, saying
    /// what is wrong but never the value: an empty text, a space anywhere, text that is not base64,
    /// another length, the same byte repeated (`AAAA…` is zeros) or fewer than
    /// [`SECRET_MIN_DISTINCT`] distinct bytes (a secret typed by hand, not generated).
    pub fn parse(text: &str) -> Result<BindingSecret, String> {
        use base64::Engine as _;
        use base64::engine::general_purpose::{
            STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD,
        };
        let name = DELEGATION_SECRET_ENV;
        if text.is_empty() {
            return Err(format!("{name}: задано порожнім"));
        }
        if text.chars().any(char::is_whitespace) {
            return Err(format!(
                "{name}: у значенні є пробіл чи перенос рядка — потрібні лише символи base64"
            ));
        }
        let bytes = [URL_SAFE_NO_PAD, URL_SAFE, STANDARD, STANDARD_NO_PAD]
            .iter()
            // saturate: one of the four encodings decodes it, or none does and the error below
            // follows
            .find_map(|e| e.decode(text).ok())
            .ok_or_else(|| {
                format!("{name}: не base64 — потрібні {SECRET_BYTES} випадкові байти в base64")
            })?;
        let bytes: [u8; SECRET_BYTES] = bytes.try_into().map_err(|b: Vec<u8>| {
            format!(
                "{name}: секрет має рівно {SECRET_BYTES} байти, а не {} (openssl rand -base64 {SECRET_BYTES})",
                b.len()
            )
        })?;
        let mut distinct = bytes.to_vec();
        distinct.sort_unstable();
        distinct.dedup();
        if distinct.len() < SECRET_MIN_DISTINCT {
            return Err(format!(
                "{name}: секрет не випадковий ({} різних байтів із {SECRET_BYTES}) — згенеруйте: openssl rand -base64 {SECRET_BYTES}",
                distinct.len()
            ));
        }
        Ok(BindingSecret::shared(bytes))
    }

    /// The binding secret at start-up: from [`DELEGATION_SECRET_ENV`] (or its `_FILE`), else a
    /// secret of this process. A bad value stops `ledgerd app` and `serve` before this point
    /// (`crate::config::check_environment`). A command that does not check the environment logs an
    /// error and uses a secret of the process: its tokens then pass on this process only (fail
    /// closed).
    pub fn from_env() -> BindingSecret {
        match crate::config::process_value(DELEGATION_SECRET_ENV) {
            None => BindingSecret::process(),
            Some(text) => BindingSecret::parse(&text).unwrap_or_else(|e| {
                tracing::error!("{e}; делеговані токени діятимуть лише на цьому процесі");
                BindingSecret::process()
            }),
        }
    }

    /// `q` of the tokens this secret binds.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// It came from [`DELEGATION_SECRET_ENV`].
    pub fn is_shared(&self) -> bool {
        self.shared
    }
}

/// The start-up warning about signing keys shared by several processes (`OBLIK_SIGNING_KEYS`)
/// without a shared binding secret: a delegated token that one of them issues is stale on the
/// others. `None` if there is nothing to warn about.
pub fn binding_warning(
    keys: &crate::secrets::KeySource,
    binding: &BindingSecret,
) -> Option<&'static str> {
    (keys.is_environment() && !binding.is_shared()).then_some(
        "задано спільні ключі підпису (OBLIK_SIGNING_KEYS), а спільного секрету прив'язки (OBLIK_DELEGATION_SECRET) — ні: делегований токен агента, виданий одним процесом, інші відхилятимуть як застарілий",
    )
}

/// A token's claim as it is sealed: the value `v` of the seal; its term `e` is the seal's own. A
/// value with an unknown field is not a claim.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Claim {
    f: u64,
    b: String,
    g: String,
    u: String,
    s: String,
    q: String,
    a: String,
    l: String,
    r: String,
    p: String,
    k: String,
}

/// A delegated token whose seal, grammar and term [`verify`] has checked (step 0). It has no public
/// constructor, no `Default` and no `Deserialize`, and its `Debug` shows no fields: only [`verify`]
/// makes one, so every way to a session goes through the seal.
///
/// ```compile_fail
/// // a claim made up past the seal does not compile: the fields are private
/// let _ = server::auth_delegated::Verified { base: String::new() };
/// ```
///
/// ```compile_fail
/// let _: server::auth_delegated::Verified = Default::default();
/// ```
///
/// ```compile_fail
/// let _: server::auth_delegated::Verified = serde_json::from_str("{}").unwrap();
/// ```
#[derive(Clone, PartialEq, Eq)]
pub struct Verified {
    base: String,
    kid: String,
    generation: String,
    user: Id,
    session: String,
    binding: String,
    access: TokenAccess,
    label: String,
    rights: String,
    password: String,
    code: String,
    expires: u64,
}

impl std::fmt::Debug for Verified {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Verified(***)")
    }
}

impl Verified {
    /// The database of the token.
    pub fn base(&self) -> &str {
        &self.base
    }

    /// The level of the token.
    pub fn access(&self) -> TokenAccess {
        self.access
    }

    /// The delegation label.
    pub fn label(&self) -> &str {
        &self.label
    }

    /// The user the token acts for (`users.id`): the log of a rejection names it (never the token).
    pub fn user(&self) -> &Id {
        &self.user
    }

    /// The login session the token was issued from (`sys_core_auth_sessions.id`).
    pub fn session(&self) -> &str {
        &self.session
    }

    /// When the term ends, in seconds of the Unix epoch.
    pub fn expires(&self) -> u64 {
        self.expires
    }
}

/// An issued token, shown only in the answer of the call that issued it.
#[derive(Clone)]
pub struct Issued {
    /// The value of `Authorization: Bearer`.
    pub token: String,
    /// When the term ends, in seconds of the Unix epoch.
    pub expires: u64,
    /// The term, seconds.
    pub ttl: u64,
}

impl std::fmt::Debug for Issued {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Issued")
            .field("token", &"***")
            .field("expires", &self.expires)
            .field("ttl", &self.ttl)
            .finish()
    }
}

/// The fields of a claim before its code is added ([`seal`] seals them with `k`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fields {
    pub base: String,
    pub generation: String,
    pub user: Id,
    pub session: String,
    pub access: TokenAccess,
    pub label: String,
    pub rights: String,
    pub password: String,
}

fn denied(kind: AuthErrorKind, message: &str, reason: Option<&str>) -> Error {
    Error::Auth {
        kind,
        message: message.to_string(),
        data: reason.map(|r| json!({"reason": r, "by": Value::Null})),
    }
}

/// 1007 `NOT_LOGGED_IN`: not a token of this server, made up or changed.
fn invalid() -> Error {
    denied(
        AuthErrorKind::NotLoggedIn,
        "Делегований токен агента недійсний. Попросіть людину відкрити програму й видати новий",
        None,
    )
}

/// A 1007 `SESSION_ENDED` with `reason`: the token has stopped working, and the client asks for a
/// new one.
fn stopped(reason: &str, message: &str) -> Error {
    denied(AuthErrorKind::SessionEnded, message, Some(reason))
}

fn stale() -> Error {
    stopped(
        "TOKEN_STALE",
        "Делегований токен видано до перезапуску сервера чи іншим його процесом: візьміть новий",
    )
}

fn expired() -> Error {
    stopped(
        "TOKEN_EXPIRED",
        "Строк делегованого токена агента минув: візьміть новий",
    )
}

/// Whether `s` is `n` characters of lower hex.
fn lower_hex(s: &str, n: usize) -> bool {
    s.len() == n
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Whether `s` is a UUID in lower case with its dashes (36 characters).
fn lower_uuid(s: &str) -> bool {
    s.len() == 36
        && s.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => b.is_ascii_digit() || (b'a'..=b'f').contains(&b),
        })
}

/// Whether `label` is of [`LABEL_PATTERN`].
pub fn is_label(label: &str) -> bool {
    let b = label.as_bytes();
    !b.is_empty()
        && b.len() <= 32
        && b[0].is_ascii_lowercase()
        && b.iter()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-')
}

/// The password fingerprint `p` of a user: the first 8 bytes of
/// `sha256("oblik/delegated/password\0" + users.password_hash)`, with an empty text if there is no
/// password. The password hash itself never leaves this function.
pub fn password_fingerprint(password_hash: Option<&str>) -> String {
    let mut h = Sha256::new();
    h.update(b"oblik/delegated/password\0");
    // saturate: no password is the empty text by the definition of `p`
    h.update(password_hash.unwrap_or("").as_bytes());
    hex::encode(&h.finalize()[..8])
}

/// The code `k` of a claim: the first 16 bytes, in lower hex, of HMAC-SHA-256 over
/// `"oblik/delegated/bind"` followed, for each field in the order
/// `f, b, g, u, s, q, a, l, r, p, e`, by `0x00 ‖ its text`. The HMAC key is the key of the session,
/// `HMAC(secret of the binding, "oblik/delegated/session\0" ‖ token_hash)`, where `token_hash` is
/// the 32 bytes of the hex in `sys_core_auth_sessions.token_hash`. The texts are those of the
/// parsed values (no field contains `0x00`). `None` if there is no binding secret or the hash is
/// not 32 bytes.
fn code(
    binding: &BindingSecret,
    token_hash: &str,
    fields: &Fields,
    binding_id: &str,
    expires: u64,
) -> Option<String> {
    let secret = binding.bytes.as_ref()?;
    let hash = hex::decode(token_hash).ok()?;
    if hash.len() != 32 {
        return None;
    }
    let mut session = b"oblik/delegated/session\0".to_vec();
    session.extend_from_slice(&hash);
    let key = hmac_sha256(secret, &session);
    let mut message = b"oblik/delegated/bind".to_vec();
    let user = fields.user.to_string();
    for text in [
        FORMAT.to_string().as_str(),
        &fields.base,
        &fields.generation,
        &user,
        &fields.session,
        binding_id,
        fields.access.code(),
        &fields.label,
        &fields.rights,
        &fields.password,
        expires.to_string().as_str(),
    ] {
        message.push(0);
        message.extend_from_slice(text.as_bytes());
    }
    Some(hex::encode(&hmac_sha256(&key, &message)[..16]))
}

/// The signer of the tokens of database `base` with the one server key `kid` (two HMACs per check,
/// however many keys there are).
fn signer_of(keys: &ServerKeys, kid: &str, base: &str) -> Option<Signer> {
    let key = keys.get(kid)?;
    Some(Signer::derive_for(
        [(key.kid(), key.bytes())],
        Domain::DelegatedToken { base },
    ))
}

/// Builds the token of `fields` for the session with `token_hash`, issued at `now` for `ttl`: the
/// claim, its code and the seal with the active key of the server. It is pure: the keys, the
/// binding secret and the time are its arguments. `Err` is 1006, when the server has no key or
/// there is no binding secret (a token that nothing could open is never issued).
pub fn seal(
    keys: &ServerKeys,
    binding: &BindingSecret,
    fields: &Fields,
    token_hash: &str,
    ttl: Ttl,
    now: u64,
) -> Result<Issued, Error> {
    let no_keys = || {
        Error::business(
            "У сервера немає ключів підпису: делегований токен агента не видати. Перевірте OBLIK_SIGNING_KEYS чи secrets.json",
        )
    };
    let active = keys.active().ok_or_else(no_keys)?;
    let expires = now.saturating_add(ttl.seconds());
    let k = code(binding, token_hash, fields, binding.id(), expires).ok_or_else(no_keys)?;
    let claim = Claim {
        f: FORMAT,
        b: fields.base.clone(),
        g: fields.generation.clone(),
        u: fields.user.to_string(),
        s: fields.session.clone(),
        q: binding.id().to_string(),
        a: fields.access.code().to_string(),
        l: fields.label.clone(),
        r: fields.rights.clone(),
        p: fields.password.clone(),
        k,
    };
    let signer = signer_of(keys, active.kid(), &fields.base).ok_or_else(no_keys)?;
    let sealed = signer.seal_at(&claim, ttl, now);
    let token = format!("{}.{PREFIX}{}", fields.base, sealed.replace('.', "~"));
    // The output of this function always passes the grammar that reads it.
    match crate::auth::bearer(&token) {
        Some(Bearer::Delegated { .. }) => Ok(Issued {
            token,
            expires,
            ttl: ttl.seconds(),
        }),
        _ => Err(Error::internal(
            "делегований токен не відповідає своїй граматиці",
        )),
    }
}

/// Step 0, without a database, a connection or a queue: checks the grammar, the key `kid` among the
/// server keys, the seal in the domain of the prefix's database, the format and the fields, the
/// claim's database, the binding secret, the term at `now` and its upper bound as seen by this
/// process. The only maker of a [`Verified`].
pub fn verify(
    token: &str,
    keys: &ServerKeys,
    binding: &BindingSecret,
    now: u64,
) -> Result<Verified, Error> {
    let Some(Bearer::Delegated { base, seal }) = crate::auth::bearer(token) else {
        return Err(invalid());
    };
    let base = base.as_str();
    // A key this process does not have (after a rotation): the client gets a new token.
    let signer = signer_of(keys, seal.kid, base).ok_or_else(stale)?;
    let sealed = signer
        .open::<Value>(&seal.signed_text())
        .map_err(|_| invalid())?;
    let claim: Claim = serde_json::from_value(sealed.value).map_err(|_| invalid())?;
    let access = TokenAccess::parse(&claim.a).ok_or_else(invalid)?;
    let user = Id::parse(&claim.u).map_err(|_| invalid())?;
    let grammar = claim.f == FORMAT
        && crate::slug::is_valid_id(&claim.b)
        && lower_uuid(&claim.g)
        && lower_uuid(&claim.u)
        && lower_uuid(&claim.s)
        && lower_hex(&claim.q, 16)
        && is_label(&claim.l)
        && lower_hex(&claim.r, 16)
        && lower_hex(&claim.p, 16)
        && lower_hex(&claim.k, 32);
    if !grammar {
        return Err(invalid());
    }
    if claim.b != base {
        return Err(Error::auth(
            AuthErrorKind::WrongBase,
            "Делегований токен належить іншій базі",
        ));
    }
    if claim.q != binding.id() || binding.bytes.is_none() {
        return Err(stale());
    }
    let expires = sealed.expires;
    if now >= expires {
        return Err(expired());
    }
    if expires - now > MAX_TTL + SKEW {
        tracing::warn!(
            base,
            kid = seal.kid,
            "годинник процесу, що видав делегований токен, поспішає: токен відхилено"
        );
        return Err(invalid());
    }
    Ok(Verified {
        base: claim.b,
        kid: seal.kid.to_string(),
        generation: claim.g,
        user,
        session: claim.s,
        binding: claim.q,
        access,
        label: claim.l,
        rights: claim.r,
        password: claim.p,
        code: claim.k,
        expires,
    })
}

/// The row of the session of a claim with its user: `(token_hash, user, created, last seen,
/// ended, reason, ended by name, user name, password hash, disabled)`; the user columns are
/// `None` when the user row is gone.
type Row = (
    String,
    Id,
    String,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<bool>,
);

/// Step 1, on `conn` (the connection to the call's database, in the same acquisition as the call),
/// **without writing**: nothing about the session, the user or the token is written (neither
/// `last_seen_at` nor an end). `peer` and `agent` say who sends the call, `idle` is the session
/// idle limit, `now` is in seconds of the Unix epoch. Order of checks: the session and its user in
/// one statement; the code `k` and the user before anything about the session state (so a claim
/// without the binding learns nothing about it); ended; disabled; idle; the generation; the rights;
/// the password; the term again.
#[expect(
    clippy::too_many_arguments,
    reason = "the step reads what the call gives: the application, the connection, the claim, the secret, the caller, the limit and the moment"
)]
pub fn resolve(
    app: &App,
    conn: &Connection,
    v: &Verified,
    binding: &BindingSecret,
    peer: &str,
    agent: &str,
    idle: Duration,
    now: u64,
) -> Result<SessionInfo, Error> {
    let row: Option<Row> = conn
        .query_row(
            "SELECT s.token_hash, s.user_id, s.created_at, s.last_seen_at, s.ended_at, s.end_reason,
                    (SELECT name FROM pri_core_users WHERE id = s.ended_by),
                    u.name, u.password_hash, u.disabled
             FROM sys_core_auth_sessions s LEFT JOIN pri_core_users u ON u.id = s.user_id
             WHERE s.id = ?1",
            [&v.session],
            |r| {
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
            },
        )
        .optional()?;
    let Some((token_hash, user_id, since, seen, ended_at, reason, by, name, hash, disabled)) = row
    else {
        return Err(invalid());
    };
    let fields = Fields {
        base: v.base.clone(),
        generation: v.generation.clone(),
        user: v.user,
        session: v.session.clone(),
        access: v.access,
        label: v.label.clone(),
        rights: v.rights.clone(),
        password: v.password.clone(),
    };
    // Without a code (no binding secret, an invalid hash) nothing is bound: rejected.
    let bound = match code(binding, &token_hash, &fields, &v.binding, v.expires) {
        Some(expected) => bool::from(expected.as_bytes().ct_eq(v.code.as_bytes())),
        None => false,
    };
    if !bound || user_id != v.user {
        // No innocent cause: a restore keeps `token_hash`, another secret was refused by `q`.
        tracing::error!(
            base = %v.base,
            kid = %v.kid,
            "печатка делегованого токена дійсна, а прив'язка до сеансу — ні: можливий витік ключа підпису"
        );
        return Err(invalid());
    }
    if ended_at.is_some() {
        // saturate: an ended row without a reason counts as a logout, as in the check of a user's
        // session
        let reason = reason.as_deref().unwrap_or("LOGOUT");
        return Err(crate::auth::ended(reason, by));
    }
    let (Some(name), Some(disabled)) = (name, disabled) else {
        return Err(invalid());
    };
    if disabled {
        return Err(Error::auth(
            AuthErrorKind::UserDisabled,
            format!("Користувача «{name}» вимкнено: делегований токен агента не діє"),
        ));
    }
    // Idleness is judged by the clock of the call (`now`, the clock of the delegated tokens, which
    // tests move together with the session clock).
    let out_of_range = || Error::internal(format!("момент виклику {now} поза межами дат"));
    let secs = i64::try_from(now).map_err(|_| out_of_range())?;
    let at = chrono::DateTime::from_timestamp(secs, 0).ok_or_else(out_of_range)?;
    if crate::auth::age_at(&seen, at).is_some_and(|d| d > idle) {
        return Err(crate::auth::ended("IDLE", None));
    }
    if engine::platform::base_meta::generation(conn)? != v.generation {
        return Err(stopped(
            "BASE_CHANGED",
            "Базу відновлено чи скинуто після видачі делегованого токена: візьміть новий",
        ));
    }
    let person = Actor {
        user_id: v.user,
        user_name: name.clone(),
        session_id: Some(v.session.clone()),
        client: peer.to_string(),
        agent: None,
    };
    if app.access_view(conn, &person)?.hash() != v.rights {
        return Err(stopped(
            "ACCESS_CHANGED",
            "Права людини змінилися після видачі делегованого токена: візьміть новий",
        ));
    }
    if password_fingerprint(hash.as_deref()) != v.password {
        return Err(stopped(
            "PASSWORD_CHANGED",
            "Пароль людини змінено після видачі делегованого токена: візьміть новий",
        ));
    }
    if now >= v.expires {
        return Err(expired());
    }
    Ok(SessionInfo {
        id: format!("{SESSION_PREFIX}{}:{}", v.label, v.session),
        base: v.base.clone(),
        token_hash: String::new(),
        user_id: v.user,
        user_name: name,
        has_password: hash.is_some(),
        since,
        last_seen_at: seen,
        peer: peer.to_string(),
        agent: if agent.is_empty() {
            "агент".into()
        } else {
            agent.to_string()
        },
        grant: Some(AgentGrant {
            access: v.access,
            source: GrantSource::Delegated {
                session_id: v.session.clone(),
                label: v.label.clone(),
                expires_at: v.expires,
            },
        }),
        delegation: Some(v.clone()),
    })
}

/// The fields of a new token for the user of session `who` on `conn` (the database of the session):
/// the database generation and the fingerprints of the rights and of the password.
pub fn fields_of(
    app: &App,
    conn: &Connection,
    who: &SessionInfo,
    access: TokenAccess,
    label: &str,
) -> Result<Fields, Error> {
    let generation = engine::platform::base_meta::generation(conn)?;
    if !lower_uuid(&generation) {
        return Err(Error::internal("покоління бази — не UUID"));
    }
    let hash: Option<String> = conn
        .query_row(
            "SELECT password_hash FROM pri_core_users WHERE id = ?1",
            [&who.user_id],
            |r| r.get(0),
        )
        .optional()?
        .flatten();
    let mut person = who.actor();
    person.agent = None;
    let rights = app.access_view(conn, &person)?.hash().to_string();
    Ok(Fields {
        base: who.base.clone(),
        generation,
        user: who.user_id,
        session: who.id.clone(),
        access,
        label: label.to_string(),
        rights,
        password: password_fingerprint(hash.as_deref()),
    })
}

/// Formats `seconds` of the Unix epoch as RFC 3339 UTC with milliseconds, as the server writes
/// times (the `expiresAt` of a token, the window of the journal's operations).
pub fn stamp(seconds: u64) -> String {
    // A time outside the range of the calendar cannot be the term of a token (at most 600 s from
    // now), so it becomes the epoch, never a panic.
    let seconds = i64::try_from(seconds).unwrap_or(i64::MAX); // saturate: out of the range
    let at = chrono::DateTime::from_timestamp(seconds, 0).unwrap_or_default(); // saturate: the same
    engine::Stamp::at(at).to_string()
}

/// The most `WRITE` tokens an honest client issues for one session in an hour (6–12 per hour of
/// work); more than that logs a `warn` line.
pub const WRITES_AN_HOUR: usize = 12;

/// The `WRITE` issues of each session in the last hour, kept in the memory of this process: past
/// [`WRITES_AN_HOUR`] a `warn` line is logged (to detect a compromised window). Bounded: at most
/// [`ISSUED_MAX`] sessions are remembered.
#[derive(Debug, Default)]
pub struct IssueLog {
    writes: Mutex<HashMap<String, Vec<u64>>>,
}

/// At most this many sessions are remembered by [`IssueLog`].
const ISSUED_MAX: usize = 4096;

impl IssueLog {
    /// Records a `WRITE` issue for `session` at `now` (seconds of the Unix epoch) and returns how
    /// many the session had in the last hour, this one included.
    pub fn write_issued(&self, session: &str, now: u64) -> usize {
        let mut w = self.writes.lock().unwrap_or_else(|p| p.into_inner());
        let hour_ago = now.saturating_sub(3600);
        if w.len() >= ISSUED_MAX && !w.contains_key(session) {
            w.retain(|_, at| at.iter().any(|t| *t > hour_ago));
            // Full of sessions from the last hour: their counts are kept (thousands of sessions do
            // not reset the count of another one), and the new session counts as past the bound, so
            // it gets the `warn` line instead of silence.
            if w.len() >= ISSUED_MAX {
                return WRITES_AN_HOUR + 1;
            }
        }
        let at = w.entry(session.to_string()).or_default();
        at.retain(|t| *t > hour_ago);
        at.push(now);
        at.len()
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::indexing_slicing, reason = "test code")]
    use super::*;
    use crate::secrets::{KeySource, SigningKey};

    fn keys() -> ServerKeys {
        ServerKeys::new(
            vec![SigningKey::new("k1", [3u8; 32]).unwrap()],
            KeySource::Process,
        )
    }

    fn fields(base: &str) -> Fields {
        Fields {
            base: base.into(),
            generation: "0190a0f0-1234-4abc-8def-0123456789ab".into(),
            user: Id::parse("0190a0f0-1234-7abc-8def-0123456789ab").unwrap(),
            session: "0190a0f0-1234-7abc-8def-0123456789ac".into(),
            access: TokenAccess::Read,
            label: "helper".into(),
            rights: "00112233445566aa".into(),
            password: "ffeeddccbbaa9988".into(),
        }
    }

    const HASH: &str = "a0a1a2a3a4a5a6a7a8a9aaabacadaeafb0b1b2b3b4b5b6b7b8b9babbbcbdbebf";

    fn ttl(s: u64) -> Ttl {
        Ttl::new(Duration::from_secs(s)).unwrap()
    }

    /// A token lives strictly before its term (the pure step 0 with a moment).
    #[test]
    fn a_token_expires_at_its_term() {
        let (k, b) = (keys(), BindingSecret::shared([5; 32]));
        let t = seal(&k, &b, &fields("base-1"), HASH, ttl(300), 1_000).unwrap();
        assert_eq!(t.expires, 1_300);
        let v = verify(&t.token, &k, &b, 1_299).unwrap();
        assert_eq!(v.expires(), 1_300);
        let e = verify(&t.token, &k, &b, 1_300).unwrap_err();
        assert_eq!(e.data()["reason"], "TOKEN_EXPIRED", "{e}");
        assert_eq!(e.code(), 1007);
    }

    /// A term more than 660 s ahead of this process's clock is rejected (the issuing clock runs
    /// ahead); an issuing clock 120 s behind gives a token that lasts 120 s less here.
    #[test]
    fn a_token_of_a_clock_ahead_is_refused() {
        let (k, b) = (keys(), BindingSecret::shared([5; 32]));
        let ahead = seal(&k, &b, &fields("base-1"), HASH, ttl(600), 1_061).unwrap();
        assert!(verify(&ahead.token, &k, &b, 1_001).is_ok(), "660 s ahead");
        let e = verify(&ahead.token, &k, &b, 1_000).unwrap_err();
        assert_eq!(e.data()["kind"], "NOT_LOGGED_IN", "661 s ahead: {e}");
        let behind = seal(&k, &b, &fields("base-1"), HASH, ttl(300), 1_000 - 120).unwrap();
        let v = verify(&behind.token, &k, &b, 1_000).unwrap();
        assert_eq!(v.expires() - 1_000, 300 - 120);
    }

    /// The longest claim (a database id of 53 characters, a `kid` of 64, a label of 32) gives a
    /// token within the length bound that passes the grammar.
    #[test]
    fn the_longest_token_fits() {
        let base = format!("a{}", "-b".repeat(26));
        assert_eq!(base.len(), 53);
        assert!(crate::slug::is_valid_id(&base));
        let kid = "K".repeat(64);
        let k = ServerKeys::new(
            vec![SigningKey::new(&kid, [1; 32]).unwrap()],
            KeySource::Process,
        );
        let b = BindingSecret::shared([2; 32]);
        let mut f = fields(&base);
        f.label = format!("a{}", "z".repeat(31));
        f.access = TokenAccess::Write;
        let t = seal(&k, &b, &f, HASH, ttl(600), u64::MAX / 4).unwrap();
        assert!(
            t.token.len() <= crate::auth::MAX_TOKEN_LEN,
            "{}",
            t.token.len()
        );
        assert!(t.token.len() > 500, "{}", t.token.len());
        assert!(matches!(
            crate::auth::bearer(&t.token),
            Some(Bearer::Delegated { .. })
        ));
        assert!(verify(&t.token, &k, &b, u64::MAX / 4).is_ok());
    }

    /// At step 0, another binding secret (a restart, another process) gives `TOKEN_STALE`, as does
    /// an unknown key; a token of another database gives `WRONG_BASE`, junk `NOT_LOGGED_IN`. No
    /// `Debug` output contains any part of a secret.
    #[test]
    fn step_zero_tells_the_stale_from_the_forged() {
        let (k, b) = (keys(), BindingSecret::shared([5; 32]));
        let t = seal(&k, &b, &fields("base-1"), HASH, ttl(300), 1_000).unwrap();
        let reason = |e: Error| e.data()["reason"].clone();
        assert_eq!(
            reason(verify(&t.token, &k, &BindingSecret::shared([6; 32]), 1_100).unwrap_err()),
            "TOKEN_STALE"
        );
        let other_keys = ServerKeys::new(
            vec![SigningKey::new("k2", [3u8; 32]).unwrap()],
            KeySource::Process,
        );
        assert_eq!(
            reason(verify(&t.token, &other_keys, &b, 1_100).unwrap_err()),
            "TOKEN_STALE"
        );
        // The same kid, another key: a forged tag.
        let same_kid = ServerKeys::new(
            vec![SigningKey::new("k1", [4u8; 32]).unwrap()],
            KeySource::Process,
        );
        assert_eq!(
            verify(&t.token, &same_kid, &b, 1_100).unwrap_err().data()["kind"],
            "NOT_LOGGED_IN"
        );
        // With the prefix of another database, the seal of that database's domain does not open it.
        let moved = t.token.replacen("base-1.", "base-2.", 1);
        assert_eq!(
            verify(&moved, &k, &b, 1_100).unwrap_err().data()["kind"],
            "NOT_LOGGED_IN"
        );
        for junk in ["", "base-1.agd_", "base-1.agd_v2~k1~e30~x", "x"] {
            assert_eq!(
                verify(junk, &k, &b, 1_100).unwrap_err().data()["kind"],
                "NOT_LOGGED_IN",
                "{junk}"
            );
        }
        let v = verify(&t.token, &k, &b, 1_100).unwrap();
        for shown in [format!("{v:?}"), format!("{b:?}"), format!("{t:?}")] {
            assert!(
                !shown.contains("agd_") && !shown.contains("helper"),
                "{shown}"
            );
        }
        assert_eq!(format!("{b:?}"), "BindingSecret(***)");
    }

    /// `k` covers the parsed values of every field and the term: changing any of them changes the
    /// code, and the same values give the same code.
    #[test]
    fn the_code_covers_every_field_and_the_term() {
        let b = BindingSecret::shared([5; 32]);
        let base = fields("base-1");
        let of = |f: &Fields, q: &str, e: u64| code(&b, HASH, f, q, e).unwrap();
        let k = of(&base, b.id(), 1_300);
        assert_eq!(k.len(), 32);
        assert_eq!(of(&base, b.id(), 1_300), k);
        let mut changed = Vec::new();
        let mut f = base.clone();
        f.base = "base-2".into();
        changed.push(of(&f, b.id(), 1_300));
        let mut f = base.clone();
        f.generation = "0190a0f0-1234-4abc-8def-0123456789aa".into();
        changed.push(of(&f, b.id(), 1_300));
        let mut f = base.clone();
        f.user = Id::parse("0190a0f0-1234-7abc-8def-0123456789aa").unwrap();
        changed.push(of(&f, b.id(), 1_300));
        let mut f = base.clone();
        f.session = "0190a0f0-1234-7abc-8def-0123456789aa".into();
        changed.push(of(&f, b.id(), 1_300));
        let mut f = base.clone();
        f.access = TokenAccess::Write;
        changed.push(of(&f, b.id(), 1_300));
        let mut f = base.clone();
        f.label = "other".into();
        changed.push(of(&f, b.id(), 1_300));
        let mut f = base.clone();
        f.rights = "00112233445566ab".into();
        changed.push(of(&f, b.id(), 1_300));
        let mut f = base.clone();
        f.password = "ffeeddccbbaa9989".into();
        changed.push(of(&f, b.id(), 1_300));
        changed.push(of(&base, "0000000000000000", 1_300));
        changed.push(of(&base, b.id(), 1_301));
        // Another session hash, another secret.
        changed.push(code(&b, &HASH.replace('a', "c"), &base, b.id(), 1_300).unwrap());
        changed.push(code(&BindingSecret::shared([6; 32]), HASH, &base, b.id(), 1_300).unwrap());
        for c in &changed {
            assert_ne!(c, &k);
        }
        // No secret, a hash that is not 32 bytes: no code.
        assert_eq!(code(&b, "abcd", &base, b.id(), 1), None);
        let none = BindingSecret {
            bytes: None,
            id: String::new(),
            shared: false,
        };
        assert_eq!(code(&none, HASH, &base, "", 1), None);
    }

    #[test]
    fn labels_and_secrets_of_the_variable() {
        for ok in ["helper", "a", "a-1", &format!("a{}", "b".repeat(31))] {
            assert!(is_label(ok), "{ok}");
        }
        for bad in ["", "A", "1a", "a_b", "a.b", &format!("a{}", "b".repeat(32))] {
            assert!(!is_label(bad), "{bad}");
        }
        use base64::Engine as _;
        let b64 = |b: &[u8]| base64::engine::general_purpose::STANDARD.encode(b);
        let bytes: [u8; 32] = std::array::from_fn(|i| (i as u8).wrapping_mul(37));
        let s = BindingSecret::parse(&b64(&bytes)).unwrap();
        assert!(s.is_shared());
        assert_eq!(s, BindingSecret::shared(bytes));
        // The error says what is wrong, never the value
        let refused = [
            (String::new(), "порожнім"),
            ("   ".to_string(), "пробіл"),
            ("short".to_string(), "не base64"),
            ("shortkey".to_string(), "байти"),
            (b64(&[0u8; 32]), "не випадковий"),
            (format!(" {} ", b64(&bytes)), "пробіл"),
            (hex::encode(bytes), "байти"),
            ("не-base64!!".to_string(), "не base64"),
            (b64(&[7u8; 16]), "байти"),
        ];
        for (text, said) in refused {
            let e = BindingSecret::parse(&text).unwrap_err();
            assert!(e.contains(said), "{text:?}: {e}");
            assert!(e.starts_with(DELEGATION_SECRET_ENV), "{e}");
            if text.trim().len() > 3 {
                assert!(!e.contains(text.trim()), "the value in the text: {e}");
            }
        }
        assert!(!BindingSecret::process().is_shared());
        assert_ne!(BindingSecret::process().id(), BindingSecret::process().id());
    }

    /// The start-up warning: keys from the variable without a shared secret are warned about; with
    /// a shared secret, or with keys from the file or of the process, they are not.
    #[test]
    fn the_start_warns_of_shared_keys_without_a_shared_secret() {
        use crate::secrets::KeySource;
        let own = BindingSecret::process();
        let shared = BindingSecret::shared([4; 32]);
        let warning = binding_warning(&KeySource::Env, &own).unwrap();
        assert!(warning.contains("OBLIK_DELEGATION_SECRET"), "{warning}");
        assert_eq!(binding_warning(&KeySource::Env, &shared), None);
        assert_eq!(binding_warning(&KeySource::Process, &own), None);
        assert_eq!(
            binding_warning(&KeySource::File("secrets.json".into()), &own),
            None
        );
    }

    #[test]
    fn the_writes_of_an_hour_are_counted_by_session() {
        let log = IssueLog::default();
        for n in 1..=13 {
            assert_eq!(log.write_issued("s1", 10_000 + n), n as usize);
        }
        assert_eq!(log.write_issued("s2", 10_000), 1);
        assert_eq!(log.write_issued("s1", 10_000 + 3_700), 1, "an hour later");
        // When full, the counts stay and a new session counts as past the bound.
        let full = IssueLog::default();
        for i in 0..ISSUED_MAX {
            full.write_issued(&format!("s{i}"), 20_000);
        }
        assert_eq!(full.write_issued("s0", 20_001), 2, "kept");
        assert_eq!(full.write_issued("new", 20_001), WRITES_AN_HOUR + 1);
        assert_eq!(full.write_issued("s1", 20_002), 2, "kept");
    }
}
