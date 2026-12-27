//! The calls of monobank acquiring for a regular payment and the signature of its webhooks.
//! <https://monobank.ua/api-docs/acquiring/methods/subscription>
//!
//! Amounts are in kopecks, the currency is the hryvnia (980).

use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use ring::signature::{ECDSA_P256_SHA256_ASN1, UnparsedPublicKey};
use serde_json::{Value, json};
use server::config::Secret;

use crate::{Moment, web};

const ADDRESS: &str = "https://api.monobank.ua";
const PATIENCE: Duration = Duration::from_secs(15);
const HRYVNIA: i32 = 980;
const MONTH: &str = "1m";
/// How long the payment page of the bank may be paid (`validity`).
pub const PAGE_LIFE: Moment = crate::HOUR;
/// A new key is asked for at most this often: anybody may send a request with a wrong signature.
const KEY_PAUSE: Duration = Duration::from_secs(60);

#[derive(Debug, PartialEq, Eq)]
pub enum BankError {
    /// The bank does not know this subscription (404).
    NotFound,
    /// The bank refused, with its status and code.
    Refused(String),
    /// No answer, or one that cannot be read.
    Silent(String),
}

impl std::fmt::Display for BankError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BankError::NotFound => f.write_str("банк не знає такої підписки"),
            BankError::Refused(why) => write!(f, "банк відмовив: {why}"),
            BankError::Silent(why) => write!(f, "банк не відповів: {why}"),
        }
    }
}

/// A new payment page.
#[derive(Debug, PartialEq, Eq)]
pub struct Page {
    pub subscription: String,
    pub address: String,
}

/// What the bank says about a subscription.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Report {
    /// No more charges.
    pub cancelled: bool,
    pub paid: i64,
    pub failed: i64,
    /// The last successful charge.
    pub last_paid: Option<Moment>,
}

pub struct Bank {
    token: Secret,
    address: String,
    agent: ureq::Agent,
    key: Mutex<Option<(Instant, Vec<u8>)>>,
}

impl Bank {
    pub fn new(token: Secret) -> Bank {
        Bank {
            token,
            address: ADDRESS.to_string(),
            agent: server::https::agent_config()
                .timeout_global(Some(PATIENCE))
                .http_status_as_error(false)
                .build()
                .into(),
            key: Mutex::new(None),
        }
    }

    /// The bank at another address (tests).
    #[must_use]
    pub fn at(mut self, address: &str) -> Bank {
        self.address = address.to_string();
        self
    }

    fn answer(
        got: Result<ureq::http::Response<ureq::Body>, ureq::Error>,
    ) -> Result<Value, BankError> {
        let mut response = got.map_err(|e| BankError::Silent(e.to_string()))?;
        let status = response.status().as_u16();
        let text = response
            .body_mut()
            .read_to_string()
            .map_err(|e| BankError::Silent(e.to_string()))?;
        match status {
            // `remove` and `edit` answer with an empty body
            200 if text.trim().is_empty() => Ok(Value::Null),
            200 => serde_json::from_str(&text).map_err(|e| BankError::Silent(e.to_string())),
            404 => Err(BankError::NotFound),
            _ => {
                // saturate: an answer without a code is told by its status alone
                let body: Value = serde_json::from_str(&text).unwrap_or_default();
                Err(BankError::Refused(format!(
                    "{status} {} {}",
                    body["errCode"].as_str().unwrap_or("-"),
                    body["errText"].as_str().unwrap_or("-"),
                )))
            }
        }
    }

    fn post(&self, method: &str, body: &Value) -> Result<Value, BankError> {
        Self::answer(
            self.agent
                .post(format!("{}/api/merchant/{method}", self.address))
                .header("X-Token", self.token.expose())
                .send_json(body),
        )
    }

    fn get(&self, method: &str, query: &[(&str, &str)]) -> Result<Value, BankError> {
        let request = self
            .agent
            .get(format!("{}/api/merchant/{method}", self.address))
            .header("X-Token", self.token.expose())
            .query_pairs(query.iter().copied());
        Self::answer(request.call())
    }

    /// Opens a payment page: the client pays the first month there, and the bank charges the same
    /// amount every month. `key` is the one of the client, in the addresses the bank calls back.
    pub fn create(&self, amount: i64, site: &str, key: &str) -> Result<Page, BankError> {
        let hook = format!("{site}{}/{key}", web::HOOK);
        let made = self.post(
            "subscription/create",
            &json!({
                "amount": amount,
                "ccy": HRYVNIA,
                "interval": MONTH,
                "validity": PAGE_LIFE,
                "redirectUrl": web::client_page(site, key),
                "webHookUrls": {"chargeUrl": hook, "statusUrl": hook},
            }),
        )?;
        let text = |name: &str| {
            made[name]
                .as_str()
                .filter(|t| !t.is_empty())
                .map(str::to_string)
                .ok_or_else(|| BankError::Silent(format!("у відповіді немає {name}")))
        };
        let page = Page {
            subscription: text("subscriptionId")?,
            address: text("pageUrl")?,
        };
        if !page.address.starts_with("https://") {
            return Err(BankError::Silent("адреса сторінки оплати не https".into()));
        }
        Ok(page)
    }

    /// The state of a subscription and its charges since `from`.
    pub fn report(&self, subscription: &str, from: Moment) -> Result<Report, BankError> {
        let id = ("subscriptionId", subscription);
        let status = self.get("subscription/status", &[id])?;
        let from = chrono::DateTime::from_timestamp(from, 0)
            .ok_or_else(|| BankError::Silent("хибний час".into()))?
            .to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
        let charges = self.get(
            "subscription/payments",
            &[id, ("dateFrom", &from), ("limit", "100")],
        )?;
        let count = |name: &str| {
            status["summary"][name]
                .as_i64()
                .ok_or_else(|| BankError::Silent(format!("у відповіді немає summary.{name}")))
        };
        let mut last_paid = None;
        // an empty list may come without the field
        for charge in charges["payments"].as_array().into_iter().flatten() {
            if charge["status"] == "success" {
                let at = charge["chargedAt"]
                    .as_str()
                    .and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok())
                    .ok_or_else(|| BankError::Silent("списання без часу".into()))?;
                last_paid = last_paid.max(Some(at.timestamp()));
            }
        }
        Ok(Report {
            cancelled: status["status"] == "cancelled",
            paid: count("totalPaid")?,
            failed: count("totalFailed")?,
            last_paid,
        })
    }

    /// Withdraws a page nobody has paid.
    pub fn remove(&self, subscription: &str) -> Result<(), BankError> {
        self.post(
            "subscription/remove",
            &json!({"subscriptionId": subscription}),
        )
        .map(|_| ())
    }

    /// Stops the charges; what was paid stays paid.
    pub fn cancel(&self, subscription: &str) -> Result<(), BankError> {
        self.post(
            "subscription/edit",
            &json!({"subscriptionId": subscription, "action": "cancel"}),
        )
        .map(|_| ())
    }

    /// Whether the bank signed `body` (the header `X-Sign`). The key is kept; when a signature does
    /// not fit, it is asked for again, because the bank may have changed it.
    pub fn signed(&self, body: &[u8], sign: &str) -> bool {
        let Ok(sign) = STANDARD.decode(sign.trim()) else {
            return false;
        };
        let mut key = self.key.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((read_at, known)) = key.as_ref() {
            if fits(known, body, &sign) {
                return true;
            }
            if read_at.elapsed() < KEY_PAUSE {
                return false;
            }
        }
        match self.get("pubkey", &[]).map(|v| point(&v["key"])) {
            Ok(Some(new)) => {
                let good = fits(&new, body, &sign);
                *key = Some((Instant::now(), new));
                good
            }
            Ok(None) => {
                tracing::error!("ключ банку не прочитано: невідомий вигляд");
                false
            }
            Err(e) => {
                tracing::warn!("ключ банку: {e}");
                false
            }
        }
    }
}

/// ECDSA on P-256 with SHA-256, the signature in DER.
fn fits(point: &[u8], body: &[u8], sign: &[u8]) -> bool {
    UnparsedPublicKey::new(&ECDSA_P256_SHA256_ASN1, point)
        .verify(body, sign)
        .is_ok()
}

/// The point of the key of the bank: base64 of a PEM file with an X.509 key of the curve P-256.
fn point(key: &Value) -> Option<Vec<u8>> {
    /// `SEQUENCE { SEQUENCE { ecPublicKey, prime256v1 }, BIT STRING`: the 65 bytes of an
    /// uncompressed point follow.
    const HEAD: &[u8] = &[
        0x30, 0x59, 0x30, 0x13, 0x06, 0x07, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01, 0x06, 0x08,
        0x2a, 0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07, 0x03, 0x42, 0x00,
    ];
    let pem = String::from_utf8(STANDARD.decode(key.as_str()?.trim()).ok()?).ok()?;
    let inside: String = pem
        .lines()
        .filter(|l| !l.starts_with("-----"))
        .map(str::trim)
        .collect();
    let der = STANDARD.decode(inside).ok()?;
    let point = der.strip_prefix(HEAD)?;
    (point.len() == 65).then(|| point.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A key of this form, made with `openssl ecparam -name prime256v1 -genkey`, and a signature
    /// `openssl dgst -sha256 -sign` made with it: the check agrees with another program.
    #[test]
    fn a_signature_of_openssl_fits() {
        let key: Value = serde_json::from_str(include_str!("../testdata/pubkey.json")).unwrap();
        let point = point(&key["key"]).unwrap();
        let body = include_bytes!("../testdata/webhook.json");
        let sign = STANDARD
            .decode(include_str!("../testdata/webhook.sign").trim())
            .unwrap();
        assert!(fits(&point, body, &sign));
        assert!(!fits(&point, b"{}", &sign));
    }

    #[test]
    fn a_key_of_another_form_is_refused() {
        assert_eq!(point(&json!("not base64!")), None);
        assert_eq!(
            point(&json!(STANDARD.encode("-----BEGIN X-----\nAAAA\n"))),
            None
        );
        assert_eq!(point(&Value::Null), None);
    }
}
