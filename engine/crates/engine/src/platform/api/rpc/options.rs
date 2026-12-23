//! The dispatcher's own params, removed from a call's params before the method sees them.

// All steps of the dispatcher stay at one level of abstraction.
#![deny(clippy::too_many_lines, clippy::cognitive_complexity)]

use rpc_kit::call::RequestId;
use serde_json::Value;

use crate::error::{Error, Result};

/// The params of the dispatcher itself ([`crate::platform::api::access::DISPATCHER_PARAMS`]),
/// taken out of the top level of `params` before the method validates them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DispatchParams {
    /// `requestId`: up to 128 characters chosen by the caller (a UUID), unique per user
    /// ([`RequestId`] of the kit).
    pub request_id: Option<RequestId>,
    /// `dryRun: true`.
    pub dry_run: bool,
    /// `background: true`: the client made the call without the user (a re-read on a timer or after
    /// somebody else's change). It concerns only the login session, which the server checks before
    /// the engine (`server::rpc::take_background`). The engine just removes it like the other
    /// dispatcher params, so it is not part of a stored request's hash either.
    pub background: bool,
}

impl DispatchParams {
    /// Splits the dispatcher's params off; a wrong type is 1001 on the field.
    pub fn take(params: Value) -> Result<(Value, DispatchParams)> {
        let Value::Object(mut map) = params else {
            return Ok((params, DispatchParams::default()));
        };
        let mut out = DispatchParams::default();
        let mut errors = Vec::new();
        match RequestId::parse(map.remove("requestId")) {
            Ok(request) => out.request_id = request,
            Err(e) => errors.push(e.into()),
        }
        match map.remove("dryRun") {
            None | Some(Value::Null) | Some(Value::Bool(false)) => {}
            Some(Value::Bool(true)) => out.dry_run = true,
            Some(_) => errors.push(crate::error::FieldError::new(
                "dryRun",
                "Пробний запуск (dryRun) — true або false",
            )),
        }
        match map.remove("background") {
            None | Some(Value::Null) | Some(Value::Bool(false)) => {}
            Some(Value::Bool(true)) => out.background = true,
            Some(_) => errors.push(crate::error::FieldError::new(
                "background",
                "Фоновий виклик (background) — true або false",
            )),
        }
        Error::check(errors)?;
        Ok((Value::Object(map), out))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use rpc_kit::call::Fingerprint;

    use super::*;

    /// `background` is a dispatcher param: it is removed before the method sees its params, so a
    /// stored request has the same hash with or without it.
    #[test]
    fn the_background_mark_is_taken_off_the_params() {
        let (params, d) =
            DispatchParams::take(json!({"type": "a", "requestId": "r1", "background": true}))
                .unwrap();
        assert_eq!(params, json!({"type": "a"}));
        assert!(d.background);
        assert_eq!(d.request_id.as_ref().map(RequestId::as_str), Some("r1"));
        let (plain, d) = DispatchParams::take(json!({"type": "a", "background": false})).unwrap();
        assert!(!d.background);
        assert_eq!(Fingerprint::of(&params), Fingerprint::of(&plain));
        let err = DispatchParams::take(json!({"background": "так"})).unwrap_err();
        let Error::Validation { messages } = err else {
            panic!("validation error expected")
        };
        assert_eq!(messages[0].field, "background");
    }
}
