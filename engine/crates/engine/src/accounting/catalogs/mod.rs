//! Core catalog types, one file per catalog type, with the declarative catalogs and the seeders.
//! Every public item stays reachable as `engine::core_catalogs::…` (the VAT rate codes are aliases
//! of [`crate::accounting::vat`]).

mod address;
pub mod bank;
mod cash_flow_item;
mod checks;
pub(crate) mod contract;
pub(crate) mod contract_defaults;
mod counterparty;
mod country;
mod declarative;
mod division;
mod equity_movement;
mod item;
mod kved;
mod kzep;
mod names;
mod organization;
mod seed;
mod tax_office;
mod tax_settlement;
mod vehicle;

pub use address::{AddressInResponses, address_of, address_text};
pub use bank::BankAccountRef;
pub use cash_flow_item::*;
pub use checks::*;
pub use contract::*;
pub use contract_defaults::{
    ContractBasis, ContractDefaults, ContractTermSource, ContractTermSources, ContractTermsHint,
    RULE_ACTIVITY, RULE_CURRENCY, RULE_IMPORT_DEADLINE, RULE_KIND, RULE_VAT_MODE, SideOf,
    contract_defaults,
};
use counterparty::*;
pub use counterparty::{
    COUNTRY, CounterpartyData, CounterpartyKind, CounterpartyTaxSystem, FOP_REGISTRY,
    FOP_REGISTRY_DATE, NonresidentKind, VAT_PAYER, VAT_PAYER_FROM, VAT_PAYER_UNTIL,
    counterparty_vat_payer_on, fop_registration_confirmed, nonresident_card,
};
pub use country::*;
pub use declarative::*;
pub use division::*;
pub use equity_movement::*;
pub use item::*;
pub use kved::*;
pub use kzep::*;
pub use names::*;
pub use organization::*;
pub use tax_settlement::*;
// The individual lives with the other «Люди» cards (`crate::accounting::people`).
pub use crate::accounting::people::person::*;
pub(crate) use seed::*;
pub use seed::{Predefined, VAT_BUDGET_CODE, seeded_item_codes};
pub use tax_office::*;
pub use vehicle::*;
// The VAT rate codes are in the core's VAT foundation (`crate::accounting::vat`); the old paths
// `engine::core_catalogs::VAT_RATES` … remain as aliases.
pub use crate::accounting::vat::rates::{
    SUPPLY_PLACE_ABROAD, VAT_EVENT_NOT_OBJECT, VAT_NOT_OBJECT, VAT_RATES, VAT_ZERO_DOMESTIC,
    VAT_ZERO_EXPORT, has_percent, is_zero_vat_rate, services_supplied_abroad,
};

use crate::accounting::assets::FIXED_ASSET;
use crate::accounting::people::EMPLOYEE;
use crate::app::CoreBuilder;

/// Registers core catalog types, subconto kinds and the upgrade of existing databases.
pub(crate) fn register(app: &mut CoreBuilder<'_>) {
    // The core's reference data sets: the classifiers are stored in their catalogs, the payment
    // details in the database's reference table.
    app.reference_sets(&[
        kved::KVED_SET,
        country::COUNTRIES_SET,
        kzep::KZEP_SET,
        tax_office::TAX_OFFICES_SET,
        bank::BANKS_SET,
        crate::accounting::cash::treasury::TREASURY_SET,
    ]);
    // «Довідкові дані не завантажено» on «Головне»
    app.signals(crate::platform::reference::signal::ReferenceDataMissing);
    // Card invariants on their structures (`impl CatalogInvariants`): `catalog.save` runs them
    // after the type's own `validate`. For organizations, choosing, reading and printing belong to
    // the `base` brick, and creating and changing to `setup`.
    app.catalog(OrganizationCatalog)
        .typed::<crate::kinds::Organization>()
        .restricted()
        .invariants();
    app.app()
        .catalog_warnings("organization", organization::organization_warnings);
    // Registers the field classes of the card (`#[fields(classified)]`). Extension fields join them
    // when they are registered (`Of<Organization>`).
    organization::register_field_classes(app.app());
    contract::register_field_classes(app.app());
    // The fields of an item the postings read replay its calculators, the rest not.
    item::register_field_classes(app.app());
    app.catalog(CounterpartyCatalog)
        .typed::<crate::kinds::Counterparty>()
        .invariants();
    app.catalog(ContractCatalog)
        .typed::<crate::kinds::Contract>()
        .invariants();
    // Registers the derived fields of the organization, counterparty and contract cards.
    organization::register_rules(app);
    counterparty::register_rules(app);
    contract_defaults::register(app);
    crate::accounting::cash::receiving::register_rules(app);
    app.catalog(ItemCatalog).typed::<Item>().invariants();
    app.catalog(DivisionCatalog)
        .typed::<Division>()
        .invariants();
    // Personal data: listing the type in «Довідники» grants no permission; the «Кадри» and
    // «Зарплата» bricks grant it (`accounting::access`).
    app.catalog(PersonCatalog)
        .unlisted()
        .typed::<Person>()
        .invariants();
    app.catalog(CashFlowItemCatalog)
        .typed::<crate::kinds::CashFlowItem>()
        .invariants();
    app.catalog(EquityMovementCatalog)
        .typed::<EquityMovement>()
        .invariants();
    app.catalog(TaxOfficeType)
        .typed::<TaxOfficeCatalog>()
        .invariants();
    app.catalog(KvedType)
        .typed::<crate::kinds::Kved>()
        .invariants();
    app.catalog(CountryType)
        .typed::<CountryCatalog>()
        .invariants();
    app.catalog(KzepType);
    app.catalog(VehicleCatalog)
        .place("inventory", 50)
        .typed::<Vehicle>()
        .invariants();
    declarative::register(app);
    // The card address is a composite field, returned as an object in the responses.
    address::register(app);
    for catalog in ["organization", "counterparty", "person", "warehouse"] {
        app.app()
            .catalog_computed(catalog, address::address_objects);
    }

    // Every kind declares how it keeps values; there is no default:
    // * «лише обороти»: kinds that only classify movements and keep no balance; a report shows only
    //   their turnovers:
    //   - a cash flow item: «рух грошових коштів — надходження і вибуття» (НП(С)БО 1 розд. I п. 3;
    //     розд. II п. 9: the cash flow statement gives the movements of the period);
    //   - a movement of equity: the changes in equity for the period (НП(С)БО 1 розд. II п. 10,
    //     форма № 4);
    //   - an income item: the 7x classes close to 79 (Інструкція № 291, клас 7);
    // * the rest keep a balance, an expense item too (39 «Витрати майбутніх періодів» keeps it per
    //   item); a term of a provision (47) is a balance as well.
    use crate::app::SubcontoMode::{BalanceAndTurnover as Balance, TurnoverOnly};
    for (code, label, ref_type, mode) in [
        ("counterparty", "Контрагенти", Some("counterparty"), Balance),
        ("contract", "Договори", Some("contract"), Balance),
        (
            "settlement_document",
            "Документи розрахунків",
            None,
            Balance,
        ),
        ("item", "Номенклатура", Some("item"), Balance),
        ("warehouse", "Склади", Some("warehouse"), Balance),
        // The shared cards of the core: the kinds and the catalogs have one code.
        (FIXED_ASSET, "Необоротні активи", Some(FIXED_ASSET), Balance),
        (EMPLOYEE, "Працівники", Some(EMPLOYEE), Balance),
        (
            "expense_item",
            "Статті витрат",
            Some("expense_item"),
            Balance,
        ),
        (
            "income_item",
            "Статті доходів",
            Some("income_item"),
            TurnoverOnly,
        ),
        (
            "cash_flow_item",
            "Статті руху грошових коштів",
            Some("cash_flow_item"),
            TurnoverOnly,
        ),
        ("tax", "Податки", Some("tax"), Balance),
        (
            "bank_account",
            "Банківські рахунки",
            Some("bank_account"),
            Balance,
        ),
        ("cash_desk", "Каси", Some("cash_desk"), Balance),
        ("division", "Підрозділи", Some("division"), Balance),
        (
            "equity_movement",
            "Статті руху капіталу",
            Some("equity_movement"),
            TurnoverOnly,
        ),
        ("term", "Строки забезпечень", Some("term"), Balance),
        // The item of a current receivable, the second analytics of reserve 38.
        (
            RECEIVABLE_ITEM,
            "Статті дебіторської заборгованості",
            Some(RECEIVABLE_ITEM),
            Balance,
        ),
        // The kind of a 643 balance, its third analytics.
        (
            crate::accounting::vat::balance_kind::VAT_BALANCE_KIND,
            "Види залишку ПДВ",
            Some(crate::accounting::vat::balance_kind::VAT_BALANCE_KIND),
            Balance,
        ),
    ] {
        app.subconto_kind(code, label, ref_type, mode);
    }
}
