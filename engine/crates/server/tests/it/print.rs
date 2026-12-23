//! Print forms through the server: RPC `print.*` (the only way; there is no `GET /print/…`),
//! covering every printable document type and report of the demo database.

use crate::build_app;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use base64::Engine as _;
use http_body_util::BodyExt;
use pretty_assertions::assert_eq;
use serde_json::{Value, json};
use server::{AppState, router};
use tower::ServiceExt;

fn state() -> AppState {
    let app = build_app(Some(":memory:")).expect("app");
    let conn = app.open_in_memory().expect("db");
    crate::app_client::with_admin(AppState::new(app, conn))
}

struct Reply {
    status: StatusCode,
    headers: axum::http::HeaderMap,
    body: Vec<u8>,
}

impl Reply {
    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).expect("JSON body")
    }
}

async fn send(state: &AppState, req: Request<Body>) -> Reply {
    let resp = router(state.clone()).oneshot(req).await.unwrap();
    let status = resp.status();
    let headers = resp.headers().clone();
    let body = resp
        .into_body()
        .collect()
        .await
        .unwrap()
        .to_bytes()
        .to_vec();
    Reply {
        status,
        headers,
        body,
    }
}

async fn get(state: &AppState, uri: &str) -> Reply {
    send(
        state,
        Request::builder().uri(uri).body(Body::empty()).unwrap(),
    )
    .await
}

async fn rpc(state: &AppState, method: &str, params: Value) -> Value {
    let body = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
    let r = send(
        state,
        Request::builder()
            .method("POST")
            .uri("/rpc")
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap(),
    )
    .await;
    assert_eq!(r.status, StatusCode::OK);
    r.json()
}

async fn ok(state: &AppState, method: &str, params: Value) -> Value {
    let v = rpc(state, method, params.clone()).await;
    assert!(
        v.get("error").is_none(),
        "{method} {params} failed: {}",
        v["error"]
    );
    v["result"].clone()
}

/// An organization with one posted manual operation of 1 500.00 (Dt 281 Ct 631).
async fn manual_operation(s: &AppState) -> (String, String) {
    let org = ok(
        s,
        "catalog.save",
        json!({"type": "organization", "item": {"name": "ТОВ «Друк»", "data": {
            "edrpou": "12345678", "taxSystem": "GENERAL", "director": "Петренко Петро Петрович",
            "accountant": "Коваль Ганна Іванівна"}}}),
    )
    .await["id"]
        .as_str()
        .unwrap()
        .to_string();
    // 281 and 631 move the stock and settlement registers: the entry names the item, the
    // warehouse, the supplier and the contract (stage 2 of the manual operation)
    let id = |v: Value| v["id"].as_str().unwrap().to_string();
    let wh = id(ok(s, "catalog.save", json!({"type": "warehouse", "item": {"name": "Основний склад", "data": {"kind": "WHOLESALE"}}})).await);
    let item = id(ok(
        s,
        "catalog.save",
        json!({"type": "item", "item": {"name": "Цукор", "data": {"kind": "GOODS"}}}),
    )
    .await);
    let cp = id(ok(s, "catalog.save", json!({"type": "counterparty", "item": {"name": "ТОВ «Постачальник»", "data": {"kind": "LEGAL"}}})).await);
    let contract = id(ok(s, "catalog.save", json!({"type": "contract", "item": {"name": "Договір постачання", "data": {"org": org, "counterparty": cp, "kind": "PURCHASE"}}})).await);
    let doc = ok(
        s,
        "doc.save",
        json!({"post": true, "doc": {"type": "manual_operation", "org": org, "date": "2026-03-10",
            "comment": "Оприбуткування товарів", "header": {},
            "tables": {"entries": [{"dr": "281", "drSub1": item, "drSub2": wh, "cr": "631",
                "crSub1": cp, "crSub2": contract, "amount": "1500", "qty": "10"}]}}}),
    )
    .await;
    (org, doc["id"].as_str().unwrap().to_string())
}

#[tokio::test]
async fn rpc_methods_list_render_and_report_errors() {
    let s = state();
    let (org, id) = manual_operation(&s).await;

    let forms = ok(&s, "print.form.list", json!({"document": id})).await;
    assert_eq!(
        forms,
        json!([
            {"code": "accounting_note", "label": "Бухгалтерська довідка", "default": true},
            {"code": "generic_document", "label": "Документ (загальна форма)", "default": false},
        ])
    );
    let forms = ok(&s, "print.form.list", json!({"report": "trial_balance"})).await;
    assert_eq!(
        forms,
        json!([{"code": "generic_report", "label": "Звіт (загальна форма)", "default": true}])
    );

    let printed = ok(&s, "print.document", json!({"id": id})).await;
    assert_eq!(
        printed["fileName"],
        "Бухгалтерська довідка РО-000001 від 10.03.2026.pdf"
    );
    assert_eq!(printed["contentType"], "application/pdf");
    assert_eq!(printed["pages"], 1);
    let pdf = base64::engine::general_purpose::STANDARD
        .decode(printed["base64"].as_str().unwrap())
        .unwrap();
    assert!(pdf.starts_with(b"%PDF"));
    print::testing::assert_text(
        &print::testing::pdf_text(&pdf),
        &[
            "Бухгалтерська довідка № РО-000001 від 10 березня 2026 р.",
            "ТОВ «Друк», ЄДРПОУ 12345678",
            "Оприбуткування товарів",
            "1 500,00",
            "Одна тисяча п'ятсот гривень 00 копійок",
            "Ганна КОВАЛЬ",
        ],
    );

    let generic = ok(
        &s,
        "print.document",
        json!({"id": id, "form": "generic_document"}),
    )
    .await;
    assert_eq!(
        generic["fileName"],
        "Ручна операція РО-000001 від 10.03.2026.pdf"
    );

    let report = ok(
        &s,
        "print.report",
        json!({"code": "trial_balance", "params": {"org": org, "from": "2026-01-01", "to": "2026-03-31"}}),
    )
    .await;
    assert_eq!(
        report["fileName"],
        "Оборотно-сальдова відомість ТОВ «Друк», 01.01.2026–31.03.2026.pdf"
    );
    assert_eq!(report["pages"], 1);

    // errors: unknown document and form, a form of another target, missing parameters
    let missing = rpc(
        &s,
        "print.document",
        json!({"id": "01900000-0000-7000-8000-000000000000"}),
    )
    .await;
    assert_eq!(missing["error"]["code"], 1004);
    let unknown = rpc(&s, "print.document", json!({"id": id, "form": "nope"})).await;
    assert_eq!(unknown["error"]["code"], 1004);
    assert_eq!(
        unknown["error"]["message"],
        "Друковану форму «nope» не знайдено"
    );
    let foreign = rpc(
        &s,
        "print.document",
        json!({"id": id, "form": "trade.sales_waybill"}),
    )
    .await;
    assert_eq!(foreign["error"]["code"], 1004);
    assert_eq!(
        foreign["error"]["message"],
        "Друкована форма «trade.sales_waybill» не призначена для документа «Ручна операція»"
    );
    let neither = rpc(&s, "print.form.list", json!({})).await;
    assert_eq!(neither["error"]["code"], -32602);
    let bad_report = rpc(&s, "print.form.list", json!({"report": "nope"})).await;
    assert_eq!(bad_report["error"]["code"], 1004);
    let range = rpc(
        &s,
        "print.report",
        json!({"code": "trial_balance", "params": {"org": org, "from": "2026-03-31", "to": "2026-01-01"}}),
    )
    .await;
    assert_eq!(range["error"]["code"], 1001);
}

#[tokio::test]
async fn the_same_report_gives_the_same_pdf_and_a_missing_parameter_is_1001() {
    let s = state();
    let (org, id) = manual_operation(&s).await;
    let pdf = |v: &Value| {
        base64::engine::general_purpose::STANDARD
            .decode(v["base64"].as_str().unwrap())
            .unwrap()
    };
    let generic = ok(
        &s,
        "print.document",
        json!({"id": id, "form": "generic_document"}),
    )
    .await;
    print::testing::assert_text(
        &print::testing::pdf_text(&pdf(&generic)),
        &["Ручна операція № РО-000001 від 10 березня 2026 р."],
    );
    let params = json!({"org": org, "from": "2026-01-01", "to": "2026-03-31"});
    let report = ok(
        &s,
        "print.report",
        json!({"code": "trial_balance", "params": params}),
    )
    .await;
    print::testing::assert_text(
        &print::testing::pdf_text(&pdf(&report)),
        &["Оборотно-сальдова відомість", "281", "1 500,00"],
    );
    let explicit = ok(
        &s,
        "print.report",
        json!({"code": "trial_balance", "params": params, "form": "generic_report"}),
    )
    .await;
    assert_eq!(
        pdf(&explicit),
        pdf(&report),
        "the same report gives the same PDF"
    );
    // A required report parameter is missing: a validation error of the parameters.
    let missing = rpc(
        &s,
        "print.report",
        json!({"code": "trial_balance", "params": {}}),
    )
    .await;
    assert_eq!(missing["error"]["code"], 1001, "{missing}");
}

/// The browser prints through the RPC too: there is no `GET /print/…`, and its address is not
/// mistaken for a page of the web client.
#[tokio::test]
async fn there_is_no_print_endpoint() {
    let s = state();
    let (org, id) = manual_operation(&s).await;
    for uri in [
        format!("/print/document/{id}"),
        format!("/print/document/{id}?form=generic_document"),
        format!("/print/report/trial_balance?params=%7B%22org%22%3A%22{org}%22%7D"),
        format!("/print/catalog/counterparty/{id}"),
    ] {
        let r = get(&s, &uri).await;
        assert_eq!(r.status, StatusCode::NOT_FOUND, "{uri}");
        assert!(!r.body.starts_with(b"%PDF"), "{uri}");
        assert_ne!(
            r.headers
                .get(header::CONTENT_TYPE)
                .map(|v| v.to_str().unwrap()),
            Some("application/pdf"),
            "{uri}"
        );
    }
}

/// Templates that the samples of the demo year do not reach (or reach only in one branch), each
/// rendered elsewhere. The template audit leaves their findings out, and the test fails on a listed
/// template that the demo year reaches (the list only shrinks):
/// * `retail_ko2.typ`: КО-2 of a Z-report whose cash refunds exceed its cash sales. The demo year
///   has no such shift;
/// * `template_custody_act.typ`: the example module `mod-template` is not part of the server; its
///   own tests render it;
/// * `diia_city_report.typ`: the demo organization is not a resident of Дія Сіті, so the report is
///   printed empty (`{empty, note}`). The full data is a separate `json!` in
///   `mod-payroll/src/payroll/reports/diia_city_annual/print/` (`pay_title`, `pay` …); one
///   structure with options would make its keys checkable.
const TEMPLATES_THE_DEMO_YEAR_DOES_NOT_REACH: [&str; 3] = [
    "modules/retail/backend/templates/retail_ko2.typ",
    "modules/template/backend/templates/template_custody_act.typ",
    "modules/payroll/backend/templates/diia_city_report.typ",
];

/// Checks what the sample forms printed. A correspondence printed by a form is built from the
/// entries of its document: for every demo-year document a form read, they are the entries
/// `doc.movements.get` shows (samples made on top of the demo year are rolled back, and drafts
/// print the entries that posting them would make). No form prints a code of an enumeration value
/// (`NON_PAYER`) or an identifier.
fn check_printed(
    app: &engine::App,
    conn: &mut rusqlite::Connection,
    dir: &std::path::Path,
    report: &server::samples::SamplesReport,
    correspondences: &[print::correspondence::Read],
) {
    let mut compared = 0;
    for read in correspondences {
        // A sample made on top of the demo year is rolled back: no document.
        let posted = server::call_once(app, conn, "doc.get", json!({"id": read.doc}))
            .is_ok_and(|d| d["status"] == "POSTED");
        if !posted {
            continue;
        }
        let gl = server::call_once(app, conn, "doc.movements.get", json!({"id": read.doc}))
            .expect("doc.movements.get")["gl"]
            .clone();
        let stored: Vec<(String, String, engine::kernel::Amount)> = gl
            .as_array()
            .unwrap()
            .iter()
            .map(|e| {
                (
                    e["dr"].as_str().unwrap().to_string(),
                    e["cr"].as_str().unwrap().to_string(),
                    serde_json::from_value(e["amount"].clone()).unwrap(),
                )
            })
            .collect();
        let (mut read_entries, mut stored) = (read.entries.clone(), stored);
        read_entries.sort();
        stored.sort();
        assert_eq!(read_entries, stored, "the correspondence of {}", read.doc);
        compared += 1;
    }
    assert!(
        compared > 0,
        "no form printed a correspondence of a posted document"
    );

    let mut codes = Vec::new();
    for x in &report.samples {
        let pdf = std::fs::read(dir.join(&x.file)).unwrap();
        let text = print::testing::page_texts(&pdf).concat();
        for token in enum_codes_and_ids(&text) {
            codes.push(format!("{}: {token}", x.file));
        }
    }
    assert!(
        codes.is_empty(),
        "codes of enumerations or identifiers are printed: {codes:#?}"
    );
}

/// The codes of values of enumerations (`NON_PAYER`, `\b[A-Z]{2,}_[A-Z_]+\b`) and the UUIDs in
/// a printed text.
fn enum_codes_and_ids(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    for word in text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '-')) {
        for token in word.split('-') {
            let head = token.split('_').next().unwrap_or("");
            if head.len() >= 2
                && token.contains('_')
                && token.chars().all(|c| c.is_ascii_uppercase() || c == '_')
            {
                found.push(token.to_string());
            }
        }
        let parts: Vec<&str> = word.split('-').collect();
        let uuid = parts.len() == 5
            && parts
                .iter()
                .zip([8, 4, 4, 4, 12])
                .all(|(p, n)| p.len() == n && p.chars().all(|c| c.is_ascii_hexdigit()));
        if uuid {
            found.push(word.to_string());
        }
    }
    found
}

#[test]
fn enum_codes_and_ids_are_found() {
    assert_eq!(
        enum_codes_and_ids(
            "Ставка NON_PAYER, ПДВ 20%, ЄДРПОУ 1234, A_B, ДФ-01 01a247c7-3d58-71bf-8300-f6b36b8eb90c"
        ),
        ["NON_PAYER", "01a247c7-3d58-71bf-8300-f6b36b8eb90c"]
    );
}

/// Every print form on the demo year through `ledgerd print-samples`
/// ([`server::samples::print_samples`]): every specific form of a document type, a report or both,
/// and the generic forms for every document type and report. Forms of document types with no
/// document in the demo year are printed on sample documents that are then rolled back, so the
/// database stays as it was. `PRINT_DUMP_DIR` keeps the PDFs.
#[test]
fn every_print_form_prints_on_the_demo_year() {
    let mut app = build_app(Some(":memory:")).expect("app");
    let mut conn = app.open_in_memory().expect("db");
    let call = |app: &engine::App, conn: &mut rusqlite::Connection, method: &str, params: Value| {
        server::call_once(app, conn, method, params).expect(method)
    };
    let year = 2025;
    let org = call(&app, &mut conn, "demo.seed", json!({"year": year}))["org"].clone();

    let types = call(&app, &mut conn, "meta.documentTypes", json!({}));
    for ty in types.as_array().unwrap() {
        let code = ty["code"].as_str().unwrap();
        assert_eq!(
            ty["printable"], true,
            "{code}: generic_document prints any type"
        );
        let forms = ty["printForms"].as_array().unwrap();
        assert_eq!(
            forms.iter().filter(|f| f["default"] == true).count(),
            1,
            "{code}: exactly one default form"
        );
    }
    let reports = call(&app, &mut conn, "meta.reports", json!({}));
    for meta in reports.as_array().unwrap() {
        assert!(
            meta["printForms"]
                .as_array()
                .unwrap()
                .iter()
                .any(|f| f["code"] == "generic_report"),
            "{}: generic_report prints any report",
            meta["code"]
        );
    }
    let docs_before =
        call(&app, &mut conn, "doc.list", json!({"org": org, "limit": 1}))["total"].clone();

    let temp = tempfile::tempdir().unwrap();
    let dir = std::env::var_os("PRINT_DUMP_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| temp.path().to_path_buf());
    print::templates::start();
    print::correspondence::start();
    let report = server::samples::print_samples(
        &mut app,
        &mut conn,
        &dir,
        &server::samples::SampleOptions::default(),
    )
    .unwrap();
    let recorded = print::templates::finish();
    let correspondences = print::correspondence::finish();
    // The printed forms are checked first (`check_printed`), even if some are missing.
    check_printed(&app, &mut conn, &dir, &report, &correspondences);
    assert!(report.is_complete(), "{}", report.summary());
    // Every `.typ` in the workspace was rendered, and every key a template reads is present in its
    // form's data in at least one sample, on any branch of the template, not just the one the demo
    // year takes.
    let ce = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let audit = recorded.audit(&print::templates::workspace_files(&ce));
    let (audit, stale) = audit.without_known(&TEMPLATES_THE_DEMO_YEAR_DOES_NOT_REACH);
    assert!(audit.is_clean(), "{audit}");
    assert!(
        stale.is_empty(),
        "the demo year reaches these templates now: remove them from the list {stale:?}"
    );
    assert!(!report.seeded, "the demo data of the database is used");

    // Every form has a sample; the generic ones have one for every report and for the document
    // types.
    for meta in app.print_form_metas() {
        assert!(
            report.samples.iter().any(|x| x.form == meta.code),
            "no sample of {}",
            meta.code
        );
    }
    let generic_reports = report
        .samples
        .iter()
        .filter(|x| x.form == "generic_report")
        .count();
    assert_eq!(generic_reports, reports.as_array().unwrap().len());
    for ty in [
        "opening_balance",
        "trade.sales_invoice",
        "trade.purchase_receipt",
        "trade.customer_invoice",
        "month_closing",
    ] {
        assert!(
            report
                .samples
                .iter()
                .any(|x| x.form == "generic_document" && x.target == format!("document:{ty}")),
            "{ty}: generic_document"
        );
    }
    // Reports' own default forms are printed on the demo data too.
    assert!(
        report
            .samples
            .iter()
            .any(|x| x.form == "cash.book_sheet" && x.default)
    );
    // The forms without a document in the demo year are printed on rolled-back samples (the customs
    // declaration of April is in the demo year itself, the manual operation is not:
    // trade-vat-demo-01).
    for form in [
        "accounting_note",
        "assets.oz3",
        "hr.timesheet",
        "cash.currency_application",
        "payroll.sheet",
    ] {
        assert!(
            report
                .samples
                .iter()
                .any(|x| x.form == form && x.source.contains("не зберігається")),
            "{form}: no sample document"
        );
    }
    // A sale is printed with the act to the buyer by default, a liquidation with ОЗ-3.
    let by_form = |code: &str| report.samples.iter().find(|x| x.form == code).unwrap();
    assert!(by_form("assets.sale_act").default);
    assert!(
        !by_form("assets.sale_act")
            .source
            .contains("не зберігається")
    );
    assert!(by_form("assets.oz3").default);

    let (mut broken, mut marked) = (Vec::new(), Vec::new());
    let mut overlapping = Vec::new();
    for x in &report.samples {
        let pdf = std::fs::read(dir.join(&x.file)).unwrap();
        assert!(pdf.starts_with(b"%PDF"), "{}", x.file);
        assert!(x.pages >= 1, "{}", x.file);
        assert_eq!(print::testing::page_count(&pdf), x.pages, "{}", x.file);
        // No amount or date of any form is broken across lines.
        for b in print::testing::broken_numbers(&pdf) {
            broken.push(format!("{}: {b}", x.file));
        }
        // No text of any form is written over another (a caption under a line over the next line).
        for o in print::testing::overlapping_texts(&pdf) {
            overlapping.push(format!("{}: {o}", x.file));
        }
        // The internal mark for a norm or layout not checked against the primary source
        // («(перевірити)») is never printed on any form or report.
        let text: String = print::testing::page_texts(&pdf)
            .concat()
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect();
        if text.to_lowercase().contains("перевірити") {
            marked.push(x.file.clone());
        }
    }
    assert!(
        broken.is_empty(),
        "numbers broken across lines: {broken:#?}"
    );
    assert!(
        overlapping.is_empty(),
        "texts written over one another: {overlapping:#?}"
    );
    assert!(
        marked.is_empty(),
        "the mark «(перевірити)» is printed: {marked:#?}"
    );
    check_generic_forms(&dir, year);
    let index = std::fs::read_to_string(dir.join("index.tsv")).unwrap();
    assert_eq!(index.lines().count(), report.samples.len() + 1);
    assert!(
        index.contains(
            "trade--trade.sales_waybill.pdf\ttrade\ttrade.sales_waybill\tВидаткова накладна\tdocument:trade.sales_invoice\tтак\t1\t"
        ),
        "{index}"
    );
    let readme = std::fs::read_to_string(dir.join("README.md")).unwrap();
    for x in &report.samples {
        assert!(
            readme.contains(&format!("[{0}]({0})", x.file)),
            "README.md lists {}",
            x.file
        );
    }
    assert!(
        readme.contains(
            "| `trade.sales_waybill` | Видаткова накладна (типова) | Реалізація товарів і послуг РН-000001 від 12.01.2025 | 1 | [trade--trade.sales_waybill.pdf](trade--trade.sales_waybill.pdf) |"
        ),
        "{readme}"
    );

    // Nothing from the samples remains in the database, and the period lock is restored.
    let docs_after =
        call(&app, &mut conn, "doc.list", json!({"org": org, "limit": 1}))["total"].clone();
    assert_eq!(docs_after, docs_before);
    let lock = call(&app, &mut conn, "period.lock.get", json!({"org": org}));
    assert_eq!(lock["lockDate"], format!("{year}-12-31"));

    // A second run uses the same data and produces the same files.
    let again = server::samples::print_samples(
        &mut app,
        &mut conn,
        &dir,
        &server::samples::SampleOptions::default(),
    )
    .unwrap();
    assert_eq!(again.samples, report.samples);
}

/// The generic forms of the demo year: wide reports are split into column parts with amounts kept
/// whole, hierarchies indent line names, years are written without a space, entries show account
/// names, and wide documents are in landscape.
fn check_generic_forms(dir: &std::path::Path, year: i32) {
    use engine::kernel::Decimal;
    use print::testing::{TextRun, normalize, page_texts, run_of, text_runs};
    let read = |file: &str| std::fs::read(dir.join(file)).unwrap_or_else(|e| panic!("{file}: {e}"));
    let text = |pdf: &[u8]| normalize(&page_texts(pdf).join("\n"));
    let same_line = |a: &TextRun, b: &TextRun| {
        assert!(
            (a.y - b.y).abs() < Decimal::new(25, 2),
            "{a:?} and {b:?} are not on one line"
        );
    };

    // The chess sheet (28 columns) is printed in parts repeating «Дт \ Кт»; no amount wraps.
    let chess = read("print--generic_report--chess_sheet.pdf");
    let chess_text = text(&chess);
    assert!(chess_text.contains("Частина 1 з 2"), "{chess_text}");
    assert!(chess_text.contains("Частина 2 з 2"), "{chess_text}");
    let lines: Vec<String> = page_texts(&chess)
        .iter()
        .flat_map(|p| p.lines().map(normalize).collect::<Vec<_>>())
        .collect();
    assert!(
        lines.iter().all(|l| !l.starts_with("000,00")),
        "amounts broken in the chess sheet: {lines:?}"
    );

    // On the balance sheet the line codes stay on their rows and the names are indented.
    let balance = read("print--generic_report--statements.balance_sheet.pdf");
    let runs = &text_runs(&balance)[0];
    same_line(run_of(runs, "1001"), run_of(runs, "первісна вартість"));
    same_line(run_of(runs, "1012"), run_of(runs, "знос"));
    let name_x = run_of(runs, "Нематеріальні активи").x;
    assert!(run_of(runs, "первісна вартість").x > name_x + Decimal::from(8));

    // The year is printed as a year.
    let profit = text(&read(
        "print--generic_report--closing.profit_tax_declaration.pdf",
    ));
    assert!(profit.contains(&format!("Рік: {year}")), "{profit}");
    assert!(!profit.contains("2 0"), "{profit}");

    // Postings with the names of the accounts.
    let note = text(&read("print--accounting_note--opening_balance.pdf"));
    assert!(note.contains("00 Допоміжний рахунок"), "{note}");
    assert!(note.contains("401 Статутний капітал"), "{note}");

    // A payroll accrual (13 columns of taxes) is printed in landscape: text right of 595 pt.
    let payroll = text_runs(&read("print--generic_document--payroll.accrual.pdf"));
    let a4_width = Decimal::from(595);
    assert!(payroll[0].iter().any(|r| r.x > a4_width), "portrait");
    // (a cash expense order: the demo year has no manual operation since its import VAT is a
    // customs declaration, trade-vat-demo-01)
    let manual = text_runs(&read("print--generic_document--cash.expense.pdf"));
    assert!(
        manual[0].iter().all(|r| r.x < a4_width),
        "a narrow document stays portrait"
    );
}
