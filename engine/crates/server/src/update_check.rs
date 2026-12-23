//! The new version check for download builds (the chekchek Community archives from the landing
//! page).
//!
//! **Only where the build names the source.** The edition `community` of the release script
//! `build.sh` compiles in `OBLIK_UPDATE_URL`, the address of the latest release of the open
//! repository in the GitHub Releases API (`…/releases/latest`). No other build (the testers', the
//! stand, SaaS, development) names one, so there is no check at all. The same variable at the start
//! of `ledgerd app` overrides the build (for a test against a fake server); `off` switches the
//! check off. The code itself names no address.
//!
//! **The server checks, not the browser:** one check per installation, no CORS. It runs at
//! `ledgerd app` start if the last successful check is older than a day (or the last attempt
//! failed), then once a day while the program runs; after a failure, again in an hour
//! ([`AFTER_FAILURE`]). A request has a timeout ([`TIMEOUT`]) and fails quietly: a line in the log
//! and «Не вдалося перевірити» in «Про програму», nothing else for the user.
//!
//! **What is sent:** a `GET` with no data from the books. GitHub sees the computer's address and
//! `User-Agent: chekchek/<version>`; only the number, page and date of the latest release are read
//! from the response.
//!
//! **The comparison** is SemVer 2.0 ([`Version`]): the release tag (`v0.23.0`) against the program
//! version (`CARGO_PKG_VERSION`), never against the build mark (`ce-tree-…`).
//!
//! **Kept** in `update-check.json` in the data directory (for a portable copy, next to the
//! program): the last successful response and the last attempt, so a restart within a day asks
//! nothing. The user's switch is `settings.json` → `updateCheck.enabled`
//! (`server.updateCheck.set`), on by default. «Пізніше» on the notice ([`Updates::postpone`]) lives
//! only in process memory, so the notice for the same version appears again at the next start.

use std::cmp::Ordering;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::paths::{Layout, Settings};

/// The environment variable naming the source: the address of the latest release in the GitHub
/// Releases API. The build compiles it in (release script `build.sh`, Community), and it can be
/// overridden at startup; `off` disables the check.
pub const URL_ENV: &str = "OBLIK_UPDATE_URL";

/// The source of the build (the release script `build.sh` passes it from its environment).
const BUILT_URL: Option<&str> = option_env!("OBLIK_UPDATE_URL");

/// The file in the data directory that stores the last response.
pub const STATE_FILE: &str = "update-check.json";

/// The longest wait of one request.
pub const TIMEOUT: Duration = Duration::from_secs(10);

/// How often the running program checks, and how old the last successful response may be at
/// startup.
pub const EVERY: chrono::TimeDelta = chrono::TimeDelta::hours(24);

/// The next attempt after a failed one.
pub const AFTER_FAILURE: chrono::TimeDelta = chrono::TimeDelta::hours(1);

/// The largest answer read (an answer of the latest release is a few kilobytes; its notes are the
/// longest part).
const MAX_ANSWER: u64 = 1024 * 1024;

/// The longest pause of the check job, so that after the computer wakes from sleep the job looks at
/// the clock again within this time.
const LONGEST_SLEEP: Duration = Duration::from_secs(15 * 60);

/// The source for this process: the variable set at startup, otherwise the build's; `None` means no
/// check.
pub fn source_of(env: crate::config::Env<'_>) -> Option<String> {
    match env(URL_ENV).map(|v| v.trim().to_string()) {
        Some(v) if v.eq_ignore_ascii_case("off") => None,
        Some(v) if !v.is_empty() => Some(v),
        Some(_) | None => BUILT_URL
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(str::to_string),
    }
}

/// A version by SemVer 2.0 (<https://semver.org/#spec-item-11>): `MAJOR.MINOR.PATCH`, a
/// pre-release after `-`, the build after `+` (ignored in the order). A leading `v` of a tag
/// (`v0.23.0`) is allowed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    core: [u64; 3],
    pre: Vec<Ident>,
    text: String,
}

/// A pre-release identifier: a number if it is all digits, otherwise text.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Ident {
    Number(u64),
    Text(String),
}

impl Version {
    /// Parses `text` as a version; `None` if it is not one.
    pub fn parse(text: &str) -> Option<Version> {
        let t = text.trim();
        let t = t
            .strip_prefix('v')
            .or_else(|| t.strip_prefix('V'))
            // saturate: a tag without the `v` is the version itself
            .unwrap_or(t);
        // saturate: without a `+` there is no build; the build is not part of the ordering (spec
        // item 10)
        let (t, _build) = t.split_once('+').unwrap_or((t, ""));
        let (core, pre) = match t.split_once('-') {
            Some((core, pre)) => (core, Some(pre)),
            None => (t, None),
        };
        let mut parts = core.split('.');
        let mut numbers = [0u64; 3];
        for n in &mut numbers {
            *n = number(parts.next()?)?;
        }
        if parts.next().is_some() {
            return None;
        }
        let pre = match pre {
            None => Vec::new(),
            Some(p) => p.split('.').map(ident).collect::<Option<Vec<_>>>()?,
        };
        Some(Version {
            core: numbers,
            pre,
            text: t.to_string(),
        })
    }

    /// The version of this program.
    pub fn of_program() -> Option<Version> {
        Version::parse(env!("CARGO_PKG_VERSION"))
    }

    /// `0.23.0` (without the leading `v` and the build).
    pub fn as_str(&self) -> &str {
        &self.text
    }
}

/// A numeric identifier: digits, no leading zero (SemVer, item 2).
fn number(s: &str) -> Option<u64> {
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) || (s.len() > 1 && s.starts_with('0'))
    {
        return None;
    }
    // saturate: digits too many for u64 are not a version (`None` is the answer «not a version»)
    s.parse().ok()
}

fn ident(s: &str) -> Option<Ident> {
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
        return None;
    }
    if s.bytes().all(|b| b.is_ascii_digit()) {
        return number(s).map(Ident::Number);
    }
    Some(Ident::Text(s.to_string()))
}

impl Ord for Ident {
    /// Numbers by value, text in ASCII order, a number before text (SemVer, item 11.4).
    fn cmp(&self, other: &Self) -> Ordering {
        match (self, other) {
            (Ident::Number(a), Ident::Number(b)) => a.cmp(b),
            (Ident::Text(a), Ident::Text(b)) => a.cmp(b),
            (Ident::Number(_), Ident::Text(_)) => Ordering::Less,
            (Ident::Text(_), Ident::Number(_)) => Ordering::Greater,
        }
    }
}

impl PartialOrd for Ident {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Version {
    /// SemVer precedence: first the core; then a version with a pre-release sorts before one
    /// without; then the pre-release identifiers are compared one by one, and the shorter set sorts
    /// first.
    fn cmp(&self, other: &Self) -> Ordering {
        self.core
            .cmp(&other.core)
            .then_with(|| match (self.pre.is_empty(), other.pre.is_empty()) {
                (true, true) => Ordering::Equal,
                (true, false) => Ordering::Greater,
                (false, true) => Ordering::Less,
                (false, false) => self.pre.cmp(&other.pre),
            })
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// The latest release reported by the source.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Release {
    /// The version of the release: `0.23.0` (of its tag `v0.23.0`).
    pub version: String,
    /// The release page (its notes and the archives to download).
    pub url: String,
    /// When it was published, as reported by the source (ISO 8601); absent if not reported.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub published_at: Option<String>,
}

/// Why a check did not get the latest release. The text is for the log; the user sees only «Не
/// вдалося перевірити».
#[derive(Debug, Clone, PartialEq, Eq)]
#[repr(transparent)]
pub struct Failure(pub String);

/// Asks `url` for the latest release, waiting at most `timeout`.
pub fn fetch(url: &str, timeout: Duration) -> Result<Release, Failure> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(timeout))
        .http_status_as_error(false)
        .user_agent(concat!("chekchek/", env!("CARGO_PKG_VERSION")))
        .build()
        .into();
    let mut response = agent
        .get(url)
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .call()
        // ureq's message names the host and the kind of failure (a timeout among them)
        .map_err(|e| Failure(format!("немає відповіді: {e}")))?;
    let status = response.status().as_u16();
    if !(200..300).contains(&status) {
        // 404 means there is no release yet or the repository is not public (a private one also
        // returns 404)
        return Err(Failure(format!("джерело відповіло {status}")));
    }
    let text = response
        .body_mut()
        .with_config()
        .limit(MAX_ANSWER)
        .read_to_string()
        .map_err(|e| Failure(format!("відповідь не прочитано: {e}")))?;
    release_of(&text)
}

/// Reads the release from a `GET /repos/{owner}/{repo}/releases/latest` response: `tag_name` (a
/// version with an optional `v`), `html_url`, `published_at`. A draft or pre-release is not the
/// latest release (that endpoint never returns them, but a fake source might).
pub fn release_of(text: &str) -> Result<Release, Failure> {
    let answer: Answer = serde_json::from_str(text).map_err(|e| {
        if e.is_syntax() || e.is_eof() {
            Failure("відповідь — не JSON".into())
        } else {
            Failure(format!("відповідь — не випуск GitHub: {e}"))
        }
    })?;
    if answer.draft || answer.prerelease {
        return Err(Failure("останній випуск — чернетка або попередній".into()));
    }
    let tag = answer
        .tag_name
        .ok_or_else(|| Failure("у відповіді немає мітки випуску".into()))?;
    let version = Version::parse(&tag).ok_or_else(|| {
        let shown: String = tag.chars().take(40).collect();
        Failure(format!("мітка випуску «{shown}» — не номер версії"))
    })?;
    let url = answer
        .html_url
        .filter(|u| u.starts_with("https://") || u.starts_with("http://"))
        .ok_or_else(|| Failure("у відповіді немає сторінки випуску".into()))?;
    Ok(Release {
        version: version.as_str().to_string(),
        url,
        published_at: answer.published_at,
    })
}

/// The fields of the GitHub response that the check reads (the rest are ignored).
#[derive(Deserialize)]
struct Answer {
    tag_name: Option<String>,
    html_url: Option<String>,
    published_at: Option<String>,
    /// If absent, not a draft (the API always sends it; a fake source may not).
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
}

/// `update-check.json`: what the checks found.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Record {
    /// The latest release of the last successful check.
    pub latest: Option<Release>,
    /// When the last successful check was.
    pub checked_at: Option<DateTime<Utc>>,
    /// When the last attempt was, successful or not.
    pub attempted_at: Option<DateTime<Utc>>,
    /// Why the last attempt failed; `None` if it did not.
    pub failure: Option<String>,
}

impl Record {
    fn file(layout: &Layout) -> PathBuf {
        layout.root().join(STATE_FILE)
    }

    /// The record in the data directory. It is empty if there is none, or if it cannot be read
    /// (which is logged); the next check writes it anew.
    pub fn load(layout: &Layout) -> Record {
        match std::fs::read(Record::file(layout)) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|e| {
                tracing::warn!("{STATE_FILE} не прочитано ({e}): перевірка почнеться заново");
                Record::default()
            }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Record::default(),
            Err(e) => {
                tracing::warn!("{STATE_FILE} не прочитано ({e}): перевірка почнеться заново");
                Record::default()
            }
        }
    }

    pub fn save(&self, layout: &Layout) -> std::io::Result<()> {
        let mut bytes = serde_json::to_vec_pretty(self).map_err(std::io::Error::other)?;
        bytes.push(b'\n');
        crate::paths::write_atomic(&Record::file(layout), &bytes)
    }
}

/// What the user is told about new versions (`server.updateCheck.get` → `status`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum UpdateStatus {
    /// The build does not check for new versions (it names no source, like every build except the
    /// downloadable ones), or the server is not `ledgerd app`.
    Unavailable,
    /// The user switched the check off (`settings.json` → `updateCheck.enabled`).
    Off,
    /// Not checked yet (the first check of the start is on its way).
    Waiting,
    /// The program is of the latest released version (or newer).
    Latest,
    /// A newer version is released (`latest`).
    Newer,
    /// The last check failed (no network, the source does not answer or answers nonsense): no
    /// newer version is known.
    Failed,
}

/// The check state returned by `server.updateCheck.get`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCheck {
    /// `UNAVAILABLE` if the build has no check, `OFF` if the user switched it off, otherwise what
    /// the last check found.
    pub status: UpdateStatus,
    /// The version of this program: `0.22.0`.
    pub current_version: String,
    /// The latest known release: with `NEWER`, the newer one; with `LATEST`, the one this program
    /// is; absent otherwise.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub latest: Option<Release>,
    /// The time of the last successful check (ISO 8601, UTC); absent if there was none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checked_at: Option<String>,
    /// «Пізніше» was chosen on the notice about `latest` since startup: the notice is not shown
    /// again until the next start (the header mark and «Про програму» stay).
    pub postponed: bool,
    /// Whether the caller may switch the check and postpone the notice (`server.updateCheck.set`):
    /// the user at the computer of `ledgerd app`.
    pub may_change: bool,
}

impl UpdateCheck {
    /// A server without the check: no source in the build, or `ledgerd serve`.
    pub fn unavailable() -> UpdateCheck {
        UpdateCheck {
            status: UpdateStatus::Unavailable,
            current_version: env!("CARGO_PKG_VERSION").to_string(),
            latest: None,
            checked_at: None,
            postponed: false,
            may_change: false,
        }
    }
}

/// The checks of one process: the source, the record, the switch (checked by the [`Job`] of the queue).
pub struct Updates {
    source: String,
    layout: Layout,
    timeout: Duration,
    current: Version,
    inner: Mutex<Inner>,
}

impl std::fmt::Debug for Updates {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Updates")
            .field("source", &self.source)
            .field("current", &self.current.as_str())
            .finish_non_exhaustive()
    }
}

#[derive(Debug)]
struct Inner {
    record: Record,
    enabled: bool,
    /// This process has made a check (a failure from an earlier run is retried at startup).
    tried: bool,
    /// The version whose notice the user postponed in this run.
    postponed: Option<String>,
}

impl Updates {
    /// The checks of `source` over the data directory of `layout`, the version of the program
    /// `current`: the record and the switch read from the files.
    pub fn new(layout: Layout, source: String, current: Version) -> Updates {
        let record = Record::load(&layout);
        let enabled = Settings::load(&layout).update_check.enabled;
        Updates {
            source,
            layout,
            timeout: TIMEOUT,
            current,
            inner: Mutex::new(Inner {
                record,
                enabled,
                tried: false,
                postponed: None,
            }),
        }
    }

    /// Another timeout of a request (a test of a source that does not answer).
    pub fn with_timeout(mut self, timeout: Duration) -> Updates {
        self.timeout = timeout;
        self
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// What the user is told; `may_change` is the caller's.
    pub fn status(&self, may_change: bool) -> UpdateCheck {
        let inner = self.lock();
        let known = inner
            .record
            .latest
            .as_ref()
            .and_then(|r| Version::parse(&r.version).map(|v| (v, r.clone())));
        let newer = known
            .as_ref()
            .filter(|(v, _)| *v > self.current)
            .map(|(_, r)| r.clone());
        let status = if !inner.enabled {
            UpdateStatus::Off
        } else if newer.is_some() {
            // Once found, a newer version stays known even if a later check fails.
            UpdateStatus::Newer
        } else if inner.record.failure.is_some() {
            UpdateStatus::Failed
        } else if known.is_some() {
            UpdateStatus::Latest
        } else {
            UpdateStatus::Waiting
        };
        let latest = match status {
            UpdateStatus::Newer => newer,
            UpdateStatus::Latest => known.map(|(_, r)| r),
            UpdateStatus::Unavailable
            | UpdateStatus::Off
            | UpdateStatus::Waiting
            | UpdateStatus::Failed => None,
        };
        let postponed = match (&latest, &inner.postponed) {
            (Some(r), Some(p)) => status == UpdateStatus::Newer && r.version == *p,
            (Some(_) | None, None) | (None, Some(_)) => false,
        };
        UpdateCheck {
            status,
            current_version: self.current.as_str().to_string(),
            latest,
            checked_at: inner.record.checked_at.map(|t| t.to_rfc3339()),
            postponed,
            may_change,
        }
    }

    /// Switches the check on or off (`settings.json`). When switching it on, the caller submits the
    /// [`Job`] again, which checks immediately if a check is due.
    pub fn set_enabled(&self, enabled: bool) -> std::io::Result<()> {
        let mut inner = self.lock();
        Settings::update(&self.layout, |s| s.update_check.enabled = enabled)?;
        inner.enabled = enabled;
        Ok(())
    }

    /// «Пізніше» on the notice about `version`: it is not shown again until the next start.
    pub fn postpone(&self, version: &str) {
        self.lock().postponed = Some(version.to_string());
    }

    /// When the next check is due; `None` if switched off.
    fn due(&self, inner: &Inner, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
        if !inner.enabled {
            return None;
        }
        let r = &inner.record;
        let Some(attempted) = r.attempted_at else {
            return Some(now);
        };
        // A failure from an earlier run is retried at startup; a clock set back does not postpone
        // the check forever.
        if (r.failure.is_some() && !inner.tried) || attempted > now + EVERY {
            return Some(now);
        }
        Some(match (&r.failure, r.checked_at) {
            (Some(_), _) => attempted + AFTER_FAILURE,
            (None, Some(ok)) => ok + EVERY,
            (None, None) => now,
        })
    }

    /// Queries the source once and keeps the response (also in the record of the data directory).
    pub fn check_now(&self) -> Result<Release, Failure> {
        let answer = fetch(&self.source, self.timeout);
        let now = crate::clock::now();
        let mut inner = self.lock();
        inner.tried = true;
        inner.record.attempted_at = Some(now);
        match &answer {
            Ok(release) => {
                inner.record.latest = Some(release.clone());
                inner.record.checked_at = Some(now);
                inner.record.failure = None;
                tracing::info!(
                    latest = %release.version,
                    current = %self.current.as_str(),
                    "перевірено нові версії"
                );
            }
            Err(Failure(why)) => {
                inner.record.failure = Some(why.clone());
                tracing::info!("нові версії не перевірено: {why}");
            }
        }
        if let Err(e) = inner.record.save(&self.layout) {
            tracing::warn!("{STATE_FILE} не записано: {e}");
        }
        answer
    }

    /// One slice of the [`Job`]: checks if [`Updates::due`] and returns the pause until the next
    /// check (at most [`LONGEST_SLEEP`]), or `None` if switched off (the job ends; switching the
    /// check on submits it again).
    fn slice(&self) -> Option<Duration> {
        let now = crate::clock::now();
        let due = self.due(&self.lock(), now)?;
        let now = if due <= now {
            // The record keeps the outcome, and the status reports a failure.
            let _checked = self.check_now();
            crate::clock::now()
        } else {
            now
        };
        let next = self.due(&self.lock(), now)?;
        // saturate: a moment in the past is due immediately (a negative duration cannot be slept)
        let pause = (next - now).to_std().unwrap_or(Duration::ZERO);
        Some(pause.min(LONGEST_SLEEP))
    }
}

/// The checks as a job of the server's single queue (`crate::jobs`, rule `threads`): a slice checks
/// when due and comes back at the next due time; a request waits at most [`TIMEOUT`].
pub struct Job(Arc<Updates>);

impl Job {
    pub fn new(updates: Arc<Updates>) -> Job {
        Job(updates)
    }
}

impl crate::jobs::ServiceJob for Job {
    fn kind(&self) -> crate::jobs::JobKind {
        crate::jobs::JobKind::UpdateCheck
    }
    fn base(&self) -> Option<String> {
        None
    }
    fn run(&mut self, _env: &crate::jobs::JobEnv<'_>) -> crate::jobs::Progress {
        match self.0.slice() {
            Some(pause) => crate::jobs::Progress::Again(pause),
            None => crate::jobs::Progress::Done,
        }
    }
}

/// The checks of `ledgerd app` over `layout`, if the build or the startup names a source
/// (`crate::jobs::start_service_work` submits their [`Job`]); `None` means no check (logged).
pub fn configured(layout: &Layout, env: crate::config::Env<'_>) -> Option<Arc<Updates>> {
    let Some(source) = source_of(env) else {
        tracing::debug!("перевірки нових версій у цій збірці немає");
        return None;
    };
    let Some(current) = Version::of_program() else {
        tracing::warn!(
            version = env!("CARGO_PKG_VERSION"),
            "версія програми — не SemVer: нові версії не перевіряються"
        );
        return None;
    };
    Some(Arc::new(Updates::new(layout.clone(), source, current)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &str) -> Version {
        Version::parse(s).unwrap()
    }

    /// Versions sort as in the SemVer 2.0 example of item 11.4, with the core compared first.
    #[test]
    fn the_versions_are_in_the_order_of_semver() {
        let order = [
            "0.9.9",
            "0.22.0",
            "0.22.1",
            "0.23.0",
            "1.0.0-alpha",
            "1.0.0-alpha.1",
            "1.0.0-alpha.beta",
            "1.0.0-beta",
            "1.0.0-beta.2",
            "1.0.0-beta.11",
            "1.0.0-rc.1",
            "1.0.0",
            "1.0.10",
            "2.0.0",
            "10.0.0",
        ];
        for pair in order.windows(2) {
            assert!(v(pair[0]) < v(pair[1]), "{} < {}", pair[0], pair[1]);
        }
        // A tag with `v`, the build ignored.
        assert_eq!(v("v0.23.0").cmp(&v("0.23.0")), Ordering::Equal);
        assert_eq!(v("0.23.0+ce.1").cmp(&v("0.23.0")), Ordering::Equal);
        assert_eq!(v("v0.23.0").as_str(), "0.23.0");
    }

    #[test]
    fn what_is_not_a_version() {
        for bad in [
            "",
            "ce-tree-e54d81b9bc6b",
            "0.23",
            "0.23.0.1",
            "01.2.3",
            "1.2.x",
            "1.2.3-",
            "1.2.3-a..b",
            "1.2.3-01",
            "latest",
            "v",
        ] {
            assert!(Version::parse(bad).is_none(), "{bad:?}");
        }
        assert!(Version::of_program().is_some());
    }

    #[test]
    fn the_answer_of_github_gives_the_version_the_page_and_the_date() {
        let answer = r#"{"tag_name":"v0.23.0","name":"chekchek 0.23.0","html_url":"https://github.com/example-org/oblik/releases/tag/v0.23.0","published_at":"2026-12-24T10:00:00Z","draft":false,"prerelease":false,"body":"Що нового"}"#;
        assert_eq!(
            release_of(answer),
            Ok(Release {
                version: "0.23.0".into(),
                url: "https://github.com/example-org/oblik/releases/tag/v0.23.0".into(),
                published_at: Some("2026-12-24T10:00:00Z".into()),
            })
        );
        for (bad, why) in [
            ("<html>", "не JSON"),
            ("{}", "мітки випуску"),
            ("[1, 2]", "не випуск GitHub"),
            (
                r#"{"tag_name":5,"html_url":"https://x"}"#,
                "не випуск GitHub",
            ),
            (
                r#"{"tag_name":"ce-tree-1","html_url":"https://x"}"#,
                "не номер версії",
            ),
            (
                r#"{"tag_name":"v1.0.0","html_url":"javascript:alert(1)"}"#,
                "сторінки",
            ),
            (
                r#"{"tag_name":"v1.0.0","html_url":"https://x","draft":true}"#,
                "чернетка",
            ),
        ] {
            let Err(Failure(text)) = release_of(bad) else {
                panic!("{bad} is not a release");
            };
            assert!(text.contains(why), "{bad}: {text}");
        }
    }

    #[test]
    fn the_source_is_of_the_start_else_of_the_build() {
        let env = |value: Option<&'static str>| {
            move |name: &str| {
                (name == URL_ENV)
                    .then_some(value)
                    .flatten()
                    .map(str::to_string)
            }
        };
        assert_eq!(
            source_of(&env(Some(" http://127.0.0.1:9/latest "))),
            Some("http://127.0.0.1:9/latest".into())
        );
        assert_eq!(source_of(&env(Some("off"))), None);
        // Tests are built without a source, so only the variable provides one.
        assert_eq!(source_of(&env(None)), None);
        assert_eq!(source_of(&env(Some(""))), None);
    }

    fn updates(dir: &std::path::Path, current: &str) -> Updates {
        Updates::new(
            Layout::new(dir),
            "http://127.0.0.1:9/never".into(),
            v(current),
        )
    }

    fn release(version: &str) -> Release {
        Release {
            version: version.into(),
            url: format!("https://example.invalid/{version}"),
            published_at: None,
        }
    }

    #[test]
    fn the_status_compares_the_latest_with_the_program() {
        let dir = tempfile::tempdir().unwrap();
        let u = updates(dir.path(), "0.22.0");
        assert_eq!(u.status(true).status, UpdateStatus::Waiting);
        let now = Utc::now();
        let set = |latest: Option<&str>, failure: Option<&str>| {
            let mut inner = u.lock();
            inner.record = Record {
                latest: latest.map(release),
                checked_at: latest.map(|_| now),
                attempted_at: Some(now),
                failure: failure.map(str::to_string),
            };
        };
        set(Some("0.22.0"), None);
        let s = u.status(true);
        assert_eq!(s.status, UpdateStatus::Latest);
        assert_eq!(s.latest.unwrap().version, "0.22.0");
        set(Some("0.21.3"), None);
        assert_eq!(u.status(true).status, UpdateStatus::Latest);
        set(Some("0.23.0"), None);
        let s = u.status(false);
        assert_eq!(s.status, UpdateStatus::Newer);
        assert_eq!(s.latest.unwrap().version, "0.23.0");
        assert!(!s.may_change && !s.postponed);
        // A newer version, once found, stays known when the next check fails.
        set(Some("0.23.0"), Some("немає відповіді"));
        assert_eq!(u.status(true).status, UpdateStatus::Newer);
        set(Some("0.22.0"), Some("джерело відповіло 404"));
        let s = u.status(true);
        assert_eq!(s.status, UpdateStatus::Failed);
        assert!(s.latest.is_none());
        set(None, Some("джерело відповіло 404"));
        assert_eq!(u.status(true).status, UpdateStatus::Failed);
        // «Пізніше» of this version, in this process
        set(Some("0.23.0"), None);
        u.postpone("0.23.0");
        assert!(u.status(true).postponed);
        set(Some("0.24.0"), None);
        assert!(!u.status(true).postponed, "another version is told again");
    }

    #[test]
    fn a_check_is_due_at_the_start_once_a_day_and_an_hour_after_a_failure() {
        let dir = tempfile::tempdir().unwrap();
        let u = updates(dir.path(), "0.22.0");
        let now = Utc::now();
        let due = |record: Record, tried: bool| {
            let mut inner = u.lock();
            inner.record = record;
            inner.tried = tried;
            u.due(&inner, now)
        };
        // never checked
        assert_eq!(due(Record::default(), false), Some(now));
        // Checked an hour ago: tomorrow.
        let ok = Record {
            latest: Some(release("0.22.0")),
            checked_at: Some(now - chrono::TimeDelta::hours(1)),
            attempted_at: Some(now - chrono::TimeDelta::hours(1)),
            failure: None,
        };
        assert_eq!(
            due(ok.clone(), false),
            Some(now + chrono::TimeDelta::hours(23))
        );
        // Checked two days ago: due now.
        let old = Record {
            checked_at: Some(now - chrono::TimeDelta::days(2)),
            attempted_at: Some(now - chrono::TimeDelta::days(2)),
            ..ok.clone()
        };
        assert!(due(old, false).unwrap() < now);
        // Failed in an earlier run: due at startup; failed in this one: due an hour after the
        // attempt.
        let failed = Record {
            failure: Some("немає відповіді".into()),
            attempted_at: Some(now - chrono::TimeDelta::minutes(10)),
            ..ok.clone()
        };
        assert_eq!(due(failed.clone(), false), Some(now));
        assert_eq!(
            due(failed, true),
            Some(now + chrono::TimeDelta::minutes(50))
        );
        // a clock moved back
        let ahead = Record {
            attempted_at: Some(now + chrono::TimeDelta::days(3)),
            checked_at: Some(now + chrono::TimeDelta::days(3)),
            ..ok
        };
        assert_eq!(due(ahead, true), Some(now));
        // switched off: never
        u.set_enabled(false).unwrap();
        assert_eq!(due(Record::default(), false), None);
        assert_eq!(u.status(true).status, UpdateStatus::Off);
        assert!(
            !Settings::load(&Layout::new(dir.path()))
                .update_check
                .enabled
        );
    }

    #[test]
    fn the_record_survives_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let layout = Layout::new(dir.path());
        let record = Record {
            latest: Some(release("0.23.0")),
            checked_at: Some(Utc::now()),
            attempted_at: Some(Utc::now()),
            failure: None,
        };
        record.save(&layout).unwrap();
        assert_eq!(Record::load(&layout), record);
        std::fs::write(dir.path().join(STATE_FILE), b"not json").unwrap();
        assert_eq!(Record::load(&layout), Record::default());
    }
}
