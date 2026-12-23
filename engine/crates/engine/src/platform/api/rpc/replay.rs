//! Repeats of a call by its `requestId`. What to do is the kit's pure decision
//! ([`rpc_kit::call::repeat`]); the stored rows are the engine's (the table
//! `sys_core_api_requests`).
//!
//! The stored response is looked up only with the call's proof of access ([`stored`] takes
//! `&Granted`), after the object part of the access, so it is never given to anyone whose call
//! would be rejected, and the fingerprint is taken from the proof's params.

// All steps of the dispatcher stay at one level of abstraction.
#![deny(clippy::too_many_lines, clippy::cognitive_complexity)]

use rpc_kit::call::{self, Fingerprint, Repeat, Stored};
use rusqlite::Connection;
use serde_json::{Value, json};

use super::plan::{CallPlan, Commit, Replay};
use super::tx::CallTx;
use crate::ctx::Actor;
use crate::error::{Error, Result};
use crate::usecase::Granted;

/// How long the results of the calls with a `requestId` are kept for a repeat.
const REQUEST_KEPT_DAYS: i64 =
    crate::platform::storage::retention_days(crate::platform::storage::tables::API_REQUESTS);

/// The stored response of an earlier call with the plan's `requestId`, for the call of `granted` in
/// `tx`. `None` if no call had it (or the plan repeats nothing); 1001 if the id was used for
/// another call; 1005 with the policy's message if the method does not store its response
/// ([`crate::usecase::ReplayPolicy::Refuse`]: the call was made, but its secret is not repeated).
/// It is looked up under the call's write lock, which serializes two concurrent repeats of one
/// `requestId`: the second finds what the first stored in its transaction ([`keep`], committed with
/// the call).
pub fn stored(
    granted: &Granted<'_>,
    tx: &CallTx<'_>,
    plan: &CallPlan<Commit>,
) -> Result<Option<Value>> {
    let Some(replay) = plan.replay() else {
        return Ok(None);
    };
    let actor = *granted.actor();
    let rid = replay.request();
    let row: Option<(String, String, String)> = rusqlite::OptionalExtension::optional(tx.prepare_cached("SELECT method, params_hash, result FROM sys_core_api_requests WHERE user_id = ?1 AND request_id = ?2")?
        .query_row(rusqlite::params![actor.user_id, rid.as_str()],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    ))?;
    let stored = row.as_ref().map(|(method, fingerprint, answer)| Stored {
        method,
        fingerprint,
        answer,
    });
    let fingerprint = Fingerprint::of(granted.params());
    match call::repeat(
        stored,
        rid,
        granted.method().name(),
        &fingerprint,
        replay.keep(),
    ) {
        Repeat::First => Ok(None),
        Repeat::Answer(answer) => Ok(Some(serde_json::from_str(answer)?)),
        Repeat::Reused(e) => Err(Error::Validation { messages: vec![*e] }),
        // Also a row stored before the method stopped storing its response: its secret is not given
        // out.
        Repeat::Secret(message) => Err(Error::conflict_with(
            message,
            json!({"kind": "CONFLICT", "entity": "request", "id": rid.as_str()}),
        )),
    }
}

/// Stores the response of a call with the `requestId` of `replay` (in its transaction) and deletes
/// responses older than [`REQUEST_KEPT_DAYS`]. A response with a secret ([`call::Keep::Secret`]) is
/// not stored: the row records only the call (method, fingerprint of the params) with
/// [`call::NOT_STORED`].
pub(super) fn keep(
    conn: &Connection,
    actor: &Actor,
    replay: &Replay,
    method: &str,
    fingerprint: &Fingerprint,
    answer: &Value,
) -> Result<()> {
    let result = call::kept(answer, &replay.keep());
    let now = crate::Stamp::now().moment();
    let stamp = |t: chrono::DateTime<chrono::Utc>| crate::Stamp::at(t).to_string();
    let old = stamp(now - chrono::Duration::days(REQUEST_KEPT_DAYS));
    crate::platform::write_guard::platform_write(|| {
        conn.execute(
            "DELETE FROM sys_core_api_requests WHERE created_at < ?1",
            [&old],
        )
    })?;
    crate::platform::write_guard::platform_write(|| {
        conn.execute(
            "INSERT INTO sys_core_api_requests(user_id, request_id, method, params_hash, result, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            rusqlite::params![
                actor.user_id,
                replay.request().as_str(),
                method,
                fingerprint.as_str(),
                result,
                stamp(now)
            ],
        )
    })?;
    Ok(())
}

/// The kit's fingerprint is the same hash that earlier versions of the engine stored (SHA-256 of
/// the canonical JSON of `openrpc::canonical_json`, in hex), so the rows already in a database stay
/// comparable after an upgrade.
#[cfg(test)]
mod tests {
    use rpc_kit::call::Keep;
    use serde_json::json;
    use sha2::{Digest, Sha256};

    use super::*;

    fn engine_hash(params: &Value) -> String {
        hex::encode(Sha256::digest(
            crate::platform::api::openrpc::canonical_json(params).as_bytes(),
        ))
    }

    #[test]
    fn the_fingerprint_is_the_hash_kept_before() {
        for params in [
            json!({}),
            json!({"type": "a"}),
            json!({"doc": {"type": "invoice", "date": "2026-03-15", "tables": {"goods": [{"qty": "1.5", "price": 10}]}}, "z": null, "a": [3, 1, 2]}),
            json!({"name": "Пробний контрагент", "data": {"б": 1, "а": 2}}),
        ] {
            assert_eq!(
                Fingerprint::of(&params).as_str(),
                engine_hash(&params),
                "{params}"
            );
        }
    }

    /// The answer kept for a repeat: the answer, or only the call for an answer with a secret.
    #[test]
    fn a_secret_answer_is_kept_as_the_call_only() {
        let answer = json!({"token": "x"});
        assert_eq!(
            call::kept(&answer, &Keep::<&str>::Answer),
            r#"{"token":"x"}"#
        );
        assert_eq!(
            call::kept(&answer, &Keep::Secret("секрет")),
            r#"{"replay":"NOT_STORED"}"#
        );
    }
}
