//! The GitHub REST API for bug reports: files go to the attachments repository (Contents API,
//! `PUT /repos/{owner}/{repo}/contents/{path}`), and the report becomes an issue in the main
//! repository (`POST /repos/{owner}/{repo}/issues`).
//!
//! **Only a start setting, never a build setting**: the program carries no GitHub token. A server
//! run by the team, such as a stand, a development machine or an agent (`ledgerd bug-report`),
//! names the repositories and the tokens in its environment (`OBLIK_BUG_REPO`,
//! `OBLIK_BUG_FILES_REPO`, `OBLIK_BUG_ISSUES_TOKEN`… or `…_FILE`, a secret of the stack). Without
//! both repositories [`GithubConfig::from_env`] is `None`, and the reports go to the backend of the
//! site instead, if the build names it ([`super::relay`]).
//!
//! There are two fine-grained tokens: the issues token may only read and write the issues of the
//! repository of reports, the files token only the contents of the attachments repository. They are
//! never printed: [`Secret`] has no `Display` and its `Debug` is `***`, and the errors carry only
//! the HTTP status and GitHub's message.

use std::time::Duration;

use serde_json::{Value, json};

/// Environment variable of the issues token.
pub const ISSUES_TOKEN_ENV: &str = "OBLIK_BUG_ISSUES_TOKEN";
/// Environment variable of the files token.
pub const FILES_TOKEN_ENV: &str = "OBLIK_BUG_FILES_TOKEN";
/// Base URL of the API (tests point it to a fake server).
pub const API_URL_ENV: &str = "OBLIK_BUG_API_URL";
/// `owner/repo` of the issues.
pub const REPO_ENV: &str = "OBLIK_BUG_REPO";
/// `owner/repo` of the attachments.
pub const FILES_REPO_ENV: &str = "OBLIK_BUG_FILES_REPO";
/// Branch of the attachments.
pub const FILES_BRANCH_ENV: &str = "OBLIK_BUG_FILES_BRANCH";

pub const DEFAULT_API_URL: &str = "https://api.github.com";
pub const DEFAULT_FILES_BRANCH: &str = "main";

/// The repositories used in tests and API examples ([`GithubConfig::for_api`]). They are invented:
/// the code names no real repository.
pub const EXAMPLE_REPO: &str = "example-org/oblik";
/// The attachments repository used in tests and API examples.
pub const EXAMPLE_FILES_REPO: &str = "example-org/oblik-bug-files";

/// A token: never displayed, `Debug` prints `***`.
#[derive(Clone, PartialEq, Eq)]
#[repr(transparent)]
pub struct Secret(String);

impl Secret {
    /// `None` for an empty value.
    pub fn new(value: impl Into<String>) -> Option<Secret> {
        let v = value.into().trim().to_string();
        (!v.is_empty()).then_some(Secret(v))
    }

    fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("***")
    }
}

/// Where and with which tokens reports are sent.
#[derive(Debug, Clone)]
pub struct GithubConfig {
    /// `https://api.github.com`, without the trailing `/`.
    pub api_url: String,
    pub repo: String,
    pub files_repo: String,
    pub files_branch: String,
    pub issues_token: Option<Secret>,
    pub files_token: Option<Secret>,
    /// Limit of one HTTP request.
    pub timeout: Duration,
}

impl GithubConfig {
    /// The configuration of this process, read from its environment (a token may also come from the
    /// file named by `<NAME>_FILE`, `crate::config`). `None` if the environment does not name both
    /// repositories.
    pub fn from_env() -> Option<GithubConfig> {
        GithubConfig::with_env(&crate::config::process_value)
    }

    /// [`from_env`](Self::from_env) over another environment (tests).
    pub fn with_env(env: &dyn Fn(&str) -> Option<String>) -> Option<GithubConfig> {
        let given = |k: &str| {
            env(k)
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
        };
        let value = |k: &str, default: &str| given(k).unwrap_or_else(|| default.to_string());
        let token = |k: &str| env(k).and_then(Secret::new);
        Some(GithubConfig {
            api_url: value(API_URL_ENV, DEFAULT_API_URL)
                .trim_end_matches('/')
                .to_string(),
            repo: given(REPO_ENV)?,
            files_repo: given(FILES_REPO_ENV)?,
            files_branch: value(FILES_BRANCH_ENV, DEFAULT_FILES_BRANCH),
            issues_token: token(ISSUES_TOKEN_ENV),
            files_token: token(FILES_TOKEN_ENV),
            // Three requests stay within the 60 s of the client's RPC call.
            timeout: Duration::from_secs(15),
        })
    }

    /// A configuration for `api_url` with both tokens and the invented repositories
    /// [`EXAMPLE_REPO`], [`EXAMPLE_FILES_REPO`] (tests, the examples of the API).
    pub fn for_api(api_url: &str, issues: &str, files: &str) -> GithubConfig {
        GithubConfig {
            api_url: api_url.trim_end_matches('/').to_string(),
            repo: EXAMPLE_REPO.into(),
            files_repo: EXAMPLE_FILES_REPO.into(),
            files_branch: DEFAULT_FILES_BRANCH.into(),
            issues_token: Secret::new(issues),
            files_token: Secret::new(files),
            timeout: Duration::from_secs(10),
        }
    }

    /// Both tokens are known: a report can be sent.
    pub fn ready(&self) -> bool {
        self.issues_token.is_some() && self.files_token.is_some()
    }
}

/// A failed API call: the HTTP status (none: no connection) and a message without secrets.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{message}")]
pub struct ApiError {
    pub status: Option<u16>,
    pub message: String,
}

impl ApiError {
    fn transport(e: &ureq::Error) -> ApiError {
        // ureq's messages name the host and the kind of failure, never the headers.
        ApiError {
            status: None,
            message: format!("немає зв'язку з GitHub: {e}"),
        }
    }
}

/// An uploaded file: its page on GitHub.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileLink {
    pub html_url: String,
}

/// A created issue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Issue {
    pub number: u64,
    pub html_url: String,
}

/// The API client.
pub struct Github<'a> {
    cfg: &'a GithubConfig,
    agent: ureq::Agent,
}

impl<'a> Github<'a> {
    pub fn new(cfg: &'a GithubConfig) -> Github<'a> {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(cfg.timeout))
            .http_status_as_error(false)
            .user_agent(concat!("oblik-ledgerd/", env!("CARGO_PKG_VERSION")))
            .build()
            .into();
        Github { cfg, agent }
    }

    fn url(&self, repo: &str, tail: &str) -> String {
        format!("{}/repos/{repo}/{tail}", self.cfg.api_url)
    }

    /// Sends a JSON request and reads the JSON answer; non-2xx statuses become [`ApiError`].
    fn send(
        &self,
        method: &str,
        url: &str,
        token: &Secret,
        body: Option<&Value>,
    ) -> Result<(u16, Value), ApiError> {
        let auth = format!("Bearer {}", token.expose());
        let response = match (method, body) {
            ("GET", _) => self
                .agent
                .get(url)
                .header("Authorization", &auth)
                .header("Accept", "application/vnd.github+json")
                .header("X-GitHub-Api-Version", "2022-11-28")
                .call(),
            (m, body) => {
                let builder = if m == "PUT" {
                    self.agent.put(url)
                } else {
                    self.agent.post(url)
                };
                builder
                    .header("Authorization", &auth)
                    .header("Accept", "application/vnd.github+json")
                    .header("X-GitHub-Api-Version", "2022-11-28")
                    // saturate: a call without a body sends a JSON null
                    .send_json(body.cloned().unwrap_or(Value::Null))
            }
        };
        let mut response = response.map_err(|e| ApiError::transport(&e))?;
        let status = response.status().as_u16();
        // saturate: a body of the answer that cannot be read is an empty text, which the status below decides on
        let text = response.body_mut().read_to_string().unwrap_or_default();
        // saturate: an answer that is not JSON is a null value, and the error below quotes its text
        let value: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        if (200..300).contains(&status) {
            return Ok((status, value));
        }
        let detail = value["message"]
            .as_str()
            .map(str::to_string)
            .unwrap_or_else(|| text.chars().take(200).collect());
        Err(ApiError {
            status: Some(status),
            message: format!("GitHub відповів {status}: {detail}"),
        })
    }

    fn files_token(&self) -> Result<&Secret, ApiError> {
        self.cfg.files_token.as_ref().ok_or_else(|| ApiError {
            status: None,
            message: "немає токена для файлів звіту".into(),
        })
    }

    /// Uploads `bytes` to `path` in the attachments repository. A file that is already there counts
    /// as uploaded: it is a retry after a lost answer, since the path holds the report id.
    pub fn put_file(&self, path: &str, bytes: &[u8], message: &str) -> Result<FileLink, ApiError> {
        use base64::Engine as _;
        let token = self.files_token()?;
        let url = self.url(&self.cfg.files_repo, &format!("contents/{path}"));
        let body = json!({
            "message": message,
            "content": base64::engine::general_purpose::STANDARD.encode(bytes),
            "branch": self.cfg.files_branch,
        });
        match self.send("PUT", &url, token, Some(&body)) {
            Ok((_, v)) => Ok(FileLink {
                html_url: html_url_of(&v["content"], &self.blob_url(path)),
            }),
            // 422 «sha wasn't supplied» means the file exists.
            Err(ApiError {
                status: Some(422), ..
            }) => {
                let get = format!("{url}?ref={}", self.cfg.files_branch);
                let (_, v) = self.send("GET", &get, token, None)?;
                Ok(FileLink {
                    html_url: html_url_of(&v, &self.blob_url(path)),
                })
            }
            Err(e) => Err(e),
        }
    }

    /// The page of a file when the API does not name it.
    fn blob_url(&self, path: &str) -> String {
        format!(
            "{}/{}/blob/{}/{path}",
            web_url(&self.cfg.api_url),
            self.cfg.files_repo,
            self.cfg.files_branch
        )
    }

    /// Creates an issue.
    pub fn create_issue(
        &self,
        title: &str,
        body: &str,
        labels: &[String],
    ) -> Result<Issue, ApiError> {
        let token = self.cfg.issues_token.as_ref().ok_or_else(|| ApiError {
            status: None,
            message: "немає токена для створення повідомлень".into(),
        })?;
        let url = self.url(&self.cfg.repo, "issues");
        let (_, v) = self.send(
            "POST",
            &url,
            token,
            Some(&json!({"title": title, "body": body, "labels": labels})),
        )?;
        let number = v["number"].as_u64().ok_or_else(|| ApiError {
            status: None,
            message: "GitHub не повернув номер повідомлення".into(),
        })?;
        Ok(Issue {
            number,
            // saturate: an answer without a link of the issue has an empty link
            html_url: v["html_url"].as_str().unwrap_or_default().to_string(),
        })
    }
}

/// Which of the two tokens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenKind {
    /// Creates the issues of [`GithubConfig::repo`].
    Issues,
    /// Uploads the files to [`GithubConfig::files_repo`].
    Files,
}

impl TokenKind {
    pub fn code(self) -> &'static str {
        match self {
            TokenKind::Issues => "ISSUES",
            TokenKind::Files => "FILES",
        }
    }

    /// The name of the settings field, used in messages.
    pub fn label(self) -> &'static str {
        match self {
            TokenKind::Issues => "Токен для повідомлень",
            TokenKind::Files => "Токен для файлів",
        }
    }
}

/// Why a token failed [`Github::check_token`]: a code, a Ukrainian message that says what to fix,
/// and the step of the «Як створити токен» hint that fixes it. Never holds the token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckFailure {
    /// `NETWORK`, `INVALID`, `NO_SCOPE`, `NO_REPO_ACCESS`, `FINE_GRAINED`, `READ_ONLY`,
    /// `NO_PERMISSION`, `ISSUES_DISABLED`, `GITHUB`.
    pub code: &'static str,
    pub message: String,
    pub step: Option<u8>,
}

/// The step of the hint, as the messages name it.
fn step(n: u8) -> String {
    format!("крок {n} підказки «Як створити токен»")
}

impl Github<'_> {
    /// `GET url` with `token`. Returns the status, the scopes of a classic token (`X-OAuth-Scopes`;
    /// `None` means there is no such header, so the token is fine-grained) and the JSON answer.
    fn probe(&self, url: &str, token: &Secret) -> Result<(u16, Option<String>, Value), ApiError> {
        let mut response = self
            .agent
            .get(url)
            .header("Authorization", &format!("Bearer {}", token.expose()))
            .header("Accept", "application/vnd.github+json")
            .header("X-GitHub-Api-Version", "2022-11-28")
            .call()
            .map_err(|e| ApiError::transport(&e))?;
        let status = response.status().as_u16();
        let scopes = response
            .headers()
            .get("x-oauth-scopes")
            // saturate: a scopes header that is not text counts as absent, and the scopes stay
            // unknown
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);
        // saturate: a body of the answer that cannot be read is an empty text, which is then not JSON
        let text = response.body_mut().read_to_string().unwrap_or_default();
        Ok((
            status,
            scopes,
            // saturate: an answer that is not JSON becomes a null value, and the status decides the
            // outcome
            serde_json::from_str(&text).unwrap_or(Value::Null),
        ))
    }

    /// Checks a user's token without writing anything:
    /// 1. `GET /user`: the token is valid, and the answer gives the login of its owner;
    /// 2. a classic token has the scope `repo` (`X-OAuth-Scopes`, docs.github.com «Scopes for OAuth
    ///    apps»: only `repo` reaches private repositories);
    /// 3. `GET /repos/{repo}`: the token sees the repository of its kind (GitHub answers 404 for a
    ///    private repository the token may not see) and its owner may write there
    ///    (`permissions.push`: a collaborator of a personal repository always may);
    /// 4. a fine-grained token: a read of the issues / of the commits gets 403 «Resource not
    ///    accessible by personal access token» when the permission is missing.
    ///
    /// The right to write cannot be checked without writing: the first report shows it. Returns the
    /// login.
    pub fn check_token(&self, token: &Secret, kind: TokenKind) -> Result<String, CheckFailure> {
        let fine = token.expose().starts_with("github_pat_");
        let repo = match kind {
            TokenKind::Issues => self.cfg.repo.as_str(),
            TokenKind::Files => self.cfg.files_repo.as_str(),
        };
        let network = |e: ApiError| CheckFailure {
            code: "NETWORK",
            message: format!(
                "Не вдалося перевірити: {}. Перевірте з'єднання з інтернетом і спробуйте ще раз",
                e.message
            ),
            step: None,
        };
        let github = |status: u16, v: &Value| CheckFailure {
            code: "GITHUB",
            message: format!(
                "GitHub відповів {status}: {}. Спробуйте ще раз пізніше",
                // saturate: a GitHub answer without a message is reported as an unknown error
                v["message"].as_str().unwrap_or("невідома помилка")
            ),
            step: None,
        };
        // Reads a flag of the answer the way the engine's strict reader does: a missing or `null`
        // value means none; a value that is no boolean is an answer the check does not understand
        // (an error of GitHub), not «the right is granted».
        let mark = |v: &Value, key: &str, label: &str| {
            engine::fields::value::boolean(key, label, Some(v)).map_err(|e| CheckFailure {
                code: "GITHUB",
                message: format!("GitHub відповів незрозуміло: {e}. Спробуйте ще раз пізніше"),
                step: None,
            })
        };
        let (status, scopes, user) = self
            .probe(&format!("{}/user", self.cfg.api_url), token)
            .map_err(network)?;
        match status {
            200..=299 => {}
            401 => {
                return Err(CheckFailure {
                    code: "INVALID",
                    message: format!(
                        "GitHub не приймає цей токен (401: {}): він прострочений, відкликаний або скопійований не повністю. Створіть новий токен (кроки 2–5 підказки «Як створити токен») і вставте його цілком",
                        // saturate: a GitHub answer without a message reads as «Bad credentials»,
                        // GitHub's own message for a bad token
                        user["message"].as_str().unwrap_or("Bad credentials"),
                    ),
                    step: Some(2),
                });
            }
            s => return Err(github(s, &user)),
        }
        // saturate: an answer without a login has an empty name of the account
        let login = user["login"].as_str().unwrap_or_default().to_string();
        if let Some(scopes) = scopes.filter(|_| !fine)
            && !scopes.split(',').any(|s| s.trim() == "repo")
        {
            let have = if scopes.trim().is_empty() {
                "жодного".to_string()
            } else {
                format!("лише «{}»", scopes.trim())
            };
            return Err(CheckFailure {
                code: "NO_SCOPE",
                message: format!(
                    "У токена немає права «repo» (позначено {have}): без нього токен classic не бачить приватних репозиторіїв. Створіть новий токен з позначкою «repo» ({})",
                    step(4)
                ),
                step: Some(4),
            });
        }
        let (status, _, r) = self
            .probe(self.url(repo, "").trim_end_matches('/'), token)
            .map_err(network)?;
        match status {
            200..=299 => {}
            403 | 404 if fine => {
                return Err(CheckFailure {
                    code: "FINE_GRAINED",
                    message: format!(
                        "Токен fine-grained (github_pat_…) не бачить репозиторій {repo}: GitHub не дає таким токенам співавтора доступу до чужих репозиторіїв. Створіть токен classic з правом «repo» ({})",
                        step(2)
                    ),
                    step: Some(2),
                });
            }
            404 => {
                return Err(CheckFailure {
                    code: "NO_REPO_ACCESS",
                    message: format!(
                        "Користувач @{login} не має доступу до репозиторію {repo}: GitHub його не показує. Прийміть запрошення співавтора (лист від GitHub) або попросіть власника запросити саме цей акаунт ({})",
                        step(1)
                    ),
                    step: Some(1),
                });
            }
            s => return Err(github(s, &r)),
        }
        if mark(
            &r["permissions"]["push"],
            "permissions.push",
            "Право запису в репозиторій",
        )? == Some(false)
        {
            return Err(CheckFailure {
                code: "READ_ONLY",
                message: format!(
                    "Користувач @{login} може лише читати {repo}, а звітові треба записувати. Попросіть власника запросити вас співавтором ({})",
                    step(1)
                ),
                step: Some(1),
            });
        }
        if kind == TokenKind::Issues
            && mark(&r["has_issues"], "has_issues", "Issues у репозиторії")? == Some(false)
        {
            return Err(CheckFailure {
                code: "ISSUES_DISABLED",
                message: format!(
                    "У репозиторії {repo} вимкнено Issues: повідомте власника програми"
                ),
                step: None,
            });
        }
        if fine {
            let (url, permission) = match kind {
                TokenKind::Issues => (self.url(repo, "issues?per_page=1"), "Issues"),
                TokenKind::Files => (
                    self.url(
                        repo,
                        &format!("commits?per_page=1&sha={}", self.cfg.files_branch),
                    ),
                    "Contents",
                ),
            };
            let (status, _, v) = self.probe(&url, token).map_err(network)?;
            if status == 403 {
                return Err(CheckFailure {
                    code: "NO_PERMISSION",
                    message: format!(
                        "Токену бракує права «{permission}: Read and write» на {repo} (GitHub: {}). Найпростіше — токен classic з правом «repo» ({})",
                        // saturate: a GitHub answer without a message reads as «Forbidden», the
                        // status GitHub answered with
                        v["message"].as_str().unwrap_or("Forbidden"),
                        step(2)
                    ),
                    step: Some(2),
                });
            }
        }
        Ok(login)
    }
}

fn html_url_of(v: &Value, fallback: &str) -> String {
    v["html_url"]
        .as_str()
        .filter(|s| !s.is_empty())
        // saturate: an answer without an issue link gives the fallback link that the caller passes
        .unwrap_or(fallback)
        .to_string()
}

/// `https://github.com` for the public API, the API's own address otherwise (a fake server, a
/// GitHub Enterprise `…/api/v3`).
pub fn web_url(api_url: &str) -> String {
    if api_url == DEFAULT_API_URL {
        "https://github.com".into()
    } else {
        api_url.trim_end_matches("/api/v3").to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn environment_overrides_and_empty_values() {
        let env = |k: &str| match k {
            ISSUES_TOKEN_ENV => Some("  issues-secret ".to_string()),
            FILES_TOKEN_ENV => Some("   ".to_string()),
            API_URL_ENV => Some("http://127.0.0.1:9/".to_string()),
            REPO_ENV => Some(format!(" {EXAMPLE_REPO} ")),
            FILES_REPO_ENV => Some(EXAMPLE_FILES_REPO.to_string()),
            _ => None,
        };
        let cfg = GithubConfig::with_env(&env).expect("both repositories of the start");
        assert_eq!(cfg.api_url, "http://127.0.0.1:9");
        assert_eq!(cfg.repo, EXAMPLE_REPO);
        assert_eq!(cfg.files_repo, EXAMPLE_FILES_REPO);
        assert_eq!(cfg.issues_token, Secret::new("issues-secret"));
        // An empty variable does not count as a token.
        assert_eq!(cfg.files_token, None);
    }

    /// Without both repositories set at start there is no delivery to GitHub, whatever the tokens.
    #[test]
    fn the_repositories_come_from_the_start_only() {
        let tokens = |k: &str| match k {
            ISSUES_TOKEN_ENV | FILES_TOKEN_ENV => Some("t".to_string()),
            REPO_ENV => Some(EXAMPLE_REPO.to_string()),
            FILES_REPO_ENV => Some("  ".to_string()),
            _ => None,
        };
        assert!(
            GithubConfig::with_env(&tokens).is_none(),
            "both repositories or none"
        );
        assert!(GithubConfig::with_env(&|_| None).is_none());
    }

    #[test]
    fn secrets_are_never_printed() {
        let cfg = GithubConfig::for_api("http://x", "ghp_issues_SECRET", "ghp_files_SECRET");
        let dbg = format!("{cfg:?}");
        assert!(!dbg.contains("SECRET"), "{dbg}");
        assert!(dbg.contains("***"));
    }

    /// Test runs never get the real tokens or repositories: the tests use only a fake GitHub.
    /// Development builds and tests clear the variables; only the commands that send a report pass
    /// them at run time.
    #[test]
    fn test_runs_have_no_tokens() {
        let hint = "запускайте тести без OBLIK_BUG_ISSUES_TOKEN / OBLIK_BUG_FILES_TOKEN / \
                    OBLIK_BUG_REPO / OBLIK_BUG_FILES_REPO у середовищі";
        for k in [ISSUES_TOKEN_ENV, FILES_TOKEN_ENV, REPO_ENV, FILES_REPO_ENV] {
            assert!(
                !std::env::var(k).is_ok_and(|v| !v.trim().is_empty()),
                "{k} задано в середовищі тестів: {hint}"
            );
        }
    }

    #[test]
    fn web_addresses() {
        assert_eq!(web_url(DEFAULT_API_URL), "https://github.com");
        assert_eq!(web_url("http://127.0.0.1:5000"), "http://127.0.0.1:5000");
    }
}
