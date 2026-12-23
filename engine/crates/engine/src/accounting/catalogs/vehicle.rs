//! `vehicle`, shared by fuel accounting and the transport tax.

use serde_json::json;

use super::checks::data_error;
use super::division::Division;
use crate::accounting::assets::card::FixedAsset;
use crate::analytics::CostAddress;
use crate::catalog::{CatalogItem, CatalogType};
use crate::error::{FieldError, Result};
use crate::fields::{Fields, Row};
use crate::meta::{CatalogTypeMeta, ChoiceParam};
use crate::posting::PostingReads;
use crate::typed::{
    CardDraft, CatalogFields, CatalogInvariants, FieldEnum, FieldSet, Ref, TypedRow,
};

/// «Транспортні засоби»: one vehicle card for every module. The core keeps what every use of a
/// vehicle needs (identification, the fixed asset, where its costs go); the modules add their
/// sections with `AppBuilder::catalog_extension`: mod-fuel the waybills and fuel (tank, fuel,
/// driver, odometer), mod-localtax the transport tax (registration, community, the list of the
/// Ministry of Economy).
pub const VEHICLE: &str = "vehicle";

/// The type of a vehicle (`vehicle.vehicleType`). It sets the formula of the fuel norm (Методичні
/// рекомендації, наказ Мінінфраструктури № 43, розд. 4) and the waybill form; only a passenger car
/// is an object of the transport tax (пп. 267.2.1 ПКУ).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VehicleType {
    #[value(code = "CAR", label = "Легковий автомобіль")]
    Car,
    #[value(code = "BUS", label = "Автобус")]
    Bus,
    #[value(code = "TRUCK", label = "Вантажний бортовий, фургон")]
    Truck,
    #[value(code = "DUMP_TRUCK", label = "Самоскид")]
    DumpTruck,
    #[value(code = "SPECIAL", label = "Спеціальний (спецобладнання)")]
    Special,
}

/// Vehicle types: the values of [`VehicleType`].
pub const VEHICLE_TYPES: &[(&str, &str)] = VehicleType::OPTIONS;

/// The fuel of a vehicle (`vehicle.fuelType`).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VehicleFuel {
    #[value(code = "PETROL", label = "Бензин")]
    Petrol,
    #[value(code = "DIESEL", label = "Дизельне паливо")]
    Diesel,
    #[value(code = "LPG", label = "Скраплений газ (пропан-бутан)")]
    Lpg,
    #[value(code = "CNG", label = "Стиснений природний газ (метан)")]
    Cng,
    #[value(code = "ELECTRIC", label = "Електроенергія")]
    Electric,
    #[value(code = "PETROL_ELECTRIC", label = "Бензин і електроенергія")]
    PetrolElectric,
    #[value(code = "DIESEL_ELECTRIC", label = "Дизельне паливо і електроенергія")]
    DieselElectric,
    #[value(code = "PETROL_GAS", label = "Бензин і газ")]
    PetrolGas,
    #[value(code = "DIESEL_GAS", label = "Дизельне паливо і газ")]
    DieselGas,
}

/// Vehicle fuels: the values of [`VehicleFuel`].
pub const VEHICLE_FUEL_TYPES: &[(&str, &str)] = VehicleFuel::OPTIONS;

/// Expense accounts of a vehicle by its purpose (П(С)БО 16 «Витрати», пп. 11–20): 23 —
/// виробництво, 91 — загальновиробничі, 92 — адміністративні, 93 — збут.
pub const VEHICLE_EXPENSE_ACCOUNTS: &[&str] = &[
    crate::acc::PRODUCTION.code(),
    crate::acc::OVERHEADS.code(),
    crate::acc::ADMINISTRATIVE_EXPENSES.code(),
    crate::acc::SELLING_EXPENSES.code(),
];

/// VIN: 17 characters, Latin letters except I, O, Q and digits (ДСТУ ISO 3779 (unverified)).
pub fn vin_ok(s: &str) -> bool {
    s.len() == 17
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b.is_ascii_uppercase() && !b"IOQ".contains(&b)))
}

/// The error message for a wrong VIN (`vin` trimmed).
pub fn vin_message(vin: &str) -> String {
    format!(
        "VIN — 17 знаків: латинські літери (крім I, O, Q) і цифри; зараз {}",
        kernel::words::counted(vin.chars().count(), ["знак", "знаки", "знаків"])
    )
}

/// «Марка, модель» of a vehicle card (one line for the print forms).
pub fn vehicle_model_line(data: &Row) -> Result<String> {
    let d = VehicleData::read_draft(data).strict()?;
    // saturate: a vehicle without a brand or model is named by what it has
    Ok([d.brand.unwrap_or_default(), d.model.unwrap_or_default()]
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" "))
}

crate::catalog_kind!(
    /// «Транспортний засіб».
    pub Vehicle = VEHICLE
);
crate::typed_catalog!(Vehicle => VehicleData);

/// The card of a vehicle (`vehicle.data`).
#[derive(CatalogFields, Debug, Clone, PartialEq)]
pub struct VehicleData {
    #[field(
        label = "Тип ТЗ",
        default_value(json!("CAR")),
        hint = "Визначає формулу норми витрат пального і форму подорожнього листа; транспортний податок — лише за легкові"
    )]
    pub vehicle_type: VehicleType,
    #[field(
        label = "Державний номер",
        hint = "Унікальний в організації; друкується в подорожньому листі",
        summary
    )]
    pub reg_number: Option<String>,
    #[field(
        label = "VIN (ідентифікаційний номер)",
        hint = "17 знаків, як у свідоцтві про реєстрацію"
    )]
    pub vin: Option<String>,
    #[field(label = "Марка")]
    pub brand: Option<String>,
    #[field(
        label = "Модель",
        hint = "Модель і модифікація — як у свідоцтві про реєстрацію"
    )]
    pub model: Option<String>,
    #[field(label = "Рік випуску")]
    pub manufacture_year: Option<i64>,
    #[field(label = "Вид пального")]
    pub fuel_type: Option<VehicleFuel>,
    #[field(label = "Робочий об'єм двигуна, см³")]
    pub engine_cc: Option<i64>,
    /// The card of the non-current asset (`crate::accounting::assets`, its marker `FixedAsset`).
    #[field(
        label = "Основний засіб",
        choice(
            ChoiceParam::values("account", &["105"])
                .soft()
                .message("«{value}» обліковується не на рахунку 105 «Транспортні засоби»")
        )
    )]
    pub asset: Option<Ref<FixedAsset>>,
    /// A vehicle's «Адреса витрат», where the fuel and the transport tax go: the account by the
    /// purpose of the vehicle (23, 91, 92, 93; 92 by default), the expense item, the division (23,
    /// 91), the product (23) and the organization's own analytic types.
    #[field(
        label = "Рахунок витрат",
        default_value(crate::meta::address_default("92")),
        meta = vehicle_address
    )]
    pub expense: Option<CostAddress>,
}

/// A vehicle's «Адреса витрат»: the account (a leaf of [`VEHICLE_EXPENSE_ACCOUNTS`]), the expense
/// item, the division (23 and 91) and the product (23: not a group and not a service). Which parts
/// a card shows and requires follows the analytics of its account in the chart.
fn vehicle_address(f: crate::meta::FieldMeta) -> crate::meta::FieldMeta {
    f.address_account(|a| {
        a.hint("За призначенням ТЗ (НП(С)БО 16): 23 — виробництво, 91 — загальновиробничі, 92 — адміністративні, 93 — збут; сюди йдуть пальне і транспортний податок")
            .choice(ChoiceParam::value(crate::meta::LEAF_PARAM, json!(true)))
            .choice(
                ChoiceParam::values(crate::meta::ACCOUNT_PARAM, VEHICLE_EXPENSE_ACCOUNTS)
                    .message("Рахунок витрат «{value}» не підходить: оберіть 23, 91, 92 або 93"),
            )
    })
    .address_part::<crate::accounting::kinds::ExpenseItem>("Стаття витрат", |p| {
        p.choice(
            ChoiceParam::is_group(false)
                .message("«{value}» — група статей витрат, оберіть статтю"),
        )
    })
    .address_part::<Division>("Підрозділ", |p| p.hint("Лише для рахунків 23 і 91"))
    .address_part::<super::item::Item>("Продукція", |p| {
        p.hint("Лише для рахунку 23: продукція, на собівартість якої віднесено пальне")
            .choice(
                ChoiceParam::is_group(false)
                    .message("«{value}» — група номенклатури; оберіть продукцію"),
            )
            .choice(
                ChoiceParam::values(
                    super::item::ItemData::F.kind.name(),
                    &[super::item::ItemKind::Service.code()],
                )
                    .negate()
                    .message("«{value}» — послуга; оберіть продукцію"),
            )
    })
}

pub struct VehicleCatalog;

impl CatalogType for VehicleCatalog {
    fn meta(&self) -> CatalogTypeMeta {
        let f = <VehicleData as FieldSet>::F;
        CatalogTypeMeta::of(VEHICLE, "Транспортний засіб", "Транспортні засоби")
            // «Є транспорт», or the area «ОЗ і НМА» (a car of the transport tax
            // among the fixed assets; a ФОП too)
            .applies({
                use crate::platform::meta::sections::{ProfileFlag, Visibility};
                Visibility::any([
                    Visibility::flag(ProfileFlag::HasTransport),
                    crate::accounting::assets::applies(),
                ])
            })
            .search_by(&["code", "name", f.reg_number.name(), f.vin.name()])
            .org_scoped()
            .data_of::<VehicleData>()
            .facet(
                "Характеристики",
                &[
                    f.vin.name(),
                    f.manufacture_year.name(),
                    f.fuel_type.name(),
                    f.engine_cc.name(),
                ],
            )
            .facet("Облік", &[f.asset.name(), f.expense.name()])
    }

    fn fill(&self, _r: &dyn PostingReads, item: &mut CatalogItem) -> Result<()> {
        let f = <VehicleData as FieldSet>::F;
        // saturate(input): `fill` reads a form, a card or a draft before it is saved; the generic
        // check on save reports a malformed field
        let d = item.data_draft::<VehicleData>().value;
        if let Some(reg) = d.reg_number
            && reg.trim() != reg
        {
            item.data.write(f.reg_number, reg.trim().to_string());
        }
        if let Some(vin) = d.vin {
            let upper = vin.trim().to_uppercase();
            if upper != vin {
                item.data.write(f.vin, upper);
            }
        }
        Ok(())
    }
}

/// Vehicle card invariants, checked on its data read as a draft (the platform runs them with the
/// generic card checks, leaving out the values those checks reject): the expense account and the
/// division, the VIN, one registration number per organization, the year and the engine volume.
impl CatalogInvariants for Vehicle {
    type Reading = CardDraft<Vehicle>;

    fn check(
        card: &Self::Reading,
        ctx: &dyn PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        // A malformed year or volume refuses as the strict reading did (`read(…)?`).
        card.strict_problems()?;
        let item = &card.item;
        let f = <VehicleData as FieldSet>::F;
        let d = &card.data;
        if let Some(vin) = d.vin.as_deref()
            && !vin_ok(vin)
        {
            errors.push(data_error(f.vin, vin_message(vin)));
        }
        // saturate: a vehicle without a registration number is checked as blank
        let reg = d.reg_number.clone().unwrap_or_default();
        if let Some(org) = item.data.get_id("org")?
            && !reg.trim().is_empty()
        {
            let norm = |s: &str| s.split_whitespace().collect::<String>().to_uppercase();
            if let Some(other) = ctx
                .catalog_items(VEHICLE, Some(&org))?
                .into_iter()
                .find(|v| {
                    v.id != item.id
                        && !v.deletion_mark
                        && norm(
                            &v.data_draft::<VehicleData>()
                                // saturate(input): `check` reads a form, a card or a draft before
                                // it is saved; the generic check on save reports a malformed field
                                .value
                                .reg_number
                                // saturate: a vehicle without the field is compared as a blank
                                // number
                                .unwrap_or_default(),
                        ) == norm(&reg)
                })
            {
                errors.push(data_error(
                    f.reg_number,
                    format!(
                        "ТЗ з державним номером {} уже є: «{}»",
                        reg.trim(),
                        other.name
                    ),
                ));
            }
        }
        if let Some(year) = d.manufacture_year
            && !(1900..=i64::from(chrono::Datelike::year(&ctx.app().today())) + 1).contains(&year)
        {
            errors.push(data_error(
                f.manufacture_year,
                format!("Рік випуску {year} неможливий"),
            ));
        }
        if let Some(cc) = d.engine_cc
            && cc <= 0
        {
            errors.push(data_error(
                f.engine_cc,
                "Робочий об'єм двигуна має бути більшим за нуль",
            ));
        }
        Ok(())
    }
}
