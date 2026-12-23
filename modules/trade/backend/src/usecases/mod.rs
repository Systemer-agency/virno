//! The trade module's JSON-RPC methods as use cases, one file per method. Every output is a typed
//! `Serialize` struct with `schemars::JsonSchema` (`result_schema`), and the schemas have
//! module-qualified names (`TradeContractDebt`…). The settlement balances
//! (`settlements.balance.list`) belong to the core (`engine::settlements::balance`).

mod basis_fill;
mod customs_declaration_fill;
mod debt_offset_calculate;
mod returnable_qty_get;

pub use basis_fill::BasisFill;
pub use customs_declaration_fill::{CustomsDeclarationFill, CustomsDeclarationFillInput};
pub use debt_offset_calculate::{DebtOffsetCalculate, DebtOffsetSuggestInput};
pub use returnable_qty_get::{ReturnableInput, ReturnableQtyGet};

use engine::ModuleBuilder;
use schemars::JsonSchema;
use serde::Serialize;
use serde_json::Value;

/// `trade.basis.fill {doc}` — the command «Заповнити за …» of the documents whose rows follow a
/// base document chosen in a header field.
pub const BASIS_FILL: &str = "trade.basis.fill";

/// `trade.customsDeclaration.fill {doc, receipt}` — the command «Заповнити за надходженням» of
/// «Митна декларація (імпорт)»: the rows from the receipt chosen in its dialog.
pub const CUSTOMS_DECLARATION_FILL: &str = "trade.customsDeclaration.fill";

/// The result of a document form's fill command: the document recalculated and not saved, exactly
/// as `doc.get` returns it. The metadata of a document's type describe its body, so this type keeps
/// the JSON as is.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(transparent)]
pub struct FilledDocument(pub Value);

/// Registers the RPC methods of the module.
pub fn register(m: &mut ModuleBuilder<'_>) {
    m.usecase(BasisFill)
        .usecase(CustomsDeclarationFill)
        .usecase(DebtOffsetCalculate)
        .usecase(ReturnableQtyGet);
}

#[cfg(test)]
mod tests {
    //! The typed outputs serialize to the JSON their schemas describe: the same keys in the same
    //! order (every optional field filled).

    use engine::prelude::*;
    use engine::testing::{amount, date};
    use schemars::generate::SchemaSettings;

    use crate::queries::debt_offset_suggest::{ContractDebt, OffsetSuggestion, SuggestResult};
    use crate::queries::returnable::{ReturnableItem, ReturnableResult};
    use engine::settlements::balance::{BalanceItem, BalanceResult};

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

    #[test]
    fn outputs_serialize_to_their_schemas() {
        let item = BalanceItem {
            counterparty: Some(Id::new()),
            counterparty_name: "ТОВ «Покупець»".into(),
            contract: Some(Id::new()),
            contract_name: "Договір № 1".into(),
            side: "CUSTOMER".into(),
            amount: amount("1200"),
            cur_amount: kernel::CurAmount::uah(amount("1200")),
            vat_amount: amount("200"),
            debt: amount("1200"),
            advance: Amount::ZERO,
        };
        assert_eq!(keys(&item), property_names::<BalanceItem>());
        let balance = BalanceResult {
            date: date("2026-03-31"),
            items: vec![item],
            receivable: amount("1200"),
            advances_received: Amount::ZERO,
            payable: Amount::ZERO,
            advances_issued: Amount::ZERO,
        };
        assert_eq!(keys(&balance), property_names::<BalanceResult>());

        let debt = ContractDebt {
            contract: Id::new(),
            contract_name: "Договір № 1".into(),
            debt: amount("500"),
        };
        assert_eq!(keys(&debt), property_names::<ContractDebt>());
        let offset = OffsetSuggestion {
            customer_contract: debt.contract,
            supplier_contract: Id::new(),
            amount: amount("300"),
        };
        assert_eq!(keys(&offset), property_names::<OffsetSuggestion>());
        let suggest = SuggestResult {
            customer: vec![debt.clone()],
            supplier: vec![debt],
            suggestion: Some(offset),
        };
        assert_eq!(keys(&suggest), property_names::<SuggestResult>());

        let returnable = ReturnableItem {
            item: Id::new(),
            item_name: "Цукор".into(),
            qty: "10".parse().unwrap(),
            returned: "4".parse().unwrap(),
            available: "6".parse().unwrap(),
        };
        assert_eq!(keys(&returnable), property_names::<ReturnableItem>());
        let result = ReturnableResult {
            items: vec![returnable],
        };
        assert_eq!(keys(&result), property_names::<ReturnableResult>());
    }
}
