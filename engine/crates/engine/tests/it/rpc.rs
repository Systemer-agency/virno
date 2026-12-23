//! JSON-RPC dispatcher behaviour and the generic system/meta/params/rates/policy methods.

use engine::prelude::*;
use engine::testing::{TestApp, date};
use pretty_assertions::assert_eq;

const GENERIC_METHODS: &[&str] = &[
    "system.info.get",
    "system.reset",
    "rpc.discover",
    "meta.catalogTypes",
    "meta.documentTypes",
    "meta.reports",
    "meta.accounts",
    "meta.closingSteps",
    "catalog.list",
    "catalog.get",
    "catalog.save",
    "catalog.markDeleted",
    "doc.list",
    "doc.get",
    "doc.new",
    "doc.recalculate",
    "doc.save",
    "doc.post",
    "doc.unpost",
    "doc.markDeleted",
    "doc.copy",
    "doc.movements.get",
    "links.get",
    "doc.version.list",
    "doc.version.get",
    "doc.repost",
    "report.run",
    "period.lock.get",
    "period.lock.set",
    "norms.versions.list",
    "norms.versions.set",
    "rates.set",
    "rates.get",
    "policy.get",
    "policy.set",
];

#[test]
fn discover_lists_every_generic_method() {
    let mut t = TestApp::new();
    let d = t.ok("rpc.discover", json!({}));
    let names: Vec<&str> = d["methods"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["name"].as_str().unwrap())
        .collect();
    for m in GENERIC_METHODS {
        assert!(names.contains(m), "missing {m}");
    }
    assert!(
        d["methods"]
            .as_array()
            .unwrap()
            .iter()
            .all(|m| !m["summary"].as_str().unwrap().is_empty())
    );
}

#[test]
fn single_batch_and_notification_requests() {
    let mut t = TestApp::new();
    let r = t
        .raw(r#"{"jsonrpc":"2.0","method":"system.info.get","id":1}"#)
        .unwrap();
    assert_eq!(r["id"], 1);
    assert_eq!(r["result"]["today"], "2026-03-15");
    assert_eq!(
        r["result"]["modules"][0],
        json!({"code": "engine", "label": "Ядро", "reportGroup": "Бухгалтерський облік"})
    );
    assert_eq!(r["result"]["dbPath"], ":memory:");
    let r = t
        .raw(
            r#"[{"jsonrpc":"2.0","method":"system.info.get","id":"a"},
                 {"jsonrpc":"2.0","method":"nope.nope","id":"b"},
                 {"jsonrpc":"2.0","method":"system.info.get"}]"#,
        )
        .unwrap();
    let arr = r.as_array().unwrap();
    assert_eq!(arr.len(), 2, "notifications get no response");
    assert_eq!(arr[0]["id"], "a");
    assert_eq!(arr[1]["error"]["code"], -32601);
    assert_eq!(arr[1]["error"]["message"], "Метод «nope.nope» не знайдено");
    assert!(
        t.raw(r#"{"jsonrpc":"2.0","method":"system.info.get"}"#)
            .is_none()
    );
    assert!(
        t.raw(r#"[{"jsonrpc":"2.0","method":"system.info.get"}]"#)
            .is_none()
    );
}

#[test]
fn protocol_errors() {
    let mut t = TestApp::new();
    let r = t.raw("{not json").unwrap();
    assert_eq!(r["error"]["code"], -32700);
    assert_eq!(r["id"], Value::Null);
    let r = t.raw("[]").unwrap();
    assert_eq!(r["error"]["code"], -32600);
    let r = t.raw(r#"{"method":"system.info.get","id":1}"#).unwrap();
    assert_eq!(r["error"]["code"], -32600);
    assert_eq!(r["id"], 1);
    let r = t.raw(r#"{"jsonrpc":"2.0","id":2}"#).unwrap();
    assert_eq!(r["error"]["code"], -32600);
    let r = t
        .raw(r#"{"jsonrpc":"2.0","method":"system.info.get","params":5,"id":3}"#)
        .unwrap();
    assert_eq!(r["error"]["code"], -32602);
    let r = t.raw(r#"[1]"#).unwrap();
    assert_eq!(r[0]["error"]["code"], -32600);
    let r = t
        .raw(r#"{"jsonrpc":"2.0","method":"doc.get","params":{"id":"x"},"id":4}"#)
        .unwrap();
    // A field error of the params: validation (1001) with the field and a Ukrainian message.
    assert_eq!(r["error"]["code"], 1001);
    assert_eq!(
        r["error"]["message"],
        "Поле «Документ»: некоректний ідентифікатор"
    );
    assert_eq!(r["error"]["data"]["kind"], "VALIDATION");
    assert_eq!(r["error"]["data"]["messages"][0]["field"], "id");
    // Positional params are not supported by the use cases.
    let r = t
        .raw(r#"{"jsonrpc":"2.0","method":"doc.get","params":["x"],"id":5}"#)
        .unwrap();
    assert_eq!(r["error"]["code"], -32602);
    assert_eq!(r["error"]["data"]["kind"], "INVALID_PARAMS");
    // The registry entries that describe use cases are not methods.
    let r = t
        .raw(r##"{"jsonrpc":"2.0","method":"doc.get#usecase","params":{},"id":6}"##)
        .unwrap();
    assert_eq!(r["error"]["code"], -32601);
}

#[test]
fn error_payload_follows_the_contract() {
    let mut t = TestApp::new();
    let r = t
        .raw(r#"{"jsonrpc":"2.0","method":"catalog.save","params":{"type":"counterparty","item":{"name":""}},"id":9}"#)
        .unwrap();
    assert_eq!(r["error"]["code"], 1001);
    assert_eq!(r["error"]["data"]["kind"], "VALIDATION");
    assert_eq!(
        r["error"]["data"]["messages"][0],
        json!({"field": "name", "message": "Не заповнено поле «Назва»", "code": "BUSINESS_RULE", "rule": null, "params": null, "pointer": "/name"})
    );
    assert_eq!(r["error"]["message"], "Не заповнено поле «Назва»");
}

#[test]
fn failed_calls_roll_back_completely() {
    let mut t = TestApp::new();
    // doc.save + post fails at posting (no comment) → the draft is not stored either
    let org = t.org("ТОВ");
    let doc = t.doc_json(
        "manual_operation",
        org,
        "2026-03-01",
        json!({}),
        json!({"entries": [{"dr": "92", "cr": "311", "amount": "1"}]}),
    );
    t.err("doc.save", json!({"doc": doc, "post": true}));
    assert_eq!(t.ok("doc.list", json!({}))["total"], 0);
    let numbering: i64 = t.read(|ctx| {
        Ok(ctx
            .test_conn()
            .query_row("SELECT COUNT(*) FROM pri_core_numbering", [], |r| r.get(0))?)
    });
    assert_eq!(numbering, 0, "the number allocation is rolled back too");
}

#[test]
fn metadata_methods() {
    let mut t = TestApp::new();
    let docs = t.ok("meta.documentTypes", json!({}));
    let codes: Vec<&str> = docs
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["code"].as_str().unwrap())
        .collect();
    // The list includes the closing document of the core's orchestrator, the data from before the
    // start of the books and «Податковий статус» of every organization.
    assert_eq!(
        codes,
        vec![
            "tax_status",
            "opening_balance",
            "manual_operation",
            "pre_start_turnovers",
            "month_closing"
        ]
    );
    // The core's «Податковий статус» comes first, so the opening balance is found by its code.
    let ob = docs
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["code"] == "opening_balance")
        .expect("opening_balance");
    assert_eq!(ob["module"], "engine");
    assert_eq!(ob["postable"], true);
    let tables: Vec<&str> = ob["tables"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert_eq!(tables, vec!["accounts", "stock", "settlements", "cash"]);
    assert_eq!(
        ob["tables"][0]["fields"][1]["subcontoOf"],
        json!({"accountField": "account", "index": 1})
    );
    let reports = t.ok("meta.reports", json!({}));
    let codes: Vec<&str> = reports
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["code"].as_str().unwrap())
        .collect();
    assert_eq!(
        codes,
        vec![
            "trial_balance",
            "account_card",
            "account_analysis",
            "subconto_analysis",
            "subconto_card",
            "chess_sheet",
            "entries_journal",
            "wip_by_cost_object",
            "turnovers_by_cost_object",
            "document_movements",
            "journal_order",
            "register_356",
            "general_ledger",
            "accounting_policy",
            "register_report",
            "audit_journal",
            "register_reconciliation",
        ]
    );
    assert_eq!(reports[0]["params"][0]["name"], "org");
    let cats = t.ok("meta.catalogTypes", json!({}));
    let codes: Vec<&str> = cats
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["code"].as_str().unwrap())
        .collect();
    for c in [
        "organization",
        "counterparty",
        "contract",
        "item",
        "warehouse",
        "currency",
        "unit",
        "expense_item",
        "income_item",
        "cash_flow_item",
        "tax",
    ] {
        assert!(codes.contains(&c), "{c}");
    }
    // The engine alone closes months: the general steps of its closing and the step of its service
    // «Валюта» (the revaluation of monetary items).
    let steps = t.ok("meta.closingSteps", json!({}));
    let codes: Vec<&str> = steps
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["code"].as_str().unwrap())
        .collect();
    assert_eq!(
        codes,
        [
            "period_checks",
            "class8_writeoff",
            "fx_revaluation",
            "close_income_expense",
            "close_profit_tax",
            "close_79",
            "final_checks"
        ]
    );
    let kinds = t.ok("meta.subcontoKinds", json!({}));
    assert!(
        kinds
            .as_array()
            .unwrap()
            .iter()
            .any(|k| k["code"] == "bank_account" && k["refType"] == "bank_account")
    );
}

/// `meta.documentTypes {code}` returns one type, identical to its element in the full list; `[]`
/// for a code the build does not have; a malformed code fails with 1001 on `code`. Without `code`
/// it returns the full list, whether the params are absent, empty, `code: null` or `code: ""`.
#[test]
fn document_types_by_code() {
    let mut t = TestApp::new();
    let all = t.ok("meta.documentTypes", json!({}));
    let all = all.as_array().unwrap();
    assert!(all.len() >= 3, "{}", all.len());
    assert_eq!(
        t.ok("meta.documentTypes", Value::Null),
        Value::Array(all.clone())
    );
    // LIVR: an empty value is no value
    for none in [json!(null), json!("")] {
        assert_eq!(
            t.ok("meta.documentTypes", json!({"code": none})),
            Value::Array(all.clone())
        );
    }
    // Fetches each type on its own, in list order: together they equal the whole list byte for
    // byte.
    let mut alone = Vec::new();
    for d in all {
        let one = t.ok("meta.documentTypes", json!({"code": d["code"]}));
        assert_eq!(one.as_array().unwrap().len(), 1, "{}", d["code"]);
        alone.push(one[0].clone());
    }
    assert_eq!(
        serde_json::to_string(&alone).unwrap(),
        serde_json::to_string(all).unwrap()
    );
    // A well-formed code that the build does not have returns nothing, not an error.
    for code in ["trade.sales_invoice", "manual_operatio", "Manual_Operation"] {
        assert_eq!(
            t.ok("meta.documentTypes", json!({"code": code})),
            json!([]),
            "{code}"
        );
    }
    // A malformed code fails with 1001 on the field, with the message in Ukrainian.
    for (code, kind) in [
        (json!("trade sales_invoice"), "WRONG_FORMAT"),
        (json!("_manual"), "WRONG_FORMAT"),
        (json!("a".repeat(101)), "TOO_LONG"),
        (json!(["manual_operation"]), "FORMAT_ERROR"),
    ] {
        let err = t.err("meta.documentTypes", json!({"code": code}));
        assert_eq!(err.code, 1001, "{code}: {err:?}");
        let messages = err.data["messages"].as_array().unwrap();
        assert_eq!(messages.len(), 1, "{code}: {err:?}");
        assert_eq!(messages[0]["field"], "code", "{code}: {err:?}");
        assert_eq!(messages[0]["code"], kind, "{code}: {err:?}");
        let text = messages[0]["message"].as_str().unwrap();
        assert!(
            text.chars().any(|c| ('а'..='я').contains(&c)),
            "{code}: {text}"
        );
    }
}

#[test]
fn norms_through_rpc() {
    let mut t = TestApp::new();
    let list = t.ok("norms.versions.list", json!({"code": "min_wage"}));
    let rows: Vec<(&str, &str, &str, Value)> = list
        .as_array()
        .unwrap()
        .iter()
        .map(|p| {
            (
                p["validFrom"].as_str().unwrap(),
                p["value"].as_str().unwrap(),
                p["status"].as_str().unwrap(),
                p["validTo"].clone(),
            )
        })
        .collect();
    // The history starts at 01.01.2011, the lower bound of accounting: Закон про Держбюджет-2011
    // № 2857-VI, ст. 22: 941 грн з 01.01.2011, 960 грн з 01.04.2011; Закон про Держбюджет-2021,
    // ст. 8: 6 000 грн з 01.01.2021, 6 500 грн з 01.12.2021.
    assert_eq!(
        rows[..2],
        [
            ("2011-01-01", "941.00", "ENACTED", json!("2011-03-31")),
            ("2011-04-01", "960.00", "ENACTED", json!("2011-09-30")),
        ]
    );
    let since_2021: Vec<_> = rows
        .iter()
        .filter(|r| r.0 >= "2021-01-01")
        .cloned()
        .collect();
    assert_eq!(
        since_2021,
        vec![
            ("2021-01-01", "6000.00", "ENACTED", json!("2021-11-30")),
            ("2021-12-01", "6500.00", "ENACTED", json!("2021-12-31")),
            // Закон про Держбюджет-2022, ст. 8; Закон про Держбюджет-2023, ст. 8 (з даних
            // YAML-випадків зарплати)
            ("2022-01-01", "6500.00", "ENACTED", json!("2022-09-30")),
            ("2022-10-01", "6700.00", "ENACTED", json!("2022-12-31")),
            ("2023-01-01", "6700.00", "ENACTED", json!("2023-12-31")),
            // Закон про Держбюджет-2024, ст. 8
            ("2024-01-01", "7100.00", "ENACTED", json!("2024-03-31")),
            ("2024-04-01", "8000.00", "ENACTED", json!("2024-12-31")),
            ("2025-01-01", "8000.00", "ENACTED", json!("2025-12-31")),
            ("2026-01-01", "8647.00", "ENACTED", json!("2026-12-31")),
            // Закон № 5119-IX (Держбюджет-2027), ст. 7
            ("2027-01-01", "9546.00", "ENACTED", Value::Null),
        ]
    );
    let v = |t: &TestApp, code: &str, d: &str| {
        t.read(|ctx| engine::testing::norm(ctx, code, date(d)))
            .to_string()
    };
    assert_eq!(v(&t, "min_wage", "2024-02-01"), "7100.00");
    assert_eq!(v(&t, "min_wage", "2024-11-01"), "8000.00");
    assert_eq!(v(&t, "min_wage", "2025-06-30"), "8000.00");
    assert_eq!(v(&t, "min_wage", "2026-01-01"), "8647.00");
    assert_eq!(v(&t, "min_wage", "2026-12-31"), "8647.00");
    assert_eq!(v(&t, "min_wage", "2027-02-01"), "9546.00");
    assert_eq!(v(&t, "military_levy_rate", "2024-11-30"), "0.015");
    assert_eq!(v(&t, "military_levy_rate", "2024-12-01"), "0.05");
    assert_eq!(v(&t, "esv_rate", "2026-03-01"), "0.22");
    assert_eq!(v(&t, "pdfo_rate", "2026-03-01"), "0.18");
    // VAT rates come from the `vat_rates` norm list: the basic rate is that of the edition in force
    // on the date.
    let basic = t.read(|ctx| {
        Ok(engine::vat::VatRates::on(ctx, date("2026-03-01"))?
            .standard_percent()?
            .to_string())
    });
    assert_eq!(basic, "20");
    let err = t
        .try_write(|ctx| engine::testing::norm(ctx, "min_wage", date("2010-01-01")).map(|_| ()))
        .unwrap_err();
    assert_eq!(
        err.to_string(),
        "Норму «Мінімальна заробітна плата (місячна)» на 01.01.2010 не задано: додайте її версію в «Нормах законодавства»"
    );
    // a version the accountant enters from an act applies from its date (an invented value of 2028)
    t.ok("norms.versions.set", json!({"code": "min_wage", "validFrom": "2028-01-01", "value": "10200.00", "status": "ENACTED", "legalRef": "Закон"}));
    assert_eq!(v(&t, "min_wage", "2027-12-31"), "9546.00");
    assert_eq!(v(&t, "min_wage", "2028-02-01"), "10200.00");
    let err = t.err(
        "norms.versions.set",
        json!({"code": "x", "validFrom": "2027-01-01", "value": " "}),
    );
    assert_eq!(err.data["messages"][0]["field"], "value");
}

#[test]
fn exchange_rates() {
    let mut t = TestApp::new();
    t.set_rate("USD", "2026-03-01", "41.25");
    t.set_rate("USD", "2026-03-10", "41.5");
    let r = t.ok(
        "rates.get",
        json!({"currency": "USD", "date": "2026-03-09"}),
    );
    assert_eq!(
        r,
        json!({"currency": "USD", "date": "2026-03-09", "rate": "41.2500", "validFrom": "2026-03-01"})
    );
    let r = t.ok(
        "rates.get",
        json!({"currency": "USD", "date": "2026-03-31"}),
    );
    assert_eq!(r["rate"], "41.5000");
    assert_eq!(
        t.ok(
            "rates.get",
            json!({"currency": "UAH", "date": "2026-03-31"})
        )["rate"],
        "1.0000"
    );
    let err = t.err(
        "rates.get",
        json!({"currency": "EUR", "date": "2026-03-31"}),
    );
    assert_eq!(err.code, 1006);
    assert_eq!(err.message, "Курс валюти EUR на 31.03.2026 не встановлено");
    let err = t.err(
        "rates.set",
        json!({"currency": "XYZ", "date": "2026-03-31", "rate": "1"}),
    );
    assert_eq!(err.code, 1001);
    let err = t.err(
        "rates.set",
        json!({"currency": "USD", "date": "2026-03-31", "rate": "0"}),
    );
    assert_eq!(err.message, "Курс має бути більшим за нуль");
    let err = t.err(
        "rates.set",
        json!({"currency": "UAH", "date": "2026-03-31", "rate": "2"}),
    );
    assert_eq!(err.code, 1001);
    // Conversion helper: 100 USD × 41.5 = 4 150.00.
    let uah = t.read(|ctx| ctx.to_uah("USD", Amount::from_int(100), date("2026-03-20")));
    assert_eq!(uah, Amount::from_int(4150));
    let list = t.ok("rates.list", json!({"currency": "USD"}));
    assert_eq!(list.as_array().unwrap().len(), 2);
}

#[test]
fn accounting_policy() {
    let mut t = TestApp::new();
    let org = t.org("ТОВ");
    let p = t.ok("policy.get", json!({"org": org}));
    assert_eq!(p["inventoryMethod"], "FIFO");
    assert_eq!(p["allowNegativeStock"], false);
    // The options of the modules live in the sections of their owners: none in the core.
    assert!(p.get("assetThreshold").is_none(), "{p}");
    // The typical policy is recorded with the organization from its first day of accounting
    // (without a start date, from the earliest date, so that it never shadows a version set later).
    assert_eq!(p["validFrom"], "1900-01-01");
    let set = t.ok(
        "policy.set",
        json!({"org": org, "validFrom": "2026-04-01", "policy": {"inventoryMethod": "AVERAGE", "close79Monthly": true}}),
    );
    assert_eq!(set["inventoryMethod"], "AVERAGE");
    assert_eq!(set["validFrom"], "2026-04-01");
    assert_eq!(
        t.ok("policy.get", json!({"org": org, "date": "2026-03-31"}))["inventoryMethod"],
        "FIFO"
    );
    assert_eq!(
        t.ok("policy.get", json!({"org": org, "date": "2026-04-01"}))["inventoryMethod"],
        "AVERAGE"
    );
    let err = t.err(
        "policy.set",
        json!({"org": org, "validFrom": "2026-04-15", "policy": {}}),
    );
    assert_eq!(
        err.message,
        "Облікову політику можна змінювати лише з першого числа місяця"
    );
    let err = t.err(
        "policy.set",
        json!({"org": org, "validFrom": "2026-05-01", "policy": {"inventoryMethod": "lifo"}}),
    );
    assert_eq!(err.code, 1001);
    assert_eq!(err.data["messages"][0]["field"], "policy.inventoryMethod");
    assert_eq!(
        err.message,
        // The option and its values by the words of the policy form (core_options).
        "Оцінка запасів при вибутті: значення «lifo» не підходить. Допустимі значення: FIFO — ФІФО; AVERAGE — Середньозважена собівартість"
    );
    let err = t.err("policy.get", json!({"org": Id::new()}));
    assert_eq!(err.code, 1004);
    let err = t.err("period.lock.get", json!({"org": Id::new()}));
    assert_eq!(err.code, 1004);
}

#[test]
fn system_reset_recreates_the_database() {
    let mut t = TestApp::new();
    let org = t.org("ТОВ");
    // The bank account the manual operation pays from has money, because 311 moves the core's
    // `cash` register, whose balance is controlled.
    t.opening(org, "2025-12-31", &[("311", "1000", "")]);
    t.manual(org, "2026-03-01", &[("92", "311", "10")]);
    let r = t.ok("system.reset", json!({}));
    assert_eq!(r, json!({"ok": true}));
    assert_eq!(
        t.ok("catalog.list", json!({"type": "organization"}))["total"],
        0
    );
    assert_eq!(t.ok("doc.list", json!({}))["total"], 0);
    // Reference data is seeded again.
    assert_eq!(
        t.ok("catalog.list", json!({"type": "currency"}))["total"],
        3
    );
    assert!(
        t.changes
            .iter()
            .any(|c| c.entity == "SYSTEM" && c.action == "RESET")
    );
    let err = t.err("system.reset", json!({"seedDemo": true}));
    assert_eq!(err.message, "Модуль демо-даних не підключено");
}

#[test]
fn custom_rpc_methods_and_panics() {
    #[derive(serde::Deserialize)]
    struct P {
        a: i64,
        b: i64,
    }
    let mut t = TestApp::builder()
        .configure_core(|m| {
            m.rpc_typed(
                "test.add",
                "Сума двох чисел",
                engine::usecase::Access::Public,
                |_, p: P| Ok(json!({"sum": p.a + p.b})),
            );
            m.rpc(
                "test.panic",
                "Збій",
                engine::usecase::Access::Public,
                |_, _| -> Result<Value> { panic!("boom") },
            );
        })
        .build();
    assert_eq!(t.ok("test.add", json!({"a": 2, "b": 3})), json!({"sum": 5}));
    let err = t.err("test.add", json!({"a": 2}));
    assert_eq!(err.code, -32602);
    let err = t.err("test.panic", json!({}));
    assert_eq!(err.code, -32603);
    // The developer's panic text goes to the log, and the user sees Ukrainian text.
    assert!(!err.message.contains("boom"), "{}", err.message);
    assert!(
        err.message.contains("збій обробника методу «test.panic»"),
        "{}",
        err.message
    );
    assert!(err.message.contains("Зміни скасовано"), "{}", err.message);
    // The connection is still usable.
    assert_eq!(t.ok("test.add", json!({"a": 1, "b": 1}))["sum"], 2);
    let d = t.ok("rpc.discover", json!({}));
    assert!(
        d["methods"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["name"] == "test.add" && m["x-module"] == "test")
    );
}

#[test]
fn duplicate_registrations_fail_the_build() {
    let r = engine::App::builder()
        .platform(engine::EngineModule)
        .platform(engine::EngineModule)
        .build();
    assert!(r.is_err());
    let msg = match r {
        Err(e) => e.to_string(),
        Ok(_) => unreachable!(),
    };
    assert!(
        msg.contains("D02 [engine] модуль «engine» зареєстровано двічі"),
        "{msg}"
    );
}

/// The response of `user.agentToken.create` is the token itself, so it is not kept in
/// `sys_core_api_requests` for a repeat. A repeat with the same `requestId` fails with 1005 instead
/// of issuing a second token; a different `requestId` issues a new one.
#[test]
fn an_issued_agent_token_is_not_stored_for_a_repeat() {
    let mut t = TestApp::new();
    let anna = t.user("Анна Коваль");
    let params = json!({"label": "Скрипт", "access": "READ", "requestId": "rid-token-1"});
    let issued = t
        .call_as(&anna, "user.agentToken.create", params.clone())
        .unwrap_or_else(|e| panic!("{}", e.message));
    let token = issued["token"].as_str().unwrap().to_string();
    assert!(token.contains("agt_"), "{token}");
    // The call is recorded, its answer is not.
    let (method, result): (String, String) = t
        .conn
        .query_row(
            "SELECT method, result FROM sys_core_api_requests WHERE request_id = 'rid-token-1'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(method, "user.agentToken.create");
    assert!(
        !result.contains(&token) && !result.contains("agt_"),
        "{result}"
    );
    let secret_rows: i64 = t
        .conn
        .query_row(
            "SELECT COUNT(*) FROM sys_core_api_requests WHERE instr(result, 'agt_') > 0",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(secret_rows, 0);
    // The repeat is refused: no second execution, no token.
    let err = t
        .call_as(&anna, "user.agentToken.create", params)
        .unwrap_err();
    assert_eq!(err.code, 1005, "{}", err.message);
    assert_eq!(err.message, "Токен уже видано цим запитом; видайте новий");
    assert_eq!(err.data["kind"], "CONFLICT");
    let tokens = t.call_as(&anna, "user.agentToken.list", json!({})).unwrap();
    let count = |v: &Value| {
        v.as_array()
            .or_else(|| v["items"].as_array())
            .map_or(0, Vec::len)
    };
    assert_eq!(count(&tokens), 1, "{tokens}");
    // Another requestId issues a new token.
    let other = t
        .call_as(
            &anna,
            "user.agentToken.create",
            json!({"label": "Скрипт", "access": "READ", "requestId": "rid-token-2"}),
        )
        .unwrap_or_else(|e| panic!("{}", e.message));
    assert_ne!(other["token"], issued["token"]);
    let tokens = t.call_as(&anna, "user.agentToken.list", json!({})).unwrap();
    assert_eq!(count(&tokens), 2, "{tokens}");
    // An ordinary writing call keeps its answer for the repeat.
    let org = json!({"type": "organization", "requestId": "rid-org-1",
                     "item": {"name": "ТОВ «Повтор»", "data": {"edrpou": "14360570"}}});
    let first = t.call_as(&anna, "catalog.save", org.clone()).unwrap();
    assert_eq!(t.call_as(&anna, "catalog.save", org).unwrap(), first);
}
