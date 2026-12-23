//! The title and Markdown body of a bug report's issue.
//!
//! The body is written for a user and for a triage agent. It holds the description, the environment
//! as a table, the screenshot inline with links to `screenshot.png` and `context.json`, a «Як
//! відтворити» outline built from the last RPC calls, then collapsible sections with the calls, the
//! client errors, the open page as JSON and the tail of the server log. A ticket of the tester's
//! kit (`client.qa` in the context) gets no outline: its description already says how to reproduce
//! the finding (the steps, the reproduction module), and an outline of «open the page `/`» would
//! only mislead. GitHub rejects a body over 65 536 characters, so the sections share the space left
//! after the head and are cut with a note; the full data always stays in `context.json`.

use serde_json::Value;

/// GitHub's limit of an issue body, in characters (UTF-16 code units are counted, the
/// stricter measure).
pub const GITHUB_BODY_LIMIT: usize = 65_536;
/// What a body may take by default: the limit less a margin.
pub const DEFAULT_BUDGET: usize = 64_000;
/// GitHub's limit of an issue title.
pub const TITLE_LIMIT: usize = 256;
/// Steps of «Як відтворити».
const HINT_CALLS: usize = 12;
/// The maximum number of parameter characters per step.
const HINT_PARAMS: usize = 160;
/// Below this a section is replaced by a note instead of a stub.
const MIN_SECTION: usize = 400;

/// Who sent the report.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize, engine::CodeEnum,
)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Source {
    /// A tester in the program.
    #[value(code = "APP", label = "людина в програмі")]
    App,
    /// An AI agent (the CLI or `/rpc`).
    #[value(code = "AGENT", label = "агент")]
    Agent,
}

impl Source {
    /// The label of the issue.
    pub fn issue_label(self) -> &'static str {
        match self {
            Source::App => "from-app",
            Source::Agent => "from-agent",
        }
    }
}

/// What the body is built from besides the context.
#[derive(Debug, Clone)]
pub struct BodyInput<'a> {
    pub id: &'a str,
    pub created_at: &'a str,
    pub title: &'a str,
    pub description: &'a str,
    pub source: Source,
    /// `{client, server}`: the content of `context.json` without the texts above.
    pub context: &'a Value,
    /// Page of the screenshot on GitHub (`…/blob/main/…/screenshot.png`).
    pub screenshot_url: Option<&'a str>,
    /// Page of `context.json`.
    pub context_url: Option<&'a str>,
}

/// `[chekchek] <title>`, cut to GitHub's limit.
pub fn issue_title(title: &str) -> String {
    let one_line = title.split_whitespace().collect::<Vec<_>>().join(" ");
    cut_chars(&format!("[chekchek] {one_line}"), TITLE_LIMIT - 1)
}

/// Length as GitHub counts it (UTF-16 code units: never less than the characters).
pub fn body_len(s: &str) -> usize {
    s.encode_utf16().count()
}

/// The body within `budget` characters.
pub fn issue_body(b: &BodyInput<'_>, budget: usize) -> String {
    let client = &b.context["client"];
    let server = &b.context["server"];
    let mut head = String::new();
    head.push_str(&format!(
        // term-exception: oblik-yak-nazva-prohramy: the head of a ticket of the private channel of
        // reports, in the format the testers' tools read
        "> Повідомлення з програми chekchek · {} · `{}` · {}\n\n",
        b.source.label(),
        b.id,
        b.created_at
    ));
    head.push_str("### Опис\n\n");
    let description = b.description.trim();
    if description.is_empty() {
        head.push_str("_Опису немає._\n\n");
    } else {
        head.push_str(&cut_chars(description, budget / 3));
        head.push_str("\n\n");
    }
    head.push_str(&environment(client, server, b.source));
    head.push_str(&attachments(b.screenshot_url, b.context_url));
    if !is_kit_ticket(client) {
        head.push_str(&reproduce(client));
    }

    let mut sections = vec![
        Section::json(
            "Виклики RPC",
            &client["rpcCalls"],
            Cut::KeepEnd,
            "останні виклики клієнта: метод, параметри, тривалість, помилка",
        ),
        Section::json(
            "Помилки клієнта",
            &client["errors"],
            Cut::KeepEnd,
            "помилки Flutter, необроблені помилки й показані повідомлення про помилки",
        ),
        Section::page(&client["page"]),
        Section::log(&server["logTail"]),
    ];
    sections.retain(|s| !s.content.is_empty());
    let footer =
        "\n---\n_Повні дані — у `context.json`. Мітки: `bug-report`, `from-app` / `from-agent`._\n";
    let used = body_len(&head) + body_len(footer);
    let rendered = share(&mut sections, budget.saturating_sub(used));
    let mut body = head;
    body.push_str(&rendered);
    body.push_str(footer);
    if body_len(&body) > budget {
        // A head that alone is too long (a huge description): cut, keep valid UTF-8.
        let mut cut = cut_units(&body, budget.saturating_sub(80));
        cut.push_str("\n\n_… обрізано: повністю — у `context.json`._\n");
        return cut;
    }
    body
}

fn environment(client: &Value, server: &Value, source: Source) -> String {
    let mut rows: Vec<(&str, String)> = Vec::new();
    let mut push = |name: &'static str, value: String| {
        if !value.trim().is_empty() {
            rows.push((name, value));
        }
    };
    push("Версія програми", text(&server["appVersion"]));
    push("Збірка сервера", text(&server["build"]));
    push(
        "Збірка клієнта",
        join(&[
            text(&client["app"]["version"]),
            text(&client["app"]["build"]),
        ]),
    );
    push(
        "ОС сервера",
        join(&[text(&server["os"]), text(&server["arch"])]),
    );
    push("Режим сервера", text(&server["mode"]));
    push("Формат даних", text(&server["formatEpoch"]));
    push("Версія схеми бази", text(&server["schemaVersion"]));
    push(
        "База",
        named(&server["base"])
            .or_else(|| named(&client["base"]))
            // saturate: a report without a database name has an empty value in the environment
            // table
            .unwrap_or_default(),
    );
    push(
        "Організація",
        // saturate: a report without the name of the organization has an empty value in the table of the environment
        named(&client["organization"]).unwrap_or_default(),
    );
    push("Робочий період", text(&client["period"]));
    push(
        "Користувач",
        named(&server["user"])
            .or_else(|| named(&client["user"]))
            // saturate: a report without the name of the user has an empty value in the table of the environment
            .unwrap_or_default(),
    );
    push("Платформа клієнта", text(&client["platform"]));
    push("Браузер", text(&client["userAgent"]));
    push("Вікно", window(&client["window"]));
    push("Сторінка", code(&text(&client["route"])));
    push(
        "Звідки запит",
        join(&[text(&server["peer"]), text(&server["agent"])]),
    );
    push("Джерело", format!("`{}`", source.issue_label()));
    let mut out = String::from("### Середовище\n\n| Параметр | Значення |\n|---|---|\n");
    for (name, value) in rows {
        out.push_str(&format!("| {name} | {} |\n", cell(&value)));
    }
    out.push('\n');
    out
}

fn attachments(screenshot: Option<&str>, context: Option<&str>) -> String {
    let mut out = String::new();
    if let Some(url) = screenshot {
        out.push_str(&format!(
            "### Знімок екрана\n\n![Знімок екрана]({url}?raw=true)\n\n"
        ));
    }
    let mut files = Vec::new();
    if let Some(url) = screenshot {
        files.push(format!("[screenshot.png]({url})"));
    }
    if let Some(url) = context {
        files.push(format!("[context.json]({url}) — повні дані звіту"));
    }
    if !files.is_empty() {
        out.push_str(&format!("Файли: {}\n\n", files.join(" · ")));
    }
    out
}

/// Methods that do not tell what the user did: metadata, settings of the interface, presence.
fn is_noise(method: &str) -> bool {
    const PREFIXES: &[&str] = &["meta.", "ui.prefs.", "presence.", "help.", "bug."];
    const EXACT: &[&str] = &[
        "rpc.discover",
        "system.info.get",
        "auth.status.get",
        "session.list",
        "infobase.list",
        "infobase.template.list",
    ];
    PREFIXES.iter().any(|p| method.starts_with(p)) || EXACT.contains(&method)
}

/// A ticket composed by the tester's kit: its context carries `qa`.
fn is_kit_ticket(client: &Value) -> bool {
    client["qa"].is_object()
}

fn reproduce(client: &Value) -> String {
    let mut out = String::from("### Як відтворити\n\n");
    let mut n = 1;
    out.push_str(&format!(
        "{n}. Свіжа демо-база (`ledgerd seed-demo` або екран входу → «Керування базами…» → «Створити базу…» з демо-шаблоном) чи база, де це сталося"
    ));
    if let Some(org) = named(&client["organization"]) {
        out.push_str(&format!(", організація {}", org));
    }
    if let Some(p) = client["period"].as_str().filter(|p| !p.is_empty()) {
        out.push_str(&format!(", робочий період {p}"));
    }
    out.push_str(".\n");
    n += 1;
    if let Some(route) = client["route"].as_str().filter(|r| !r.is_empty()) {
        out.push_str(&format!("{n}. Відкрити сторінку `{route}`.\n"));
        n += 1;
    }
    let calls: Vec<&Value> = client["rpcCalls"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter(|c| c["method"].as_str().is_some_and(|m| !is_noise(m)))
                .collect()
        })
        // saturate: a report without a list of calls has no steps to show
        .unwrap_or_default();
    if !calls.is_empty() {
        out.push_str(&format!(
            "{n}. Дії перед повідомленням (останні виклики, без метаданих):\n"
        ));
        for c in calls.iter().skip(calls.len().saturating_sub(HINT_CALLS)) {
            // saturate: a call without a method shows an empty name in the steps
            let method = c["method"].as_str().unwrap_or_default();
            let params = match &c["params"] {
                Value::Null => String::new(),
                Value::Object(m) if m.is_empty() => String::new(),
                p @ (Value::Bool(_)
                | Value::Number(_)
                | Value::String(_)
                | Value::Array(_)
                | Value::Object(_)) => format!(
                    " `{}`",
                    cut_chars(&compact(p), HINT_PARAMS).replace('`', "'")
                ),
            };
            let outcome = match &c["error"] {
                Value::Object(e) => format!(
                    " → **помилка {}**: {}",
                    text(&e["code"]),
                    cut_chars(&one_line(&text(&e["message"])), 200)
                ),
                Value::Null
                | Value::Bool(_)
                | Value::Number(_)
                | Value::String(_)
                | Value::Array(_) => String::new(),
            };
            out.push_str(&format!("   - `{method}`{params}{outcome}\n"));
        }
    }
    out.push_str("\n_Нарис складено з останніх викликів клієнта; уточнюйте за описом._\n\n");
    out
}

/// Which end of a long section stays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Cut {
    KeepStart,
    KeepEnd,
}

struct Section {
    summary: String,
    hint: &'static str,
    lang: &'static str,
    content: String,
    cut: Cut,
}

impl Section {
    fn json(title: &str, v: &Value, cut: Cut, hint: &'static str) -> Section {
        let (count, content) = match v {
            Value::Array(a) if !a.is_empty() => (
                Some(a.len()),
                // saturate: a JSON value always serializes
                serde_json::to_string_pretty(v).unwrap_or_default(),
            ),
            Value::Null
            | Value::Bool(_)
            | Value::Number(_)
            | Value::String(_)
            | Value::Array(_)
            | Value::Object(_) => (None, String::new()),
        };
        Section {
            summary: match count {
                Some(n) => format!("{title} ({n})"),
                None => title.to_string(),
            },
            hint,
            lang: "json",
            content,
            cut,
        }
    }

    fn page(v: &Value) -> Section {
        let kind = match v["kind"].as_str() {
            Some("document") => "документ",
            Some("catalogItem") => "елемент довідника",
            Some("report") => "параметри звіту",
            _ => "дані сторінки",
        };
        let title = v["title"].as_str().filter(|t| !t.is_empty());
        let content = match v {
            Value::Object(m) if !m.is_empty() => {
                // saturate: a page without «data» shows the whole value, and a JSON value always serializes
                serde_json::to_string_pretty(v.get("data").unwrap_or(v)).unwrap_or_default()
            }
            Value::Null
            | Value::Bool(_)
            | Value::Number(_)
            | Value::String(_)
            | Value::Array(_)
            | Value::Object(_) => String::new(),
        };
        Section {
            summary: match title {
                Some(t) => format!("Відкрита сторінка: {kind} «{}»", one_line(t)),
                None => format!("Відкрита сторінка: {kind}"),
            },
            hint: "те, що було відкрито на екрані, у JSON",
            lang: "json",
            content,
            cut: Cut::KeepStart,
        }
    }

    fn log(v: &Value) -> Section {
        let lines: Vec<&str> = v
            .as_array()
            .map(|a| a.iter().filter_map(Value::as_str).collect())
            // saturate: a section without a list of lines has no lines
            .unwrap_or_default();
        Section {
            summary: format!("Журнал сервера (останні {} рядків)", lines.len()),
            hint: "кінець журналу ledgerd на момент повідомлення",
            lang: "text",
            content: lines.join("\n"),
            cut: Cut::KeepEnd,
        }
    }

    /// The section with its content cut to `room` characters of the whole section.
    fn render(&self, room: Option<usize>) -> String {
        let fence = fence_for(&self.content);
        let wrap = |content: &str, note: &str| {
            format!(
                "<details><summary>{}</summary>\n\n_{}_{note}\n\n{fence}{}\n{content}\n{fence}\n\n</details>\n\n",
                self.summary, self.hint, self.lang
            )
        };
        let full = wrap(&self.content, "");
        let Some(room) = room else { return full };
        if body_len(&full) <= room {
            return full;
        }
        let note = " · **обрізано**: повністю — у `context.json`";
        let overhead = body_len(&wrap("", note)) + 8;
        if room < overhead + MIN_SECTION {
            return format!(
                "<details><summary>{}</summary>\n\n_Не вмістилося в повідомлення: повністю — у `context.json`._\n\n</details>\n\n",
                self.summary
            );
        }
        let keep = room - overhead;
        let content = match self.cut {
            Cut::KeepStart => format!("{}\n…", cut_units(&self.content, keep)),
            Cut::KeepEnd => format!("…\n{}", tail_units(&self.content, keep)),
        };
        wrap(&content, note)
    }
}

/// Renders the sections in their order, sharing `room` among them: a section that needs less
/// than its share leaves the rest to the others (water filling).
fn share(sections: &mut [Section], room: usize) -> String {
    let full: Vec<usize> = sections.iter().map(|s| body_len(&s.render(None))).collect();
    let mut caps = vec![0usize; sections.len()];
    let mut order: Vec<usize> = (0..sections.len()).collect();
    order.sort_by_key(|&i| full[i]);
    let mut left = room;
    for (k, &i) in order.iter().enumerate() {
        let fair = left / (order.len() - k);
        caps[i] = full[i].min(fair);
        left -= caps[i];
    }
    sections
        .iter()
        .zip(caps)
        .map(|(s, cap)| s.render(Some(cap)))
        .collect()
}

/// A code fence longer than any run of backticks in `content`.
fn fence_for(content: &str) -> String {
    let mut longest = 0;
    let mut run = 0;
    for c in content.chars() {
        if c == '`' {
            run += 1;
            longest = longest.max(run);
        } else {
            run = 0;
        }
    }
    "`".repeat((longest + 1).max(3))
}

fn text(v: &Value) -> String {
    match v {
        Value::String(s) => s.trim().to_string(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Null | Value::Array(_) | Value::Object(_) => String::new(),
    }
}

/// «Назва (id)», «Назва» or «id».
fn named(v: &Value) -> Option<String> {
    let name = text(&v["name"]);
    let id = text(&v["id"]);
    match (name.is_empty(), id.is_empty()) {
        (false, false) => Some(format!("{name} (`{id}`)")),
        (false, true) => Some(name),
        (true, false) => Some(format!("`{id}`")),
        (true, true) => None,
    }
}

fn join(parts: &[String]) -> String {
    parts
        .iter()
        .filter(|p| !p.is_empty())
        .cloned()
        .collect::<Vec<_>>()
        .join(" · ")
}

fn window(v: &Value) -> String {
    let (w, h) = (text(&v["width"]), text(&v["height"]));
    if w.is_empty() || h.is_empty() {
        return String::new();
    }
    match text(&v["devicePixelRatio"]) {
        r if r.is_empty() || r == "1" || r == "1.0" => format!("{w} × {h}"),
        r => format!("{w} × {h} (масштаб {r})"),
    }
}

fn code(s: &str) -> String {
    if s.is_empty() {
        String::new()
    } else {
        format!("`{}`", s.replace('`', "'"))
    }
}

/// A table cell: one line, `|` escaped.
fn cell(s: &str) -> String {
    one_line(s).replace('|', "\\|")
}

fn one_line(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn compact(v: &Value) -> String {
    // saturate: a JSON value always serializes
    serde_json::to_string(v).unwrap_or_default()
}

/// The first `n` characters.
fn cut_chars(s: &str, n: usize) -> String {
    let mut chars = s.chars();
    let head: String = chars.by_ref().take(n).collect();
    if chars.next().is_some() {
        format!("{head}…")
    } else {
        head
    }
}

/// The longest prefix of at most `n` UTF-16 code units.
fn cut_units(s: &str, n: usize) -> String {
    let mut units = 0;
    s.chars()
        .take_while(|c| {
            units += c.len_utf16();
            units <= n
        })
        .collect()
}

/// The longest suffix of at most `n` UTF-16 code units, from the start of a line when one is
/// near.
fn tail_units(s: &str, n: usize) -> String {
    let mut units = 0;
    let mut tail: Vec<char> = s
        .chars()
        .rev()
        .take_while(|c| {
            units += c.len_utf16();
            units <= n
        })
        .collect();
    tail.reverse();
    let tail: String = tail.into_iter().collect();
    let cut = tail.len() < s.len();
    match tail.split_once('\n') {
        Some((head, rest)) if head.len() < 400 && cut => rest.to_string(),
        Some(_) | None => tail,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn input<'a>(context: &'a Value, description: &'a str) -> BodyInput<'a> {
        BodyInput {
            id: "20261107-101500-abcdef",
            created_at: "2026-11-07T10:15:00Z",
            title: "Не проводиться реалізація",
            description,
            source: Source::App,
            context,
            screenshot_url: Some(
                "https://github.com/o/f/blob/main/reports/2026/11/x/screenshot.png",
            ),
            context_url: Some("https://github.com/o/f/blob/main/reports/2026/11/x/context.json"),
        }
    }

    fn context() -> Value {
        json!({
            "client": {
                "app": {"version": "0.3.1", "build": "v0.3.1"},
                "platform": "web",
                "userAgent": "Mozilla/5.0 (X11; Linux x86_64) Chrome/140",
                "window": {"width": 1600, "height": 900, "devicePixelRatio": 1},
                "route": "/documents/0192",
                "organization": {"id": "org-1", "name": "ТОВ «Приклад»"},
                "period": "2026-03",
                "rpcCalls": [
                    {"method": "meta.documentTypes", "params": {}, "durationMs": 3},
                    {"method": "doc.get", "params": {"id": "0192"}, "durationMs": 5},
                    {"method": "doc.save", "params": {"doc": {"type": "sale"}, "post": true},
                     "durationMs": 40, "error": {"code": 1001, "message": "Не заповнено поле «Контрагент»"}}
                ],
                "errors": [{"kind": "snack", "message": "Не заповнено поле «Контрагент»"}],
                "page": {"kind": "document", "title": "Реалізація РН-000012", "data": {"type": "sale", "number": "РН-000012"}}
            },
            "server": {
                "appVersion": "0.3.1", "build": "v0.3.1-2-gabc 2026-11-07", "os": "linux",
                "arch": "x86_64", "mode": "app", "formatEpoch": 2, "schemaVersion": "42",
                "base": {"id": "demo", "name": "Демо"}, "user": {"id": "u1", "name": "Олена"},
                "logTail": ["INFO ledgerd app запущено", "INFO помилка RPC method=doc.save code=1001"]
            }
        })
    }

    #[test]
    fn the_body_has_every_part() {
        let ctx = context();
        let body = issue_body(
            &input(&ctx, "Натиснула «Провести» — помилка."),
            DEFAULT_BUDGET,
        );
        for part in [
            "### Опис",
            "Натиснула «Провести» — помилка.",
            "### Середовище",
            "| Версія програми | 0.3.1 |",
            "| База | Демо (`demo`) |",
            "| Організація | ТОВ «Приклад» (`org-1`) |",
            "| Вікно | 1600 × 900 |",
            "| Сторінка | `/documents/0192` |",
            "| Джерело | `from-app` |",
            "![Знімок екрана](https://github.com/o/f/blob/main/reports/2026/11/x/screenshot.png?raw=true)",
            "[context.json](https://github.com/o/f/blob/main/reports/2026/11/x/context.json)",
            "### Як відтворити",
            "Відкрити сторінку `/documents/0192`",
            "`doc.save`",
            "**помилка 1001**: Не заповнено поле «Контрагент»",
            "<details><summary>Виклики RPC (3)</summary>",
            "<details><summary>Помилки клієнта (1)</summary>",
            "<details><summary>Відкрита сторінка: документ «Реалізація РН-000012»</summary>",
            "\"number\": \"РН-000012\"",
            "<details><summary>Журнал сервера (останні 2 рядків)</summary>",
            "INFO помилка RPC method=doc.save code=1001",
        ] {
            assert!(body.contains(part), "no «{part}» in\n{body}");
        }
        // Metadata calls are not steps.
        assert!(!body.contains("- `meta.documentTypes`"), "{body}");
        assert!(body_len(&body) <= DEFAULT_BUDGET);
    }

    #[test]
    fn a_ticket_of_the_kit_has_no_outline_of_the_last_calls() {
        let mut ctx = context();
        ctx["client"]["qa"] = json!({"schema": 1, "kind": "summary", "runId": "2026-11-14-nonres"});
        ctx["client"]["route"] = Value::Null;
        let mut b = input(
            &ctx,
            "### Відтворення\n\n**так** — ваду відтворено в чистій сесії",
        );
        b.source = Source::Agent;
        let body = issue_body(&b, DEFAULT_BUDGET);
        assert!(!body.contains("### Як відтворити"), "{body}");
        assert!(!body.contains("Нарис складено"), "{body}");
        assert!(
            !body.contains("| Сторінка |"),
            "a summary names no page: {body}"
        );
        for part in [
            "### Відтворення",
            "### Середовище",
            "| Робочий період | 2026-03 |",
            "<details><summary>Виклики RPC (3)</summary>",
        ] {
            assert!(body.contains(part), "no «{part}» in\n{body}");
        }
    }

    #[test]
    fn long_sections_are_cut_to_the_limit_with_a_note() {
        let mut ctx = context();
        let calls: Vec<Value> = (0..400)
            .map(|i| json!({"method": "doc.list", "params": {"filter": "ї".repeat(300), "i": i}}))
            .collect();
        ctx["client"]["rpcCalls"] = Value::Array(calls);
        ctx["server"]["logTail"] = json!(
            (0..200)
                .map(|i| format!("рядок журналу {i} {}", "x".repeat(200)))
                .collect::<Vec<_>>()
        );
        ctx["client"]["page"]["data"] = json!({"lines": "😀".repeat(40_000)});
        let body = issue_body(&input(&ctx, "Опис"), DEFAULT_BUDGET);
        assert!(body_len(&body) <= DEFAULT_BUDGET, "{}", body_len(&body));
        assert!(
            body_len(&body) > DEFAULT_BUDGET - 4_000,
            "the room is used: {}",
            body_len(&body)
        );
        assert!(body.contains("**обрізано**: повністю — у `context.json`"));
        // The newest call and the newest log line stay.
        assert!(body.contains("\"i\": 399"), "the last call is kept");
        assert!(body.contains("рядок журналу 199"));
        // Every section is still closed.
        assert_eq!(
            body.matches("<details>").count(),
            body.matches("</details>").count()
        );
        // the head is intact
        assert!(body.contains("### Як відтворити"));
    }

    #[test]
    fn a_small_budget_still_gives_a_valid_body() {
        let ctx = context();
        let description = "д".repeat(30_000);
        let body = issue_body(&input(&ctx, &description), 6_000);
        assert!(body_len(&body) <= 6_000, "{}", body_len(&body));
        assert!(body.contains("### Опис"));
    }

    #[test]
    fn fences_outgrow_backticks_of_the_content() {
        assert_eq!(fence_for("abc"), "```");
        assert_eq!(fence_for("a ``` b"), "````");
        let mut ctx = context();
        ctx["server"]["logTail"] = json!(["```", "кінець"]);
        let body = issue_body(&input(&ctx, ""), DEFAULT_BUDGET);
        assert!(body.contains("````text\n```\nкінець\n````"), "{body}");
        assert!(body.contains("_Опису немає._"));
    }

    #[test]
    fn titles_are_one_line_and_limited() {
        assert_eq!(
            issue_title("  Не\nпроводиться  "),
            "[chekchek] Не проводиться"
        );
        let long = issue_title(&"я".repeat(500));
        assert_eq!(long.chars().count(), TITLE_LIMIT); // with «…»
        assert!(long.ends_with('…'));
    }

    #[test]
    fn cutting_keeps_characters_whole() {
        assert_eq!(cut_units("аб😀в", 3), "аб");
        assert_eq!(cut_units("аб😀в", 4), "аб😀");
        assert_eq!(tail_units("аб😀в", 3), "😀в");
        assert_eq!(cut_chars("абв", 2), "аб…");
    }
}
