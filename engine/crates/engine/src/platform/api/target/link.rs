//! The link to a target: the only client route the server knows. `<address of the server>` +
//! [`link`] opens the screen in the browser, where the client decodes the target and goes to its
//! own route.
//!
//! The encoding is fixed, so a link stays valid as long as its target does: `t` is the target's
//! JSON ([`Target::to_json`]: `kind` first, the fields in the order of the type, the unset ones
//! left out, the params of a report by name) in UTF-8, as base64url without padding (RFC 4648 §5:
//! `A–Z a–z 0–9 - _`, nothing to escape in a URL). The same target gives the same link.

use base64::Engine as _;
use base64::engine::general_purpose::{URL_SAFE, URL_SAFE_NO_PAD};
use serde_json::Value;

use super::Target;
use crate::app::App;
use crate::error::FieldError;

/// The route of the client that opens a target (hash routing of the web client).
pub const ROUTE: &str = "/#/open";

/// The query parameter of the route that holds the target.
pub const PARAM: &str = "t";

/// `t` of a target.
pub fn encode(target: &Target) -> String {
    URL_SAFE_NO_PAD.encode(target.to_json().to_string())
}

/// The link of a target relative to the address of the server: `/#/open?t=<t>`.
pub fn link(target: &Target) -> String {
    [ROUTE, "?", PARAM, "=", &encode(target)].concat()
}

/// The target of `t` (with or without the padding `=`), with the problems of
/// [`Target::parse`].
pub fn decode(t: &str, app: &App) -> Result<Target, Vec<FieldError>> {
    let bytes = URL_SAFE_NO_PAD
        .decode(t.trim_end_matches('='))
        .or_else(|_| URL_SAFE.decode(t))
        .map_err(|_| vec![FieldError::new(PARAM, "Не base64url")])?;
    let value: Value =
        serde_json::from_slice(&bytes).map_err(|_| vec![FieldError::new(PARAM, "Не JSON цілі")])?;
    Target::parse(&value, app)
}

#[cfg(test)]
mod tests {
    use super::super::Kind;
    use super::super::tests::full;
    use super::*;
    use crate::testing::TestApp;

    #[test]
    fn a_link_comes_back_to_its_target() {
        let app = TestApp::new().app;
        for kind in Kind::ALL {
            for t in full(kind) {
                let l = link(&t);
                let code = l.strip_prefix("/#/open?t=").expect("the route");
                assert!(
                    code.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'),
                    "{l}"
                );
                assert_eq!(decode(code, &app), Ok(t.clone()), "{l}");
                // with the padding too
                let padded = format!("{code}{}", "=".repeat((4 - code.len() % 4) % 4));
                assert_eq!(decode(&padded, &app), Ok(t.clone()), "{padded}");
            }
        }
    }

    #[test]
    fn the_encoding_is_fixed() {
        // Links an agent gave a user yesterday must open today: a change here changes the contract
        // with the client.
        assert_eq!(
            link(&Target::Dashboard),
            "/#/open?t=eyJraW5kIjoiREFTSEJPQVJEIn0"
        );
        assert_eq!(
            encode(&Target::Report {
                code: "trial_balance".into(),
                params: Some(std::collections::BTreeMap::from([
                    ("to".to_string(), serde_json::json!("2026-10-31")),
                    ("from".to_string(), serde_json::json!("2026-10-01")),
                ])),
                run: true,
            }),
            URL_SAFE_NO_PAD.encode(
                r#"{"kind":"REPORT","code":"trial_balance","params":{"from":"2026-10-01","to":"2026-10-31"},"run":true}"#
            )
        );
    }

    #[test]
    fn a_broken_link_says_why() {
        let app = TestApp::new().app;
        assert_eq!(decode("%%%", &app).unwrap_err()[0].message, "Не base64url");
        assert_eq!(
            decode(&URL_SAFE_NO_PAD.encode("{"), &app).unwrap_err()[0].message,
            "Не JSON цілі"
        );
        let e = decode(&URL_SAFE_NO_PAD.encode(r#"{"kind":"X"}"#), &app).unwrap_err();
        assert_eq!(e[0].field, "kind");
    }
}
