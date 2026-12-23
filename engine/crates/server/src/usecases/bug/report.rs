//! `bug.report {title, description?, contact?, includeData?, screenshot?, context, source?,
//! labels?}` → `{number?, url?, queued, id, reason?}`: reports a problem.
//!
//! The use case validates the report, adds what only the server knows (version, build, OS, data
//! format epoch; with `includeData` also the database, the user, the requests in progress and, for
//! delivery to GitHub, the tail of the server log) and saves it in the outbox of the data
//! directory. Delivery (to the site backend or to GitHub, `crate::bug_report`) is network work, so
//! it runs after the call without any database mutex ([`crate::usecases::Deferred`]), and a slow
//! network never stops other users. Without a network the response is `queued: true` with a
//! `reason`, and delivery is retried in the background. A report without login is accepted only
//! where the server allows it ([`super::takes_without_login`]: this computer, a server without
//! login); only there does the login screen offer the button (`auth.status.get`
//! `bugReportWithoutLogin`).
//!
//! `ledgerd bug-report` (for agents) goes through the same validation, [`prepare`] and [`deliver`]
//! ([`submit`]).

use base64::Engine as _;
use engine::usecase::{InputCtx, Validate};
use engine::{Error, FieldError};
use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::bug_report::{self, Outcome, Report as BugReport, Reporter, Source};
use crate::usecases::{Ctx, ServerUseCase};

/// Most labels besides the standard ones.
pub const MAX_LABELS: usize = 5;
/// Maximum size of a screenshot PNG.
pub const MAX_SCREENSHOT_BYTES: usize = 8 * 1024 * 1024;
/// Size of the context as JSON.
pub const MAX_CONTEXT_BYTES: usize = 4 * 1024 * 1024;

engine::input! {
    #[derive(Debug)]
    pub struct ReportInput {
        title: ["trim", "required", "string", {"max_length": 200}],
        description: ["trim", "string", {"max_length": 20000}],
        // How to reach the user with a reply (the site backend shows it only to the team).
        contact: ["trim", "string", {"max_length": 200}],
        // Database data is sent only if the user ticked «Додати дані з бази»; if the field is
        // absent (an agent, an older client), everything is sent.
        includeData: "boolean",
        // base64 of a PNG of at most MAX_SCREENSHOT_BYTES
        screenshot: ["string", {"max_length": 11200000}],
        context: ["required", "object"],
        source: {"one_of": Source},
        labels: {"list_of": ["trim", "required", {"like": "^[a-z0-9][a-z0-9:._-]{0,49}$"}]},
    }
    by_metadata { context: crate::bug_report::ClientContext }
}

/// `{number?, url?, queued, id, reason?}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct ReportOutput {
    /// The issue number (for delivery to GitHub; the site backend creates its own).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub number: Option<u64>,
    /// Link to the issue (a delivery to GitHub).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// The report waits in the outbox: it will be sent later.
    pub queued: bool,
    /// Id of the report (the directory of the outbox and of the attachments).
    pub id: String,
    /// Why the report is waiting: no connection, or a rejection with its status. The dialog shows
    /// it; it never contains a token (`ApiError` carries only the response status and message).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

impl ReportOutput {
    fn queued(id: String, reason: Option<String>) -> ReportOutput {
        ReportOutput {
            number: None,
            url: None,
            queued: true,
            id,
            reason,
        }
    }
}

pub const LABELS: &[(&str, &str)] = &[
    ("title", "Що сталося"),
    ("description", "Опис"),
    ("contact", "Контакт для відповіді"),
    ("includeData", "Додати дані з бази"),
    ("screenshot", "Знімок екрана"),
    ("context", "Контекст"),
    ("source", "Джерело"),
    ("labels", "Мітки"),
];

#[derive(Default)]
pub struct Report;

impl ServerUseCase for Report {
    const NAME: &'static str = "bug.report";
    const ACCESS: crate::usecases::ServerAccess = crate::usecases::ServerAccess::Anonymous;
    const EFFECT: engine::usecase::Effect = engine::usecase::Effect::External;
    const DESCRIPTION: &'static str =
        "Повідомити про проблему: опис, знімок екрана й технічний журнал команді програми";
    const DETAILS: &'static str = "Повідомлення про проблему: надсилає опис, знімок екрана й технічний журнал (дані бази — лише з позначкою «Додати дані з бази») на сервер повідомлень програми або ставить у чергу, якщо немає зв'язку; без входу — лише на комп'ютері, де запущено програму.";
    const LABELS: &'static [(&'static str, &'static str)] = LABELS;
    const APP_MODE_ONLY: bool = false;
    type Input = ReportInput;
    const RECEIPT: Option<crate::usecases::ServerReceipt> =
        Some(crate::usecases::ServerReceipt::Record);
    type Output = ReportOutput;

    fn result_schema() -> Option<serde_json::Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, input: ReportInput, ctx: &mut Ctx<'_>) -> Result<ReportOutput, Error> {
        let reporter = ctx
            .services()
            .bug_reports()
            .ok_or_else(super::reports_off)?;
        // Without login, only the user at this computer can report (the login screen of the local
        // program): over the network an anonymous caller could file issues with the program's
        // tokens. The login screen reads this same rule (`auth.status.get`).
        super::require_login_or_taken(ctx)?;
        check_limits(&reporter, &ctx.caller().peer)?;
        // saturate: no choice from the client means everything is sent
        let with_data = input.include_data.unwrap_or(true);
        let report = prepare(
            input,
            server_context(ctx, with_data, reporter.delivery()),
            Source::App,
        )?;
        let id = report.id.clone();
        reporter
            .save(&report)
            .map_err(|e| Error::business(format!("Повідомлення не збережено: {e}")))?;
        tracing::info!(report = %id, source = report.source.issue_label(), "повідомлення про проблему збережено");
        ctx.deferred = Some(Box::new(move || {
            Ok(serde_json::to_value(deliver(&reporter, &id))?)
        }));
        Ok(ReportOutput::queued(report.id, None))
    }
}

/// Builds a report from the validated input: decodes the screenshot, checks the limits (reporting
/// all problems together, error 1001) and attaches the server context.
pub fn prepare(input: ReportInput, server: Value, default: Source) -> Result<BugReport, Error> {
    let mut problems = Vec::new();
    let screenshot = match input.screenshot.as_deref().map(str::trim) {
        None | Some("") => None,
        Some(s) => match decode_png(s) {
            Ok(png) => Some(png),
            Err(message) => {
                problems.push(FieldError::new("screenshot", message));
                None
            }
        },
    };
    let mut labels: Vec<String> = Vec::new();
    // saturate: a request without labels has none
    for l in input.labels.unwrap_or_default() {
        if !labels.contains(&l) {
            labels.push(l);
        }
    }
    if labels.len() > MAX_LABELS {
        problems.push(FieldError::new(
            "labels",
            format!("Поле «Мітки»: не більше {MAX_LABELS} міток"),
        ));
    }
    let client = Value::Object(input.context);
    // saturate: a context is a JSON object, which always serializes
    let size = serde_json::to_vec(&client).map_or(0, |v| v.len());
    if size > MAX_CONTEXT_BYTES {
        // Tenths of a megabyte, in integers (no floating point in this workspace).
        let tenths = size * 10 / 1_048_576;
        problems.push(FieldError::new(
            "context",
            format!(
                "Поле «Контекст»: завеликий обсяг ({},{} МБ), допустимо до {} МБ",
                tenths / 10,
                tenths % 10,
                MAX_CONTEXT_BYTES / 1_048_576
            ),
        ));
    }
    Error::check(problems)?;
    // saturate: without a source, use the channel the report came through (the caller's `default`)
    let source = input.source.map_or(default, |s| s.get());
    // saturate: a request without a description has an empty one
    let mut report = BugReport::new(input.title, input.description.unwrap_or_default(), source);
    // saturate: no contact means none was given
    report.contact = input.contact.unwrap_or_default();
    // saturate: no choice from the client means everything is sent
    report.with_data = input.include_data.unwrap_or(true);
    report.labels = labels;
    report.client = client;
    report.server = server;
    report.screenshot = screenshot;
    Ok(report)
}

/// Decodes a PNG from base64 text (a `data:image/png;base64,` prefix is allowed).
fn decode_png(text: &str) -> Result<Vec<u8>, String> {
    // saturate: a text without the data-URL prefix is the base64 itself
    let text = text.strip_prefix("data:image/png;base64,").unwrap_or(text);
    let bad = || "Поле «Знімок екрана»: очікується зображення PNG у base64".to_string();
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(text.as_bytes())
        .map_err(|_| bad())?;
    if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Err(bad());
    }
    if bytes.len() > MAX_SCREENSHOT_BYTES {
        return Err(format!(
            "Поле «Знімок екрана»: зображення більше за {} МБ",
            MAX_SCREENSHOT_BYTES / 1_048_576
        ));
    }
    Ok(bytes)
}

/// Delivers report `id` and says what happened.
pub fn deliver(reporter: &Reporter, id: &str) -> ReportOutput {
    match reporter.deliver(id) {
        Outcome::Sent { number, url } => ReportOutput {
            number,
            url,
            queued: false,
            id: id.to_string(),
            reason: None,
        },
        Outcome::Queued { reason } => ReportOutput::queued(id.to_string(), Some(reason)),
    }
}

/// Scrubs from a log line anything that looks like a credential: GitHub tokens, bearer tokens,
/// `token=` / `password=` / `secret=` values and the `<base>.<secret>` session tokens of the
/// `Authorization` header. The report goes to a third party (GitHub), so the log tail is scrubbed
/// even though the logger itself never writes tokens.
pub fn scrub_secrets(line: &str) -> String {
    #[expect(
        clippy::expect_used,
        reason = "constant patterns, compiled by the unit tests of this module"
    )]
    static PATTERNS: std::sync::LazyLock<Vec<regex::Regex>> = std::sync::LazyLock::new(|| {
        [
            r"github_pat_[A-Za-z0-9_]+",
            r"gh[pousr]_[A-Za-z0-9]{20,}",
            r"(?i)bearer\s+[A-Za-z0-9._~+/=-]+",
            r#"(?i)((?:token|password|secret|authorization)["']?\s*[:=]\s*["']?)[^\s"',}]+"#,
        ]
        .iter()
        .map(|p| regex::Regex::new(p).expect("valid pattern"))
        .collect()
    });
    let mut out = line.to_string();
    for (i, re) in PATTERNS.iter().enumerate() {
        out = if i == 3 {
            re.replace_all(&out, "${1}***").into_owned()
        } else {
            re.replace_all(&out, "***").into_owned()
        };
    }
    out
}

/// What the server knows about itself (no paths, no tokens).
pub fn server_basics(mode: &str) -> Map<String, Value> {
    let mut m = Map::new();
    m.insert("appVersion".into(), json!(env!("CARGO_PKG_VERSION")));
    m.insert("build".into(), json!(crate::BUILD));
    m.insert("gitDescribe".into(), json!(env!("OBLIK_BUILD")));
    m.insert("os".into(), json!(std::env::consts::OS));
    m.insert("arch".into(), json!(std::env::consts::ARCH));
    m.insert("mode".into(), json!(mode));
    m.insert("formatEpoch".into(), json!(store::FORMAT_EPOCH));
    m.insert(
        "logTail".into(),
        json!(
            crate::logging::tail(bug_report::LOG_LINES)
                .into_iter()
                .map(|line| scrub_secrets(&line))
                .collect::<Vec<_>>()
        ),
    );
    m
}

/// Whether this is a caller without login on a server that requires one (`AuthMode::Required`).
/// Without that requirement every request runs as «Система» anyway (`ledgerd serve` without users,
/// the development mode), so the caller is not anonymous.
fn anonymous(ctx: &Ctx<'_>) -> bool {
    ctx.who().is_none() && ctx.services().auth.mode() == crate::auth::AuthMode::Required
}

/// At most this many reports per caller (peer) in [`RATE_WINDOW`].
pub const RATE_LIMIT: usize = 20;
/// The window of [`RATE_LIMIT`].
pub const RATE_WINDOW: std::time::Duration = std::time::Duration::from_secs(3600);
/// At most this many undelivered reports wait in the outbox.
pub const OUTBOX_LIMIT: usize = 200;

/// Rejects a report if the caller has sent [`RATE_LIMIT`] reports within the last [`RATE_WINDOW`],
/// or the outbox already holds [`OUTBOX_LIMIT`] undelivered ones. The count is kept per caller of
/// this outbox (its directory and the peer), so two servers in one process (the tests of one
/// binary) do not share it.
fn check_limits(reporter: &bug_report::Reporter, peer: &str) -> Result<(), Error> {
    use std::collections::HashMap;
    use std::sync::Mutex;
    use std::time::Instant;
    static SENT: std::sync::LazyLock<Mutex<HashMap<String, Vec<Instant>>>> =
        std::sync::LazyLock::new(|| Mutex::new(HashMap::new()));
    if reporter.pending().len() >= OUTBOX_LIMIT {
        return Err(Error::business(format!(
            "У черзі вже {OUTBOX_LIMIT} ненадісланих повідомлень. Перевірте зв'язок з інтернетом і спробуйте пізніше"
        )));
    }
    let now = Instant::now();
    let mut sent = SENT.lock().unwrap_or_else(|e| e.into_inner());
    let key = format!("{}|{peer}", reporter.dir().display());
    // Reports older than an hour are forgotten, and their callers with them.
    sent.retain(|_, times| {
        times.retain(|t| now.duration_since(*t) <= RATE_WINDOW);
        !times.is_empty()
    });
    let times = sent.entry(key).or_default();
    if times.len() >= RATE_LIMIT {
        return Err(Error::business(format!(
            "Забагато повідомлень за годину ({RATE_LIMIT}). Спробуйте пізніше"
        )));
    }
    times.push(now);
    Ok(())
}

/// [`server_basics`] plus, with `with_data`, the database, the user and the request's caller. The
/// log tail goes only to GitHub (a team server) and only with the data, because it shows what the
/// server's users did and the user cannot see it before sending. It is also left out without login.
fn server_context(ctx: &Ctx<'_>, with_data: bool, delivery: &bug_report::Delivery) -> Value {
    let github = matches!(delivery, bug_report::Delivery::Github(_));
    let services = ctx.services();
    let mut m = server_basics(if services.is_app_mode() {
        "app"
    } else {
        "serve"
    });
    if anonymous(ctx) || !with_data || !github {
        m.remove("logTail");
    }
    if !with_data {
        return Value::Object(m);
    }
    let base = ctx
        .who()
        .map(|s| s.base.clone())
        .or_else(|| (!services.is_app_mode()).then(|| crate::auth::SINGLE_BASE.to_string()));
    if let Some(id) = &base {
        m.insert(
            "base".into(),
            json!({"id": id, "name": services.base_name(id)}),
        );
        let schema = services
            .bases()
            // saturate: if the database directory cannot be read, there is no schema version for
            // the report context
            .ok()
            // saturate: if the database entry cannot be read, there is no schema version for the
            // report context
            .and_then(|dir| dir.entry(id).ok())
            .and_then(|e| e.schema_version);
        m.insert("schemaVersion".into(), json!(schema));
        // What the server is still doing in this database (a slow call has no log line until it
        // ends), without the report call itself.
        m.insert(
            "runningRequests".into(),
            json!(services.running.of_base(id, &["bug.report"])),
        );
    }
    if let Some(s) = ctx.who() {
        m.insert(
            "user".into(),
            json!({"id": s.user_id.to_string(), "name": s.user_name}),
        );
    }
    m.insert("peer".into(), json!(ctx.caller().peer));
    m.insert("agent".into(), json!(ctx.caller().agent));
    Value::Object(m)
}

/// The report of `ledgerd bug-report`: takes `params` as `bug.report` does, validates them by the
/// same rules, saves the report in the outbox of `reporter` and delivers it immediately.
pub fn submit(
    app: &engine::App,
    reporter: &Reporter,
    params: Value,
) -> Result<ReportOutput, Error> {
    let input = <ReportInput as Validate>::validate(params, &InputCtx::new(app, LABELS))?;
    let report = prepare(input, Value::Object(server_basics("cli")), Source::Agent)?;
    reporter
        .save(&report)
        .map_err(|e| Error::business(format!("Повідомлення не збережено: {e}")))?;
    Ok(deliver(reporter, &report.id))
}

#[cfg(test)]
mod scrub_tests {
    use super::scrub_secrets;

    #[test]
    fn credentials_are_removed_from_log_lines() {
        let line = "INFO token=abc123 password: \"p@ss\" github_pat_11AAexample_123 Bearer x.y.z ghp_abcdefghijklmnopqrstuv";
        let out = scrub_secrets(line);
        assert!(!out.contains("abc123") && !out.contains("p@ss"), "{out}");
        assert!(
            !out.contains("github_pat_11AA") && !out.contains("x.y.z") && !out.contains("ghp_abc"),
            "{out}"
        );
        assert!(out.contains("token=***"), "{out}");
        assert_eq!(
            scrub_secrets("INFO doc.save code=1001"),
            "INFO doc.save code=1001"
        );
    }
}
