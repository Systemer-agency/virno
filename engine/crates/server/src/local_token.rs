//! The access token of `ledgerd app`'s local clients (engine/docs/help/19-admin.md, «Безпека»).
//!
//! `ledgerd app` listens on the loopback of the accountant's computer, where the loopback is «this
//! computer» (`crate::profile`): the user who runs the program may stop it, give the first password
//! to a user who has none, set the first password of the server administrator, see the bug report
//! tokens, change network access and learn the program's paths. Every process on the machine can
//! reach the loopback, including another OS user's, so the loopback alone no longer proves that. A
//! request is from «this computer» only if it also carries this token in the [`HEADER`] header
//! ([`admits`]). Without it the loopback is an address like any other ([`crate::Peer`]): without a
//! session it gets only the login screen (the lists of databases and users, `auth.login`,
//! `auth.status.get`, a problem report, the API description), the same as a colleague on the local
//! network.
//!
//! * **Where it lives.** `localToken` in `secrets.json` in the data directory (`0600` on Unix, the
//!   ACL of `%LOCALAPPDATA%` on Windows; `crate::secrets`). It is created on the first start
//!   ([`load_or_create`]) and stays the same after a restart, so a browser tab that has it keeps
//!   working. To get a new one, remove the `localToken` field from the file and restart the
//!   program. If the file cannot be read, the token exists only for this process (`ledgerd app`
//!   still starts, but a second start cannot open the browser with it).
//! * **Who gets it.** Only someone who can read the OS user's data directory:
//!   - the desktop client window, which starts `ledgerd app --exit-with-stdin` and reads the JSON
//!     line on its stdout: `{"event":"listening"|"alreadyRunning","url":…,"localToken":…}`;
//!   - the browser that `ledgerd app` opens: the URL carries `?localToken=…` ([`open_url`]); the
//!     web client stores it in the origin's local storage and removes it from the address bar, so a
//!     tab opened later from a bookmark finds it there;
//!   - a second start of `ledgerd app`, which reads it from the file ([`load`]) and opens the
//!     browser the same way.
//!
//!   The token never goes into the log, an RPC response, the server journal or a problem report.
//!   The `ledgerd app` console shows the URL with it only when the browser could not be opened.
//! * **Agents** do not need it: an agent works with its own token (`user.agentToken.*`, shown by
//!   «Підключити агента» together with the address), a session of its user, and an agent never has
//!   «this computer» rights (`x-agent: NEVER` on the server actions).
//! * **Other profiles.** `ledgerd serve --data-dir` (profile `server`) never treats the loopback as
//!   this computer, token or not. `ledgerd serve --db` (profile `single`, used for development and
//!   scripts) has no token: its loopback is this computer, and it requires login unless
//!   `--auth optional` is given.
//! * **What remains.** A process of the same OS user can read `secrets.json` (and the databases
//!   themselves): the token does not separate it from the user, as no local secret does. On Linux,
//!   other users of the machine can see the token on the command line of a browser started with the
//!   URL (`/proc/<pid>/cmdline`) while that browser runs; Windows does not show the command line of
//!   another user's process.

use std::path::Path;

use axum::http::HeaderMap;
use serde::{Deserialize, Serialize};
use subtle::ConstantTimeEq;

use crate::secrets::{Secrets, lock};

/// The header of a request that carries the token.
pub const HEADER: &str = "x-oblik-local-token";
/// The query parameter of the URL the browser is opened with (`?localToken=…`).
pub const QUERY: &str = "localToken";
/// The shortest token taken from the file: 32 random bytes are 43 characters of base64url.
const MIN_LEN: usize = 43;
/// The longest one: a header is bounded, a token is short.
const MAX_LEN: usize = 128;

/// The access token of the local clients: its `Debug` prints `***`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
#[repr(transparent)]
pub struct LocalToken(String);

impl std::fmt::Debug for LocalToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("***")
    }
}

impl LocalToken {
    /// A new token: 32 random bytes, base64url without padding.
    pub fn generate() -> std::io::Result<LocalToken> {
        use base64::Engine as _;
        let mut bytes = [0u8; 32];
        getrandom::fill(&mut bytes).map_err(|e| {
            std::io::Error::other(format!("генератор випадкових чисел недоступний: {e}"))
        })?;
        Ok(LocalToken(
            base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes),
        ))
    }

    /// Parses `text` as a token if it is one: [`MIN_LEN`]–[`MAX_LEN`] base64url characters (what
    /// [`LocalToken::generate`] produces and a URL carries without escaping).
    pub fn parse(text: &str) -> Option<LocalToken> {
        let ok = (MIN_LEN..=MAX_LEN).contains(&text.len())
            && text
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
        ok.then(|| LocalToken(text.to_string()))
    }

    /// The token text, only for handing it over: in the stdout line and the browser URL.
    pub fn expose(&self) -> &str {
        &self.0
    }

    /// Whether `presented` is this token (compared in constant time).
    pub fn admits(&self, presented: &str) -> bool {
        let (a, b) = (self.0.as_bytes(), presented.as_bytes());
        a.len() == b.len() && bool::from(a.ct_eq(b))
    }
}

/// Whether a request with `headers` is from «this computer» as far as the token is concerned:
/// always if the server has no token (`expected` is `None`: `serve --db`, a test); otherwise only
/// if [`HEADER`] carries it.
pub fn admits(expected: Option<&LocalToken>, headers: &HeaderMap) -> bool {
    let Some(expected) = expected else {
        return true;
    };
    headers
        .get(HEADER)
        // saturate: a header that is not visible ASCII is no token
        .and_then(|v| v.to_str().ok())
        .is_some_and(|t| expected.admits(t.trim()))
}

/// The token in `secrets.json` at `path`. The first start writes one under the file lock
/// (`crate::secrets::lock`), so a second start at the same moment gets the same token. A field that
/// is not a valid token is replaced.
pub fn load_or_create(path: &Path) -> std::io::Result<LocalToken> {
    let _locked = lock(path)?;
    let mut secrets = Secrets::load(path)?;
    if let Some(token) = secrets
        .local_token
        .as_ref()
        .and_then(|t| LocalToken::parse(t.expose()))
    {
        return Ok(token);
    }
    let token = LocalToken::generate()?;
    secrets.local_token = Some(token.clone());
    secrets.save(path)?;
    Ok(token)
}

/// The token in `secrets.json` at `path` as it is; it never writes (for a second start of
/// `ledgerd app`, where a token made now would not match the running instance's). `None` if there
/// is no file or no token, or the file cannot be read.
pub fn load(path: &Path) -> Option<LocalToken> {
    match Secrets::load(path) {
        Ok(s) => s.local_token.and_then(|t| LocalToken::parse(t.expose())),
        Err(e) => {
            tracing::warn!("токен доступу локальних клієнтів не прочитано: {e}");
            None
        }
    }
}

/// The token of the `ledgerd app` whose data directory holds `secrets.json` at `path`: the one in
/// the file ([`load_or_create`]) or, if the file cannot be read or written, one for this process
/// only, with a warning (the program still starts, but a second start opens the browser without
/// it).
pub fn for_app(path: &Path) -> std::io::Result<LocalToken> {
    match load_or_create(path) {
        Ok(token) => Ok(token),
        Err(e) => {
            tracing::warn!(
                "токен доступу локальних клієнтів не збережено в secrets.json ({e}): діє до зупинки програми"
            );
            LocalToken::generate()
        }
    }
}

/// The address the browser is opened with: `url` (`http://127.0.0.1:<port>/`) and the token in
/// [`QUERY`] (base64url needs no escaping).
pub fn open_url(url: &str, token: &LocalToken) -> String {
    [url, "?", QUERY, "=", token.expose()].concat()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn headers(value: Option<&str>) -> HeaderMap {
        let mut h = HeaderMap::new();
        if let Some(v) = value {
            h.insert(HEADER, v.parse().unwrap());
        }
        h
    }

    #[test]
    fn the_token_is_kept_and_never_shown() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(crate::secrets::SECRETS_FILE);
        assert_eq!(load(&path), None, "no file — no token");
        let first = load_or_create(&path).unwrap();
        assert_eq!(first.expose().len(), MIN_LEN);
        assert_eq!(
            load_or_create(&path).unwrap(),
            first,
            "the same after a restart"
        );
        assert_eq!(load(&path), Some(first.clone()));
        assert_eq!(format!("{first:?}"), "***");
        let secrets = Secrets::load(&path).unwrap();
        assert_eq!(format!("{secrets:?}").matches(first.expose()).count(), 0);
        // The file's other secrets are kept.
        assert!(secrets.signing_keys.is_empty());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
    }

    #[test]
    fn a_field_that_is_no_token_is_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(crate::secrets::SECRETS_FILE);
        std::fs::write(&path, r#"{"schema":1,"localToken":"коротко"}"#).unwrap();
        assert_eq!(load(&path), None);
        let made = load_or_create(&path).unwrap();
        assert!(LocalToken::parse(made.expose()).is_some());
        assert_eq!(load(&path), Some(made));
    }

    #[test]
    fn only_the_token_itself_admits() {
        let token = LocalToken::generate().unwrap();
        let other = LocalToken::generate().unwrap();
        assert!(admits(None, &headers(None)), "a server without a token");
        assert!(admits(Some(&token), &headers(Some(token.expose()))));
        assert!(admits(
            Some(&token),
            &headers(Some(&format!(" {} ", token.expose())))
        ));
        assert!(!admits(Some(&token), &headers(None)));
        assert!(!admits(Some(&token), &headers(Some(""))));
        assert!(!admits(Some(&token), &headers(Some(other.expose()))));
        let prefix = &token.expose()[..MIN_LEN - 1];
        assert!(!admits(Some(&token), &headers(Some(prefix))));
        assert_eq!(LocalToken::parse("a b"), None);
        assert_eq!(LocalToken::parse(&"a".repeat(MAX_LEN + 1)), None);
    }

    #[test]
    fn the_browser_opens_with_the_token_in_the_address() {
        let token = LocalToken::parse(&"A".repeat(MIN_LEN)).unwrap();
        assert_eq!(
            open_url("http://127.0.0.1:17380/", &token),
            format!("http://127.0.0.1:17380/?localToken={}", "A".repeat(MIN_LEN))
        );
    }
}
