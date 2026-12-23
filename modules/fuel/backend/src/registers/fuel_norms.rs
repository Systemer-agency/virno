//! Periodic information register `fuel.norms` [vehicle]: the norms and the correction coefficients
//! of a vehicle from the date of «Наказ про норми витрат палива» (its posting writes the records,
//! `documents::fuel_norm_order::posting`); `model::norms_in_force` reads it. The coefficients of a
//! record are a list (shown by the order, not by the report builder).
//!
//! The definition of the register is generated from [`NormsRecord`]; the stored value is the record
//! with its coefficients ([`stored_value`]), in the JSON that the posting has always written: an
//! empty norm is `null`, the source and the number of the order are strings.

use engine::core_catalogs::Vehicle;
use engine::info_meta::InfoRegisterDef;
use engine::prelude::*;
use engine::typed::{InfoRecordValue, Ref, RegisterRecord};
use serde::{Deserialize, Serialize};

use crate::domain::norms::{LitresPerHour, Number, PerHundredKm, PerHundredTkm, Tonnes};

/// A record of «Норми витрат палива»: the norms of a vehicle in force from the date of the
/// order.
#[derive(RegisterRecord, Debug, Clone, PartialEq)]
#[register(code = "fuel.norms", label = "Норми витрат палива", info, overlap = exclusive, class = closing_input, org_scoped)]
pub struct NormsRecord {
    #[dim(label = "Транспортний засіб")]
    pub vehicle: Ref<Vehicle>,
    #[value(label = "Номер наказу підприємства")]
    pub order_number: Option<String>,
    #[value(label = "Базова лінійна норма Hs, л/100 км")]
    pub base_norm: Option<PerHundredKm>,
    #[value(label = "Норма на транспортну роботу Hw, л/100 ткм")]
    pub transport_norm: Option<PerHundredTkm>,
    #[value(label = "Hw за межами міста, л/100 ткм")]
    pub transport_norm_outside: Option<PerHundredTkm>,
    #[value(label = "Маса причепа Gпр, т")]
    pub trailer_mass: Option<Tonnes>,
    #[value(label = "Норма на масу причепа Hg, л/100 ткм")]
    pub trailer_norm: Option<PerHundredTkm>,
    #[value(label = "Норма на роботу спецобладнання Hоб, л/год")]
    pub equipment_norm: Option<LitresPerHour>,
    #[value(label = "Норма автономного обігрівача Hон, л/год")]
    pub heater_norm: Option<LitresPerHour>,
    /// Free text saying where the norm comes from, not a reference (stored as `source`).
    #[value(rename = "source", label = "Джерело норми")]
    pub norm_source: Option<String>,
}

/// Information register of the norms in force: `d1` = vehicle.
pub const REGISTER: &str = <NormsRecord as InfoRecordValue>::CODE;

/// «Норми витрат палива» — the norms of a vehicle in force from the date of the order.
pub fn def() -> InfoRegisterDef {
    NormsRecord::info_def()
}

/// A coefficient of a record (`value.coefficients[]`): the code, the value as a decimal text,
/// the season and the ground.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct StoredCoefficient {
    pub code: String,
    pub percent: Option<String>,
    pub date_from: Option<Date>,
    pub date_to: Option<Date>,
    pub comment: String,
}

/// The stored value: the keys of [`NormsRecord`] in its order and the coefficients.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct StoredNorms<'a> {
    order_number: &'a str,
    base_norm: Option<String>,
    transport_norm: Option<String>,
    transport_norm_outside: Option<String>,
    trailer_mass: Option<String>,
    trailer_norm: Option<String>,
    equipment_norm: Option<String>,
    heater_norm: Option<String>,
    #[serde(rename = "source")]
    norm_source: &'a str,
    coefficients: &'a [StoredCoefficient],
}

/// A norm as the record keeps it: its digits without trailing zeros.
pub fn norm_text(v: Option<impl Number>) -> Option<String> {
    v.map(|d| d.decimal().normalize().to_string())
}

/// The value of the record with its coefficients.
pub fn stored_value(record: &NormsRecord, coefficients: &[StoredCoefficient]) -> Result<Value> {
    Ok(serde_json::to_value(StoredNorms {
        // saturate: a blank number of the order is stored blank
        order_number: record.order_number.as_deref().unwrap_or_default(),
        base_norm: norm_text(record.base_norm),
        transport_norm: norm_text(record.transport_norm),
        transport_norm_outside: norm_text(record.transport_norm_outside),
        trailer_mass: norm_text(record.trailer_mass),
        trailer_norm: norm_text(record.trailer_norm),
        equipment_norm: norm_text(record.equipment_norm),
        heater_norm: norm_text(record.heater_norm),
        // saturate: a blank source of the norm is stored blank
        norm_source: record.norm_source.as_deref().unwrap_or_default(),
        coefficients,
    })?)
}

/// The coefficients of a stored value (none for a record without them). An element that is not a
/// coefficient is an error of the stored record, not a coefficient to skip, because the order
/// writes them.
pub fn stored_coefficients(value: &Value) -> Result<Vec<StoredCoefficient>> {
    let Some(list) = value.get("coefficients").and_then(Value::as_array) else {
        return Ok(Vec::new());
    };
    list.iter()
        .map(|c| {
            serde_json::from_value(c.clone()).map_err(|e| {
                Error::internal(format!(
                    "Норми витрати палива: коефіцієнт запису регістру не читається: {e}"
                ))
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    /// The record keeps the JSON that the hand-written posting wrote: every key, `null` for an
    /// empty norm, normalized digits, the coefficients last.
    #[test]
    fn the_stored_value_keeps_its_json() {
        let record = NormsRecord {
            vehicle: Ref::new(Id::new()),
            order_number: Some("12-ПММ".into()),
            base_norm: Some(PerHundredKm::new(dec!(8.0))),
            transport_norm: None,
            transport_norm_outside: None,
            trailer_mass: None,
            trailer_norm: None,
            equipment_norm: None,
            heater_norm: None,
            norm_source: None,
        };
        let c = StoredCoefficient {
            code: "OUTSIDE".into(),
            percent: Some("-15".into()),
            ..Default::default()
        };
        let v = stored_value(&record, std::slice::from_ref(&c)).unwrap();
        let keys: Vec<&str> = v.as_object().unwrap().keys().map(String::as_str).collect();
        assert_eq!(
            keys,
            [
                "orderNumber",
                "baseNorm",
                "transportNorm",
                "transportNormOutside",
                "trailerMass",
                "trailerNorm",
                "equipmentNorm",
                "heaterNorm",
                "source",
                "coefficients"
            ]
        );
        assert_eq!(v["baseNorm"], "8");
        assert!(v["transportNorm"].is_null());
        assert_eq!(v["source"], "");
        let ckeys: Vec<&str> = v["coefficients"][0]
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        assert_eq!(ckeys, ["code", "percent", "dateFrom", "dateTo", "comment"]);
        assert_eq!(stored_coefficients(&v).unwrap(), vec![c]);
        let back = NormsRecord::from_parts(&engine::typed::InfoParts {
            dims: &record.dims(),
            value: &v,
        })
        .unwrap();
        assert_eq!(back.base_norm, Some(PerHundredKm::from_int(8)));
        assert_eq!(back.norm_source, None);
    }
}
