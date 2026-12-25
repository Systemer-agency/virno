//! Whether a person asks for a copy: the check of Cloudflare Turnstile. It is on when both keys are
//! given. A failed check does not turn a visitor away: they get the shared sample instead of a copy.

use std::time::Duration;

use serde_json::Value;
use server::config::{Env, Secret};

use crate::{SECRET_KEY, SITE_KEY};

const ADDRESS: &str = "https://challenges.cloudflare.com/turnstile/v0/siteverify";
const PATIENCE: Duration = Duration::from_secs(5);
/// The longest answer of the page the server passes on (the documented length of a token).
const LONGEST: usize = 2048;

/// The check of the answer the entry page got from Cloudflare.
#[derive(Debug, Clone)]
pub struct Check {
    pub site_key: String,
    secret: Secret,
    address: String,
}

impl Check {
    /// The keys of the environment: both or none.
    pub fn read(env: Env<'_>) -> Result<Option<Check>, String> {
        let site = env(SITE_KEY)
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty());
        let secret = secret(env)?;
        match (site, secret) {
            (None, None) => Ok(None),
            (Some(site_key), Some(secret)) => Ok(Some(Check {
                site_key,
                secret,
                address: ADDRESS.to_string(),
            })),
            (Some(_), None) | (None, Some(_)) => Err(format!(
                "{SITE_KEY} і {SECRET_KEY} задають разом: обидва ключі Cloudflare Turnstile або жодного"
            )),
        }
    }

    /// The check at another address (tests).
    #[must_use]
    pub fn at(mut self, address: &str) -> Check {
        self.address = address.to_string();
        self
    }

    /// Whether Cloudflare confirms `answer`. No answer in time is a failed check.
    pub fn passes(&self, answer: Option<&str>) -> bool {
        let Some(answer) = answer.filter(|a| !a.is_empty() && a.len() <= LONGEST) else {
            return false;
        };
        let agent: ureq::Agent = server::https::agent_config()
            .timeout_global(Some(PATIENCE))
            .build()
            .into();
        let body = agent
            .post(&self.address)
            .send_form([("secret", self.secret.expose()), ("response", answer)])
            .and_then(|mut r| r.body_mut().read_json::<Value>());
        match body {
            Ok(v) if v["success"] == true => true,
            Ok(v) => {
                tracing::info!(codes = %v["error-codes"], "перевірку Turnstile не пройдено");
                false
            }
            Err(e) => {
                tracing::warn!("Turnstile не відповів: {e}");
                false
            }
        }
    }
}

fn secret(env: Env<'_>) -> Result<Option<Secret>, String> {
    let text = crate::VARS
        .iter()
        .find(|v| v.name == SECRET_KEY)
        .map(|v| server::config::value_of(env, v))
        .transpose()?
        .flatten();
    Ok(text.and_then(|t| Secret::new(t.trim())))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    fn check(address: &str) -> Check {
        let env = |name: &str| match name {
            SITE_KEY => Some("site".to_string()),
            SECRET_KEY => Some("secret".to_string()),
            _ => None,
        };
        Check::read(&env).unwrap().unwrap().at(address)
    }

    /// A server that answers one request with `body` and gives back what it got.
    fn answers(body: &'static str) -> (String, std::thread::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/", listener.local_addr().unwrap());
        let served = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut got = String::new();
            let mut part = [0_u8; 4096];
            while !got.contains("response=") {
                let n = stream.read(&mut part).unwrap();
                got.push_str(&String::from_utf8_lossy(&part[..n]));
            }
            write!(
                stream,
                "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
            got
        });
        (address, served)
    }

    #[test]
    fn the_answer_of_the_check_decides() {
        let (address, served) = answers(r#"{"success":true}"#);
        assert!(check(&address).passes(Some("token-1")));
        let got = served.join().unwrap();
        assert!(got.contains("secret=secret") && got.contains("response=token-1"));
        let (address, served) =
            answers(r#"{"success":false,"error-codes":["timeout-or-duplicate"]}"#);
        assert!(!check(&address).passes(Some("token-1")));
        served.join().unwrap();
    }

    #[test]
    fn nobody_passes_without_an_answer_or_a_server() {
        let c = check("http://127.0.0.1:9/");
        assert!(!c.passes(None));
        assert!(!c.passes(Some("")));
        assert!(!c.passes(Some(&"x".repeat(LONGEST + 1))));
        assert!(!c.passes(Some("token")), "the check does not answer");
    }

    #[test]
    fn the_keys_go_together() {
        assert!(Check::read(&|_: &str| None).unwrap().is_none());
        let one = |name: &str| (name == SITE_KEY).then(|| "site".to_string());
        assert!(Check::read(&one).unwrap_err().contains(SECRET_KEY));
    }
}
