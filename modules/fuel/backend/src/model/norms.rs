//! Dated norms of the module (norms of the legislation are data with a date of effect): the limits
//! of the norm of transport work (п. 1.3 of Норми № 43 from 16.02.2004, of the МР — a
//! recommendation — from 17.11.2023; the data file `norms/fuel.yaml`), read by the checks of the
//! norm order; on a date for which no document gives them they are «не діє». A limit ([`HwLimit`])
//! names its typed key of the norm ([`HwLimit::key`], a number read into [`PerHundredTkm`]): the
//! code of a parameter is never assembled from strings. The module declares the limits
//! ([`HwLimit::DEFS`], registered by `setup::seed`): `norms.list` describes them,
//! `norms.versions.set` checks the value is a number, and a parameter nobody declares is not
//! written (D11).

use engine::core_catalogs::VehicleFuel;
use engine::norms::NormDef;
use engine::norms::keys::{Norm, NotInForce, def};
use engine::prelude::*;
use kernel::Exact;

use crate::domain::norms::PerHundredTkm;

/// A limit of the norm of transport work, l / 100 t·km (МР п. 1.3), for a fuel, in a city or
/// outside it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HwLimit {
    Petrol,
    Diesel,
    PetrolOutside,
    DieselOutside,
}

impl HwLimit {
    /// Every limit, in the order of the seeding.
    pub const ALL: [HwLimit; 4] = [
        HwLimit::Petrol,
        HwLimit::Diesel,
        HwLimit::PetrolOutside,
        HwLimit::DieselOutside,
    ];

    /// The typed key of the dated norm of the limit.
    pub const fn key(self) -> Norm<Exact, NotInForce> {
        match self {
            HwLimit::Petrol => PETROL,
            HwLimit::Diesel => DIESEL,
            HwLimit::PetrolOutside => PETROL_OUTSIDE,
            HwLimit::DieselOutside => DIESEL_OUTSIDE,
        }
    }

    /// The code of the dated norm.
    pub const fn code(self) -> &'static str {
        self.key().code()
    }

    /// The descriptions of every limit, in the order of the seeding (`app.norm_defs`).
    pub const DEFS: [NormDef; 4] = engine::norms::in_group(
        engine::norms::NormGroup::Inventory,
        [
            HwLimit::Petrol.def(),
            HwLimit::Diesel.def(),
            HwLimit::PetrolOutside.def(),
            HwLimit::DieselOutside.def(),
        ],
    );

    /// The description of the parameter: a number, l / 100 t·km (the scale is not limited — the
    /// МР give one digit, a decision of the enterprise may give more).
    pub const fn def(self) -> NormDef {
        self.key().def()
    }

    /// The description of the parameter.
    pub const fn label(self) -> &'static str {
        self.def().label
    }

    /// The limit for a fuel in a city or `outside` it; `None` if the МР give no limit for the fuel
    /// (gas, electricity, a hybrid).
    pub fn of(fuel: VehicleFuel, outside: bool) -> Option<HwLimit> {
        match (fuel, outside) {
            (VehicleFuel::Petrol, false) => Some(HwLimit::Petrol),
            (VehicleFuel::Petrol, true) => Some(HwLimit::PetrolOutside),
            (VehicleFuel::Diesel, false) => Some(HwLimit::Diesel),
            (VehicleFuel::Diesel, true) => Some(HwLimit::DieselOutside),
            (
                VehicleFuel::Lpg
                | VehicleFuel::Cng
                | VehicleFuel::Electric
                | VehicleFuel::PetrolElectric
                | VehicleFuel::DieselElectric
                | VehicleFuel::PetrolGas
                | VehicleFuel::DieselGas,
                _,
            ) => None,
        }
    }

    /// The limit in force on a date with the document that gives it; `None` if no document gave a
    /// limit on the date: the general limits of Норми № 43 from 16.02.2004, the limits «за межами
    /// міста» only from 01.03.2012 (наказ Мінінфраструктури від 24.01.2012 № 36), none between the
    /// cancellation of Норми № 43 (02.11.2023, наказ Мінрозвитку № 1011) and the Методичні
    /// рекомендації (17.11.2023). A value that is not a number is an error in the norm of the
    /// legislation rather than «not in force», because otherwise the norm of the trip would
    /// silently lose its limit.
    pub fn on(self, ctx: &dyn engine::BoundedReads, date: Date) -> Result<Option<Limit>> {
        Ok(self
            .key()
            .version(ctx, date)?
            .map(|(value, version)| Limit {
                value: PerHundredTkm::new(value.decimal()),
                source: match (version.origin, version.status) {
                    (engine::norms::Origin::User, _) => LimitSource::Own,
                    (engine::norms::Origin::Builtin, engine::BasisKind::Clarification) => {
                        LimitSource::Recommendations
                    }
                    (
                        engine::norms::Origin::Builtin,
                        engine::BasisKind::Enacted | engine::BasisKind::Proposed,
                    ) => LimitSource::Act,
                },
            }))
    }

    /// The limit a norm of transport work in a city or `outside` it is checked against on `date`:
    /// before 01.03.2012 the editions of Норми № 43 had no separate limit «за межами міста», so the
    /// general limit of the fuel (п. 1.3 абз. 2: 2,0 / 1,3 л/100 т·км) applied to any norm Hw.
    /// `None` means there is no limit on the date and nothing to check.
    pub fn check_on(
        fuel: VehicleFuel,
        outside: bool,
        ctx: &dyn engine::BoundedReads,
        date: Date,
    ) -> Result<Option<Limit>> {
        let Some(limit) = HwLimit::of(fuel, outside) else {
            return Ok(None);
        };
        Ok(match limit.on(ctx, date)? {
            Some(l) => Some(l),
            None if outside => match HwLimit::of(fuel, false) {
                Some(general) => general.on(ctx, date)?,
                None => None,
            },
            None => None,
        })
    }
}

/// Which document gives a limit of the norm of transport work (the text of the warning names it).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LimitSource {
    /// Норми № 43 (наказ Мінтрансу від 10.02.1998 № 43), п. 1.3 — a normative act, till 01.11.2023.
    Act,
    /// Методичні рекомендації ДП «ДержавтотрансНДІпроект», п. 1.3 — a recommendation, from
    /// 17.11.2023 (the versions with the status «роз'яснення»).
    Recommendations,
    /// A version the accountant entered in «Норми законодавства».
    Own,
}

impl LimitSource {
    /// The document in the text of the warning.
    pub fn text(self) -> &'static str {
        match self {
            LimitSource::Act => "Норми № 43, п. 1.3",
            LimitSource::Recommendations => "МР п. 1.3, рекомендаційно",
            LimitSource::Own => "версія норми, введена в «Нормах законодавства»",
        }
    }
}

/// A limit of the norm of transport work on a date and the document that gives it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limit {
    pub value: PerHundredTkm,
    pub source: LimitSource,
}

/// A limit of the norm of transport work, l / 100 t·km: a number (no unit of the norms names litres
/// per 100 t·km). On a date for which no document gives it, it is «не діє» ([`HwLimit::on`]).
const fn limit(code: &'static str, label: &'static str) -> Norm<Exact, NotInForce> {
    Norm::number(def(code, label, engine::norms::NUMBER, None)).or_not_in_force()
}

const PETROL: Norm<Exact, NotInForce> = limit(
    "fuel.hw_max_petrol",
    "Гранична норма на транспортну роботу, бензин, л/100 ткм",
);
const DIESEL: Norm<Exact, NotInForce> = limit(
    "fuel.hw_max_diesel",
    "Гранична норма на транспортну роботу, дизельне паливо, л/100 ткм",
);
const PETROL_OUTSIDE: Norm<Exact, NotInForce> = limit(
    "fuel.hw_outside_max_petrol",
    "Гранична норма на транспортну роботу за межами міста, бензин, л/100 ткм",
);
const DIESEL_OUTSIDE: Norm<Exact, NotInForce> = limit(
    "fuel.hw_outside_max_diesel",
    "Гранична норма на транспортну роботу за межами міста, дизельне паливо, л/100 ткм",
);

/// The vehicles a row of [`COEFFICIENT_BOUNDS`] is for (п. 3.2.1: «для легкових автомобілів … для
/// всіх інших автомобілів»; a bus is one of «всіх інших»).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum BoundVehicles {
    /// Every vehicle.
    All,
    /// Passenger cars.
    Car,
    /// Every vehicle other than a passenger car (buses, trucks, special vehicles).
    Other,
}

/// A row of the norm-list [`COEFFICIENT_BOUNDS`]: the code of a coefficient, the vehicles, the
/// recommended limits «від» and «до» (in per cent, not negative: a decrease gives its magnitudes,
/// [`crate::domain::coefficients::Bounds::Decrease`]) and the text of the document shown with the
/// warning.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BoundRow {
    pub code: String,
    pub vehicles: BoundVehicles,
    /// Per cent (the text of a version keeps it as `"12"`); a decrease keeps its magnitude.
    pub from: kernel::Percent,
    pub to: kernel::Percent,
    pub text: String,
}

impl engine::norms::NormRow for BoundRow {
    const COLUMNS: &'static [engine::norms::NormColumn] = &[
        engine::norms::NormColumn {
            name: "code",
            label: "Код коефіцієнта",
            unit: engine::norms::NormUnit::Code,
        },
        engine::norms::NormColumn {
            name: "vehicles",
            label: "Транспортні засоби (ALL, CAR — легкові, OTHER — усі інші)",
            unit: engine::norms::NormUnit::Code,
        },
        engine::norms::NormColumn {
            name: "from",
            label: "Від, %",
            unit: engine::norms::NormUnit::Percent,
        },
        engine::norms::NormColumn {
            name: "to",
            label: "До, %",
            unit: engine::norms::NormUnit::Percent,
        },
        engine::norms::NormColumn {
            name: "text",
            label: "Рекомендовані значення (текст документа)",
            unit: engine::norms::NormUnit::Code,
        },
    ];
}

/// Norm: the limits of the correction coefficients of the fuel consumption norms, a list by the
/// version of the document (Норми № 43 розд. 3: from 16.02.2004 as amended by наказ № 99, from
/// 01.03.2012 as amended by наказ № 36; after their cancellation on 02.11.2023 the list is empty,
/// so there are no limits; Методичні рекомендації ДП «ДержавтотрансНДІпроект», ред. 1, розд. 3,
/// from 17.11.2023, a «роз'яснення», not a normative act). The limits are recommendations: a value
/// outside them gives a warning of the order (п. 3.5.8).
pub const COEFFICIENT_BOUNDS: engine::norms::NormList<BoundRow> = engine::norms::NormList::new(
    def(
        "fuel.coefficient_bounds",
        "Межі коригувальних коефіцієнтів норм витрат палива",
        engine::norms::NormKind::List,
        None,
    )
    .group(engine::norms::NormGroup::Inventory),
);

/// The description of [`COEFFICIENT_BOUNDS`] (registered by `setup::seed`).
pub const BOUND_DEFS: [NormDef; 1] = [COEFFICIENT_BOUNDS.def()];
