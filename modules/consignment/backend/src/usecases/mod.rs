//! The JSON-RPC methods of the module as use cases: one file per method, the names by the grammar
//! of API v2 (`consignment.<…>`).

mod goods_fill;

pub use goods_fill::GoodsFill;

use engine::ModuleBuilder;
use schemars::JsonSchema;
use serde::Serialize;
use serde_json::Value;

/// `consignment.goods.fill {doc}`: the command of the report, return and write-off forms that fills
/// the rows from the balance at the agent.
pub const GOODS_FILL: &str = "consignment.goods.fill";

/// The result of a form's fill command: the document, recalculated and not saved, exactly as
/// `doc.get` returns it. A document body is described by the metadata of its type, so this type
/// keeps the JSON as is.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(transparent)]
pub struct FilledDocument(pub Value);

/// Registers the RPC methods of the module.
pub fn register(m: &mut ModuleBuilder<'_>) {
    m.usecase(GoodsFill);
}

#[cfg(test)]
mod tests {
    use engine::prelude::*;
    use schemars::generate::SchemaSettings;

    use super::FilledDocument;

    #[test]
    fn a_filled_document_keeps_the_json_of_the_document() {
        let schema = SchemaSettings::draft07()
            .into_generator()
            .into_root_schema_for::<FilledDocument>();
        let v = serde_json::to_value(schema).unwrap();
        assert!(v.get("properties").is_none(), "{v}");
        let doc = json!({"type": "consignment.report", "header": {}});
        assert_eq!(
            serde_json::to_value(FilledDocument(doc.clone())).unwrap(),
            doc
        );
    }
}
