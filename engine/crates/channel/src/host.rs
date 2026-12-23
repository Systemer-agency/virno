//! The server side (SPI): what `ledgerd` implements to mount a channel. A channel itself has no use
//! for it, because a [`Gate`] it made would lead nowhere but to the channel itself.

use http::{HeaderMap, header};
use serde_json::Value;

use crate::{Access, Denied, Principal, Request, Signer, fingerprint, fingerprint_of_delegation};

/// Access to the API for one request, created by the server for that request.
pub trait Gate: Send {
    /// Looks up the credentials of the request in the database: whose they are and what they allow.
    fn open(&mut self) -> Result<Principal, Denied>;

    /// Makes one API call as that caller and returns the whole JSON-RPC response object; `Err` if
    /// there is no answer at all.
    fn call(&mut self, method: &str, params: Value) -> Result<Value, String>;
}

/// The request a channel receives: headers without the credentials, the body, the channel's signer
/// and access to the API.
pub fn request(
    mut headers: HeaderMap,
    body: String,
    signer: Signer,
    gate: Box<dyn Gate>,
) -> Request {
    headers.remove(header::AUTHORIZATION);
    headers.remove(header::COOKIE);
    Request {
        headers,
        body,
        signer,
        gate: Some(gate),
    }
}

/// The caller that `token` identifies in `base`, with `access`: a stored agent token, bound by its
/// text.
pub fn principal(base: &str, access: Access, token: Option<&str>) -> Principal {
    Principal {
        base: base.to_string(),
        access,
        fingerprint: fingerprint(token),
    }
}

/// The caller of a delegated agent token in `base` with `access`, issued from the login session
/// `session` with `label`. It is bound by the delegation, not by the token text, so a state
/// requested with one token of the delegation opens with the next one.
pub fn delegated_principal(base: &str, access: Access, session: &str, label: &str) -> Principal {
    Principal {
        base: base.to_string(),
        access,
        fingerprint: fingerprint_of_delegation(base, session, access, label),
    }
}
