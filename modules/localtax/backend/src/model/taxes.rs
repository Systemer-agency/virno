//! The module's taxes ([`LocalTax`]): items of the core catalog `tax` seeded by `setup::seed`, each
//! with its code, name, budget classification code and label for an entry's description; and the
//! module's expense items ([`TaxExpense`]). These are predefined items (1С «Предопределенные»):
//! code finds them by the item's stable code, never by a code string written where they are used.

use engine::core_catalogs::Predefined;
use engine::kinds::{ExpenseItem, Tax};
use engine::prelude::*;
use engine::typed::Kind;

/// A tax of the module.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum LocalTax {
    LandTax,
    LandRent,
    PropertyResidential,
    PropertyNonResidential,
    Transport,
    Eco,
    EcoCo2,
    WaterRent,
    EcoDischarge,
    EcoWaste,
    EcoRadioactive,
}

impl LocalTax {
    /// Every tax of the module, in the order of the seeder.
    pub const ALL: [LocalTax; 11] = [
        LocalTax::LandTax,
        LocalTax::LandRent,
        LocalTax::PropertyResidential,
        LocalTax::PropertyNonResidential,
        LocalTax::Transport,
        LocalTax::Eco,
        LocalTax::EcoCo2,
        LocalTax::WaterRent,
        LocalTax::EcoDischarge,
        LocalTax::EcoWaste,
        LocalTax::EcoRadioactive,
    ];

    /// The stable code of the `tax` catalog item.
    pub const fn code(self) -> &'static str {
        self.predefined().code()
    }

    /// The predefined item of the catalog `tax` the module seeds.
    pub const fn predefined(self) -> Predefined<Tax> {
        Predefined::new(match self {
            LocalTax::LandTax => "land_tax",
            LocalTax::LandRent => "land_rent",
            LocalTax::PropertyResidential => "property_tax_res",
            LocalTax::PropertyNonResidential => "property_tax_nonres",
            LocalTax::Transport => "transport_tax",
            LocalTax::Eco => "eco_tax",
            LocalTax::EcoCo2 => "eco_tax_co2",
            LocalTax::WaterRent => "water_rent",
            LocalTax::EcoDischarge => "eco_tax_discharge",
            LocalTax::EcoWaste => "eco_tax_waste",
            LocalTax::EcoRadioactive => "eco_tax_radioactive",
        })
    }

    /// The tax's label for an entry's description.
    pub const fn label(self) -> &'static str {
        match self {
            LocalTax::LandTax => "Земельний податок",
            LocalTax::LandRent => "Орендна плата за землю",
            LocalTax::PropertyResidential => "Податок на нерухоме майно (житлова)",
            LocalTax::PropertyNonResidential => "Податок на нерухоме майно (нежитлова)",
            LocalTax::Transport => "Транспортний податок",
            LocalTax::Eco => "Екологічний податок",
            LocalTax::EcoCo2 => "Екологічний податок (двоокис вуглецю)",
            LocalTax::WaterRent => "Рентна плата за спеціальне використання води",
            LocalTax::EcoDischarge => "Екологічний податок (скиди у водні об'єкти)",
            LocalTax::EcoWaste => "Екологічний податок (розміщення відходів)",
            LocalTax::EcoRadioactive => "Екологічний податок (радіоактивні відходи)",
        }
    }

    /// The name of the item the seeder creates.
    pub const fn name(self) -> &'static str {
        match self {
            LocalTax::LandTax => "Земельний податок",
            LocalTax::LandRent => "Орендна плата за землю",
            LocalTax::PropertyResidential => "Податок на нерухоме майно (житлова нерухомість)",
            LocalTax::PropertyNonResidential => "Податок на нерухоме майно (нежитлова нерухомість)",
            LocalTax::Transport => "Транспортний податок",
            LocalTax::Eco => "Екологічний податок (викиди стаціонарними джерелами)",
            LocalTax::EcoCo2 => "Екологічний податок (викиди двоокису вуглецю)",
            LocalTax::WaterRent => "Рентна плата за спеціальне використання води",
            LocalTax::EcoDischarge => {
                "Екологічний податок (скиди забруднюючих речовин у водні об'єкти)"
            }
            LocalTax::EcoWaste => "Екологічний податок (розміщення відходів)",
            LocalTax::EcoRadioactive => "Екологічний податок (утворення радіоактивних відходів)",
        }
    }

    /// The budget classification code (Класифікація доходів бюджету, наказ МФУ від 14.01.2011
    /// № 11, ред. від 08.07.2026 — zakon.rada.gov.ua/rada/show/v0011201-11).
    pub const fn budget_code(self) -> &'static str {
        match self {
            LocalTax::LandTax => "18010500",
            LocalTax::LandRent => "18010600",
            LocalTax::PropertyResidential => "18010100",
            LocalTax::PropertyNonResidential => "18010400",
            LocalTax::Transport => "18011100",
            LocalTax::Eco => "19010100",
            LocalTax::EcoCo2 => "19011000",
            LocalTax::WaterRent => "13020100",
            LocalTax::EcoDischarge => "19010200",
            LocalTax::EcoWaste => "19010300",
            // Generation of radioactive waste, п. 249.7 ПКУ. The code under наказ № 11 is
            // (unverified): the classification page answered 403, so the code comes from the list
            // of the 1901xxxx groups.
            LocalTax::EcoRadioactive => "19010600",
        }
    }

    /// Whether the tax is paid to the budget of the object's community (`local` of the catalog
    /// `tax`, written by the seeder).
    pub const fn local(self) -> bool {
        match self {
            LocalTax::LandTax
            | LocalTax::LandRent
            | LocalTax::PropertyResidential
            | LocalTax::PropertyNonResidential
            | LocalTax::Transport => true,
            LocalTax::Eco
            | LocalTax::EcoCo2
            | LocalTax::WaterRent
            | LocalTax::EcoDischarge
            | LocalTax::EcoWaste
            | LocalTax::EcoRadioactive => false,
        }
    }

    /// The `tax` catalog item; if the database has none, an error that names the code.
    pub fn item<C: PostingReads + ?Sized>(self, ctx: &C) -> Result<CatalogItem> {
        ctx.require_catalog_by_code(Tax::CODE, self.code())
    }
}

/// A module expense item: the default expense of a tax accrual.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TaxExpense {
    LandTax,
    LandRent,
    PropertyTax,
    TransportTax,
    EcoTax,
    WaterRent,
}

impl TaxExpense {
    /// Every expense item of the module, in the order of the seeder.
    pub const ALL: [TaxExpense; 6] = [
        TaxExpense::LandTax,
        TaxExpense::LandRent,
        TaxExpense::PropertyTax,
        TaxExpense::TransportTax,
        TaxExpense::EcoTax,
        TaxExpense::WaterRent,
    ];

    /// The stable code of the `expense_item` catalog item.
    pub const fn code(self) -> &'static str {
        self.predefined().code()
    }

    /// The predefined item of the catalog `expense_item` the module seeds.
    pub const fn predefined(self) -> Predefined<ExpenseItem> {
        Predefined::new(match self {
            TaxExpense::LandTax => "land_tax",
            TaxExpense::LandRent => "land_rent",
            TaxExpense::PropertyTax => "property_tax",
            TaxExpense::TransportTax => "transport_tax",
            TaxExpense::EcoTax => "eco_tax",
            TaxExpense::WaterRent => "water_rent",
        })
    }

    /// The name of the item the seeder creates.
    pub const fn name(self) -> &'static str {
        match self {
            TaxExpense::LandTax => "Земельний податок",
            TaxExpense::LandRent => "Орендна плата за землю",
            TaxExpense::PropertyTax => "Податок на нерухоме майно",
            TaxExpense::TransportTax => "Транспортний податок",
            TaxExpense::EcoTax => "Екологічний податок",
            TaxExpense::WaterRent => "Рентна плата за воду",
        }
    }

    /// The `expense_item` catalog item; if the database has none, an error that names the code.
    pub fn item<C: PostingReads + ?Sized>(self, ctx: &C) -> Result<CatalogItem> {
        ctx.require_catalog_by_code(ExpenseItem::CODE, self.code())
    }
}
