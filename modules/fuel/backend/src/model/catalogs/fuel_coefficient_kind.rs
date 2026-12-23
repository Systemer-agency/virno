//! «Коригувальний коефіцієнт норми палива» (`fuel.coefficient_kind`): the seeded catalog of the
//! correction coefficients (розд. 3 of the МР ДП «ДержавтотрансНДІпроект» and, before them, of
//! Норми № 43). Each entry has the point, where the coefficient acts and whether it acts on the
//! equipment. The table of the kinds is [`crate::domain::coefficients`].
//!
//! The recommended limits are the dated norm-list `fuel.coefficient_bounds`
//! ([`crate::model::norms::COEFFICIENT_BOUNDS`], a version per document, `norms/fuel.yaml`): the
//! order reads the version in force on its date ([`limits`]). The МР are a recommendation
//! (п. 3.5.8: the values and their terms are set by the order of the enterprise), so a value
//! outside the limits is a warning, not an error. The limits are [`Percent`]: a decrease is
//! negative (−30 % outside a city), so they are not a share.

use engine::core_catalogs::VehicleType;
use engine::prelude::*;
use engine::typed::CatalogFields;
use kernel::Percent;
use serde::Serialize;

use crate::domain::coefficients::{Bounds, CoefficientCode, Scope};
use crate::model::norms::{BoundVehicles, COEFFICIENT_BOUNDS};

engine::catalog_kind!(
    /// «Коригувальний коефіцієнт норми палива».
    pub FuelCoefficientKind = "fuel.coefficient_kind"
);
engine::typed_catalog!(FuelCoefficientKind => CoefficientKindData);

/// Catalog of the coefficient kinds.
pub const CATALOG: &str = <FuelCoefficientKind as engine::typed::Kind>::CODE;

/// The document whose points the seeded kinds cite (their limits come from the dated norm-list).
pub const EDITION: &str = "МР ДП «ДержавтотрансНДІпроект», ред. 1 від 17.11.2023";

/// The accountant does not edit the kinds: the seeder and an update of the МР fill them.
const READ_ONLY_HINT: &str =
    "Заповнює програма з методичних рекомендацій; змінюється з новою редакцією МР";

/// The card of a coefficient kind (`fuel_coefficient_kind.data`); every field is filled by the
/// program.
#[derive(CatalogFields, Debug, Clone, PartialEq)]
pub struct CoefficientKindData {
    #[field(label = "Пункт МР", read_only, hint = READ_ONLY_HINT, summary)]
    pub norm: Option<String>,
    #[field(label = "Де діє", read_only, hint = READ_ONLY_HINT)]
    pub scope: Option<Scope>,
    #[field(
        label = "Діє на норму спецобладнання (п. 3.5.1)",
        read_only,
        hint = READ_ONLY_HINT
    )]
    pub applies_to_equipment: bool,
    #[field(label = "Редакція МР", read_only, hint = READ_ONLY_HINT)]
    pub edition: Option<String>,
}

/// The recommended limits of a code for a type of vehicle, with the text of the МР.
#[derive(Debug, Clone, PartialEq)]
pub struct Limits {
    pub min: Option<Percent>,
    pub max: Option<Percent>,
    pub text: String,
}

impl Limits {
    /// Whether `value` is outside the limits.
    pub fn excludes(&self, value: Percent) -> bool {
        self.min.is_some_and(|l| value < l) || self.max.is_some_and(|h| value > h)
    }
}

/// Whether rows of the list apply to a vehicle type: a car takes the rows for passenger cars, any
/// other vehicle (a bus too, п. 3.2.1) takes those for «всіх інших автомобілів», and the rows for
/// every vehicle apply to both. An unknown type takes the rows of the other vehicles, as the order
/// of a fleet does.
fn fits(vehicles: BoundVehicles, vehicle_type: Option<VehicleType>) -> bool {
    let car = match vehicle_type {
        Some(VehicleType::Car) => true,
        Some(
            VehicleType::Bus | VehicleType::Truck | VehicleType::DumpTruck | VehicleType::Special,
        )
        | None => false,
    };
    match vehicles {
        BoundVehicles::All => true,
        BoundVehicles::Car => car,
        BoundVehicles::Other => !car,
    }
}

/// Recommended limits of a code for a vehicle type on `date`: the row in the version of the
/// norm-list in force ([`COEFFICIENT_BOUNDS`]). A code with no row in that version has no limits
/// (no document gave them 02.11–16.11.2023). A date before the first version is the error «Норму
/// «…» на … не задано».
pub fn limits(
    ctx: &dyn engine::BoundedReads,
    code: CoefficientCode,
    vehicle_type: Option<VehicleType>,
    date: Date,
) -> Result<Limits> {
    match code.kind().bounds {
        Bounds::Free => {
            return Ok(Limits {
                min: None,
                max: None,
                text: "без меж; обґрунтування — у коментарі рядка".to_string(),
            });
        }
        Bounds::OnlyDecrease => {
            return Ok(Limits {
                min: None,
                max: Some(Percent::ZERO),
                text: "лише зниження (від'ємне значення)".to_string(),
            });
        }
        Bounds::Increase | Bounds::Decrease => {}
    }
    let rows = COEFFICIENT_BOUNDS.on(ctx, date)?;
    let Some(row) = rows
        .iter()
        .find(|r| r.code == code.code() && fits(r.vehicles, vehicle_type))
    else {
        return Ok(Limits {
            min: None,
            max: None,
            text: String::new(),
        });
    };
    let (from, to) = (row.from, row.to);
    // A decrease keeps its magnitude in the list: its limits are the negated bounds.
    let (min, max) = match code.kind().bounds {
        Bounds::Decrease => (Percent::new(-to.value()), Percent::new(-from.value())),
        Bounds::Increase | Bounds::OnlyDecrease | Bounds::Free => (from, to),
    };
    Ok(Limits {
        min: Some(min),
        max: Some(max),
        text: row.text.clone(),
    })
}

/// The seeded data of an element: the keys in their order, a limit without a value is `null`
/// (the JSON the seeder has always written).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SeededKind {
    norm: &'static str,
    scope: &'static str,
    applies_to_equipment: bool,
    edition: &'static str,
}

/// Seeds the catalog of the kinds (once per database; an element present is kept).
pub fn seed(ctx: &mut WriteCtx<'_>) -> Result<()> {
    for code in CoefficientCode::ALL {
        let k = code.kind();
        let data = SeededKind {
            norm: k.norm,
            scope: k.scope.code(),
            applies_to_equipment: k.equipment,
            edition: EDITION,
        };
        engine::seeding::ensure_catalog_item(
            ctx,
            CATALOG,
            code.code(),
            k.label,
            serde_json::to_value(data)?,
        )?;
    }
    Ok(())
}

/// The catalog type (read-only for the accountant: the seeder and an update of the МР fill it).
pub fn catalog_meta() -> CatalogTypeMeta {
    let f = CoefficientKindData::F;
    CatalogTypeMeta::of(
        CATALOG,
        "Коригувальний коефіцієнт норми палива",
        "Коригувальні коефіцієнти норм палива",
    )
    .search_by(&["code", "name", f.norm.name()])
    .not_creatable()
    // `CITY_BUS_ORDER`: the point of the МР names the coefficient, not the code of the program
    .internal_codes()
    .data_of::<CoefficientKindData>()
    // Semantic groups: the point of the МР, where the coefficient acts and whether it acts on the
    // equipment are the coefficient itself; its limits are the norm-list `fuel.coefficient_bounds`
    // («Норми законодавства»).
    .facet("Підстава", &[f.edition.name()])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The seeded data: the point, the scope, the equipment and the document, in their order.
    #[test]
    fn the_seeded_data_keeps_its_json() {
        let k = CoefficientCode::Outside.kind();
        let v = serde_json::to_value(SeededKind {
            norm: k.norm,
            scope: k.scope.code(),
            applies_to_equipment: k.equipment,
            edition: EDITION,
        })
        .unwrap();
        let keys: Vec<&str> = v.as_object().unwrap().keys().map(String::as_str).collect();
        assert_eq!(keys, ["norm", "scope", "appliesToEquipment", "edition"]);
        assert_eq!(v["scope"], "OUTSIDE");
    }

    /// A bus takes the rows of «всіх інших автомобілів» (п. 3.2.1), a car those of cars.
    #[test]
    fn a_bus_is_one_of_the_other_vehicles() {
        assert!(fits(BoundVehicles::Other, Some(VehicleType::Bus)));
        assert!(!fits(BoundVehicles::Car, Some(VehicleType::Bus)));
        assert!(fits(BoundVehicles::Car, Some(VehicleType::Car)));
        assert!(fits(BoundVehicles::All, None));
    }
}
