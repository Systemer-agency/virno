//! Problem reports: a user in the program (`bug.report` from the client) or an AI agent
//! (`ledgerd bug-report`, or `bug.report` over `/rpc`) describes a problem. Where it goes depends
//! on the start settings and the build, not on the code ([`Delivery`]):
//!
//! * **the backend of the site** ([`relay`]): the build names its address (Community and the other
//!   builds for download, the release script `build.sh`); the backend creates the issue in its
//!   private repository. The program holds no GitHub key;
//! * **GitHub directly** ([`github`]): a server run by the team names the repositories and the
//!   tokens in its environment (a stand, a development machine, an agent);
//! * neither: there is no outbox, and the program sends the user to the public issues page
//!   (`crate::issues_url`).
//!
//! Every report is first saved in the outbox `bug-reports/<id>/` of the data directory
//! (`context.json`, `screenshot.png`, `progress.json`) and then delivered. A report that cannot be
//! delivered (no network, a rejection) stays in the outbox and is retried in the background
//! ([`Retry`]: soon after the start, then periodically). For GitHub the server remembers what is
//! already uploaded, so a retry does not upload it again. A delivered report leaves the outbox; its
//! id (and the number and link of its issue) is kept.
//!
//! The delivery state lives in the catalog of the data directory (`ledgerd app`,
//! `ledgerd serve --data-dir`: `crate::catalog::bug_reports`, [`Reporter::with_catalog`]),
//! otherwise in `progress.json` of each report and `bug-reports/sent.log` (`ledgerd serve --db`,
//! which has no catalog; a data directory without a catalog yet).

pub mod body;
pub mod github;
pub mod relay;
pub mod tokens;

use std::collections::HashSet;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub use body::Source;
pub use github::{ApiError, GithubConfig, Secret};
pub use relay::RelayConfig;

use crate::paths::write_atomic;

/// The label of every report.
pub const LABEL: &str = "bug-report";
/// Lines of the server log in a report.
pub const LOG_LINES: usize = 200;
/// The first retry after the start.
pub const RETRY_FIRST: Duration = Duration::from_secs(20);
/// Retries after it.
pub const RETRY_EVERY: Duration = Duration::from_secs(10 * 60);

const CONTEXT_FILE: &str = "context.json";
const SCREENSHOT_FILE: &str = "screenshot.png";
const PROGRESS_FILE: &str = "progress.json";
const SENT_LOG: &str = "sent.log";

/// A report as the outbox keeps it and `context.json` carries it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub id: String,
    /// RFC 3339, UTC.
    pub created_at: String,
    pub title: String,
    #[serde(default)]
    pub description: String,
    /// How to reach the user for an answer, if they gave one.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub contact: String,
    /// The user added data from the database (the dialog's «Додати дані з бази»).
    #[serde(default)]
    pub with_data: bool,
    pub source: Source,
    /// Labels besides `bug-report` and the source label.
    #[serde(default)]
    pub labels: Vec<String>,
    /// What the client collected (free form).
    #[serde(default)]
    pub client: Value,
    /// What the server added: version, build, OS, data format, database, user, the log tail.
    #[serde(default)]
    pub server: Value,
    /// PNG; kept beside `context.json`, not inside it.
    #[serde(skip)]
    pub screenshot: Option<Vec<u8>>,
}

impl Report {
    /// A new report with a fresh id.
    pub fn new(title: String, description: String, source: Source) -> Report {
        let now = crate::clock::now();
        Report {
            id: new_id(now),
            created_at: now.format("%Y-%m-%dT%H:%M:%SZ").to_string(),
            title,
            description,
            contact: String::new(),
            with_data: false,
            source,
            labels: Vec::new(),
            client: Value::Object(Default::default()),
            server: Value::Object(Default::default()),
            screenshot: None,
        }
    }

    /// Every label of the issue: `bug-report`, the source, then the extra ones.
    pub fn all_labels(&self) -> Vec<String> {
        let mut labels = vec![LABEL.to_string(), self.source.issue_label().to_string()];
        for l in &self.labels {
            if !labels.contains(l) {
                labels.push(l.clone());
            }
        }
        labels
    }

    /// `reports/YYYY/MM/<id>` in the repository of attachments.
    pub fn remote_dir(&self) -> String {
        // saturate: a stamp shorter than a year puts the report in the year 0000
        let year = self.created_at.get(0..4).unwrap_or("0000");
        // saturate: a stamp without a month puts the report in the month 00
        let month = self.created_at.get(5..7).unwrap_or("00");
        format!("reports/{year}/{month}/{}", self.id)
    }
}

/// `YYYYMMDD-HHMMSS-xxxxxx`: sorts by time, unique enough for one tester.
fn new_id(now: chrono::DateTime<chrono::Utc>) -> String {
    let mut buf = [0u8; 3];
    if getrandom::fill(&mut buf).is_err() {
        let nanos = now.timestamp_subsec_nanos().to_le_bytes();
        buf.copy_from_slice(&nanos[..3]);
    }
    format!("{}-{}", now.format("%Y%m%d-%H%M%S"), hex::encode(buf))
}

/// Whether `id` is an id of [`new_id`] (outbox directories are named by it).
pub fn is_report_id(id: &str) -> bool {
    let b = id.as_bytes();
    b.len() == 22
        && b[8] == b'-'
        && b[15] == b'-'
        && b.iter().enumerate().all(|(i, c)| match i {
            8 | 15 => true,
            0..=14 => c.is_ascii_digit(),
            _ => c.is_ascii_hexdigit(),
        })
}

/// What a delivery did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// Delivered: the issue exists (GitHub), or the backend of the site has the report and
    /// creates the issue itself (no number, no link).
    Sent {
        number: Option<u64>,
        url: Option<String>,
    },
    /// The report waits in the outbox; `reason` is for the log (never a token).
    Queued { reason: String },
}

/// Delivery state of a report in the outbox (the catalog, or `progress.json`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Progress {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) screenshot_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) context_url: Option<String>,
    #[serde(default)]
    pub(crate) attempts: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) last_error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) last_attempt: Option<String>,
}

/// Where the reports of a server go.
#[derive(Debug, Clone)]
pub enum Delivery {
    /// The backend of the site: the build or the start settings name its address.
    Relay(RelayConfig),
    /// GitHub with the repositories and the tokens of the start.
    Github(GithubConfig),
}

impl Delivery {
    /// This process's delivery: GitHub if the start settings name its repositories (a server of the
    /// team), else the backend named by the build or the start; `None` means reports are off.
    pub fn from_env() -> Option<Delivery> {
        GithubConfig::from_env()
            .map(Delivery::Github)
            .or_else(|| RelayConfig::from_env().map(Delivery::Relay))
    }

    /// `RELAY` or `GITHUB` (`system.info.get` `bugReportsVia`).
    pub fn code(&self) -> &'static str {
        match self {
            Delivery::Relay(_) => "RELAY",
            Delivery::Github(_) => "GITHUB",
        }
    }
}

/// The outbox and the delivery of reports.
pub struct Reporter {
    dir: PathBuf,
    delivery: Delivery,
    /// `secrets.json` with the user's own tokens; `None` means only the program's tokens (tests,
    /// `ledgerd bug-report`).
    user_tokens: Option<PathBuf>,
    /// Reports being delivered now (the request and the background retry never race).
    busy: Mutex<HashSet<String>>,
    /// The catalog that keeps the delivery state; `None` means the files of the outbox keep it.
    catalog: Option<Arc<crate::catalog::Catalog>>,
}

impl std::fmt::Debug for Reporter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Reporter")
            .field("dir", &self.dir)
            .field("delivery", &self.delivery)
            .field("user_tokens", &self.user_tokens)
            .finish_non_exhaustive()
    }
}

impl Reporter {
    /// The outbox `dir` (`<data>/bug-reports`) delivered to GitHub, created on the first report.
    pub fn new(dir: impl Into<PathBuf>, github: GithubConfig) -> Reporter {
        Reporter::of(dir, Delivery::Github(github))
    }

    /// The outbox `dir` delivered as `delivery`.
    pub fn of(dir: impl Into<PathBuf>, delivery: Delivery) -> Reporter {
        Reporter {
            dir: dir.into(),
            delivery,
            user_tokens: None,
            busy: Mutex::new(HashSet::new()),
            catalog: None,
        }
    }

    /// The delivery state in `catalog` (the catalog of the data directory of the outbox; what
    /// the files of the outbox kept moved into it when it was opened).
    pub fn with_catalog(mut self, catalog: Arc<crate::catalog::Catalog>) -> Reporter {
        self.catalog = Some(catalog);
        self
    }

    /// The user's own tokens in `path` (`secrets.json`) replace the program's tokens, each one
    /// separately.
    pub fn with_user_tokens(mut self, path: impl Into<PathBuf>) -> Reporter {
        self.user_tokens = Some(path.into());
        self
    }

    /// The `secrets.json` with the user's tokens, if this reporter has one.
    pub fn user_tokens_file(&self) -> Option<&Path> {
        self.user_tokens.as_deref()
    }

    /// The configuration a delivery to GitHub uses now (the configuration set at start, with the
    /// user's tokens replacing its tokens) and where each token came from. An unreadable
    /// `secrets.json` leaves the start tokens in place (and is logged). `None` means reports go to
    /// the backend.
    pub fn effective(&self) -> Option<(GithubConfig, tokens::Sources)> {
        let github = self.github()?;
        let secrets = match self
            .user_tokens
            .as_deref()
            .map(crate::secrets::Secrets::load)
        {
            Some(Ok(s)) => s,
            Some(Err(e)) => {
                tracing::warn!("власні токени звітів не прочитано: {e}");
                crate::secrets::Secrets::default()
            }
            None => crate::secrets::Secrets::default(),
        };
        Some(tokens::effective(github, &secrets.bug_report))
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn delivery(&self) -> &Delivery {
        &self.delivery
    }

    /// The GitHub configuration; `None` means reports go to the backend of the site.
    pub fn github(&self) -> Option<&GithubConfig> {
        match &self.delivery {
            Delivery::Github(g) => Some(g),
            Delivery::Relay(_) => None,
        }
    }

    /// Whether a delivery can be tried now (GitHub: both tokens known).
    pub fn ready(&self) -> bool {
        match self.effective() {
            Some((g, _)) => g.ready(),
            None => true,
        }
    }

    fn report_dir(&self, id: &str) -> PathBuf {
        self.dir.join(id)
    }

    /// Saves `report` in the outbox: written into `<id>.tmp` and renamed, so a retry never sees
    /// half a report.
    pub fn save(&self, report: &Report) -> std::io::Result<()> {
        let tmp = self.dir.join(format!("{}.tmp", report.id));
        if tmp.exists() {
            std::fs::remove_dir_all(&tmp)?;
        }
        std::fs::create_dir_all(&tmp)?;
        let context = serde_json::to_vec_pretty(report).map_err(std::io::Error::other)?;
        write_atomic(&tmp.join(CONTEXT_FILE), &context)?;
        if let Some(png) = &report.screenshot {
            write_atomic(&tmp.join(SCREENSHOT_FILE), png)?;
        }
        if self.catalog.is_none() {
            write_atomic(
                &tmp.join(PROGRESS_FILE),
                &serde_json::to_vec_pretty(&Progress::default()).map_err(std::io::Error::other)?,
            )?;
        }
        std::fs::rename(&tmp, self.report_dir(&report.id))?;
        Ok(())
    }

    /// Reads report `id` of the outbox (with its screenshot).
    pub fn load(&self, id: &str) -> std::io::Result<Report> {
        let dir = self.report_dir(id);
        let text = std::fs::read(dir.join(CONTEXT_FILE))?;
        let mut report: Report = serde_json::from_slice(&text).map_err(std::io::Error::other)?;
        // A report without a file of the screenshot has none; one that cannot be read is an error.
        report.screenshot = match std::fs::read(dir.join(SCREENSHOT_FILE)) {
            Ok(bytes) => Some(bytes),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(e),
        };
        Ok(report)
    }

    fn progress(&self, id: &str) -> Progress {
        if let Some(catalog) = &self.catalog {
            return match crate::catalog::bug_reports::progress(catalog, id) {
                Ok(Some(p)) => p,
                Ok(None) => Progress::default(),
                Err(e) => {
                    // The delivery starts over: what is uploaded already is uploaded again.
                    tracing::warn!(report = id, "стан надсилання звіту не прочитано: {e}");
                    Progress::default()
                }
            };
        }
        // No progress file: nothing has been delivered yet; one that cannot be read or parsed
        // starts the delivery over, like the catalog state above (logged).
        let bytes = match std::fs::read(self.report_dir(id).join(PROGRESS_FILE)) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Progress::default(),
            Err(e) => {
                tracing::warn!(report = id, "стан надсилання звіту не прочитано: {e}");
                return Progress::default();
            }
        };
        match serde_json::from_slice(&bytes) {
            Ok(p) => p,
            Err(e) => {
                tracing::warn!(report = id, "стан надсилання звіту не прочитано: {e}");
                Progress::default()
            }
        }
    }

    fn save_progress(&self, id: &str, p: &Progress) {
        if let Some(catalog) = &self.catalog {
            if let Err(e) = crate::catalog::bug_reports::save_progress(catalog, id, p) {
                tracing::warn!(report = id, "стан надсилання звіту не записано: {e}");
            }
            return;
        }
        let path = self.report_dir(id).join(PROGRESS_FILE);
        if let Ok(bytes) = serde_json::to_vec_pretty(p)
            && let Err(e) = write_atomic(&path, &bytes)
        {
            tracing::warn!(report = id, "стан надсилання звіту не записано: {e}");
        }
    }

    /// Ids of the reports waiting in the outbox, oldest first.
    pub fn pending(&self) -> Vec<String> {
        let Ok(entries) = std::fs::read_dir(&self.dir) else {
            return Vec::new();
        };
        let mut ids: Vec<String> = entries
            // saturate: an entry of the outbox that cannot be read is not a report
            .filter_map(|e| e.ok())
            .filter(|e| e.path().join(CONTEXT_FILE).is_file())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|id| is_report_id(id))
            .collect();
        ids.sort();
        ids
    }

    /// Delivers report `id` from the outbox: uploads what is not uploaded yet, creates the issue
    /// and removes the report from the outbox. Any failure leaves it queued.
    pub fn deliver(&self, id: &str) -> Outcome {
        let github = self.effective();
        if let Some((g, _)) = &github
            && !g.ready()
        {
            return Outcome::Queued {
                reason: "на цьому сервері не задано токенів GitHub для повідомлень".into(),
            };
        }
        {
            let mut busy = self.busy.lock().unwrap_or_else(|p| p.into_inner());
            if !busy.insert(id.to_string()) {
                return Outcome::Queued {
                    reason: "повідомлення вже надсилається".into(),
                };
            }
        }
        let outcome = match &github {
            Some((g, sources)) => self.deliver_unlocked(id, g, *sources),
            None => self.relay_unlocked(id),
        };
        self.busy
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .remove(id);
        outcome
    }

    fn deliver_unlocked(
        &self,
        id: &str,
        github: &GithubConfig,
        sources: tokens::Sources,
    ) -> Outcome {
        let report = match self.load(id) {
            Ok(r) => r,
            Err(e) => {
                return Outcome::Queued {
                    reason: format!("звіт не прочитано: {e}"),
                };
            }
        };
        let mut progress = self.progress(id);
        progress.attempts += 1;
        progress.last_attempt = Some(crate::registry::now_rfc3339());
        match self.send(&report, &mut progress, github) {
            Ok(issue) => {
                tracing::info!(
                    report = id,
                    number = issue.number,
                    "повідомлення про проблему надіслано"
                );
                self.archive(id, &issue);
                Outcome::Sent {
                    number: Some(issue.number),
                    url: Some(issue.html_url),
                }
            }
            Err(e) => {
                tracing::warn!(
                    report = id,
                    attempts = progress.attempts,
                    "повідомлення про проблему не надіслано: {e}"
                );
                let reason = sources.explain(&e);
                progress.last_error = Some(reason.clone());
                self.save_progress(id, &progress);
                Outcome::Queued { reason }
            }
        }
    }

    /// Sends report `id` to the backend of the site.
    fn relay_unlocked(&self, id: &str) -> Outcome {
        let Delivery::Relay(cfg) = &self.delivery else {
            return Outcome::Queued {
                reason: "повідомлення цього сервера йдуть на GitHub".into(),
            };
        };
        let report = match self.load(id) {
            Ok(r) => r,
            Err(e) => {
                return Outcome::Queued {
                    reason: format!("звіт не прочитано: {e}"),
                };
            }
        };
        let mut progress = self.progress(id);
        progress.attempts += 1;
        progress.last_attempt = Some(crate::registry::now_rfc3339());
        let sent = relay::install_id(&self.dir)
            .map_err(|e| ApiError {
                status: None,
                message: format!("ідентифікатор установки не записано: {e}"),
            })
            .and_then(|install| relay::send(cfg, &report, &install));
        match sent {
            Ok(()) => {
                tracing::info!(report = id, "повідомлення про проблему надіслано");
                // The backend creates the issue: no number here, the address it went to instead.
                let issue = github::Issue {
                    number: 0,
                    html_url: cfg.url.clone(),
                };
                self.archive(id, &issue);
                Outcome::Sent {
                    number: None,
                    url: None,
                }
            }
            Err(e) => {
                tracing::warn!(
                    report = id,
                    attempts = progress.attempts,
                    "повідомлення про проблему не надіслано: {e}"
                );
                progress.last_error = Some(e.message.clone());
                self.save_progress(id, &progress);
                Outcome::Queued { reason: e.message }
            }
        }
    }

    fn send(
        &self,
        report: &Report,
        progress: &mut Progress,
        cfg: &GithubConfig,
    ) -> Result<github::Issue, ApiError> {
        let gh = github::Github::new(cfg);
        let remote = report.remote_dir();
        if progress.screenshot_url.is_none()
            && let Some(png) = &report.screenshot
        {
            let link = gh.put_file(
                &format!("{remote}/{SCREENSHOT_FILE}"),
                png,
                &format!("Звіт {}: знімок екрана", report.id),
            )?;
            progress.screenshot_url = Some(link.html_url);
            self.save_progress(&report.id, progress);
        }
        if progress.context_url.is_none() {
            // saturate: a report is a plain structure that always serializes
            let bytes = serde_json::to_vec_pretty(report).unwrap_or_default();
            let link = gh.put_file(
                &format!("{remote}/{CONTEXT_FILE}"),
                &bytes,
                &format!("Звіт {}: контекст", report.id),
            )?;
            progress.context_url = Some(link.html_url);
            self.save_progress(&report.id, progress);
        }
        let context = json!({"client": report.client, "server": report.server});
        let description = if report.contact.is_empty() {
            report.description.clone()
        } else {
            format!(
                "{}\n\nКонтакт для відповіді: {}",
                report.description, report.contact
            )
        };
        let input = body::BodyInput {
            id: &report.id,
            created_at: &report.created_at,
            title: &report.title,
            description: &description,
            source: report.source,
            context: &context,
            screenshot_url: progress.screenshot_url.as_deref(),
            context_url: progress.context_url.as_deref(),
        };
        let title = body::issue_title(&report.title);
        let labels = report.all_labels();
        let mut budget = body::DEFAULT_BUDGET;
        loop {
            let text = body::issue_body(&input, budget);
            match gh.create_issue(&title, &text, &labels) {
                // «body is too long» measured differently than here: a shorter body
                Err(ApiError {
                    status: Some(422),
                    message,
                }) if budget > 8_000 && message.contains("too long") => budget /= 2,
                other => return other,
            }
        }
    }

    /// Removes a delivered report from the outbox and notes it (the catalog, or `sent.log`).
    fn archive(&self, id: &str, issue: &github::Issue) {
        if let Some(catalog) = &self.catalog {
            let sent = crate::catalog::bug_reports::Sent {
                id: id.to_string(),
                number: issue.number,
                url: issue.html_url.clone(),
                sent_at: crate::registry::now_rfc3339(),
            };
            if let Err(e) = crate::catalog::bug_reports::mark_sent(catalog, &sent) {
                tracing::warn!(report = id, "надісланий звіт не позначено в каталозі: {e}");
            }
            if let Err(e) = std::fs::remove_dir_all(self.report_dir(id)) {
                tracing::warn!(report = id, "надісланий звіт не прибрано з черги: {e}");
            }
            return;
        }
        let line = format!(
            "{}\t{id}\t#{}\t{}\n",
            crate::registry::now_rfc3339(),
            issue.number,
            issue.html_url
        );
        let log = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.dir.join(SENT_LOG))
            .and_then(|mut f| f.write_all(line.as_bytes()));
        if let Err(e) = log {
            tracing::warn!(report = id, "sent.log не доповнено: {e}");
        }
        if let Err(e) = std::fs::remove_dir_all(self.report_dir(id)) {
            tracing::warn!(report = id, "надісланий звіт не прибрано з черги: {e}");
        }
    }

    /// Tries every report in the outbox once and returns how many were sent and how many still
    /// wait.
    pub fn retry_pending(&self) -> (usize, usize) {
        let pending = self.pending();
        if pending.is_empty() || !self.ready() {
            return (0, pending.len());
        }
        let mut sent = 0;
        for id in &pending {
            match self.deliver(id) {
                Outcome::Sent { .. } => sent += 1,
                // unreachable: the next ones would fail the same way
                Outcome::Queued { reason } if reason.starts_with("немає зв'язку") => {
                    break;
                }
                Outcome::Queued { .. } => {}
            }
        }
        (sent, pending.len() - sent)
    }
}

/// Retries the delivery of the outbox as a job in the process queue (`crate::jobs`): soon after the
/// start, then every [`RETRY_EVERY`].
pub struct Retry {
    reporter: Arc<Reporter>,
}

impl Retry {
    pub fn new(reporter: Arc<Reporter>) -> Retry {
        Retry { reporter }
    }
}

impl crate::jobs::ServiceJob for Retry {
    fn kind(&self) -> crate::jobs::JobKind {
        crate::jobs::JobKind::BugReports
    }
    fn base(&self) -> Option<String> {
        None
    }
    fn run(&mut self, _env: &crate::jobs::JobEnv<'_>) -> crate::jobs::Progress {
        let (sent, left) = self.reporter.retry_pending();
        if sent > 0 || left > 0 {
            tracing::info!(sent, left, "черга повідомлень про проблеми");
        }
        crate::jobs::Progress::Again(RETRY_EVERY)
    }
}

/// The JSON Schema of the `context` of `bug.report`: what the client collects about its
/// state; kept as it is.
pub struct ClientContext;

impl engine::usecase::SchemaByMetadata for ClientContext {
    const WHY: &'static str =
        "стан клієнта зберігається в повідомленні про проблему як є, сервер його не розбирає";
}

impl schemars::JsonSchema for ClientContext {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "BugReportContext".into()
    }

    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({
            "type": "object",
            "title": "Стан клієнта",
            "description": "Що клієнт зібрав про свій стан для повідомлення про проблему; зберігається як є. Відкритий за змістом: ключі довільного контексту не перевіряються",
            "properties": {
                "app": {"type": "object", "description": "Програма клієнта: version, build і будь-що інше, що клієнт про себе знає (довільний контекст, ключі не перевіряються)",
                        "properties": {"version": {"type": "string"}, "build": {"type": "string"}},
                        "additionalProperties": true},
                "platform": {"type": "string"},
                "userAgent": {"type": "string"},
                "window": {"description": "Розмір вікна"},
                "route": {"type": "string", "description": "Екран"},
                "base": {"description": "База"},
                "organization": {"description": "Організація"},
                "period": {"description": "Робочий період"},
                "user": {"description": "Користувач"},
                "rpcCalls": {"type": "array", "description": "Останні виклики"},
                "pendingCalls": {"type": "array", "description": "Виклики без відповіді"},
                "loadTiming": {"description": "Час завантаження"},
                "previousPage": {"description": "Попередній екран"},
                "errors": {"type": "array", "description": "Помилки клієнта"},
                "page": {"description": "Вміст екрана"},
                "collectedAt": {"type": "string", "description": "Коли зібрано"},
            },
            "additionalProperties": {"description": "інше, що клієнт додав"},
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_sort_by_time_and_are_recognized() {
        let a = new_id(
            chrono::DateTime::parse_from_rfc3339("2026-11-07T10:15:00Z")
                .unwrap()
                .into(),
        );
        assert!(a.starts_with("20261107-101500-"), "{a}");
        assert!(is_report_id(&a), "{a}");
        for bad in ["", "20261107-101500", "20261107-101500-zzzzzz", "../../etc"] {
            assert!(!is_report_id(bad), "{bad}");
        }
    }

    #[test]
    fn labels_and_remote_dir() {
        let mut r = Report::new("x".into(), String::new(), Source::Agent);
        r.labels = vec!["from-agent".into(), "ux".into()];
        assert_eq!(r.all_labels(), vec!["bug-report", "from-agent", "ux"]);
        r.created_at = "2026-03-05T00:00:00Z".into();
        assert_eq!(r.remote_dir(), format!("reports/2026/03/{}", r.id));
    }

    #[test]
    fn the_outbox_keeps_a_report_without_tokens() {
        let dir = tempfile::tempdir().unwrap();
        // The example repositories, no token: nothing can be sent.
        let cfg = GithubConfig::for_api("http://127.0.0.1:9", "", "");
        let reporter = Reporter::new(dir.path().join("bug-reports"), cfg.clone());
        let mut r = Report::new("Не друкується".into(), "Опис".into(), Source::App);
        r.screenshot = Some(b"\x89PNG\r\n\x1a\nxx".to_vec());
        reporter.save(&r).unwrap();
        assert_eq!(reporter.pending(), vec![r.id.clone()]);
        let back = reporter.load(&r.id).unwrap();
        assert_eq!(back, r);
        if !cfg.ready() {
            assert!(matches!(reporter.deliver(&r.id), Outcome::Queued { .. }));
            assert_eq!(reporter.retry_pending(), (0, 1));
            assert_eq!(reporter.pending(), vec![r.id.clone()]);
        }
    }
}
