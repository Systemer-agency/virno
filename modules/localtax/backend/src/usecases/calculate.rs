//! `localtax.calculate {org, year, kind?, community?, month?}`: calculates the land payment, the
//! property tax and the transport tax by object without entries, as the lines of the returns, the
//! months and the quarters.

use engine::access::Perm;
use engine::notice::Notices;
use engine::prelude::*;
use engine::usecase::Access;
use engine::usecase::ErrorCode;
use schemars::JsonSchema;
use serde::Serialize;

use engine::typed::Ref;

use crate::model::catalogs::TerritorialCommunity;
use crate::model::objects::LandKind;
use crate::model::taxes::LocalTax;
use crate::queries::land::land_rows;
use crate::queries::property::property_rows;
use crate::queries::transport::transport_rows;

engine::input! {
    #[derive(Debug)]
    pub struct CalculateInput {
        org: ["required", "uuid"],
        year: ["required", "positive_integer"],
        kind: {"one_of": CalcKind},
        community: "uuid",
        month: "period",
    }
}

/// The taxes the method calculates (`kind`; all three without it): the two kinds of the land
/// payment ([`LandKind`]), the property tax and the transport tax.
#[derive(Debug, Clone, Copy, PartialEq, Eq, engine::CodeEnum)]
pub enum CalcKind {
    #[value(code = LandKind::Tax.code(), label = LandKind::Tax.label())]
    LandTax,
    #[value(code = LandKind::Rent.code(), label = LandKind::Rent.label())]
    LandRent,
    #[value(code = "PROPERTY_TAX", label = "Податок на нерухоме майно")]
    PropertyTax,
    #[value(code = "TRANSPORT_TAX", label = "Транспортний податок")]
    TransportTax,
}

impl CalcKind {
    /// The kind of land payment; `None` if not land.
    fn land(self) -> Option<LandKind> {
        match self {
            CalcKind::LandTax => Some(LandKind::Tax),
            CalcKind::LandRent => Some(LandKind::Rent),
            CalcKind::PropertyTax | CalcKind::TransportTax => None,
        }
    }
}

#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "LocalTaxCalcRow")]
pub struct CalcRow {
    pub object: Id,
    pub name: String,
    /// `land_tax`, `land_rent`, `property_tax_res`, `property_tax_nonres`, `transport_tax`.
    pub tax: String,
    pub community: Id,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cadastral_number: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub registry_number: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vin: Option<String>,
    /// НГО of a unit of area of the year (land).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<Decimal>")]
    pub ngo: Option<kernel::Exact>,
    /// `index`, `extract`, `arable`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ngo_source: Option<String>,
    /// To pay for the year.
    pub annual: Amount,
    pub months: Vec<Amount>,
    pub quarters: Vec<Amount>,
    /// The accrual for the requested month (`month`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub month_amount: Option<Amount>,
}

#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "LocalTaxCalculation")]
pub struct CalcOutput {
    pub rows: Vec<CalcRow>,
    pub total: Amount,
    /// The objects that cannot be calculated and the years the program does not compute: the
    /// notices of the catalogue `localtax`.
    #[serde(default, skip_serializing_if = "Notices::is_empty")]
    pub problems: Notices,
}

pub struct Calculate;

impl CalcRow {
    fn new(object: Id, name: &str, tax: &str, community: Ref<TerritorialCommunity>) -> Self {
        CalcRow {
            object,
            name: name.to_string(),
            tax: tax.to_string(),
            community: community.id(),
            cadastral_number: None,
            registry_number: None,
            vin: None,
            ngo: None,
            ngo_source: None,
            annual: Amount::ZERO,
            months: Vec::new(),
            quarters: Vec::new(),
            month_amount: None,
        }
    }
}

fn quarters(months: &[Amount; 12]) -> Vec<Amount> {
    (0..4)
        .map(|q| {
            months[q * 3..q * 3 + 3]
                .iter()
                .fold(Amount::ZERO, |a, m| a + *m)
        })
        .collect()
}

impl Query for Calculate {
    const NAME: &'static str = "localtax.calculate";
    /// The data of the calculation reports, by kind of tax (`Switch`): «Розрахунок плати за землю»
    /// for land, «Розрахунок податку на нерухоме майно» for property, «Розрахунок транспортного
    /// податку» for transport; all three without `kind`.
    const ACCESS: Access = Access::switch(
        "kind",
        &[
            (
                Some(CalcKind::LandTax.code()),
                &[Perm::report("localtax.land_calc")],
            ),
            (
                Some(CalcKind::LandRent.code()),
                &[Perm::report("localtax.land_calc")],
            ),
            (
                Some(CalcKind::PropertyTax.code()),
                &[Perm::report("localtax.property_calc")],
            ),
            (
                Some(CalcKind::TransportTax.code()),
                &[Perm::report("localtax.transport_calc")],
            ),
        ],
    );
    const DESCRIPTION: &'static str = "Розрахунок плати за землю, податку на майно і транспортного податку за об'єктами без проводок";
    const DETAILS: &'static str = "Розрахунок плати за землю, податку на майно і транспортного податку за об'єктами без проводок: рядки декларацій, місяці, квартали.";
    const LABELS: &'static [(&'static str, &'static str)] = &[
        ("year", "Рік"),
        ("kind", "Вид податку"),
        ("community", "Територіальна громада"),
        ("month", "Місяць"),
    ];
    /// An unknown organization or community; a norm of the legislation not set on the date.
    const ERRORS: &'static [ErrorCode] = &[ErrorCode::NotFound, ErrorCode::Business];
    type Speed = engine::usecase::SlowOnLargeData;
    type Input = CalculateInput;
    type Output = CalcOutput;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, input: CalculateInput, ctx: &engine::ReadCtx<'_>) -> Result<CalcOutput> {
        super::require_org(ctx, &input.org)?;
        let year = super::year(input.year)?;
        let community = input.community.map(|c| Ref::new(*c));
        let kind = input.kind.map(|k| k.get());
        let month = input.month.map(|m| *m);
        if let Some(m) = month
            && m.year_of() != year
        {
            return Err(Error::field(
                "month",
                "Місяць має належати до року розрахунку",
            ));
        }
        let pick = |m: &[Amount; 12]| month.map(|p| m[usize::from(p.month_of().index0())]);
        let mut rows = Vec::new();
        let mut problems = Notices::default();
        // `Some(None)` means every kind of the land payment, `None` means not land.
        let land_kind = match kind {
            None => Some(None),
            Some(k) => k.land().map(Some),
        };
        if let Some(k) = land_kind {
            let (plots, p) = land_rows(ctx, &input.org, year, community, k)?;
            problems.extend(p);
            for y in plots {
                rows.push(CalcRow {
                    cadastral_number: Some(y.plot.cadastral.clone()),
                    ngo: Some(y.ngo.per_unit),
                    ngo_source: Some(y.ngo.source.code().to_string()),
                    annual: y.total,
                    months: y.months.to_vec(),
                    quarters: quarters(&y.months),
                    month_amount: pick(&y.months),
                    ..CalcRow::new(
                        y.plot.id.id(),
                        &y.plot.name,
                        y.kind.tax().code(),
                        y.plot.community,
                    )
                });
            }
        }
        if matches!(kind, None | Some(CalcKind::PropertyTax)) {
            let (estates, p) = property_rows(ctx, &input.org, year, community)?;
            problems.extend(p);
            for y in estates {
                rows.push(CalcRow {
                    registry_number: Some(y.estate.registry_number.clone()),
                    annual: y.due,
                    months: y.months.to_vec(),
                    quarters: y.quarters.to_vec(),
                    month_amount: pick(&y.months),
                    ..CalcRow::new(
                        y.estate.id.id(),
                        &y.estate.name,
                        y.estate.tax().code(),
                        y.estate.community,
                    )
                });
            }
        }
        if matches!(kind, None | Some(CalcKind::TransportTax)) {
            let (cars, p) = transport_rows(ctx, &input.org, year, community)?;
            problems.extend(p);
            for y in cars {
                rows.push(CalcRow {
                    vin: Some(y.car.vin.clone()),
                    annual: y.annual,
                    months: y.months.to_vec(),
                    quarters: y.quarters.to_vec(),
                    month_amount: pick(&y.months),
                    ..CalcRow::new(
                        y.car.id.id(),
                        &y.car.name,
                        LocalTax::Transport.code(),
                        y.car.community,
                    )
                });
            }
        }
        let total = rows.iter().fold(Amount::ZERO, |a, r| a + r.annual);
        Ok(CalcOutput {
            rows,
            total,
            problems,
        })
    }
}
