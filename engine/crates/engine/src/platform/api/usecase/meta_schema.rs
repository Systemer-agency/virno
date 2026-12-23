//! LIVR rules generated from metadata ([`FieldMeta`]): the schemas of documents and catalog items
//! that `doc.save`, `doc.recalculate`, document commands and `catalog.save` validate with, and that
//! `meta.documentTypes` / `meta.catalogTypes` publish (`livr`) for client-side validation.
//!
//! The rules check the *format* of values exactly as the engine does (`validation.rs`): a value the
//! engine accepts passes (except for the field constraints below), so the server reports the same
//! errors with the same texts. Checks that need the database (that references exist, accounts of
//! the chart, the type's own business rules) stay in the engine.
//!
//! | `FieldMeta.kind` | rules |
//! |---|---|
//! | `STRING`, `TEXT` | `["trim", "string"]` |
//! | `INT` | `["trim", "integer"]` |
//! | `DECIMAL` | `["trim", "number"]` |
//! | `AMOUNT`, `QTY`, `PRICE`, `RATE` | `["trim", "amount"]` … |
//! | `DATE` / `PERIOD` | `["trim", "date"]` / `["trim", "period"]` |
//! | `BOOL` | `"boolean"` |
//! | `ENUM` | `["trim", {"one_of": [values]}]` (values from the metadata) |
//! | `REF` | `["trim", "uuid"]` |
//! | `ACCOUNT` | `["trim", "account"]` |
//!
//! `trim` comes first because the engine treats a blank string as an empty field; a `required`
//! field gets `"required"` right after it (the engine's «Не заповнено поле»).
//!
//! A string with the semantic `IBAN` gets the program's single IBAN policy
//! (`kernel::requisites::check_iban`, which the engine also checks): spaces removed and upper case,
//! the LIVR 2.5 rule `iban` (ISO 13616, MOD 97) and the length of a Ukrainian IBAN ([`UA_IBAN`]),
//! `["trim", "string", {"remove": " \u00a0"}, "to_uc", "iban", {"like": UA_IBAN}]`. The texts of
//! both errors name the value (`messages`).
//!
//! The constraints of the field ([`FieldMeta::constraints`], the single source of the limits)
//! follow the rule of the kind:
//!
//! | `constraints` | rule |
//! |---|---|
//! | `maxLength` | `{"max_length": n}` |
//! | `min` / `max` | `{"min_number": n}` / `{"max_number": n}` |
//! | `pattern` | `{"like": "…"}` |
//!
//! A string with the semantic `TIME` (a time of day «ГГ:ХВ») has the constraint `pattern`
//! [`TIME_PATTERN`](crate::meta::TIME_PATTERN) (`FieldMeta::derive_descriptive`):
//! `["trim", "string", {"like": TIME_PATTERN}]`. The LIVR 2.5 rule `iso_time` is not used, because
//! it also accepts seconds (`08:30:00`). The error text names the format (`messages`).
//!
//! The constraints are stricter than the engine's generic checks: the API rejects an over-long or
//! out-of-range value even where the engine alone would store it. When a module's own rule reports
//! the same field, its message wins (`usecase::document`, `merge`).

use serde_json::{Map, Value, json};

use crate::meta::{CatalogTypeMeta, DocumentTypeMeta, FieldKind, FieldMeta, FieldSemantic};

/// A Ukrainian IBAN has 29 characters, `UA` and 27 digits (постанова Правління НБУ від 28.12.2018
/// № 162 — unverified: check the details); an IBAN of another country is whatever the rule `iban`
/// accepts.
pub const UA_IBAN: &str = "^(?:UA[0-9]{27}|[A-TV-Z][A-Z].*|U[B-Z].*)$";

/// The rules of one field; `required` adds `"required"`.
pub fn field_rules(f: &FieldMeta, required: bool) -> Value {
    // The object of the parts or the old string: the parts are checked when the value is normalized
    // (engine::typed::composite).
    if f.kind == FieldKind::Composite {
        return Value::Array(if required {
            vec![json!("required")]
        } else {
            Vec::new()
        });
    }
    // «Адреса витрат»: the account and the block of analytics
    if f.kind == FieldKind::CostAddress {
        let mut rules = Vec::with_capacity(2);
        if required {
            rules.push(json!("required"));
        }
        rules.push(json!({"nested_object": {
            "account": ["trim", "account"],
            "analytics": ["analytics"],
        }}));
        return Value::Array(rules);
    }
    // «Розподілити рядок»: the kind of the shares and the parts; the parts themselves are checked
    // by the metadata of the target (`analytics::split::errors`)
    if f.kind == FieldKind::AnalyticsSplit {
        return json!([{"nested_object": {
            "share": ["required", {"one_of": crate::analytics::split::SplitShare::CODES}],
            "measure": ["trim", "string"],
            "parts": ["required", {"list_of": ["required", "any_object"]}],
        }}]);
    }
    let rule = match f.kind {
        FieldKind::String | FieldKind::Text => json!("string"),
        FieldKind::Int => json!("integer"),
        FieldKind::Decimal => json!("number"),
        FieldKind::Amount => json!("amount"),
        FieldKind::Qty => json!("qty"),
        FieldKind::Price => json!("price"),
        FieldKind::Rate => json!("rate"),
        FieldKind::Date => json!("date"),
        FieldKind::Period => json!("period"),
        FieldKind::Bool => json!("boolean"),
        FieldKind::Enum => match &f.enum_values {
            Some(values) if !values.is_empty() => {
                json!({"one_of": values.iter().map(|v| v.value.clone()).collect::<Vec<_>>()})
            }
            _ => json!("string"),
        },
        FieldKind::Ref => json!("uuid"),
        FieldKind::Account => json!("account"),
        FieldKind::Analytics => json!("analytics"),
        FieldKind::Composite | FieldKind::CostAddress | FieldKind::AnalyticsSplit => {
            unreachable!("returned above")
        }
    };
    let mut rules = Vec::with_capacity(3);
    if !matches!(f.kind, FieldKind::Bool | FieldKind::Analytics) {
        rules.push(json!("trim"));
    }
    if required {
        rules.push(json!("required"));
    }
    rules.push(rule);
    if f.kind == FieldKind::String && f.semantic == Some(FieldSemantic::Iban) {
        rules.extend([
            json!({"remove": " \u{a0}"}),
            json!("to_uc"),
            json!("iban"),
            json!({ "like": UA_IBAN }),
        ]);
    }
    rules.extend(constraint_rules(f));
    Value::Array(rules)
}

/// The LIVR rules for a field's constraints, in a fixed order: `max_length`, `min_number`,
/// `max_number`, `like`.
pub fn constraint_rules(f: &FieldMeta) -> Vec<Value> {
    let Some(c) = &f.constraints else {
        return Vec::new();
    };
    let mut rules = Vec::new();
    if let Some(n) = c.max_length {
        rules.push(json!({"max_length": n}));
    }
    if let Some(n) = c.min {
        rules.push(json!({"min_number": n}));
    }
    if let Some(n) = c.max {
        rules.push(json!({"max_number": n}));
    }
    if let Some(p) = &c.pattern {
        rules.push(json!({"like": p}));
    }
    rules
}

/// The object schema of a list of fields (`required`: the fields marked required are required).
pub fn object_schema(fields: &[FieldMeta], required: bool) -> Map<String, Value> {
    fields
        .iter()
        .map(|f| (f.name.clone(), field_rules(f, required && f.required)))
        .collect()
}

/// `{"nested_object": fields}`, or `"any_object"` when there are no fields.
pub fn nested_object_schema(fields: Map<String, Value>) -> Value {
    if fields.is_empty() {
        json!("any_object")
    } else {
        json!({ "nested_object": fields })
    }
}

/// The rules of a document's `header` and `tables` (`post`: with the required fields, as
/// checked when the document is posted).
pub fn document_fields(meta: &DocumentTypeMeta, post: bool) -> Map<String, Value> {
    let tables: Map<String, Value> = meta
        .tables
        .iter()
        .map(|t| {
            let rows = object_schema(&t.fields, post);
            let rules = if rows.is_empty() {
                json!({"list_of": "any_object"})
            } else {
                json!({ "list_of_objects": rows })
            };
            (t.name.clone(), rules)
        })
        .collect();
    let mut m = Map::new();
    m.insert(
        "header".into(),
        nested_object_schema(object_schema(&meta.fields, post)),
    );
    m.insert("tables".into(), nested_object_schema(tables));
    m
}

/// The fields of the document object besides `header` and `tables` (the `Document` structure of the
/// API).
pub fn document_envelope() -> Map<String, Value> {
    let v = json!({
        "id": "uuid",
        "type": ["required", "string"],
        "org": ["required", "uuid"],
        "number": "string",
        "date": ["required", "date"],
        "seq": "integer",
        "status": crate::usecase::one_of::<crate::document::DocStatus>(),
        "deletionMark": "boolean",
        "version": "integer",
        "basedOn": "uuid",
        "comment": "string",
        "header": "any_object",
        "tables": "any_object",
        "totals": "any_object",
    });
    match v {
        Value::Object(m) => m,
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Array(_) => {
            Map::new()
        }
    }
}

/// The schema of a whole document object of a type: the envelope plus the fields of the type.
pub fn document_schema(meta: &DocumentTypeMeta, post: bool) -> Value {
    let mut m = document_envelope();
    for (k, v) in document_fields(meta, post) {
        m.insert(k, v);
    }
    Value::Object(m)
}

/// `livr` of `meta.documentTypes`: the schema of the document object for saving (formats) and
/// for posting (formats and required fields).
pub fn document_rules(meta: &DocumentTypeMeta) -> Value {
    json!({"save": document_schema(meta, false), "post": document_schema(meta, true)})
}

/// A catalog item's fields outside `data` (`CatalogItemInput`).
pub fn catalog_envelope() -> Map<String, Value> {
    let v = json!({
        "id": "uuid",
        "code": ["trim", "string"],
        "name": ["trim", "string"],
        "parent": "uuid",
        "isGroup": "boolean",
        // The type of the item within a subtyped catalog (`analytic_object`); the other catalogs
        // refuse it (`catalog.save`, 1001).
        "subtype": ["trim", "string"],
        "data": "any_object",
        "version": "positive_integer",
    });
    match v {
        Value::Object(m) => m,
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Array(_) => {
            Map::new()
        }
    }
}

/// The rules of the `data` of a catalog item: its fields and its table parts (lists of rows,
/// `data.<table>[i].<field>`); `item`: the required fields are required.
pub fn catalog_data_fields(meta: &CatalogTypeMeta, item: bool) -> Map<String, Value> {
    let mut m = object_schema(&meta.fields, item);
    for t in &meta.tables {
        let rows = object_schema(&t.fields, item);
        if !rows.is_empty() {
            m.insert(t.name.clone(), json!({ "list_of_objects": rows }));
        }
    }
    m
}

/// The schema of a catalog item object. `item` means an element (not a group), whose required data
/// fields and name are required, unless the server composes the name on save
/// ([`CatalogTypeMeta::name_computed`], [`CatalogTypeMeta::name_optional`]).
pub fn catalog_item_schema(meta: &CatalogTypeMeta, item: bool) -> Value {
    let mut m = catalog_envelope();
    if item && !meta.name_computed && !meta.name_optional {
        m.insert("name".into(), json!(["trim", "required", "string"]));
    }
    m.insert(
        "data".into(),
        nested_object_schema(catalog_data_fields(meta, item)),
    );
    Value::Object(m)
}

/// `livr` of `meta.catalogTypes`: the schema of an item object for elements and for groups.
pub fn catalog_rules(meta: &CatalogTypeMeta) -> Value {
    json!({"item": catalog_item_schema(meta, true), "group": catalog_item_schema(meta, false)})
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::meta::TableMeta;

    fn doc_meta() -> DocumentTypeMeta {
        DocumentTypeMeta::new("t_doc", "Документ", "Документи", "Т-")
            .field(FieldMeta::reference("counterparty", "Контрагент", "counterparty").required())
            .field(FieldMeta::enumeration(
                "kind",
                "Вид",
                &[("a", "А"), ("b", "Б")],
            ))
            .field(FieldMeta::boolean("flag", "Прапорець"))
            .table(TableMeta::new(
                "goods",
                "Товари",
                vec![
                    FieldMeta::qty("qty", "Кількість").required(),
                    FieldMeta::price("price", "Ціна"),
                ],
            ))
    }

    #[test]
    fn rules_by_kind() {
        let meta = doc_meta();
        let save = document_schema(&meta, false);
        assert_eq!(
            save["header"]["nested_object"]["counterparty"],
            json!(["trim", "uuid"])
        );
        assert_eq!(
            save["header"]["nested_object"]["kind"],
            json!(["trim", {"one_of": ["a", "b"]}])
        );
        assert_eq!(save["header"]["nested_object"]["flag"], json!(["boolean"]));
        assert_eq!(
            save["tables"]["nested_object"]["goods"]["list_of_objects"]["qty"],
            json!(["trim", "qty"])
        );
        let post = document_schema(&meta, true);
        assert_eq!(
            post["tables"]["nested_object"]["goods"]["list_of_objects"]["qty"],
            json!(["trim", "required", "qty"])
        );
        // Every generated schema compiles with the custom rules.
        crate::usecase::rules::validator(&save).unwrap();
        crate::usecase::rules::validator(&post).unwrap();
        let empty = DocumentTypeMeta::new("e", "Е", "Е", "");
        assert_eq!(
            document_schema(&empty, false)["header"],
            json!("any_object")
        );
        crate::usecase::rules::validator(&document_schema(&empty, true)).unwrap();
    }

    #[test]
    fn constraints_follow_the_rule_of_the_kind() {
        let meta = DocumentTypeMeta::new("t", "Т", "Т", "")
            .field(
                FieldMeta::string("code", "Код")
                    .max_length(8)
                    .pattern(r"^\d{8}$"),
            )
            .table(TableMeta::new(
                "rows",
                "Рядки",
                vec![
                    FieldMeta::decimal("percent", "Відсоток")
                        .required()
                        .range(0, 100),
                ],
            ));
        let post = document_schema(&meta, true);
        assert_eq!(
            post["header"]["nested_object"]["code"],
            json!(["trim", "string", {"max_length": 8}, {"like": "^\\d{8}$"}])
        );
        assert_eq!(
            post["tables"]["nested_object"]["rows"]["list_of_objects"]["percent"],
            json!(["trim", "required", "number", {"min_number": 0}, {"max_number": 100}])
        );
        let v = crate::usecase::rules::validator(&post).unwrap();
        let base = json!({"type": "t", "org": "00000000-0000-8000-8000-000000000001", "date": "2026-01-01"});
        let mut good = base.clone();
        good["header"] = json!({"code": "12345678"});
        good["tables"] = json!({"rows": [{"percent": "100"}]});
        assert!(v.validate(&good).is_ok());
        let mut bad = base;
        bad["header"] = json!({"code": "1234567x"});
        bad["tables"] = json!({"rows": [{"percent": "-1"}]});
        let errors = serde_json::to_value(v.validate(&bad).unwrap_err()).unwrap();
        assert_eq!(errors["header"]["code"], "WRONG_FORMAT");
        assert_eq!(errors["tables"]["rows"][0]["percent"], "TOO_LOW");
    }

    /// A time of day «ГГ:ХВ»: the semantic `TIME` brings the pattern (as `App::build` derives it);
    /// the API accepts `00:00`–`23:59` and rejects anything else with the format message.
    #[test]
    fn a_time_of_day_has_the_pattern_of_its_semantic() {
        let mut time = FieldMeta::string("timeOut", "Час виїзду").semantic(FieldSemantic::Time);
        time.derive_descriptive(crate::meta::FieldPlace::DocumentHeader);
        assert_eq!(
            time.constraints.as_ref().and_then(|c| c.pattern.as_deref()),
            Some(crate::meta::TIME_PATTERN)
        );
        let meta = DocumentTypeMeta::new("t", "Т", "Т", "").field(time);
        let schema = document_schema(&meta, false);
        assert_eq!(
            schema["header"]["nested_object"]["timeOut"],
            json!(["trim", "string", {"like": crate::meta::TIME_PATTERN}])
        );
        let v = crate::usecase::rules::validator(&schema).unwrap();
        let doc = |t: &str| {
            json!({"type": "t", "org": "00000000-0000-8000-8000-000000000001",
                   "date": "2026-01-01", "header": {"timeOut": t}})
        };
        for good in ["00:00", "08:30", "19:59", "23:59", " 20:00 ", ""] {
            assert!(v.validate(&doc(good)).is_ok(), "{good:?}");
        }
        for bad in [
            "24:00",
            "8:30",
            "08:60",
            "08:30:00",
            "0830",
            "08.30",
            "１２:００",
        ] {
            let errors = v.validate(&doc(bad)).unwrap_err();
            let errors = super::super::messages::translate(&errors, &schema, &doc(bad), &|_, _| {
                super::super::messages::FieldLabel {
                    label: Some("Час виїзду".into()),
                    ..Default::default()
                }
            });
            assert_eq!(
                errors[0].message,
                format!(
                    "Поле «Час виїзду»: некоректний час «{bad}»: очікується ГГ:ХВ, наприклад 08:30"
                ),
                "{bad:?}"
            );
        }
    }

    #[test]
    fn catalog_tables_are_validated_row_by_row() {
        let meta = CatalogTypeMeta::of("c", "Е", "Е").table(TableMeta::new(
            "reliefs",
            "Пільги",
            vec![
                FieldMeta::decimal("percent", "Розмір пільги, %")
                    .required()
                    .range(0, 100),
            ],
        ));
        let item = catalog_item_schema(&meta, true);
        assert_eq!(
            item["data"]["nested_object"]["reliefs"]["list_of_objects"]["percent"],
            json!(["trim", "required", "number", {"min_number": 0}, {"max_number": 100}])
        );
        let group = catalog_item_schema(&meta, false);
        assert_eq!(
            group["data"]["nested_object"]["reliefs"]["list_of_objects"]["percent"],
            json!(["trim", "number", {"min_number": 0}, {"max_number": 100}])
        );
        crate::usecase::rules::validator(&item).unwrap();
    }

    #[test]
    fn catalog_items_require_the_name_and_required_data_of_elements() {
        let meta =
            CatalogTypeMeta::of("c", "Е", "Е").field(FieldMeta::string("inn", "ІПН").required());
        let item = catalog_item_schema(&meta, true);
        assert_eq!(item["name"], json!(["trim", "required", "string"]));
        assert_eq!(
            item["data"]["nested_object"]["inn"],
            json!(["trim", "required", "string"])
        );
        let group = catalog_item_schema(&meta, false);
        assert_eq!(
            group["data"]["nested_object"]["inn"],
            json!(["trim", "string"])
        );
        crate::usecase::rules::validator(&catalog_rules(&meta)["item"]).unwrap();
    }

    /// A name that the server composes on save is not required (`nameComputed`).
    #[test]
    fn a_computed_name_is_not_required() {
        let meta = CatalogTypeMeta::of("c", "Е", "Е")
            .name_computed("Складається з прізвища")
            .field(FieldMeta::string("lastName", "Прізвище").required());
        let item = catalog_item_schema(&meta, true);
        assert_eq!(item["name"], json!(["trim", "string"]));
        assert_eq!(
            item["data"]["nested_object"]["lastName"],
            json!(["trim", "required", "string"])
        );
    }

    #[test]
    fn an_optional_name_is_not_required() {
        let meta =
            CatalogTypeMeta::of("c", "Е", "Е").name_optional("Не заповнено — з номера й дати");
        assert_eq!(
            catalog_item_schema(&meta, true)["name"],
            json!(["trim", "string"])
        );
    }
}
