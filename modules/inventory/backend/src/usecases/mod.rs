//! The JSON-RPC methods of the inventory module as use cases, one file per method. Every output is
//! a typed `Serialize` struct with `schemars::JsonSchema`.

mod costing_check;
mod costing_recalculate;
mod count_fill;
mod writedown_fill;

pub use costing_check::{InventoryCostingCheck, VerifyCostingInput};
pub use costing_recalculate::{CostingRecalculate, RecalculateInput};
pub use count_fill::CountFill;
pub use writedown_fill::WritedownFill;

use engine::prelude::*;
use schemars::JsonSchema;
use serde::Serialize;

/// The full recalculation of the cost (`inventory.costing.recalculate`).
pub const RECALCULATE: &str = "inventory.costing.recalculate";
/// The verification of the stored cost (`inventory.costing.check`).
pub const VERIFY_COSTING: &str = "inventory.costing.check";

/// The result of a command of a document form (`inventory.count.fill`, `inventory.writedown.fill`):
/// the document recalculated but not saved, exactly as `doc.get` returns it
/// (`engine::actions::document_response`). The metadata of its type describe a document's body (the
/// OpenRPC result of a form command is `Document`), so this type keeps the JSON as is.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(transparent)]
pub struct FilledDocument(pub Value);

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.usecase(CostingRecalculate)
        .usecase(InventoryCostingCheck)
        .usecase(CountFill)
        .usecase(WritedownFill);
}

#[cfg(test)]
mod tests {
    //! The typed outputs serialize to the JSON that their schemas describe: the same keys in the
    //! same order, difference kinds that the schema lists, and schema names prefixed with the
    //! module.

    use engine::prelude::*;
    use schemars::generate::SchemaSettings;

    use super::FilledDocument;
    use crate::calculators::costing::{CostingDiff, QtyAmount, RecalcSummary, VerifyReport};

    fn schema<T: schemars::JsonSchema>() -> Value {
        let schema = SchemaSettings::draft07()
            .for_serialize()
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

    fn diff(kind: &str) -> CostingDiff {
        let qa = |q: &str, a: &str| QtyAmount {
            qty: q.parse().unwrap(),
            amount: a.parse().unwrap(),
        };
        CostingDiff {
            kind: kind.into(),
            doc_id: Some(Id::new()),
            document: Some("Списання товарів СП-000001 від 31.01.2026".into()),
            line_no: Some(1),
            date: Date::from_ymd_opt(2026, 1, 31).unwrap(),
            warehouse: Some(Id::new()),
            warehouse_name: "Основний склад".into(),
            item: Some(Id::new()),
            item_name: "Цукор".into(),
            actual: Some(qa("2", "80")),
            expected: Some(qa("2", "85")),
            message: "Списання товарів СП-000001 від 31.01.2026, рядок 1: …".into(),
        }
    }

    #[test]
    fn outputs_serialize_to_their_schemas() {
        let summary = RecalcSummary {
            keys: 3,
            changed_entries: 1,
        };
        assert_eq!(keys(&summary), property_names::<RecalcSummary>());
        assert_eq!(
            serde_json::to_value(summary).unwrap(),
            json!({"keys": 3, "changedEntries": 1})
        );
        let d = diff("cost");
        assert_eq!(keys(&d), property_names::<CostingDiff>());
        let v = serde_json::to_value(&d).unwrap();
        assert_eq!(v["warehouse$"], json!("Основний склад"));
        assert_eq!(v["actual"], json!({"qty": "2.000", "amount": "80.00"}));
        assert_eq!(v["date"], json!("2026-01-31"));
        let qa = d.actual.clone().unwrap();
        assert_eq!(keys(&qa), property_names::<QtyAmount>());
        let report = VerifyReport {
            ok: false,
            diffs: vec![d],
        };
        assert_eq!(keys(&report), property_names::<VerifyReport>());
        let doc = json!({"type": "inventory.count", "header": {"warehouse": null}});
        assert_eq!(
            serde_json::to_value(FilledDocument(doc.clone())).unwrap(),
            doc
        );
    }

    /// The `kind` of a difference is one of the values its schema lists.
    #[test]
    fn difference_kinds_are_listed() {
        let kinds: Vec<Value> = schema::<CostingDiff>()["properties"]["kind"]["enum"]
            .as_array()
            .expect("an enumeration")
            .clone();
        assert_eq!(kinds, vec![json!("cost"), json!("checkpoint")]);
        for kind in ["cost", "checkpoint"] {
            assert!(kinds.contains(&serde_json::to_value(diff(kind)).unwrap()["kind"]));
        }
    }

    /// The schema names are those of the module (`Inventory…`), not the generic names of the
    /// Rust types, so they do not collide in `components.schemas` of the OpenRPC document.
    #[test]
    fn schema_names_are_prefixed() {
        assert_eq!(schema::<RecalcSummary>()["title"], "InventoryRecalcSummary");
        assert_eq!(schema::<VerifyReport>()["title"], "InventoryVerifyReport");
        assert_eq!(schema::<CostingDiff>()["title"], "InventoryCostingDiff");
        assert_eq!(schema::<QtyAmount>()["title"], "InventoryQtyAmount");
    }
}
