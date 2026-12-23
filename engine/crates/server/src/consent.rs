//! First-start consent for a downloadable build (the archives of chekchek Community).
//!
//! Before the first screen of the program («Перший запуск»: a demo database or a new one), the user
//! reads a short notice and ticks that they understand it. The notice says that the program is in
//! active development, a version before 1.0, so the data format and functions may change; that
//! results should be checked and backups made; and that the program checks for new versions with a
//! request to GitHub (`crate::update_check`). The client owns the text and its number
//! (`consent_text.dart`). The server keeps which number was accepted (`settings.json` → `consent`),
//! so the notice is not shown again, and a new number of the text asks again.
//!
//! **Only where the build asks for it:** the `community` edition of the release script `build.sh`
//! compiles in `OBLIK_CONSENT=1`; no other build (the testers', the stand, SaaS, development) asks
//! for consent. The same variable at startup overrides the build (`1` or `0`; a driver session).
//! Only the user at the computer of `ledgerd app` is asked (the profile `desktop`, the loopback
//! with the local token): a colleague on the network works in an installation that has already been
//! accepted.

use serde::{Deserialize, Serialize};

/// The variable: `1` asks for the first-start consent, `0` does not.
pub const ENV: &str = "OBLIK_CONSENT";

/// The setting of the build (the release script `build.sh` passes it from its environment).
const BUILT: Option<&str> = option_env!("OBLIK_CONSENT");

/// Whether this process asks for consent: the startup variable, else the build.
pub fn asked(env: crate::config::Env<'_>) -> bool {
    let of = |v: &str| match v.trim() {
        "1" | "on" | "true" => Some(true),
        "0" | "off" | "false" => Some(false),
        "" => None,
        other => {
            tracing::warn!("{ENV}={other}: очікується 1 або 0; узято значення збірки");
            None
        }
    };
    env(ENV)
        .as_deref()
        .and_then(of)
        .or_else(|| BUILT.and_then(of))
        // saturate: neither startup nor the build asks for it, so there is no consent (every build
        // but the archives)
        .unwrap_or(false)
}

/// `settings.json` → `consent`: the number of the text accepted and when.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConsentRecord {
    /// The number of the notice text that the user accepted (`server.consent.set {version}`).
    pub version: u32,
    /// When (ISO 8601, UTC).
    pub accepted_at: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_start_overrides_the_build_which_asks_nothing_in_the_tests() {
        let env = |value: Option<&'static str>| {
            move |name: &str| (name == ENV).then_some(value).flatten().map(str::to_string)
        };
        assert!(asked(&env(Some("1"))));
        assert!(!asked(&env(Some("0"))));
        assert!(!asked(&env(None)));
        assert!(!asked(&env(Some("so-so"))));
    }
}
