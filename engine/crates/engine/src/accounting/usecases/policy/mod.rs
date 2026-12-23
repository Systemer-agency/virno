//! `policy.*`: an organization's accounting policy by date (the typed view of the accounting core,
//! [`crate::accounting::policy`]).

mod get;
mod set;

pub use get::{PolicyGet, PolicyGetInput};
pub use set::{PolicySet, PolicySetInput};

use chrono::NaiveDate;
use schemars::JsonSchema;
use serde::Serialize;

use serde_json::{Map, Value, json};

use crate::accounting::policy::{AccountingPolicy, PolicyReadExt};
use crate::app::{App, CoreBuilder};
use crate::error::Result;
use crate::platform::api::openrpc::{ApiCatalog, bodies};
use kernel::Id;

/// What `policy.get` / `policy.set` add to the policy.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PolicyRecord {
    /// The date of the record in force; `None` means there is no record and the defaults apply.
    pub valid_from: Option<NaiveDate>,
    pub org: Id,
    /// Warnings of `policy.set` (the policy is saved).
    #[serde(skip_serializing_if = "crate::notice::Notices::is_empty")]
    pub warnings: crate::notice::Notices,
}

/// The policy of an organization on a date (`schema:Policy`) with [`PolicyRecord`].
#[derive(Debug, Clone, Serialize)]
pub struct PolicyOutput {
    #[serde(flatten)]
    pub policy: AccountingPolicy,
    #[serde(flatten)]
    pub record: PolicyRecord,
}

impl PolicyOutput {
    /// The schema of the result: the policy and the record.
    pub fn schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<
            crate::usecase::refs::AllOf<crate::usecase::refs::Policy, PolicyRecord>,
        >()
    }
}

/// The policy on a date with `validFrom` (the date of the record in force) and `org`.
pub(crate) fn policy_json(
    ctx: &dyn crate::InteractiveReads,
    org: &Id,
    date: NaiveDate,
) -> Result<PolicyOutput> {
    ctx.catalog_item_of("organization", org)?;
    let rec = ctx.slice_last(
        crate::platform::ledger::info::ACCOUNTING_POLICY,
        Some(org),
        date,
        &[],
    )?;
    let mut policy = ctx.policy(org, date)?;
    // A value removed from an option reads as the legal code that replaces it, as every reader of
    // the section reads it (`PolicySection::RETIRED`). The form shows what the program applies, and
    // saving it writes that legal code, with the change recorded in the change log.
    policy.retire(ctx.app());
    Ok(PolicyOutput {
        policy,
        record: PolicyRecord {
            valid_from: rec.map(|r| r.period),
            org: *org,
            warnings: crate::notice::Notices::default(),
        },
    })
}

pub(crate) fn register(app: &mut CoreBuilder<'_>) {
    app.usecase(PolicyGet).usecase(PolicySet);
    ApiCatalog::of(app.app()).schema("Policy", policy_schema);
}

/// `Policy`: an organization's accounting policy (`policy.get` / `policy.set {policy}`,
/// `org.create {draft: {policy}}`). It holds the core settings (from the type of the policy, with
/// its definitions), a section per module with its options (`meta.policyOptions`:
/// `policy.<module>.<field>`) and the declared keys that are not fields of the form
/// ([`crate::app::Policy::key`]). No other key is allowed: `policy.set` rejects it (1001).
pub(crate) fn policy_schema(app: &App) -> Value {
    let mut m = match crate::usecase::result_schema_of::<AccountingPolicy>() {
        Some(Value::Object(m)) => m,
        _ => Map::new(),
    };
    label_core_options(app, &mut m);
    m.insert("title".into(), json!("Облікова політика"));
    m.insert(
        "description".into(),
        json!("Облікова політика організації з дати: налаштування ядра і розділи модулів (policy.<модуль>.<поле>, meta.policyOptions); policy.get дає чинну, policy.set {org, validFrom, policy} — записує; невідомий ключ — помилка 1001"),
    );
    // A section: its title, its properties.
    let mut sections: indexmap::IndexMap<String, (String, Map<String, Value>)> =
        indexmap::IndexMap::new();
    // The options of the accounting core are the fields of the type above; a group of options is an
    // object of its parts (`closing.doubtfulDebts`), closed as a section.
    let mut groups: indexmap::IndexMap<(String, String), GroupSchema> = indexmap::IndexMap::new();
    for o in app.policy_options().filter(|o| !o.flat) {
        let s = sections
            .entry(o.module.clone())
            .or_insert_with(|| (o.module_label.clone(), Map::new()));
        match &o.group {
            None => {
                s.1.insert(o.field.name.clone(), bodies::field(&o.field));
            }
            Some(g) => {
                groups
                    .entry((o.module.clone(), g.clone()))
                    .or_insert_with(|| (o.group_label.clone(), Map::new()))
                    .1
                    .insert(o.field.name.clone(), bodies::field(&o.field));
            }
        }
    }
    for ((module, group), (title, props)) in groups {
        if let Some(s) = sections.get_mut(&module) {
            s.1.insert(
                group,
                ObjectSchema {
                    title,
                    properties: Some(props),
                    additional_properties: Some(Value::Bool(false)),
                }
                .value(),
            );
        }
    }
    // Every section is a separate component (`Policy.<section>`) with its options and declared
    // keys, and a declared key at the top level is a component `Policy.<name>`, referenced from the
    // policy. `api.method` of `policy.set` / `policy.get` carries only the references, and
    // `api.schema` reads the schemas of the sections (because of the response budget; the sections
    // carry the keys that are not on the form: the accounts, `retail`, `fop`).
    let mut defs: Map<String, Value> = Map::new();
    let known = app.policy_known_keys();
    let mut top: Map<String, Value> = Map::new();
    for k in app.policy_keys() {
        match &k.section {
            Some(s) => {
                // The title for a section's errors (`policy.set`): the order section's title, or
                // the module's.
                let title = known.section_label(s);
                let section = sections
                    .entry(s.clone())
                    .or_insert_with(|| (title, Map::new()));
                section.1.insert(k.field.name.clone(), key_schema(k));
            }
            None => {
                let name = format!("Policy.{}", k.field.name);
                top.insert(
                    k.field.name.clone(),
                    component(&mut defs, &name, key_schema(k)),
                );
            }
        }
    }
    if let Value::Object(props) = m
        .entry("properties")
        .or_insert_with(|| Value::Object(Map::new()))
    {
        for (key, (title, p)) in sections {
            let schema = ObjectSchema {
                title: Some(title),
                properties: Some(p),
                additional_properties: Some(Value::Bool(false)),
            }
            .value();
            let schema = component(&mut defs, &format!("Policy.{key}"), schema);
            props.entry(key).or_insert(schema);
        }
        for (key, v) in top {
            props.entry(key).or_insert(v);
        }
        // An option of a flat section that is not a field of the typed policy is a key of its
        // `extra` (`fxNonOperatingAccounts`): its schema at the top level.
        for o in app.policy_options().filter(|o| o.flat) {
            props
                .entry(o.field.name.clone())
                .or_insert_with(|| bodies::field(&o.field));
        }
    }
    if let Value::Object(comps) = m
        .entry("components")
        .or_insert_with(|| Value::Object(Map::new()))
        && let Value::Object(schemas) = comps
            .entry("schemas")
            .or_insert_with(|| Value::Object(Map::new()))
    {
        schemas.extend(defs);
    }
    // The record itself is not closed in the schema: the answer of `policy.get` adds `validFrom`
    // and `org` to it (`PolicyOutput`), and `policy.set` drops them ([`set::RECORD_KEYS`]).
    m.insert("required".into(), json!([]));
    Value::Object(m)
}

/// Names the accounting core's options in the schema of the type (`root`) with the wording of their
/// metadata (`core_options`: «Оцінка запасів при вибутті», the values «ФІФО» and «Середньозважена
/// собівартість»): the title, the hint and the labels of the values (`x-enumLabels`). The values
/// themselves stay those of the type. The schema of an option is put inline (its component is a
/// type of the engine with an English name).
fn label_core_options(app: &App, root: &mut Map<String, Value>) {
    use crate::platform::api::openrpc::extensions::Ext;
    let components = root
        .get("components")
        .and_then(|c| c.get("schemas"))
        .and_then(Value::as_object)
        .cloned();
    let Some(Value::Object(props)) = root.get_mut("properties") else {
        return;
    };
    for o in app.policy_options().filter(|o| o.flat) {
        let Some(p) = props.get_mut(&o.field.name) else {
            continue;
        };
        // `{"$ref"}`, or `{"default", "allOf": [{"$ref"}]}` (a reference next to other keys in
        // draft 07): the component plus the keys next to it.
        let reference = p.get("$ref").or_else(|| {
            p.get("allOf")
                .and_then(Value::as_array)
                .filter(|all| all.len() == 1)
                .and_then(|all| all[0].get("$ref"))
        });
        let component = reference
            .and_then(Value::as_str)
            .and_then(|r| r.strip_prefix("#/components/schemas/"))
            .and_then(|name| components.as_ref()?.get(name))
            .and_then(Value::as_object);
        if let (Some(c), Value::Object(beside)) = (component, &*p) {
            let mut inline = c.clone();
            for (k, v) in beside {
                if k != "$ref" && k != "allOf" {
                    inline.insert(k.clone(), v.clone());
                }
            }
            *p = Value::Object(inline);
        }
        let words = bodies::field(&o.field);
        if let Value::Object(m) = p {
            m.insert("title".into(), Value::String(o.field.label.clone()));
            match o.field.hint.as_deref().filter(|h| !h.is_empty()) {
                Some(h) => {
                    m.insert("description".into(), Value::String(h.to_string()));
                }
                None => {
                    m.remove("description");
                }
            }
            if let Some(labels) = words.get(Ext::EnumLabels.key()) {
                m.insert(Ext::EnumLabels.key().into(), labels.clone());
            }
        }
    }
}

/// The errors of the policy `value` at `path` (`policy` of `policy.set`, `draft.policy` of the
/// wizard) that can be found without the database, all together. These are the errors of the core
/// type, with its options named by their wording ([`label_core_options`]); the keys the build does
/// not declare, judged even beside a wrong value of the core (apart from the record keys that
/// `policy.get` adds, [`set::RECORD_KEYS`]); and the errors in the module options according to the
/// build's metadata: the kind of a value (an enumeration named by the labels of its values, like
/// the core's), the shape of a section, the parts of a composite option. What needs the database (a
/// reference, an account, the limits of a number and the conditions of choice relaxed for the
/// editions already written, the checks of the modules) is left to `check_policy`, in the handler.
/// Without the service (`app`), only the type is checked.
pub(crate) fn policy_input_errors(
    app: Option<&App>,
    value: &Value,
    path: &str,
) -> Vec<crate::error::FieldError> {
    let Some(app) = app else {
        return rpc_kit::shape::errors_of::<AccountingPolicy>(value, path);
    };
    let mut root = rpc_kit::param_schema_of::<AccountingPolicy>();
    if let Value::Object(m) = &mut root {
        label_core_options(app, m);
    }
    let mut errors = rpc_kit::shape::errors_by::<AccountingPolicy>(value, &root, path);
    let Value::Object(given) = value else {
        return errors;
    };
    let typed = root.get("properties").and_then(Value::as_object);
    let mut extra: Map<String, Value> = given
        .iter()
        .filter(|(k, _)| {
            !set::RECORD_KEYS.contains(&k.as_str()) && !typed.is_some_and(|t| t.contains_key(*k))
        })
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    for mut e in crate::platform::policy::unknown_keys(&app.policy_known_keys(), &mut extra) {
        if let Some(rest) = e.field.strip_prefix("policy") {
            e.field = format!("{path}{rest}");
        }
        if !errors.iter().any(|x| x.field == e.field) {
            errors.push(e);
        }
    }
    // A value retired from an option is written as its legal code with a warning (the handler,
    // `AccountingPolicy::retire`): the input is judged as it will be written.
    crate::accounting::policy::retire_extra(app, &mut extra);
    // Checks the module options by their metadata (the shape of a section, the kind of a value, the
    // parts of a composite option), which needs no database.
    for e in crate::accounting::policy::option_input_errors(app, &extra, path) {
        if !errors.iter().any(|x| x.field == e.field) {
            errors.push(e);
        }
    }
    errors
}

/// A group of options in `schema:Policy`: its title and the properties of its parts.
type GroupSchema = (Option<String>, Map<String, Value>);

/// `schema` as the component `name` of the policy (in `defs`), and the reference to it.
fn component(defs: &mut Map<String, Value>, name: &str, schema: Value) -> Value {
    defs.insert(name.to_string(), schema);
    let mut r = Map::new();
    r.insert(
        "$ref".into(),
        Value::String(format!("#/components/schemas/{name}")),
    );
    Value::Object(r)
}

/// The schema of a declared key: its label, its hint with the type in words, the JSON shape of
/// its value.
fn key_schema(k: &crate::platform::policy::PolicyKey) -> Value {
    use crate::platform::policy::KeyShape;
    let mut v = match &k.shape {
        KeyShape::Value => bodies::field(&k.field),
        KeyShape::Structure => ObjectSchema {
            title: None,
            properties: None,
            additional_properties: None,
        }
        .value(),
    };
    if let Value::Object(o) = &mut v {
        o.insert("title".into(), Value::String(k.field.label.clone()));
        // Describes the type in words where the JSON shape does not, that is, for a nested
        // structure (for a single value, its kind is already the type in the schema).
        let hint = k.field.hint.as_deref().map(|h| h.trim_end_matches('.'));
        let kind = match k.shape {
            KeyShape::Value => None,
            KeyShape::Structure => Some(format!("Тип: {}", k.type_label())),
        };
        let text = match (hint.filter(|h| !h.is_empty()), kind) {
            (Some(h), Some(t)) => Some(format!("{h}. {t}")),
            (Some(h), None) => Some(h.to_string()),
            (None, t) => t,
        };
        if let Some(text) = text {
            o.insert("description".into(), Value::String(text));
        }
    }
    v
}

/// The JSON Schema of an object: a section of the policy, a structure.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ObjectSchema {
    #[serde(skip_serializing_if = "Option::is_none")]
    title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    properties: Option<Map<String, Value>>,
    /// `false` means no other keys; a schema describes the values under free names.
    #[serde(skip_serializing_if = "Option::is_none")]
    additional_properties: Option<Value>,
}

impl ObjectSchema {
    fn value(self) -> Value {
        let mut o = Map::new();
        o.insert("type".into(), Value::String("object".into()));
        if let Ok(Value::Object(rest)) = serde_json::to_value(&self) {
            o.extend(rest);
        }
        Value::Object(o)
    }
}
