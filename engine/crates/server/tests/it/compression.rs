//! Response compression (the server's `crate::compress` and `crate::web`). `/rpc` compresses with
//! gzip or brotli according to `Accept-Encoding`, but never the response of a method with a secret,
//! nor a short one. A request without `Accept-Encoding` gets the response as is, and a compressed
//! request is not decompressed. The web client from `--web-dir` is served through the router with
//! `ETag`, `304` and its variants. Channel responses are tested by the build that mounts the
//! channel.

use std::io::{Read as _, Write as _};

use crate::build_app;
use axum::body::Body;
use axum::http::{HeaderMap, Request, StatusCode};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use server::compress::{MIN_BYTES, Policy};
use server::{AppState, WebSource, router};
use tower::ServiceExt;

fn state() -> AppState {
    let app = build_app(Some(":memory:")).expect("app");
    let conn = app.open_in_memory().expect("db");
    crate::app_client::with_admin(AppState::new(app, conn))
}

/// A request through the router: `(status, headers, body as it came)`.
async fn send(
    state: &AppState,
    method: &str,
    uri: &str,
    headers: &[(&str, &str)],
    body: Body,
) -> (StatusCode, HeaderMap, Vec<u8>) {
    let mut request = Request::builder().method(method).uri(uri);
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let resp = router(state.clone())
        .oneshot(request.body(body).unwrap())
        .await
        .unwrap();
    let status = resp.status();
    let headers = resp.headers().clone();
    let bytes = resp
        .into_body()
        .collect()
        .await
        .unwrap()
        .to_bytes()
        .to_vec();
    (status, headers, bytes)
}

/// `POST /rpc` of `message` with `headers` besides `Content-Type`.
async fn rpc(
    state: &AppState,
    message: &Value,
    headers: &[(&str, &str)],
) -> (StatusCode, HeaderMap, Vec<u8>) {
    let mut all = vec![("content-type", "application/json")];
    all.extend_from_slice(headers);
    send(state, "POST", "/rpc", &all, Body::from(message.to_string())).await
}

/// The body decoded by its `Content-Encoding`.
fn decoded(headers: &HeaderMap, bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    match headers.get("content-encoding").map(|v| v.to_str().unwrap()) {
        None => out.extend_from_slice(bytes),
        Some("gzip") => {
            flate2::read::GzDecoder::new(bytes)
                .read_to_end(&mut out)
                .unwrap();
        }
        Some("br") => {
            brotli::Decompressor::new(bytes, 4096)
                .read_to_end(&mut out)
                .unwrap();
        }
        Some(other) => panic!("unexpected coding {other}"),
    }
    out
}

fn header<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name).map(|v| v.to_str().unwrap())
}

fn varies(headers: &HeaderMap) -> bool {
    headers.get_all("vary").iter().any(|v| {
        v.to_str()
            .unwrap()
            .to_ascii_lowercase()
            .contains("accept-encoding")
    })
}

fn request(method: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": 1, "method": method})
}

/// `auth.login` with a made-up wrong password: a method with a secret param (its answer is an
/// error, and the rule is the method's).
fn wrong_login(id: u64) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "method": "auth.login",
           "params": {"baseId": "local", "userId": "0190a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a5b", "password": "вигаданий-хибний-пароль"}})
}

/// Every response goes out uncompressed until the secrets rule has been read (in the background,
/// started by the first request). This sends `rpc.discover` with gzip until the response comes back
/// compressed.
async fn warm(state: &AppState) {
    let started = std::time::Instant::now();
    loop {
        let (_, headers, _) = rpc(
            state,
            &request("rpc.discover"),
            &[("accept-encoding", "gzip")],
        )
        .await;
        if header(&headers, "content-encoding").is_some() {
            return;
        }
        assert!(
            started.elapsed() < std::time::Duration::from_secs(120),
            "the rule was not read"
        );
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
}

/// A server's first response goes out uncompressed (the rule is not read yet) and does not wait for
/// the rule. Later responses, once the rule is read, are compressed. A method with a secret is not
/// compressed in either state.
#[tokio::test]
async fn the_first_answers_go_uncompressed_until_the_rule_is_read() {
    let s = state();
    let gzip = [("accept-encoding", "gzip")];
    let secret = json!([request("rpc.discover"), wrong_login(2)]);
    let started = std::time::Instant::now();
    let (status, headers, body) = rpc(&s, &request("rpc.discover"), &gzip).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(header(&headers, "content-encoding"), None);
    assert!(varies(&headers));
    assert!(body.len() > MIN_BYTES);
    let (_, headers, _) = rpc(&s, &secret, &gzip).await;
    assert_eq!(header(&headers, "content-encoding"), None);
    eprintln!("the first two answers: {:?}", started.elapsed());
    warm(&s).await;
    let (_, headers, _) = rpc(&s, &request("rpc.discover"), &gzip).await;
    assert_eq!(header(&headers, "content-encoding"), Some("gzip"));
    let (_, headers, _) = rpc(&s, &secret, &gzip).await;
    assert_eq!(header(&headers, "content-encoding"), None);
}

#[tokio::test]
async fn an_answer_without_accept_encoding_is_not_compressed() {
    let s = state();
    warm(&s).await;
    let (status, headers, body) = rpc(&s, &request("rpc.discover"), &[]).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(header(&headers, "content-encoding"), None);
    assert!(varies(&headers), "{headers:?}");
    let v: Value = serde_json::from_slice(&body).unwrap();
    assert!(v["result"]["methods"].is_array());
    // `identity` alone, or every coding refused, gives the same plain response.
    for refused in ["identity", "br;q=0, gzip;q=0", "*;q=0", "deflate, zstd"] {
        let (_, headers, again) = rpc(
            &s,
            &request("rpc.discover"),
            &[("accept-encoding", refused)],
        )
        .await;
        assert_eq!(header(&headers, "content-encoding"), None, "{refused}");
        assert_eq!(again, body, "{refused}");
    }
}

#[tokio::test]
async fn a_long_answer_is_compressed_for_its_accept_encoding() {
    let s = state();
    warm(&s).await;
    let (_, _, plain) = rpc(&s, &request("rpc.discover"), &[]).await;
    // A browser over plain HTTP and `dart:io` ask for gzip; over HTTPS a browser asks for brotli
    // too.
    for (asked, coding) in [
        ("gzip", "gzip"),
        ("gzip, deflate", "gzip"),
        ("gzip, deflate, br, zstd", "br"),
        ("br;q=0.5, gzip", "gzip"),
        ("*", "br"),
    ] {
        let (status, headers, body) =
            rpc(&s, &request("rpc.discover"), &[("accept-encoding", asked)]).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            header(&headers, "content-encoding"),
            Some(coding),
            "{asked}"
        );
        assert_eq!(header(&headers, "content-type"), Some("application/json"));
        assert_eq!(
            header(&headers, "content-length"),
            Some(body.len().to_string().as_str()),
            "{asked}"
        );
        assert!(varies(&headers), "{asked}: {headers:?}");
        // No cache is told to keep the response: a response to POST never carried such a header.
        assert_eq!(header(&headers, "cache-control"), None);
        assert!(
            body.len() * 4 < plain.len(),
            "{asked}: {} of {}",
            body.len(),
            plain.len()
        );
        assert_eq!(decoded(&headers, &body), plain, "{asked}");
    }
}

#[tokio::test]
async fn a_short_answer_is_not_compressed() {
    let s = state();
    warm(&s).await;
    let (status, headers, body) = rpc(
        &s,
        &request("no.such.method"),
        &[("accept-encoding", "gzip, br")],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.len() < MIN_BYTES, "{}", body.len());
    assert_eq!(header(&headers, "content-encoding"), None);
    assert!(varies(&headers));
    let v: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(v["error"]["code"], -32601);
}

#[tokio::test]
async fn an_answer_with_a_secret_is_not_compressed_also_in_a_batch() {
    let s = state();
    warm(&s).await;
    let gzip = [("accept-encoding", "gzip, deflate, br")];
    // A batch of long responses is compressed.
    let long =
        json!([request("rpc.discover"), {"jsonrpc": "2.0", "id": 2, "method": "meta.sections"}]);
    let (_, headers, _) = rpc(&s, &long, &gzip).await;
    assert_eq!(header(&headers, "content-encoding"), Some("br"));
    // One method whose description declares a secret keeps the whole batch from being compressed.
    // The secret is a param (with a wrong password the answer is an error, but the rule belongs to
    // the method) or a result marked `x-secret`; the call stands first, last or after a broken
    // element.
    let broken = json!(5);
    let token_issue =
        json!({"jsonrpc": "2.0", "id": 3, "method": "user.agentToken.create", "params": {}});
    let escaped = serde_json::from_str::<Value>(
        r#"{"jsonrpc":"2.0","id":4,"method":"auth.login","params":{"baseId":"local","userId":"x","password":"вигаданий"}}"#,
    )
    .unwrap();
    for batch in [
        json!([request("rpc.discover"), wrong_login(3)]),
        json!([wrong_login(3), request("rpc.discover")]),
        json!([request("rpc.discover"), broken, wrong_login(3)]),
        json!([broken, wrong_login(3), request("rpc.discover")]),
        json!([request("rpc.discover"), token_issue]),
        json!([request("rpc.discover"), escaped]),
    ] {
        let (status, headers, body) = rpc(&s, &batch, &gzip).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(header(&headers, "content-encoding"), None, "{batch}");
        assert!(varies(&headers));
        assert!(body.len() > MIN_BYTES);
    }
    // A method whose response carries no secret does not stop compression, even with a field named
    // like a secret: `passwordSet` of `auth.status.get`.
    let (_, headers, _) = rpc(
        &s,
        &json!([request("rpc.discover"), {"jsonrpc": "2.0", "id": 2, "method": "auth.status.get"}]),
        &gzip,
    )
    .await;
    assert_eq!(header(&headers, "content-encoding"), Some("br"));
    // With the key `method` given twice, the method the envelope ran decides: the second one, since
    // serde_json keeps the last, and the response is that method's.
    for (twice, ran_secret) in [
        (
            r#"{"jsonrpc":"2.0","id":1,"method":"rpc.discover","method":"auth.login","params":{"baseId":"local","userId":"x","password":"вигаданий"}}"#,
            true,
        ),
        (
            r#"{"jsonrpc":"2.0","id":1,"method":"auth.login","method":"rpc.discover","params":{}}"#,
            false,
        ),
    ] {
        let (_, headers, body) = send(
            &s,
            "POST",
            "/rpc",
            &[("content-type", "application/json"), gzip[0]],
            Body::from(twice),
        )
        .await;
        let v: Value = serde_json::from_slice(&decoded(&headers, &body)).unwrap();
        assert_eq!(v["result"]["openrpc"].is_string(), !ran_secret, "{twice}");
        assert_eq!(
            header(&headers, "content-encoding").is_none(),
            ran_secret,
            "{twice}"
        );
    }
}

/// The rule goes by what the method descriptions declare, not by field names: a result marked
/// `x-secret` (the schema of an `engine::usecase::Secret`) or a secret param (`SECRET_PARAMS`,
/// `serverPassword`). Long metadata responses, and responses with flags named like a secret
/// (`passwordSet`, `hasPassword`, `tokenHint`, `access.token` of `api.overview`), are compressed.
#[tokio::test]
async fn the_rule_reads_the_declared_secrets() {
    let s = state();
    let policy = Policy::of(s.app());
    let secret: Vec<&str> = policy.secret_methods().collect();
    for m in [
        // Results with a session token or a stored or delegated agent token.
        "auth.login",
        "auth.name.login",
        "auth.firstUser.create",
        "auth.password.set",
        "infobase.create",
        "user.agentToken.create",
        "session.agentToken.create",
        // A password or a token in the params.
        "user.setPassword",
        "user.create",
        "server.adminPassword.set",
        "bug.token.set",
        "bug.token.check",
        // `serverPassword`
        "infobase.delete",
        "infobase.listAll",
        "server.journal.list",
    ] {
        assert!(secret.contains(&m), "{m}: {secret:?}");
    }
    for m in [
        "rpc.discover",
        "meta.documentTypes",
        "meta.catalogTypes",
        "meta.sections",
        "api.overview",
        "api.module",
        "api.method",
        "catalog.list",
        "doc.list",
        "auth.status.get",
        "user.list",
        "user.agentToken.list",
        "bug.token.get",
        "session.list",
    ] {
        assert!(!secret.contains(&m), "{m}");
    }
}

/// A result field named like a secret must be marked, or explained here. This is the second layer
/// of the rule: a token with a different name is found by the lock on credentials
/// ([`every_credential_in_an_answer_is_marked`]), and one named like a secret but not wrapped fails
/// here instead of silently passing compression. Each entry says why it holds no secret.
const NOT_SECRETS: &[(&str, &str, &str)] = &[
    (
        "api.overview",
        "CallerAccess/properties/token",
        "the level of the agent token of the caller (READ / WRITE), not the token",
    ),
    (
        "user.agentToken.create",
        "tokenHint",
        "the last four characters of the secret of a token, shown to tell tokens apart",
    ),
    (
        "user.agentToken.list",
        "tokenHint",
        "the last four characters of the secret of a token, shown to tell tokens apart",
    ),
    (
        "user.agentToken.revoke",
        "tokenHint",
        "the last four characters of the secret of a token, shown to tell tokens apart",
    ),
];

/// A param named like a secret that is not one (none today): `(method, path, why)`.
const NOT_SECRET_PARAMS: &[(&str, &str, &str)] = &[];

/// Methods with an untyped result, reviewed by a person: the rule sees none of their fields, only
/// the mark of a value serialized into the response. None today; a new untyped result fails the
/// lock until it is reviewed and listed with why it carries no secret.
const UNTYPED_RESULTS: &[(&str, &str)] = &[];

/// The lock of the second layer, over every server and engine method. A text field of a result
/// named like a secret (`compress::SECRET_NAMES`) is marked `x-secret` or is in [`NOT_SECRETS`]. A
/// param named like that is declared (`SECRET_PARAMS`, `serverPassword`) or is in
/// [`NOT_SECRET_PARAMS`]. A declared param is a field of the input (no misspelled path). Every
/// result is typed or in [`UNTYPED_RESULTS`], and every exception is still needed.
#[test]
fn a_field_named_like_a_secret_is_marked_or_explained() {
    let app = build_app(Some(":memory:")).expect("app");
    // The results of the published document, its `$ref`s inlined: a command of a form (`*.fill`)
    // describes its result there (the document of its type), not in its use case.
    let document = engine::platform::api::openrpc::document(&app);
    let doc = &document.openrpc;
    let components = &doc["components"]["schemas"];
    fn inlined(v: &Value, components: &Value, seen: &mut Vec<String>) -> Value {
        match v {
            Value::Object(map) => {
                if let Some(name) = map
                    .get("$ref")
                    .and_then(Value::as_str)
                    .and_then(|r| r.strip_prefix("#/components/schemas/"))
                {
                    if seen.iter().any(|s| s == name) {
                        return Value::Null;
                    }
                    seen.push(name.to_string());
                    let out = inlined(&components[name], components, seen);
                    seen.pop();
                    return out;
                }
                Value::Object(
                    map.iter()
                        .map(|(k, x)| (k.clone(), inlined(x, components, seen)))
                        .collect(),
                )
            }
            Value::Array(items) => {
                Value::Array(items.iter().map(|x| inlined(x, components, seen)).collect())
            }
            other => other.clone(),
        }
    }
    let published: std::collections::BTreeMap<String, Value> = doc["methods"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|m| !m["result"]["schema"].is_null())
        .map(|m| {
            (
                m["name"].as_str().unwrap().to_string(),
                inlined(&m["result"]["schema"], components, &mut Vec::new()),
            )
        })
        .collect();
    let mut unmarked = Vec::new();
    let mut undeclared = Vec::new();
    let mut misspelled = Vec::new();
    let mut untyped = Vec::new();
    let mut used = std::collections::BTreeSet::new();
    for m in server::compress::described(&app) {
        match m.result.or_else(|| published.get(m.name)) {
            Some(result) => {
                for path in server::compress::unmarked_secret_fields(result) {
                    match NOT_SECRETS.iter().find(|(name, field, _)| {
                        *name == m.name && (path == *field || path.ends_with(&format!("/{field}")))
                    }) {
                        Some(e) => {
                            used.insert((e.0, e.1));
                        }
                        None => unmarked.push(format!("{} {path}", m.name)),
                    }
                }
            }
            None if UNTYPED_RESULTS.iter().any(|(n, _)| *n == m.name) => {}
            None => untyped.push(m.name.to_string()),
        }
        let params = server::compress::secret_named_params(m.input);
        for path in &params {
            if m.secret_params.contains(&path.as_str()) {
                continue;
            }
            match NOT_SECRET_PARAMS
                .iter()
                .find(|(name, p, _)| *name == m.name && p == path)
            {
                Some(e) => {
                    used.insert((e.0, e.1));
                }
                None => undeclared.push(format!("{} {path}", m.name)),
            }
        }
        for declared in &m.secret_params {
            // `serverPassword` is taken by the dispatcher before the input of the use case
            if *declared != "serverPassword" && !params.iter().any(|p| p == declared) {
                misspelled.push(format!("{} {declared}", m.name));
            }
        }
    }
    assert!(
        unmarked.is_empty(),
        "a text field of a result named like a secret, neither `engine::usecase::Secret` nor in NOT_SECRETS: {unmarked:?}"
    );
    assert!(
        undeclared.is_empty(),
        "a param named like a secret, neither in SECRET_PARAMS nor in NOT_SECRET_PARAMS: {undeclared:?}"
    );
    assert!(
        misspelled.is_empty(),
        "SECRET_PARAMS names a param the input has not (or not named like a secret): {misspelled:?}"
    );
    assert!(
        untyped.is_empty(),
        "untyped results nobody read: {untyped:?}"
    );
    let stale: Vec<_> = NOT_SECRETS
        .iter()
        .map(|e| (e.0, e.1))
        .chain(NOT_SECRET_PARAMS.iter().map(|e| (e.0, e.1)))
        .filter(|e| !used.contains(e))
        .collect();
    assert!(stale.is_empty(), "exceptions no longer needed: {stale:?}");
}

/// An engine method that returns a secret never keeps its response for a repeat of the same
/// `requestId` (`ReplayPolicy::Refuse`): a stored response is the only way a secret reaches a
/// response without being serialized here. (The rule still recognizes the method by its
/// `x-secret`.)
#[test]
fn a_method_that_returns_a_secret_keeps_no_answer_for_a_repeat() {
    let app = build_app(Some(":memory:")).expect("app");
    let stored: Vec<&str> = engine::usecase::methods(&app)
        .filter(|m| {
            m.info()
                .result
                .as_ref()
                .is_some_and(engine::usecase::schema_has_secret)
        })
        .filter(|m| !matches!(m.ext().replay, engine::usecase::ReplayPolicy::Refuse(_)))
        .map(|m| m.name())
        .collect();
    assert!(stored.is_empty(), "a secret kept for a repeat: {stored:?}");
}

/// A probe of the second layer: a new text field `bearer` (or any name on the list) without the
/// wrapper is found. The same field as `engine::usecase::Secret` is not, and neither is a flag.
#[test]
fn a_new_secret_field_without_the_wrapper_is_found() {
    #[derive(serde::Serialize, schemars::JsonSchema)]
    struct Issued {
        bearer: String,
        credential: Option<String>,
        label: String,
    }
    #[derive(serde::Serialize, schemars::JsonSchema)]
    struct Wrapped {
        bearer: engine::usecase::Secret<String>,
        credential: Option<engine::usecase::Secret<String>>,
        has_bearer: bool,
    }
    let plain = engine::usecase::result_schema_of::<Issued>().unwrap();
    assert_eq!(
        server::compress::unmarked_secret_fields(&plain),
        ["/properties/bearer", "/properties/credential"]
    );
    let wrapped = engine::usecase::result_schema_of::<Wrapped>().unwrap();
    assert!(server::compress::unmarked_secret_fields(&wrapped).is_empty());
    assert!(engine::usecase::schema_has_secret(&wrapped));
}

/// A request body is never decompressed: a gzip body with `Content-Encoding: gzip` is read as the
/// bytes that arrived. They are not JSON, so it is rejected just like the same bytes without the
/// header, and its size limit counts those bytes (`crate::body`).
#[tokio::test]
async fn a_compressed_request_is_not_decompressed() {
    let s = state();
    warm(&s).await;
    let message = request("system.info.get").to_string();
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    gz.write_all(message.as_bytes()).unwrap();
    let gz = gz.finish().unwrap();
    let json = ("content-type", "application/json");
    let (status, headers, with) = send(
        &s,
        "POST",
        "/rpc",
        &[
            json,
            ("content-encoding", "gzip"),
            ("accept-encoding", "gzip"),
        ],
        Body::from(gz.clone()),
    )
    .await;
    let (status_without, _, without) = send(
        &s,
        "POST",
        "/rpc",
        &[json, ("accept-encoding", "gzip")],
        Body::from(gz.clone()),
    )
    .await;
    assert_eq!(status, status_without);
    assert_eq!(with, without);
    assert_eq!(header(&headers, "content-encoding"), None);
    let v: Value = serde_json::from_slice(&with).unwrap();
    assert_eq!(v["error"]["code"], -32700, "{v}");
    // The request as it is: the answer.
    let (_, _, plain) = send(&s, "POST", "/rpc", &[json], Body::from(message)).await;
    let v: Value = serde_json::from_slice(&plain).unwrap();
    assert!(v["result"].is_object(), "{v}");
}

/// The web client of `--web-dir` through the router: `ETag`, `304` without a body, the variant
/// for `Accept-Encoding`, `Vary`, `HEAD`, `Range` answered whole.
#[tokio::test]
async fn the_web_client_of_a_directory_is_compressed_and_revalidated() {
    let web = tempfile::tempdir().unwrap();
    let big = format!(
        "<!doctype html><title>Облік</title>{}",
        "<p>Облік — рядок</p>\n".repeat(400)
    );
    std::fs::write(web.path().join("index.html"), &big).unwrap();
    let s = state().with_web_source(WebSource::Dir(web.path().to_path_buf()));
    let get = |headers: Vec<(&'static str, String)>, method: &'static str| {
        let s = s.clone();
        async move {
            let h: Vec<(&str, &str)> = headers.iter().map(|(n, v)| (*n, v.as_str())).collect();
            send(&s, method, "/", &h, Body::empty()).await
        }
    };
    let (status, headers, body) = get(vec![], "GET").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, big.as_bytes());
    assert_eq!(header(&headers, "cache-control"), Some("no-cache"));
    assert_eq!(header(&headers, "content-encoding"), None);
    assert!(varies(&headers));
    let etag = header(&headers, "etag").unwrap().to_string();
    let (status, headers, body) = get(vec![("if-none-match", etag.clone())], "GET").await;
    assert_eq!(status, StatusCode::NOT_MODIFIED);
    assert!(body.is_empty());
    assert_eq!(header(&headers, "etag"), Some(etag.as_str()));
    // Gzip is done on the fly (the folder has no prebuilt copies) and gets its own tag.
    let accept = ("accept-encoding", "gzip".to_string());
    let (status, headers, body) = get(vec![accept.clone()], "GET").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(header(&headers, "content-encoding"), Some("gzip"));
    assert_eq!(decoded(&headers, &body), big.as_bytes());
    let gz_tag = header(&headers, "etag").unwrap().to_string();
    assert_ne!(gz_tag, etag);
    let (status, _, _) = get(
        vec![accept.clone(), ("if-none-match", gz_tag.clone())],
        "GET",
    )
    .await;
    assert_eq!(status, StatusCode::NOT_MODIFIED);
    // HEAD: the headers of GET, no body
    let (status, h, body) = get(vec![accept.clone()], "HEAD").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.is_empty());
    assert_eq!(header(&h, "content-encoding"), Some("gzip"));
    assert_eq!(header(&h, "etag"), Some(gz_tag.as_str()));
    // A part is never served: the whole variant with 200.
    let (status, h, body) = get(vec![accept, ("range", "bytes=0-9".to_string())], "GET").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(header(&h, "accept-ranges"), None);
    assert_eq!(decoded(&h, &body), big.as_bytes());
}
