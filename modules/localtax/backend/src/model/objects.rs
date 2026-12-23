//! Typed views of the module's catalog items, read from the card structures (`model::catalogs`): a
//! community with its council's rates, a land plot, an object of real estate and a passenger car. A
//! view holds what the calculation needs: blanks are resolved (an empty share means the whole
//! object, an empty expense account means 92) and references are typed.

use chrono::NaiveDate;
use engine::assets::FixedAsset;
use engine::core_catalogs::{Vehicle, VehicleData, VehicleFuel};
use engine::prelude::*;
use engine::typed::{FieldEnum, Ref};
use kernel::{Exact, Katottg, Percent, Share, Year};

use super::catalogs::common::RELIEFS;
use super::catalogs::land_plot::{LandExemption, NGO_BY_YEAR, NgoUnit};
use super::catalogs::real_estate::DwellingKind;
use super::catalogs::territorial_community::{LAND_RATES, PROPERTY_RATES};
use super::catalogs::{
    COMMUNITY, CommunityData, LAND_PLOT, LandPlot, LandPlotData, REAL_ESTATE, RealEstate,
    RealEstateData, TerritorialCommunity, TransportTaxOnVehicle, VEHICLE,
};
use super::expense::Expense;
use super::taxes::LocalTax;
use crate::domain::units::{Hectares, SquareMeters, Valuation};
use crate::extensions::vehicle::{self, LUXURY_LIST};

pub use super::catalogs::land_plot::RightKind;

/// A rate of the land payment set by the council.
#[derive(Debug, Clone, PartialEq)]
pub struct LandRate {
    pub valid_from: NaiveDate,
    /// КВЦПЗ code `хх.хх` or the section `хх`.
    pub purpose: String,
    /// `None` means every kind of right.
    pub right_kind: Option<RightKind>,
    pub with_ngo: bool,
    /// % НГО.
    pub rate: Percent,
    pub decision: String,
}

/// A rate of the property tax, % of the minimum wage on 1 January (пп. 266.5.1 ПКУ).
#[derive(Debug, Clone, PartialEq)]
pub struct PropertyRate {
    pub valid_from: NaiveDate,
    /// A class or group of classes of НК 018:2023 (a prefix of the object's class).
    pub object_type: String,
    pub residential: bool,
    pub rate: Percent,
}

/// A territorial community.
#[derive(Debug, Clone)]
pub struct Community {
    pub id: Ref<TerritorialCommunity>,
    pub name: String,
    pub katottg: Katottg,
    /// The tax office of the declarations (`taxOffice`).
    pub tax_office: Option<Ref<engine::core_catalogs::TaxOfficeCatalog>>,
    pub land_rates: Vec<LandRate>,
    pub property_rates: Vec<PropertyRate>,
    pub budget_iban: String,
}

impl Community {
    pub fn from_item(item: &CatalogItem) -> Result<Self> {
        let d = item.data_draft::<CommunityData>().strict()?;
        let mut land_rates = Vec::new();
        for r in LAND_RATES.drafts(&item.data)? {
            let (Some(valid_from), Some(rate)) = (r.valid_from, r.rate) else {
                continue;
            };
            land_rates.push(LandRate {
                valid_from,
                // saturate: a row without a purpose matches none
                purpose: r.purpose.unwrap_or_default().trim().to_string(),
                right_kind: r.right_kind,
                with_ngo: r.with_ngo != Some(false),
                rate,
                // saturate: a blank council decision stays blank
                decision: r.decision.unwrap_or_default(),
            });
        }
        let mut property_rates = Vec::new();
        for r in PROPERTY_RATES.drafts(&item.data)? {
            let (Some(valid_from), Some(rate)) = (r.valid_from, r.rate) else {
                continue;
            };
            property_rates.push(PropertyRate {
                valid_from,
                // saturate: a row without a class matches none
                object_type: r.object_type.unwrap_or_default().trim().to_string(),
                residential: r.residential == Some(true),
                rate,
            });
        }
        let f = CommunityData::F;
        Ok(Community {
            id: Ref::new(item.id),
            name: item.name.clone(),
            katottg: d.katottg.ok_or_else(|| {
                Error::field(
                    f.katottg.name(),
                    format!("Не заповнено поле «{}»", f.katottg.label()),
                )
            })?,
            tax_office: d.tax_office,
            land_rates,
            property_rates,
            // saturate: a blank budget account stays blank; the payment order asks for it
            budget_iban: d.budget_iban.unwrap_or_default().trim().to_string(),
        })
    }

    pub fn load(ctx: &dyn PostingReads, id: &Id) -> Result<Self> {
        Self::from_item(&ctx.catalog_item_of(COMMUNITY, id)?)
    }

    /// The land rate for a plot of `purpose` and the kind of right `right` on `date`. A row with
    /// the full code beats a row for the section, a row for that kind of right beats a row for all
    /// kinds, and then the latest decision wins.
    pub fn land_rate(
        &self,
        purpose: &str,
        right: RightKind,
        with_ngo: bool,
        date: NaiveDate,
    ) -> Option<&LandRate> {
        // saturate: a purpose shorter than its section has none
        let section = purpose.get(..2).unwrap_or_default();
        self.land_rates
            .iter()
            .filter(|r| r.valid_from <= date && r.with_ngo == with_ngo)
            .filter(|r| r.purpose == purpose || r.purpose == section)
            .filter(|r| r.right_kind.is_none_or(|k| k == right))
            .max_by_key(|r| (r.purpose == purpose, r.right_kind.is_some(), r.valid_from))
    }

    /// The property rate for a class on `date`: the longest matching prefix of the class, then
    /// the latest decision.
    pub fn property_rate(
        &self,
        class: &str,
        residential: bool,
        date: NaiveDate,
    ) -> Option<&PropertyRate> {
        self.property_rates
            .iter()
            .filter(|r| r.valid_from <= date && r.residential == residential)
            .filter(|r| !r.object_type.is_empty() && class.starts_with(&r.object_type))
            .max_by_key(|r| (r.object_type.len(), r.valid_from))
    }
}

/// A relief (`reliefs`).
#[derive(Debug, Clone, PartialEq)]
pub struct Relief {
    pub from: NaiveDate,
    pub to: Option<NaiveDate>,
    pub code: String,
    pub percent: Percent,
    pub basis: String,
}

fn reliefs(d: &Row) -> Result<Vec<Relief>> {
    let mut out = Vec::new();
    for r in RELIEFS.drafts(d)? {
        let (Some(from), Some(percent)) = (r.from, r.percent) else {
            continue;
        };
        out.push(Relief {
            from,
            to: r.to,
            // saturate: a row without a code matches none
            code: r.code.unwrap_or_default().trim().to_string(),
            percent,
            // saturate: a blank relief basis stays blank
            basis: r.basis.unwrap_or_default(),
        });
    }
    Ok(out)
}

/// The required field `field` of a card read as a draft: «Не заповнено поле «…»» when blank.
fn required<T>(value: Option<T>, name: &str, label: &str) -> Result<T> {
    value.ok_or_else(|| Error::field(name, format!("Не заповнено поле «{label}»")))
}

/// The area of a land plot: in hectares outside a settlement, in square metres inside
/// (примітка 15 до форми J0602008).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlotArea {
    pub ha: Option<Hectares>,
    pub sqm: Option<SquareMeters>,
}

/// A land plot.
#[derive(Debug, Clone)]
pub struct Plot {
    pub id: Ref<LandPlot>,
    pub name: String,
    pub community: Ref<TerritorialCommunity>,
    pub katottg: Option<Katottg>,
    pub address: String,
    pub cadastral: String,
    pub purpose: String,
    pub right: RightKind,
    pub right_document: String,
    pub right_doc_number: String,
    pub right_date: NaiveDate,
    pub right_reg_number: String,
    pub right_end: Option<NaiveDate>,
    pub area: PlotArea,
    /// `true`: the НГО is per hectare.
    pub ngo_per_ha: bool,
    pub ngo_per_unit: Option<Valuation>,
    pub ngo_year: Option<Year>,
    pub arable_ngo: Option<Valuation>,
    /// The arable land within the plot's area (its share sets the МПЗ floor, п. 74 підрозд. 10
    /// розд. XX ПКУ).
    pub arable_area: Option<Hectares>,
    /// The plot is on a territory of possible hostilities from the list of territories of
    /// hostilities or occupied ones: the МПЗ floor does not apply to it (п. 74 підрозд. 10 розд. XX
    /// ПКУ, абз. 2).
    pub possible_hostilities: bool,
    pub ngo_by_year: Vec<(Year, Valuation)>,
    pub lease_contract_date: Option<NaiveDate>,
    pub lease_contract_number: String,
    /// The rent of the contract, % НГО.
    pub lease_rate: Option<Percent>,
    pub lease_annual: Option<Amount>,
    pub lease_end: Option<NaiveDate>,
    pub expense: Expense,
    pub reliefs: Vec<Relief>,
    pub exemption: Option<LandExemption>,
    pub asset: Option<Ref<FixedAsset>>,
}

impl Plot {
    pub fn from_item(item: &CatalogItem) -> Result<Self> {
        let f = LandPlotData::F;
        let d = item.data_draft::<LandPlotData>().strict()?;
        let mut ngo_by_year = Vec::new();
        for r in NGO_BY_YEAR.drafts(&item.data)? {
            if let (Some(y), Some(v)) = (r.year, r.ngo_per_unit) {
                ngo_by_year.push((y, v));
            }
        }
        // saturate: a blank part of the text is left out
        let text = |s: Option<String>| s.unwrap_or_default().trim().to_string();
        Ok(Plot {
            id: Ref::new(item.id),
            name: item.name.clone(),
            community: required(d.community, f.community.name(), f.community.label())?,
            katottg: d.katottg,
            address: d
                .address
                .map(|a| a.presentation().trim().to_string())
                // saturate: a blank card address stays blank
                .unwrap_or_default(),
            cadastral: text(d.cadastral_number),
            purpose: text(d.purpose),
            // The card requires the kind of right: ownership and use are taxed by different rules
            // (ПКУ ст. 269, 288), so a blank kind does not mean an owned plot.
            right: required(d.right_kind, f.right_kind.name(), f.right_kind.label())?,
            // saturate: a blank right document stays blank
            right_document: d.right_document.unwrap_or_default(),
            right_doc_number: text(d.right_doc_number),
            right_date: required(d.right_date, f.right_date.name(), f.right_date.label())?,
            right_reg_number: text(d.right_reg_number),
            right_end: d.right_end_date,
            area: PlotArea {
                ha: d.area_ha,
                sqm: d.area_sqm,
            },
            ngo_per_ha: d.ngo_unit == Some(NgoUnit::Ha),
            ngo_per_unit: d.ngo_per_unit,
            ngo_year: d.ngo_year,
            arable_ngo: d.arable_ngo_per_ha,
            arable_area: d.arable_area_ha,
            possible_hostilities: d.possible_hostilities == Some(true),
            ngo_by_year,
            lease_contract_date: d.lease_contract_date,
            lease_contract_number: text(d.lease_contract_number),
            lease_rate: d.lease_rate,
            lease_annual: d.lease_annual,
            lease_end: d.lease_end_date,
            expense: Expense::of_address(d.expense.as_ref(), None)?,
            reliefs: reliefs(&item.data)?,
            exemption: d.exemption,
            asset: d.asset,
        })
    }

    /// The plot is not taxed (ст. 282, 283 ПКУ).
    pub fn exempt(&self) -> bool {
        self.exemption.is_some()
    }

    /// Land tax (owner, permanent user, owner of a share) or rent (lessee).
    pub fn kind(&self) -> LandKind {
        match self.right {
            RightKind::Lease => LandKind::Rent,
            RightKind::Ownership | RightKind::PermanentUse | RightKind::Share => LandKind::Tax,
        }
    }

    /// Whether the plot has its own НГО (otherwise the rate is applied to the НГО of a hectare of
    /// arable land of the region, ст. 277 ПКУ).
    pub fn has_ngo(&self) -> bool {
        self.ngo_per_unit.is_some() || !self.ngo_by_year.is_empty()
    }

    /// КВЦПЗ section 01 — agricultural land (сільськогосподарські угіддя, МПЗ).
    pub fn is_agricultural(&self) -> bool {
        self.purpose.starts_with("01.")
    }

    /// The area of the card as entered: in hectares or in square metres (for the reports).
    pub fn area_as_entered(&self) -> Exact {
        self.area
            .ha
            .map(Hectares::value)
            .or(self.area.sqm.map(SquareMeters::value))
            // saturate: a plot without an area has none
            .unwrap_or_default()
    }
}

/// The council's land tax rate for a plot on a date: the rate for owners of the same purpose (for
/// comparing a rent with the tax, пп. 288.5.1 ПКУ).
pub fn land_tax_rate_for(
    ctx: &dyn engine::BoundedReads,
    plot: &Plot,
    date: NaiveDate,
) -> Result<Option<Percent>> {
    let Some(c) = ctx.catalog_item_opt(&plot.community.id())? else {
        return Ok(None);
    };
    let c = Community::from_item(&c)?;
    Ok(
        c.land_rate(&plot.purpose, RightKind::Ownership, plot.has_ngo(), date)
            .map(|r| r.rate),
    )
}

/// Land tax or rent for state and communal land (two kinds of the land payment, ст. 269 ПКУ):
/// the enumeration of the parameter `kind` of the report (`LAND_TAX`, `LAND_RENT`).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum LandKind {
    #[value(code = "LAND_TAX", label = "Земельний податок")]
    Tax,
    #[value(code = "LAND_RENT", label = "Орендна плата")]
    Rent,
}

impl LandKind {
    /// This kind's tax (catalog `tax`).
    pub fn tax(self) -> LocalTax {
        match self {
            LandKind::Tax => LocalTax::LandTax,
            LandKind::Rent => LocalTax::LandRent,
        }
    }

    /// The expense item of the kind.
    pub fn expense(self) -> super::taxes::TaxExpense {
        match self {
            LandKind::Tax => super::taxes::TaxExpense::LandTax,
            LandKind::Rent => super::taxes::TaxExpense::LandRent,
        }
    }
}

/// An object of real estate.
#[derive(Debug, Clone)]
pub struct Estate {
    pub id: Ref<RealEstate>,
    pub name: String,
    pub community: Ref<TerritorialCommunity>,
    pub katottg: Option<Katottg>,
    pub address: String,
    pub class: String,
    pub residential: bool,
    /// `true`: a house (surcharge above 500 м²); `false`: an apartment (300 м²).
    pub house: bool,
    pub registry_number: String,
    pub owned_from: NaiveDate,
    pub owned_to: Option<NaiveDate>,
    pub total_area: SquareMeters,
    /// Share text as entered (`1/2`) and its value.
    pub share_text: String,
    pub share: Share,
    pub exempt: bool,
    pub expense: Expense,
    pub reliefs: Vec<Relief>,
    pub asset: Option<Ref<FixedAsset>>,
}

impl Estate {
    pub fn from_item(item: &CatalogItem) -> Result<Self> {
        let f = RealEstateData::F;
        let d = item.data_draft::<RealEstateData>().strict()?;
        let share_text = match d.share.as_deref().map(str::trim) {
            None | Some("") => super::catalogs::real_estate::WHOLE_SHARE.to_string(),
            Some(s) => s.to_string(),
        };
        // The card checks the share (the invariants of `RealEstate`): a malformed one is an error.
        let share = Share::parse_ratio(&share_text)
            .map_err(|e| Error::field(format!("data.{}", f.share.name()), e.to_string()))?;
        // saturate: a blank card class stays blank: no rate matches it
        let class = d.object_type.unwrap_or_default().trim().to_string();
        let house = match d.dwelling_kind {
            Some(DwellingKind::House) => true,
            Some(DwellingKind::Apartment) => false,
            // 111x: «одноквартирні житлові будинки» (НК 018:2023).
            None => class.starts_with("111"),
        };
        // saturate: a blank part of the text is left out
        let text = |s: Option<String>| s.unwrap_or_default().trim().to_string();
        Ok(Estate {
            id: Ref::new(item.id),
            name: item.name.clone(),
            community: required(d.community, f.community.name(), f.community.label())?,
            katottg: d.katottg,
            address: d
                .address
                .map(|a| a.presentation().trim().to_string())
                // saturate: a blank card address stays blank
                .unwrap_or_default(),
            class,
            residential: d.residential == Some(true),
            house,
            registry_number: text(d.registry_number),
            owned_from: required(d.owned_from, f.owned_from.name(), f.owned_from.label())?,
            owned_to: d.owned_to,
            // saturate: a blank total area on a card counts as none: no tax
            total_area: d.total_area.unwrap_or_default(),
            share_text,
            share,
            exempt: d.exemption.is_some(),
            expense: Expense::of_address(d.expense.as_ref(), None)?,
            reliefs: reliefs(&item.data)?,
            asset: d.asset,
        })
    }

    /// The tax: residential or non-residential real estate (different budget codes).
    pub fn tax(&self) -> LocalTax {
        if self.residential {
            LocalTax::PropertyResidential
        } else {
            LocalTax::PropertyNonResidential
        }
    }
}

/// A passenger car kept for the transport tax (the section «Транспортний податок» of the shared
/// vehicle card).
#[derive(Debug, Clone)]
pub struct Car {
    pub id: Ref<Vehicle>,
    pub name: String,
    pub vin: String,
    pub brand: String,
    pub model: String,
    /// Month of manufacture (`manufactureYear` and `manufactureMonth` of the card).
    pub manufactured: Period,
    /// `fuelType` of the card.
    pub fuel: Option<VehicleFuel>,
    pub engine_cc: Option<i64>,
    pub registered_on: NaiveDate,
    pub deregistered_on: Option<NaiveDate>,
    pub community: Ref<TerritorialCommunity>,
    pub expense: Expense,
    /// Years for which the car is marked «є в переліку Мінекономіки» and those marked «немає».
    pub listed: Vec<(i32, bool)>,
    pub asset: Option<Ref<FixedAsset>>,
}

impl Car {
    pub fn from_item(item: &CatalogItem) -> Result<Self> {
        let t = TransportTaxOnVehicle::F;
        let card = item.data_draft::<VehicleData>().strict()?;
        let ext = item.data_draft::<TransportTaxOnVehicle>().strict()?;
        let mut listed = Vec::new();
        for r in LUXURY_LIST.drafts(&item.data)? {
            if let Some(y) = r.year {
                listed.push((y.get(), r.listed == Some(true)));
            }
        }
        let month = || {
            Error::field(
                format!("data.{}", t.manufacture_month.name()),
                "Вкажіть рік і місяць виготовлення",
            )
        };
        let year = card.manufacture_year.ok_or_else(month)?;
        let mon = ext.manufacture_month.ok_or_else(month)?;
        let manufactured = Period::new(i32::try_from(year).map_err(|_| month())?, mon.get())
            .map_err(|_| month())?;
        // saturate: a blank part of the text is left out
        let text = |s: Option<String>| s.unwrap_or_default().trim().to_string();
        Ok(Car {
            id: Ref::new(item.id),
            name: item.name.clone(),
            vin: text(card.vin),
            brand: text(card.brand),
            model: text(card.model),
            manufactured,
            fuel: card.fuel_type,
            engine_cc: card.engine_cc,
            registered_on: required(
                ext.registered_on,
                t.registered_on.name(),
                t.registered_on.label(),
            )?,
            deregistered_on: ext.deregistered_on,
            community: required(ext.community, t.community.name(), t.community.label())?,
            // The vehicle's cost address with the tax expense item from the card (the address's own
            // item is for fuel).
            expense: Expense::of_address(card.expense.as_ref(), Some(ext.tax_expense_item))?,
            listed,
            asset: card.asset,
        })
    }

    /// The explicit mark for `year`: `Some(true)` is on the list, `Some(false)` was checked and is
    /// not on it, `None` was not checked.
    pub fn listed_in(&self, year: i32) -> Option<bool> {
        self.listed
            .iter()
            .find(|(y, _)| *y == year)
            .map(|(_, l)| *l)
    }

    /// The fuel code for column 6 of J0303604.
    pub fn fuel_code(&self) -> Option<u32> {
        self.fuel.map(vehicle::declaration_fuel_code)
    }
}

/// The objects of an organization (not deleted).
pub fn plots(ctx: &dyn PostingReads, org: &Id) -> Result<Vec<Plot>> {
    by_code(ctx.catalog_items(LAND_PLOT, Some(org))?)
        .iter()
        .map(Plot::from_item)
        .collect()
}

pub fn estates(ctx: &dyn PostingReads, org: &Id) -> Result<Vec<Estate>> {
    by_code(ctx.catalog_items(REAL_ESTATE, Some(org))?)
        .iter()
        .map(Estate::from_item)
        .collect()
}

/// The passenger cars of the organization kept for the transport tax (`transportTax`); the
/// other vehicles of the shared catalog (trucks, cars kept only for waybills) are not objects.
pub fn cars(ctx: &dyn PostingReads, org: &Id) -> Result<Vec<Car>> {
    let mut out = Vec::new();
    for i in by_code(ctx.catalog_items(VEHICLE, Some(org))?).iter() {
        if vehicle::is_tax_object(&i.data)? {
            out.push(Car::from_item(i)?);
        }
    }
    Ok(out)
}

/// Items in the order they were entered (by code), as the rows of the declarations.
fn by_code(mut items: Vec<CatalogItem>) -> Vec<CatalogItem> {
    items.sort_by_cached_key(|i| (i.code.clone(), engine::catalog::uk_sort_key(&i.name)));
    items
}
