//! `localtax.luxuryCar.list {vehicle, year}`: the rows of the Ministry of Economy's list for a year
//! that match a car by brand, model, year of manufacture, engine volume and fuel. This is only a
//! suggestion: the tax is accrued by the explicit mark of the card.

use crate::model::catalogs::LuxuryEntry;
use engine::access::CatAction;
use engine::prelude::*;
use engine::usecase::Access;
use engine::usecase::ErrorCode;
use schemars::JsonSchema;
use serde::Serialize;

use crate::extensions::vehicle::is_tax_object;
use crate::model::catalogs::{LUXURY_ENTRY, LuxuryEntryData, VEHICLE};
use crate::model::objects::Car;

engine::input! {
    #[derive(Debug)]
    pub struct LuxuryMatchInput {
        vehicle: ["required", "uuid"],
        year: ["required", "positive_integer"],
    }
}

#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "LuxuryListCandidate")]
pub struct Candidate {
    pub id: Id,
    pub name: String,
    pub brand: String,
    pub model: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub manufacture_year: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub engine_cc: Option<i64>,
    pub fuel: String,
    /// Fields that coincide with the car (`brand`, `model`, `manufactureYear`, `engineCc`, `fuel`).
    pub matched: Vec<&'static str>,
    /// Every field of the row matches.
    pub exact: bool,
}

pub struct LuxuryCarList;

fn norm(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
        .replace(['-', '‑'], " ")
}

impl Query for LuxuryCarList {
    const NAME: &'static str = "localtax.luxuryCar.list";
    /// The method reads entries of the car list, so it needs `READ` of the catalog.
    const ACCESS: Access = Access::cat::<LuxuryEntry>(CatAction::Read);
    const DESCRIPTION: &'static str = "Рядки переліку Мінекономіки на рік, що відповідають легковому автомобілю (марка, модель, рік випуску, об'єм, пальне)";
    const LABELS: &'static [(&'static str, &'static str)] =
        &[("vehicle", "Легковий автомобіль"), ("year", "Рік")];
    /// An unknown vehicle.
    const ERRORS: &'static [ErrorCode] = &[ErrorCode::NotFound];
    type Speed = engine::usecase::SlowOnLargeData;
    type Input = LuxuryMatchInput;
    type Output = Vec<Candidate>;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: LuxuryMatchInput,
        ctx: &engine::ReadCtx<'_>,
    ) -> Result<Vec<Candidate>> {
        let item = ctx.catalog_item_of(VEHICLE, &input.vehicle)?;
        if !is_tax_object(&item.data)? {
            return Err(Error::field(
                "vehicle",
                format!(
                    "«{}»: у картці ТЗ не позначено «Транспортний податок (легковий автомобіль)»",
                    item.name
                ),
            ));
        }
        let car = Car::from_item(&item)?;
        let year = super::year(input.year)?;
        let mut out = Vec::new();
        let f = LuxuryEntryData::F;
        for e in ctx.catalog_items(LUXURY_ENTRY, None)? {
            let d = e.data_draft::<LuxuryEntryData>().strict()?;
            if d.year != Some(year) {
                continue;
            }
            // saturate: a blank brand is shown blank
            let brand = d.brand.clone().unwrap_or_default();
            if norm(&brand) != norm(&car.brand) {
                continue;
            }
            // saturate: a blank model is shown blank
            let model = d.model.clone().unwrap_or_default();
            let mut matched = vec![f.brand.name()];
            let model_ok = norm(&car.model).starts_with(&norm(&model))
                || norm(&model).starts_with(&norm(&car.model));
            if model_ok {
                matched.push(f.model.name());
            }
            let made = d.manufacture_year;
            if made == Some(i64::from(car.manufactured.year())) {
                matched.push(f.manufacture_year.name());
            }
            let cc = d.engine_cc;
            if cc.is_some() && cc == car.engine_cc {
                matched.push(f.engine_cc.name());
            }
            // The list names only «газ» (код 5): the codes of J0303604 are compared.
            if let Some(code) = d.fuel.map(|f| f.form_code())
                && Some(code) == car.fuel_code()
            {
                matched.push(f.fuel.name());
            }
            // saturate: a blank fuel is shown blank
            let fuel = d.fuel.map(|f| f.code().to_string()).unwrap_or_default();
            if !model_ok {
                continue;
            }
            let exact = matched.len() == 5;
            out.push(Candidate {
                id: e.id,
                name: e.name.clone(),
                brand,
                model,
                manufacture_year: made,
                engine_cc: cc,
                fuel,
                matched,
                exact,
            });
        }
        out.sort_by_cached_key(|c| {
            (
                std::cmp::Reverse(c.matched.len()),
                engine::catalog::uk_sort_key(&c.name),
            )
        });
        Ok(out)
    }
}
