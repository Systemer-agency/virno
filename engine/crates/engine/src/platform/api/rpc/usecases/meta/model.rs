//! `meta.model` — the whole model in one call: document and catalog types (with their fields,
//! tables, commands and relations, as `meta.documentTypes` / `meta.catalogTypes` give them),
//! reports, accumulation and information registers, subconto kinds, closing steps, policy options,
//! processors and choice predicates, plus `livrVersion`, `livrRules`. An artifact of the build
//! (`platform::artifacts`): built once per process; the client keeps it between sessions under
//! `metaHash` and asks again with `ifNoneMatch`. The other `meta.*` methods remain.

use schemars::JsonSchema;
use serde::Serialize;
use serde_json::Value;

use super::catalog_types::CatalogTypeInfo;
use super::document_types::DocumentTypeInfo;
use crate::app::{App, ClosingStepInfo, SubcontoKind};
use crate::error::Result;
use crate::info_meta::InfoRegisterDef;
use crate::meta::ReportMeta;
use crate::platform::artifacts::{Artifact, OfBuild};
use crate::platform::ledger::registers::RegisterDef;
use crate::platform::meta::sections::ProcessorMeta;
use crate::platform::policy::PolicyOption;
use crate::usecase::{LIVR_VERSION, NoInput, livr_rule_names};

/// A choice predicate of the modules (`@<code>` in the choice params of a field).
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
pub struct ChoicePredicateInfo {
    pub code: &'static str,
    /// The catalog (or document) type of the target.
    pub target: &'static str,
    pub label: &'static str,
}

/// The whole model of the application (`meta.model`).
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Model {
    pub document_types: Vec<DocumentTypeInfo>,
    pub catalog_types: Vec<CatalogTypeInfo>,
    pub reports: Vec<ReportMeta>,
    pub registers: Vec<RegisterDef>,
    pub info_registers: Vec<InfoRegisterDef>,
    pub subconto_kinds: Vec<SubcontoKind>,
    pub closing_steps: Vec<ClosingStepInfo>,
    pub policy_options: Vec<PolicyOption>,
    pub processors: Vec<ProcessorMeta>,
    pub choice_predicates: Vec<ChoicePredicateInfo>,
    pub livr_version: &'static str,
    pub livr_rules: Vec<&'static str>,
    // Amounts without `currency`, and rows whose currency equals this value, are in hryvnias (Закон
    // № 996-XIV, ст. 9 — облік у національній валюті (unverified)). It is also the predefined item
    // of the «Валюти» catalog, and its rate is never asked for.
    /// National currency code (ISO 4217).
    pub national_currency: &'static str,
}

pub struct MetaModel;

impl Artifact for MetaModel {
    const NAME: &'static str = "meta.model";
    const ACCESS: crate::usecase::Access = crate::usecase::Access::Anonymous;
    const DESCRIPTION: &'static str = "Уся модель одним викликом";
    const DETAILS: &'static str = "Типи документів і довідників, звіти, регістри, обробки, команди, зв'язки; livrVersion і livrRules.";
    type Input = NoInput;
    type Output = Value;
    type Scope = OfBuild;
    type Speed = crate::usecase::Fast;

    fn result_schema() -> Option<Value> {
        crate::usecase::result_schema_of::<Model>()
    }

    fn build(&self, _input: NoInput, app: &App) -> Result<Value> {
        model_json(app)
    }
}

/// The model of the application (see the module docs). Depends only on the build, not on a
/// database; sections (whose content depends on the organization and the saved variants) stay in
/// `meta.sections`.
pub fn model(app: &App) -> Result<Model> {
    Ok(Model {
        document_types: app.document_metas().map(DocumentTypeInfo::of).collect(),
        catalog_types: app.catalog_metas().map(CatalogTypeInfo::of).collect(),
        reports: app.report_metas().cloned().collect(),
        registers: app.register_defs().cloned().collect(),
        info_registers: app.info_register_defs().cloned().collect(),
        subconto_kinds: app.subconto_kinds().cloned().collect(),
        closing_steps: app.closing_step_infos(),
        policy_options: app.policy_options().cloned().collect(),
        processors: app.processors().cloned().collect(),
        choice_predicates: app
            .choice_predicates()
            .map(|p| ChoicePredicateInfo {
                code: p.code,
                target: p.target,
                label: p.label,
            })
            .collect(),
        livr_version: LIVR_VERSION,
        livr_rules: livr_rule_names(),
        national_currency: crate::platform::ledger::info::UAH,
    })
}

/// [`model`] as JSON, as the build serves it: the norms of the policy option clauses go through
/// `explain::present_norm` (`meta.policyOptions`).
pub fn model_json(app: &App) -> Result<Value> {
    let mut v = serde_json::to_value(model(app)?)?;
    if let Some(options) = v.get_mut("policyOptions").and_then(Value::as_array_mut) {
        options
            .iter_mut()
            .for_each(|o| super::policy_options::present_option(app, o));
    }
    Ok(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The form keys whose value is a condition on the other fields of the form.
    const CONDITIONS: &[&str] = &["visibleWhen", "requiredWhen", "readOnlyWhen", "when"];
    const COMPONENT: &str = "#/components/schemas/Condition";

    /// The `$ref`s a property schema reaches (directly or through `anyOf` / `oneOf` / `allOf`).
    fn refs(schema: &Value, out: &mut Vec<String>) {
        if let Some(r) = schema.get("$ref").and_then(Value::as_str) {
            out.push(r.to_string());
        }
        for key in ["anyOf", "oneOf", "allOf"] {
            for s in schema
                .get(key)
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                refs(s, out);
            }
        }
    }

    /// Every `(property, schema)` of the schema, nested ones included.
    fn properties<'v>(schema: &'v Value, out: &mut Vec<(&'v str, &'v Value)>) {
        match schema {
            Value::Object(m) => {
                if let Some(Value::Object(props)) = m.get("properties") {
                    out.extend(props.iter().map(|(k, v)| (k.as_str(), v)));
                }
                m.values().for_each(|v| properties(v, out));
            }
            Value::Array(a) => a.iter().for_each(|v| properties(v, out)),
            _ => {}
        }
    }

    /// `meta.model` has one condition language: every condition of a field (`visibleWhen`,
    /// `requiredWhen`, `readOnlyWhen`) and of a choice parameter (`when`) is the single component
    /// `Condition` `{field, in | notIn} | {and} | {or}`; the shape `{field, values}` is not a
    /// component of the model.
    #[test]
    fn the_conditions_of_the_model_are_one_component() {
        let schema = MetaModel::result_schema().expect("meta.model describes its result");
        let mut props = Vec::new();
        properties(&schema, &mut props);
        let mut seen = Vec::new();
        for (name, s) in props.iter().filter(|(n, _)| CONDITIONS.contains(n)) {
            let mut r = Vec::new();
            refs(s, &mut r);
            assert_eq!(r, [COMPONENT], "`{name}` of meta.model: {s}");
            seen.push(*name);
        }
        for name in CONDITIONS {
            assert!(seen.contains(name), "meta.model has no `{name}`");
        }
        let components = schema["components"]["schemas"]
            .as_object()
            .expect("the components of meta.model");
        let condition = &components["Condition"]["properties"];
        let mut keys: Vec<&str> = condition
            .as_object()
            .expect("the properties of Condition")
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort_unstable();
        assert_eq!(keys, ["and", "field", "in", "notIn", "or"]);
        // No other component is a condition by its shape: `field` together with a list of values.
        for (name, c) in components {
            let p = &c["properties"];
            assert!(
                name == "Condition" || p.get("field").is_none() || p.get("values").is_none(),
                "the component `{name}` is a second shape of a condition: {c}"
            );
        }
    }
}
