//! `api.prompt`: the instruction a user gives an LLM agent together with the address and the token.
//! Like every level of [`super::discovery`], the text is a projection of the build's OpenRPC
//! document: the system and its conventions come from `api.overview`, the read-only recipes from
//! the recipe registry, the 1007 hint from the error catalogue and the number of irreversible
//! methods from `x-irreversible`. A method the build lacks is not named, so the text cannot promise
//! what the server does not do.
//!
//! The ways to reach the API ([`Transport`]) are `HTTP`, where the agent sends JSON-RPC itself and
//! the text keeps the placeholders [`URL_PLACEHOLDER`] and [`TOKEN_PLACEHOLDER`] for the client to
//! fill in, and the [`Way`]s that the composition's channels provide (`ApiCatalog::prompt_way`). A
//! channel writes the section «Як викликати» itself, so a build names only the ways it has.

use crate::platform::api::openrpc::extensions::Ext;
use std::fmt::Write as _;

use schemars::JsonSchema;
use serde::Serialize;

use super::ApiDocument;
use super::discovery::{self, Overview};

/// Where the client puts the address of `POST /rpc` (`HTTP`).
pub const URL_PLACEHOLDER: &str = "{{url}}";
/// Where the client puts the token of the agent (`HTTP`).
pub const TOKEN_PLACEHOLDER: &str = "{{token}}";

/// The way of the program itself: JSON-RPC over `POST /rpc` with a bearer token.
pub const HTTP: &str = "HTTP";
/// What `HTTP` is, for the description of the param `transport`.
pub const HTTP_HINT: &str = "агент сам надсилає JSON-RPC на адресу сервера";

/// A way to reach the API a channel of the composition brings (`ApiCatalog::prompt_way`): the
/// value of `transport`, what it is and the section «Як викликати» of the instruction.
#[derive(Debug, Clone, Copy)]
pub struct Way {
    /// The value of `transport`: capital latin letters, digits and `_`, not [`HTTP`].
    pub code: &'static str,
    /// What the way is (one sentence, without the code).
    pub hint: &'static str,
    /// The section «Як викликати» for the program named by its argument.
    pub calling: fn(&str) -> String,
}

/// How the agent reaches the API.
#[derive(Debug, Clone, Copy)]
pub enum Transport<'a> {
    /// JSON-RPC over `POST /rpc` with a bearer token.
    Http,
    /// A way provided by a channel of the composition.
    Way(&'a Way),
}

impl<'a> Transport<'a> {
    /// `HTTP` or the code of one of `ways`.
    pub fn parse(code: &str, ways: &'a [Way]) -> Option<Transport<'a>> {
        if code == HTTP {
            return Some(Transport::Http);
        }
        ways.iter().find(|w| w.code == code).map(Transport::Way)
    }
}

/// The method whose [`PARAM`] param takes the build's ways.
pub const METHOD: &str = "api.prompt";
/// The param of [`METHOD`] whose values are [`codes`].
pub const PARAM: &str = "transport";

/// The `transport` values of a build with `ways`, `HTTP` first.
pub fn codes(ways: &[Way]) -> Vec<&'static str> {
    std::iter::once(HTTP)
        .chain(ways.iter().map(|w| w.code))
        .collect()
}

/// The description of the param `transport` of a build with `ways`: each value and what it is.
pub fn hint(ways: &[Way]) -> String {
    std::iter::once(format!("{HTTP} — {HTTP_HINT}"))
        .chain(ways.iter().map(|w| format!("{} — {}", w.code, w.hint)))
        .collect::<Vec<_>>()
        .join("; ")
}

/// What [`METHOD`] publishes for [`PARAM`] in a build with `ways`. The use case takes a string and
/// checks it against the ways itself ([`Transport::parse`]), while the document names this build's
/// values: the schema gets an `enum` of [`codes`] on top of the rules' `{type: string}`, and the
/// description says what each one is ([`hint`]).
pub(crate) fn publish(schema: &mut serde_json::Value, description: &mut String, ways: &[Way]) {
    schema["enum"] = serde_json::json!(codes(ways));
    let what = hint(ways);
    *description = if description.is_empty() {
        what
    } else {
        format!("{description} {what}")
    };
}

/// `api.prompt`.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Prompt {
    pub api_hash: String,
    /// The instruction in Ukrainian; with `HTTP` it has the placeholders `{{url}}` and
    /// `{{token}}`.
    pub text: String,
}

/// Whether the document has the method.
fn has(doc: &ApiDocument, method: &str) -> bool {
    doc.openrpc["methods"]
        .as_array()
        .is_some_and(|all| all.iter().any(|m| m["name"] == method))
}

fn convention<'a>(overview: &'a Overview, code: &str) -> Option<&'a str> {
    overview
        .conventions
        .iter()
        .find(|c| c.code == code)
        .map(|c| c.text.as_str())
}

/// The size of the published document in megabytes with one decimal («2,3»).
fn megabytes(doc: &ApiDocument) -> String {
    // saturate: a document of JSON always serializes; the size is a label only
    let bytes = serde_json::to_vec(doc.published()).map_or(0, |b| b.len());
    let tenths = bytes * 10 / (1024 * 1024);
    format!("{},{}", tenths / 10, tenths % 10)
}

/// `api.prompt {transport}`.
#[expect(
    clippy::let_underscore_must_use,
    reason = "`write!` into a `String` does not fail: its `fmt::Result` is always `Ok`"
)]
pub fn prompt(doc: &ApiDocument, transport: Transport<'_>) -> Prompt {
    let overview = discovery::overview(doc);
    let mut t = String::new();
    let _ = writeln!(
        t,
        "Ви — помічник бухгалтера в програмі {}. {}\n",
        overview.system.name, overview.system.summary
    );
    t.push_str("З обліком працюйте лише через API: кожне число — з відповіді сервера, не з пам'яті чи припущень. Чого API не показує — так і скажіть.\n");

    t.push_str("\n## Як викликати\n");
    match transport {
        Transport::Http => {
            let _ = writeln!(
                t,
                "JSON-RPC 2.0 через HTTP. Кожен виклик:\n\nPOST {URL_PLACEHOLDER}\nAuthorization: Bearer {TOKEN_PLACEHOLDER}\nContent-Type: application/json\n\n{{\"jsonrpc\": \"2.0\", \"id\": 1, \"method\": \"api.overview\", \"params\": {{}}}}\n\nЦе й перший виклик. У відповіді — result або error з кодом і підказкою, що робити далі."
            );
        }
        Transport::Way(way) => {
            let _ = writeln!(t, "{}", (way.calling)(&overview.system.name).trim_end());
        }
    }

    t.push_str("\n## Знайомство з API\n");
    let mut step = 0;
    let mut line = |t: &mut String, method: &str, text: &str| {
        if has(doc, method) {
            step += 1;
            let _ = writeln!(t, "{step}. {text}");
        }
    };
    line(
        &mut t,
        "api.overview",
        "api.overview — система, поняття, домовленості, помилки, модулі й що кожен уміє. Модуля, якого немає в огляді, немає в програмі або він вам недоступний.",
    );
    if has(doc, "api.guide") {
        let reading: Vec<_> = discovery::guides(doc)
            .into_iter()
            .filter(|g| discovery::reads_only(doc, g))
            .collect();
        let mut text =
            String::from("api.guide {topic} — рецепт завдання: кроки з викликами й параметрами.");
        if !reading.is_empty() {
            text.push_str(" Рецепти, що лише читають:");
            for g in &reading {
                let _ = write!(text, "\n   - {} — {}", g.topic, g.label);
            }
            text.push_str("\n  ");
        }
        text.push_str(" Усі рецепти — api.guide без topic.");
        if has(doc, "api.search") {
            // An agent over HTTP learns about the links here; through a channel it learns them from
            // the channel itself, so the channel's text stays within its budget.
            match transport {
                Transport::Http if has(doc, "ui.target.resolve") => text.push_str(
                    " Немає рецепта чи «де це» — api.search {query}; посилання на екран — ui.target.resolve.",
                ),
                Transport::Http | Transport::Way(_) => {
                    text.push_str(" Немає рецепта — api.search {query}.");
                }
            }
        }
        line(&mut t, "api.guide", &text);
    }
    line(
        &mut t,
        "api.module",
        "api.module {code} — методи, типи, звіти, обробки (method — що вона виконує), розділи й рецепти; з нього починайте, коли рецепта немає.",
    );
    line(
        &mut t,
        "api.method",
        "api.method {name} — параметри, результат, помилки, x-kind, x-effect і x-irreversible.",
    );
    line(
        &mut t,
        "api.schema",
        "api.schema {ref} — поля документа й довідника, параметри звіту.",
    );
    if has(doc, "rpc.discover") {
        let _ = writeln!(
            t,
            "Повний опис ({} МБ): rpc.discover не завантажуйте.",
            megabytes(doc)
        );
    }

    let conventions: Vec<&str> = ["params_by_name", "decimals", "dates", "references"]
        .iter()
        .filter_map(|code| convention(&overview, code))
        .collect();
    if !conventions.is_empty() {
        t.push_str("\n## Домовленості\n");
        for c in conventions {
            let _ = writeln!(t, "- {c}");
        }
    }

    if has(doc, "api.overview") {
        t.push_str("\n## Що вам доступно\n");
        t.push_str("- access огляду: ваші ролі, рівень токена й приховані розділи (hiddenSections — кажіть «у мене немає доступу», а не «у програмі цього немає»). Метод з available: false не викликайте — передайте людині reason.\n");
    }
    t.push_str("\n## Безпека\n");
    t.push_str("- Ви дієте від імені людини, яка видала токен, з її ролями; журнал змін пише ваші записи на її ім'я з позначкою «через ШІ-агента».\n");
    t.push_str("- Токен «лише читання» виконує тільки методи з x-effect NONE; для запису обхідних шляхів не шукайте — скажіть людині.\n");
    let count = |key: &str| {
        doc.openrpc["methods"]
            .as_array()
            // saturate: the platform generates the API document; if it has no methods, there are
            // none to count
            .map_or(0, |all| all.iter().filter(|m| m.get(key).is_some()).count())
    };
    let (confirms, irreversible) = (
        count(Ext::ConfirmText.key()),
        count(Ext::Irreversible.key()),
    );
    if confirms > 0 {
        let _ = writeln!(
            t,
            "- Метод з x-confirmText (їх {confirms}): покажіть людині, що буде зроблено, і це питання; викликайте лише після її згоди. З них x-irreversible ({irreversible}) — дію звичайним шляхом не відкотити, причина — код."
        );
    }
    let hint = overview
        .errors
        .iter()
        .find(|e| e.key == "FORBIDDEN")
        .map(|e| format!(" {}.", e.next))
        // saturate: the table of errors has FORBIDDEN; without it the line has no hint
        .unwrap_or_default();
    let _ = writeln!(
        t,
        "- Помилка 1007 — немає доступу.{hint} Не повторюйте виклик: data.reason каже, чого бракує (NO_PERMISSION — права, grantedBy — ролі, що його дають; READ_ONLY — токена із записом; ADMIN — лише для людини). Токен відкликано чи користувача вимкнено — зупиніться й скажіть людині."
    );
    Prompt {
        api_hash: doc.hash.clone(),
        text: t.trim_end().to_string(),
    }
}
