//! Server-level `bug.*` methods: problem reports and, where the server delivers them to GitHub
//! itself (`crate::bug_report::Delivery::Github`), the user's own GitHub tokens.
//!
//! The tokens are a setting of the program's user, not of a database (`crate::secrets`). Only a
//! person can change them (`x-agent: NEVER`, the effect `ADMIN` / `EXTERNAL`: an agent token gets
//! 1007), and only on the computer that runs the program. In `ledgerd app` that is the owner of the
//! data directory; in `ledgerd serve` it is the server administrator (the tokens belong to the
//! server instance, and every report from its users is sent under them). A colleague over the
//! network only sees the state. No response, log line or event carries a token: the state gives its
//! last 4 characters and the login of its owner.

pub mod report;
pub mod token_check;
pub mod token_get;
pub mod token_reset;
pub mod token_set;

use std::path::PathBuf;
use std::sync::Arc;

use engine::Error;
use serde_json::{Value, json};

use crate::bug_report::Reporter;
use crate::bug_report::github::TokenKind;
use crate::bug_report::tokens::{self, TokenCheck, TokenState};
use crate::secrets::{BugReportTokens, Secrets};
use crate::usecases::Ctx;

/// The labels of the token fields.
pub const TOKEN_LABELS: &[(&str, &str)] = &[
    ("issuesToken", "Токен для повідомлень"),
    ("filesToken", "Токен для файлів"),
];

/// This server's outbox that delivers to GitHub, or an error: [`reports_off`], or, if reports go to
/// the site backend, an error saying the user needs no token.
pub(crate) fn reporter(ctx: &Ctx<'_>) -> Result<Arc<Reporter>, Error> {
    let r = ctx.services().bug_reports().ok_or_else(reports_off)?;
    github_of(&r)?;
    Ok(r)
}

/// The configuration of GitHub of `r`, or the refusal of the reports that go to the backend.
pub(crate) fn github_of(r: &Reporter) -> Result<&crate::bug_report::GithubConfig, Error> {
    r.github().ok_or_else(|| {
        Error::business(
            "Повідомлення цієї програми йдуть через сервер chekchek: власні токени GitHub не потрібні",
        )
    })
}

/// The error of a server without an outbox, because the build names no report repository (the open
/// build, `crate::bug_report::github`): the user describes the problem on the public issues page,
/// the same one the client opens (`system.info.get` `issuesUrl`).
pub(crate) fn reports_off() -> Error {
    Error::business(format!(
        "Ця збірка програми не надсилає повідомлень про проблему: опишіть проблему на сторінці {}",
        crate::issues_url()
    ))
}

/// `secrets.json` of the reporter or an error.
pub(crate) fn secrets_file(r: &Reporter) -> Result<PathBuf, Error> {
    r.user_tokens_file()
        .map(PathBuf::from)
        .ok_or_else(|| Error::business("На цьому сервері власні токени звітів не підтримуються"))
}

/// Whether the caller is the computer that runs the program, by the server's single rule
/// ([`Ctx::is_this_computer`]): a loopback request, and only where loopback means «this computer»
/// (`crate::profile`: not in `ledgerd serve --data-dir`, where every request through a local proxy
/// would qualify).
pub(crate) fn is_this_computer(ctx: &Ctx<'_>) -> bool {
    ctx.is_this_computer()
}

/// Whether the server accepts a problem report from this caller **without a login** (otherwise the
/// login screen explains that): where login is not required (every request runs as «Система») and
/// the request comes from this computer ([`Ctx::is_this_computer`]: the login screen of
/// `ledgerd app`). Over the network an anonymous caller could file issues with the program's
/// tokens, so a network server (`ledgerd serve --data-dir`, the stand) accepts a report only after
/// login.
///
/// This is the single rule for `bug.report`, `bug.token.get` and `auth.status.get`
/// (`bugReportWithoutLogin`, which also requires the outbox: [`reports_without_login`]): the login
/// screen offers the report only if the server accepts it.
pub(crate) fn takes_without_login(ctx: &Ctx<'_>) -> bool {
    ctx.services().auth.mode() != crate::auth::AuthMode::Required || ctx.is_this_computer()
}

/// The value the login screen reads (`auth.status.get` `bugReportWithoutLogin`): the server has an
/// outbox and accepts this caller's report without a login ([`takes_without_login`]).
pub(crate) fn reports_without_login(ctx: &Ctx<'_>) -> bool {
    ctx.services().bug_reports().is_some() && takes_without_login(ctx)
}

/// Rejects a caller without a login whose report the server does not accept
/// ([`takes_without_login`]), with 1007 like any method that requires login.
pub(crate) fn require_login_or_taken(ctx: &Ctx<'_>) -> Result<(), Error> {
    if ctx.who().is_none() && !takes_without_login(ctx) {
        return Err(crate::auth::not_logged_in());
    }
    Ok(())
}

/// Only the computer that runs the program changes the tokens (and checks them: the check
/// sends a token to GitHub).
pub(crate) fn require_local(ctx: &Ctx<'_>) -> Result<(), Error> {
    if is_this_computer(ctx) {
        Ok(())
    } else {
        Err(Error::business(
            "Токени повідомлень про проблему змінюють лише на комп'ютері, де запущено програму",
        ))
    }
}

/// The lock of a change of `secrets.json` (held from its load to its save).
pub(crate) fn lock(path: &std::path::Path) -> Result<crate::secrets::SecretsLock, Error> {
    crate::secrets::lock(path).map_err(|e| {
        Error::internal(format!(
            "{} не заблоковано: {e}",
            crate::secrets::SECRETS_FILE
        ))
    })
}

pub(crate) fn load(path: &std::path::Path) -> Result<Secrets, Error> {
    Secrets::load(path).map_err(|e| {
        Error::business(format!(
            "Не вдалося прочитати власні токени: {e}. Скиньте їх до вбудованих і вкажіть знову"
        ))
    })
}

pub(crate) fn save(path: &std::path::Path, s: &Secrets) -> Result<(), Error> {
    s.save(path)
        .map_err(|e| Error::internal(format!("{} не записано: {e}", crate::secrets::SECRETS_FILE)))
}

/// The state for this caller.
pub(crate) fn state_of(
    ctx: &Ctx<'_>,
    r: &Reporter,
    user: &BugReportTokens,
) -> Result<TokenState, Error> {
    Ok(tokens::state(github_of(r)?, user, is_this_computer(ctx)))
}

/// Records the event «Змінено токени звітів про проблему» in the journal of the session's database:
/// where each token now comes from, never its value.
pub(crate) fn audit(ctx: &mut Ctx<'_>, method: &str, state: &TokenState) -> Result<(), Error> {
    // saturate: a token source is a plain enum that always serializes
    let source = |s: tokens::TokenSource| serde_json::to_value(s).unwrap_or(Value::Null);
    let details =
        json!({"issues": source(state.issues.source), "files": source(state.files.source)});
    tracing::info!(
        method,
        issues = ?state.issues.source,
        files = ?state.files.source,
        "змінено токени повідомлень про проблему"
    );
    match ctx.who().cloned() {
        Some(s) => {
            let base = s.base.clone();
            let method = method.to_string();
            let app = ctx.app();
            ctx.with_base(&base, |conn| {
                app.write_base_event(conn, &s.actor(), &method, "BUG_TOKENS", details)
            })?;
        }
        // `ledgerd serve` without login: its single database, as «Система»
        None if !ctx.services().is_app_mode() => {
            let app = ctx.app();
            ctx.with_base(crate::auth::SINGLE_BASE, |conn| {
                app.write_base_event(conn, engine::Actor::system(), method, "BUG_TOKENS", details)
            })?;
        }
        None => {}
    }
    // A server action: the tokens belong to the installation.
    if let Ok(dir) = ctx.services().bases() {
        dir.record(
            &crate::catalog::journal::Event::of_call(
                crate::catalog::journal::Action::BugTokensChanged,
                ctx.caller(),
                ctx.who(),
            )
            .details(
                json!({"method": method, "issues": source(state.issues.source),
                            "files": source(state.files.source)}),
            ),
        );
    }
    Ok(())
}

/// The answer of `bug.token.set` and `bug.token.check`: the state and the checks made.
#[derive(Debug, Clone, serde::Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TokenCheckOutput {
    pub state: TokenState,
    /// The result of checking the token for issues (present if it was checked).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub issues: Option<TokenCheck>,
    /// The result of checking the token for files.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub files: Option<TokenCheck>,
}

/// Checks the saved tokens of `kinds` (network work: after the call, without any database mutex)
/// and records the results in `secrets.json`, only for a token that is still the one checked, so a
/// token saved meanwhile is never marked with another token's result.
pub(crate) fn check_saved(
    r: &Reporter,
    path: &std::path::Path,
    kinds: &[TokenKind],
    can_change: bool,
) -> Result<TokenCheckOutput, Error> {
    let before = load(path)?;
    let mut results: Vec<(TokenKind, String, TokenCheck)> = Vec::new();
    for &kind in kinds {
        let stored = match kind {
            TokenKind::Issues => &before.bug_report.issues,
            TokenKind::Files => &before.bug_report.files,
        };
        if let Some(t) = stored {
            results.push((
                kind,
                t.token.clone(),
                tokens::check(github_of(r)?, &t.token, kind),
            ));
        }
    }
    // The network check above runs without the lock; the record of its results is a change.
    let _locked = lock(path)?;
    let mut now = load(path)?;
    for (kind, token, result) in &results {
        let slot = match kind {
            TokenKind::Issues => &mut now.bug_report.issues,
            TokenKind::Files => &mut now.bug_report.files,
        };
        if let Some(t) = slot.as_mut().filter(|t| &t.token == token) {
            tokens::record(t, result);
        }
    }
    save(path, &now)?;
    let pick = |k: TokenKind| {
        results
            .iter()
            .find(|(kind, _, _)| *kind == k)
            .map(|(_, _, c)| c.clone())
    };
    Ok(TokenCheckOutput {
        state: tokens::state(github_of(r)?, &now.bug_report, can_change),
        issues: pick(TokenKind::Issues),
        files: pick(TokenKind::Files),
    })
}

/// A token from the input; `None` if it is absent or empty.
pub(crate) fn given(v: Option<String>) -> Option<String> {
    v.map(|t| t.trim().to_string()).filter(|t| !t.is_empty())
}
