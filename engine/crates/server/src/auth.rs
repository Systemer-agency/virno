//! Login sessions of the server.
//!
//! * A session belongs to a «database + user» pair. The token is `<baseId>.<secret>`: the prefix
//!   tells which database to open to check it, and the secret is 32 random bytes (base64url). The
//!   database stores only `sha256(secret)` in `sys_core_auth_sessions`, so a copy of the database
//!   holds no working tokens, and sessions survive a server restart.
//! * The client sends the token in `Authorization: Bearer` with every request (no cookies, so no
//!   CSRF). Printing goes through the RPC with the same token, in the browser too: there are no
//!   print tickets.
//! * The state of a session lives in its database: whether it is open, who ended it and why, and
//!   when it was last active (`last_seen_at`, renewed at most every 5 min by any call except
//!   [`crate::rpc::NOT_ACTIVITY`]). A session idle for `idleHours` by `last_seen_at` ends at the
//!   next request (reason `IDLE`), whichever process serves it; the session lists («Хто працює»,
//!   `OTHER_SESSIONS`) are read from `sys_core_auth_sessions` too.
//! * Failed logins are limited:
//!   - per database user and network ([`peer_network`]: /24 of IPv4, /64 of IPv6), in the database
//!     table `sys_core_auth_failures`: 5 failures in a row, then a pause of 30 s that doubles with
//!     every further failure up to 15 min ([`pause_after`]); a successful login from that network
//!     clears it. A guesser pauses the user's logins only from the guesser's network, not from
//!     where the user works. The limit survives a restart and holds on every process that serves
//!     the database;
//!   - per IP address, in the memory of the process: more than 30 failures in 10 min pause it for 5
//!     min. N processes allow N times as many, and a restart forgets it (a compromise accepted for
//!     a release; in the cloud the per-address limit belongs to the edge).
//!
//!   An attempt counts as a failure *before* its password is checked, atomically with the pause
//!   check (for the user in one database statement, for the address under the cache lock), and a
//!   correct password gives it back. So parallel guesses cannot all pass the check before the first
//!   of them fails.
//!
//! [`AuthService`] runs its SQL on the database connection the caller holds (the write path of the
//! pool, since a login writes). Checking a token only reads ([`AuthService::check_hash`]); the
//! caller writes whatever needs writing, «if free» (`last_seen_at`) or through the queue (the end
//! of a session). The service's own cache (the per-address limit, the reasons of ended sessions
//! whose rows are gone) sits behind a short lock that is never held during SQL.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use base64::Engine as _;
use engine::kernel::Id;
use engine::{Actor, AuthErrorKind, Error};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use serde_json::json;
use sha2::{Digest, Sha256};

pub mod life;

use life::{LiveKey, LiveTicket, LiveTokens, TokenLifeTx};

/// Whether requests need a login session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, engine::CodeEnum)]
pub enum AuthMode {
    /// A request without a token runs as «Система» on the current database (`ledgerd serve`, the
    /// development mode and the API tests); a request with a token runs as its user.
    #[default]
    #[value(code = "optional")]
    Optional,
    /// Every request except the login screen needs a session (`ledgerd app`).
    #[value(code = "required")]
    Required,
}

/// The id that tokens use for the single database of `ledgerd serve`.
pub const SINGLE_BASE: &str = "local";
/// Failed logins of a user in a row before the first pause.
pub const FAILURES_BEFORE_PAUSE: u32 = 5;
/// The first pause, seconds; each further failure doubles it.
const PAUSE_FIRST_SECONDS: u64 = 30;
/// The longest pause, seconds.
const PAUSE_MAX_SECONDS: u64 = 15 * 60;
/// The window and threshold of the per-address limit: more than this many failures within the
/// window pause the address for [`PEER_PAUSE`].
const PEER_WINDOW: Duration = Duration::from_secs(600);
const PEER_FAILURES: usize = 30;
const PEER_PAUSE: Duration = Duration::from_secs(300);
/// `last_seen_at` is written to the database at most this often.
const SEEN_WRITE: Duration = Duration::from_secs(5 * 60);

/// Who sends a request: the token (`Authorization: Bearer`) and the client address. Its `Debug`
/// never shows the token.
#[derive(Clone, Default)]
pub struct Caller {
    pub token: Option<String>,
    /// `local` for the loopback, otherwise the IP address.
    pub peer: String,
    /// A short description of the client (`User-Agent`).
    pub agent: String,
}

/// A secret as `Debug` shows it: whether there is one, never its text.
const MASKED: &str = "***";

impl std::fmt::Debug for Caller {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Caller")
            .field("token", &self.token.as_ref().map(|_| MASKED))
            .field("peer", &self.peer)
            .field("agent", &self.agent)
            .finish()
    }
}

impl Caller {
    /// A request from this computer without a token (CLI, tests).
    pub fn local() -> Caller {
        Caller {
            token: None,
            peer: "local".into(),
            agent: String::new(),
        }
    }

    pub fn is_local(&self) -> bool {
        self.peer == "local"
    }
}

/// A peer address as text: `local` for the loopback.
pub fn peer_text(ip: Option<IpAddr>) -> String {
    match ip {
        None => "local".into(),
        Some(ip) if ip.is_loopback() => "local".into(),
        Some(IpAddr::V6(v6)) if v6.to_ipv4_mapped().is_some_and(|v4| v4.is_loopback()) => {
            "local".into()
        }
        Some(ip) => ip.to_string(),
    }
}

/// The network under which the guess limit counts `peer`. One host rarely has just one address (a
/// provider gives a household a /64 of IPv6, and NAT a /24 of IPv4, rather than a single address),
/// so a guesser walking through the addresses of its network counts as one. `203.0.113.7` →
/// `203.0.113.0/24`, `2001:db8:1:2:3::9` → `2001:db8:1:2::/64`; text that is not an address
/// (`local`, `unknown`) is returned unchanged.
pub fn peer_network(peer: &str) -> String {
    match peer.parse::<IpAddr>() {
        Ok(IpAddr::V4(v4)) => {
            let [a, b, c, _] = v4.octets();
            format!("{a}.{b}.{c}.0/24")
        }
        Ok(IpAddr::V6(v6)) => match v6.to_ipv4_mapped() {
            Some(v4) => peer_network(&v4.to_string()),
            None => {
                let s = v6.segments();
                let net = std::net::Ipv6Addr::new(s[0], s[1], s[2], s[3], 0, 0, 0, 0);
                format!("{net}/64")
            }
        },
        Err(_) => peer.to_string(),
    }
}

/// What a checked session needs written ([`AuthService::check_hash`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionWrite {
    /// `last_seen_at` is due (a service write «if free»).
    Seen,
    /// The session ends (`IDLE`, `USER_DISABLED`): a write through the queue.
    End(&'static str),
}

/// A session checked without writing, what it needs written, and the live-token memory ticket that
/// the check took before its first read ([`AuthService::note_live`]).
#[derive(Debug, Clone)]
pub struct Checked {
    pub info: SessionInfo,
    pub write: Option<SessionWrite>,
    ticket: LiveTicket,
}

/// A short client description from `User-Agent` («Chrome · Windows»).
pub fn agent_text(user_agent: &str) -> String {
    let ua = user_agent;
    let browser = ["Edg/", "OPR/", "Firefox/", "Chrome/", "Safari/"]
        .iter()
        .find(|b| ua.contains(*b))
        .map(|b| match *b {
            "Edg/" => "Edge",
            "OPR/" => "Opera",
            "Firefox/" => "Firefox",
            "Chrome/" => "Chrome",
            _ => "Safari",
        });
    let os = [
        ("Windows", "Windows"),
        ("Android", "Android"),
        ("iPhone", "iOS"),
        ("Mac OS", "macOS"),
        ("Linux", "Linux"),
    ]
    .iter()
    .find(|(k, _)| ua.contains(k))
    .map(|(_, v)| *v);
    match (browser, os) {
        (Some(b), Some(o)) => format!("{b} · {o}"),
        (Some(b), None) => b.to_string(),
        (None, Some(o)) => o.to_string(),
        (None, None) => ua.chars().take(40).collect(),
    }
}

/// An active login session. Its `Debug` never shows the hash of the token.
#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionInfo {
    pub id: String,
    pub base: String,
    #[serde(skip)]
    pub token_hash: String,
    pub user_id: Id,
    pub user_name: String,
    pub has_password: bool,
    pub since: String,
    pub last_seen_at: String,
    pub peer: String,
    pub agent: String,
    /// The grant of an agent token (`crate::auth_agents`); `None` for a login session.
    #[serde(skip)]
    pub grant: Option<engine::users::AgentGrant>,
    /// The verified claim of a delegated token (`crate::auth_delegated`), which the session check
    /// under the mutex of its database (`Ctx::with_base`) runs again in full; `None` for every
    /// other session. That check rejects a `Delegated` grant without it instead of letting it
    /// through.
    #[serde(skip)]
    pub delegation: Option<crate::auth_delegated::Verified>,
}

impl std::fmt::Debug for SessionInfo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SessionInfo")
            .field("id", &self.id)
            .field("base", &self.base)
            .field(
                "token_hash",
                &(!self.token_hash.is_empty()).then_some(MASKED),
            )
            .field("user_id", &self.user_id)
            .field("user_name", &self.user_name)
            .field("has_password", &self.has_password)
            .field("since", &self.since)
            .field("last_seen_at", &self.last_seen_at)
            .field("peer", &self.peer)
            .field("agent", &self.agent)
            .field("grant", &self.grant)
            .field("delegation", &self.delegation.as_ref().map(|_| MASKED))
            .finish()
    }
}

impl SessionInfo {
    pub fn actor(&self) -> Actor {
        Actor {
            user_id: self.user_id,
            user_name: self.user_name.clone(),
            session_id: Some(self.id.clone()),
            client: self.peer.clone(),
            agent: self.grant.clone(),
        }
    }

    /// `{id, base: {id, name}, user: {id, name, hasPassword}, since}`, as `auth.login` returns it.
    pub fn view(&self, base_name: &str) -> SessionView {
        SessionView {
            id: self.id.clone(),
            base: BaseRef {
                id: self.base.clone(),
                name: base_name.to_string(),
            },
            user: SessionUser {
                id: self.user_id,
                name: self.user_name.clone(),
                has_password: self.has_password,
            },
            since: self.since.clone(),
        }
    }
}

/// A database: its id in the registry and its name.
#[derive(Debug, Clone, serde::Serialize, schemars::JsonSchema)]
pub struct BaseRef {
    pub id: String,
    pub name: String,
}

/// The user of a session.
#[derive(Debug, Clone, serde::Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SessionUser {
    pub id: Id,
    pub name: String,
    pub has_password: bool,
}

/// A session as the client sees it: the database, the user and the start time.
#[derive(Debug, Clone, serde::Serialize, schemars::JsonSchema)]
pub struct SessionView {
    pub id: String,
    pub base: BaseRef,
    pub user: SessionUser,
    /// UTC moment of the login.
    pub since: String,
}

/// A row of `sys_core_auth_sessions` with its user: `(id, user, created, last seen, ended, reason, ended
/// by name, peer, agent, user name, has password, disabled)`; the user columns are `None` when
/// the user row is gone.
type SessionRow = (
    String,
    Id,
    String,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    String,
    String,
    Option<String>,
    Option<bool>,
    Option<bool>,
);

/// The columns of [`SessionRow`].
const SESSION_COLUMNS: &str =
    "s.id, s.user_id, s.created_at, s.last_seen_at, s.ended_at, s.end_reason,
     (SELECT name FROM pri_core_users WHERE id = s.ended_by), s.peer, s.agent,
     u.name, u.password_hash IS NOT NULL, u.disabled";

fn session_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<SessionRow> {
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
        r.get(10)?,
        r.get(11)?,
    ))
}

/// How long an ended session is remembered after its row is gone (a reset or a restore rebuilds the
/// database without the sessions, a deletion removes it), so that its owner's next request gets
/// 1007 `sessionEnded` with the reason instead of `notLoggedIn`.
const ENDED_KEPT: Duration = Duration::from_secs(24 * 3600);
/// At most this many ended sessions are remembered.
const ENDED_MAX: usize = 10_000;

/// An ended session whose row may be gone: the reason and who ended it.
#[derive(Debug, Clone)]
struct Ended {
    reason: String,
    by: Option<String>,
    at: Instant,
}

/// The pause after `failures` failed logins of a user in a row: none before
/// [`FAILURES_BEFORE_PAUSE`], then 30 s, 60 s, 120 s … up to 15 min.
pub fn pause_after(failures: u32) -> Option<Duration> {
    let over = failures.checked_sub(FAILURES_BEFORE_PAUSE)?;
    let seconds = PAUSE_FIRST_SECONDS
        .saturating_mul(1 << over.min(5))
        .min(PAUSE_MAX_SECONDS);
    Some(Duration::from_secs(seconds))
}

/// 1006 «try again in N s» for a pause that ends in `left`.
fn paused(left: Duration) -> Error {
    let s = left.as_secs().max(1);
    Error::business(format!(
        "Забагато невдалих спроб входу. Спробуйте через {s} с"
    ))
}

/// What the process remembers about logins: only what the databases do not store. Nothing here
/// decides whether a session is valid or idle; every request reads that from
/// `sys_core_auth_sessions` in the database.
#[derive(Debug, Default)]
struct AuthCache {
    /// The times of the failed logins from each address (for the per-address limit).
    ip_failures: HashMap<String, Vec<Instant>>,
    /// When the addresses without a fresh failure were last dropped ([`AuthCache::failures`]).
    swept: Option<Instant>,
    /// Sessions ended by this process, by token hash (see [`ENDED_KEPT`]): the reason for a
    /// row that is gone.
    ended: HashMap<String, Ended>,
}

impl AuthCache {
    /// The failures of `peer` in the [`PEER_WINDOW`] before `now`; rejected (1006) while they pause
    /// the address. Once per window, addresses whose failures are all older are forgotten, so
    /// memory holds the addresses of the last two windows, not every address that ever came.
    fn failures(&mut self, peer: &str, now: Instant) -> Result<&mut Vec<Instant>, Error> {
        let fresh = |t: &Instant| now.duration_since(*t) < PEER_WINDOW;
        if !self.swept.as_ref().is_some_and(fresh) {
            self.ip_failures
                .retain(|_, list| list.last().is_some_and(fresh));
            self.swept = Some(now);
        }
        let list = self.ip_failures.entry(peer.to_string()).or_default();
        list.retain(fresh);
        if list.len() > PEER_FAILURES
            && let Some(last) = list.last()
        {
            let until = *last + PEER_PAUSE;
            if until > now {
                return Err(paused(until.saturating_duration_since(now)));
            }
        }
        Ok(list)
    }
}

/// What a token check found, as the live-token memory stores it (the whole verdict, not just
/// «live»): whether the token belongs to a user or an agent, the agent's level and, for a delegated
/// token, when its term ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LiveVerdict {
    /// The level of an agent token; `None` for a user's login session.
    pub agent: Option<engine::users::TokenAccess>,
    /// When the term of a delegated token ends, in seconds of the Unix epoch: the memory keeps the
    /// token no longer than that.
    pub expires: Option<u64>,
}

impl LiveVerdict {
    /// The verdict of the session `info` a check found.
    pub fn of(info: &SessionInfo) -> LiveVerdict {
        let expires = info.grant.as_ref().and_then(|g| match g.source {
            engine::users::GrantSource::Delegated { expires_at, .. } => Some(expires_at),
            engine::users::GrantSource::Stored { .. } => None,
        });
        LiveVerdict {
            agent: info.grant.as_ref().map(|g| g.access),
            expires,
        }
    }
}

/// How long a token found live counts as live for the queue and the size bound that apply to a
/// message without a session (`crate::rpc::standing`). It covers the 3 s polling of `changes.since`
/// by an open window plus a margin for a late poll, so every call of the window finds its token
/// remembered (measured: 2, 3, 5 and 10 s spare the same reads in such a window,
/// `without_session::the_memory_of_live_tokens_spares_reads`). A session ended by another process
/// counts as live here for at most this long; whatever this process does to a token clears the
/// memory immediately.
const LIVE_FOR: Duration = Duration::from_secs(5);

/// `d` in milliseconds, at most `u64::MAX` (centuries).
fn millis(d: Duration) -> u64 {
    d.as_secs()
        .saturating_mul(1000)
        .saturating_add(u64::from(d.subsec_millis()))
}

/// The logins of the server: sessions in database tables and a small in-memory cache.
///
/// **Locking.** The cache sits behind one short mutex that is never held during SQL: a method reads
/// or changes the cache, releases it, runs its SQL on the connection the caller holds (under the
/// mutex of that database) and locks the cache again if needed. One lock held for a whole check
/// would act as a global mutex of the server.
#[derive(Debug)]
pub struct AuthService {
    required: AtomicBool,
    /// The idle limit of a session, milliseconds (`idleHours`; tests set less).
    idle_ms: AtomicU64,
    /// How long a token found live counts as live ([`LIVE_FOR`]; tests set it), milliseconds.
    live_ms: AtomicU64,
    cache: Mutex<AuthCache>,
    live: LiveTokens,
}

impl Default for AuthService {
    fn default() -> Self {
        AuthService::new(AuthMode::Optional, 12)
    }
}

pub fn sha256_hex(s: &str) -> String {
    hex::encode(Sha256::digest(s.as_bytes()))
}

fn random_secret() -> Result<String, Error> {
    let mut buf = [0u8; 32];
    getrandom::fill(&mut buf)
        .map_err(|e| Error::internal(format!("генератор випадкових чисел недоступний: {e}")))?;
    Ok(base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(buf))
}

/// Splits a login session token at its last dot into `(base, secret)`. Only the grammar of
/// [`Bearer::Login`] calls it: the database of a token, for a check or a log, comes from [`bearer`]
/// alone.
pub(crate) fn split_token(token: &str) -> Option<(&str, &str)> {
    let (base, secret) = token.trim().rsplit_once('.')?;
    (!base.is_empty() && !secret.is_empty()).then_some((base, secret))
}

/// The longest bearer token of this server: a delegated token at its longest is
/// ≈ 620 characters (`auth_delegated`, the test of the longest token).
pub const MAX_TOKEN_LEN: usize = 1024;

/// The kinds of bearer token, told apart by grammar. This is the only parser of a token and the
/// only source of its database for the checks and the log. The enum is exhaustive on purpose: a new
/// kind does not compile until every `match` on it (the token check, the plan of a message, the
/// log) handles it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Bearer<'a> {
    /// `<base>.<43 base64url>`: a user's login session ([`AuthService::open`]).
    Login { base: Base<'a>, secret: &'a str },
    /// `<base>.agt_<32 hex>_<64 hex>`: a stored agent token (`engine::users`). The hex digits may
    /// be in either case (the engine reads the secret in lower case).
    Stored { base: Base<'a>, token: &'a str },
    /// `<base>.agd_v2~<kid>~<payload>~<tag>`: a delegated agent token (`crate::auth_delegated`).
    Delegated { base: Base<'a>, seal: Seal<'a> },
}

impl std::fmt::Debug for Bearer<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (kind, base) = match self {
            Bearer::Login { base, .. } => ("Login", base),
            Bearer::Stored { base, .. } => ("Stored", base),
            Bearer::Delegated { base, .. } => ("Delegated", base),
        };
        write!(f, "{kind}({}, ***)", base.0)
    }
}

impl<'a> Bearer<'a> {
    /// The token's database: no other part of a token ever reaches a log.
    pub fn base(&self) -> Base<'a> {
        match self {
            Bearer::Login { base, .. }
            | Bearer::Stored { base, .. }
            | Bearer::Delegated { base, .. } => *base,
        }
    }

    /// The part after the database id; the key of the live-token memory is a hash that covers it.
    fn rest(&self, token: &'a str) -> Option<&'a str> {
        token
            .trim()
            .strip_prefix(self.base().0)
            .and_then(|r| r.strip_prefix('.'))
    }
}

/// A database id that follows the grammar of `crate::slug::is_valid_id` (`[a-z0-9-]`, up to 53
/// characters, no `-` at either end), as it appears in front of a token.
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(transparent)]
pub struct Base<'a>(&'a str);

impl<'a> Base<'a> {
    pub fn as_str(&self) -> &'a str {
        self.0
    }
}

impl std::fmt::Debug for Base<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}

/// The seal of a delegated token, three parts of its grammar: the key, the payload, the tag.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Seal<'a> {
    pub kid: &'a str,
    pub payload: &'a str,
    pub tag: &'a str,
}

impl Seal<'_> {
    /// The text `channel::Signer::open` reads: `v2.<kid>.<payload>.<tag>`.
    pub fn signed_text(&self) -> String {
        format!("v2.{}.{}.{}", self.kid, self.payload, self.tag)
    }
}

/// Whether `s` is 1…`max` characters of base64url (`A–Z a–z 0–9 _ -`).
fn base64url(s: &str, min: usize, max: usize) -> bool {
    (min..=max).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// Determines the kind of a bearer token from its grammar, before any database, decoding or
/// cryptography. `None` if it is not a token of this server: a check answers it with 1007
/// `NOT_LOGGED_IN` without opening a database, and the log shows no database for it.
pub fn bearer(token: &str) -> Option<Bearer<'_>> {
    let token = token.trim();
    if token.len() > MAX_TOKEN_LEN {
        return None;
    }
    let (base, rest) = token.split_once('.')?;
    if !crate::slug::is_valid_id(base) {
        return None;
    }
    let base = Base(base);
    // The kinds differ in their whole structure, not just a prefix: exactly 43 characters of
    // base64url are a login, even if the secret happens to begin with `agt_` or `agd_` (≈ 10⁻⁷ of
    // logins). A stored token is 101 characters long, and a delegated one contains `~`.
    if base64url(rest, 43, 43) {
        return Some(Bearer::Login { base, secret: rest });
    }
    if let Some(sealed) = rest.strip_prefix(crate::auth_delegated::PREFIX) {
        let mut parts = sealed.split('~');
        let (Some("v2"), Some(kid), Some(payload), Some(tag), None) = (
            parts.next(),
            parts.next(),
            parts.next(),
            parts.next(),
            parts.next(),
        ) else {
            return None;
        };
        let ok = base64url(kid, 1, 64) && base64url(payload, 1, 800) && base64url(tag, 43, 43);
        return ok.then_some(Bearer::Delegated {
            base,
            seal: Seal { kid, payload, tag },
        });
    }
    if let Some(stored) = rest.strip_prefix(engine::users::AGENT_TOKEN_PREFIX) {
        let hex = |s: &str, n: usize| s.len() == n && s.bytes().all(|b| b.is_ascii_hexdigit());
        let (id, secret) = stored.split_once('_')?;
        return (hex(id, 32) && hex(secret, 64)).then_some(Bearer::Stored { base, token });
    }
    None
}

/// The key of a token in the live-token memory of this process, built from its database and the
/// rest of the token ([`LiveKey`]); `None` if it is not a token of this server.
fn memory_key(token: &str) -> Option<LiveKey> {
    let b = bearer(token)?;
    Some(LiveKey::new(b.base(), b.rest(token)?))
}

/// RFC 3339 UTC with milliseconds, the format in which the server writes times into the database.
fn stamp(at: chrono::DateTime<chrono::Utc>) -> String {
    engine::Stamp::at(at).to_string()
}

/// How long before `now` the time `at` (RFC 3339) was; `None` if it cannot be parsed.
pub(crate) fn age_at(at: &str, now: chrono::DateTime<chrono::Utc>) -> Option<Duration> {
    let t = chrono::DateTime::parse_from_rfc3339(at).ok()?;
    Some(
        now.signed_duration_since(t)
            .to_std()
            // saturate: a time later than now counts as zero seconds ago
            .unwrap_or(Duration::ZERO),
    )
}

/// The 1007 `SESSION_ENDED` error for a session ended for `reason` (by the user `by`). The user and
/// a delegated token of the session get the same answer.
pub(crate) fn ended(reason: &str, by: Option<String>) -> Error {
    let message = match (reason, by.as_deref()) {
        ("ENDED_BY", Some(name)) => format!("Ваш сеанс завершила(-в) {name}. Увійдіть знову"),
        ("IDLE", _) => "Сеанс завершено через тривалу неактивність. Увійдіть знову".into(),
        ("USER_DISABLED", _) => "Сеанс завершено: вашого користувача вимкнено".into(),
        // Changing the password ends the other sessions.
        ("PASSWORD_CHANGED", _) => "Пароль змінено. Увійдіть з новим паролем".into(),
        ("BASE_RESET", _) => "Сеанс завершено: базу скинуто. Увійдіть знову".into(),
        ("BASE_RESTORE", _) => {
            "Сеанс завершено: базу відновлено з резервної копії. Увійдіть знову".into()
        }
        ("BASE_DELETE", _) => "Сеанс завершено: базу видалено".into(),
        ("BASE_ADOPTED", _) => {
            "Сеанс завершено: базу відновлено з копії на цьому сервері. Увійдіть знову".into()
        }
        _ => "Сеанс завершено. Увійдіть знову".into(),
    };
    Error::Auth {
        kind: AuthErrorKind::SessionEnded,
        message,
        data: Some(json!({"reason": reason, "by": by.map(|n| json!({"name": n}))})),
    }
}

pub fn not_logged_in() -> Error {
    Error::auth(
        AuthErrorKind::NotLoggedIn,
        "Вхід не виконано. Увійдіть у базу",
    )
}

fn unknown_user() -> Error {
    Error::auth(
        AuthErrorKind::UnknownUser,
        "Користувача не знайдено в цій базі",
    )
}

/// Clears the consecutive failed logins of `user` from every network (for a new password). Only
/// this module writes `sys_core_auth_failures` (the `writer-sql` check).
pub fn forget_failures(conn: &Connection, user: &Id) -> Result<(), Error> {
    conn.execute(
        "DELETE FROM sys_core_auth_failures WHERE user_id = ?1",
        params![user],
    )?;
    Ok(())
}

impl AuthService {
    pub fn new(mode: AuthMode, idle_hours: u32) -> Self {
        let s = AuthService {
            required: AtomicBool::new(mode == AuthMode::Required),
            idle_ms: AtomicU64::new(0),
            live_ms: AtomicU64::new(millis(LIVE_FOR)),
            cache: Mutex::new(AuthCache::default()),
            live: LiveTokens::default(),
        };
        s.set_idle_hours(idle_hours);
        s
    }

    /// [`Self::new`] that shares `live`, the live-token memory of the pool whose leases are its
    /// scopes (`crate::pool::BasePool::live_tokens`).
    pub fn sharing(mode: AuthMode, idle_hours: u32, live: LiveTokens) -> Self {
        let mut s = AuthService::new(mode, idle_hours);
        s.live = live;
        s
    }

    pub fn mode(&self) -> AuthMode {
        if self.required.load(Ordering::Relaxed) {
            AuthMode::Required
        } else {
            AuthMode::Optional
        }
    }

    pub fn set_mode(&self, mode: AuthMode) {
        self.required
            .store(mode == AuthMode::Required, Ordering::Relaxed);
    }

    /// The idle limit in hours (`server.network.set {idleHours}`, 1…168).
    pub fn set_idle_hours(&self, hours: u32) {
        self.set_idle_limit(Duration::from_secs(u64::from(hours.clamp(1, 168)) * 3600));
    }

    /// How long a token found live counts as live, instead of [`LIVE_FOR`] (for a test or a
    /// measurement; with zero every message that needs the token reads the session first).
    pub fn set_live_for(&self, live: Duration) {
        self.live_ms.store(millis(live), Ordering::Relaxed);
    }

    fn live_for(&self) -> Duration {
        Duration::from_millis(self.live_ms.load(Ordering::Relaxed))
    }

    /// The idle limit of a session (tests set seconds instead of hours).
    pub fn set_idle_limit(&self, limit: Duration) {
        // saturate: a limit beyond u64 milliseconds is the largest one
        let ms = u64::try_from(limit.as_millis()).unwrap_or(u64::MAX).max(1);
        self.idle_ms.store(ms, Ordering::Relaxed);
    }

    pub fn idle_limit(&self) -> Duration {
        Duration::from_millis(self.idle_ms.load(Ordering::Relaxed))
    }

    /// The session clock ([`LiveTokens::clock`]). The session writer uses the same one, so a check
    /// and the write it causes read the same time.
    fn clock(&self) -> chrono::DateTime<chrono::Utc> {
        self.live.clock()
    }

    /// Offsets the session clock by `seconds` from real time (only with the tests' `test-clock`
    /// feature; [`crate::services::Services::set_clock_offset`] moves it together with the clock of
    /// the delegated tokens).
    #[cfg(feature = "test-clock")]
    pub fn set_clock_offset(&self, seconds: i64) {
        self.live.set_clock_offset(seconds);
    }

    /// The current time by the session clock, formatted as the server writes it into the database.
    pub(crate) fn now(&self) -> String {
        stamp(self.clock())
    }

    /// How long ago `at` (RFC 3339) was by the clock of the sessions; `None` when it cannot be
    /// read.
    pub(crate) fn age(&self, at: &str) -> Option<Duration> {
        age_at(at, self.clock())
    }

    /// `last_seen_at` is written at most this often: 5 minutes, or an eighth of a shorter idle
    /// limit (tests), so an active session never looks idle.
    fn seen_every(&self) -> Duration {
        SEEN_WRITE.min(self.idle_limit() / 8)
    }

    fn cache(&self) -> MutexGuard<'_, AuthCache> {
        self.cache.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Refuses a login from an address paused by failures (1006): the limit by address, in
    /// the memory of this process.
    pub fn check_peer(&self, peer: &str) -> Result<(), Error> {
        self.cache().failures(peer, Instant::now())?;
        Ok(())
    }

    /// Rejects a login of `user` from `network` ([`peer_network`]) with 1006 while the database of
    /// `conn` holds a pause for the pair.
    pub fn check_user(&self, conn: &Connection, user: &Id, network: &str) -> Result<(), Error> {
        let until: Option<Option<String>> = conn
            .query_row(
                "SELECT locked_until FROM sys_core_auth_failures WHERE user_id = ?1 AND network = ?2",
                params![user, network],
                |r| r.get(0),
            )
            .optional()?;
        let Some(at) = until.flatten() else {
            return Ok(());
        };
        // The server writes the pause time itself (RFC 3339), so one that does not parse means a
        // damaged database. That is an error, not «no pause», which would let password guessing go
        // on without pauses.
        let at = chrono::DateTime::parse_from_rfc3339(&at).map_err(|_| {
            Error::internal(
                "пошкоджена позначка паузи входу користувача: момент, до якого вхід призупинено, не \
                 читається. Відновіть базу з резервної копії або зверніться до підтримки",
            )
        })?;
        let left = at
            .with_timezone(&chrono::Utc)
            .signed_duration_since(crate::clock::now());
        if left <= chrono::TimeDelta::zero() {
            // The pause has ended: there is nothing to wait for.
            return Ok(());
        }
        Err(paused(left.to_std().map_err(|e| {
            Error::internal(format!("тривалість паузи входу: {e}"))
        })?))
    }

    /// Reserves an attempt of `peer` before its password is checked. Rejects it (1006) while the
    /// address is paused; otherwise counts it immediately as a failure, under the cache lock, so
    /// parallel attempts cannot all pass the check before one of them fails. A correct password
    /// gives the attempt back ([`Self::release_peer`]). Returns the time of the attempt.
    pub fn reserve_peer(&self, peer: &str) -> Result<Instant, Error> {
        let now = Instant::now();
        self.cache().failures(peer, now)?.push(now);
        Ok(now)
    }

    /// Gives back an attempt of [`Self::reserve_peer`] that did not fail.
    pub fn release_peer(&self, peer: &str, at: Instant) {
        let mut c = self.cache();
        if let Some(list) = c.ip_failures.get_mut(peer)
            && let Some(i) = list.iter().position(|t| *t == at)
        {
            list.remove(i);
        }
    }

    /// Reserves an attempt of `user` from `network` in the database of `conn` before the password
    /// is checked, in one statement (atomic for every connection and process of the database).
    /// Rejects it (1006) while the pair is paused; otherwise counts it immediately as a failure,
    /// with the pause that failure brings ([`pause_after`]). So N parallel attempts check at most
    /// [`FAILURES_BEFORE_PAUSE`] passwords before the pause. A correct password clears the count
    /// ([`Self::succeeded`]). Returns the number of failures in a row, this attempt included.
    pub fn reserve_user(&self, conn: &Connection, user: &Id, network: &str) -> Result<u32, Error> {
        let at = crate::clock::now();
        let pause_at = |n: u32| {
            // saturate: a pause beyond the range of chrono is zero, which stamps the moment of the attempt itself
            pause_after(n).map(|p| stamp(at + chrono::Duration::from_std(p).unwrap_or_default()))
        };
        let first = FAILURES_BEFORE_PAUSE;
        // The pause of the count after this attempt: none below the threshold, then by the count;
        // the longest one from the 6th doubling on.
        let failures: Option<u32> = conn
            .query_row(
                "INSERT INTO sys_core_auth_failures(user_id, network, failures, locked_until, last_failure_at)
                 VALUES (?1, ?11, 1, ?9, ?2)
                 ON CONFLICT(user_id, network) DO UPDATE SET
                     failures = failures + 1,
                     locked_until = CASE
                         WHEN failures + 1 < ?3 THEN NULL
                         WHEN failures + 1 = ?3 THEN ?4
                         WHEN failures + 1 = ?3 + 1 THEN ?5
                         WHEN failures + 1 = ?3 + 2 THEN ?6
                         WHEN failures + 1 = ?3 + 3 THEN ?7
                         WHEN failures + 1 = ?3 + 4 THEN ?8
                         ELSE ?10 END,
                     last_failure_at = excluded.last_failure_at
                 WHERE locked_until IS NULL OR locked_until <= ?2
                 RETURNING failures",
                params![
                    user,
                    stamp(at),
                    first,
                    pause_at(first),
                    pause_at(first + 1),
                    pause_at(first + 2),
                    pause_at(first + 3),
                    pause_at(first + 4),
                    pause_at(1),
                    pause_at(first + 5),
                    network,
                ],
                |r| r.get(0),
            )
            .optional()?;
        match failures {
            Some(n) => Ok(n),
            // The row is paused: the update did not apply.
            None => {
                self.check_user(conn, user, network)?;
                Err(paused(Duration::from_secs(1)))
            }
        }
    }

    /// A failed login of `user` from `peer`, already counted by its reservations.
    pub fn failed(&self, base: &str, user: &Id, peer: &str, failures: u32) {
        tracing::warn!(base, user = %user, peer, failures, "невдала спроба входу");
    }

    /// Whether `given` is the password of `hash`, checked as an attempt of `user` from `peer` the
    /// way `auth.login` checks one: counted for the address and for the user before the check, 1006
    /// while either is paused, given back when the password is right. `conn` must not be in a
    /// transaction that a refusal rolls back, or the count would go with it.
    pub fn attempt(
        &self,
        conn: &Connection,
        base: &str,
        user: &Id,
        peer: &str,
        (given, hash): (&str, &str),
    ) -> Result<bool, Error> {
        let network = peer_network(peer);
        let at = self.reserve_peer(peer)?;
        let failures = match self.reserve_user(conn, user, &network) {
            Ok(n) => n,
            Err(e) => {
                self.release_peer(peer, at);
                return Err(e);
            }
        };
        if !engine::users::verify_password(given, hash) {
            self.failed(base, user, peer, failures);
            return Ok(false);
        }
        self.release_peer(peer, at);
        self.succeeded(conn, user, &network)?;
        Ok(true)
    }

    /// Records a successful login of `user` from `network`: forgets the consecutive failures of the
    /// pair. Those from other networks stay, so the user's login does not end the pause of a
    /// guesser.
    pub fn succeeded(&self, conn: &Connection, user: &Id, network: &str) -> Result<(), Error> {
        conn.execute(
            "DELETE FROM sys_core_auth_failures WHERE user_id = ?1 AND network = ?2",
            params![user, network],
        )?;
        Ok(())
    }

    /// Writes the sessions of the database of `conn`, and what goes with them, in one transaction
    /// ([`LiveTokens::write`]). Afterwards the live-token memory is cleared if a write may have
    /// ended a token, and the reasons of the ended sessions are remembered, so they can still be
    /// reported after a reset or a restore removes the rows.
    pub fn write<T>(
        &self,
        conn: &mut Connection,
        body: impl FnOnce(&mut TokenLifeTx<'_>) -> Result<T, Error>,
    ) -> Result<T, Error> {
        let (value, ended) = self.live.write(conn, body)?;
        for e in ended {
            self.remember_ended(&e.hash, &e.reason, e.by);
        }
        Ok(value)
    }

    /// The live-token memory, a handle for a write through the queue of a database
    /// (`crate::pool::BasePool::write_soon`) and for a connection lease ([`LiveTokens::watching`]).
    pub fn live_tokens(&self) -> &LiveTokens {
        &self.live
    }

    /// The session of a token whose database is open in `conn`. Ended or idle sessions give 1007.
    /// `activity` marks the call as user activity (it is not one of [`crate::rpc::NOT_ACTIVITY`]),
    /// which renews `last_seen_at`.
    pub fn resolve(
        &self,
        conn: &mut Connection,
        base: &str,
        token: &str,
        activity: bool,
    ) -> Result<SessionInfo, Error> {
        let Some((token_base, secret)) = split_token(token) else {
            return Err(not_logged_in());
        };
        if token_base != base {
            return Err(Error::auth(
                AuthErrorKind::WrongBase,
                "Сеанс належить іншій базі. Увійдіть у цю базу",
            ));
        }
        self.resolve_hash(conn, base, &sha256_hex(secret), activity)
    }

    /// [`Self::resolve`] by token hash: the check and its write run on the single connection `conn`
    /// (it must be able to write; the end of a session goes through [`Self::write`]).
    pub fn resolve_hash(
        &self,
        conn: &mut Connection,
        base: &str,
        hash: &str,
        activity: bool,
    ) -> Result<SessionInfo, Error> {
        let checked = self.check_hash(conn, base, hash, activity)?;
        let info = checked.info;
        match checked.write {
            None => Ok(info),
            Some(SessionWrite::Seen) => {
                life::write_seen(conn, &info)?;
                Ok(info)
            }
            Some(SessionWrite::End("IDLE")) => {
                if self.write(conn, |tx| tx.end_idle(&info))? {
                    return Err(ended("IDLE", None));
                }
                // Another process renewed it after the read: the session is active, read it again.
                self.resolve_hash(conn, base, hash, activity)
            }
            Some(SessionWrite::End(reason)) => {
                self.write(conn, |tx| tx.end(&info, reason, None))?;
                Err(ended(reason, None))
            }
        }
    }

    /// [`Self::check_hash`] of a token (`<base>.<secret>`).
    pub fn check(
        &self,
        conn: &Connection,
        base: &str,
        token: &str,
        activity: bool,
    ) -> Result<Checked, Error> {
        let Some((token_base, secret)) = split_token(token) else {
            return Err(not_logged_in());
        };
        if token_base != base {
            return Err(Error::auth(
                AuthErrorKind::WrongBase,
                "Сеанс належить іншій базі. Увійдіть у цю базу",
            ));
        }
        self.check_hash(conn, base, &sha256_hex(secret), activity)
    }

    /// Checks a session by its token hash **without writing**, so it also runs on a read
    /// connection. Whatever needs writing comes back in [`Checked::write`]: `last_seen_at` (a
    /// service write «if free») or the end of the session (a write through the queue). When the
    /// session is ending, `Checked::info.last_seen_at` keeps the value that was read: the end for
    /// idleness is written only if nobody renewed it meanwhile ([`Self::end_row`]).
    ///
    /// Every call reads everything from the database: whether the session is still open, whether
    /// its user is still enabled, and how long it has been idle, by `last_seen_at`, which every
    /// process serving the user renews. So a change made by any route (another request, another
    /// process, a restored copy, an edit of the file) takes effect immediately, and a process that
    /// has not seen the user for hours never ends a session that another process keeps busy.
    pub fn check_hash(
        &self,
        conn: &Connection,
        base: &str,
        hash: &str,
        activity: bool,
    ) -> Result<Checked, Error> {
        // Taken before the read: what the check finds is remembered only if nothing has ended a
        // token since.
        let ticket = self.live.ticket(conn);
        let row: Option<SessionRow> = conn
            .query_row(
                &format!(
                    "SELECT {SESSION_COLUMNS}
                     FROM sys_core_auth_sessions s LEFT JOIN pri_core_users u ON u.id = s.user_id
                     WHERE s.token_hash = ?1"
                ),
                [hash],
                session_row,
            )
            .optional()?;
        let Some(row) = row else {
            return Err(self.ended_error(hash).unwrap_or_else(not_logged_in));
        };
        let (id, user_id, since, seen, ended_at, reason, by, peer, agent, name, has_pw, disabled) =
            row;
        if ended_at.is_some() {
            // saturate: a session that ended without a reason is reported as a logout
            return Err(ended(reason.as_deref().unwrap_or("LOGOUT"), by));
        }
        let (Some(name), Some(has_password), Some(disabled)) = (name, has_pw, disabled) else {
            return Err(unknown_user());
        };
        let mut info = SessionInfo {
            id,
            base: base.to_string(),
            token_hash: hash.to_string(),
            user_id,
            user_name: name,
            has_password,
            since,
            last_seen_at: seen,
            peer,
            agent,
            grant: None,
            delegation: None,
        };
        let idle_for = self.age(&info.last_seen_at);
        let write = if disabled {
            Some(SessionWrite::End("USER_DISABLED"))
        } else if idle_for.is_some_and(|d| d > self.idle_limit()) {
            Some(SessionWrite::End("IDLE"))
        } else if activity && idle_for.is_none_or(|d| d >= self.seen_every()) {
            info.last_seen_at = self.now();
            Some(SessionWrite::Seen)
        } else {
            None
        };
        Ok(Checked {
            info,
            write,
            ticket,
        })
    }

    /// Ends a checked session ([`SessionWrite::End`]) whose row is written later, through the queue
    /// ([`TokenLifeTx::end_row`]): remembers the reason now and returns the error to answer with.
    pub fn ending(&self, info: &SessionInfo, reason: &str) -> Error {
        self.remember_ended(&info.token_hash, reason, None);
        ended(reason, None)
    }

    /// The open sessions of the database of `conn` (`base` is its id), earliest first, read from
    /// `sys_core_auth_sessions`. Ended and idle sessions and those of disabled users are left out
    /// (every process sees the same list).
    pub fn sessions_of(&self, conn: &Connection, base: &str) -> Result<Vec<SessionInfo>, Error> {
        self.query_sessions(conn, base, "AND u.disabled = 0", &[])
    }

    /// The open session rows of `user` in the database of `conn`, including idle ones and also when
    /// the user is disabled. The call that disables a user or sets their password ends these
    /// sessions (`session::end_user_sessions_on`): by then [`Self::sessions_of`] no longer lists
    /// them, and an idle row left open would come back to life under a longer idle limit set later.
    pub fn open_sessions_of_user(
        &self,
        conn: &Connection,
        base: &str,
        user: &Id,
    ) -> Result<Vec<SessionInfo>, Error> {
        self.query_rows(conn, base, "AND s.user_id = ?1", &[user], true)
    }

    /// The open session `id` in the database of `conn`.
    pub fn by_id(
        &self,
        conn: &Connection,
        base: &str,
        id: &str,
    ) -> Result<Option<SessionInfo>, Error> {
        Ok(self
            .query_sessions(conn, base, "AND u.disabled = 0 AND s.id = ?1", &[&id])?
            .into_iter()
            .next())
    }

    fn query_sessions(
        &self,
        conn: &Connection,
        base: &str,
        filter: &'static str,
        args: &[&dyn rusqlite::ToSql],
    ) -> Result<Vec<SessionInfo>, Error> {
        self.query_rows(conn, base, filter, args, false)
    }

    /// The rows of [`Self::query_sessions`]; `with_idle` also returns those idle past the limit.
    fn query_rows(
        &self,
        conn: &Connection,
        base: &str,
        filter: &'static str,
        args: &[&dyn rusqlite::ToSql],
        with_idle: bool,
    ) -> Result<Vec<SessionInfo>, Error> {
        let mut stmt = conn.prepare(&format!(
            "SELECT s.id, s.token_hash, s.user_id, s.created_at, s.last_seen_at, s.peer, s.agent,
                    u.name, u.password_hash IS NOT NULL
             FROM sys_core_auth_sessions s JOIN pri_core_users u ON u.id = s.user_id
             WHERE s.ended_at IS NULL {filter}
             ORDER BY s.created_at, s.id"
        ))?;
        let rows = stmt.query_map(args, |r| {
            Ok(SessionInfo {
                id: r.get(0)?,
                base: base.to_string(),
                token_hash: r.get(1)?,
                user_id: r.get(2)?,
                since: r.get(3)?,
                last_seen_at: r.get(4)?,
                peer: r.get(5)?,
                agent: r.get(6)?,
                user_name: r.get(7)?,
                has_password: r.get(8)?,
                grant: None,
                delegation: None,
            })
        })?;
        let limit = self.idle_limit();
        let mut out = Vec::new();
        for s in rows {
            let s = s?;
            if !with_idle && self.age(&s.last_seen_at).is_some_and(|d| d > limit) {
                continue;
            }
            out.push(s);
        }
        Ok(out)
    }

    /// Remembers that the session of `hash` ended (bounded by [`ENDED_KEPT`], [`ENDED_MAX`]).
    fn remember_ended(&self, hash: &str, reason: &str, by: Option<String>) {
        let mut c = self.cache();
        c.ended.retain(|_, e| e.at.elapsed() < ENDED_KEPT);
        if c.ended.len() >= ENDED_MAX
            && let Some(oldest) = c
                .ended
                .iter()
                .min_by_key(|(_, e)| e.at)
                .map(|(k, _)| k.clone())
        {
            c.ended.remove(&oldest);
        }
        c.ended.insert(
            hash.to_string(),
            Ended {
                reason: reason.to_string(),
                by,
                at: Instant::now(),
            },
        );
    }

    /// The 1007 `sessionEnded` error for a session that this process ended and whose row is gone.
    pub fn ended_error(&self, hash: &str) -> Option<Error> {
        self.cache()
            .ended
            .get(hash)
            .filter(|e| e.at.elapsed() < ENDED_KEPT)
            .map(|e| ended(&e.reason, e.by.clone()))
    }

    /// [`Self::ended_error`] for a login session token (`<base>.<secret>`); a token of another kind
    /// has no separate row in `sys_core_auth_sessions`.
    pub fn ended_token_error(&self, token: &str) -> Option<Error> {
        let Some(Bearer::Login { secret, .. }) = bearer(token) else {
            return None;
        };
        self.ended_error(&sha256_hex(secret))
    }

    /// Checks an agent token on `conn`, a connection to its database: `read` finds its grant (a
    /// stored or a delegated token), with nothing to write. The live-token memory ticket
    /// ([`LiveTicket`]) is taken here, before `read` runs, so no check is remembered live with a
    /// ticket taken after its read.
    pub fn check_agent(
        &self,
        conn: &Connection,
        read: impl FnOnce(&Connection) -> Result<SessionInfo, Error>,
    ) -> Result<Checked, Error> {
        let ticket = self.live.ticket(conn);
        read(conn).map(|info| Checked {
            info,
            write: None,
            ticket,
        })
    }

    /// Remembers the token as live, with what the check `checked` found ([`LiveVerdict`]; a
    /// delegated token no longer than its own term), unless a write that may have ended a token has
    /// committed since the check began ([`LiveTicket`]).
    pub fn note_live(&self, token: &str, checked: &Checked) {
        if let Some(key) = memory_key(token) {
            self.live.note(
                checked.ticket,
                key,
                LiveVerdict::of(&checked.info),
                self.live_for(),
            );
        }
    }

    /// Forgets the token as live: it gave no live session.
    pub fn forget_live(&self, token: &str) {
        if let Some(key) = memory_key(token) {
            self.live.forget(&key);
        }
    }

    /// What the token gave less than [`LIVE_FOR`] ago in this process (for a delegated token, also
    /// before its term ends), if nothing in this process may have ended it since
    /// ([`life::TOKEN_LIFE`], [`Self::token_life_changed`]). Then the session is not read again
    /// before the queue of its message (`crate::rpc::standing`). Every call still checks its
    /// session in its database; the verdict only saves the check before the queue.
    pub fn live_verdict(&self, token: &str) -> Option<LiveVerdict> {
        self.live.verdict(&memory_key(token)?, self.live_for())
    }

    /// Whether [`Self::live_verdict`] remembers the token.
    pub fn seen_live(&self, token: &str) -> bool {
        self.live_verdict(token).is_some()
    }

    /// Reports a committed change in this process that may have ended a token: a write to
    /// [`life::TOKEN_LIFE`] (whose scope reports it itself, [`LiveTokens::write`],
    /// [`LiveTokens::watching`]) or an administrator's action on a database file (a reset, a
    /// restore, a deletion). After it no token counts as live until a call with that token checks
    /// its session again.
    pub fn token_life_changed(&self) {
        self.live.changed();
    }
}

#[cfg(test)]
mod tests {
    /// Addresses in the same /24 or /64 share one count.
    #[test]
    fn a_peer_is_counted_by_its_network() {
        assert_eq!(peer_network("203.0.113.7"), "203.0.113.0/24");
        assert_eq!(peer_network("203.0.113.250"), "203.0.113.0/24");
        assert_eq!(peer_network("2001:db8:1:2:3::9"), "2001:db8:1:2::/64");
        assert_eq!(peer_network("2001:db8:1:2:ffff::1"), "2001:db8:1:2::/64");
        assert_ne!(
            peer_network("2001:db8:1:3::1"),
            peer_network("2001:db8:1:2::1")
        );
        assert_eq!(peer_network("::ffff:192.0.2.1"), "192.0.2.0/24");
        assert_eq!(peer_network("local"), "local");
        assert_eq!(peer_network("unknown"), "unknown");
    }

    use super::*;

    /// Nothing that carries a token or its hash shows either one in `Debug`: the caller, the
    /// session, a checked session, an agent token with its database in front.
    #[test]
    fn debug_shows_no_token() {
        let token = "base-1.agt_0190a0f0_SECRETSECRETSECRET";
        let hash = "f00dfeedf00dfeedf00dfeedf00dfeed";
        let caller = Caller {
            token: Some(token.into()),
            peer: "10.0.0.7".into(),
            agent: "Chrome · Linux".into(),
        };
        let info = SessionInfo {
            id: "s-1".into(),
            base: "base-1".into(),
            token_hash: hash.into(),
            user_id: Id::parse("0190a0f0-1234-7abc-8def-0123456789ab").unwrap(),
            user_name: "Іваненко".into(),
            has_password: true,
            since: "2026-11-26T10:00:00Z".into(),
            last_seen_at: "2026-11-26T10:00:00Z".into(),
            peer: "10.0.0.7".into(),
            agent: "Chrome · Linux".into(),
            grant: None,
            delegation: None,
        };
        let memory = rusqlite::Connection::open_in_memory().unwrap();
        let checked = AuthService::default()
            .check_agent(&memory, |_| Ok(info.clone()))
            .expect("checked");
        for shown in [
            format!("{caller:?}"),
            format!("{caller:#?}"),
            format!("{info:?}"),
            format!("{checked:?}"),
        ] {
            assert!(
                !shown.contains("SECRET") && !shown.contains("agt_"),
                "{shown}"
            );
            assert!(!shown.contains(hash), "{shown}");
        }
        // Non-secrets stay visible, including whether there is a token.
        assert!(format!("{caller:?}").contains("10.0.0.7"));
        assert!(format!("{caller:?}").contains("Some(\"***\")"));
        assert!(format!("{:?}", Caller::local()).contains("token: None"));
        assert!(format!("{info:?}").contains("Іваненко"));
    }

    /// One grammar covers the three kinds of token. Anything else (a dot or a `~` too many, `.x`
    /// after a token, upper case or `/` in the database id, a token too long) is not a token and
    /// has no database. A stored token followed by `.x` must not yield a «base» that holds its
    /// secret.
    #[test]
    fn the_grammar_of_a_bearer_token() {
        let login = format!("base-1.{}", "A".repeat(43));
        let stored = format!("base-1.agt_{}_{}", "a".repeat(32), "B".repeat(64));
        let seal = format!("v2~kid-1~{}~{}", "e".repeat(40), "t".repeat(43));
        let delegated = format!("base-1.agd_{seal}");
        assert!(matches!(bearer(&login), Some(Bearer::Login { secret, .. }) if secret.len() == 43));
        assert!(matches!(bearer(&stored), Some(Bearer::Stored { .. })));
        let Some(Bearer::Delegated { base, seal: parts }) = bearer(&delegated) else {
            panic!("a delegated token")
        };
        assert_eq!(base.as_str(), "base-1");
        assert_eq!(parts.kid, "kid-1");
        assert_eq!(
            parts.signed_text(),
            format!("v2.kid-1.{}.{}", "e".repeat(40), "t".repeat(43))
        );
        for bad in [
            String::new(),
            "base-1".into(),
            format!("{stored}.x"),
            format!("{login}.x"),
            format!("{delegated}.x"),
            format!("{delegated}~"),
            delegated.replace('~', "."),
            delegated.replacen('~', ".", 2),
            format!("Base-1.agd_{seal}"),
            format!("ba/se.agd_{seal}"),
            format!("-base.agd_{seal}"),
            format!("base-1.agd_v3~kid~{}~{}", "e".repeat(4), "t".repeat(43)),
            format!("base-1.agd_v2~kid~{}~{}", "e".repeat(4), "t".repeat(42)),
            format!("base-1.agd_v2~kid~{}~{}", "e".repeat(801), "t".repeat(43)),
            format!("base-1.agd_v2~{}~e~{}", "k".repeat(65), "t".repeat(43)),
            format!("base-1.agt_{}_{}", "a".repeat(31), "b".repeat(64)),
            format!("base-1.agt_{}_{}", "g".repeat(32), "b".repeat(64)),
            format!("base-1.{}", "A".repeat(42)),
            format!("base-1.{}", "A".repeat(44)),
            "local.abcdef".into(),
            format!("{}.{}", "a".repeat(54), "A".repeat(43)),
            format!("base-1.agd_v2~k~{}~{}", "e".repeat(800), "t".repeat(43)) + &"x".repeat(200),
        ] {
            assert!(bearer(&bad).is_none(), "{bad}");
        }
        // A secret of a login that happens to begin like another kind is a login: the kinds by
        // their build.
        for prefix in ["agt_", "agd_"] {
            let secret = format!("{prefix}{}", "B".repeat(39));
            let token = format!("base-1.{secret}");
            assert!(
                matches!(bearer(&token), Some(Bearer::Login { secret: s, .. }) if s == secret),
                "{token}"
            );
        }
        // The memory key covers the database too: the same rest under another database gives
        // another key.
        assert_eq!(
            memory_key(&login),
            Some(LiveKey::new(Base("base-1"), &"A".repeat(43)))
        );
        assert_ne!(
            memory_key(&login),
            memory_key(&format!("base-2.{}", "A".repeat(43)))
        );
        assert_eq!(memory_key("x"), None);
        // The Debug of a kind shows only its database.
        let shown = format!("{:?}", bearer(&stored).unwrap());
        assert_eq!(shown, "Stored(base-1, ***)");
    }

    #[test]
    fn tokens_and_peers() {
        assert_eq!(split_token("base-1.abc"), Some(("base-1", "abc")));
        assert_eq!(split_token("abc"), None);
        assert_eq!(split_token(".abc"), None);
        assert_eq!(peer_text(None), "local");
        assert_eq!(peer_text(Some("127.0.0.1".parse().unwrap())), "local");
        assert_eq!(peer_text(Some("::1".parse().unwrap())), "local");
        assert_eq!(
            peer_text(Some("192.168.1.15".parse().unwrap())),
            "192.168.1.15"
        );
        assert_eq!(
            agent_text(
                "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/141.0 Safari/537.36"
            ),
            "Chrome · Windows"
        );
        assert_eq!(random_secret().unwrap().len(), 43);
    }

    /// The end for idleness does not overwrite a `last_seen_at` another process renewed
    /// after this one read it.
    #[test]
    fn an_idle_end_keeps_a_session_renewed_meanwhile() {
        let app = crate::build_app_of(&crate::Edition::BARE, None).expect("app");
        let mut conn = app.open_in_memory().expect("base");
        let (v, _) = app
            .call(
                &mut conn,
                "user.create",
                json!({"name": "Анна Коваль", "password": "пароль-анни"}),
            )
            .expect("user");
        let id = Id::parse(v["id"].as_str().unwrap()).unwrap();
        let user = engine::ReadCtx::new(&app, &conn).user(&id).unwrap();
        let auth = AuthService::new(AuthMode::Required, 12);
        let (token, read) = auth
            .write(&mut conn, |tx| tx.open("b", &user, &Caller::local()))
            .unwrap();
        // What this process read is stale: another one renewed the session since.
        let mut stale = read.clone();
        stale.last_seen_at = "2026-01-01T00:00:00.000Z".into();
        conn.execute(
            "UPDATE sys_core_auth_sessions SET last_seen_at = ?2 WHERE id = ?1",
            params![read.id, "2026-01-01T00:00:00.000Z"],
        )
        .unwrap();
        conn.execute(
            "UPDATE sys_core_auth_sessions SET last_seen_at = ?2 WHERE id = ?1",
            params![read.id, auth.now()],
        )
        .unwrap();
        assert!(
            !auth.write(&mut conn, |tx| tx.end_idle(&stale)).unwrap(),
            "renewed: not ended"
        );
        assert!(auth.resolve(&mut conn, "b", &token, true).is_ok());
        // A session that really is idle ends, with the reason.
        conn.execute(
            "UPDATE sys_core_auth_sessions SET last_seen_at = ?2 WHERE id = ?1",
            params![read.id, "2026-01-01T00:00:00.000Z"],
        )
        .unwrap();
        let e = auth.resolve(&mut conn, "b", &token, true).unwrap_err();
        assert_eq!(e.data()["reason"], "IDLE", "{e}");
    }

    #[test]
    fn the_pause_doubles_up_to_fifteen_minutes() {
        let secs = |n| pause_after(n).map(|d| d.as_secs());
        for n in 0..FAILURES_BEFORE_PAUSE {
            assert_eq!(secs(n), None, "{n}");
        }
        assert_eq!(secs(5), Some(30));
        assert_eq!(secs(6), Some(60));
        assert_eq!(secs(7), Some(120));
        assert_eq!(secs(8), Some(240));
        assert_eq!(secs(9), Some(480));
        assert_eq!(secs(10), Some(900));
        assert_eq!(secs(11), Some(900));
        assert_eq!(secs(u32::MAX), Some(900));
    }

    #[test]
    fn failures_of_an_address_pause_it_in_the_process() {
        let a = AuthService::new(AuthMode::Required, 12);
        let mut c = a.cache();
        c.ip_failures
            .insert("1.2.3.4".into(), vec![Instant::now(); PEER_FAILURES + 1]);
        drop(c);
        let e = a.check_peer("1.2.3.4").unwrap_err();
        assert_eq!(e.code(), 1006);
        assert!(e.to_string().contains("Забагато невдалих спроб"), "{e}");
        // Another address is not paused.
        assert!(a.check_peer("5.6.7.8").is_ok());
    }

    #[test]
    fn the_addresses_of_old_failures_are_forgotten() {
        let a = AuthService::new(AuthMode::Required, 12);
        let now = Instant::now();
        let mut c = a.cache();
        for i in 0..100 {
            c.failures(&format!("10.0.0.{i}"), now).unwrap().push(now);
        }
        c.failures("10.0.1.1", now).unwrap();
        assert_eq!(c.ip_failures.len(), 101);
        // Still within the window: nothing is forgotten.
        c.failures("10.0.1.1", now + PEER_WINDOW / 2).unwrap();
        assert_eq!(c.ip_failures.len(), 101);
        c.failures("10.0.1.1", now + PEER_WINDOW).unwrap();
        assert_eq!(c.ip_failures.len(), 1);
    }

    #[test]
    fn an_attempt_of_an_address_is_counted_until_it_is_given_back() {
        let a = AuthService::new(AuthMode::Required, 12);
        let mut held = Vec::new();
        for _ in 0..=PEER_FAILURES {
            held.push(a.reserve_peer("1.2.3.4").unwrap());
        }
        // The 31 attempts in flight count: the 32nd is refused.
        assert_eq!(a.reserve_peer("1.2.3.4").unwrap_err().code(), 1006);
        // One of them had the right password: the address may try again.
        a.release_peer("1.2.3.4", held.pop().unwrap());
        assert!(a.reserve_peer("1.2.3.4").is_ok());
        assert_eq!(a.reserve_peer("1.2.3.4").unwrap_err().code(), 1006);
    }
}
