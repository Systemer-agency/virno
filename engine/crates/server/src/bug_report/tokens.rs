//! The user's own GitHub tokens for bug reports: some testers want the issue created under their
//! own name, with their own tokens for the same repositories. The tokens are kept in `secrets.json`
//! of the data directory ([`crate::secrets`]), never in a database.
//!
//! **Each token separately.** The author of the issue is the owner of the issues token, and only of
//! it; the files go to another repository, which the user may not be invited to. So a token the
//! user gave replaces only the program's token of the same kind: a user with just an issues token
//! files issues under their own name, and the screenshots are uploaded with the program's files
//! token. A classic token with `repo` (the one that works for a collaborator) goes into both
//! fields.
//!
//! The order: the user's token, then the program's token from the process environment
//! (`OBLIK_BUG_ISSUES_TOKEN`…). No token is compiled into a build.

use serde::Serialize;

use super::github::{ApiError, CheckFailure, Github, GithubConfig, Secret, TokenKind};
use crate::secrets::{BugReportTokens, StoredToken};

/// Where a delivery token comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TokenSource {
    /// The user's own token (`secrets.json`).
    User,
    /// The program's token: the environment or the build.
    BuiltIn,
    /// No token: the reports wait in the outbox.
    None,
}

/// Where each of the two delivery tokens comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sources {
    pub issues: TokenSource,
    pub files: TokenSource,
}

impl Sources {
    /// Why a delivery failed: GitHub's message and, if it rejected the user's own token, where to
    /// fix it.
    pub fn explain(&self, e: &ApiError) -> String {
        let own = self.issues == TokenSource::User || self.files == TokenSource::User;
        if own && matches!(e.status, Some(401 | 403 | 404)) {
            format!(
                "{} (використано ваш токен: перевірте його в «Налаштування → Повідомлення про проблему»)",
                e.message
            )
        } else {
            e.message.clone()
        }
    }
}

/// `base` with the user's tokens in place of its tokens, each one separately.
pub fn effective(base: &GithubConfig, user: &BugReportTokens) -> (GithubConfig, Sources) {
    let pick = |own: &Option<StoredToken>, program: &Option<Secret>| match own
        .as_ref()
        .and_then(|t| Secret::new(t.token.clone()))
    {
        Some(s) => (Some(s), TokenSource::User),
        None => match program {
            Some(s) => (Some(s.clone()), TokenSource::BuiltIn),
            None => (None, TokenSource::None),
        },
    };
    let (issues_token, issues) = pick(&user.issues, &base.issues_token);
    let (files_token, files) = pick(&user.files, &base.files_token);
    (
        GithubConfig {
            issues_token,
            files_token,
            ..base.clone()
        },
        Sources { issues, files },
    )
}

/// One token as the settings show it: never the value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TokenInfo {
    /// What a report uses now.
    pub source: TokenSource,
    /// The user gave a token of this kind.
    pub configured: bool,
    /// The last 4 characters of the user's token.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last4: Option<String>,
    /// The GitHub login of its owner (the last successful check).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub login: Option<String>,
    /// When it was last checked (RFC 3339, UTC).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checked_at: Option<String>,
    /// What the last check found wrong.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub check_error: Option<String>,
    /// The program has its own token of this kind.
    pub built_in: bool,
}

/// The state of the tokens (`bug.token.get`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TokenState {
    /// The token that creates the issues: its owner is their author.
    pub issues: TokenInfo,
    /// The token that uploads the screenshot and `context.json`.
    pub files: TokenInfo,
    /// `owner/repo` of the issues (the configuration of this build).
    pub repo: String,
    /// `owner/repo` of the files.
    pub files_repo: String,
    /// The site of GitHub (`https://github.com`): the links of the hint.
    pub web_url: String,
    /// The login the next issue is created under, when the user's issues token was checked; `None`
    /// with the program's token.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    /// The caller may change the tokens: the computer that runs the program.
    pub can_change: bool,
}

fn info(own: &Option<StoredToken>, source: TokenSource, built_in: bool) -> TokenInfo {
    TokenInfo {
        source,
        configured: own.is_some(),
        last4: own.as_ref().map(StoredToken::last4),
        login: own.as_ref().and_then(|t| t.login.clone()),
        checked_at: own.as_ref().and_then(|t| t.checked_at.clone()),
        check_error: own.as_ref().and_then(|t| t.check_error.clone()),
        built_in,
    }
}

/// The token state: the `user` tokens laid over the program's configuration `base`.
pub fn state(base: &GithubConfig, user: &BugReportTokens, can_change: bool) -> TokenState {
    let (_, sources) = effective(base, user);
    let issues = info(&user.issues, sources.issues, base.issues_token.is_some());
    let author = (sources.issues == TokenSource::User)
        .then(|| issues.login.clone())
        .flatten();
    TokenState {
        files: info(&user.files, sources.files, base.files_token.is_some()),
        issues,
        repo: base.repo.clone(),
        files_repo: base.files_repo.clone(),
        web_url: super::github::web_url(&base.api_url),
        author,
        can_change,
    }
}

/// The result of checking one token.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TokenCheck {
    pub ok: bool,
    /// The owner of the token.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub login: Option<String>,
    /// `NETWORK`, `INVALID`, `NO_SCOPE`, `NO_REPO_ACCESS`, `FINE_GRAINED`, `READ_ONLY`,
    /// `NO_PERMISSION`, `ISSUES_DISABLED`, `GITHUB`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    /// What to fix, in Ukrainian.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// The step of the «Як створити токен» hint that fixes the problem.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step: Option<u8>,
}

impl TokenCheck {
    fn of(r: Result<String, CheckFailure>) -> TokenCheck {
        match r {
            Ok(login) => TokenCheck {
                ok: true,
                login: Some(login),
                code: None,
                message: None,
                step: None,
            },
            Err(f) => TokenCheck {
                ok: false,
                login: None,
                code: Some(f.code.to_string()),
                message: Some(f.message),
                step: f.step,
            },
        }
    }
}

/// Checks `token` of `kind` against the GitHub of `base`. It goes over the network: never call it
/// under a database mutex.
pub fn check(base: &GithubConfig, token: &str, kind: TokenKind) -> TokenCheck {
    let Some(secret) = Secret::new(token) else {
        return TokenCheck::of(Err(CheckFailure {
            code: "INVALID",
            message: "Токен порожній".into(),
            step: Some(5),
        }));
    };
    let mut cfg = base.clone();
    // The user waits for the answer: a shorter timeout than for a delivery.
    cfg.timeout = cfg.timeout.min(std::time::Duration::from_secs(10));
    TokenCheck::of(Github::new(&cfg).check_token(&secret, kind))
}

/// Writes the result of a check into the stored token (the login, when, the error).
pub fn record(stored: &mut StoredToken, result: &TokenCheck) {
    stored.checked_at = Some(crate::registry::now_rfc3339());
    if result.ok {
        stored.login.clone_from(&result.login);
        stored.check_error = None;
    } else {
        stored.check_error.clone_from(&result.message);
        // A network failure says nothing about the token: the login stays.
        if result.code.as_deref() != Some("NETWORK") {
            stored.login = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base(issues: &str, files: &str) -> GithubConfig {
        GithubConfig::for_api("http://127.0.0.1:9", issues, files)
    }

    fn own(token: &str) -> Option<StoredToken> {
        Some(StoredToken::new(token))
    }

    #[test]
    fn each_token_is_replaced_separately() {
        let program = base("ghp_PROGRAM_ISSUES_1234", "ghp_PROGRAM_FILES_12345");
        // No tokens of the user: the program's tokens.
        let (cfg, s) = effective(&program, &BugReportTokens::default());
        assert_eq!(cfg.issues_token, program.issues_token);
        assert_eq!(cfg.files_token, program.files_token);
        assert_eq!(s.issues, TokenSource::BuiltIn);
        assert_eq!(s.files, TokenSource::BuiltIn);
        // Only the issues token: the author is the user, and files go with the program's token.
        let user = BugReportTokens {
            issues: own("ghp_PERSON_ISSUES_12345"),
            files: None,
        };
        let (cfg, s) = effective(&program, &user);
        assert_eq!(cfg.issues_token, Secret::new("ghp_PERSON_ISSUES_12345"));
        assert_eq!(cfg.files_token, program.files_token);
        assert_eq!(
            (s.issues, s.files),
            (TokenSource::User, TokenSource::BuiltIn)
        );
        // Both tokens are the user's.
        let user = BugReportTokens {
            issues: own("ghp_PERSON_ISSUES_12345"),
            files: own("ghp_PERSON_FILES_123456"),
        };
        let (cfg, s) = effective(&program, &user);
        assert_eq!(cfg.files_token, Secret::new("ghp_PERSON_FILES_123456"));
        assert_eq!((s.issues, s.files), (TokenSource::User, TokenSource::User));
        // A build without tokens, and the user gave only the files token: the issues wait.
        let (cfg, s) = effective(
            &base("", ""),
            &BugReportTokens {
                issues: None,
                files: own("ghp_PERSON_FILES_123456"),
            },
        );
        assert!(!cfg.ready());
        assert_eq!((s.issues, s.files), (TokenSource::None, TokenSource::User));
    }

    #[test]
    fn the_state_never_carries_a_token() {
        let program = base("ghp_PROGRAM_ISSUES_1234", "");
        let mut t = StoredToken::new("ghp_PERSON_SECRET_abcd9876");
        t.login = Some("tester-olena".into());
        let user = BugReportTokens {
            issues: Some(t),
            files: None,
        };
        let st = state(&program, &user, true);
        let text = serde_json::to_string(&st).unwrap();
        assert!(!text.contains("SECRET"), "{text}");
        assert!(!text.contains("PROGRAM"), "{text}");
        assert_eq!(st.issues.last4.as_deref(), Some("9876"));
        assert_eq!(st.author.as_deref(), Some("tester-olena"));
        assert!(st.issues.built_in && !st.files.built_in);
        assert_eq!(st.files.source, TokenSource::None);
        assert_eq!(st.repo, crate::bug_report::github::EXAMPLE_REPO);
        // The program's token: no author is known.
        let st = state(&program, &BugReportTokens::default(), false);
        assert_eq!(st.author, None);
        assert_eq!(st.issues.source, TokenSource::BuiltIn);
    }

    #[test]
    fn a_refusal_of_the_own_token_says_where_to_fix_it() {
        let e = ApiError {
            status: Some(401),
            message: "GitHub відповів 401: Bad credentials".into(),
        };
        let own = Sources {
            issues: TokenSource::User,
            files: TokenSource::BuiltIn,
        };
        assert!(own.explain(&e).contains("ваш токен"));
        let program = Sources {
            issues: TokenSource::BuiltIn,
            files: TokenSource::BuiltIn,
        };
        assert_eq!(program.explain(&e), e.message);
    }

    #[test]
    fn a_check_is_recorded_without_the_token() {
        let mut t = StoredToken::new("ghp_PERSON_SECRET_abcd9876");
        record(
            &mut t,
            &TokenCheck {
                ok: true,
                login: Some("tester-olena".into()),
                code: None,
                message: None,
                step: None,
            },
        );
        assert_eq!(t.login.as_deref(), Some("tester-olena"));
        assert!(t.checked_at.is_some() && t.check_error.is_none());
        let network = TokenCheck {
            ok: false,
            login: None,
            code: Some("NETWORK".into()),
            message: Some("немає зв'язку".into()),
            step: None,
        };
        record(&mut t, &network);
        assert_eq!(t.login.as_deref(), Some("tester-olena"));
        record(
            &mut t,
            &TokenCheck {
                code: Some("INVALID".into()),
                ..network
            },
        );
        assert_eq!(t.login, None);
        assert_eq!(t.check_error.as_deref(), Some("немає зв'язку"));
    }
}
