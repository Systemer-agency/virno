//! The module's catalogs: territorial communities with their councils' rates, objects of taxation
//! (land plots and real estate; passenger cars are in the section «Транспортний податок» of the
//! core's shared «Транспортні засоби»), the Ministry of Economy's list, pollutants, kinds of waste,
//! emission sources and water sources. They live in the engine's shared catalog tables; the module
//! has no SQL tables of its own. There is one file per catalog code; `common` holds the field
//! metadata and checks that several of them share.

pub mod common;
pub mod emission_source;
pub mod land_plot;
pub mod luxury_car_entry;
pub mod pollutant;
pub mod real_estate;
pub mod territorial_community;
pub mod waste_kind;
pub mod water_source;

pub use crate::extensions::vehicle::{TransportTaxOnVehicle, VEHICLE};
pub use emission_source::{EMISSION_SOURCE, EmissionSource, EmissionSourceData};
pub use land_plot::{LAND_PLOT, LandPlot, LandPlotData};
pub use luxury_car_entry::{LUXURY_ENTRY, LuxuryEntry, LuxuryEntryData};
pub use pollutant::{POLLUTANT, Pollutant, PollutantData};
pub use real_estate::{REAL_ESTATE, RealEstate, RealEstateData};
pub use territorial_community::{COMMUNITY, CommunityData, TerritorialCommunity};
pub use waste_kind::{WASTE_KIND, WasteKind, WasteKindData};
pub use water_source::{WATER_SOURCE, WaterSource, WaterSourceData};

use engine::app::{ItemRef, Menu};
use engine::core_catalogs::AddressInResponses;
use engine::prelude::*;

use super::MODULE;

/// The card of a fixed asset that an object of taxation may be kept as (`mod-assets`; the base card
/// is in the core).
pub use engine::assets::FIXED_ASSET;

/// A placement in the section of the module.
pub(crate) fn place(section_order: u32, group: &str, label: Option<&str>) -> Placement {
    let p = Placement::new(MODULE, group, section_order);
    match label {
        Some(l) => p.label(l),
        None => p,
    }
}

/// Registers the module's catalogs; what it adds to the core's cards (vehicles, taxes, fixed
/// assets) is in its extensions (`crate::extensions`).
///
/// Each catalog is set up in one chain on its handle: the invariants of its cards on their
/// structures (`engine::typed::CatalogInvariants`); the addresses of the objects are objects in the
/// responses of the API (`AddressInResponses` of the core).
pub fn register(m: &mut ModuleBuilder<'_>) {
    m.catalog(land_plot::LandPlotCatalog)
        .address_in_responses()
        .typed::<LandPlot>()
        .invariants();
    m.catalog(real_estate::RealEstateCatalog)
        .address_in_responses()
        .typed::<RealEstate>()
        .invariants();
    m.catalog(water_source::WaterSourceCatalog)
        .typed::<WaterSource>()
        .invariants();
    m.catalog(emission_source::emission_source_meta());
    m.catalog(territorial_community::CommunityCatalog)
        .typed::<TerritorialCommunity>()
        .invariants();
    m.catalog(luxury_car_entry::luxury_meta());
    m.catalog(pollutant::pollutant_meta())
        .typed::<Pollutant>()
        .invariants();
    m.catalog(waste_kind::waste_kind_meta());
    // Places the catalogs in the section of the module, because the metadata do not place the type.
    for (item, placement) in [
        (ItemRef::of::<LandPlot>(), place(10, "catalogs", None)),
        (ItemRef::of::<RealEstate>(), place(20, "catalogs", None)),
        (ItemRef::of::<WaterSource>(), place(40, "catalogs", None)),
        (ItemRef::of::<EmissionSource>(), place(50, "catalogs", None)),
        (
            ItemRef::of::<TerritorialCommunity>(),
            place(60, "catalogs", None),
        ),
        (ItemRef::of::<LuxuryEntry>(), place(70, "catalogs", None)),
        (ItemRef::of::<Pollutant>(), place(80, "catalogs", None)),
        (ItemRef::of::<WasteKind>(), place(90, "catalogs", None)),
    ] {
        m.menu(Menu::place(item, placement));
    }
}
