//! `ledgerd api-docs`: API documentation generated from the OpenRPC document of the binary's
//! composition, the same document `api.*` serves. The committed `docs/api/` is the snapshot of the
//! open build (`Composition::open`, the public description). An edition with more modules writes
//! its own snapshot with its own `ledgerd api-docs --out <dir>` and checks it with [`check`]. The
//! generated text names no private paths, because the pages are published with the open code
//! (`server/tests/api_docs.rs`, `the_open_description_carries_no_private_trace`).
//!
//! | file | what |
//! |---|---|
//! | `openrpc.json` | the OpenRPC 1.4.1 document, deterministic (keys in a fixed order) |
//! | `README.md` | the index: modules and namespaces with their counts, recipes |
//! | `<module>.md` | a module's methods: params, result, errors and what to do about them, `x-*` |
//! | `agent-guide.md` | how an LLM agent works with the system |
//!
//! The files are committed; `server/tests/api_docs.rs` regenerates them in memory and compares.
//! Each recipe is data of the module that owns its result (`Manifest::guide`,
//! `crates/<module>/guides/*.yaml`; server-level ones in `engine/crates/server/guides/`) and is
//! embedded in the binary. `docs/api/guides/agent-walkthrough.md` is written by hand.

use engine::platform::api::openrpc::extensions::Ext;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

use engine::App;
use engine::platform::api::openrpc::{
    ApiCatalog, ApiDocument, catalog, discovery, document, prompt_ways,
};
use serde_json::Value;

/// The generated files: path relative to the output directory → content.
pub fn render(app: &App) -> BTreeMap<String, String> {
    let doc = document(app);
    let mut out = BTreeMap::new();
    // saturate: the published document is a JSON value, which always serializes
    let mut json = serde_json::to_string_pretty(doc.published()).unwrap_or_default();
    json.push('\n');
    out.insert("openrpc.json".to_string(), json);
    out.insert(
        "README.md".to_string(),
        readme(&doc, &|code| crate::modules::requires(app, code)),
    );
    out.insert("agent-guide.md".to_string(), agent_guide(&doc, app));
    for m in arr(&doc.openrpc[Ext::Modules.key()]) {
        let code = s(&m["code"]);
        out.insert(format!("{code}.md"), module_page(&doc, m));
    }
    out
}

/// Writes the files into `dir`, removes generated files from earlier runs that are no longer
/// produced, and returns the names written.
pub fn write(app: &App, dir: &Path) -> std::io::Result<Vec<String>> {
    std::fs::create_dir_all(dir)?;
    let files = render(app);
    for stale in stale(dir, &files)? {
        std::fs::remove_file(dir.join(stale))?;
    }
    for (name, content) in &files {
        std::fs::write(dir.join(name), content)?;
    }
    Ok(files.into_keys().collect())
}

/// Lists the differences between `dir` and the generated files; `[]` means up to date.
pub fn check(app: &App, dir: &Path) -> std::io::Result<Vec<String>> {
    let files = render(app);
    let mut out = Vec::new();
    for (name, content) in &files {
        match std::fs::read_to_string(dir.join(name)) {
            Ok(old) if old == *content => {}
            Ok(old) => out.push(format!(
                "{name}: відрізняється{}",
                first_diff(&old, content)
            )),
            Err(_) => out.push(format!("{name}: немає файлу")),
        }
    }
    for name in stale(dir, &files)? {
        out.push(format!("{name}: зайвий файл (більше не генерується)"));
    }
    Ok(out)
}

/// The generated files of `dir` (top level `*.md` and `*.json`) that `files` does not have.
fn stale(dir: &Path, files: &BTreeMap<String, String>) -> std::io::Result<Vec<String>> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Ok(out);
    };
    for e in entries {
        let e = e?;
        let name = e.file_name().to_string_lossy().to_string();
        let generated = name.ends_with(".md") || name.ends_with(".json");
        if e.file_type()?.is_file() && generated && !files.contains_key(&name) {
            out.push(name);
        }
    }
    out.sort();
    Ok(out)
}

fn first_diff(old: &str, new: &str) -> String {
    for (i, (a, b)) in old.lines().zip(new.lines()).enumerate() {
        if a != b {
            return format!(
                " з рядка {}:\n  було:  {}\n  стало: {}",
                i + 1,
                cut(a, 160),
                cut(b, 160)
            );
        }
    }
    format!(
        " (рядків було {}, стало {})",
        old.lines().count(),
        new.lines().count()
    )
}

fn cut(text: &str, n: usize) -> String {
    if text.chars().count() <= n {
        text.to_string()
    } else {
        format!("{}…", text.chars().take(n).collect::<String>())
    }
}

fn s(v: &Value) -> String {
    // saturate: a JSON value that is not a string is an empty cell of the generated page
    v.as_str().unwrap_or_default().to_string()
}

fn arr(v: &Value) -> &[Value] {
    // saturate: a JSON value that is not an array has no items in the generated page
    v.as_array().map_or(&[], Vec::as_slice)
}

/// Text of a table cell: no line breaks, `|` escaped.
fn cell(text: &str) -> String {
    text.replace('\n', " ").replace('|', "\\|")
}

const HEADER: &str = "<!-- Згенеровано `ledgerd api-docs` з документа OpenRPC збірки; не редагуйте вручну. Оновити: `ledgerd api-docs --out engine/docs/api`. -->\n";

/// A short type of a schema: `Id`, `[Amount]`, `string`, `enum`.
fn type_text(schema: &Value) -> String {
    if let Some(r) = schema["$ref"].as_str() {
        // saturate: a reference without a slash is the name itself
        return format!("`{}`", r.rsplit('/').next().unwrap_or(r));
    }
    if let Some(all) = schema["allOf"].as_array()
        && let Some(r) = all.iter().find_map(|x| x["$ref"].as_str())
    {
        // saturate: a reference without a slash is the name itself
        return format!("`{}`", r.rsplit('/').next().unwrap_or(r));
    }
    if let Some(values) = schema["enum"].as_array() {
        let list: Vec<String> = values
            .iter()
            .take(8)
            .map(|v| match v {
                Value::String(t) => t.clone(),
                other @ (Value::Null
                | Value::Bool(_)
                | Value::Number(_)
                | Value::Array(_)
                | Value::Object(_)) => other.to_string(),
            })
            .collect();
        let more = if values.len() > 8 { ", …" } else { "" };
        return format!("{}{more}", list.join(" \\| "));
    }
    if let Some(any) = schema["anyOf"].as_array() {
        return any.iter().map(type_text).collect::<Vec<_>>().join(" або ");
    }
    match schema["type"].as_str() {
        Some("array") => format!("[{}]", type_text(&schema["items"])),
        Some("object") => "об'єкт".into(),
        Some(t) => t.to_string(),
        None if schema.as_object().is_some_and(|m| m.is_empty()) => "будь-що".into(),
        None => "об'єкт".into(),
    }
}

fn livr_text(v: &Value) -> String {
    let t = v.to_string();
    if t.chars().count() > 80 {
        format!("`{}…`", t.chars().take(80).collect::<String>())
    } else {
        format!("`{t}`")
    }
}

#[expect(
    clippy::let_underscore_must_use,
    reason = "`writeln!` into a `String` does not fail"
)]
/// `requires` lists the modules a module requires in the build (`crate::modules::requires`). It
/// fills the «Потребує» column of the module table, against which the client checks its composition
/// table (`engine/app/test/modules_test.dart`).
fn readme(
    doc: &ApiDocument,
    requires: &dyn Fn(&str) -> std::collections::BTreeSet<&'static str>,
) -> String {
    let d = &doc.openrpc;
    let mut o = String::from(HEADER);
    let _ = writeln!(o, "# API virno: довідник методів\n");
    let _ = writeln!(
        o,
        "{}\n",
        s(&d["info"]["description"])
            .split("\n\n")
            .next()
            // saturate: a description without text is an empty first paragraph
            .unwrap_or_default()
    );
    let _ = writeln!(
        o,
        "Версія програми {}, OpenRPC {}, `apiHash` {}. Методів: {}. Документ OpenRPC — [`openrpc.json`](openrpc.json), той самий, що віддає `rpc.discover`: повний опис без рецептів (`api.guide`) — що лишено, каже його корінь `x-unpublished`; частини повного опису для агентів — `api.*`. Як працювати агенту — [`agent-guide.md`](agent-guide.md).\n",
        s(&d["info"]["version"]),
        s(&d["openrpc"]),
        doc.hash,
        arr(&d["methods"]).len()
    );
    let _ = writeln!(o, "## Модулі\n");
    let _ = writeln!(
        o,
        "| Модуль | Що в ньому | Потребує | Методів | Типів документів | Звітів |"
    );
    let _ = writeln!(o, "|---|---|---|---:|---:|---:|");
    for m in arr(&d[Ext::Modules.key()]) {
        let code = s(&m["code"]);
        let needs = requires(&code)
            .into_iter()
            .map(|r| format!("`{r}`"))
            .collect::<Vec<_>>()
            .join(", ");
        let _ = writeln!(
            o,
            "| [`{code}`]({code}.md) {} | {} | {needs} | {} | {} | {} |",
            cell(&s(&m["label"])),
            cell(&s(&m["summary"])),
            m["methods"],
            m["documentTypes"],
            m["reports"]
        );
    }
    let _ = writeln!(o, "\n## Простори імен методів\n");
    let _ = writeln!(o, "| Префікс | Що | Модулі | Методів |");
    let _ = writeln!(o, "|---|---|---|---:|");
    for n in arr(&d[Ext::Namespaces.key()]) {
        let modules: Vec<String> = arr(&n["modules"])
            .iter()
            .map(|m| format!("[`{0}`]({0}.md)", s(m)))
            .collect();
        let _ = writeln!(
            o,
            "| `{}.*` | {} | {} | {} |",
            s(&n["code"]),
            // saturate: a namespace without a label shows an empty cell in the generated page
            cell(n["label"].as_str().unwrap_or("")),
            modules.join(", "),
            n["methods"]
        );
    }
    let _ = writeln!(o, "\n## Рецепти (`api.guide`)\n");
    let _ = writeln!(o, "| Тема | Що зробити | Модуль |");
    let _ = writeln!(o, "|---|---|---|");
    for g in arr(&d[Ext::Guides.key()]) {
        let _ = writeln!(
            o,
            "| `{}` | {} | `{}` |",
            s(&g["topic"]),
            cell(&s(&g["label"])),
            s(&g["module"])
        );
    }
    let untyped = arr(&d["methods"])
        .iter()
        .filter(|m| m["result"][Ext::Untyped.key()] == true)
        .count();
    let with_examples = arr(&d["methods"])
        .iter()
        .filter(|m| !arr(&m["examples"]).is_empty())
        .count();
    let _ = writeln!(
        o,
        "\n## Стан опису\n\n- Методів з типізованим результатом: {} з {}; решта — `x-untyped` (храповик: лише зменшується).\n- Методів із прикладами з YAML-випадків: {with_examples} з {}; решта — у `examples/MISSING.txt` (храповик: лише зменшується) і методи розширень сервера.\n- Помилки — `components.errors` з підказками «що робити далі» (`x-errors`); тіла документів, довідників і параметри звітів — `components.schemas` `doc:<type>`, `catalog:<type>`, `report:<code>`.",
        arr(&d["methods"]).len() - untyped,
        arr(&d["methods"]).len(),
        arr(&d["methods"]).len()
    );
    o
}

#[expect(
    clippy::let_underscore_must_use,
    reason = "`writeln!` into a `String` does not fail"
)]
fn module_page(doc: &ApiDocument, module: &Value) -> String {
    let d = &doc.openrpc;
    let code = s(&module["code"]);
    let mut o = String::from(HEADER);
    let _ = writeln!(o, "# `{code}` — {}\n", s(&module["label"]));
    let _ = writeln!(o, "{}\n", s(&module["summary"]));
    let _ = writeln!(
        o,
        "[← Зміст](README.md). Методів: {}; типів документів: {}; звітів: {}. Для агента те саме дає `api.module {{code: \"{code}\"}}`.\n",
        module["methods"], module["documentTypes"], module["reports"]
    );
    // The module's areas that have their own prefix (`Manifest::area`).
    for a in arr(&module["areas"]) {
        let area = s(&a["code"]);
        let _ = writeln!(
            o,
            "Область «{}»: методи `{area}.*` і документи, довідники, звіти розділу — `api.module {{code: \"{area}\"}}`.\n",
            s(&a["label"])
        );
    }
    let model = &d[Ext::Model.key()];
    let of_module = |key: &str| -> Vec<&Value> {
        arr(&model[key])
            .iter()
            .filter(|x| x["module"] == code)
            .collect()
    };
    let docs = of_module("documentTypes");
    if !docs.is_empty() {
        let _ = writeln!(
            o,
            "## Типи документів\n\n| Код | Назва | Проводиться | Команди форми |\n|---|---|---|---|"
        );
        for t in docs {
            let commands: Vec<String> = arr(&t["commands"])
                .iter()
                .map(|c| format!("`{}`", s(&c["method"])))
                .collect();
            let _ = writeln!(
                o,
                "| `doc:{}` | {} | {} | {} |",
                s(&t["code"]),
                cell(&s(&t["label"])),
                if t["postable"] == true {
                    "так"
                } else {
                    "ні"
                },
                commands.join(", ")
            );
        }
        o.push('\n');
    }
    for (key, title, prefix) in [
        ("catalogTypes", "Довідники", "catalog"),
        ("reports", "Звіти", "report"),
    ] {
        let items = of_module(key);
        if items.is_empty() {
            continue;
        }
        let _ = writeln!(o, "## {title}\n\n| Код | Назва |\n|---|---|");
        for t in items {
            let _ = writeln!(
                o,
                "| `{prefix}:{}` | {} |",
                s(&t["code"]),
                cell(&s(&t["label"]))
            );
        }
        o.push('\n');
    }
    let methods: Vec<&Value> = arr(&d["methods"])
        .iter()
        .filter(|m| m[Ext::Module.key()] == code)
        .collect();
    if !methods.is_empty() {
        let _ = writeln!(o, "## Методи\n");
        for m in &methods {
            let _ = writeln!(
                o,
                "- [`{0}`](#{1}) — {2}",
                s(&m["name"]),
                anchor(&s(&m["name"])),
                s(&m["summary"])
            );
        }
        o.push('\n');
    }
    for m in methods {
        method_section(&mut o, doc, m);
    }
    o
}

/// A GitHub anchor of a heading made of a method name.
fn anchor(name: &str) -> String {
    name.to_lowercase().replace('.', "")
}

#[expect(
    clippy::let_underscore_must_use,
    reason = "`writeln!` into a `String` does not fail"
)]
fn method_section(o: &mut String, doc: &ApiDocument, m: &Value) {
    let d = &doc.openrpc;
    let name = s(&m["name"]);
    let _ = writeln!(o, "### {name}\n");
    let _ = writeln!(o, "{}\n", s(&m["summary"]));
    if let Some(desc) = m["description"].as_str() {
        let _ = writeln!(o, "> {}\n", desc.replace('\n', " "));
    }
    let mut facts = vec![
        format!("вид `{}`", s(&m[Ext::Kind.key()])),
        format!("ефект `{}`", s(&m[Ext::Effect.key()])),
    ];
    if let Some(speed) = m[Ext::Speed.key()].as_str() {
        facts.push(format!("швидкість `{speed}`"));
    }
    if let Some(rule) = m[Ext::SpeedRule.key()].as_str() {
        facts.push(format!("швидко, коли: {rule}"));
    }
    if let Some(receipt) = m[Ext::Receipt.key()].as_str() {
        facts.push(format!("квитанція `{receipt}`"));
    }
    if let Some(question) = m[Ext::ConfirmText.key()].as_str() {
        facts.push(format!("**спитайте людину**: {question}"));
    }
    if let Some(why) = m[Ext::Irreversible.key()].as_str() {
        facts.push(format!("**звичайним шляхом не відкотити** (`{why}`)"));
    }
    if let Some(class) = m[Ext::HoldsWriter.key()].as_str() {
        facts.push(format!(
            "пробний метод на записувачі бази, поступається записам (`x-holdsWriter: {class}`)"
        ));
    }
    if m[Ext::BlocksOthers.key()] == true {
        facts.push("інші записи чекають, поки виклик триває (`x-blocksOthers`)".into());
    }
    if let Some(hold) = m[Ext::Hold.key()].as_str() {
        facts.push(format!(
            "тримає записувача бази за класом `{hold}` (`x-hold`)"
        ));
    }
    if m[Ext::DryRun.key()] == "READ" {
        facts.push(
            "пробний запуск (`dryRun: true`) — і токену агента лише для читання (`x-dryRun: READ`)"
                .into(),
        );
    }
    if let Some(a) = m.get(Ext::Audit.key()) {
        facts.push(format!("журнал `{}`/`{}`", s(&a["policy"]), s(&a["kind"])));
    }
    if let Some(modes) = m[Ext::ServerModes.key()].as_array() {
        let modes: Vec<String> = modes.iter().map(s).collect();
        facts.push(format!("лише в режимі {}", modes.join(", ")));
    }
    if let Some(types) = m[Ext::DocumentCommand.key()].as_array() {
        let types: Vec<String> = types.iter().map(|t| format!("`{}`", s(t))).collect();
        facts.push(format!("заповнює документ {}", types.join(", ")));
    }
    let _ = writeln!(o, "{}.\n", facts.join("; "));
    let params = arr(&m["params"]);
    if params.is_empty() {
        let _ = writeln!(o, "Параметрів немає (`{{}}`).\n");
    } else {
        let _ = writeln!(
            o,
            "| Параметр | Тип | Обов'язковий | Назва | LIVR |\n|---|---|---|---|---|"
        );
        for p in params {
            let _ = writeln!(
                o,
                "| `{}` | {} | {} | {} | {} |",
                s(&p["name"]),
                type_text(&p["schema"]),
                if p["required"] == true { "так" } else { "" },
                // saturate: a parameter without a summary shows an empty cell in the generated page
                cell(p["summary"].as_str().unwrap_or("")),
                livr_text(&p[Ext::Livr.key()])
            );
        }
        o.push('\n');
    }
    let result = &m["result"];
    if result[Ext::Untyped.key()] == true {
        let _ = writeln!(o, "Результат: ще не описано схемою (`x-untyped`).\n");
    } else {
        let schema = &result["schema"];
        let _ = writeln!(o, "Результат: {}.", type_text(schema));
        if let Some(props) = schema["properties"].as_object() {
            let keys: Vec<String> = props.keys().map(|k| format!("`{k}`")).collect();
            let _ = writeln!(o, " Поля: {}.", keys.join(", "));
        }
        o.push('\n');
    }
    if let Some(tables) = result[Ext::Tables.key()].as_array() {
        for t in tables {
            let cols: Vec<String> = arr(&t["columns"])
                .iter()
                .map(|c| format!("`{}`", s(&c["name"])))
                .collect();
            let _ = writeln!(
                o,
                "Таблиця «{}» (`{}`): {}.\n",
                s(&t["label"]),
                s(&t["pointer"]),
                cols.join(", ")
            );
        }
    }
    let errors = arr(&m["errors"]);
    if !errors.is_empty() {
        let _ = writeln!(o, "| Помилка | Код | Що робити |\n|---|---:|---|");
        for e in errors {
            let key = e["$ref"]
                .as_str()
                .and_then(|r| r.rsplit('/').next())
                // saturate: an error reference without a name finds no hint in the generated page
                .unwrap_or_default();
            let hint = &d[Ext::Errors.key()][key];
            let _ = writeln!(
                o,
                "| `{key}` | {} | {} |",
                hint["code"],
                cell(&s(&hint["next"]))
            );
        }
        o.push('\n');
    }
    examples_text(o, m);
}

/// The first example of a method: its params and result in one line each, cut, and
/// the error examples; `$name` is the id of an object of the case.
#[expect(
    clippy::let_underscore_must_use,
    reason = "`writeln!` into a `String` does not fail"
)]
fn examples_text(o: &mut String, m: &Value) {
    // saturate: a JSON value always serializes, and an example then shows its text
    let compact = |v: &Value, n: usize| cut(&serde_json::to_string(v).unwrap_or_default(), n);
    if let Some(e) = arr(&m["examples"]).first() {
        let params: serde_json::Map<String, Value> = arr(&e["params"])
            .iter()
            .map(|p| (s(&p["name"]), p["value"].clone()))
            .collect();
        // The description names the case and the step (with its title).
        let _ = writeln!(
            o,
            "Приклад ({}):\n\n```json\n{}\n→ {}\n```\n",
            s(&e["description"]),
            compact(&Value::Object(params), 400),
            compact(&e["result"]["value"], 600)
        );
    }
    let errors = arr(&m[Ext::ErrorExamples.key()]);
    if !errors.is_empty() {
        let lines: Vec<String> = errors
            .iter()
            .map(|e| {
                format!(
                    "- `{}` «{}» — {}",
                    e["error"]["code"],
                    cut(&s(&e["error"]["message"]), 200).replace('\n', " "),
                    s(&e["description"])
                )
            })
            .collect();
        let _ = writeln!(o, "Помилки з випадків:\n\n{}\n", lines.join("\n"));
    }
    if let Some(file) = m[Ext::ExamplesFile.key()].as_str() {
        let _ = writeln!(o, "Усі приклади: `{file}`.\n");
    }
}

#[expect(
    clippy::let_underscore_must_use,
    reason = "`writeln!` into a `String` does not fail"
)]
fn agent_guide(doc: &ApiDocument, app: &App) -> String {
    let d = &doc.openrpc;
    // What the channels of the build say of themselves: a build without channels names none.
    let ways = prompt_ways(app);
    // saturate: an application without a catalogue has no channel that brought a paragraph
    let notes = catalog(app).map_or(&[][..], ApiCatalog::agent_notes);
    let overview = discovery::overview(doc);
    let mut o = String::from(HEADER);
    let _ = writeln!(o, "# Як LLM-агенту працювати з virno\n");
    let _ = writeln!(
        o,
        "{}\n\nЦей файл — для агента, якому дали адресу сервера й завдання бухгалтера («проведи реалізацію», «закрий місяць», «сформуй декларацію ПДВ»). Код і внутрішню документацію читати не потрібно: усе, що треба, сервер описує сам.\n",
        overview.system.summary
    );
    let _ = writeln!(o, "## 1. Транспорт і вхід\n");
    let _ = writeln!(
        o,
        "- JSON-RPC 2.0: `POST /rpc` з `Content-Type: application/json`, тіло `{{\"jsonrpc\": \"2.0\", \"id\": 1, \"method\": \"…\", \"params\": {{…}}}}`. Сервер нічого не шле сам: що змінили інші, видно з `changes.since {{cursor}}` (опитування).\n- `params` — завжди об'єкт з іменованими полями (by-name). Масив — помилка −32602.\n- Без входу доступні `api.*`, `rpc.discover`, `meta.*`, `system.info.get`, `auth.status.get`, `auth.user.list`, `auth.login`, `infobase.list`, `infobase.template.list`, `infobase.create`. Якщо сервер вимагає вхід (1007 `NOT_LOGGED_IN`): `infobase.list` → `baseId`; `auth.user.list {{baseId}}` → `userId`; `auth.login {{baseId, userId, password?}}` → `token`; далі заголовок `Authorization: Bearer <token>`. Людина видає собі **токен агента** («Адміністрування → Користувачі → Токени агентів», `user.agentToken.create`): він іде в той самий заголовок, не має строку дії й не потребує входу; агент діє від імені цієї людини й бачить усе, що бачить вона. Доступ токена: `READ` — лише методи з `x-effect: NONE` і пробний запуск (`dryRun: true`) методів з `x-dryRun: READ` (запис і проведення документа), `WRITE` — ще й дані та облік; доступ до бази, адміністрування й дії поза програмою (`x-effect: ACCESS`, `ADMIN`, `EXTERNAL`) — ніколи. Інакше 1007 `FORBIDDEN` з `data.reason`. Невідомий параметр (і поле вкладеного об'єкта, який описує схема методу) — 1001 `UNKNOWN_FIELD` для кожного виклику, а не мовчазне відкидання. Баз ще немає (режим `app`, нова тека даних) — `infobase.template.list` → `infobase.create {{name, template: \"demo_trade\", year, firstUser: {{name}}}}`: база з демо-шаблону і `token` одразу (база одна на сеанс: інший `token` — інша база).\n- Пакет запитів (масив) — не одна транзакція: кожен запит комітиться окремо.\n- Параметри диспетчера, які приймає кожен метод: `requestId` (рядок до 128 символів, наприклад UUID) — повтор запису з тим самим `requestId` повертає перший результат і нічого не записує вдруге (обрив зв'язку), журнал змін показує його; `dryRun: true` — для методів з `x-effect` `DATA` і `LEDGER`: виконати з усіма перевірками й відкотити, у відповіді `{{dryRun, result, changes, postings}}` (схема `DryRunAnswer`) з проводками й рухами кожного документа.\n"
    );
    for note in notes {
        let _ = writeln!(o, "{}\n", note.trim_end());
    }
    let _ = writeln!(o, "## 2. Поступове знайомство: від огляду до деталей\n");
    let _ = writeln!(
        o,
        "Документ OpenRPC — `rpc.discover` ({} методів: {} публічних і {} службових методів інтерфейсу з `x-audience: CLIENT`; тіла {} типів документів, ≈ {} КБ) — великий для контексту, тому читайте його частинами. Кожна відповідь має `apiHash`; передайте його в `ifNoneMatch`, і незмінний опис прийде як `{{notModified: true}}`. Ті самі кроки готовим текстом для агента — `api.prompt {{transport: \"HTTP\"}}`{}: система, сходинки знайомства, рецепти, що лише читають, домовленості й правила безпеки; людина копіює його в програмі разом з адресою і токеном.\n",
        overview.methods.total,
        overview.methods.public,
        overview.methods.client,
        arr(&d[Ext::Model.key()]["documentTypes"]).len(),
        // saturate: a document that cannot be serialized counts as 0 KiB in a progress line of the generator
        serde_json::to_vec(doc.published()).map_or(0, |b| b.len()) / 1024,
        // The transports added by the channels of the build, if any.
        ways.iter()
            .map(|w| format!(" (або `\"{}\"` — {})", w.code, w.hint))
            .collect::<String>()
    );
    let _ = writeln!(o, "| Крок | Виклик | Що отримаєте |\n|---|---|---|");
    for (step, call, what) in [
        (
            "1",
            "`api.overview {}`",
            "що це за система, поняття, конвенції, помилки з підказками, модулі, рецепти",
        ),
        (
            "2",
            "`api.guide {topic}`",
            "якщо завдання типове: кроки з викликами й шаблонами параметрів",
        ),
        (
            "2",
            "`api.search {query: \"реалізація\"}`",
            "методи, типи документів, довідники, звіти за словами",
        ),
        (
            "3",
            "`api.module {code}`",
            "методи модуля чи простору одним рядком і модель: типи документів і довідників, звіти, регістри, форми ДПС, обробки з методом, розділи меню, де модуль бачить людина; так починають роботу з модулем без рецепта; ядро (`engine`) — за просторами нижче, `detail: \"FULL\"` — повні описи",
        ),
        (
            "3",
            "`api.method {name}`",
            "параметри, результат, помилки й пов'язані методи",
        ),
        (
            "4",
            "`api.schema {ref: \"doc:trade.sales_invoice\", purpose: \"POST\"}`",
            "поля шапки й таблиць документа для запису й проведення",
        ),
        (
            "5",
            "виклики",
            "наприклад `catalog.list` → `doc.new` → (`<модуль>.<документ>.fill`) → `doc.save {post: true}` → `doc.movements.get` — рецепт `create_document`",
        ),
    ] {
        let _ = writeln!(o, "| {step} | {call} | {what} |");
    }
    let _ = writeln!(
        o,
        "\nПараметр-код моделі (`doc.new {{type}}`, `catalog.list {{type}}`, `report.run {{code}}`, `regforms.preview {{form}}` …) має в схемі `x-valuesFrom` — метод, що перелічує допустимі значення (`meta.documentTypes`, `meta.catalogTypes`, `meta.reports` …); невідомий код — 1001 на полі зі схожими кодами в `params.suggestions`. Метод, опис якого каже «Документ не зберігається» (`doc.new`, `doc.copy`, `doc.recalculate`, усі `….fill`) повертає незбережений документ: у базі його немає, доки його не передано в `doc.save {{doc, post: true}}`.\n\nПростори ядра, області й простори модулів, що мають кілька (`api.module {{code}}`; простір з кодом модуля — `ns.<код>`, сам код дає модуль):\n\n| Простір | Що | Модуль | Методів |\n|---|---|---|---:|"
    );
    for n in &overview.namespaces {
        let _ = writeln!(
            o,
            "| `{}` | {} | `{}` | {} |",
            n.code,
            cell(&n.label),
            n.module,
            n.methods
        );
    }
    let _ = writeln!(o, "\n## 3. Поняття\n");
    for c in &overview.concepts {
        let _ = writeln!(o, "- **{}** (`{}`). {}", c.label, c.code, c.text);
    }
    let _ = writeln!(o, "\n## 4. Конвенції\n");
    for c in &overview.conventions {
        let _ = writeln!(o, "- `{}` — {}", c.code, c.text);
    }
    let _ = writeln!(o, "\n## 5. Помилки: що робити далі\n");
    let _ = writeln!(
        o,
        "| Код | Ключ | `data.kind` | Що робити |\n|---:|---|---|---|"
    );
    if let Some(hints) = d[Ext::Errors.key()].as_object() {
        for (key, h) in hints {
            let kind = match s(&h["kind"]) {
                k if k.is_empty() => "—".to_string(),
                k => format!("`{k}`"),
            };
            let _ = writeln!(
                o,
                "| {} | `{key}` | {kind} | {} |",
                h["code"],
                cell(&s(&h["next"]))
            );
        }
    }
    let _ = writeln!(o, "\n## 6. Безпека: що можна без людини\n");
    let _ = writeln!(
        o,
        "Права токена агента перевіряє сервер: токен `READ` виконує лише методи з `x-effect: NONE` і пробний запуск (`dryRun: true`) методів з `x-dryRun: READ` — запису й проведення документа, щонайбільше `OBLIK_AGENT_DRY_RUNS` (типово 20) за хвилину; токен `WRITE` — ще `PREFERENCES`, `DATA`, `LEDGER` і `REPORTING`; доступ до бази (`ACCESS`), адміністрування (`ADMIN`) і дії поза програмою (`EXTERNAL`) агентам недоступні за будь-якого токена. Агент діє від імені людини, що видала токен, і бачить усе, що бачить вона: окремого доступу до персональних даних немає. Відмова — 1007 `FORBIDDEN` з `data.reason`. Згоду людини на небезпечну дію сервер не перевіряє: її питає агент за метаданими методів:\n\n- `x-effect` кожного методу: `NONE` — нічого не записує (можна вільно), `PREFERENCES` — налаштування, `DATA` — довідники й параметри, `LEDGER` — проводки й рухи, `REPORTING` — подання звітності, `ACCESS` — користувачі, ролі, сеанси, токени, `ADMIN` — база чи сервер цілком, `EXTERNAL` — дія поза програмою.\n- `x-confirmText` — перед викликом **обов'язково спитайте людину**, показавши це питання; `x-irreversible` (код причини) — дію звичайним шляхом не відкотити, лише з резервної копії.\n- `x-kind: QUERY` — безпечне читання (`x-speed` — чи швидке воно); `preview`-методи показують результат дії без запису.\n- Не обходьте помилки 1002 (закритий період), 1003 (від'ємний залишок), 1008 (дефект програми): повідомте людину.\n- Фізично видаляти проведені облікові дані не можна: виправлення — сторно або позначка на вилучення.\n"
    );
    let _ = writeln!(
        o,
        "**Що вам доступно — заздалегідь**. З сеансом чи токеном агента рівні `api.*` відповідають для вас, `rpc.discover` — однаковий для всіх. `api.overview.access` — користувач, ролі, рівень токена, `accessHash` і розділи меню, яких ви не бачите (`hiddenSections`). Модулів, документів, довідників, звітів, обробок і рецептів, яких ваші ролі не відкривають, в описі немає. Метод, що видно, але не можна викликати, позначено `available: false` з причиною (`reason` — текст відмови, яку дав би виклик) і тим, чого бракує (`need`: `{{permission, grantedBy}}` — права людині, `{{token: \"WRITE\"}}` — токена із записом, `{{person: true}}` — це робить лише людина); `api.module` дає в `methods` лише доступні, а недоступні видимі — назвами за причинами в `refusals`, `api.method` для цілі з даних називає `objects`, для яких дія є. Що можна з одним типом — `api.schema {{ref: \"doc:<type>\"}}.actions`, з одним документом — його `availableActions`. `ifNoneMatch` з входом — `\"<apiHash>+<accessHash>\"`. Позначеного не викликайте: 1007 `NO_PERMISSION` — запобіжник, а не спосіб дізнатися; на питання про розділ із `hiddenSections` відповідайте «немає доступу», а не «у програмі цього немає».\n"
    );
    let _ = writeln!(
        o,
        "Методи з `x-confirmText` у цій збірці (`x-irreversible` — дію звичайним шляхом не відкотити):\n\n| Метод | Що підтвердити | `x-irreversible` |\n|---|---|---|"
    );
    for m in arr(&d["methods"]) {
        if let Some(t) = m[Ext::ConfirmText.key()].as_str() {
            // Without `x-irreversible` the action can be undone the usual way (by another call).
            let irreversible = match m[Ext::Irreversible.key()].as_str() {
                Some(code) => format!("`{code}`"),
                None => "ні".to_string(),
            };
            let _ = writeln!(o, "| `{}` | {} | {irreversible} |", s(&m["name"]), cell(t));
        }
    }
    let _ = writeln!(o, "\n## 7. Рецепти\n");
    for g in discovery::guides(doc) {
        let _ = writeln!(
            o,
            "### {} (`{}`, модуль `{}`)\n\n{}\n",
            g.label, g.topic, g.module, g.summary
        );
        for (i, step) in g.steps.iter().enumerate() {
            let _ = writeln!(
                o,
                "{}. {} — `{} {}`",
                i + 1,
                step.title,
                step.call,
                short_params(&step.params)
            );
        }
        if !g.notes.is_empty() {
            o.push('\n');
            for n in &g.notes {
                let _ = writeln!(o, "- {n}");
            }
        }
        o.push('\n');
    }
    let _ = writeln!(
        o,
        "Шаблони параметрів. {}.\n",
        engine::platform::api::openrpc::guides::TEMPLATES
    );
    let _ = writeln!(o, "## 8. Приклад роботи агента\n");
    let _ = writeln!(
        o,
        "Завдання «провести реалізацію, отримати оплату, закрити місяць, отримати значення декларації з ПДВ» крок за кроком, лише через API: рецепти, виклики й відповіді — [`guides/agent-walkthrough.md`](guides/agent-walkthrough.md).\n"
    );
    o
}

/// The params of a recipe step in one line, a long text (a file in base64) cut.
fn short_params(params: &Value) -> String {
    fn cut_long(v: &Value) -> Value {
        match v {
            Value::String(s) if s.chars().count() > 120 => Value::String(format!(
                "{}… ({} символів)",
                s.chars().take(24).collect::<String>(),
                s.chars().count()
            )),
            Value::Array(a) => Value::Array(a.iter().map(cut_long).collect()),
            Value::Object(m) => {
                Value::Object(m.iter().map(|(k, v)| (k.clone(), cut_long(v))).collect())
            }
            other @ (Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_)) => {
                other.clone()
            }
        }
    }
    cut_long(params).to_string()
}
