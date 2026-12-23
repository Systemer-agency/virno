//! The JSON-RPC methods of the assets module as use cases, one file per method; every output is a
//! typed `Serialize` struct with `schemars::JsonSchema` (the read models of [`crate::queries`]).

mod card_get;
mod depreciation_preview;
mod depreciation_schedule_get;
mod tax_base_list;
mod tax_differences_get;

pub use card_get::{AssetDateInput, CardGet};
pub use depreciation_preview::{DepreciationPreview, DepreciationPreviewInput};
pub use depreciation_schedule_get::DepreciationScheduleGet;
pub use tax_base_list::{TaxBaseList, TaxBasesInput};
pub use tax_differences_get::{TaxDifferencesGet, TaxDifferencesInput};

use engine::ModuleBuilder;

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.usecase(DepreciationPreview)
        .usecase(CardGet)
        .usecase(DepreciationScheduleGet)
        .usecase(TaxDifferencesGet)
        .usecase(TaxBaseList);
}

#[cfg(test)]
mod tests {
    //! The typed outputs serialize to the JSON their schemas describe: the same keys in the same
    //! order, the codes of the enumerations are those of the module, the schema names are
    //! prefixed with the module.

    use engine::prelude::*;
    use schemars::generate::SchemaSettings;

    use crate::domain::method::{METHODS, TAX_METHODS};
    use crate::model::groups::TAX_GROUPS;
    use crate::queries::card_state::{CardState, CardTax};
    use crate::queries::depreciation_preview::{DepreciationMonth, PreviewRow, PreviewTotals};
    use crate::queries::schedule::{Schedule, ScheduleRow};
    use crate::queries::tax_bases::{TaxBaseRow, TaxBases};
    use crate::queries::tax_differences::{TaxDifferenceRow, TaxDifferences};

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

    fn enum_values<T: schemars::JsonSchema>(path: &[&str]) -> Vec<String> {
        let mut v = schema::<T>();
        for p in path {
            v = v["properties"][*p].clone();
        }
        v["enum"]
            .as_array()
            .expect("an enumeration")
            .iter()
            .map(|v| v.as_str().expect("a code").to_string())
            .collect()
    }

    fn a(s: &str) -> Amount {
        s.parse().unwrap()
    }

    fn d(s: &str) -> Date {
        kernel::parse_date(s).unwrap()
    }

    fn card_state() -> CardState {
        CardState {
            asset: Id::new(),
            asset_name: "Токарний верстат".into(),
            inventory_number: "0001".into(),
            status: "IN_USE",
            status_label: "В експлуатації",
            commissioned_on: Some(d("2026-01-20")),
            commissioned_by: Some(Id::new()),
            held_for_sale_on: None,
            held_for_sale_by: None,
            disposed_on: None,
            disposed_by: None,
            account: "104".into(),
            depreciation_account: "131",
            expense_account: "92".into(),
            one_off: false,
            tax_one_off: false,
            division: None,
            estimates: true,
            method: "STRAIGHT_LINE",
            method_label: "Прямолінійний",
            useful_life: 60,
            months_used: 3,
            residual_value: Amount::ZERO,
            cost: a("360000"),
            accumulated: a("18000"),
            book_value: a("342000"),
            held_for_sale: Amount::ZERO,
            capital_investments: Amount::ZERO,
            tax: CardTax {
                group: "4",
                group_label: "Група 4 — машини та обладнання",
                method: "STRAIGHT_LINE",
                method_label: "Прямолінійний",
                useful_life: 60,
                residual_value: Amount::ZERO,
                cost: a("360000"),
                accumulated: a("18000"),
                book_value: a("342000"),
                held_book_value: None,
            },
        }
    }

    fn schedule_row() -> ScheduleRow {
        ScheduleRow {
            period: "2026-02".parse().unwrap(),
            month: 1,
            accrued: Some(true),
            tax: a("6000"),
            tax_accumulated: a("6000"),
            tax_book_value: a("354000"),
            accounting: Some(a("6000")),
            accounting_accumulated: Some(a("6000")),
            book_value: Some(a("354000")),
        }
    }

    #[test]
    fn outputs_serialize_to_their_schemas() {
        let state = card_state();
        assert_eq!(keys(&state), property_names::<CardState>());
        assert_eq!(keys(&state.tax), property_names::<CardTax>());
        let v = serde_json::to_value(&state).unwrap();
        assert_eq!(v["asset$"], json!("Токарний верстат"));
        assert_eq!(v["commissionedOn"], json!("2026-01-20"));
        assert_eq!(v["heldForSaleOn"], Value::Null);
        assert_eq!(v["usefulLife"], json!(60));
        assert_eq!(v["tax"]["group$"], json!("Група 4 — машини та обладнання"));

        let row = schedule_row();
        assert_eq!(keys(&row), property_names::<ScheduleRow>());
        let schedule = Schedule {
            asset: Id::new(),
            asset_name: "Токарний верстат".into(),
            planned: false,
            method: "STRAIGHT_LINE",
            method_label: "Прямолінійний",
            tax_method: "STRAIGHT_LINE",
            tax_method_label: "Прямолінійний",
            cost: a("360000"),
            tax_cost: a("360000"),
            note: None,
            rows: vec![row],
        };
        assert_eq!(keys(&schedule), property_names::<Schedule>());
        let v = serde_json::to_value(&schedule).unwrap();
        assert_eq!(v["note"], Value::Null, "the note is null, not absent");
        assert_eq!(v["rows"][0]["period"], json!("2026-02"));
        // A planned month of the production method: no `accrued`, no accounting columns, in the
        // order of the former JSON (period, month, tax…)
        let planned = ScheduleRow {
            accrued: None,
            accounting: None,
            accounting_accumulated: None,
            book_value: None,
            ..schedule_row()
        };
        assert_eq!(
            keys(&planned),
            ["period", "month", "tax", "taxAccumulated", "taxBookValue"]
        );

        let preview_row = PreviewRow {
            asset: Id::new(),
            asset_name: "Токарний верстат".into(),
            inventory_number: "0001".into(),
            method: "STRAIGHT_LINE",
            method_label: "Прямолінійний",
            expense_account: "92".into(),
            months_used: 4,
            cost: a("360000"),
            accumulated_before: a("18000"),
            accounting: a("7600"),
            tax_cost: a("360000"),
            tax_accumulated_before: a("18000"),
            tax: a("6000"),
        };
        assert_eq!(keys(&preview_row), property_names::<PreviewRow>());
        let totals = PreviewTotals {
            accounting: a("7600"),
            tax: a("6000"),
        };
        assert_eq!(keys(&totals), property_names::<PreviewTotals>());
        let preview = DepreciationMonth {
            period: "2026-05".parse().unwrap(),
            rows: vec![preview_row],
            totals,
            diagnostics: vec![engine::testing::diagnostic(
                engine::Severity::Info,
                "depreciation_accrued",
                "Нараховано",
            )],
        };
        assert_eq!(keys(&preview), property_names::<DepreciationMonth>());
        assert_eq!(
            serde_json::to_value(&preview).unwrap()["diagnostics"][0]["code"],
            json!("depreciation_accrued")
        );

        let td_row = TaxDifferenceRow {
            asset: Id::new(),
            accounting_depreciation: a("3000"),
            tax_depreciation: a("600"),
            disposed_book_value: a("33000"),
            disposed_tax_book_value: a("34200"),
            name: "Сервер".into(),
        };
        assert_eq!(keys(&td_row), property_names::<TaxDifferenceRow>());
        assert_eq!(keys(&td_row).last().map(String::as_str), Some("asset$"));
        let td = TaxDifferences {
            rows: vec![td_row],
            ..TaxDifferences::default()
        };
        assert_eq!(keys(&td), property_names::<TaxDifferences>());

        let tb_row = TaxBaseRow {
            asset: Id::new(),
            name: "Сервер".into(),
            account: "104".into(),
            carrying_amount: a("100"),
            tax_base: a("90"),
            difference: a("10"),
        };
        assert_eq!(keys(&tb_row), property_names::<TaxBaseRow>());
        let tb = TaxBases {
            date: Some(d("2026-12-31")),
            rows: vec![tb_row],
            ..TaxBases::default()
        };
        assert_eq!(keys(&tb), property_names::<TaxBases>());
    }

    /// The codes a schema lists are the codes of the module: the depreciation methods (all, for
    /// the accounting and the tax), the tax groups.
    #[test]
    fn enumerations_are_the_codes_of_the_module() {
        let methods: Vec<&str> = METHODS.iter().map(|(code, _)| *code).collect();
        let tax_methods: Vec<&str> = TAX_METHODS.iter().map(|(code, _)| *code).collect();
        let groups: Vec<&str> = TAX_GROUPS.iter().map(|g| g.code).collect();
        assert_eq!(enum_values::<CardState>(&["method"]), methods);
        assert_eq!(enum_values::<Schedule>(&["method"]), methods);
        assert_eq!(enum_values::<PreviewRow>(&["method"]), methods);
        assert_eq!(enum_values::<Schedule>(&["taxMethod"]), tax_methods);
        assert_eq!(enum_values::<CardTax>(&["method"]), tax_methods);
        assert_eq!(enum_values::<CardTax>(&["group"]), groups);
        assert_eq!(
            enum_values::<CardState>(&["status"]),
            ["IN_USE", "HELD_FOR_SALE", "DISPOSED", "NOT_COMMISSIONED"]
        );
    }

    /// The schema names are those of the module (`Assets…`), not the generic names of the Rust
    /// types, so they do not collide in `components.schemas` of the OpenRPC document.
    #[test]
    fn schema_names_are_prefixed() {
        assert_eq!(schema::<CardState>()["title"], "AssetsCardState");
        assert_eq!(schema::<CardTax>()["title"], "AssetsCardTax");
        assert_eq!(schema::<Schedule>()["title"], "AssetsSchedule");
        assert_eq!(schema::<ScheduleRow>()["title"], "AssetsScheduleRow");
        assert_eq!(
            schema::<DepreciationMonth>()["title"],
            "AssetsDepreciationPreview"
        );
        assert_eq!(
            schema::<PreviewRow>()["title"],
            "AssetsDepreciationPreviewRow"
        );
        assert_eq!(
            schema::<PreviewTotals>()["title"],
            "AssetsDepreciationPreviewTotals"
        );
        assert_eq!(schema::<TaxDifferences>()["title"], "AssetsTaxDifferences");
        assert_eq!(
            schema::<TaxDifferenceRow>()["title"],
            "AssetsTaxDifferenceRow"
        );
        assert_eq!(schema::<TaxBases>()["title"], "AssetsTaxBases");
        assert_eq!(schema::<TaxBaseRow>()["title"], "AssetsTaxBaseRow");
    }
}
