//! Delivers a report to the backend of the site (`POST <relay>/api/bug`). The program holds no
//! GitHub key: the backend creates the issue in its private repository. The address is a build
//! setting (`OBLIK_BUG_RELAY_URL`, compiled in with `option_env!` by the release script
//! `build.sh`); the same variable at run time overrides it (a test against a fake backend). A build
//! that names no address and has no repositories set at start ([`super::github`]) takes no reports:
//! the program sends the user to the public issues page.
//!
//! What is sent: the text the user wrote, the contact they gave, the versions of the program and
//! the system, the screen, the technical journal (`client` and `server` of the report, as the user
//! allowed in the dialog) and the screenshot, if attached. The installation id
//! (`<outbox>/install-id`, random) lets the backend limit the reports of one installation and
//! recognise a retry of the same report; it says nothing about the user.

use std::path::Path;
use std::time::Duration;

use base64::Engine as _;
use serde_json::{Value, json};

use super::github::ApiError;
use super::{Report, Source};

/// Environment variable of the address.
pub const RELAY_URL_ENV: &str = "OBLIK_BUG_RELAY_URL";
/// The address set at build time.
const BUILT_RELAY_URL: Option<&str> = option_env!("OBLIK_BUG_RELAY_URL");

/// The largest technical journal the backend accepts (its limit).
pub const MAX_LOG_BYTES: usize = 1024 * 1024;
/// The parts of the client journal left out first when it is larger.
const DROP_FIRST: [&str; 5] = ["page", "previousPage", "rpcCalls", "errors", "pendingCalls"];

const INSTALL_FILE: &str = "install-id";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelayConfig {
    /// `https://<site>/api/bug`
    pub url: String,
    pub timeout: Duration,
}

impl RelayConfig {
    /// The address from the start settings, else from the build; `None` if neither names one.
    pub fn from_env() -> Option<RelayConfig> {
        RelayConfig::with_env(&crate::config::process_value, BUILT_RELAY_URL)
    }

    pub fn with_env(
        env: &dyn Fn(&str) -> Option<String>,
        built: Option<&str>,
    ) -> Option<RelayConfig> {
        let url = env(RELAY_URL_ENV)
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
            .or_else(|| {
                built
                    .map(str::trim)
                    .filter(|v| !v.is_empty())
                    .map(str::to_string)
            })?;
        Some(RelayConfig::for_url(&url))
    }

    pub fn for_url(url: &str) -> RelayConfig {
        RelayConfig {
            url: url.trim_end_matches('/').to_string(),
            // An 8 MB screenshot over a slow line, within the 60 s of the client's call.
            timeout: Duration::from_secs(45),
        }
    }

    /// The host reports go to, shown to the user in the reason why a report waits.
    pub fn host(&self) -> &str {
        let rest = self
            .url
            .split_once("://")
            // saturate: an address without a scheme is the host and the path itself
            .map_or(self.url.as_str(), |(_, r)| r);
        // saturate: the first part of a split always exists; the address as it is otherwise
        rest.split(['/', ':']).next().unwrap_or(rest)
    }
}

/// The id of this installation, created once and kept in the outbox directory.
pub fn install_id(outbox: &Path) -> std::io::Result<String> {
    let path = outbox.join(INSTALL_FILE);
    match std::fs::read_to_string(&path) {
        Ok(s) if s.trim().len() >= 16 => return Ok(s.trim().to_string()),
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    let mut buf = [0u8; 16];
    getrandom::fill(&mut buf).map_err(|e| std::io::Error::other(e.to_string()))?;
    let id = hex::encode(buf);
    std::fs::create_dir_all(outbox)?;
    crate::paths::write_atomic(&path, id.as_bytes())?;
    Ok(id)
}

/// Text in one line: control characters become spaces (the backend refuses them).
fn line(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>()
        .trim()
        .to_string()
}

/// The journal as JSON text of at most [`MAX_LOG_BYTES`]: the largest parts of the client left
/// out, named in `omitted`.
pub fn journal(report: &Report) -> String {
    // saturate: a client part that is not an object has nothing to send
    let mut client = report.client.as_object().cloned().unwrap_or_default();
    let mut omitted: Vec<String> = Vec::new();
    loop {
        let mut v = json!({"client": client, "server": report.server});
        if !omitted.is_empty() {
            v["omitted"] = json!(omitted);
        }
        // saturate: a JSON value always serializes
        let text = serde_json::to_string(&v).unwrap_or_default();
        if text.len() <= MAX_LOG_BYTES {
            return text;
        }
        match DROP_FIRST.iter().find(|k| client.contains_key(**k)) {
            Some(k) => {
                client.remove(*k);
                omitted.push((*k).to_string());
            }
            None => {
                omitted.extend(client.keys().cloned());
                return serde_json::to_string(
                    &json!({"server": report.server, "omitted": omitted}),
                )
                // saturate: a JSON value always serializes
                .unwrap_or_default();
            }
        }
    }
}

/// The body of `POST /api/bug`.
pub fn payload(report: &Report, install: &str) -> Value {
    let server = &report.server;
    // saturate: a part of the context the server did not add is sent empty
    let s = |k: &str| server[k].as_str().unwrap_or_default().to_string();
    // saturate: a client part without a route sends an empty one
    let route: String = line(report.client["route"].as_str().unwrap_or_default())
        .chars()
        .take(300)
        .collect();
    let mut v = json!({
        "report": report.id,
        "install": install,
        "source": match report.source {
            Source::App => "APP",
            Source::Agent => "AGENT",
        },
        "title": line(&report.title),
        "description": report.description.replace(|c: char| c.is_control() && !matches!(c, '\n' | '\t'), " "),
        "contact": line(&report.contact),
        "version": s("appVersion"),
        "build": line(&s("build")),
        "os": s("os"),
        "arch": s("arch"),
        "route": route,
        "data": report.with_data,
        "log": journal(report),
    });
    if let Some(png) = &report.screenshot {
        v["screenshot"] = json!(base64::engine::general_purpose::STANDARD.encode(png));
    }
    v
}

/// Sends `report`; `Ok` means the backend has it (stored now, or already stored on a retry).
pub fn send(cfg: &RelayConfig, report: &Report, install: &str) -> Result<(), ApiError> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(cfg.timeout))
        .http_status_as_error(false)
        .user_agent(concat!("chekchek/", env!("CARGO_PKG_VERSION")))
        .build()
        .into();
    let mut response = agent
        .post(&cfg.url)
        .send_json(payload(report, install))
        .map_err(|e| ApiError {
            status: None,
            message: format!("немає зв'язку з {}: {e}", cfg.host()),
        })?;
    let status = response.status().as_u16();
    // saturate: an answer that cannot be read is an empty text, the status decides
    let text = response.body_mut().read_to_string().unwrap_or_default();
    // saturate: an answer that is not JSON is null, the status decides
    let v: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    if (200..300).contains(&status) && v["ok"] == true {
        return Ok(());
    }
    let why = match (status, v["error"].as_str()) {
        (429, _) => "забагато повідомлень, надішлемо пізніше".to_string(),
        (503, _) => "сервер повідомлень зайнятий, надішлемо пізніше".to_string(),
        (400, _) => {
            let fields: Vec<String> = v["fields"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|f| {
                    format!(
                        "{}: {}",
                        // saturate: a rejection without a field name still says why
                        f["field"].as_str().unwrap_or("?"),
                        // saturate: a refusal without a message names the field only
                        f["message"].as_str().unwrap_or("")
                    )
                })
                .collect();
            format!(
                "сервер повідомлень не прийняв повідомлення ({})",
                fields.join("; ")
            )
        }
        (s, Some(e)) => format!("сервер повідомлень відповів {s}: {e}"),
        (s, None) => format!("сервер повідомлень відповів {s}"),
    };
    Err(ApiError {
        status: Some(status),
        message: why,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_address_of_the_start_wins_over_the_build() {
        let none = |_: &str| None;
        assert_eq!(RelayConfig::with_env(&none, None), None);
        assert_eq!(RelayConfig::with_env(&none, Some(" ")), None);
        let built =
            RelayConfig::with_env(&none, Some("https://chekchek.example/api/bug/")).unwrap();
        assert_eq!(built.url, "https://chekchek.example/api/bug");
        assert_eq!(built.host(), "chekchek.example");
        let start =
            |k: &str| (k == RELAY_URL_ENV).then(|| "http://127.0.0.1:9/api/bug".to_string());
        let cfg = RelayConfig::with_env(&start, Some("https://chekchek.example/api/bug")).unwrap();
        assert_eq!(
            (cfg.url.as_str(), cfg.host()),
            ("http://127.0.0.1:9/api/bug", "127.0.0.1")
        );
    }

    #[test]
    fn the_journal_fits_the_limit_of_the_backend() {
        let mut r = Report::new("x".into(), String::new(), Source::App);
        r.client =
            json!({"route": "/a", "page": {"data": "я".repeat(MAX_LOG_BYTES)}, "errors": []});
        let text = journal(&r);
        assert!(text.len() <= MAX_LOG_BYTES);
        let v: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(v["omitted"], json!(["page"]));
        assert_eq!(v["client"]["route"], "/a");
        r.client = json!({"route": "/a"});
        assert!(!journal(&r).contains("omitted"));
    }

    #[test]
    fn the_payload_carries_what_the_person_allowed() {
        let mut r = Report::new(
            "Не\tдрукується\u{7}".into(),
            "Кроки:\n1.\u{1b}".into(),
            Source::App,
        );
        r.contact = "v@example.com".into();
        r.client = json!({"route": "/documents/x"});
        r.server = json!({"appVersion": "0.22.0", "build": "v1 2026-12-22", "os": "linux", "arch": "x86_64"});
        let v = payload(&r, "0123456789abcdef0123456789abcdef");
        assert_eq!(v["title"], "Не друкується");
        assert_eq!(v["description"], "Кроки:\n1. ");
        assert_eq!(
            (v["route"].as_str(), v["data"].as_bool()),
            (Some("/documents/x"), Some(false))
        );
        assert_eq!(v["source"], "APP");
        assert!(v.get("screenshot").is_none());
        r.screenshot = Some(b"\x89PNG".to_vec());
        assert_eq!(payload(&r, "i")["screenshot"], "iVBORw==");
    }

    #[test]
    fn the_id_of_the_installation_is_made_once() {
        let dir = tempfile::tempdir().unwrap();
        let outbox = dir.path().join("bug-reports");
        let a = install_id(&outbox).unwrap();
        assert_eq!(a.len(), 32);
        assert_eq!(install_id(&outbox).unwrap(), a);
    }
}
