//! Mounting a channel (`server::channels`), tested with a fake channel: what never reaches the
//! channel (a foreign `Origin`, a body that is not JSON, no agent token, a login token, another
//! HTTP method); what the channel receives (the headers without the credentials, a session in the
//! form of the token with its database and access, the signer under the channel's name); that the
//! token is checked again on every call of the session; and which names a channel may not take.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use crate::build_app;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use channel::{Channel, Credential, Mount, Response, Sealed, Signer, Ttl};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use server::channels::{MountError, Mounted};
use server::secrets::{KeySource, ServerKeys, SigningKey};
use server::{AppState, Caller, router};
use tower::ServiceExt;

/// What the fake channel saw and does.
#[derive(Default)]
struct Seen {
    /// How many requests reached `handle`.
    handled: AtomicUsize,
    /// The header names of the last request.
    headers: Mutex<Vec<String>>,
    /// Run between the two calls of the session.
    between: Mutex<Option<Box<dyn Fn() + Send>>>,
}

/// A channel at `/{name}`: opens the session, calls `auth.status.get` and `catalog.list` and
/// answers what it got, with a state its signer sealed.
struct Fake {
    name: &'static str,
    seen: Arc<Seen>,
}

impl Channel for Fake {
    fn mount(&self) -> Mount {
        Mount::new(self.name, &[Credential::AgentToken]).headers(&["x-fake-header"])
    }

    fn handle(&self, mut request: channel::Request) -> Response {
        self.seen.handled.fetch_add(1, Ordering::SeqCst);
        *self.seen.headers.lock().unwrap() = request
            .headers()
            .keys()
            .map(|k| k.as_str().to_string())
            .collect();
        let state = request.signer().seal(&self.name, Ttl::MAX);
        let mut session = match request.session() {
            Ok(s) => s,
            Err(denied) => {
                return Response::json(denied.status, &json!({"error": denied.error}));
            }
        };
        let first = session.call("auth.status.get", json!({}));
        if let Some(between) = self.seen.between.lock().unwrap().as_ref() {
            between();
        }
        let second = session.call("catalog.list", json!({"type": "counterparty"}));
        let p = session.principal();
        Response::json(
            StatusCode::OK,
            &json!({
                "base": p.base(), "writes": p.writes(), "fingerprint": p.fingerprint(),
                "first": first.unwrap(), "second": second.unwrap(), "state": state,
            }),
        )
    }
}

fn keys() -> ServerKeys {
    ServerKeys::new(vec![SigningKey::for_tests([3; 32])], KeySource::Process)
}

/// `ledgerd serve` with the fake channel at `/fake`.
fn serve_with_fake() -> (AppState, Arc<Seen>) {
    let app = build_app(Some(":memory:")).expect("app");
    let conn = app.open_in_memory().expect("db");
    let seen = Arc::new(Seen::default());
    let fake = Fake {
        name: "fake",
        seen: seen.clone(),
    };
    let state = crate::app_client::with_admin(AppState::new(app, conn))
        .with_signing_keys(keys())
        .with_channels(vec![Arc::new(fake)])
        .expect("mounted");
    (state, seen)
}

async fn call(state: &AppState, token: Option<&str>, method: &str, params: Value) -> Value {
    let body = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
    let caller = Caller {
        token: token.map(str::to_string),
        ..Caller::local()
    };
    let out = state.dispatch_as(body.to_string(), caller).await.response;
    let out = out.expect("a response");
    assert!(out.get("error").is_none(), "{out:#}");
    out["result"].clone()
}

/// The login token of «Анна Коваль» and agent tokens `READ`, `WRITE` she issued to herself.
async fn tokens(s: &AppState) -> (String, String, String) {
    let anna = call(
        s,
        None,
        "user.create",
        json!({"name": "Анна Коваль", "password": crate::app_client::PASSWORD, "roles": ["administrator"]}),
    )
    .await;
    let login = call(
        s,
        None,
        "auth.login",
        json!({"baseId": "local", "userId": anna["id"], "password": crate::app_client::PASSWORD}),
    )
    .await["token"]
        .as_str()
        .unwrap()
        .to_string();
    let issue = |access: &'static str| {
        let login = login.clone();
        async move {
            call(
                s,
                Some(&login),
                "user.agentToken.create",
                json!({"access": access}),
            )
            .await["token"]
                .as_str()
                .unwrap()
                .to_string()
        }
    };
    let read = issue("READ").await;
    let write = issue("WRITE").await;
    (login, read, write)
}

struct Reply {
    status: StatusCode,
    headers: axum::http::HeaderMap,
    body: Option<Value>,
}

async fn send(state: &AppState, method: &str, path: &str, headers: &[(&str, &str)]) -> Reply {
    let mut request = Request::builder().method(method).uri(path);
    if !headers
        .iter()
        .any(|(n, _)| n.eq_ignore_ascii_case("content-type"))
    {
        request = request.header("content-type", "application/json");
    }
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let resp = router(state.clone())
        .oneshot(request.body(Body::from("{}")).unwrap())
        .await
        .unwrap();
    let (status, headers) = (resp.status(), resp.headers().clone());
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    Reply {
        status,
        headers,
        body: serde_json::from_slice(&bytes).ok(),
    }
}

#[tokio::test]
async fn what_fails_the_checks_of_the_server_never_reaches_the_channel() {
    let (s, seen) = serve_with_fake();
    let (login, read, _) = tokens(&s).await;
    let bearer = format!("Bearer {read}");
    // A page of a foreign site, also with a valid token: 403 before the token is read.
    let r = send(
        &s,
        "POST",
        "/fake",
        &[
            ("authorization", &bearer),
            ("origin", "https://evil.example"),
        ],
    )
    .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    let body = r.body.unwrap();
    assert_eq!(body["error"]["code"], -32600, "{body}");
    assert!(body.get("id").is_none(), "{body}");
    // A body that is not declared JSON.
    let r = send(
        &s,
        "POST",
        "/fake",
        &[("authorization", &bearer), ("content-type", "text/plain")],
    )
    .await;
    assert_eq!(r.status, StatusCode::UNSUPPORTED_MEDIA_TYPE);
    // No token, junk, or the login token of a user gets 401 with the reason and `WWW-Authenticate`.
    let login_bearer = format!("Bearer {login}");
    for headers in [
        vec![],
        vec![("authorization", "Bearer secret")],
        vec![("authorization", "Basic bG9jYWw=")],
        vec![("authorization", login_bearer.as_str())],
    ] {
        let r = send(&s, "POST", "/fake", &headers).await;
        assert_eq!(r.status, StatusCode::UNAUTHORIZED, "{headers:?}");
        let body = r.body.unwrap();
        assert_eq!(body["error"]["code"], 1007, "{body}");
        assert_eq!(body["error"]["data"]["kind"], "NOT_LOGGED_IN", "{body}");
        assert!(
            body["error"]["message"]
                .as_str()
                .unwrap()
                .starts_with("Адреса /fake приймає лише виклики з токеном агента"),
            "{body}"
        );
        assert!(
            r.headers["www-authenticate"]
                .to_str()
                .unwrap()
                .starts_with("Bearer")
        );
    }
    // A method the mount does not name.
    for method in ["GET", "DELETE", "PUT"] {
        let r = send(&s, method, "/fake", &[("authorization", &bearer)]).await;
        assert_eq!(r.status, StatusCode::METHOD_NOT_ALLOWED, "{method}");
    }
    assert_eq!(seen.handled.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn the_channel_calls_the_api_as_the_token_of_its_request() {
    let (s, seen) = serve_with_fake();
    let (_, read, write) = tokens(&s).await;
    for (token, writes) in [(&read, false), (&write, true)] {
        let bearer = format!("Bearer {token}");
        let r = send(
            &s,
            "POST",
            "/fake",
            &[
                ("authorization", &bearer),
                ("cookie", "session=1"),
                ("x-fake-header", "1"),
            ],
        )
        .await;
        assert_eq!(r.status, StatusCode::OK, "{:?}", r.body);
        let body = r.body.unwrap();
        assert_eq!(body["base"], "local");
        assert_eq!(body["writes"], writes);
        assert_eq!(body["fingerprint"], channel::fingerprint(Some(token)));
        // The API answered as that agent token.
        let status = &body["first"]["result"];
        assert_eq!(
            status["agent"]["access"],
            if writes { "WRITE" } else { "READ" },
            "{body}"
        );
        // The channel never sees the credentials.
        let names = seen.headers.lock().unwrap().clone();
        assert!(names.contains(&"x-fake-header".to_string()), "{names:?}");
        assert!(!names.contains(&"authorization".to_string()), "{names:?}");
        assert!(!names.contains(&"cookie".to_string()), "{names:?}");
        // The signer of the channel is the one derived from the server keys under the channel's
        // name, not a server key itself nor the signer of another channel.
        let state = body["state"].as_str().unwrap();
        let ours = Signer::derive([("test", &[3; 32])], "fake");
        let opened: Sealed<String> = ours.open(state).unwrap();
        assert_eq!(opened.value, "fake");
        let other = Signer::derive([("test", &[3; 32])], "mcp");
        assert!(other.open::<String>(state).is_err());
    }
    assert_eq!(seen.handled.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn a_token_is_checked_again_on_every_call_of_the_session() {
    let (s, seen) = serve_with_fake();
    let (_, read, _) = tokens(&s).await;
    let listed = call(&s, None, "user.agentToken.list", json!({})).await;
    let id = listed["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["access"] == "READ")
        .unwrap()["id"]
        .clone();
    // The user revokes the token while the request is running, between its two calls.
    let revoker = s.clone();
    *seen.between.lock().unwrap() = Some(Box::new(move || {
        let body = json!({"jsonrpc": "2.0", "id": 1, "method": "user.agentToken.revoke",
                          "params": {"id": id}});
        let out = revoker.dispatch_blocking(&body.to_string(), &Caller::local());
        assert!(
            out.response.as_ref().unwrap().get("error").is_none(),
            "{:?}",
            out.response
        );
    }));
    let bearer = format!("Bearer {read}");
    let r = send(&s, "POST", "/fake", &[("authorization", &bearer)]).await;
    let body = r.body.unwrap();
    assert!(body["first"].get("result").is_some(), "{body}");
    assert_eq!(body["second"]["error"]["code"], 1007, "{body}");
    // The next request no longer opens a session: 401 with the API's reason.
    *seen.between.lock().unwrap() = None;
    let r = send(&s, "POST", "/fake", &[("authorization", &bearer)]).await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);
    assert_eq!(r.body.unwrap()["error"]["code"], 1007);
    // A well-formed token that the database never issued: the channel runs, but its session does
    // not open.
    let unknown = format!("Bearer local.agt_{}_{}", "0".repeat(32), "0".repeat(64));
    let r = send(&s, "POST", "/fake", &[("authorization", &unknown)]).await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);
    let body = r.body.unwrap();
    assert!(
        body["error"]["message"]
            .as_str()
            .unwrap()
            .contains("недійсний"),
        "{body}"
    );
    assert_eq!(seen.handled.load(Ordering::SeqCst), 3);
}

#[tokio::test]
async fn a_page_of_an_allowed_origin_may_send_the_headers_of_a_channel() {
    let (s, _) = serve_with_fake();
    let preflight = |origin: &'static str| {
        let s = s.clone();
        async move {
            router(s)
                .oneshot(
                    Request::builder()
                        .method("OPTIONS")
                        .uri("/fake")
                        .header("origin", origin)
                        .header("access-control-request-method", "POST")
                        .header(
                            "access-control-request-headers",
                            "authorization,content-type,x-fake-header",
                        )
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap()
        }
    };
    let allowed = preflight("http://localhost:5173").await;
    let headers = allowed.headers()["access-control-allow-headers"]
        .to_str()
        .unwrap()
        .to_ascii_lowercase();
    for name in ["content-type", "authorization", "x-fake-header"] {
        assert!(headers.contains(name), "{name}: {headers}");
    }
    // Only the headers of the channels mounted: here none of a channel of another build.
    assert!(!headers.contains("mcp-method"), "{headers}");
    assert!(
        preflight("https://evil.example")
            .await
            .headers()
            .get("access-control-allow-origin")
            .is_none()
    );
}

#[test]
fn a_channel_takes_a_route_of_its_own() {
    let fake = |name: &'static str| -> Arc<dyn Channel> {
        Arc::new(Fake {
            name,
            seen: Arc::default(),
        })
    };
    let mounted = Mounted::new(vec![fake("fake"), fake("hook-2")]).unwrap();
    assert_eq!(mounted.names(), ["fake", "hook-2"]);
    // Server routes and web client folders are reserved names.
    for taken in ["rpc", "health", "help", "assets", "canvaskit", "icons"] {
        assert_eq!(
            Mounted::new(vec![fake(taken)]).unwrap_err(),
            MountError::Reserved(taken)
        );
    }
    // These names are not valid route segments.
    for bad in ["Fake", "a/b", "index.html", "", "1st"] {
        assert!(matches!(
            Mounted::new(vec![fake(bad)]),
            Err(MountError::Name(_))
        ));
    }
    // Two channels of one name.
    assert_eq!(
        Mounted::new(vec![fake("fake"), fake("fake")]).unwrap_err(),
        MountError::Twice("fake")
    );
    // And the state refuses them before the router is built.
    let app = build_app(Some(":memory:")).expect("app");
    let conn = app.open_in_memory().expect("db");
    let Err(e) =
        crate::app_client::with_admin(AppState::new(app, conn)).with_channels(vec![fake("rpc")])
    else {
        panic!("a channel at /rpc is refused")
    };
    assert!(e.to_string().contains("зайнята"), "{e}");
}
