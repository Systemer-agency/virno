//! An agent discovers the modules of the build and starts working with them; a module the build
//! lacks is invisible to it (with a module switched on, the agent finds it and works with it;
//! switched off, the agent does not see it; the report builder through an agent channel is covered
//! by the tests of the build that has agent channels). The build without a module is
//! `server::Composition::without` (it removes the module and the modules that require it), the same
//! one `module_closure.rs` builds.
//!
//! * the full build: every module of `api.overview` describes itself (`Manifest::summary`, D13),
//!   and `api.module` shows its processors, the menu sections where a user finds it and its
//!   recipes; the module of the regulated reports lists every form;
//! * without a module: no level of discovery names it: `api.overview` (modules, namespaces,
//!   recipes), `system.info.get`, `api.module` (1004, or a namespace of another owner),
//!   `api.search`, `api.guide`, `api.prompt`, `rpc.discover` (methods, tags, model).

use std::collections::BTreeSet;

use engine::App;
use serde_json::{Value, json};
use server::modules::CORE;

/// One JSON-RPC call through the engine's dispatcher.
fn call(
    app: &App,
    conn: &mut rusqlite::Connection,
    method: &str,
    params: Value,
) -> Result<Value, Value> {
    let out = app.handle_value(
        conn,
        json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}),
    );
    let response = out.response.expect("a response");
    match response.get("error") {
        Some(e) => Err(e.clone()),
        None => Ok(response["result"].clone()),
    }
}

fn codes(v: &Value) -> BTreeSet<String> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|m| m["code"].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn every_module_of_the_build_describes_itself_and_shows_where_it_is() {
    let app = crate::app_builder().build().expect("server build");
    let mut conn = app.open_in_memory().unwrap();
    let overview = call(&app, &mut conn, "api.overview", json!({})).unwrap();
    for m in overview["modules"].as_array().unwrap() {
        let code = m["code"].as_str().unwrap();
        let summary = m["summary"].as_str().unwrap();
        // This is the line the module gives about itself, not its label.
        assert!(
            !summary.is_empty() && summary != m["label"].as_str().unwrap(),
            "{code}: {summary}"
        );
        let module = call(&app, &mut conn, "api.module", json!({"code": code})).unwrap();
        assert_eq!(module["kind"], "MODULE", "{code}");
        for key in ["processors", "sections"] {
            assert!(module["model"][key].is_array(), "{code}: {key}");
        }
    }
    // A processor runs a method that an agent calls; an area shows its own processors.
    let vat = call(&app, &mut conn, "api.module", json!({"code": "vat"})).unwrap();
    assert!(
        vat["model"]["processors"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["code"] == "vat.generate" && p["method"] == "vat.taxInvoice.generate"),
        "{}",
        vat["model"]
    );
    assert_eq!(
        vat["model"]["sections"],
        json!([{"code": "vat", "label": vat["model"]["sections"][0]["label"]}])
    );
    let hr = call(&app, &mut conn, "api.module", json!({"code": "hr"})).unwrap();
    assert_eq!(hr["kind"], "AREA");
    assert!(
        codes(&hr["model"]["processors"]).contains("hr.journal"),
        "{hr}"
    );
    assert_eq!(
        codes(&hr["model"]["sections"]),
        BTreeSet::from(["hr".to_string()])
    );
    let payroll = call(&app, &mut conn, "api.module", json!({"code": "payroll"})).unwrap();
    assert!(codes(&payroll["model"]["processors"]).contains("payroll.calculate"));
    // A namespace is not a place of the menu.
    let doc = call(&app, &mut conn, "api.module", json!({"code": "doc"})).unwrap();
    assert_eq!(doc["model"]["sections"], json!([]));
    // The module of the regulated reports lists every form of the build, each with its owner.
    let regforms = call(&app, &mut conn, "api.module", json!({"code": "regforms"})).unwrap();
    let forms = regforms["model"]["regforms"].as_array().unwrap();
    let all: BTreeSet<&str> = engine::platform::api::openrpc::catalog(&app)
        .unwrap()
        .regforms()
        .iter()
        .map(|f| f.code.as_str())
        .collect();
    assert_eq!(
        forms
            .iter()
            .map(|f| f["code"].as_str().unwrap())
            .collect::<BTreeSet<_>>(),
        all
    );
    assert!(
        forms
            .iter()
            .any(|f| f["code"] == "J0200126" && f["module"] == "vat"),
        "{forms:?}"
    );
}

/// What a build says about a module, on every level of discovery: empty when the build lacks it.
fn traces_of(app: &App, module: &str, label: &str, topics: &BTreeSet<String>) -> Vec<String> {
    let mut conn = app.open_in_memory().unwrap();
    let mut out = Vec::new();
    let overview = call(app, &mut conn, "api.overview", json!({})).unwrap();
    if codes(&overview["modules"]).contains(module) {
        out.push("api.overview.modules".into());
    }
    for n in overview["namespaces"].as_array().unwrap() {
        if n["module"] == module {
            out.push(format!("api.overview.namespaces {}", n["code"]));
        }
    }
    for g in overview["guides"].as_array().unwrap() {
        if topics.contains(g["topic"].as_str().unwrap()) {
            out.push(format!("api.overview.guides {}", g["topic"]));
        }
    }
    let info = call(app, &mut conn, "system.info.get", json!({})).unwrap();
    if codes(&info["modules"]).contains(module) {
        out.push("system.info.get.modules".into());
    }
    match call(app, &mut conn, "api.module", json!({"code": module})) {
        Err(e) => assert_eq!(e["code"], 1004, "{module}: {e}"),
        // The namespace of another owner with the code of the module (`closing.*` of the core).
        Ok(v) if v["kind"] == "NAMESPACE" => {
            for m in v["methods"].as_array().unwrap() {
                let name = m["name"].as_str().unwrap();
                let owner = &app_method(app, name)["x-module"];
                if owner == module {
                    out.push(format!("api.module {module}: {name}"));
                }
            }
        }
        Ok(v) => out.push(format!("api.module {module}: {}", v["kind"])),
    }
    let found = call(
        app,
        &mut conn,
        "api.search",
        json!({"query": label, "limit": 50}),
    )
    .unwrap();
    for i in found["items"].as_array().unwrap() {
        if i["module"] == module {
            out.push(format!("api.search {}", i["ref"]));
        }
    }
    let guides = call(app, &mut conn, "api.guide", json!({})).unwrap();
    for g in guides["items"].as_array().unwrap() {
        if g["module"] == module || topics.contains(g["topic"].as_str().unwrap()) {
            out.push(format!("api.guide {}", g["topic"]));
        }
    }
    let prompt = call(app, &mut conn, "api.prompt", json!({"transport": "HTTP"})).unwrap();
    let text = prompt["text"].as_str().unwrap();
    for t in topics {
        if text.contains(&format!("- {t} — ")) {
            out.push(format!("api.prompt {t}"));
        }
    }
    let discover = engine::platform::api::openrpc::document(app);
    let d = &discover.openrpc;
    for m in d["methods"].as_array().unwrap() {
        if m["x-module"] == module {
            out.push(format!("rpc.discover method {}", m["name"]));
        }
    }
    if d["components"]["tags"].get(module).is_some() {
        out.push(format!("rpc.discover tag {module}"));
    }
    for (key, items) in d["x-model"].as_object().unwrap() {
        for x in items.as_array().unwrap() {
            let owns = x["module"] == module
                || x["modules"]
                    .as_array()
                    .is_some_and(|m| m.iter().any(|m| m == module));
            if owns {
                out.push(format!("rpc.discover x-model.{key} {}", x["code"]));
            }
        }
    }
    out
}

fn app_method(app: &App, name: &str) -> Value {
    let doc = engine::platform::api::openrpc::document(app);
    doc.openrpc["methods"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["name"] == name)
        .cloned()
        .unwrap_or(Value::Null)
}

/// Removes each module from the build (with the modules that require it) and checks that no level
/// of discovery names it any more, while the full build names each module on every level it has.
#[test]
fn a_module_the_build_lacks_is_on_no_level_of_discovery() {
    let full = crate::app_builder().build().expect("server build");
    let doc = engine::platform::api::openrpc::document(&full);
    let label = |code: &str| {
        full.modules()
            .iter()
            .find(|m| m.code == code)
            .map(|m| m.label.clone())
            .unwrap_or_default()
    };
    let topics_of = |code: &str| -> BTreeSet<String> {
        engine::platform::api::openrpc::discovery::guides(&doc)
            .into_iter()
            .filter(|g| g.module == code)
            .map(|g| g.topic)
            .collect()
    };
    let mut failures = Vec::new();
    let mut checked = Vec::new();
    let open = server::modules::entries_of(&edition_community::EDITION);
    for entry in open.iter().filter(|e| e.code() != CORE) {
        let code = entry.code();
        let topics = topics_of(code);
        // The full build names the module (a module with nothing to discover appears on no level).
        let seen = traces_of(&full, code, &label(code), &topics);
        if !seen.contains(&"api.overview.modules".to_string()) {
            continue;
        }
        let without = server::Composition::of(&edition_community::EDITION)
            .without(&[code])
            .app_builder()
            .expect("known module")
            .build()
            .unwrap_or_else(|e| panic!("the server without {code} builds: {e}"));
        let off: Vec<String> = full
            .modules()
            .iter()
            .map(|m| m.code.clone())
            .filter(|c| !without.modules().iter().any(|m| &m.code == c))
            .collect();
        assert!(off.contains(&code.to_string()), "{code}: {off:?}");
        checked.push(code);
        for gone in &off {
            let traces = traces_of(&without, gone, &label(gone), &topics_of(gone));
            if !traces.is_empty() {
                failures.push(format!("без {code}: модуль {gone} видно — {traces:?}"));
            }
        }
        // The namespaces only the modules off the build owned: no `x-namespaces` entry and no tag
        // `ns.<prefix>` of rpc.discover.
        let rest = engine::platform::api::openrpc::document(&without);
        for n in doc.openrpc["x-namespaces"].as_array().unwrap() {
            let owners = n["modules"].as_array().unwrap();
            if !owners.iter().all(|o| off.iter().any(|g| o == g.as_str())) {
                continue;
            }
            let prefix = n["code"].as_str().unwrap();
            if rest.openrpc["x-namespaces"]
                .as_array()
                .unwrap()
                .iter()
                .any(|m| m["code"] == prefix)
                || rest.openrpc["components"]["tags"]
                    .get(format!("ns.{prefix}"))
                    .is_some()
            {
                failures.push(format!("без {code}: простір {prefix}.* лишився"));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    // Every module of the application and the crates of the platform except the core.
    assert_eq!(checked.len(), open.len() - 1, "{checked:?}");
    assert!(checked.contains(&"vat"), "{checked:?}");
}
