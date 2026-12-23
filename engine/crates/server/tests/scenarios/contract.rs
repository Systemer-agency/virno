//! The API contract against the assembled application: the methods respond with the documented
//! shape. (The API contract document itself, that every documented method and report is registered,
//! is checked by the golden test `api_contract_docs`.)

use std::collections::BTreeSet;

use engine::prelude::*;
use pretty_assertions::assert_eq;

use crate::common::*;

fn keys(v: &Value) -> BTreeSet<String> {
    v.as_object()
        .unwrap_or_else(|| panic!("not an object: {v}"))
        .keys()
        .cloned()
        .collect()
}

#[track_caller]
fn has_keys(v: &Value, expected: &[&str]) {
    let k = keys(v);
    for e in expected {
        assert!(k.contains(*e), "missing «{e}» in {v:#}");
    }
}

/// The methods of `rpc.discover` and the reports of `meta.reports` carry the fields that clients
/// read. (A golden test, `api_contract_docs`, checks the contract document against the application:
/// every documented method and report is registered, and every registered one is documented.)
#[test]
fn the_discovered_methods_and_reports_have_their_keys() {
    let mut t = app("2026-03-15");
    for m in t.ok("rpc.discover", json!({}))["methods"]
        .as_array()
        .unwrap()
    {
        has_keys(m, &["name", "summary", "x-module"]);
        assert!(!m["summary"].as_str().unwrap().trim().is_empty(), "{m}");
    }
    let reports = t.ok("meta.reports", json!({}));
    assert!(reports.as_array().unwrap().len() >= 25, "{reports}");
    for r in reports.as_array().unwrap() {
        has_keys(r, &["code", "label", "module", "params"]);
    }
}

/// Every JSON-RPC method of the assembled application is a use case: `rpc.discover` (the OpenRPC
/// document) publishes its read-only flag and the LIVR rules of every parameter (`x-livr`), which
/// compile as one schema, and invalid parameters get 1001 with the path of the field.
#[test]
fn every_method_is_a_use_case_with_a_livr_schema() {
    let built = server::build_app_of(&edition_community::EDITION, None).expect("app builds");
    let mut t = app("2026-03-15");
    let discovered = t.ok("rpc.discover", json!({}));
    let methods = discovered["methods"].as_array().unwrap();
    // The scenario harness has the same methods as ledgerd.
    let names: BTreeSet<&str> = methods
        .iter()
        .map(|m| m["name"].as_str().unwrap())
        .collect();
    let ledgerd: BTreeSet<&str> = built.rpc_methods().map(|m| m.name()).collect();
    assert_eq!(names, ledgerd);
    let mut not_use_cases = Vec::new();
    for m in methods {
        let name = m["name"].as_str().unwrap();
        let input = engine::platform::api::openrpc::livr_schema(m);
        if !m["x-kind"].is_string() || !input.is_object() {
            not_use_cases.push(name.to_string());
            continue;
        }
        engine::usecase::rules::validator(&input)
            .unwrap_or_else(|e| panic!("{name}: LIVR schema does not compile: {e:?}"));
    }
    assert!(
        not_use_cases.is_empty(),
        "registered without a use case (no LIVR schema in rpc.discover): {not_use_cases:?}"
    );
    // Server-level methods are use cases too.
    for m in server::usecases::methods() {
        assert!(!m.info().description.trim().is_empty(), "{}", m.name());
        let schema = m.info().input.clone();
        assert!(schema.is_object(), "{}: {schema}", m.name());
        engine::usecase::rules::validator(&schema)
            .unwrap_or_else(|e| panic!("{}: LIVR schema does not compile: {e:?}", m.name()));
    }
    // Field errors of any method: 1001 with the path of the field.
    let err = t.err(
        "vat.taxInvoice.generate",
        json!({"org": "x", "period": "2026-13"}),
    );
    assert_eq!(err.code, 1001);
    let fields: Vec<&str> = err.data["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["field"].as_str().unwrap())
        .collect();
    assert_eq!(fields, vec!["org", "period"]);
}

#[test]
fn ledgerd_registers_the_same_modules_as_the_scenarios() {
    let app = server::build_app_of(&edition_community::EDITION, None).expect("app builds");
    let mut t = app_for_info();
    let info = t.ok("system.info.get", json!({}));
    let ours: Vec<&str> = info["modules"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["code"].as_str().unwrap())
        .collect();
    let theirs: Vec<&str> = app.modules().iter().map(|m| m.code.as_str()).collect();
    assert_eq!(ours, theirs);
}

fn app_for_info() -> engine::testing::TestApp {
    app("2026-03-15")
}

#[test]
fn metadata_has_the_documented_shape() {
    let mut t = app("2026-03-15");
    let info = t.ok("system.info.get", json!({}));
    has_keys(&info, &["version", "dbPath", "modules", "today"]);
    for c in t.ok("meta.catalogTypes", json!({})).as_array().unwrap() {
        has_keys(
            c,
            &[
                "code",
                "label",
                "labelPlural",
                "hierarchical",
                "orgScoped",
                "fields",
                "module",
            ],
        );
    }
    let docs = t.ok("meta.documentTypes", json!({}));
    for d in docs.as_array().unwrap() {
        has_keys(
            d,
            &[
                "code",
                "label",
                "labelPlural",
                "module",
                "fields",
                "tables",
                "basedOn",
                "postable",
                "printable",
                "numberPrefix",
                "system",
            ],
        );
        // Every «на підставі» source is a registered type.
        for src in d["basedOn"].as_array().unwrap() {
            assert!(
                docs.as_array().unwrap().iter().any(|x| x["code"] == *src),
                "{} basedOn {src}",
                d["code"]
            );
        }
        for f in d["fields"].as_array().unwrap() {
            has_keys(f, &["name", "label", "kind", "required", "readOnly"]);
            assert!(
                f["label"].as_str().is_some_and(|l| !l.trim().is_empty()),
                "{f}"
            );
        }
    }
    let doc_type = |code: &str| {
        docs.as_array()
            .unwrap()
            .iter()
            .find(|d| d["code"] == code)
            .unwrap_or_else(|| panic!("{code}"))
            .clone()
    };
    let field = |d: &Value, name: &str| {
        d["fields"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["name"] == name)
            .unwrap_or_else(|| panic!("{} has no {name}", d["code"]))
            .clone()
    };
    // Document references are marked for the client.
    assert_eq!(
        field(&doc_type("trade.customer_return"), "sale")["refKind"],
        "DOCUMENT"
    );
    assert_eq!(
        field(&doc_type("trade.supplier_return"), "receipt")["refKind"],
        "DOCUMENT"
    );
    assert_eq!(
        field(&doc_type("vat.tax_adjustment"), "taxInvoice")["refKind"],
        "DOCUMENT"
    );
    assert!(
        field(&doc_type("trade.sales_invoice"), "counterparty")
            .get("refKind")
            .is_none()
    );
    // months are `period` fields
    assert_eq!(
        field(&doc_type("payroll.accrual"), "period")["kind"],
        "PERIOD"
    );
    // Cross-module «на підставі» sources are present in the full application.
    let based = |code: &str| doc_type(code)["basedOn"].clone();
    for (target, src) in [
        ("vat.tax_invoice", "trade.sales_invoice"),
        ("vat.tax_invoice", "cash.bank_receipt"),
        ("vat.incoming_tax_invoice", "trade.purchase_receipt"),
        ("cash.bank_receipt", "trade.customer_invoice"),
        ("cash.bank_payment", "trade.purchase_receipt"),
    ] {
        assert!(
            based(target).as_array().unwrap().iter().any(|v| v == src),
            "{target} ← {src}"
        );
    }
    let accounts = t.ok("meta.accounts", json!({"search": "281"}));
    has_keys(
        &accounts[0],
        &[
            "code",
            "name",
            "kind",
            "parentCode",
            "quantitative",
            "currency",
            "offBalance",
            "subconto",
        ],
    );
    for s in t.ok("meta.closingSteps", json!({})).as_array().unwrap() {
        has_keys(s, &["code", "label", "order", "scope"]);
    }
    let steps: Vec<String> = t
        .ok("meta.closingSteps", json!({}))
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["code"].as_str().unwrap().to_string())
        .collect();
    for code in [
        "fx_revaluation",
        "assets.depreciation",
        "inventory.costing_check",
        "closing.overhead_allocation",
        "vat.control",
        "payroll.check",
        "close_income_expense",
        "closing.profit_tax",
        "close_79",
    ] {
        assert!(steps.iter().any(|s| s == code), "{code}: {steps:?}");
    }
}

#[test]
fn methods_answer_with_the_documented_shape() {
    let mut w = World::new("2026-03-15");
    w.open("100000");
    let org = w.org;
    w.buy("2026-01-10", "10", "60");
    let sale = w.sell("2026-01-20", "5", "120");
    let t = &mut w.t;

    // catalogs and documents
    let list = t.ok("catalog.list", json!({"type": "item"}));
    has_keys(&list, &["items", "total"]);
    has_keys(
        &list["items"][0],
        &[
            "id",
            "code",
            "name",
            "isGroup",
            "parent",
            "deletionMark",
            "data",
        ],
    );
    let doc = t.ok("doc.get", json!({"id": sale}));
    has_keys(
        &doc,
        &[
            "id",
            "type",
            "org",
            "number",
            "date",
            "status",
            "deletionMark",
            "version",
            "basedOn",
            "comment",
            "header",
            "tables",
            "totals",
        ],
    );
    let list = t.ok("doc.list", json!({"org": org}));
    has_keys(&list, &["items", "total"]);
    has_keys(
        &list["items"][0],
        &[
            "id",
            "type",
            "typeLabel",
            "number",
            "date",
            "status",
            "deletionMark",
            "total",
            "comment",
        ],
    );
    let mv = t.ok("doc.movements.get", json!({"id": sale}));
    has_keys(&mv, &["gl", "registers"]);
    has_keys(
        &mv["gl"][0],
        &[
            "lineNo", "source", "date", "dr", "drSub$", "cr", "crSub$", "amount", "content",
        ],
    );
    has_keys(&mv["registers"][0], &["register", "label", "rows"]);
    has_keys(
        &t.ok("links.get", json!({"id": sale}))["roots"][0],
        &["id", "type", "number", "date", "status", "children"],
    );
    has_keys(
        &t.ok("doc.version.list", json!({"id": sale}))[0],
        &["version", "action", "status", "changedAt"],
    );
    let rep = t.ok(
        "doc.repost",
        json!({"org": org, "from": "2026-01-01", "to": "2026-01-31"}),
    );
    has_keys(&rep, &["reposted", "errors"]);
    // The purchase and the sale of January (the opening balance is dated 31.12.2025).
    assert_eq!(rep["reposted"], 2);

    // period, params, rates, policy
    has_keys(
        &t.ok("period.lock.get", json!({"org": org})),
        &["org", "lockDate"],
    );
    has_keys(
        &t.ok("norms.versions.list", json!({"code": "min_wage"}))[0],
        &[
            "code",
            "validFrom",
            "validTo",
            "value",
            "status",
            "legalRef",
            "effect",
            "basis",
        ],
    );
    t.ok(
        "rates.set",
        json!({"currency": "USD", "date": "2026-01-02", "rate": "42.1"}),
    );
    let rate = t.ok(
        "rates.get",
        json!({"currency": "USD", "date": "2026-01-15"}),
    );
    has_keys(&rate, &["currency", "date", "rate"]);
    assert_eq!(rate["rate"], "42.1000");
    has_keys(
        &t.ok("policy.get", json!({"org": org})),
        &["inventoryMethod", "allowNegativeStock"],
    );

    // module methods
    has_keys(
        &t.ok(
            "inventory.costing.recalculate",
            json!({"org": org, "from": "2026-01-01"}),
        ),
        &["keys", "changedEntries"],
    );
    has_keys(
        &t.ok("inventory.costing.check", json!({"org": org})),
        &["ok", "diffs"],
    );
    let sea = t.ok(
        "vat.registrationLimit.get",
        json!({"org": org, "date": "2026-01-31"}),
    );
    has_keys(&sea, &["balance", "components"]);
    has_keys(
        &sea["components"],
        &["incoming", "customs", "topups", "outgoing"],
    );
    let decl = t.ok(
        "vat.declaration.get",
        json!({"org": org, "period": "2026-01"}),
    );
    has_keys(&decl, &["lines", "payable", "refundable", "xml"]);
    has_keys(&decl["lines"][0], &["code", "label", "base", "vat"]);
    let generated = t.ok(
        "vat.taxInvoice.generate",
        json!({"org": org, "period": "2026-01"}),
    );
    has_keys(&generated, &["created", "skipped"]);
    let ti = id(&generated["created"][0]["id"]);
    t.ok("doc.post", json!({"id": ti}));
    let erpn = t.ok("vat.erpn.submit", json!({"id": ti, "date": "2026-01-25"}));
    has_keys(&erpn, &["status", "deadline", "daysLate", "penalty"]);
    has_keys(
        &t.ok(
            "vat.erpnStatus.list",
            json!({"org": org, "period": "2026-01"}),
        )[0],
        &[
            "docId",
            "number",
            "date",
            "counterparty$",
            "status",
            "deadline",
            "penalty",
        ],
    );
    has_keys(
        &t.ok(
            "vat.deadline.list",
            json!({"org": org, "from": "2026-01-01", "to": "2026-01-31"}),
        )[0],
        &["docId", "number", "deadline", "status"],
    );
    t.ok("vat.dataTable.get", json!({"org": org}));
    let status = t.ok("closing.month.list", json!({"org": org, "year": 2026}));
    has_keys(
        &status["months"][0],
        &["period", "status", "lockDate", "summary"],
    );
    let january = t.ok(
        "closing.month.get",
        json!({"org": org, "period": "2026-01"}),
    );
    has_keys(&january, &["period", "status", "summary", "steps"]);
    let preview = t.ok(
        "closing.month.preview",
        json!({"org": org, "period": "2026-01"}),
    );
    has_keys(
        &preview["steps"][0],
        &["code", "status", "movements", "diagnostics"],
    );
    let emp = t.catalog(
        "employee",
        "Коваль Олена",
        json!({"org": org, "rnokpp": "3000000303", "salary": "15000", "expense": {"account": "92"},
               "hireDate": "2025-06-01"}),
    );
    let accrual = t.ok("payroll.preview", json!({"org": org, "period": "2026-01"}));
    assert_eq!(accrual["type"], "payroll.accrual");
    assert_eq!(accrual["status"], "DRAFT");
    t.ok(
        "payroll.calculate",
        json!({"org": org, "period": "2026-01", "post": true}),
    );
    let slip = t.ok(
        "payroll.payslip.get",
        json!({"org": org, "period": "2026-01", "employee": emp}),
    );
    has_keys(&slip, &["title", "columns", "rows", "totals"]);

    // Bank statement import: parsed lines with the match explanation.
    let content =
        include_str!("../../../../../modules/cash/backend/tests/fixtures/statement_march_utf8.txt");
    let parsed = t.ok(
        "cash.bankStatement.preview",
        json!({"org": org, "bankAccount": w.bank, "content": base64_of(content), "format": "1c"}),
    );
    has_keys(&parsed, &["lines"]);
    has_keys(
        &parsed["lines"][0],
        &["date", "amount", "direction", "match"],
    );
    has_keys(
        &parsed["lines"][0]["match"],
        &["kind", "docType", "confidence", "reason"],
    );

    // Every report runs with the basic parameters (and fails with 1001, not a crash, when specific
    // ones are missing).
    let reports = t.ok("meta.reports", json!({}));
    for r in reports.as_array().unwrap() {
        let code = r["code"].as_str().unwrap();
        let mut params = json!({"org": org, "from": "2026-01-01", "to": "2026-01-31",
                                "date": "2026-01-31", "period": "2026-01"});
        if code == "document_movements" {
            params["id"] = json!(sale);
        }
        if code == "account_card" || code == "account_analysis" {
            params["account"] = json!("281");
        }
        match t.call("report.run", json!({"code": code, "params": params})) {
            Ok(v) => has_keys(&v, &["title", "columns", "rows", "totals"]),
            Err(e) => assert_eq!(e.code, 1001, "{code}: {e:?}"),
        }
    }
}

/// Standard base64 (the statement is sent base64-encoded).
fn base64_of(text: &str) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(ALPHABET[((n >> (18 - 6 * i)) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}
