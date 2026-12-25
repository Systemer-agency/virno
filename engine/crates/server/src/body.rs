//! The body of a request, which the server reads itself before the dispatcher.
//!
//! The headers tell who sends a body before it is read. Where login is required, a caller without a
//! token (or with a blank one, or one that names no database) is known at once to have no live
//! session. A token this process saw live a moment ago is live. Any other token is read in its
//! database once, waiting its turn among the session checks (`rpc::live_session`), and only for a
//! body past [`BIG_BODY_BYTES`]: a small body is read without this check.
//!
//! - **A live session** (or `serve --auth optional`): a body of at most [`crate::MAX_BODY_BYTES`],
//!   read at once. The import of a bank statement (≈ 24 MB of a file in base64) waits for nobody.
//! - **No live session:** at most [`MAX_BODY_WITHOUT_SESSION`]. A `Content-Length` past it is
//!   refused before a byte is read; a body without one (chunked), or longer than its
//!   `Content-Length` says, stops being read at the bound. A body past [`BIG_BODY_BYTES`] first
//!   waits for one of [`BIG_BODY_JOBS`] turns (at most `crate::ANONYMOUS_WAIT`, then 1009 `BUSY`
//!   without being read), is read in at most [`BIG_BODY_READ_FOR`] (a client that sends slowly does
//!   not keep the turn) and keeps the turn while it is parsed and called, until the answer. So at
//!   most two such bodies are in memory and parsed at once, whatever their shape: a body of
//!   millions of small values costs ≈ 80 times its size to parse (32 MB costs 2.6 GB). A shorter
//!   body is parsed on a thread of the runtime, not on a blocking one.
//!
//! - **Any big body** (past [`BIG_BODY_BYTES`], with a live session too) holds at most
//!   [`MAX_BODY_VALUES`] JSON values, counted by a pass over its bytes before it is parsed
//!   (`BODY_TOO_MANY_VALUES`, HTTP 413). A body with a live session waits for no turn, so this
//!   bound, not a queue, keeps the cost of parsing it (≈ 0.3–0.6 GB at most, not 2.6 GB) whoever
//!   sends it. A file in base64 is one string, a handful of values; a batch at its bound is ≈ 2
//!   million.
//!
//! Any of these reads ends when the client stops sending or sends too slowly
//! (`crate::serve::Limits`): the connections of the server are few, and none waits for a body for
//! ever.
//!
//! The rejections are JSON-RPC answers with `id: null` (the request was not read), with the size of
//! the body and the bound in `data`; the log names the size, the kind of caller and the reason,
//! never the token or the body.

use std::pin::Pin;
use std::time::Duration;

use axum::body::{Body, HttpBody};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse as _, Response};
use rpc_kit::ToWire as _;

use crate::auth::Caller;
use crate::{ANONYMOUS_WAIT, AppState, MAX_BODY_BYTES, rpc, rpc_transport_error};

/// The maximum size of a request body without a live session where login is required (`data.kind`
/// of the rejection is `BODY_TOO_LARGE_WITHOUT_SESSION`). The largest honest body of this kind is a
/// problem report from the login screen (`bug.report`): a screenshot of at most 8 MB, ≈ 11.2 MB of
/// base64 (`screenshot` ≤ 11 200 000 characters), the title, the text and the client context (the
/// window's calls, kilobytes). Restoring a database from its file needs a session, and creating a
/// database with the server administrator password takes no file. 12 MB hold that report with ≈ 1.3
/// MB to spare.
pub const MAX_BODY_WITHOUT_SESSION: usize = 12 * 1024 * 1024;

/// A body without a live session longer than this waits for a turn of [`BIG_BODY_JOBS`] before it
/// is read. These are the bodies the dispatcher parses on a blocking thread
/// (`crate::PARSE_INLINE_BYTES`), so every body without a session is parsed either on a runtime
/// thread (as many at once as the runtime has threads, ≈ 5 MB of parse each at most) or in one of
/// the two turns. With the bound at 1 MB, 48 bodies of 1 MB sent at once were parsed side by side
/// and took 3.9 GB. Without a login only a problem report is that long: one with a screenshot
/// (megabytes), or one without it whose context holds many calls and errors of the window (the
/// requests of the login screen are hundreds of bytes).
pub const BIG_BODY_BYTES: usize = crate::PARSE_INLINE_BYTES;

/// How many bodies past [`BIG_BODY_BYTES`] without a live session are read, parsed and called at
/// once. Two: the worst such body (millions of small values, [`MAX_BODY_WITHOUT_SESSION`]) needs ≈
/// 1 GB to parse, so the process spends ≈ 2 GB on them at most, and two problem reports with a
/// screenshot from two login screens still go side by side.
pub const BIG_BODY_JOBS: usize = 2;

/// The maximum time to read a body past [`BIG_BODY_BYTES`] without a live session, counted from its
/// turn (`data.kind` of the rejection is `BODY_TOO_SLOW_WITHOUT_SESSION`, HTTP 408). The chekchek
/// client gives up on a call after 60 s anyway (`RpcClient.timeout`; `bug.report` is not one of its
/// long calls), so a longer read helps nobody, and 60 s are enough for the largest report (≈ 11.2
/// MB) at ≈ 1.5 Mbit/s. A client that sends slowly or stops holds a turn no longer than that.
pub const BIG_BODY_READ_FOR: Duration = Duration::from_secs(60);

/// The maximum number of JSON values in a body. A body is parsed into a tree of ≈ 80–160 bytes a
/// value, so 32 MB of tiny values (`[0,0,0,…]`, ≈ 16 million) cost 2.6 GB to parse, and nothing
/// limits how many bodies with a live session are parsed at once. The honest large bodies are files
/// in base64: one string, a few values. The most structured one is a batch at its bound
/// (`crate::rpc::MAX_BATCH_ITEMS` = 200 000 calls `doc.get` after an import of a statement, ≈ 10
/// values a call, ≈ 2 million). Four million values cost at most ≈ 0.3–0.6 GB to parse, whoever
/// sends them.
pub const MAX_BODY_VALUES: usize = 4_000_000;

/// How many JSON values `text` holds, counted without parsing (a linear pass over the bytes: each
/// `,`, `:` and opening `[` / `{` outside a string starts a value), stopping past `bound`. An
/// approximation from above for a valid JSON text (a key counts as a value too), exact enough for a
/// bound; an invalid text is left to the parser.
pub(crate) fn values_over(text: &str, bound: usize) -> bool {
    let (mut n, mut in_string, mut escaped) = (1usize, false, false);
    for &b in text.as_bytes() {
        if in_string {
            match b {
                _ if escaped => escaped = false,
                b'\\' => escaped = true,
                b'"' => in_string = false,
                _ => {}
            }
            continue;
        }
        match b {
            b'"' => in_string = true,
            b',' | b'[' | b'{' | b':' => {
                n += 1;
                if n > bound {
                    return true;
                }
            }
            _ => {}
        }
    }
    false
}

/// The refusal of a body of more than [`MAX_BODY_VALUES`] values (with a live session too).
fn too_many_values(caller: &Caller, bytes: usize) -> Box<Response> {
    tracing::info!(
        bytes,
        caller = who(caller),
        "тіло запиту містить забагато значень JSON: запит відхилено"
    );
    refusal(
        StatusCode::PAYLOAD_TOO_LARGE,
        format!(
            "Запит містить забагато значень: щонайбільше {MAX_BODY_VALUES} в одному запиті. Розділіть дані на кілька запитів"
        ),
        serde_json::json!({
            "kind": "BODY_TOO_MANY_VALUES",
            "maxValues": MAX_BODY_VALUES,
        }),
    )
}

/// A big body, read in full: rejected before parsing if it holds more than [`MAX_BODY_VALUES`]
/// values (a body with a live session waits for no parsing turn, so this bound limits its cost).
fn counted(caller: &Caller, text: String) -> Result<String, Box<Response>> {
    if text.len() > BIG_BODY_BYTES && values_over(&text, MAX_BODY_VALUES) {
        return Err(too_many_values(caller, text.len()));
    }
    Ok(text)
}

/// The length a request says its body has: `Content-Length`, or else the exact size of the body
/// (a body made in this process).
pub(crate) fn declared(headers: &HeaderMap, body: &Body) -> Option<usize> {
    let said = content_length(headers).or_else(|| body.size_hint().exact())?;
    Some(match usize::try_from(said) {
        Ok(n) => n,
        // saturate: a length past the address space is past every bound
        Err(_) => usize::MAX,
    })
}

fn content_length(headers: &HeaderMap) -> Option<u64> {
    let text = headers.get(header::CONTENT_LENGTH)?.to_str().ok()?;
    let n: u64 = text.trim().parse().ok()?;
    Some(n)
}

/// Why a body was not read to its end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Cut {
    /// The connection broke.
    Broken,
    /// The body stopped coming, or came too slowly (`crate::serve::BodyTooSlow`).
    Slow,
}

impl Cut {
    fn of(e: axum::Error) -> Cut {
        let mut cause: Option<&(dyn std::error::Error + 'static)> = Some(&e);
        while let Some(at) = cause {
            if at.is::<crate::serve::BodyTooSlow>() {
                return Cut::Slow;
            }
            cause = at.source();
        }
        Cut::Broken
    }

    /// The status and the text of the answer: nobody may be waiting for it.
    pub(crate) fn told(self) -> (StatusCode, &'static str) {
        match self {
            Cut::Broken => (
                StatusCode::BAD_REQUEST,
                "Тіло запиту не прочитано: з'єднання обірвалося",
            ),
            Cut::Slow => (
                StatusCode::REQUEST_TIMEOUT,
                "Тіло запиту перестало надходити або надходить надто повільно: запит відхилено. Перевірте зв'язок і повторіть",
            ),
        }
    }
}

/// How a read of a body ended.
pub(crate) enum Filled {
    /// The body ended within the bound.
    End,
    /// The body went past the bound: the rest is not read.
    Past,
}

/// Reads `body` into `buf` until the body ends or `buf` grows longer than `upto` (by at most one
/// frame). A client that stops sending is cut off by the connection (`crate::serve`), whatever the
/// size of the body.
pub(crate) async fn fill(body: &mut Body, buf: &mut Vec<u8>, upto: usize) -> Result<Filled, Cut> {
    while buf.len() <= upto {
        match std::future::poll_fn(|cx| Pin::new(&mut *body).poll_frame(cx)).await {
            None => return Ok(Filled::End),
            Some(Err(e)) => return Err(Cut::of(e)),
            Some(Ok(frame)) => {
                // Trailers carry no part of the message.
                if let Ok(data) = frame.into_data() {
                    buf.extend_from_slice(&data);
                }
            }
        }
    }
    Ok(Filled::Past)
}

/// Room in `buf` for a body of `declared` bytes, at most `upto`: one allocation, not a doubling.
fn reserve(buf: &mut Vec<u8>, declared: Option<usize>, upto: usize) {
    if let Some(n) = declared {
        buf.reserve(n.min(upto).saturating_sub(buf.len()));
    }
}

/// A body of `/rpc` as the server read it, for the dispatcher (`AppState::dispatch_read`).
pub(crate) struct Read {
    pub(crate) text: String,
    /// What the read learned about the caller's session: `Some` means the token was checked in its
    /// database for this body, so the dispatcher does not check it again.
    pub(crate) live: Option<bool>,
    /// The turn of a big body without a live session ([`BIG_BODY_JOBS`]): held through the parse
    /// and the call to the answer, also when the client stops waiting for it.
    pub(crate) turn: Option<tokio::sync::OwnedSemaphorePermit>,
}

impl Read {
    /// A message that was not read here (tools, channels): nothing is known about it, and it holds
    /// no turn.
    pub(crate) fn text(text: String) -> Read {
        Read {
            text,
            live: None,
            turn: None,
        }
    }
}

/// The text of a body. A body that is not UTF-8 gets −32700, like one that is not JSON.
fn text(buf: Vec<u8>) -> Result<String, Box<Response>> {
    String::from_utf8(buf).map_err(|_| {
        Box::new(rpc_transport_error(
            StatusCode::OK,
            &rpc_kit::WireError::parse_error(),
        ))
    })
}

/// The refusal of a body past [`MAX_BODY_BYTES`] (with a live session, or before it is known).
pub(crate) fn too_big() -> Box<Response> {
    Box::new(rpc_transport_error(
        StatusCode::PAYLOAD_TOO_LARGE,
        &rpc_kit::WireError::refused_request(format!(
            "Запит завеликий: тіло запиту — щонайбільше {} МБ",
            MAX_BODY_BYTES / (1024 * 1024)
        )),
    ))
}

/// A JSON-RPC error at the transport level with the server's own `data` (`id: null`). The kit
/// builds −32600 with `data` only for its own bound, while the bounds of a caller belong to the
/// server (as in `rpc::bound_without_session`).
fn refusal(status: StatusCode, message: String, data: serde_json::Value) -> Box<Response> {
    let error = serde_json::json!({
        "code": rpc_kit::WireError::invalid_request().code(),
        "message": message,
        "data": data,
    });
    let body = serde_json::json!({"jsonrpc": "2.0", "error": error, "id": null});
    Box::new(
        (
            status,
            [(header::CONTENT_TYPE, "application/json")],
            body.to_string(),
        )
            .into_response(),
    )
}

/// The kind of caller for the rejection log, never the token.
fn who(caller: &Caller) -> &'static str {
    if caller.token.is_some() {
        "токен без живого сеансу"
    } else {
        "без токена"
    }
}

/// The rejection of a body past [`MAX_BODY_WITHOUT_SESSION`] without a live session. It is byte for
/// byte the same whatever the token was (no token, an invalid one, an ended session), so it reveals
/// nothing about the token.
fn too_big_without_session(caller: &Caller, bytes: usize) -> Box<Response> {
    tracing::info!(
        bytes,
        caller = who(caller),
        "тіло запиту без входу завелике: запит відхилено"
    );
    refusal(
        StatusCode::PAYLOAD_TOO_LARGE,
        format!(
            "Запит без входу завеликий: тіло запиту — щонайбільше {} МБ. Увійдіть у базу, щоб надіслати більший запит",
            MAX_BODY_WITHOUT_SESSION / (1024 * 1024)
        ),
        serde_json::json!({
            "kind": "BODY_TOO_LARGE_WITHOUT_SESSION",
            "maxBytes": MAX_BODY_WITHOUT_SESSION,
        }),
    )
}

/// The refusal of a big body without a live session that did not come in its time.
fn too_slow(caller: &Caller, bytes: usize, read_for: Duration) -> Box<Response> {
    tracing::info!(
        bytes,
        caller = who(caller),
        "тіло запиту без входу надходило задовго: запит відхилено"
    );
    let seconds = read_for.as_secs().max(1);
    refusal(
        StatusCode::REQUEST_TIMEOUT,
        format!(
            "Тіло запиту без входу надходило довше за {seconds} с: запит відхилено. Повторіть його або увійдіть у базу"
        ),
        serde_json::json!({
            "kind": "BODY_TOO_SLOW_WITHOUT_SESSION",
            "maxMs": u64::try_from(read_for.as_millis()).unwrap_or(u64::MAX), // saturate: no read lasts 584 million years
        }),
    )
}

/// 1009 for a request that was not read (a full queue, or a database that cannot check the session
/// now). It is the answer of every busy queue, with `id: null`; the client repeats the request
/// after `retryAfterMs`.
fn busy(e: &engine::Error) -> Box<Response> {
    let body = rpc_kit::failure(rpc_kit::Id::null(), &e.to_wire());
    Box::new(
        (
            StatusCode::OK,
            [(header::CONTENT_TYPE, "application/json")],
            body.to_string(),
        )
            .into_response(),
    )
}

/// The answer for a body that was not read to its end.
fn cut_off(why: Cut) -> Box<Response> {
    let (status, message) = why.told();
    Box::new(rpc_transport_error(
        status,
        &rpc_kit::WireError::refused_request(message),
    ))
}

impl AppState {
    /// The body of the `caller`'s `POST /rpc` (see the module docs). `Err` is the answer for a body
    /// rejected before the dispatcher.
    pub(crate) async fn read_rpc_body(
        &self,
        headers: &HeaderMap,
        caller: &Caller,
        mut body: Body,
    ) -> Result<Read, Box<Response>> {
        let declared = declared(headers, &body);
        let mut buf = Vec::new();
        // A body that declares a small size is read right away; one longer than declared is judged
        // when it crosses the bound.
        if declared.is_none_or(|n| n <= BIG_BODY_BYTES) {
            reserve(&mut buf, declared, BIG_BODY_BYTES);
            match fill(&mut body, &mut buf, BIG_BODY_BYTES).await {
                Ok(Filled::End) => return Ok(Read::text(text(buf)?)),
                Ok(Filled::Past) => {}
                Err(why) => return Err(cut_off(why)),
            }
        }
        let past = |bound: usize| declared.is_some_and(|n| n > bound);
        // A big body: the headers tell who sends it, and the token's database is read at most once.
        let (live, known) = match rpc::sender(&self.services, caller) {
            rpc::Standing::Free => (true, None),
            rpc::Standing::WithoutSession => (false, None),
            rpc::Standing::Unknown => {
                if past(MAX_BODY_BYTES) {
                    return Err(too_big());
                }
                match self.check_session(caller).await {
                    Ok(live) => (live, Some(live)),
                    Err(e) => return Err(busy(&e)),
                }
            }
        };
        if live {
            if past(MAX_BODY_BYTES) {
                return Err(too_big());
            }
            reserve(&mut buf, declared, MAX_BODY_BYTES);
            return match fill(&mut body, &mut buf, MAX_BODY_BYTES).await {
                Ok(Filled::End) => Ok(Read {
                    text: counted(caller, text(buf)?)?,
                    live: known,
                    turn: None,
                }),
                Ok(Filled::Past) => Err(too_big()),
                Err(why) => Err(cut_off(why)),
            };
        }
        // Without a live session: the bound before anything is read, then a turn, then the read.
        if past(MAX_BODY_WITHOUT_SESSION) || buf.len() > MAX_BODY_WITHOUT_SESSION {
            return Err(too_big_without_session(
                caller,
                declared.unwrap_or(buf.len()), // saturate: the bytes read when no length was said
            ));
        }
        let turn = match tokio::time::timeout(
            ANONYMOUS_WAIT,
            self.big_bodies.clone().acquire_owned(),
        )
        .await
        {
            Ok(Ok(turn)) => turn,
            Ok(Err(_)) | Err(_) => {
                tracing::info!(
                    caller = who(caller),
                    "сервер зайнятий: велике тіло запиту без входу не прочитано, запит відхилено"
                );
                return Err(busy(&engine::Error::busy(engine::error::BusyKind::Busy)));
            }
        };
        reserve(&mut buf, declared, MAX_BODY_WITHOUT_SESSION);
        let read_for = self.big_body_read_for;
        match tokio::time::timeout(
            read_for,
            fill(&mut body, &mut buf, MAX_BODY_WITHOUT_SESSION),
        )
        .await
        {
            Ok(Ok(Filled::End)) => Ok(Read {
                text: counted(caller, text(buf)?)?,
                live: known,
                turn: Some(turn),
            }),
            Ok(Ok(Filled::Past)) => Err(too_big_without_session(caller, buf.len())),
            Ok(Err(why)) => Err(cut_off(why)),
            Err(_) => Err(too_slow(caller, buf.len(), read_for)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The values are counted outside the strings only; the count stops past the bound.
    #[test]
    fn the_values_of_a_body_are_counted_without_parsing() {
        assert!(!values_over(r#"{"a":[1,2,3]}"#, 6));
        assert!(values_over(r#"{"a":[1,2,3]}"#, 5));
        // Commas, brackets and colons inside a string, even with escaped quotes, are text (only `{`
        // and the `:` after the key count).
        assert!(!values_over(r#"{"s":"a,b,[c]:{\",\"}"}"#, 3));
        let tiny = format!("[{}0]", "0,".repeat(MAX_BODY_VALUES));
        assert!(values_over(&tiny, MAX_BODY_VALUES));
        let file = format!(r#"{{"content":"{}"}}"#, "QUJD".repeat(1_000_000));
        assert!(!values_over(&file, MAX_BODY_VALUES));
    }
}
