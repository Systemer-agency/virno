//! The typed outputs of the `vat.*` methods (`Command::result_schema`, `Query::result_schema`): on
//! a month with tax invoices, adjustments, incoming invoices, customs VAT and a filed return, the
//! real result of every method has exactly the keys its schema describes (every key of every object
//! is a property of its schema, and every required property is present), enumeration strings are
//! among the enumeration's values, and the schema names are those of the module (`Vat…`).

use engine::prelude::*;
use engine::usecase::{Command, Query};
use mod_vat::usecases::*;

/// The shared schemas of the OpenRPC document (`FieldWarning` for a result's notices, …), which a
/// result schema references without containing them.
fn shared() -> &'static Value {
    static SHARED: std::sync::OnceLock<Value> = std::sync::OnceLock::new();
    SHARED.get_or_init(
        || json!({"components": {"schemas": engine::platform::api::openrpc::components::shared()}}),
    )
}

/// The schema `s` with its `$ref` (`#/components/schemas/…` of `root`, else of the shared
/// schemas) followed.
fn resolve<'a>(root: &'a Value, s: &'a Value) -> &'a Value {
    match s.get("$ref").and_then(Value::as_str) {
        Some(r) => {
            let pointer = r.strip_prefix('#').expect("a local reference");
            let target = root
                .pointer(pointer)
                .or_else(|| shared().pointer(pointer))
                .unwrap_or_else(|| panic!("{r}"));
            resolve(root, target)
        }
        None => s,
    }
}

fn type_matches(ty: &str, v: &Value) -> bool {
    match ty {
        "null" => v.is_null(),
        "string" => v.is_string(),
        "boolean" => v.is_boolean(),
        "integer" => v.is_i64() || v.is_u64(),
        "number" => v.is_number(),
        "array" => v.is_array(),
        "object" => v.is_object(),
        _ => false,
    }
}

/// The differences of `v` from the schema `s` at `path`.
fn check(root: &Value, s: &Value, v: &Value, path: &str, out: &mut Vec<String>) {
    let s = resolve(root, s);
    if s == &Value::Bool(true) || s.as_object().is_some_and(|o| o.is_empty()) {
        return;
    }
    for key in ["anyOf", "oneOf"] {
        if let Some(alternatives) = s.get(key).and_then(Value::as_array) {
            let fits = alternatives.iter().any(|a| {
                let mut errors = Vec::new();
                check(root, a, v, path, &mut errors);
                errors.is_empty()
            });
            if !fits {
                out.push(format!("{path}: no alternative of {key} fits {v}"));
            }
            return;
        }
    }
    if let Some(all) = s.get("allOf").and_then(Value::as_array) {
        for a in all {
            check(root, a, v, path, out);
        }
    }
    match s.get("type") {
        Some(Value::String(ty)) if !type_matches(ty, v) => {
            out.push(format!("{path}: {v} is not {ty}"));
            return;
        }
        Some(Value::Array(types))
            if !types
                .iter()
                .any(|t| t.as_str().is_some_and(|t| type_matches(t, v))) =>
        {
            out.push(format!("{path}: {v} is none of {types:?}"));
            return;
        }
        _ => {}
    }
    if let (Some(values), Some(_)) = (s.get("enum").and_then(Value::as_array), v.as_str())
        && !values.contains(v)
    {
        out.push(format!("{path}: {v} is not one of {values:?}"));
    }
    match v {
        Value::Object(o) => {
            let properties = s.get("properties").and_then(Value::as_object);
            if let Some(required) = s.get("required").and_then(Value::as_array) {
                for r in required.iter().filter_map(Value::as_str) {
                    if !o.contains_key(r) {
                        out.push(format!("{path}: no required `{r}`"));
                    }
                }
            }
            for (k, value) in o {
                let child = format!("{path}/{k}");
                match properties.and_then(|p| p.get(k)) {
                    Some(ps) => check(root, ps, value, &child, out),
                    None => match s.get("additionalProperties") {
                        Some(Value::Bool(false)) | None if properties.is_some() => {
                            out.push(format!("{child}: not in the schema"))
                        }
                        Some(extra) => check(root, extra, value, &child, out),
                        None => {}
                    },
                }
            }
        }
        Value::Array(items) => {
            if let Some(item) = s.get("items") {
                for (i, value) in items.iter().enumerate() {
                    check(root, item, value, &format!("{path}/{i}"), out);
                }
            }
        }
        _ => {}
    }
}

#[track_caller]
fn assert_fits(method: &str, schema: Option<Value>, v: &Value) {
    let schema = schema.unwrap_or_else(|| panic!("{method}: a typed result"));
    let mut errors = Vec::new();
    check(&schema, &schema, v, "", &mut errors);
    assert!(errors.is_empty(), "{method}: {errors:#?}\n{v:#}");
}

/// The schema name of a result (for a list, of its items: the component they refer to).
fn title(schema: Option<Value>) -> String {
    let schema = schema.expect("a typed result");
    match schema["items"]["$ref"].as_str() {
        Some(r) => r.rsplit('/').next().unwrap_or_default().to_string(),
        None => schema["title"].as_str().unwrap_or_default().to_string(),
    }
}

#[test]
fn every_result_fits_its_schema() {
    let mut w = crate::golden_xml::october_world("2026-11-10");
    let org = w.org;

    let status = w.t.ok(
        "vat.erpnStatus.list",
        json!({"org": org, "period": "2026-10"}),
    );
    assert_eq!(status.as_array().unwrap().len(), 2, "{status:#}");
    assert_fits(
        "vat.erpnStatus.list",
        <ErpnStatusList as Query>::result_schema(),
        &status,
    );
    let deadlines = w.t.ok(
        "vat.deadline.list",
        json!({"org": org, "from": "2026-10-01", "to": "2026-10-31"}),
    );
    assert_fits(
        "vat.deadline.list",
        <DeadlineList as Query>::result_schema(),
        &deadlines,
    );
    let history =
        w.t.ok("vat.erpnReceipt.list", json!({"id": status[1]["docId"]}));
    assert_eq!(history.as_array().unwrap().len(), 2, "{history:#}");
    assert_fits(
        "vat.erpnReceipt.list",
        <ErpnReceiptList as Query>::result_schema(),
        &history,
    );
    let sea = w.t.ok(
        "vat.registrationLimit.get",
        json!({"org": org, "date": "2026-10-31"}),
    );
    assert_fits(
        "vat.registrationLimit.get",
        <RegistrationLimitGet as Query>::result_schema(),
        &sea,
    );

    // The data table and the settings of the return.
    let table = w.t.ok(
        "vat.dataTable.set",
        json!({"org": org, "codes": [{"kind": "UKTZED", "code": "1701"}, {"kind": "KVED", "code": "46.36"}]}),
    );
    assert_fits(
        "vat.dataTable.set",
        <DataTableSet as Command>::result_schema(),
        &table,
    );
    let table = w.t.ok("vat.dataTable.get", json!({"org": org}));
    assert_eq!(table["codes"].as_array().unwrap().len(), 2, "{table:#}");
    assert_fits(
        "vat.dataTable.get",
        <DataTableGet as Query>::result_schema(),
        &table,
    );
    let settings = w.t.ok(
        "vat.declarationSettings.set",
        json!({"org": org, "period": "2026-10", "taxDebt": "100", "seaAmount": "5000"}),
    );
    assert_fits(
        "vat.declarationSettings.set",
        <DeclarationSettingsSet as Command>::result_schema(),
        &settings,
    );
    let settings = w.t.ok(
        "vat.declarationSettings.get",
        json!({"org": org, "period": "2026-10"}),
    );
    assert_fits(
        "vat.declarationSettings.get",
        <DeclarationSettingsGet as Query>::result_schema(),
        &settings,
    );

    // The return before and after its filing, the filed revisions and the plan of a correction.
    let decl = w.t.ok(
        "vat.declaration.get",
        json!({"org": org, "period": "2026-10"}),
    );
    assert_fits(
        "vat.declaration.get",
        <DeclarationGet as Query>::result_schema(),
        &decl,
    );
    w.t.ok(
        "regforms.export",
        json!({"org": org, "form": "J0200126", "period": "2026-10"}),
    );
    let decl = w.t.ok(
        "vat.declaration.get",
        json!({"org": org, "period": "2026-10"}),
    );
    assert!(decl.get("filed").is_some(), "{decl:#}");
    assert_fits(
        "vat.declaration.get",
        <DeclarationGet as Query>::result_schema(),
        &decl,
    );
    let filed = w.t.ok("vat.filedDeclaration.list", json!({"org": org}));
    assert_eq!(filed.as_array().unwrap().len(), 1, "{filed:#}");
    assert_fits(
        "vat.filedDeclaration.list",
        <FiledDeclarationList as Query>::result_schema(),
        &filed,
    );
    let plan = w.t.ok(
        "vat.correctionPlan.get",
        json!({"org": org, "period": "2026-10", "date": "2026-11-10"}),
    );
    assert_fits(
        "vat.correctionPlan.get",
        <CorrectionPlanGet as Query>::result_schema(),
        &plan,
    );

    // A sale of November: the generated tax invoice (and its skip on the second run) and its
    // submission to ЄРПН.
    w.sell("2026-11-03", &[(w.sugar, "1", "100")]);
    let generated = w.t.ok(
        "vat.taxInvoice.generate",
        json!({"org": org, "period": "2026-11", "post": true}),
    );
    assert_eq!(
        generated["created"].as_array().unwrap().len(),
        1,
        "{generated:#}"
    );
    assert_fits(
        "vat.taxInvoice.generate",
        <TaxInvoiceGenerate as Command>::result_schema(),
        &generated,
    );
    let again = w.t.ok(
        "vat.taxInvoice.generate",
        json!({"org": org, "period": "2026-11"}),
    );
    assert_eq!(again["skipped"].as_array().unwrap().len(), 1, "{again:#}");
    assert_fits(
        "vat.taxInvoice.generate",
        <TaxInvoiceGenerate as Command>::result_schema(),
        &again,
    );
    let submitted = w.t.ok(
        "vat.erpn.submit",
        json!({"id": generated["created"][0]["id"], "date": "2026-11-04"}),
    );
    assert_fits(
        "vat.erpn.submit",
        <ErpnSubmit as Command>::result_schema(),
        &submitted,
    );
}

/// Schema names are the module's (`Vat…`), not the generic Rust type names, so they do not collide
/// in the OpenRPC document's `components.schemas`. The methods that return a document's ЄРПН state
/// share one schema.
#[test]
fn schema_names_are_prefixed() {
    let names = [
        title(<CorrectionPlanGet as Query>::result_schema()),
        title(<DataTableGet as Query>::result_schema()),
        title(<DataTableSet as Command>::result_schema()),
        title(<DeadlineList as Query>::result_schema()),
        title(<DeclarationGet as Query>::result_schema()),
        title(<ErpnRegisterByBuyer as Command>::result_schema()),
        title(<ErpnExplain as Command>::result_schema()),
        title(<ErpnReceiptList as Query>::result_schema()),
        title(<ErpnStatusList as Query>::result_schema()),
        title(<ErpnSubmit as Command>::result_schema()),
        title(<FiledDeclarationList as Query>::result_schema()),
        title(<TaxInvoiceGenerate as Command>::result_schema()),
        title(<DeclarationSettingsGet as Query>::result_schema()),
        title(<DeclarationSettingsSet as Command>::result_schema()),
        title(<RegistrationLimitGet as Query>::result_schema()),
    ];
    assert_eq!(
        names,
        [
            "VatCorrectionPlan",
            "VatDataTable",
            "VatDataTable",
            "VatErpnStatusLine",
            "VatDeclaration",
            "VatErpnSubmitResult",
            "VatErpnSubmitResult",
            "VatErpnReceipt",
            "VatErpnStatusLine",
            "VatErpnSubmitResult",
            "VatFiledReturn",
            "VatGenerateResult",
            "VatReturnSettings",
            "VatReturnSettings",
            "VatSeaBalance",
        ]
    );
}

/// The check is not vacuous: a key the schema does not name, a missing required key, a wrong
/// kind and a string outside an enumeration are found.
#[test]
fn the_check_finds_differences() {
    let schema = <ErpnReceiptList as Query>::result_schema().unwrap();
    let good = json!([{"date": "2026-10-06", "action": "SUBMIT", "status": "REGISTERED",
                       "statusLabel": "Зареєстровано", "reason": ""}]);
    let mut errors = Vec::new();
    check(&schema, &schema, &good, "", &mut errors);
    assert_eq!(errors, Vec::<String>::new());
    let bad = json!([{"date": "2026-10-06", "action": "SEND", "status": 1,
                      "statusLabel": "Зареєстровано", "extra": true}]);
    let mut errors = Vec::new();
    check(&schema, &schema, &bad, "", &mut errors);
    assert_eq!(
        errors.len(),
        4,
        "a missing `reason`, `extra`, the kind of `status`, `action` outside the enumeration: {errors:#?}"
    );
}
