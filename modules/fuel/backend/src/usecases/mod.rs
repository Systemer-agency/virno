//! The JSON-RPC methods of the module as use cases, one file per method; every output is a typed
//! `Serialize` struct with `schemars::JsonSchema`.

mod norm_calculate;
mod odometer_get;
mod tank_balance_get;
mod tank_create;
mod waybill_fill;
mod waybill_repost;
mod writeoff_act_fill;

pub use norm_calculate::{NormCalcInput, NormCalculate};
pub use odometer_get::{LastOdometerInput, OdometerGet};
pub use tank_balance_get::{TankBalanceGet, TankBalanceInput};
pub use tank_create::{CreateTankInput, TankCreate};
pub use waybill_fill::WaybillFill;
pub use waybill_repost::{RecalcWaybillsInput, WaybillRepost};
pub use writeoff_act_fill::WriteoffActFill;

use engine::ModuleBuilder;
use schemars::JsonSchema;
use serde::Serialize;
use serde_json::Value;

/// The command «Створити бак» of the vehicle card ([`TankCreate`]).
pub const TANK_CREATE: &str = "fuel.tank.create";
/// The label of [`TANK_CREATE`]: the messages that send the accountant to the command name it
/// by this constant, so they cannot name another button.
pub const CREATE_TANK: &str = "Створити бак";

/// The form command «Заповнити» of a waybill.
pub const WAYBILL_FILL: &str = "fuel.waybill.fill";
/// The form command «Заповнити за подорожніми листами» of a write-off act.
pub const ACT_FILL: &str = "fuel.writeoffAct.fill";

/// The result of a form command (`fuel.waybill.fill`, `fuel.writeoffAct.fill`): the document
/// recalculated and not saved, exactly as `doc.get` returns it
/// (`engine::actions::document_response`). The body of a document is described by the metadata of
/// its type (the OpenRPC result of a form command is `Document`), so the type keeps the JSON as is.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(transparent)]
pub struct FilledDocument(pub Value);

/// Registers the RPC methods of the module.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.usecase(TankBalanceGet)
        .usecase(OdometerGet)
        .usecase(NormCalculate)
        .usecase(WaybillFill)
        .usecase(WriteoffActFill)
        .usecase(TankCreate)
        .usecase(WaybillRepost);
}

#[cfg(test)]
mod tests {
    //! The typed outputs serialize to the JSON their schemas describe: the same keys in the same
    //! order; ids, quantities, amounts and decimals are strings.

    use engine::prelude::*;
    use schemars::generate::SchemaSettings;

    use super::FilledDocument;
    use crate::documents::waybill::repost::{RecalcError, RecalcSummary};
    use crate::model::tank::CreatedTank;
    use crate::queries::last_odometer::LastOdometerResult;
    use crate::queries::norm_calc::{NormCalcResult, NormCalcRow};
    use crate::queries::tank_state::TankState;
    use crate::queries::waybills::WaybillRef;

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

    fn q(s: &str) -> Qty {
        s.parse().unwrap()
    }

    fn waybill_ref() -> WaybillRef {
        WaybillRef {
            id: Id::new(),
            number: "ПЛ-000001".into(),
            date: Date::from_ymd_opt(2026, 12, 10).unwrap(),
        }
    }

    #[test]
    fn outputs_serialize_to_their_schemas() {
        let r = waybill_ref();
        assert_eq!(keys(&r), property_names::<WaybillRef>());
        let tank = TankState {
            tank: Some(Id::new()),
            item: Some(Id::new()),
            qty: q("30.5"),
            amount: "1525.00".parse().unwrap(),
            after_waybill: Some(r.clone()),
        };
        assert_eq!(keys(&tank), property_names::<TankState>());
        let v = serde_json::to_value(&tank).unwrap();
        assert!(v["qty"].is_string() && v["amount"].is_string(), "{v}");
        let odometer = LastOdometerResult {
            odometer: Some(crate::domain::norms::Odometer::from_int(45320)),
            source: crate::queries::last_odometer::OdometerSource::Waybill,
            waybill: Some(r),
        };
        assert_eq!(keys(&odometer), property_names::<LastOdometerResult>());
        assert_eq!(
            serde_json::to_value(&odometer).unwrap()["odometer"],
            json!("45320")
        );
        let row = NormCalcRow {
            part: "ROUTE",
            kind: Some("CITY"),
            km: crate::domain::norms::Km::from_int(120),
            tkm: crate::domain::norms::Tkm::ZERO,
            percent: Some(kernel::Percent::from_int(15)),
            formula: "0,01 × 8,0 × 120 × (1 + 0,01 × 15) = 11,04".into(),
            qty: q("11.04"),
        };
        assert_eq!(keys(&row), property_names::<NormCalcRow>());
        let calc = NormCalcResult {
            base_norm: Some(crate::domain::norms::PerHundredKm::from_int(8)),
            rows: vec![row],
            norm_qty: q("11.04"),
            order_id: Some(Id::new()),
            warnings: engine::notice::Notices::default(),
        };
        assert_eq!(keys(&calc), property_names::<NormCalcResult>());
        let created = CreatedTank {
            id: Id::new(),
            name: "Бак АА 1234 ВВ".into(),
        };
        assert_eq!(keys(&created), property_names::<CreatedTank>());
        let error = RecalcError {
            doc: Id::new(),
            number: "ПЛ-000002".into(),
            message: "Залишок при поверненні не може бути від'ємним".into(),
        };
        assert_eq!(keys(&error), property_names::<RecalcError>());
        let summary = RecalcSummary {
            checked: 2,
            changed: 1,
            errors: vec![error],
        };
        assert_eq!(keys(&summary), property_names::<RecalcSummary>());
        let doc = json!({"type": "fuel.waybill", "header": {"vehicle": null}});
        assert_eq!(
            serde_json::to_value(FilledDocument(doc.clone())).unwrap(),
            doc
        );
    }

    /// The schema names are those of the module (`Fuel…`), so they do not collide in
    /// `components.schemas` of the OpenRPC document.
    #[test]
    fn schema_names_are_prefixed() {
        assert_eq!(schema::<WaybillRef>()["title"], "FuelWaybillRef");
        assert_eq!(schema::<TankState>()["title"], "FuelTankState");
        assert_eq!(schema::<LastOdometerResult>()["title"], "FuelLastOdometer");
        assert_eq!(schema::<NormCalcRow>()["title"], "FuelNormCalcRow");
        assert_eq!(schema::<NormCalcResult>()["title"], "FuelNormCalc");
        assert_eq!(schema::<CreatedTank>()["title"], "FuelTank");
        assert_eq!(schema::<RecalcError>()["title"], "FuelRecalcError");
        assert_eq!(schema::<RecalcSummary>()["title"], "FuelRecalcSummary");
    }
}
