//! The JSON-RPC methods of the production module as use cases.

mod cost_article_list;
mod cost_article_set;
mod division_settings_get;
mod materials_fill;
mod planned_cost_calculate;
mod planned_cost_fill;
mod waste_fill;
mod wip_count_fill;

pub use cost_article_list::{ArticlesListInput, CostArticleList};
pub use cost_article_set::{ArticlesSetInput, CostArticleSet};
pub use division_settings_get::{DivisionSettingsGet, DivisionSettingsInput};
pub use materials_fill::MaterialsFill;
pub use planned_cost_calculate::{PlannedCostCalculate, PlannedCostFromBomInput};
pub use planned_cost_fill::{PlannedCostFill, PlannedCostFillInput};
pub use waste_fill::WasteFill;
pub use wip_count_fill::WipCountFill;

use engine::ModuleBuilder;
use schemars::JsonSchema;
use serde::Serialize;
use serde_json::Value;

/// `production.materials.fill {doc}`: a form command of the requisition and the output.
pub const FILL_BY_SPEC: &str = "production.materials.fill";
/// `production.waste.fill {doc}`: a form command of the output that fills the returnable waste
/// only.
pub const FILL_WASTE: &str = "production.waste.fill";
/// `production.wipCount.fill {doc}`: a form command of the WIP count.
pub const FILL_WIP_COUNT: &str = "production.wipCount.fill";
/// `production.plannedCost.calculate {org, item, date}`.
pub const PLANNED_FROM_BOM: &str = "production.plannedCost.calculate";
/// «Заповнити за специфікацією» of «Встановлення планової собівартості».
pub const PLANNED_FILL: &str = "production.plannedCost.fill";
/// `production.costArticle.list {}`.
pub const ARTICLES: &str = "production.costArticle.list";
/// `production.costArticle.set {items}`.
pub const ARTICLES_SET: &str = "production.costArticle.set";
/// `production.divisionSettings.get {org, date?}`.
pub const DIVISION_SETTINGS: &str = "production.divisionSettings.get";

/// The result of a fill command of a document form (`production.materials.fill`,
/// `production.wipCount.fill`): the document recalculated and not saved, exactly as `doc.get`
/// returns it (`engine::actions::document_response`: the stored shape, display values `field$`,
/// `warnings`). The body of a document is described by the metadata of its type, not by this crate
/// (the schemas of `doc.*` bodies come from `DocumentTypeMeta`), so this type keeps the JSON as is
/// and serializes to it unchanged.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(transparent)]
pub struct FilledDocument(pub Value);

/// Registers the RPC methods of the module.
pub fn register(m: &mut ModuleBuilder<'_>) {
    m.usecase(MaterialsFill)
        .usecase(WasteFill)
        .usecase(WipCountFill)
        .usecase(PlannedCostCalculate)
        .usecase(PlannedCostFill)
        .usecase(CostArticleList)
        .usecase(CostArticleSet)
        .usecase(DivisionSettingsGet);
}

#[cfg(test)]
mod tests {
    //! The typed outputs serialize to the JSON their schemas describe: the same keys in the same
    //! order, with the module's codes as the enumeration values.

    use engine::prelude::*;
    use schemars::generate::SchemaSettings;

    use super::FilledDocument;
    use crate::documents::MATERIAL_ISSUE;
    use crate::documents::planned_cost_setting::from_bom::{FromBom, PlanProposal};
    use crate::model::articles::{ArticleRow, Behavior, CostArticle, Element};
    use crate::model::divisions::{DivisionKind, DivisionSettings};

    fn schema<T: schemars::JsonSchema>() -> Value {
        let schema = SchemaSettings::draft07()
            .into_generator()
            .into_root_schema_for::<T>();
        serde_json::to_value(schema).unwrap()
    }

    fn property_names<T: schemars::JsonSchema>() -> Vec<String> {
        schema::<T>()["properties"]
            .as_object()
            .expect("an object schema")
            .keys()
            .cloned()
            .collect()
    }

    fn keys(v: &impl serde::Serialize) -> Vec<String> {
        serde_json::to_value(v)
            .unwrap()
            .as_object()
            .expect("an object")
            .keys()
            .cloned()
            .collect()
    }

    fn enum_values<T: schemars::JsonSchema>() -> Vec<String> {
        schema::<T>()["enum"]
            .as_array()
            .expect("an enumeration")
            .iter()
            .map(|v| v.as_str().unwrap().to_string())
            .collect()
    }

    #[test]
    fn outputs_serialize_to_their_schemas() {
        let a = CostArticle::Wages;
        let row = ArticleRow {
            expense_item: Id::new(),
            code: "salary".into(),
            name: "Заробітна плата".into(),
            account: "23".into(),
            cost_article: a,
            cost_article_label: a.label(),
            overhead_behavior: Behavior::Fixed,
            overhead_behavior_label: Behavior::Fixed.text(),
            element: Element::Labor,
            element_label: Element::Labor.label(),
            typical: true,
        };
        assert_eq!(keys(&row), property_names::<ArticleRow>());
        let settings =
            DivisionSettings::defaults(Some(Id::new()), "Цех".into(), DivisionKind::Main);
        assert_eq!(keys(&settings), property_names::<DivisionSettings>());
        let proposal = PlanProposal {
            item: engine::typed::Ref::new(Id::new()),
            article: engine::typed::Ref::new(Id::new()),
            article_name: "Сировина й матеріали".into(),
            amount: Price::ZERO,
        };
        assert_eq!(keys(&proposal), property_names::<PlanProposal>());
        let from_bom = FromBom {
            item: proposal.item,
            bom: Id::new(),
            bom_name: "Стіл".into(),
            rows: vec![proposal],
            total: Price::ZERO,
            missing: vec![],
        };
        assert_eq!(keys(&from_bom), property_names::<FromBom>());
        let mut header = serde_json::Map::new();
        header.insert("warehouse".into(), Value::Null);
        let mut body = serde_json::Map::new();
        body.insert("type".into(), Value::String(MATERIAL_ISSUE.into()));
        body.insert("header".into(), Value::Object(header));
        let doc = Value::Object(body);
        assert_eq!(
            serde_json::to_value(FilledDocument(doc.clone())).unwrap(),
            doc
        );
        let codes = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            enum_values::<CostArticle>(),
            codes(
                &CostArticle::ALL
                    .iter()
                    .map(|a| a.code())
                    .collect::<Vec<_>>()
            )
        );
        assert_eq!(
            enum_values::<Element>(),
            codes(&Element::ALL.iter().map(|e| e.code()).collect::<Vec<_>>())
        );
        assert_eq!(enum_values::<Behavior>(), codes(&["VARIABLE", "FIXED"]));
    }
}
