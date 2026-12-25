//! How artifact responses go out on the wire. A response for an artifact (`engine::artifacts`) is
//! the cached bytes, not a tree serialized again. For a message of one request, the conditional
//! form `{etag, value}` is the cached **compressed** bytes, so a repeated `meta.model` or
//! `rpc.discover` costs neither a build nor a compression.
//!
//! * **Once, when the engine bakes an artifact** ([`bake`], installed by `AppState`): the start of
//!   the response `{"jsonrpc":"2.0","result":{"etag":"<tag>","value":<json>` is compressed with
//!   gzip (a raw deflate stream ended by a sync flush, kept with the CRC-32 and length of its
//!   input) and with brotli (a stream ended by a flush). Both stop on a byte boundary, with the
//!   last block not final.
//! * **Each response** ([`single_body`]) appends the rest, `},"id":<id>}`, as a final stored block
//!   of deflate with the gzip trailer (RFC 1951 §3.2.4, RFC 1952), or as an uncompressed brotli
//!   meta-block followed by the last empty one (RFC 7932 §9.2). That takes a few bytes and no
//!   encoder.
//! * **Inside the dispatcher** a fresh response is a placeholder ([`placeholder`]): a string no
//!   request can produce. The `/rpc` route puts the cached bytes in its place ([`splice`]), shared
//!   and not copied ([`AnswerBody`]): an answer waits in memory as long as its client reads it; every
//!   other caller of the dispatcher (the channels, the tools, the tests) gets the value as a tree
//!   ([`inline`]).

use std::collections::VecDeque;
use std::convert::Infallible;
use std::hash::{BuildHasher, Hasher};
use std::io::Write as _;
use std::pin::Pin;
use std::sync::{Arc, LazyLock};
use std::task::{Context, Poll};

use axum::body::{Bytes, HttpBody};
use engine::artifacts::{Baked, Encoded, Encodings, Etag, Served, conditional_prefix};
use hyper::body::{Buf as _, Frame, SizeHint};
use serde_json::Value;

use crate::compress::{Accepts, CACHED_BROTLI_QUALITY, CACHED_GZIP_LEVEL, Coding};

/// The warm-up of the process (`crate::jobs::JobKind::Warmup`, a job in the single queue rather
/// than a separate thread). It prepares the response compression rule
/// (`crate::compress::LazyPolicy`) and `buildId` with `metaHash` (`engine::artifacts`: the
/// artifacts of the build are baked once), so that neither the first `/health` on a Raspberry Pi
/// nor the first `changes.since` of a session has to bake them. It is queued at server start
/// (`crate::jobs::start_service_work`) and by the compression layer while its rule is not ready;
/// the queue merges a second one into the first.
pub struct Warmup {
    app: std::sync::Arc<engine::App>,
}

impl Warmup {
    /// Queues the warm-up of `app` in `jobs`.
    pub fn submit(jobs: &crate::jobs::JobQueue, app: &std::sync::Arc<engine::App>) {
        // A stopping queue warms nothing: the first call computes what it needs itself.
        if !jobs.submit(Warmup { app: app.clone() }) {
            tracing::debug!("прогрів уже в черзі");
        }
    }
}

impl crate::jobs::ServiceJob for Warmup {
    fn kind(&self) -> crate::jobs::JobKind {
        crate::jobs::JobKind::Warmup
    }

    fn base(&self) -> Option<String> {
        None
    }

    fn run(&mut self, _env: &crate::jobs::JobEnv<'_>) -> crate::jobs::Progress {
        crate::compress::LazyPolicy::detached(&self.app).read_now();
        if let Err(e) = self.app.meta_hash(None) {
            tracing::warn!("артефакти збірки не запечено під час прогріву: {e}");
        }
        crate::jobs::Progress::Done
    }
}

/// The start of a JSON-RPC response before its result. The result comes first and the id last, so
/// every request shares this start.
const ENVELOPE: &str = "{\"jsonrpc\":\"2.0\",\"result\":";

/// The brotli window of the cached forms (the default of the encoder).
const BROTLI_WINDOW: u32 = 22;

/// How the answers of the artifacts leave the dispatcher.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Splice {
    /// As values in the tree of the answer.
    Inline,
    /// As placeholders that the route `/rpc` replaces with the kept bytes.
    Raw,
}

/// A fresh answer of an artifact the dispatcher left as a placeholder.
#[derive(Debug, Clone)]
pub struct BakedAnswer {
    marker: String,
    served: Served,
}

/// A per-process number in every placeholder, which no request knows.
static NONCE: LazyLock<u64> = LazyLock::new(|| {
    std::collections::hash_map::RandomState::new()
        .build_hasher()
        .finish()
});

/// The answer `served` for the tree of the dispatcher: «not modified» as it is, a fresh value as
/// a placeholder kept in `answers`.
pub fn placeholder(answers: &mut Vec<BakedAnswer>, served: Served) -> Result<Value, engine::Error> {
    match served {
        Served::NotModified(_) => served.into_value(),
        Served::Fresh { .. } => {
            let marker = format!("\u{0}oblik-artifact:{:016x}:{}", *NONCE, answers.len());
            answers.push(BakedAnswer {
                marker: marker.clone(),
                served,
            });
            Ok(Value::String(marker))
        }
    }
}

/// Builds the missing compressed forms of the fresh conditional responses in `answers`
/// (`engine::artifacts::Baked::encoded`: once per artifact). This runs on the blocking thread of
/// the dispatcher, not on the runtime that sends the response.
pub fn prepare(answers: &[BakedAnswer]) {
    for a in answers {
        if let Served::Fresh {
            baked,
            conditional: true,
        } = &a.served
        {
            let _forms = baked.encoded();
        }
    }
}

/// Puts the values of `answers` in place of their placeholders in `response`.
pub fn inline(response: &mut Option<Value>, answers: Vec<BakedAnswer>) {
    if answers.is_empty() {
        return;
    }
    let mut put = |item: &mut Value| {
        let Some(result) = item.get_mut("result") else {
            return;
        };
        let Some(i) = answers
            .iter()
            .position(|a| result.as_str() == Some(a.marker.as_str()))
        else {
            return;
        };
        match answers.get(i).map(|a| a.served.clone().into_value()) {
            Some(Ok(v)) => *result = v,
            Some(Err(e)) => {
                tracing::warn!("відповідь артефакту не прочитано: {e}");
                *result = Value::Null;
            }
            None => {}
        }
    };
    match response {
        Some(Value::Array(items)) => items.iter_mut().for_each(&mut put),
        Some(item @ Value::Object(_)) => put(item),
        Some(Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_)) | None => {}
    }
}

/// Bytes of a baked artifact in the body of a response: the artifact itself, not a copy, so any
/// number of answers that wait for their clients hold it once.
enum Kept {
    Json(Arc<Baked>),
    Form(Arc<Baked>, Coding),
}

impl AsRef<[u8]> for Kept {
    fn as_ref(&self) -> &[u8] {
        match self {
            Kept::Json(baked) => baked.json(),
            Kept::Form(baked, coding) => match form(baked, *coding) {
                Some(e) => &e.bytes,
                // never: the part is made only of a form that is there ([`single_body`])
                None => &[],
            },
        }
    }
}

/// The compressed form of `baked` in `coding`, if there is one.
fn form(baked: &Baked, coding: Coding) -> Option<&Encoded> {
    let encoded = baked.encoded();
    match coding {
        Coding::Gzip => encoded.gzip.as_ref(),
        Coding::Br => encoded.br.as_ref(),
    }
}

/// The body of a response made of parts, of which the bytes of the artifacts are shared
/// ([`Kept`]). Its size is exact, so it is sent with `Content-Length`.
#[derive(Debug, Default)]
pub struct AnswerBody(VecDeque<Bytes>);

impl AnswerBody {
    fn push(&mut self, part: impl Into<Bytes>) {
        let part = part.into();
        if !part.is_empty() {
            self.0.push_back(part);
        }
    }

    /// Adds the value of `served`: the JSON of the value, or the conditional form around it.
    fn push_value(&mut self, served: &Served) {
        match served {
            Served::Fresh {
                baked,
                conditional: true,
            } => {
                self.push(conditional_prefix(baked.etag()));
                self.push(Bytes::from_owner(Kept::Json(Arc::clone(baked))));
                self.push(Bytes::from_static(b"}"));
            }
            Served::Fresh {
                baked,
                conditional: false,
            } => self.push(Bytes::from_owner(Kept::Json(Arc::clone(baked)))),
            // never a placeholder ([`placeholder`])
            Served::NotModified(etag) => {
                self.push(format!("{{\"notModified\":true,\"etag\":\"{etag}\"}}"))
            }
        }
    }
}

impl HttpBody for AnswerBody {
    type Data = Bytes;
    type Error = Infallible;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        _: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, Infallible>>> {
        Poll::Ready(self.0.pop_front().map(|part| Ok(Frame::data(part))))
    }

    fn is_end_stream(&self) -> bool {
        self.0.is_empty()
    }

    fn size_hint(&self) -> SizeHint {
        let bytes: usize = self.0.iter().map(Bytes::len).sum();
        u64::try_from(bytes).map_or_else(|_| SizeHint::default(), SizeHint::with_exact)
    }
}

/// The text of `response` with the cached bytes in place of the placeholders of `answers`.
pub fn splice(response: &Value, answers: &[BakedAnswer]) -> AnswerBody {
    let text = response.to_string();
    let mut rest = Bytes::from(text.clone());
    // The placeholders in the order of the text, each whole in it.
    let mut places: Vec<(usize, usize, &Served)> = answers
        .iter()
        .filter_map(|a| {
            let quoted = Value::String(a.marker.clone()).to_string();
            text.find(&quoted).map(|at| (at, quoted.len(), &a.served))
        })
        .collect();
    places.sort_unstable_by_key(|(at, _, _)| *at);
    let mut body = AnswerBody::default();
    let mut sent = 0;
    for (at, len, served) in places {
        body.push(rest.split_to(at - sent));
        rest.advance(len);
        body.push_value(served);
        sent = at + len;
    }
    body.push(rest);
    body
}

/// The body for a message of one request answered with a fresh conditional artifact response, in a
/// coding that the client accepts and the artifact was compressed in: the cached bytes and a short
/// ending ([`finish_gzip`], [`finish_brotli`]). `None` for any other message or if there is no such
/// coding; the response then goes through [`splice`].
pub fn single_body(
    response: &Value,
    answers: &[BakedAnswer],
    accepts: Accepts,
) -> Option<(AnswerBody, Coding)> {
    let [answer] = answers else {
        return None;
    };
    let Value::Object(envelope) = response else {
        return None;
    };
    if envelope.get("result").and_then(Value::as_str) != Some(answer.marker.as_str()) {
        return None;
    }
    let Served::Fresh {
        baked,
        conditional: true,
    } = &answer.served
    else {
        return None;
    };
    let id = envelope.get("id")?;
    let tail = format!("}},\"id\":{id}}}");
    accepts.preferred().into_iter().find_map(|coding| {
        let e = form(baked, coding)?;
        let (start, end) = match coding {
            Coding::Gzip => (GZIP_HEADER, finish_gzip(e, tail.as_bytes())?),
            Coding::Br => (&[][..], finish_brotli(tail.as_bytes())?),
        };
        let mut body = AnswerBody::default();
        body.push(Bytes::from_static(start));
        body.push(Bytes::from_owner(Kept::Form(Arc::clone(baked), coding)));
        body.push(end);
        Some((body, coding))
    })
}

/// The header of a gzip member without a name, a time or flags; the OS «unknown» (RFC 1952 §2.3).
const GZIP_HEADER: &[u8] = &[0x1f, 0x8b, 0x08, 0, 0, 0, 0, 0, 0, 0xff];

/// The start of the conditional answer of an artifact of the tag `etag` and the JSON `json`.
fn answer_start(etag: &Etag, json: &[u8]) -> Vec<u8> {
    let mut start = Vec::with_capacity(ENVELOPE.len() + json.len() + 64);
    start.extend_from_slice(ENVELOPE.as_bytes());
    start.extend_from_slice(conditional_prefix(etag).as_bytes());
    start.extend_from_slice(json);
    start
}

/// The compressed starts of the conditional answer of an artifact ([`engine::artifacts::Encoder`],
/// module documentation): once per artifact, at the levels of what is compressed once and kept.
pub fn bake(etag: &Etag, json: &[u8]) -> Encodings {
    let start = answer_start(etag, json);
    Encodings {
        gzip: deflate_flushed(&start),
        br: brotli_flushed(&start),
    }
}

/// `data` as a raw deflate stream ended by a completed sync flush (on a byte boundary, the last
/// block not final). Drives `flate2::Compress` directly, because the `Write::flush` of the encoder
/// continues a sync flush that did not fit its buffer without the flag, which cuts off a large
/// artifact («incomplete deflate stream»).
fn deflate_flushed(data: &[u8]) -> Option<Encoded> {
    let mut c = flate2::Compress::new(flate2::Compression::new(CACHED_GZIP_LEVEL), false);
    let mut out: Vec<u8> = Vec::with_capacity(data.len() / 4 + 1024);
    loop {
        if out.capacity() - out.len() < 1024 {
            out.reserve(out.capacity().max(4096));
        }
        let consumed = usize::try_from(c.total_in()).ok()?;
        let input = data.get(consumed..)?;
        if let Err(e) = c.compress_vec(input, &mut out, flate2::FlushCompress::Sync) {
            tracing::warn!(error = %e, "gzip артефакту");
            return None;
        }
        // The flush is complete when all the input is in and the output had room left.
        let all_in = usize::try_from(c.total_in()).ok()? == data.len();
        if all_in && out.len() < out.capacity() {
            break;
        }
    }
    Some(Encoded {
        bytes: out,
        crc32: crc32(0, data),
        input_len: u64::try_from(data.len()).ok()?,
    })
}

fn brotli_flushed(data: &[u8]) -> Option<Encoded> {
    let mut w = brotli::CompressorWriter::new(
        Vec::with_capacity(data.len() / 4 + 64),
        64 * 1024,
        CACHED_BROTLI_QUALITY,
        BROTLI_WINDOW,
    );
    // `flush` ends the meta-block at a byte without the last one (BROTLI_OPERATION_FLUSH)
    let input_len = u64::try_from(data.len()).ok()?;
    match w.write_all(data).and_then(|()| w.flush()) {
        Ok(()) => Some(Encoded {
            bytes: std::mem::take(w.get_mut()),
            crc32: 0,
            input_len,
        }),
        Err(e) => {
            tracing::warn!(error = %e, "brotli артефакту");
            None
        }
    }
}

/// The end of a gzip member made of [`GZIP_HEADER`], the cached deflate stream `e` and `tail`: `tail`
/// as the final stored block, then the CRC-32 and length of the whole. `None` if `tail` does not
/// fit one stored block (more than 65 535 bytes, that is, a request id that long); the response
/// then goes through [`splice`].
fn finish_gzip(e: &Encoded, tail: &[u8]) -> Option<Vec<u8>> {
    let len = u16::try_from(tail.len()).ok()?;
    let mut out = Vec::with_capacity(tail.len() + 16);
    // BFINAL = 1, BTYPE = 00 (stored), the rest of the byte padding; LEN and its complement
    out.push(0x01);
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(&(!len).to_le_bytes());
    out.extend_from_slice(tail);
    out.extend_from_slice(&crc32(e.crc32, tail).to_le_bytes());
    // ISIZE: the total length modulo 2³² (RFC 1952 §2.3.1), that is, its low four bytes
    let [b0, b1, b2, b3, ..] = e.input_len.wrapping_add(u64::from(len)).to_le_bytes();
    out.extend_from_slice(&[b0, b1, b2, b3]);
    Some(out)
}

/// What follows a cached brotli stream: `tail` as an uncompressed meta-block, then the last empty
/// one. `None` if `tail` is empty or does not fit one meta-block of four nibbles (more than
/// 65 536 bytes); the response then goes through [`splice`].
fn finish_brotli(tail: &[u8]) -> Option<Vec<u8>> {
    if tail.is_empty() || tail.len() > 1 << 16 {
        return None;
    }
    let len = u32::try_from(tail.len()).ok()?;
    let mut out = Vec::with_capacity(tail.len() + 8);
    // ISLAST 0, MNIBBLES 4 (00), MLEN − 1 in 16 bits, ISUNCOMPRESSED 1, padding to the byte: the
    // low three bytes
    let header = ((len - 1) << 3) | (1 << 19);
    let [h0, h1, h2, _] = header.to_le_bytes();
    out.extend_from_slice(&[h0, h1, h2]);
    out.extend_from_slice(tail);
    // ISLAST 1, ISLASTEMPTY 1
    out.push(0x03);
    Some(out)
}

/// CRC-32 (ISO-HDLC, as used by gzip) of `data`, continued from `crc`, the CRC of the preceding
/// bytes.
fn crc32(crc: u32, data: &[u8]) -> u32 {
    let mut c = !crc;
    for &b in data {
        c ^= u32::from(b);
        for _ in 0..8 {
            c = if c & 1 == 1 {
                (c >> 1) ^ 0xedb8_8320
            } else {
                c >> 1
            };
        }
    }
    !c
}

#[cfg(test)]
mod tests {
    use std::io::Read as _;

    use super::*;

    fn served(encoder: bool) -> (Served, Etag) {
        // A baked artifact as the engine makes it: through an application with the encoder.
        let t = engine::testing::TestApp::builder().build();
        if encoder {
            t.app.set_artifact_encoder(bake);
        }
        let s = t
            .app
            .serve_artifact("meta.model", serde_json::json!({"ifNoneMatch": "x"}))
            .unwrap()
            .unwrap();
        let etag = match &s {
            Served::Fresh { baked, .. } => baked.etag().clone(),
            Served::NotModified(e) => e.clone(),
        };
        (s, etag)
    }

    /// The bytes `body` sends; its declared size is theirs.
    fn bytes(body: AnswerBody) -> Vec<u8> {
        let size = body.size_hint().exact();
        let sent: Vec<u8> = body.0.into_iter().flatten().collect();
        assert_eq!(size, u64::try_from(sent.len()).ok());
        sent
    }

    fn gunzip(bytes: &[u8]) -> String {
        let mut s = String::new();
        flate2::read::GzDecoder::new(bytes)
            .read_to_string(&mut s)
            .unwrap();
        s
    }

    fn unbrotli(bytes: &[u8]) -> String {
        let mut s = String::new();
        brotli::Decompressor::new(bytes, 4096)
            .read_to_string(&mut s)
            .unwrap();
        s
    }

    #[test]
    fn the_kept_forms_and_the_end_decode_to_the_answer() {
        let (s, etag) = served(true);
        let mut answers = Vec::new();
        let marker = placeholder(&mut answers, s).unwrap();
        let response = serde_json::json!({"jsonrpc": "2.0", "id": 42, "result": marker});
        let plain: Value = serde_json::from_slice(&bytes(splice(&response, &answers))).unwrap();
        assert_eq!(plain["id"], 42);
        assert_eq!(plain["result"]["etag"], etag.as_str());
        for coding in [Coding::Gzip, Coding::Br] {
            let accepts = match coding {
                Coding::Gzip => Accepts::of(&headers("gzip")),
                Coding::Br => Accepts::of(&headers("br")),
            };
            let (body, used) = single_body(&response, &answers, accepts).unwrap();
            assert_eq!(used, coding);
            let text = match coding {
                Coding::Gzip => gunzip(&bytes(body)),
                Coding::Br => unbrotli(&bytes(body)),
            };
            let v: Value = serde_json::from_str(&text).unwrap();
            assert_eq!(v, plain, "{coding}");
        }
    }

    #[test]
    fn a_string_id_and_no_accepted_coding() {
        let (s, _) = served(true);
        let mut answers = Vec::new();
        let marker = placeholder(&mut answers, s).unwrap();
        let response = serde_json::json!({"jsonrpc": "2.0", "id": "a\"b", "result": marker});
        let (body, _) = single_body(&response, &answers, Accepts::of(&headers("gzip"))).unwrap();
        let v: Value = serde_json::from_str(&gunzip(&bytes(body))).unwrap();
        assert_eq!(v["id"], "a\"b");
        assert!(single_body(&response, &answers, Accepts::default()).is_none());
    }

    #[test]
    fn without_the_encoder_the_answer_is_spliced() {
        let (s, _) = served(false);
        let mut answers = Vec::new();
        let marker = placeholder(&mut answers, s).unwrap();
        let response = serde_json::json!([{"jsonrpc": "2.0", "id": 1, "result": marker}]);
        assert!(single_body(&response, &answers, Accepts::of(&headers("gzip"))).is_none());
        let mut inlined = Some(response.clone());
        inline(&mut inlined, answers.clone());
        let spliced: Value = serde_json::from_slice(&bytes(splice(&response, &answers))).unwrap();
        assert_eq!(inlined, Some(spliced));
    }

    /// An id too long for one stored block of deflate or one meta-block of brotli produces no
    /// truncated compressed form: the whole response goes through `splice`.
    #[test]
    fn an_id_longer_than_a_block_goes_by_splice() {
        let (s, _) = served(true);
        let mut answers = Vec::new();
        let marker = placeholder(&mut answers, s).unwrap();
        let id = "x".repeat(70_000);
        let response = serde_json::json!({"jsonrpc": "2.0", "id": id, "result": marker});
        for accept in ["gzip", "br"] {
            assert!(single_body(&response, &answers, Accepts::of(&headers(accept))).is_none());
        }
        let v: Value = serde_json::from_slice(&bytes(splice(&response, &answers))).unwrap();
        assert_eq!(v["id"], id.as_str());
    }

    /// The answers of a batch stand in the place of their requests, and the bytes of the artifact
    /// in them are its own.
    #[test]
    fn a_batch_shares_the_bytes_of_the_artifact() {
        let (s, _) = served(false);
        let Served::Fresh { baked, .. } = &s else {
            panic!("a fresh answer expected");
        };
        let mut answers = Vec::new();
        let first = placeholder(&mut answers, s.clone()).unwrap();
        let second = placeholder(&mut answers, s.clone()).unwrap();
        let response = serde_json::json!([
            {"id": 1, "result": second}, {"id": 2, "result": 5}, {"id": 3, "result": first},
        ]);
        let body = splice(&response, &answers);
        let shared = body
            .0
            .iter()
            .filter(|p| p.as_ptr() == baked.json().as_ptr());
        assert_eq!(shared.count(), 2);
        let mut inlined = Some(response);
        inline(&mut inlined, answers);
        assert_eq!(serde_json::from_slice::<Value>(&bytes(body)).ok(), inlined);
    }

    #[test]
    fn the_crc_continues() {
        assert_eq!(crc32(0, b"123456789"), 0xcbf4_3926);
        assert_eq!(crc32(crc32(0, b"1234"), b"56789"), 0xcbf4_3926);
    }

    fn headers(accept: &str) -> axum::http::HeaderMap {
        let mut h = axum::http::HeaderMap::new();
        h.insert(
            axum::http::header::ACCEPT_ENCODING,
            axum::http::HeaderValue::from_str(accept).unwrap(),
        );
        h
    }
}
