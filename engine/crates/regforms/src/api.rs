//! Regulated reports in the OpenRPC document: every form the modules register becomes a component
//! `regform:<code>` (`api.schema {ref: "regform:J0200126"}`), which `api.search` finds as
//! `REGFORM`. The engine does not know this crate, so the composition root calls [`register_api`]
//! after the modules.
//!
//! A schema tells an agent what it needs to build the form: the extra `params` of the request (the
//! community of a local tax declaration…), the lines the module describes (`values`: the XSD tag
//! with its line and label, as `regforms.form.list` lists them) and, in `x-form`, the module, the
//! norm, the periods, the annexes and the methods to call.

use engine::app::CoreBuilder;
use engine::platform::api::openrpc::{RegformSchema, bodies};
use serde_json::{Map, Value, json};

use crate::document::FieldSpec;
use crate::package::FormPackage;
use crate::registry::RegForms;
use crate::schemas;

/// The lines a module describes, as the properties of `values`.
fn lines(specs: &[FieldSpec]) -> Map<String, Value> {
    specs
        .iter()
        .map(|f| {
            let mut place = f.place_text();
            let mut chars = place.chars();
            if let Some(first) = chars.next() {
                place = format!("{}{}", first.to_uppercase(), chars.as_str());
            }
            let label = format!("{place} — {}", f.label);
            (f.tag.clone(), json!({"title": label}))
        })
        .collect()
}

/// The values of one document of the package (the main form or an annex).
fn values(code: &str, specs: &[FieldSpec]) -> Value {
    let title = schemas::embedded(code)
        .map(|e| e.title.to_string())
        // saturate: a form without an embedded schema has no title (the list shows the code)
        .unwrap_or_default();
    json!({
        "type": "object",
        "title": format!("{code} {title}").trim().to_string(),
        "description": "Значення полів за тегами XSD",
        "properties": lines(specs),
        "additionalProperties": {"$ref": "#/components/schemas/RegformFieldValue"},
    })
}

/// The schema `regform:<code>` of a registered form.
pub fn schema(p: &FormPackage, module: &str) -> Value {
    let params: Map<String, Value> = p
        .params
        .iter()
        .map(|f| (f.name.clone(), bodies::field(f)))
        .collect();
    let required: Vec<&str> = p
        .params
        .iter()
        .filter(|f| f.required)
        .map(|f| f.name.as_str())
        .collect();
    let annexes: Map<String, Value> = p
        .annexes
        .iter()
        .map(|c| (c.clone(), values(c, p.specs(c))))
        .collect();
    json!({
        "type": "object",
        "title": format!("{} — {}", p.code, p.title),
        "description": format!(
            "Форма звітності «{}» ({}): значення — regforms.values.get {{form: \"{}\", org, period}}, перегляд XML і помилок — regforms.preview, подання — regforms.export; params — додаткові параметри запиту",
            p.title, p.norm, p.code
        ),
        "properties": {
            "params": {"type": "object", "properties": params, "required": required, "additionalProperties": true},
            "values": values(&p.code, p.specs(&p.code)),
            "annexes": {"type": "object", "properties": annexes},
        },
        "x-methods": ["regforms.values.get", "regforms.preview", "regforms.export", "regforms.submission.list"],
        "x-form": {
            "code": p.code,
            "module": module,
            "norm": p.norm,
            "periodKinds": p.period_kinds,
            "validFrom": p.valid_from,
            "validTo": p.valid_to,
            "perDocument": p.per_document,
            "annexes": p.annexes,
            "linked": p.linked,
        },
    })
}

/// Registers every form of the application being built in its [`engine::platform::api::openrpc::ApiCatalog`] (call after the
/// modules).
pub fn register_api(c: &mut CoreBuilder<'_>) {
    let forms: Vec<RegformSchema> = c
        .view()
        .contributions::<RegForms>()
        .iter()
        .map(|c| {
            let (f, module) = (c.item(), c.module().as_str());
            RegformSchema {
                code: f.package.code.clone(),
                title: f.package.title.clone(),
                module: module.to_string(),
                schema: schema(&f.package, module),
            }
        })
        .collect();
    // `shown` of a target `REGFORM` of the interface: the rule of `regforms.form.list`
    c.regform_filing(crate::usecases::form_list::filing);
    let catalog = c.api_catalog();
    for form in forms {
        catalog.regform(form);
    }
}

/// The JSON Schema of the `params` of `regforms.values.get`, `regforms.preview`, `regforms.export`:
/// the request params of the form, published per form as `regform:<code>`.
pub struct FormParams;

impl engine::usecase::SchemaByMetadata for FormParams {
    const WHY: &'static str =
        "параметри запиту своєї форми за її метаданими, схема тіла — regform:<код>";
}

impl schemars::JsonSchema for FormParams {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "RegformParams".into()
    }

    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({
            "type": "object",
            "title": "Параметри форми",
            "description": "Параметри запиту форми за її описом: api.schema {ref: \"regform:<form>\"}",
            (engine::platform::api::openrpc::extensions::Ext::BodyRef.key()): "regform:{form}",
        })
    }
}
