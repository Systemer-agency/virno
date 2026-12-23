//! The report «Відомість цінностей на відповідальному зберіганні» and the method
//! `template.balance.get` show the same balances, read in one place (`queries::balances`). The
//! method checks its input with LIVR (1001, all fields together), returns a typed result whose JSON
//! matches its schema, and is listed in discovery with its schemas.

use engine::prelude::*;
use pretty_assertions::assert_eq;

use super::support::{a, post, receipt, world};

/// The receipt of 05.03 and the return of 20.03 (5 000 kg of wheat, all the bags): on 31.03 the
/// owner still has 7 000 kg of wheat on safekeeping, worth 102 000,00 − 42 500,00 = 59 500,00.
fn after_the_return() -> super::support::World {
    let mut w = world();
    receipt(&mut w);
    let (wheat, bags) = (w.wheat, w.bags);
    post(
        &mut w,
        "2026-03-20",
        "RETURN",
        &[(wheat, "5000", "8.50"), (bags, "400", "6.25")],
    );
    w
}

#[test]
fn the_statement_shows_the_balance_by_owner_and_item() {
    let mut w = after_the_return();
    let r = w.t.report(
        "template.statement",
        json!({"org": w.org, "date": "2026-03-31"}),
    );
    assert_eq!(r.subtitle, "на 31.03.2026");
    let rows: Vec<(String, String, Value, Value)> = r
        .rows
        .iter()
        .map(|row| {
            (
                row.cells["counterparty"].as_str().unwrap_or("").to_string(),
                row.cells["item"].as_str().unwrap_or("").to_string(),
                row.cells["qty"].clone(),
                row.cells["amount"].clone(),
            )
        })
        .collect();
    assert_eq!(
        rows,
        vec![(
            "ТОВ «Агрохолдинг Поділля»".to_string(),
            "Пшениця 3 класу".to_string(),
            json!("7000.000"),
            json!("59500.00")
        )]
    );
    assert_eq!(r.total("amount"), a("59500.00"));
    // On 10.03, before the return: both items, 104 500,00.
    let before = w.t.report(
        "template.statement",
        json!({"org": w.org, "date": "2026-03-10"}),
    );
    assert_eq!(before.rows.len(), 2);
    assert_eq!(before.total("amount"), a("104500.00"));
}

#[test]
fn the_method_returns_the_typed_balance() {
    let mut w = after_the_return();
    let v = w.t.ok(
        "template.balance.get",
        json!({"org": w.org, "date": "2026-03-31"}),
    );
    assert_eq!(
        v,
        json!({
            "org": w.org,
            "date": "2026-03-31",
            "rows": [{
                "counterparty": w.owner, "counterparty$": "ТОВ «Агрохолдинг Поділля»",
                "item": w.wheat, "item$": "Пшениця 3 класу",
                "qty": "7000.000", "amount": "59500.00"
            }],
            "total": "59500.00"
        })
    );
    // One owner only; another owner has nothing.
    let other = w.t.counterparty("ТОВ «Інший поклажодавець»");
    let none = w.t.ok(
        "template.balance.get",
        json!({"org": w.org, "date": "2026-03-31", "counterparty": other}),
    );
    assert_eq!(none["rows"], json!([]));
    assert_eq!(none["total"], json!("0.00"));
}

#[test]
fn the_method_checks_its_input() {
    let mut w = world();
    let err =
        w.t.err("template.balance.get", json!({"date": "31.03.2026"}));
    assert_eq!(err.code, 1001, "{}", err.message);
    let fields: Vec<&str> = err.data["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["field"].as_str().unwrap())
        .collect();
    // All fields together: the missing organization and the date in the wrong format.
    assert_eq!(fields, vec!["org", "date"]);
    let err = w.t.err(
        "template.balance.get",
        json!({"org": Id::new(), "date": "2026-03-31"}),
    );
    assert_eq!(err.code, 1004, "{}", err.message);
}

#[test]
fn the_json_of_the_result_is_what_its_schema_says() {
    let mut w = after_the_return();
    let v = w.t.ok("template.balance.get", json!({"org": w.org}));
    let schema = engine::usecase::result_schema_of::<mod_template::queries::Balance>().unwrap();
    let keys = |o: &Value| -> Vec<String> { o.as_object().unwrap().keys().cloned().collect() };
    assert_eq!(keys(&v), keys(&schema["properties"]));
    // The shared types are `$ref`s to `#/components/schemas/<Name>` of the OpenRPC document.
    let row = &schema["components"]["schemas"]["TemplateBalanceRow"];
    assert_eq!(keys(&v["rows"][0]), keys(&row["properties"]));
}

#[test]
fn the_method_is_discovered_with_the_module_and_the_schemas() {
    let mut w = world();
    let d = w.t.ok("rpc.discover", json!({}));
    let m = d["methods"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["name"] == "template.balance.get")
        .expect("the method in rpc.discover")
        .clone();
    // rpc.discover is the OpenRPC document: the module and the method kind are extensions of the
    // Method Object
    assert_eq!(m["x-module"], "template");
    assert_eq!(m["x-kind"], "QUERY", "{m}");
    let method = w.t.app.rpc_method("template.balance.get").unwrap();
    let info = method.info();
    assert!(info.result.is_some(), "a typed result");
    let errors: Vec<_> = info
        .errors
        .iter()
        .filter_map(|d| engine::usecase::ErrorCode::of(*d))
        .collect();
    assert_eq!(errors, vec![engine::usecase::ErrorCode::NotFound]);
}
