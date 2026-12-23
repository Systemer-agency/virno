//! The JSON-RPC methods of the retail module as use cases, one file per method; every output is a
//! typed `Serialize` struct with `schemars::JsonSchema`.

mod inventory_fill;
mod sales_report_reserve_cash_order_number;
mod writeoff_fill_natural_loss;
mod z_report_import;

pub use inventory_fill::InventoryFill;
pub use sales_report_reserve_cash_order_number::SalesReportReserveCashOrderNumber;
pub use writeoff_fill_natural_loss::WriteoffFillNaturalLoss;
pub use z_report_import::{IMPORT_Z_REPORTS, ImportZReportsInput, ZReportImport};

use engine::prelude::*;
use schemars::JsonSchema;
use serde::Serialize;

/// The result of a command of a document form (`retail.inventory.fill`,
/// `retail.writeoff.fillNaturalLoss`): the document recalculated and not saved, exactly as
/// `doc.get` returns it (`engine::actions::document_response`). The body of a document is described
/// by the metadata of its type (the schemas of `doc.*` bodies come from `DocumentTypeMeta`; the
/// OpenRPC result of a form command is `Document`), so the type keeps the JSON as is.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(transparent)]
#[schemars(rename = "RetailFilledDocument")]
pub struct FilledDocument(pub Value);

/// Registers the methods in the order of `rpc.discover`.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.usecase(InventoryFill)
        .usecase(WriteoffFillNaturalLoss)
        .usecase(ZReportImport)
        .usecase(SalesReportReserveCashOrderNumber);
}

#[cfg(test)]
mod tests {
    //! The typed outputs serialize to the JSON their schemas describe: the same keys in the same
    //! order; ids and dates are strings; the schema names are those of the module.

    use engine::prelude::*;
    use schemars::generate::SchemaSettings;

    use super::FilledDocument;
    use crate::import::{FileTotals, ImportResult, Imported, Skipped, ZReportFigures};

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

    fn d(s: &str) -> Date {
        Date::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn outputs_serialize_to_their_schemas() {
        let figures = ZReportFigures {
            shift_number: Some(17),
            cash: Amount::from_int(7200),
            ..ZReportFigures::default()
        };
        let imported = Imported {
            index: 0,
            id: Id::new(),
            number: "ЗРП-000001".into(),
            date: d("2026-11-10"),
            prro_fiscal_number: "4000123456".into(),
            z_fiscal_number: "Z-1234".into(),
            status: "DRAFT".into(),
            problems: engine::notice::Notice::new(
                crate::rules::notices::RetailNotice::ZReportGoodsUnrecognized,
                "Не розпізнано товари: Товар Б (код B-2)",
            )
            .into(),
            figures: figures.clone(),
        };
        assert_eq!(keys(&imported), property_names::<Imported>());
        let v = serde_json::to_value(&imported).unwrap();
        assert_eq!(v["date"], json!("2026-11-10"));
        assert!(v["id"].is_string());
        let skipped = Skipped {
            index: 1,
            date: d("2026-11-10"),
            prro_fiscal_number: "4000123456".into(),
            z_fiscal_number: "Z-1234".into(),
            reason: "уже імпортовано: ЗРП-000001".into(),
            doc_id: Some(Id::new()),
            figures,
        };
        assert_eq!(keys(&skipped), property_names::<Skipped>());
        let result = ImportResult {
            created: vec![imported],
            skipped: vec![skipped],
            totals: FileTotals::default(),
        };
        assert_eq!(keys(&result), property_names::<ImportResult>());
        // Optional parts are omitted when empty.
        let bare = Imported {
            problems: engine::notice::Notices::default(),
            ..result.created[0].clone()
        };
        assert!(
            serde_json::to_value(&bare)
                .unwrap()
                .get("problems")
                .is_none()
        );
        let doc = json!({"type": "retail.inventory", "header": {"store": Id::new()}});
        assert_eq!(
            serde_json::to_value(FilledDocument(doc.clone())).unwrap(),
            doc
        );
    }

    /// The schema names are those of the module (`Retail…`), not the generic names of the Rust
    /// types, so they do not collide in `components.schemas` of the OpenRPC document.
    #[test]
    fn schema_names_are_prefixed() {
        assert_eq!(schema::<ImportResult>()["title"], "RetailZReportImport");
        assert_eq!(schema::<Imported>()["title"], "RetailImportedZReport");
        assert_eq!(schema::<Skipped>()["title"], "RetailSkippedZReport");
        assert_eq!(schema::<FilledDocument>()["title"], "RetailFilledDocument");
    }
}
