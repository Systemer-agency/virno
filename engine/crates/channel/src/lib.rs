//! The contract of a **channel**: a transport mounted into `ledgerd` (an agent protocol over HTTP)
//! that acts as an in-process client of the API.
//!
//! A channel receives a verified request and nothing else:
//!
//! * the server mounts it at `/{name}` ([`Mount`]). **Before** [`Channel::handle`] runs, the server
//!   checks `Host` and `Origin`, the HTTP method, `Content-Type: application/json`, and that the
//!   request carries credentials of a kind the mount declares ([`Mount::credentials`],
//!   [`Credential`]). A request that fails any check never reaches the channel: access is closed by
//!   default;
//! * [`Request::session`] looks up the credentials in the database and returns a [`Session`]: the
//!   RPC API bound to the verified caller. Every [`Session::call`] goes through the `/rpc`
//!   dispatcher as that caller, so the token is checked again on each call (a revoked token stops
//!   working at the next call) and its rights are checked in the same place as for `/rpc`. There is
//!   no public constructor for a session backed by the server: only the server creates the
//!   [`host::Gate`] that a session calls through;
//! * [`Signer`] signs what the channel hands to its client and later gets back (the state of a
//!   confirmation). Its keys are derived from the server keys for this channel alone: the channel
//!   never sees the server keys, and a state issued by one channel does not open in another.
//!
//! This crate depends on no other crate of the workspace, and a channel crate (`channel-*`) depends
//! only on this one. Without `engine`, `store` and `rusqlite` a channel cannot bypass its session
//! to reach the database, and the build enforces this, not a convention.
#![forbid(unsafe_code)]
#![deny(clippy::fn_params_excessive_bools, clippy::struct_excessive_bools)]

mod about;
pub mod host;
mod signer;

use std::fmt;

pub use http;
use http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, header};
use serde_json::Value;
use sha2::{Digest, Sha256};

pub use about::{About, HTTP, PromptWay};
pub use signer::{
    Domain, Expired, Forged, MAX_STATE_TTL, Sealed, Signer, TermTooLong, Ttl, hmac_sha256, unix_now,
};

/// A transport mounted into `ledgerd`. One value serves every request and keeps no state between
/// requests (several processes of a server answer the same client).
pub trait Channel: Send + Sync + 'static {
    /// Where and how it is mounted; asked once, when the router is built.
    fn mount(&self) -> Mount;

    /// The answer to one request that passed the checks of the server; runs on a blocking
    /// thread.
    fn handle(&self, request: Request) -> Response;

    /// What the channel tells agents and people about itself ([`About`]); the server serves it only
    /// while the channel is mounted. Nothing by default.
    fn about(&self) -> About {
        About::NONE
    }
}

/// Where a channel is mounted and what its requests must carry.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Mount {
    /// `[a-z][a-z0-9-]*`, at most 32 characters: the route `/{name}`, `via` in the log of
    /// requests and the domain of its keys ([`Signer`]).
    pub name: &'static str,
    /// The HTTP methods of the route; any other gets 405.
    pub methods: &'static [Method],
    /// The request headers of the channel a page of an allowed origin may send (CORS), besides
    /// `Content-Type` and `Authorization`.
    pub headers: &'static [&'static str],
    /// The kinds of credentials a request may carry: it needs one of them, else 401. A kind not
    /// named here is rejected, so a channel accepts a delegated agent token only by naming it.
    pub credentials: &'static [Credential],
}

impl Mount {
    /// `POST /{name}` that accepts the `credentials` and allows no extra request headers.
    pub const fn new(name: &'static str, credentials: &'static [Credential]) -> Mount {
        Mount {
            name,
            methods: &[Method::POST],
            headers: &[],
            credentials,
        }
    }

    /// Sets the route's methods instead of `POST`.
    pub const fn methods(mut self, methods: &'static [Method]) -> Mount {
        self.methods = methods;
        self
    }

    /// The request headers of the channel (CORS).
    pub const fn headers(mut self, headers: &'static [&'static str]) -> Mount {
        self.headers = headers;
        self
    }

    /// Why the name cannot be a separate route; `None` if it can.
    pub fn name_problem(&self) -> Option<String> {
        let name = self.name;
        let mut bytes = name.bytes();
        let ok = name.len() <= 32
            && bytes.next().is_some_and(|b| b.is_ascii_lowercase())
            && bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
        (!ok).then(|| {
            format!(
                "назва каналу «{name}» має бути з малих латинських літер, цифр і «-», починатися з літери, до 32 символів"
            )
        })
    }
}

/// The credentials a request of a channel must carry. Exhaustive on purpose: a new kind does not
/// compile until the server checks it (the adapter `server::channels`). No kind is a user's login
/// token: that would let the agent do everything the user may do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Credential {
    /// `Authorization: Bearer <base>.agt_…`: a stored agent token that a user issued.
    AgentToken,
    /// `Authorization: Bearer <base>.agd_…`: a delegated agent token that a user issued from their
    /// login session, valid for minutes; its seal and expiry are checked before the channels'
    /// queue.
    DelegatedAgentToken,
}

/// What a token may do, according to the database.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    /// Only the methods that change nothing (`x-effect: NONE`).
    Read,
    /// Also the data and the books.
    Write,
}

impl Access {
    /// `READ` or `WRITE`, as the API names the level.
    pub fn as_str(self) -> &'static str {
        match self {
            Access::Read => "READ",
            Access::Write => "WRITE",
        }
    }
}

/// The checked caller of a session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Principal {
    base: String,
    access: Access,
    fingerprint: String,
}

impl Principal {
    /// The token's database (its prefix): the channel does not choose it.
    pub fn base(&self) -> &str {
        &self.base
    }

    pub fn access(&self) -> Access {
        self.access
    }

    /// Not a token that only reads.
    pub fn writes(&self) -> bool {
        match self.access {
            Access::Read => false,
            Access::Write => true,
        }
    }

    /// What a signed state is bound to: [`fingerprint`] of a stored token, or
    /// [`fingerprint_of_delegation`] of a delegated one.
    pub fn fingerprint(&self) -> &str {
        &self.fingerprint
    }
}

/// The fingerprint of a delegation, computed from the database, the login session it was issued
/// from, its level and its label, not from the token text. So the user's consent outlives the
/// renewal of the token (a fresh token of the same delegation has the same fingerprint), while
/// another session, level or label gives a different one. It has its own domain tag, so it never
/// equals the [`fingerprint`] of any token.
pub fn fingerprint_of_delegation(base: &str, session: &str, access: Access, label: &str) -> String {
    let mut hash = Sha256::new();
    // Hashes `"oblik/channel/principal\0delegation\0" + base \0 session \0 access \0 label`; no
    // part contains a `\0` (a database id, a UUID, `READ`/`WRITE`, a label `[a-z][a-z0-9-]*`).
    hash.update(b"oblik/channel/principal\0delegation\0");
    hash.update(
        [base, session, access.as_str(), label]
            .join("\0")
            .as_bytes(),
    );
    hex::encode(&hash.finalize()[..16])
}

/// The fingerprint of a caller: of its token, or of the fact that it has none. It is not the
/// SHA-256 of the token that the database stores: the input differs, so a state that carries the
/// fingerprint gives nothing to check a guessed secret against.
pub fn fingerprint(token: Option<&str>) -> String {
    let mut hash = Sha256::new();
    hash.update(b"oblik/channel/principal\0");
    match token.map(str::trim).filter(|t| !t.is_empty()) {
        Some(token) => {
            hash.update(b"token\0");
            hash.update(token.as_bytes());
        }
        None => hash.update(b"none\0"),
    }
    hex::encode(&hash.finalize()[..16])
}

/// A rejection by the server: the HTTP status and the JSON-RPC error object
/// (`{code, message, data?}`), which the channel returns in its own format.
#[derive(Debug, Clone, PartialEq)]
pub struct Denied {
    pub status: StatusCode,
    pub error: Value,
}

/// One request that passed the server's checks ([`Channel`]). Its headers are the request's headers
/// without `Authorization` and `Cookie`: the channel reaches the API through its [`Session`], never
/// with the credentials themselves.
pub struct Request {
    headers: HeaderMap,
    body: String,
    signer: Signer,
    gate: Option<Box<dyn host::Gate>>,
}

impl fmt::Debug for Request {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Request")
            .field("headers", &self.headers)
            .field("body", &self.body.len())
            .finish_non_exhaustive()
    }
}

impl Request {
    pub fn headers(&self) -> &HeaderMap {
        &self.headers
    }

    /// The body (UTF-8: the server refuses another one before the channel).
    pub fn body(&self) -> &str {
        &self.body
    }

    /// The signer of this channel.
    pub fn signer(&self) -> &Signer {
        &self.signer
    }

    /// The caller's session: reads the request's credentials in the database. `Err` if the
    /// credentials are not (or no longer) valid, with the API's reason; a second call is rejected
    /// too (one request, one session).
    pub fn session(&mut self) -> Result<Session, Denied> {
        let Some(mut gate) = self.gate.take() else {
            return Err(Denied {
                status: StatusCode::INTERNAL_SERVER_ERROR,
                error: serde_json::json!({
                    "code": -32603,
                    "message": "Внутрішня помилка: сеанс цього запиту вже відкрито"
                }),
            });
        };
        let principal = gate.open()?;
        Ok(Session { gate, principal })
    }
}

/// The API as the checked caller of one request.
pub struct Session {
    gate: Box<dyn host::Gate>,
    principal: Principal,
}

impl fmt::Debug for Session {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Session")
            .field("principal", &self.principal)
            .finish_non_exhaustive()
    }
}

impl Session {
    /// Calls `method` with `params` and returns the whole JSON-RPC response object; `Err` means
    /// there is no response at all. The token is checked again on every call, so a revoked one is
    /// rejected here with the API's error.
    pub fn call(&mut self, method: &str, params: Value) -> Result<Value, String> {
        self.gate.call(method, params)
    }

    pub fn principal(&self) -> &Principal {
        &self.principal
    }
}

/// A channel's response to one request.
#[derive(Debug, Clone, PartialEq)]
pub struct Response {
    status: StatusCode,
    headers: HeaderMap,
    body: String,
    code: Option<i64>,
    /// The response carries a value a caller could act with (the signed state of a channel's
    /// confirmation): the host never compresses it (BREACH, `server::compress`).
    secret: bool,
}

impl Response {
    /// `body` as `application/json`; the code of its `error`, if any, goes to the request log.
    pub fn json(status: StatusCode, body: &Value) -> Response {
        let mut headers = HeaderMap::new();
        headers.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/json"),
        );
        Response {
            status,
            headers,
            body: body.to_string(),
            code: body["error"]["code"].as_i64(),
            secret: false,
        }
    }

    /// No body (`202 Accepted` for a notification).
    pub fn empty(status: StatusCode) -> Response {
        Response {
            status,
            headers: HeaderMap::new(),
            body: String::new(),
            code: None,
            secret: false,
        }
    }

    /// Marks the response as carrying a secret ([`Response::carries_secret`]): the channel does
    /// this where it puts one in.
    pub fn carrying_secret(mut self) -> Response {
        self.secret = true;
        self
    }

    /// Whether the response carries a secret; the host does not compress one that does.
    pub fn carries_secret(&self) -> bool {
        self.secret
    }

    /// One more header.
    pub fn with_header(mut self, name: HeaderName, value: HeaderValue) -> Response {
        self.headers.insert(name, value);
        self
    }

    pub fn status(&self) -> StatusCode {
        self.status
    }

    pub fn headers(&self) -> &HeaderMap {
        &self.headers
    }

    pub fn body(&self) -> &str {
        &self.body
    }

    /// The JSON-RPC error code of the answer, for the log of requests.
    pub fn code(&self) -> Option<i64> {
        self.code
    }

    /// The parts for the HTTP answer.
    pub fn into_parts(self) -> (StatusCode, HeaderMap, String) {
        (self.status, self.headers, self.body)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::indexing_slicing, reason = "test code")]
    use super::*;
    use serde_json::json;

    struct Echo;

    impl host::Gate for Echo {
        fn open(&mut self) -> Result<Principal, Denied> {
            Ok(host::principal(
                "local",
                Access::Read,
                Some("local.agt_1_2"),
            ))
        }

        fn call(&mut self, method: &str, params: Value) -> Result<Value, String> {
            Ok(json!({"jsonrpc": "2.0", "id": 1, "result": {"method": method, "params": params}}))
        }
    }

    #[test]
    fn a_request_opens_one_session_and_drops_the_credentials() {
        let mut headers = HeaderMap::new();
        headers.insert(header::AUTHORIZATION, HeaderValue::from_static("Bearer x"));
        headers.insert(header::COOKIE, HeaderValue::from_static("a=b"));
        headers.insert("mcp-method", HeaderValue::from_static("tools/list"));
        let mut request = host::request(headers, "{}".into(), Signer::ephemeral(), Box::new(Echo));
        assert!(request.headers().get(header::AUTHORIZATION).is_none());
        assert!(request.headers().get(header::COOKIE).is_none());
        assert_eq!(request.headers()["mcp-method"], "tools/list");
        let mut session = request.session().unwrap();
        assert_eq!(session.principal().base(), "local");
        assert!(!session.principal().writes());
        assert_eq!(
            session.principal().fingerprint(),
            fingerprint(Some("local.agt_1_2"))
        );
        let answer = session.call("catalog.list", json!({"type": "x"})).unwrap();
        assert_eq!(answer["result"]["method"], "catalog.list");
        let again = request.session().unwrap_err();
        assert_eq!(again.status, StatusCode::INTERNAL_SERVER_ERROR);
    }

    #[test]
    fn the_fingerprint_of_a_caller() {
        let a = fingerprint(Some("local.agt_1_2"));
        assert_eq!(a, fingerprint(Some(" local.agt_1_2 ")));
        assert_ne!(a, fingerprint(Some("local.agt_1_3")));
        assert_ne!(a, fingerprint(None));
        assert_eq!(fingerprint(None), fingerprint(Some("  ")));
        assert_eq!(a.len(), 32);
        // This is not the SHA-256 that the database stores for the token.
        assert!(!hex::encode(Sha256::digest(b"local.agt_1_2")).starts_with(&a));
    }

    #[test]
    fn a_name_is_a_route_of_its_own() {
        for good in ["mcp", "a", "hook-1", "x2"] {
            assert_eq!(
                Mount::new(good, &[Credential::AgentToken]).name_problem(),
                None,
                "{good}"
            );
        }
        for bad in ["", "MCP", "1x", "-x", "a/b", "a.b", "мсп", &"a".repeat(33)] {
            let name: &'static str = Box::leak(bad.to_string().into_boxed_str());
            assert!(
                Mount::new(name, &[Credential::AgentToken])
                    .name_problem()
                    .is_some(),
                "{bad}"
            );
        }
    }

    /// The pure part: a delegation's fingerprint is computed from the database, the session, the
    /// level and the label (each one changes it) and never equals a token's, whatever the token
    /// text; the principal of a delegation carries it.
    #[test]
    fn the_fingerprint_of_a_delegation() {
        let s = "0193a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a5b";
        let a = fingerprint_of_delegation("local", s, Access::Read, "helper");
        assert_eq!(a.len(), 32);
        assert_eq!(
            a,
            fingerprint_of_delegation("local", s, Access::Read, "helper")
        );
        for other in [
            fingerprint_of_delegation("other", s, Access::Read, "helper"),
            fingerprint_of_delegation(
                "local",
                "0193a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a5c",
                Access::Read,
                "helper",
            ),
            fingerprint_of_delegation("local", s, Access::Write, "helper"),
            fingerprint_of_delegation("local", s, Access::Read, "other"),
        ] {
            assert_ne!(a, other);
        }
        // The parts are separated: moving a character from one to the next changes it.
        assert_ne!(
            fingerprint_of_delegation("ab", "c", Access::Read, "x"),
            fingerprint_of_delegation("a", "bc", Access::Read, "x")
        );
        // It is not a token's fingerprint, not even for a text that spells the same parts.
        for token in [
            format!("local.{s}.READ.helper"),
            format!("delegation\0local\0{s}\0READ\0helper"),
            "local.agd_v2~k~p~t".to_string(),
        ] {
            assert_ne!(a, fingerprint(Some(&token)));
        }
        assert_ne!(a, fingerprint(None));
        let p = host::delegated_principal("local", Access::Read, s, "helper");
        assert_eq!(p.base(), "local");
        assert!(!p.writes());
        assert_eq!(p.fingerprint(), a);
    }

    #[test]
    fn an_answer_keeps_the_code_of_its_error_for_the_log() {
        let r = Response::json(
            StatusCode::BAD_REQUEST,
            &json!({"jsonrpc": "2.0", "error": {"code": -32700, "message": "x"}}),
        );
        assert_eq!(r.code(), Some(-32700));
        assert_eq!(r.headers()[header::CONTENT_TYPE], "application/json");
        assert_eq!(
            Response::json(StatusCode::OK, &json!({"result": {}})).code(),
            None
        );
        let r = Response::empty(StatusCode::ACCEPTED)
            .with_header(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
        let (status, headers, body) = r.into_parts();
        assert_eq!(status, StatusCode::ACCEPTED);
        assert_eq!(headers[header::WWW_AUTHENTICATE], "Bearer");
        assert!(body.is_empty());
    }
}
