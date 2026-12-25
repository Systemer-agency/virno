//! The use-case layer over RPC: LIVR validation of the params with all field errors at once,
//! document and catalog rules generated from metadata, their merge with the engine's own
//! validation, and discovery.

use engine::prelude::*;
use engine::testing::{FnDocument, TestApp};
use engine::usecase::meta_schema;
use pretty_assertions::assert_eq;

fn app() -> TestApp {
    TestApp::builder()
        .configure(|m| {
            m.document(FnDocument::new(
                DocumentTypeMeta::new(
                    "uc_sale",
                    "Тестова реалізація",
                    "Тестові реалізації",
                    "test",
                )
                .number_prefix("УР-")
                .field(
                    FieldMeta::reference("counterparty", "Контрагент", "counterparty").required(),
                )
                .field(FieldMeta::amount("amount", "Сума").required())
                .field(FieldMeta::date("due", "Сплатити до"))
                .field(FieldMeta::enumeration(
                    "kind",
                    "Вид",
                    &[("goods", "Товари"), ("services", "Послуги")],
                ))
                .table(TableMeta::new(
                    "lines",
                    "Рядки",
                    vec![
                        FieldMeta::qty("qty", "Кількість").required(),
                        FieldMeta::price("price", "Ціна"),
                    ],
                )),
                |_, doc| {
                    let cp = doc.header.req_id("counterparty", "Контрагент")?;
                    let mut set = MovementSet::new();
                    set.entry(
                        GlEntry::new("361", "702", doc.header.get_amount("amount")?).dr_subs([cp]),
                    );
                    Ok(set)
                },
            ));
            m.catalog(
                CatalogTypeMeta::new("uc_item", "Тестовий елемент", "Тестові елементи")
                    .field(FieldMeta::string("article", "Артикул").required())
                    .field(FieldMeta::price("price", "Ціна"))
                    .field(FieldMeta::boolean("active", "Діє")),
            );
        })
        .build()
}

fn messages(err: &engine::testing::RpcError) -> Vec<(String, String)> {
    err.data["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| {
            (
                m["field"].as_str().unwrap().to_string(),
                m["message"].as_str().unwrap().to_string(),
            )
        })
        .collect()
}

fn fields(err: &engine::testing::RpcError) -> Vec<String> {
    messages(err).into_iter().map(|(f, _)| f).collect()
}

#[test]
fn params_errors_come_back_at_once_with_paths_and_labels() {
    let mut t = app();
    let err = t.err(
        "doc.list",
        json!({"org": "x", "from": "2026-02-30", "status": "OPEN", "types": ["a", "b", {}], "limit": "many"}),
    );
    assert_eq!(err.code, 1001);
    assert_eq!(err.data["kind"], "VALIDATION");
    assert_eq!(
        messages(&err),
        vec![
            (
                "org".into(),
                "Поле «Організація»: некоректний ідентифікатор".into()
            ),
            (
                "types[2]".into(),
                "Типи документів, рядок 3: поле «Типи документів»: очікується текст".into()
            ),
            (
                "from".into(),
                "Поле «Початок періоду»: некоректна дата (очікується РРРР-ММ-ДД)".into()
            ),
            (
                "status".into(),
                "Поле «Стан»: недопустиме значення «OPEN» (допустимі: DRAFT, POSTED)".into()
            ),
            (
                "limit".into(),
                "Поле «Кількість рядків»: очікується ціле число".into()
            ),
        ]
    );
    // The error message joins all field messages.
    assert!(err.message.contains("; "), "{}", err.message);
}

#[test]
fn a_document_with_format_errors_reports_them_with_the_engine_errors() {
    let mut t = app();
    let org = t.org("ТОВ «Тест»");
    let cp = t.counterparty("Альфа");
    let doc = t.doc_json(
        "uc_sale",
        org,
        "2026-03-10",
        json!({"counterparty": cp, "amount": "сто", "kind": "x"}),
        json!({"lines": [{"qty": "2", "price": "1"}, {"price": "дорого"}]}),
    );
    // Saving without posting: the format errors of the fields, by the rules of the type.
    let err = t.err("doc.save", json!({"doc": doc}));
    assert_eq!(err.code, 1001);
    assert_eq!(
        fields(&err),
        vec!["amount", "kind", "lines[1].price"],
        "{err:?}"
    );
    assert_eq!(
        messages(&err)[2].1,
        "Рядки, рядок 2: поле «Ціна»: некоректна ціна"
    );
    // posting: also the required fields the engine checks (here a row without quantity)
    let err = t.err("doc.save", json!({"doc": doc, "post": true}));
    assert_eq!(
        fields(&err),
        vec!["amount", "kind", "lines[1].qty", "lines[1].price"],
        "{err:?}"
    );
    // Recalculation reports the same format errors.
    let err = t.err("doc.recalculate", json!({"doc": doc}));
    assert_eq!(fields(&err), vec!["amount", "kind", "lines[1].price"]);
    // Nothing was saved.
    let list = t.ok("doc.list", json!({"org": org}));
    assert_eq!(list["total"], 0);
}

#[test]
fn the_structure_of_a_document_is_checked_before_anything_runs() {
    let mut t = app();
    let err = t.err(
        "doc.save",
        json!({"doc": {"type": "uc_sale", "org": "x", "date": "15.03.2026",
                       "header": {"amount": "x"}, "tables": {"lines": [5]}},
               "post": "так", "timeSeq": "first"}),
    );
    assert_eq!(err.code, 1001);
    assert_eq!(
        messages(&err),
        vec![
            (
                "org".into(),
                "Поле «Організація»: некоректний ідентифікатор".into()
            ),
            (
                "date".into(),
                "Поле «Дата»: некоректна дата (очікується РРРР-ММ-ДД)".into()
            ),
            (
                "post".into(),
                "Поле «Провести»: очікується так/ні (true або false)".into()
            ),
            (
                "timeSeq".into(),
                "Поле «Позиція в хронології»: очікується ціле число".into()
            ),
            ("amount".into(), "Поле «Сума»: некоректна сума".into()),
            (
                "lines[0]".into(),
                "Рядки, рядок 1: поле «Рядок»: очікується об'єкт".into()
            ),
        ]
    );
    let err = t.err("doc.save", json!({}));
    assert_eq!(
        messages(&err),
        vec![("doc".into(), "Не заповнено поле «Документ»".into())]
    );
}

#[test]
fn engine_errors_that_are_not_validation_win() {
    let mut t = app();
    let org = t.org("ТОВ «Тест»");
    let cp = t.counterparty("Альфа");
    t.set_lock(org, Some("2026-03-31"));
    let doc = t.doc_json(
        "uc_sale",
        org,
        "2026-03-10",
        json!({"counterparty": cp, "amount": "сто"}),
        json!({}),
    );
    // The period lock is checked by the engine before the fields.
    let err = t.err("doc.save", json!({"doc": doc}));
    assert_eq!(err.code, 1002);
    // An unknown type: the structure is valid, the engine answers 1004.
    let mut unknown = doc.clone();
    unknown["type"] = json!("nope");
    assert_eq!(t.err("doc.save", json!({"doc": unknown})).code, 1004);
}

#[test]
fn a_valid_document_is_saved_as_sent() {
    let mut t = app();
    let org = t.org("ТОВ «Тест»");
    let cp = t.counterparty("Альфа");
    let mut doc = t.doc_json(
        "uc_sale",
        org,
        "2026-03-10",
        json!({"counterparty": cp, "amount": "1 200,5", "due": "2026-04-01", "custom": {"a": 1}}),
        json!({"lines": [{"qty": 2, "price": "10"}]}),
    );
    doc["number"] = json!(17);
    // A key that is no field of the type is refused (суворе введення, рішення 9).
    let err = t.err("doc.save", json!({"doc": doc, "post": true}));
    assert_eq!(err.code, 1001);
    assert_eq!(
        messages(&err),
        vec![("custom".into(), "Невідоме поле «custom»".into())]
    );
    doc["header"].as_object_mut().unwrap().remove("custom");
    let saved = t.ok("doc.save", json!({"doc": doc, "post": true}));
    assert_eq!(saved["status"], "POSTED");
    assert_eq!(saved["number"], "17");
    assert_eq!(saved["header"]["amount"], "1200.50");
    assert_eq!(saved["tables"]["lines"][0]["qty"], "2.000");
}

#[test]
fn catalog_items_are_validated_by_the_rules_of_their_type() {
    let mut t = app();
    let err = t.err(
        "catalog.save",
        json!({"type": "uc_item", "item": {"name": "  ", "data": {"price": "x", "active": "так"}}}),
    );
    assert_eq!(err.code, 1001);
    assert_eq!(
        messages(&err),
        vec![
            ("name".into(), "Не заповнено поле «Назва»".into()),
            ("data.article".into(), "Не заповнено поле «Артикул»".into()),
            ("data.price".into(), "Поле «Ціна»: некоректна ціна".into()),
            ("data.active".into(), "Поле «Діє»: очікується так/ні".into()),
        ]
    );
    let err = t.err(
        "catalog.save",
        json!({"type": "uc_item", "item": {"id": "x"}}),
    );
    assert_eq!(
        messages(&err),
        vec![(
            "id".into(),
            "Поле «Ідентифікатор»: некоректний ідентифікатор".into()
        )]
    );
    let err = t.err("catalog.save", json!({"item": {}}));
    assert_eq!(
        messages(&err),
        vec![("type".into(), "Не заповнено поле «Тип довідника»".into())]
    );
    let item = t.ok(
        "catalog.save",
        json!({"type": "uc_item", "item": {"code": 7, "name": "Болт", "data": {"article": "Б-1", "price": "2,5"}}}),
    );
    assert_eq!(item["code"], "7");
    // Catalog data is stored as sent (the rules only check it).
    assert_eq!(item["data"]["price"], "2,5");
}

#[test]
fn metadata_publishes_the_rules_of_documents_and_catalogs() {
    let mut t = app();
    let docs = t.ok("meta.documentTypes", json!({}));
    let sale = docs
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["code"] == "uc_sale")
        .unwrap();
    assert_eq!(
        sale["livr"]["save"]["header"]["nested_object"]["amount"],
        json!(["trim", "amount"])
    );
    assert_eq!(
        sale["livr"]["post"]["header"]["nested_object"]["amount"],
        json!(["trim", "required", "amount"])
    );
    assert_eq!(
        sale["livr"]["post"]["tables"]["nested_object"]["lines"]["list_of_objects"]["qty"],
        json!(["trim", "required", "qty"])
    );
    assert_eq!(sale["livr"]["save"]["date"], json!(["required", "date"]));
    // Every published schema compiles with the custom rules.
    for d in docs.as_array().unwrap() {
        engine::usecase::rules::validator(&d["livr"]["save"]).unwrap();
        engine::usecase::rules::validator(&d["livr"]["post"]).unwrap();
    }
    let catalogs = t.ok("meta.catalogTypes", json!({}));
    for c in catalogs.as_array().unwrap() {
        engine::usecase::rules::validator(&c["livr"]["item"]).unwrap();
        engine::usecase::rules::validator(&c["livr"]["group"]).unwrap();
    }
    let item = catalogs
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["code"] == "uc_item")
        .unwrap();
    assert_eq!(
        item["livr"]["item"]["data"]["nested_object"]["article"],
        json!(["trim", "required", "string"])
    );
    // The published rules accept what the server accepts.
    let rules = &sale["livr"]["post"];
    let v = engine::usecase::rules::validator(rules).unwrap();
    let org = t.org("ТОВ");
    let cp = t.counterparty("Бета");
    let doc = t.doc_json(
        "uc_sale",
        org,
        "2026-03-10",
        json!({"counterparty": cp, "amount": "10"}),
        json!({"lines": [{"qty": "1"}]}),
    );
    assert!(v.validate(&doc).is_ok(), "{:?}", v.validate(&doc));
    t.ok("doc.save", json!({"doc": doc, "post": true}));
    let schema = meta_schema::document_schema(t.app.document_meta("uc_sale").unwrap(), true);
    assert_eq!(&schema, rules);
}

#[test]
fn discovery_lists_use_cases_with_their_schemas() {
    use engine::platform::api::openrpc::livr_schema;
    let mut t = app();
    let d = t.ok("rpc.discover", json!({}));
    assert_eq!(d["openrpc"], "1.4.1");
    let methods = d["methods"].as_array().unwrap();
    let by_name = |name: &str| methods.iter().find(|m| m["name"] == name).unwrap().clone();
    let get = by_name("doc.get");
    assert_eq!(get["x-module"], "engine");
    assert_eq!(get["x-kind"], "QUERY");
    // A stored document verdict is read immediately; if one has to be computed, the server computes
    // it itself in the second phase.
    assert_eq!(get["x-speed"], "FAST_OR_COMPUTES");
    assert_eq!(livr_schema(&get), json!({"id": ["required", "uuid"]}));
    assert!(get["params"][0]["summary"].is_string(), "{get}");
    let save = by_name("doc.save");
    assert_eq!(save["x-kind"], "COMMAND");
    assert_eq!(livr_schema(&save)["post"], json!("boolean"));
    // Every method declares its access: `system.reset` needs the right over this database.
    assert_eq!(by_name("system.reset")["x-access"], "special:admin_bases");
    assert_eq!(by_name("meta.model")["x-access"], "anonymous");
    assert!(by_name("system.reset").get("x-permission").is_none());
    // Internal registry entries are hidden.
    assert!(
        methods
            .iter()
            .all(|m| !m["name"].as_str().unwrap().contains('#'))
    );
    // Every engine method is a use case with a schema.
    for m in methods.iter().filter(|m| m["x-module"] == "engine") {
        assert!(m["x-kind"].is_string(), "{m}");
        assert!(m.get("x-paramsFree").is_none(), "{m}");
        engine::usecase::rules::validator(&livr_schema(m)).unwrap();
    }
    let custom = &d["x-livr"]["customRules"];
    let rules: Vec<&str> = custom
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        rules,
        vec![
            "amount",
            "qty",
            "price",
            "rate",
            "number",
            "date",
            "period",
            "account",
            "analytic_type_code",
            "analytics",
            // An object field described by its declared type (`rpc_kit::OBJECT`).
            "object",
            "boolean",
            "uuid",
            "required_if",
            "when",
            "not_one_of",
            "digits",
            "max_decimals",
            "iso_date",
            "iso_datetime",
            "iban",
            "list_length",
            "unique"
        ]
    );
    // The LIVR 2.5 rules (built into the library) are marked, the rules of the model are not.
    let marked = |name: &str| {
        custom
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["name"] == name)
            .unwrap()
            .get("livr")
            .cloned()
    };
    assert_eq!(marked("uuid"), Some(json!("2.5")));
    assert_eq!(marked("when"), Some(json!("2.5")));
    assert_eq!(marked("amount"), None);
}

#[test]
fn reset_params_are_validated() {
    let mut t = app();
    let err = t.err("system.reset", json!({"seedDemo": "так", "year": "x"}));
    assert_eq!(err.code, 1001);
    assert_eq!(fields(&err), vec!["seedDemo", "year"]);
}
