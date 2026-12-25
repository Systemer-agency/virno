//! The artifacts on the wire (`engine::artifacts`, `crate::artifacts` of the server): an app mode
//! server without any database serves the artifacts without a session and without a database; the
//! conditional response of one request is the stored compressed bytes; a repeated call bakes and
//! compresses nothing; `ifNoneMatch` with the current tag gets «not modified»; a batch gets the
//! stored bytes in place; `/health` reports `metaHash`.

use std::io::Read as _;

use crate::build_app;
use axum::body::Body;
use axum::http::{HeaderMap, Request, StatusCode};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use server::app_mode::open_state;
use server::paths::Layout;
use server::{AppState, OriginPolicy, router};
use tower::ServiceExt;

const PORT: u16 = 18_342;

/// `ledgerd app` over an empty data directory, with no database at all.
fn empty_app_mode(dir: &std::path::Path) -> AppState {
    open_state(
        build_app(None).expect("app"),
        Layout::new(dir),
        None,
        OriginPolicy::own_origin(PORT),
        PORT,
    )
    .expect("app mode state")
}

fn data_dir() -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix("oblik-artifacts-")
        .tempdir()
        .expect("temporary data directory")
}

async fn send(state: &AppState, req: Request<Body>) -> (StatusCode, HeaderMap, Vec<u8>) {
    let resp = router(state.clone()).oneshot(req).await.unwrap();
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

/// Sends `message` as `POST /rpc`, accepting `coding` (`None` means no `Accept-Encoding`).
async fn rpc(state: &AppState, message: &Value, coding: Option<&str>) -> (HeaderMap, Value) {
    let mut req = Request::builder()
        .method("POST")
        .uri("/rpc")
        .header("content-type", "application/json");
    if let Some(c) = coding {
        req = req.header("accept-encoding", c);
    }
    let (status, headers, bytes) =
        send(state, req.body(Body::from(message.to_string())).unwrap()).await;
    assert_eq!(status, StatusCode::OK);
    let mut text = Vec::new();
    match headers.get("content-encoding").map(|v| v.to_str().unwrap()) {
        None => text = bytes,
        Some("gzip") => {
            flate2::read::GzDecoder::new(bytes.as_slice())
                .read_to_end(&mut text)
                .unwrap();
        }
        Some("br") => {
            brotli::Decompressor::new(bytes.as_slice(), 4096)
                .read_to_end(&mut text)
                .unwrap();
        }
        Some(other) => panic!("unexpected coding {other}"),
    }
    (headers, serde_json::from_slice(&text).expect("JSON"))
}

fn call(id: u64, method: &str, params: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})
}

/// Without a session, on a server without any database, the model comes as the stored bytes of its
/// conditional response, gzip or brotli as the client asks; a second call bakes nothing, and the
/// tag the client holds gets «not modified».
#[tokio::test]
async fn the_model_comes_without_a_base_as_the_kept_bytes() {
    let dir = data_dir();
    let state = empty_app_mode(dir.path());
    let (headers, first) = rpc(
        &state,
        &call(7, "meta.model", json!({"ifNoneMatch": "-"})),
        Some("gzip"),
    )
    .await;
    assert_eq!(
        headers.get("content-encoding").map(|v| v.to_str().unwrap()),
        Some("gzip"),
        "the kept compressed form"
    );
    assert_eq!(first["id"], 7);
    assert_eq!(first["jsonrpc"], "2.0");
    let tag = first["result"]["etag"].as_str().expect("etag").to_string();
    assert!(first["result"]["value"]["documentTypes"].is_array());
    let bakes = state.app().artifact_stats().bakes;

    // Brotli: the same response from its own stored form, with nothing baked again.
    let (headers, again) = rpc(
        &state,
        &call(8, "meta.model", json!({"ifNoneMatch": "-"})),
        Some("br"),
    )
    .await;
    assert_eq!(
        headers.get("content-encoding").map(|v| v.to_str().unwrap()),
        Some("br")
    );
    assert_eq!(again["result"], first["result"]);
    assert_eq!(again["id"], 8);
    assert_eq!(
        state.app().artifact_stats().bakes,
        bakes,
        "0 builds, 0 compressions"
    );

    let (_, same) = rpc(
        &state,
        &call(9, "meta.model", json!({"ifNoneMatch": tag})),
        Some("gzip"),
    )
    .await;
    assert_eq!(same["result"], json!({"notModified": true, "etag": tag}));
    assert_eq!(state.app().artifact_stats().bakes, bakes);
}

/// A batch and a plain call get the kept JSON in place of the answer, as the tree would be.
#[tokio::test]
async fn a_batch_gets_the_kept_bytes_in_place() {
    let dir = data_dir();
    let state = empty_app_mode(dir.path());
    let batch = json!([
        call(1, "meta.closingSteps", json!({})),
        call(2, "meta.model", json!({"ifNoneMatch": "-"})),
        call(3, "rpc.discover", json!({})),
    ]);
    let (_, answer) = rpc(&state, &batch, None).await;
    let items = answer.as_array().expect("a batch");
    assert_eq!(items.len(), 3);
    assert!(items[0]["result"].is_array());
    assert!(items[1]["result"]["value"]["documentTypes"].is_array());
    assert_eq!(
        items[2]["result"]["openrpc"].as_str().map(|v| &v[..3]),
        Some("1.4")
    );
    let tree = state
        .dispatch_as(batch.to_string(), server::Caller::local())
        .await
        .response
        .expect("answer");
    assert_eq!(
        answer, tree,
        "the bytes in place are the tree of the dispatcher"
    );
}

/// `/health` never waits for the warm-up: before it, the response comes at once without `metaHash`.
/// The warm-up job in the queue (queued by the first request) computes it, and then `/health`
/// reports the `metaHash` of a caller without a session, which stays the same as long as the build
/// does.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn health_names_the_meta_hash_once_warmed() {
    let dir = data_dir();
    let state = empty_app_mode(dir.path());
    let health = || async {
        let (status, _, bytes) = send(
            &state,
            Request::builder()
                .uri("/health")
                .body(Body::empty())
                .unwrap(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        serde_json::from_slice::<Value>(&bytes).unwrap()
    };
    assert!(
        state.app().meta_hash_ready(None).is_none(),
        "nothing warmed yet"
    );
    let started = std::time::Instant::now();
    let first = health().await;
    assert!(first.get("metaHash").is_none(), "{first}");
    assert!(
        started.elapsed() < std::time::Duration::from_secs(5),
        "the health waited: {:?}",
        started.elapsed()
    );
    let warmed = loop {
        let h = health().await;
        if h.get("metaHash").is_some() {
            break h;
        }
        assert!(
            started.elapsed() < std::time::Duration::from_secs(180),
            "the warm-up never came"
        );
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    };
    let hash = warmed["metaHash"].as_str().expect("metaHash");
    assert!(hash.starts_with("m1:"), "{hash}");
    assert_eq!(health().await["metaHash"], warmed["metaHash"]);
    assert_eq!(
        Some(hash.to_string()),
        state.app().meta_hash(None).ok(),
        "the hash of the engine"
    );
}

/// Uncompressed answers do not hold copies of the document: however many wait for slow clients, the
/// kept bytes are in the memory once.
#[test]
fn answers_that_wait_to_be_sent_share_the_kept_bytes() {
    let dir = data_dir();
    let state = empty_app_mode(dir.path());
    let calls: Vec<Value> = (1..=4)
        .map(|id| call(id, "rpc.discover", json!({})))
        .collect();
    let message = Value::Array(calls).to_string();
    let runtime = crate::without_session::runtime();
    let answer = || {
        let req = Request::builder()
            .method("POST")
            .uri("/rpc")
            .header("content-type", "application/json")
            .body(Body::from(message.clone()))
            .unwrap();
        runtime
            .block_on(router(state.clone()).oneshot(req))
            .unwrap()
            .into_body()
    };
    let read = |body: Body| runtime.block_on(body.collect()).unwrap().to_bytes();
    let first = read(answer());
    let parsed: Value = serde_json::from_slice(&first).unwrap();
    assert!(parsed[3]["result"]["methods"].is_array());
    let (waiting, peak) =
        engine::testing::peak_memory_of(|| (0..30).map(|_| answer()).collect::<Vec<_>>());
    eprintln!("answer {} KiB, 30 of them: {peak:?}", first.len() / 1024);
    assert!(peak.is_none_or(|p| p < 100 * 1024 * 1024), "{peak:?}");
    for body in waiting {
        assert_eq!(
            axum::body::HttpBody::size_hint(&body).exact(),
            u64::try_from(first.len()).ok()
        );
        assert_eq!(read(body), first);
    }
}
