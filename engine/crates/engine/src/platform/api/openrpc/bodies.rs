//! Bodies whose schema depends on the data: documents (`doc:<type>`), catalog items
//! (`catalog:<type>`) and report params (`report:<code>`) as JSON Schema built from the metadata
//! ([`FieldMeta`]). Each is a component of the OpenRPC document; `api.schema {ref}` returns one.
//!
//! A body describes what a client **sends** (`doc.save {doc}`): `header` and table rows keep
//! `additionalProperties: true` (the engine also stores fields that have no metadata). A field
//! required for posting (for a catalog item: for an item, not a group) says so itself with
//! `x-required: POST` / `ITEM` ([`Moment`]), and its condition is in `x-requiredWhen`, in the same
//! condition language as `x-readOnlyWhen` and `x-visibleWhen`. `api.schema {ref, purpose: "POST"}`
//! turns them into `required` ([`for_purpose`]).

use crate::platform::api::openrpc::extensions::{Ext, PutExt};
use serde_json::{Map, Value, json};

use super::livr::{component, finalize};
use crate::meta::{
    CatalogTypeMeta, DocumentTypeMeta, EnumSource, FieldKind, FieldMeta, FieldSemantic, RefKind,
    ReportMeta, TableMeta,
};

/// The method that lists the registers and their dimensions (`x-valuesFrom` of a register field).
const REGISTERS_METHOD: &str = "meta.registers";

/// When a body field marked required must be filled (`x-required`, `api.schema {purpose}`): a draft
/// document is saved without it, and so is a catalog group. It is a closed set: the codes of the
/// registry and the purposes that make fields `required` are these.
#[derive(Debug, Clone, Copy, PartialEq, Eq, crate::CodeEnum)]
pub enum Moment {
    /// Posting a document (`doc.post`): the fields of the header and the rows.
    #[value(code = "POST")]
    Post,
    /// Saving an item of a catalog, not a group (`catalog.save`): the fields of `data`.
    #[value(code = "ITEM")]
    Item,
}

impl Moment {
    /// What it means, in Ukrainian.
    pub const fn text(self) -> &'static str {
        match self {
            Moment::Post => "Для проведення документа: чернетку зберігають і без поля",
            Moment::Item => "Для елемента довідника: групу зберігають і без поля",
        }
    }

    /// The moment of an `api.schema` purpose (`SAVE` and `GROUP` have none).
    pub fn of_purpose(purpose: &str) -> Option<Moment> {
        Moment::parse(purpose)
    }
}

/// What a body is requested for (`api.schema {purpose}`): saving a draft or a group requires no
/// field; posting a document or saving an item requires the fields of its [`Moment`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, crate::CodeEnum)]
pub enum Purpose {
    /// Saving a draft of a document.
    #[value(code = "SAVE")]
    Save,
    #[value(code = Moment::Post.code())]
    Post,
    #[value(code = Moment::Item.code())]
    Item,
    /// Saving a group of a catalog.
    #[value(code = "GROUP")]
    Group,
}

/// The JSON Schema of the value of one field.
pub fn field(f: &FieldMeta) -> Value {
    let mut m = Map::new();
    let mut value = Map::new();
    match f.kind {
        FieldKind::String => {
            value.insert("type".into(), json!("string"));
        }
        FieldKind::Text => {
            value.insert("type".into(), json!("string"));
            m.put(Ext::Multiline, json!(true));
        }
        FieldKind::Int => {
            value.insert("type".into(), json!("integer"));
        }
        FieldKind::Bool => {
            value.insert("type".into(), json!("boolean"));
        }
        // An object of parts, or the field's old plain-string value (engine::typed::composite).
        FieldKind::Composite => {
            value.insert("type".into(), json!(["object", "string"]));
        }
        // {"<код виду>": "<id>"}
        FieldKind::Analytics => value = as_map(component("Analytics")),
        // {"account": "92", "analytics": {…}}
        FieldKind::CostAddress => {
            value.insert("type".into(), json!("object"));
            value.insert(
                "properties".into(),
                json!({
                    "account": {"type": "string"},
                    "analytics": component("Analytics"),
                }),
            );
        }
        // {"share": "WEIGHT", "measure": "…", "parts": [{"<ціль>": …, "value": "1"}]}
        FieldKind::AnalyticsSplit => {
            value.insert("type".into(), json!("object"));
            value.insert(
                "properties".into(),
                json!({
                    "share": {"enum": crate::analytics::split::SplitShare::CODES},
                    "measure": {"type": "string"},
                    "parts": {"type": "array", "maxItems": crate::analytics::split::MAX_PARTS, "items": {"type": "object"}},
                }),
            );
        }
        FieldKind::Decimal => value = as_map(component("Decimal")),
        FieldKind::Amount => value = as_map(component("Amount")),
        FieldKind::Qty => value = as_map(component("Qty")),
        FieldKind::Price => value = as_map(component("Price")),
        FieldKind::Rate => value = as_map(component("Rate")),
        FieldKind::Date => value = as_map(component("Date")),
        FieldKind::Period => value = as_map(component("Period")),
        FieldKind::Account => value = as_map(component("Account")),
        FieldKind::Ref => {
            value = as_map(component("Id"));
            m.put(Ext::Ref, reference(f));
            // The document's party: its role and side, and whether it is the deal party or an
            // additional one.
            if let Some(p) = &f.party
                && let Ok(v) = serde_json::to_value(p)
            {
                m.put(Ext::Party, v);
            }
        }
        FieldKind::Enum => {
            value.insert("type".into(), json!("string"));
            if let Some(values) = f.enum_values.as_ref().filter(|v| !v.is_empty()) {
                value.insert(
                    "enum".into(),
                    values.iter().map(|v| json!(v.value)).collect(),
                );
                let labels: Map<String, Value> = values
                    .iter()
                    .map(|v| (v.value.clone(), json!(v.label)))
                    .collect();
                m.put(Ext::EnumLabels, Value::Object(labels));
            }
            // The values come from the model: its method and, for a dimension, the field of its
            // register (`x-valuesFrom`, the only key that means «the values come from elsewhere»).
            match f.enum_source {
                Some(EnumSource::Registers) => {
                    m.put(Ext::ValuesFrom, json!({"method": REGISTERS_METHOD}));
                }
                Some(EnumSource::RegisterDims) => {
                    let mut from = json!({"method": REGISTERS_METHOD});
                    if let Some(register) = &f.dim_of {
                        from["dependsOn"] = json!(register);
                    }
                    m.put(Ext::ValuesFrom, from);
                }
                None => {}
            }
        }
    }
    if let Some(c) = &f.constraints {
        if let Some(n) = c.max_length {
            value.insert("maxLength".into(), json!(n));
        }
        if let Some(p) = &c.pattern {
            value.insert("pattern".into(), json!(p));
        }
        let integer = f.kind == FieldKind::Int;
        for (key, ext, bound) in [
            ("minimum", Ext::Minimum, c.min),
            ("maximum", Ext::Maximum, c.max),
        ] {
            if let Some(n) = bound {
                // JSON Schema cannot express a bound on a decimal string
                let key = if integer { key } else { ext.key() };
                value.insert(key.to_string(), json!(n));
            }
        }
        // The maximum is a program setting (given by its code), so its value depends on the
        // database.
        if let Some(code) = &c.max_setting {
            value.put(Ext::MaximumSetting, json!(code));
        }
    }
    let value = if f.multiple {
        let mut list = Map::new();
        list.insert("type".into(), json!("array"));
        list.insert("items".into(), Value::Object(finalize(value)));
        list
    } else {
        value
    };
    for (k, v) in nullable(value) {
        m.insert(k, v);
    }
    m.insert("title".into(), json!(f.label));
    if let Some(h) = f.hint.as_ref().filter(|h| !h.is_empty()) {
        m.insert("description".into(), json!(h));
    }
    if let Some(d) = f.default.as_ref().filter(|d| !d.is_null()) {
        m.insert("default".into(), d.clone());
    }
    if f.read_only || f.computed {
        m.insert("readOnly".into(), json!(true));
    }
    if f.computed {
        m.put(Ext::Computed, json!(true));
    }
    if f.hidden || f.service {
        m.put(Ext::Hidden, json!(true));
    }
    match f.semantic {
        Some(FieldSemantic::Email) => {
            m.insert("format".into(), json!("email"));
        }
        Some(FieldSemantic::Url) => {
            m.insert("format".into(), json!("uri"));
        }
        Some(s) => {
            m.put(Ext::Semantic, json!(s));
        }
        None => {}
    }
    for (key, cond) in [
        (
            Ext::RequiredWhen.key(),
            f.required_when.as_ref().map(serde_json::to_value),
        ),
        (
            Ext::ReadOnlyWhen.key(),
            f.read_only_when.as_ref().map(serde_json::to_value),
        ),
        (
            Ext::VisibleWhen.key(),
            f.visible_when.as_ref().map(serde_json::to_value),
        ),
    ] {
        if let Some(Ok(v)) = cond {
            m.insert(key.into(), v);
        }
    }
    if f.choice.iter().any(|c| !c.implicit) {
        m.put(Ext::Choice, json!(true));
    }
    Value::Object(finalize(m))
}

/// `null` means an empty field, as in LIVR (`doc.new` drafts contain it): a typed value gets
/// `"null"` among its types (and enum values), and a reference is wrapped in `anyOf` with `null`.
fn nullable(mut value: Map<String, Value>) -> Map<String, Value> {
    if let Some(Value::String(t)) = value.get("type").cloned()
        && !value.contains_key("$ref")
    {
        value.insert("type".into(), json!([t, "null"]));
        if let Some(Value::Array(values)) = value.get_mut("enum") {
            values.push(Value::Null);
        }
        return value;
    }
    let mut m = Map::new();
    m.insert(
        "anyOf".into(),
        json!([Value::Object(finalize(value)), {"type": "null"}]),
    );
    m
}

fn as_map(v: Value) -> Map<String, Value> {
    match v {
        Value::Object(m) => m,
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Array(_) => {
            Map::new()
        }
    }
}

/// `x-ref` of a reference field: what it points to and where to find candidates.
fn reference(f: &FieldMeta) -> Value {
    if let Some(of) = &f.subconto_of {
        return json!({"subcontoOf": {"accountField": of.account_field, "index": of.index}});
    }
    if let Some(of) = &f.ref_type_of {
        return json!({"typeFrom": of});
    }
    match (f.ref_kind, &f.ref_type) {
        (Some(RefKind::Document), Some(t)) if t == "document" => json!({"kind": "DOCUMENT"}),
        (Some(RefKind::Document), Some(t)) => json!({"kind": "DOCUMENT", "types": [t]}),
        (_, Some(t)) => json!({"kind": "CATALOG", "type": t}),
        _ => json!({"kind": "CATALOG"}),
    }
}

/// Who requires the fields of an object marked required.
#[derive(Debug, Clone, Copy)]
enum Required {
    /// JSON Schema `required`: the params of a report.
    Always,
    /// `x-required: <moment>` on each such field: a body of a document or a catalog item.
    At(Moment),
}

/// An object schema for a list of fields, including which of them are required.
fn fields_object(fields: &[FieldMeta], required_by: Required) -> Map<String, Value> {
    let mut props = Map::new();
    let mut required = Vec::new();
    for f in fields {
        let mut schema = field(f);
        if f.required {
            match required_by {
                Required::Always => required.push(json!(f.name)),
                Required::At(moment) => {
                    if let Value::Object(m) = &mut schema {
                        m.put(Ext::Required, json!(moment.code()));
                    }
                }
            }
        }
        props.insert(f.name.clone(), schema);
    }
    let mut m = Map::new();
    m.insert("type".into(), json!("object"));
    m.insert("properties".into(), Value::Object(props));
    if !required.is_empty() {
        m.insert("required".into(), Value::Array(required));
    }
    m
}

fn table(t: &TableMeta) -> Value {
    let mut item = fields_object(&t.fields, Required::At(Moment::Post));
    item.insert("additionalProperties".into(), json!(true));
    json!({"type": "array", "title": t.label, "items": Value::Object(item)})
}

/// `doc:<type>`: the body of a document of this type, as `doc.save {doc}` takes it.
pub fn document(meta: &DocumentTypeMeta) -> Value {
    let mut header = fields_object(&meta.fields, Required::At(Moment::Post));
    header.insert("title".into(), json!("Шапка"));
    header.insert("additionalProperties".into(), json!(true));
    let tables: Map<String, Value> = meta
        .tables
        .iter()
        .map(|t| (t.name.clone(), table(t)))
        .collect();
    let mut m = Map::new();
    m.insert("type".into(), json!("object"));
    m.insert("title".into(), json!(meta.label));
    m.insert(
        "description".into(),
        json!(format!(
            "Тіло документа «{}» для doc.save і doc.recalculate {{doc}}; обов'язкові для проведення поля — x-required: POST (api.schema з purpose: POST робить їх required)",
            meta.label
        )),
    );
    m.insert("required".into(), json!(["type", "org", "date"]));
    m.insert(
        "properties".into(),
        json!({
            "type": {"const": meta.code},
            "id": {"anyOf": [component("Id"), {"type": "null"}]},
            "org": component("Id"),
            "number": {"type": "string", "title": crate::meta::NUMBER_LABEL, "description": "Порожній — сервер призначить номер з префіксом"},
            "date": component("Date"),
            "comment": {"type": ["string", "null"], "title": "Коментар"},
            "basedOn": {"anyOf": [component("Id"), {"type": "null"}]},
            "version": {"type": ["integer", "null"], "description": "Версія з останнього doc.get (для зміни записаного документа)"},
            "header": Value::Object(header),
            "tables": {"type": "object", "title": "Табличні частини", "properties": Value::Object(tables)},
        }),
    );
    m.put(Ext::Module, json!(meta.module));
    m.put(Ext::Postable, json!(meta.postable));
    if !meta.based_on.is_empty() {
        m.put(Ext::BasedOn, json!(meta.based_on));
    }
    if !meta.commands.is_empty() {
        let commands: Vec<Value> = meta
            .commands
            .iter()
            .map(|c| json!({"method": c.method, "label": c.label}))
            .collect();
        m.put(Ext::Commands, Value::Array(commands));
    }
    if !meta.print_forms.is_empty() {
        let forms: Vec<Value> = meta.print_forms.iter().map(|p| json!(p.code)).collect();
        m.put(Ext::PrintForms, Value::Array(forms));
    }
    Value::Object(m)
}

/// `catalog:<type>`: a catalog item, as `catalog.save {type, item}` takes it.
pub fn catalog(meta: &CatalogTypeMeta) -> Value {
    let mut data = fields_object(&meta.fields, Required::At(Moment::Item));
    if let Some(Value::Object(props)) = data.get_mut("properties") {
        for t in &meta.tables {
            props.insert(t.name.clone(), table(t));
        }
    }
    data.insert("title".into(), json!("Поля довідника"));
    data.insert("additionalProperties".into(), json!(true));
    let mut m = Map::new();
    m.insert("type".into(), json!("object"));
    m.insert("title".into(), json!(meta.label));
    m.insert(
        "description".into(),
        json!(format!(
            "Елемент довідника «{}» для catalog.save {{type: \"{}\", item}}; обов'язкові для елемента (не групи) поля data — x-required: ITEM (api.schema з purpose: ITEM робить їх required)",
            meta.label, meta.code
        )),
    );
    m.insert(
        "properties".into(),
        json!({
            "id": {"anyOf": [component("Id"), {"type": "null"}]},
            "code": {"type": ["string", "null"], "title": "Код"},
            "name": {"type": "string", "title": "Найменування"},
            "parent": {"anyOf": [component("Id"), {"type": "null"}]},
            "isGroup": {"type": "boolean", "title": "Група"},
            "version": {"type": ["integer", "null"], "minimum": 1},
            "data": Value::Object(data),
        }),
    );
    m.put(Ext::Module, json!(meta.module));
    m.put(Ext::Hierarchical, json!(meta.hierarchical));
    m.put(Ext::OrgScoped, json!(meta.org_scoped));
    Value::Object(m)
}

/// `report:<code>`: the params of a report for `report.run {code, params}`.
pub fn report(meta: &ReportMeta) -> Value {
    let mut m = fields_object(&meta.params, Required::Always);
    m.insert("title".into(), json!(meta.label));
    m.insert(
        "description".into(),
        json!(format!(
            "Параметри звіту «{}» для report.run {{code: \"{}\", params}}",
            meta.label, meta.code
        )),
    );
    m.insert("additionalProperties".into(), json!(true));
    m.put(Ext::Module, json!(meta.module));
    Value::Object(m)
}

/// A movement of an accumulation register (`register:<code>`, `api.schema`): its dimensions and
/// resources as `doc.movements.get` returns them in `registers[].rows`, and what the register
/// controls (`x-register`).
pub fn register(def: &crate::platform::ledger::registers::RegisterDef, module: &str) -> Value {
    use crate::platform::ledger::registers::{DimFormat, RegisterKind, ResourceKind};
    let mut props = Map::new();
    for d in &def.dims {
        let mut p = match (&d.ref_type, &d.values, d.format) {
            (Some(t), _, _) => {
                as_map(json!({"$ref": "#/components/schemas/Id", (Ext::Ref.key()): {"type": t}}))
            }
            (None, Some(values), _) => as_map(json!({
                "type": "string",
                "enum": values.iter().map(|v| &v.value).collect::<Vec<_>>(),
                (Ext::EnumLabels.key()): values.iter().map(|v| (v.value.clone(), json!(v.label))).collect::<Map<_, _>>(),
            })),
            (None, None, Some(DimFormat::Account)) => as_map(component("Account")),
            (None, None, Some(DimFormat::Month)) => as_map(component("Period")),
            (None, None, Some(DimFormat::Date)) => as_map(component("Date")),
            (None, None, Some(DimFormat::Currency)) => as_map(
                json!({"type": "string", "pattern": "^[A-Z]{3}$", (Ext::Semantic.key()): "CURRENCY"}),
            ),
            _ => as_map(json!({"type": "string"})),
        };
        p.insert("title".into(), json!(d.label));
        p.put(Ext::Dimension, json!(true));
        props.insert(d.name.clone(), Value::Object(p));
    }
    for r in &def.resources {
        let mut p = match r.kind {
            ResourceKind::Amount => as_map(component("Amount")),
            ResourceKind::Qty => as_map(component("Qty")),
            ResourceKind::Int => as_map(json!({"type": "integer"})),
        };
        p.insert("title".into(), json!(r.label));
        p.put(Ext::Resource, json!(true));
        if r.basis_points {
            p.put(Ext::BasisPoints, json!(true));
        }
        if let Some(c) = &r.currency_of {
            p.put(Ext::CurrencyOf, json!(c));
        }
        props.insert(r.name.clone(), Value::Object(p));
    }
    let kind = match def.kind {
        RegisterKind::Balance => "BALANCE",
        RegisterKind::Turnover => "TURNOVER",
    };
    let mut x = json!({"kind": kind, "controlNegative": def.control_negative});
    if def.control_negative {
        x["controlDims"] = json!(def.control_dims);
        x["controlResources"] = json!(def.control_resources);
        if let Some(flag) = &def.negative_policy_flag {
            x["negativePolicyFlag"] = json!(flag);
        }
    }
    json!({
        "type": "object",
        "title": def.label,
        "description": format!(
            "Рух регістра «{}» ({}): виміри — x-dimension, ресурси — x-resource; рухи документа — doc.movements.get, залишки й обороти — звіти модуля",
            def.label,
            if kind == "BALANCE" { "залишки" } else { "обороти" }
        ),
        "properties": props,
        (Ext::Register.key()): x,
        (Ext::Module.key()): module,
    })
}

/// A body for a purpose of `api.schema`: `POST` (a document to post) and `ITEM` (a catalog item,
/// not a group) make the fields of `x-required` of that moment `required` of their object.
pub fn for_purpose(mut body: Value, purpose: &str) -> Value {
    if let Some(moment) = Moment::of_purpose(purpose) {
        promote(&mut body, moment);
    }
    body
}

fn promote(v: &mut Value, moment: Moment) {
    match v {
        Value::Object(m) => {
            let mut names = Vec::new();
            if let Some(Value::Object(props)) = m.get_mut("properties") {
                for (name, f) in props.iter_mut() {
                    if let Value::Object(f) = f
                        && f.get(Ext::Required.key()).and_then(Value::as_str) == Some(moment.code())
                    {
                        f.remove(Ext::Required.key());
                        names.push(json!(name));
                    }
                }
            }
            if !names.is_empty()
                && let Value::Array(required) = m
                    .entry("required")
                    .or_insert_with(|| Value::Array(Vec::new()))
            {
                required.extend(names);
            }
            for child in m.values_mut() {
                promote(child, moment);
            }
        }
        Value::Array(items) => {
            for i in items {
                promote(i, moment);
            }
        }
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::meta::{Condition, TableMeta};

    #[test]
    fn fields_map_by_kind() {
        let f = FieldMeta::reference("counterparty", "Контрагент", "counterparty").required();
        assert_eq!(
            field(&f),
            json!({"x-ref": {"kind": "CATALOG", "type": "counterparty"},
                   "anyOf": [{"$ref": "#/components/schemas/Id"}, {"type": "null"}], "title": "Контрагент"})
        );
        let mut e = FieldMeta::enumeration("vatMode", "ПДВ", &[("INCLUDED", "Ціни включають ПДВ")]);
        e.default = Some(json!("INCLUDED"));
        let s = field(&e);
        assert_eq!(s["enum"], json!(["INCLUDED", null]));
        assert_eq!(s["x-enumLabels"]["INCLUDED"], "Ціни включають ПДВ");
        assert_eq!(s["default"], "INCLUDED");
        let doc = DocumentTypeMeta::new("t_doc", "Документ", "Документи", "Т-")
            .field(f)
            .table(TableMeta::new(
                "goods",
                "Товари",
                vec![FieldMeta::new("qty", "Кількість", FieldKind::Qty).required()],
            ));
        let body = document(&doc);
        assert_eq!(body["properties"]["type"]["const"], "t_doc");
        assert_eq!(
            body["properties"]["header"]["properties"]["counterparty"]["x-required"],
            "POST"
        );
        assert!(body["properties"]["header"].get("required").is_none());
        let post = for_purpose(body, "POST");
        assert_eq!(
            post["properties"]["header"]["required"],
            json!(["counterparty"])
        );
        assert_eq!(
            post["properties"]["tables"]["properties"]["goods"]["items"]["required"],
            json!(["qty"])
        );
        assert!(
            post["properties"]["header"]["properties"]["counterparty"]
                .get("x-required")
                .is_none()
        );
    }

    #[test]
    fn the_conditions_speak_one_language_and_the_values_come_from_a_method() {
        let mut f = FieldMeta::string("note", "Примітка")
            .required_when(Condition::field_in("method", &["BANK"]));
        f.visible_when = Some(Condition::field_in("kind", &["A"]));
        let s = field(&f);
        assert_eq!(s["x-visibleWhen"], json!({"field": "kind", "in": ["A"]}));
        assert_eq!(
            s["x-requiredWhen"],
            json!({"field": "method", "in": ["BANK"]})
        );
        let dim = field(&FieldMeta::register_dim("dim", "Вимір", "register"));
        assert_eq!(
            dim["x-valuesFrom"],
            json!({"method": "meta.registers", "dependsOn": "register"})
        );
        let reg = field(&FieldMeta::register("register", "Регістр"));
        assert_eq!(reg["x-valuesFrom"], json!({"method": "meta.registers"}));
        let item = catalog(
            &CatalogTypeMeta::of("c", "Довідник", "Довідники")
                .field(FieldMeta::string("edrpou", "ЄДРПОУ").required()),
        );
        let data = &item["properties"]["data"];
        assert_eq!(data["properties"]["edrpou"]["x-required"], "ITEM");
        // A purpose that belongs to another moment changes nothing.
        assert_eq!(for_purpose(item.clone(), "POST"), item);
        let saved = for_purpose(item, "ITEM");
        assert_eq!(saved["properties"]["data"]["required"], json!(["edrpou"]));
    }
}
