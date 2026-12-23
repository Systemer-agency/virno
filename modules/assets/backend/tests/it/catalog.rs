//! Catalog `fixed_asset` over RPC: metadata, defaults, validation, minimum tax terms.

use crate::common::*;
use engine::prelude::*;
use pretty_assertions::assert_eq;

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

#[test]
fn metadata_is_complete_and_ukrainian() {
    let mut t = app();
    let types = t.ok("meta.catalogTypes", json!({}));
    let fa = types
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["code"] == "fixed_asset")
        .unwrap();
    assert_eq!(fa["label"], "Необоротний актив");
    assert_eq!(fa["labelPlural"], "Необоротні активи");
    // The base card comes from the core (`engine::assets`); the module adds the depreciation.
    assert_eq!(fa["module"], "engine");
    assert_eq!(fa["orgScoped"], true);
    let field = |name: &str| {
        fa["fields"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["name"] == name)
            .unwrap_or_else(|| panic!("field {name}"))
            .clone()
    };
    assert_eq!(field("inventoryNumber")["label"], "Інвентарний номер");
    assert_eq!(field("inventoryNumber")["required"], true);
    assert_eq!(field("account")["kind"], "ACCOUNT");
    assert_eq!(field("account")["default"], "104");
    assert_eq!(field("depreciationAccount")["readOnly"], true);
    let method_field = field("method");
    let methods: Vec<&str> = method_field["enumValues"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v["label"].as_str().unwrap())
        .collect();
    assert_eq!(
        methods,
        vec![
            "Прямолінійний",
            "Зменшення залишкової вартості",
            "Прискореного зменшення залишкової вартості",
            "Кумулятивний",
            "Виробничий"
        ]
    );
    // ПКУ пп. 138.3.1 (Закон № 466-IX): the production method is a tax method too, from 23.05.2020.
    // This is a rule about the date, not about the list.
    let tax_methods = field("taxMethod")["enumValues"].as_array().unwrap().len();
    assert_eq!(tax_methods, 5, "the five methods of the national standards");
    let groups = field("taxGroup");
    assert_eq!(
        groups["label"],
        "Податкова група (пп. 138.3.3, п. 138.3.4 ПКУ)"
    );
    assert!(
        groups["enumValues"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v["value"] == "4" && v["label"] == "Група 4 — машини та обладнання")
    );
    // One cost address: the account and the parts (the item of expenses among them).
    let expense = field("expense");
    assert_eq!(expense["label"], "Рахунок витрат на амортизацію");
    assert!(
        expense.to_string().contains("\"expense_item\""),
        "{expense}"
    );
}

#[test]
fn defaults_are_filled_on_save() {
    let mut f = fx();
    let id = f.asset(
        "Сервер",
        json!({"taxUsefulLife": null, "usefulLife": 60, "residualValue": "500"}),
    );
    let item =
        f.t.ok("catalog.get", json!({"type": "fixed_asset", "id": id}));
    let data = &item["data"];
    assert_eq!(data["depreciationAccount"], "131");
    assert_eq!(data["depreciationAccount$"], "Знос основних засобів");
    assert_eq!(
        data["expense"]["analytics"]["expense_item"],
        json!(f.t.by_code("expense_item", "depreciation"))
    );
    assert_eq!(data["taxMethod"], "STRAIGHT_LINE");
    assert_eq!(data["taxUsefulLife"], 60);
    assert_eq!(data["taxResidualValue"], "500.00");
    assert_eq!(data["method$"], "Прямолінійний");
    assert_eq!(item["org"], json!(f.org));
    // МНМА: depreciation account 132, no tax useful life is filled
    let chair = f.asset(
        "Крісло",
        json!({"account": "112", "taxGroup": "11", "usefulLife": null, "taxUsefulLife": null}),
    );
    let item =
        f.t.ok("catalog.get", json!({"type": "fixed_asset", "id": chair}));
    assert_eq!(item["data"]["depreciationAccount"], "132");
    assert!(item["data"].get("taxUsefulLife").is_none());
    // Production method: the tax method is not copied.
    let press = f.asset(
        "Прес",
        json!({"method": "PRODUCTION", "expectedOutput": "1000", "taxMethod": "CUMULATIVE"}),
    );
    let item =
        f.t.ok("catalog.get", json!({"type": "fixed_asset", "id": press}));
    assert_eq!(item["data"]["taxMethod"], "CUMULATIVE");
}

/// The card extensions (`extensions/fixed_asset.rs`) write the stored JSON in the same form as the
/// card hook of earlier versions: a tax term that follows the accounting one keeps the form that
/// the accountant entered (`"60"` stays a string), the residual values are normalized, and a
/// history of the estimates sent with a new card is not kept, because the server keeps it
/// (`ExtRow::unset_rows`).
#[test]
fn the_card_keeps_the_stored_json_of_the_old_hook() {
    let mut f = fx();
    let id = f.asset(
        "Сервер",
        json!({"usefulLife": "60", "taxUsefulLife": null, "residualValue": "500",
               "estimateHistory": [{"validFrom": "2026-01-01", "usefulLife": 12}]}),
    );
    let item =
        f.t.ok("catalog.get", json!({"type": "fixed_asset", "id": id}));
    let data = &item["data"];
    assert_eq!(data["usefulLife"], "60");
    assert_eq!(data["taxUsefulLife"], "60");
    assert_eq!(data["residualValue"], "500.00");
    assert_eq!(data["taxResidualValue"], "500.00");
    assert!(data.get("estimateHistory").is_none(), "{data}");
}

#[test]
fn validation_messages() {
    let mut f = fx();
    // 101 (land) is an account of the module; 152 (capital investments) is not.
    let data = f.card_data(json!({"account": "152", "expense": {"account": "631"},
                                  "method": "CUMULATIVE", "usefulLife": 30, "taxGroup": "11"}));
    let err = f.t.err(
        "catalog.save",
        json!({"type": "fixed_asset", "item": {"name": "Земля", "data": data}}),
    );
    assert_eq!(err.code, 1001);
    assert_eq!(
        messages(&err),
        vec![
            ("data.account".into(), "Рахунок 152 не призначений для обліку необоротних активів. Допустимі рахунки: 102–109 (основні засоби), 111–117 (інші необоротні матеріальні активи, 112 — МНМА), 121–125, 127 (нематеріальні активи)".into()),
            ("data.expense.account".into(), "Рахунок витрат на амортизацію має бути одним із: 23, 91, 92, 93, 949".into()),
            ("data.usefulLife".into(), "Для методу «Кумулятивний» строк корисного використання має бути кратним 12 місяцям (повні роки)".into()),
            // The option of «Податкова група» follows the account: group 11 is not one of the
            // options for 152.
            ("data.taxGroup".into(), "Поле «Податкова група (пп. 138.3.3, п. 138.3.4 ПКУ)»: значення «Група 11 — малоцінні необоротні матеріальні активи» не підходить — Податкова група «Група 11 — малоцінні необоротні матеріальні активи» не відповідає рахунку обліку: вона для рахунків 102, 103, 104, 105, 106, 107, 108, 109, 112, 113, 114, 115, 116, 117 (пп. 138.3.3 ПКУ)".into()),
        ]
    );
    // Production method without expected output (the tax production method is allowed on the date
    // of the test app, after 23.05.2020).
    let data = f.card_data(json!({"method": "PRODUCTION"}));
    let err = f.t.err(
        "catalog.save",
        json!({"type": "fixed_asset", "item": {"name": "Прес", "data": data}}),
    );
    assert_eq!(
        messages(&err).into_iter().map(|m| m.0).collect::<Vec<_>>(),
        vec!["data.expectedOutput"]
    );
    // Group does not fit the account.
    let data = f.card_data(json!({"taxGroup": "NMA1"}));
    let err = f.t.err(
        "catalog.save",
        json!({"type": "fixed_asset", "item": {"name": "Верстат", "data": data}}),
    );
    assert_eq!(
        err.message,
        "Поле «Податкова група (пп. 138.3.3, п. 138.3.4 ПКУ)»: значення «НМА група 1 — права користування природними ресурсами» не підходить — Податкова група «НМА група 1 — права користування природними ресурсами» не відповідає рахунку обліку: вона для рахунків 121, 122, 123, 124, 125, 127 (п. 138.3.4 ПКУ)"
    );
    // Required fields of the metadata.
    let err = f.t.err(
        "catalog.save",
        json!({"type": "fixed_asset", "item": {"name": "Без даних", "data": {"org": f.org}}}),
    );
    let fields: Vec<String> = messages(&err).into_iter().map(|m| m.0).collect();
    assert!(
        fields.contains(&"data.inventoryNumber".to_string()),
        "{fields:?}"
    );
    assert!(fields.contains(&"data.taxGroup".to_string()), "{fields:?}");
}

#[test]
fn minimum_tax_useful_life_of_the_group() {
    let mut f = fx();
    // Group 4: not less than 5 years = 60 months.
    let data = f.card_data(json!({"taxUsefulLife": 36}));
    let err = f.t.err(
        "catalog.save",
        json!({"type": "fixed_asset", "item": {"name": "Верстат", "data": data}}),
    );
    assert_eq!(
        messages(&err),
        vec![(
            "data.taxUsefulLife".into(),
            "Мінімальний строк амортизації для групи «Група 4 — машини та обладнання» — 5 р. (60 міс.); податковий строк 36 міс. менший (пп. 138.3.3 ПКУ)".into()
        )]
    );
    // Group 4.1 (computers): 2 years, so 36 months are fine.
    f.asset("Ноутбук", json!({"taxGroup": "4.1", "taxUsefulLife": 36}));
    // The minimum is a norm of the legislation with a legal reference.
    let params = f.t.ok(
        "norms.versions.list",
        json!({"code": "assets.tax_min_term_4"}),
    );
    // The versions oldest first: 01.01.2011 (п. 145.1 ПКУ) and 01.01.2015 (пп. 138.3.3).
    let latest = params.as_array().and_then(|a| a.last()).unwrap();
    assert_eq!(latest["value"], "5");
    assert!(
        latest["legalRef"]
            .as_str()
            .is_some_and(|r| r.starts_with("ПКУ пп. 138.3.3")),
        "{}",
        latest["legalRef"]
    );
    assert_eq!(params[0]["validFrom"], "2011-01-01");
    assert_eq!(params[0]["value"], "5");
    // Changing the parameter changes the check.
    f.t.ok(
        "norms.versions.set",
        json!({"code": "assets.tax_min_term_4.1", "validFrom": "2026-01-01", "value": "4",
               "status": "ENACTED", "legalRef": "Тестова зміна"}),
    );
    let data = f.card_data(json!({"taxGroup": "4.1", "taxUsefulLife": 36}));
    let err = f.t.err(
        "catalog.save",
        json!({"type": "fixed_asset", "item": {"name": "Ноутбук 2", "data": data}}),
    );
    assert!(err.message.contains("— 4 р. (48 міс.)"), "{}", err.message);
}

#[test]
fn inventory_number_is_unique_within_the_organization() {
    let mut f = fx();
    f.asset("Сервер", json!({"inventoryNumber": "ОЗ-1"}));
    let data = f.card_data(json!({"inventoryNumber": "ОЗ-1"}));
    let err = f.t.err(
        "catalog.save",
        json!({"type": "fixed_asset", "item": {"name": "Інший", "data": data}}),
    );
    assert_eq!(err.message, "Інвентарний номер ОЗ-1 уже має «Сервер»");
    // Another organization may use the same number.
    let org2 = f.t.org("ТОВ «Друга»");
    let mut data = f.card_data(json!({"inventoryNumber": "ОЗ-1"}));
    data["org"] = json!(org2);
    f.t.catalog("fixed_asset", "Сервер другої", data);
}

#[test]
fn account_cannot_change_after_commissioning() {
    let mut f = fx();
    let asset = f.asset("Сервер", json!({}));
    // Before commissioning the account may change.
    let item =
        f.t.ok("catalog.get", json!({"type": "fixed_asset", "id": asset}));
    let mut data = item["data"].clone();
    data["account"] = json!("109");
    data["taxGroup"] = json!("9");
    data["taxUsefulLife"] = json!(144);
    let saved = f.t.ok(
        "catalog.save",
        json!({"type": "fixed_asset", "item": {"id": asset, "name": "Сервер", "data": data}}),
    );
    assert_eq!(saved["data"]["account"], "109");
    f.receive("2026-01-05", &[(asset, "30000", "20")]);
    f.commission("2026-01-10", &[asset]);
    let mut data = saved["data"].clone();
    data["account"] = json!("104");
    let err = f.t.err(
        "catalog.save",
        json!({"type": "fixed_asset", "item": {"id": asset, "name": "Сервер", "data": data}}),
    );
    assert_eq!(err.data["messages"][0]["field"], "data.account");
    // Other parameters may change (e.g. useful life).
    let mut data = saved["data"].clone();
    data["usefulLife"] = json!(48);
    f.t.ok(
        "catalog.save",
        json!({"type": "fixed_asset", "item": {"id": asset, "name": "Сервер", "data": data}}),
    );
}

#[test]
fn asset_of_another_organization_is_rejected_in_documents() {
    let mut f = fx();
    let org2 = f.t.org("ТОВ «Друга»");
    let mut data = f.card_data(json!({}));
    data["org"] = json!(org2);
    let foreign = f.t.catalog("fixed_asset", "Чужий", data);
    let doc = f.t.doc_json(
        "assets.receipt",
        f.org,
        "2026-01-12",
        json!({"counterparty": f.supplier, "contract": f.purchase}),
        json!({"assets": [{"asset": foreign, "amount": "30000", "vatRate": "20"}]}),
    );
    let err = f.t.err("doc.save", json!({"doc": doc, "post": true}));
    assert_eq!(err.data["messages"][0]["field"], "assets[0].asset");
    assert_eq!(
        err.message,
        "Необоротні активи, рядок 1: необоротний актив «Чужий» належить іншій організації"
    );
}
