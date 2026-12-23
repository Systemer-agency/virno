//! The section «Подорожні листи і пальне» of the shared «Транспортні засоби» (`vehicle` of the
//! core): the fuel, the tank, the driver and the odometer of a vehicle ([`VehicleFuelData`]), their
//! checks, and [`FuelVehicle`] — the fuel side of a card the waybill reads.

use engine::core_catalogs::{ItemData, STOCK_ITEM_KINDS, VehicleData};
use engine::extension::{Checks, Draft, ExtDecl, Extension, Of, Phase, Read, TargetField};
use engine::kinds::{Employee, ExpenseItem, Item, Warehouse};
use engine::meta::Condition;
use engine::notice::Notice;
use engine::prelude::*;
use engine::typed::{CardDraft, CatalogFields, FieldEnum, FieldSet, Kind, NoTables, Ref, TypedRow};

use super::warehouse::{FUEL_PLACE, FuelPlace, fuel_place_of};
use crate::domain::norms::{Formula, Odometer};
use crate::model::FUEL_EXPENSE;
use crate::model::accounts::DEFAULT_EXPENSE_ACCOUNT;
use crate::model::fields::not_group;
use crate::model::tank::tank_owner;
use crate::rules::notices::FuelNotice;
use crate::usecases::{CREATE_TANK, TANK_CREATE};

/// The shared catalog of vehicles (core, `engine::core_catalogs::Vehicle`).
pub use engine::core_catalogs::{VEHICLE, Vehicle};

/// Kinds of fuel of a vehicle (the shared catalog of the core).
pub use engine::core_catalogs::VEHICLE_FUEL_TYPES as FUEL_TYPES;

/// Kinds of a vehicle (the shared catalog of the core).
pub use engine::core_catalogs::VEHICLE_TYPES;

/// The ground the organization uses a vehicle on (`vehicle.ownership`).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Ownership {
    #[value(code = "OWN", label = "Власний")]
    Own,
    #[value(code = "LEASE", label = "Фінансовий лізинг")]
    Lease,
    #[value(code = "RENT", label = "Оренда, користування")]
    Rent,
}

/// The values of [`Ownership`].
pub const OWNERSHIP: &[(&str, &str)] = Ownership::OPTIONS;

/// The value of `fuelAccounting` at which the fields of the section are shown.
const ON: &[&str] = &["true"];

/// The fields of the section «Подорожні листи і пальне» of the shared vehicle card (`vehicle` of
/// the core, the extension [`FuelOnVehicle`]): the fuel, the tank, the driver and the odometer. Without
/// `fuelAccounting` (a car kept only for the transport tax) none of them is checked.
#[derive(CatalogFields, Debug, Clone, PartialEq)]
pub struct VehicleFuelData {
    #[field(key,
        label = "Облік пального (подорожні листи)",
        default_value(json!(true)),
        hint = "Подорожні листи, норми й списання пального за цим ТЗ; зніміть, якщо картка лише для транспортного податку",
        facet = "Подорожні листи"
    )]
    pub fuel_accounting: bool,
    #[field(
        label = "Пальне",
        visible_when(Condition::field_in(Self::F.fuel_accounting, ON)),
        choice(not_group("«{value}» — група номенклатури, оберіть пальне")),
        choice(
            ChoiceParam::values(ItemData::F.kind.name(), STOCK_ITEM_KINDS)
                .message("«{value}» — послуга, а не пальне")
        ),
        facet = "Подорожні листи"
    )]
    pub fuel_item: Option<Ref<Item>>,
    #[field(
        label = "Бак",
        visible_when(Condition::field_in(Self::F.fuel_accounting, ON)),
        choice(
            ChoiceParam::values(FUEL_PLACE, &[FuelPlace::Tank.code()])
                .message("Склад «{value}» не бак транспортного засобу: у картці складу вкажіть вид місця «Бак транспортного засобу»")
        ),
        hint = "Місце зберігання виду «Бак ТЗ»; без бака лист не проводиться. {cmd:fuel.tank.create} — команда картки",
        facet = "Подорожні листи"
    )]
    pub tank: Option<Ref<Warehouse>>,
    #[field(
        label = "Місткість бака, л",
        visible_when(Condition::field_in(Self::F.fuel_accounting, ON)),
        facet = "Подорожні листи"
    )]
    pub tank_capacity: Option<Qty>,
    #[field(
        label = "Підстава користування",
        default_value(json!(Ownership::Own.code())),
        visible_when(Condition::field_in(Self::F.fuel_accounting, ON)),
        facet = "Подорожні листи"
    )]
    pub ownership: Option<Ownership>,
    #[field(
        label = "Типовий водій",
        visible_when(Condition::field_in(Self::F.fuel_accounting, ON)),
        facet = "Подорожні листи"
    )]
    pub driver: Option<Ref<Employee>>,
    #[field(
        label = "Показник одометра на початок обліку, км",
        visible_when(Condition::field_in(Self::F.fuel_accounting, ON)),
        facet = "Подорожні листи"
    )]
    pub odometer_start: Option<Odometer>,
    #[field(
        label = "Дата показника на початок обліку",
        visible_when(Condition::field_in(Self::F.fuel_accounting, ON)),
        facet = "Подорожні листи"
    )]
    pub odometer_start_date: Option<Date>,
}

/// The section of a card as a draft: every field may be blank.
pub type VehicleFuelDraft = <VehicleFuelData as FieldSet>::Draft;
/// The card of the core as a draft.
pub type VehicleCardDraft = <VehicleData as FieldSet>::Draft;

/// The field of the vehicle card that turns on fuel accounting (waybills) for the vehicle.
pub const FUEL_ACCOUNTING: &str = VehicleFuelData::F.fuel_accounting.name();

/// Whether the waybills and fuel of a vehicle are kept (`fuelAccounting`).
pub fn fuel_accounting(item: &CatalogItem) -> Result<bool> {
    Ok(item
        .data_draft::<VehicleFuelData>()
        .strict()?
        .fuel_accounting
        // saturate: a blank flag in a draft is off
        .unwrap_or(false))
}

/// [`fuel_accounting`] of the card being saved (the hooks of the section): a malformed flag is off
/// here.
fn fuel_accounting_input(item: &CatalogItem) -> bool {
    item.data_draft::<VehicleFuelData>()
        // saturate(input): the hooks read the card being saved — the generic check of the save
        // names a malformed flag
        .value
        .fuel_accounting
        // saturate: a blank flag in a draft is off
        .unwrap_or(false)
}

/// The section «Подорожні листи і пальне» of the shared vehicle card (`vehicle` of the core, the
/// extension `Of<Vehicle>`): its fields at the end of the card, the checks of a card with fuel accounting, and the waybills and the
/// write-off acts of the vehicle in its related objects.
pub struct FuelOnVehicle;

impl Extension for FuelOnVehicle {
    type On = Of<Vehicle>;
    type Fields = VehicleFuelData;
    type Tables = NoTables;
    /// The field of the core card the section requires (the state registration number: the
    /// waybill prints it).
    const GUARDS: &'static [TargetField<Of<Vehicle>>] =
        &[TargetField::owner(VehicleData::F.reg_number)];

    fn declare(d: &mut ExtDecl<'_, Self>) {
        d.related(crate::documents::waybill::related())
            .related(crate::documents::fuel_writeoff_act::related())
            // The command the hint of «Бак» names is on the card.
            .command(CatalogCommand::new(TANK_CREATE, CREATE_TANK).hint(
                "Створити склад «Бак <держномер>» виду «Бак ТЗ» і вказати його в полі «Бак» картки",
            ));
    }

    /// Without `fuelAccounting` (a car kept only for the transport tax) nothing is checked: neither
    /// the errors of the section on saving nor its warnings when the card is shown.
    fn check(
        r: &dyn engine::BoundedReads,
        on: &Read<Self>,
        _ext: &Draft<Self>,
        phase: Phase,
        out: &mut Checks<Self>,
    ) -> Result<()> {
        if !fuel_accounting_input(&on.item) {
            return Ok(());
        }
        match phase {
            Phase::Edit => vehicle_warnings(r, on, out),
            Phase::Commit | Phase::Withdraw => Ok(()),
        }
    }

    /// Checked when the card is saved: its own fields, and that no other vehicle owns its tank
    /// (this reads the vehicles of the organization, a scan, so it is not done in the form).
    fn check_books(
        r: &dyn PostingReads,
        on: &Read<Self>,
        _ext: &Draft<Self>,
        phase: Phase,
        out: &mut Checks<Self>,
    ) -> Result<()> {
        if !fuel_accounting_input(&on.item) || phase != Phase::Commit {
            return Ok(());
        }
        validate_vehicle(r, on, out)
    }
}

/// «Не заповнено поле …» of a field of the card.
fn missing<T>(item: &CatalogItem, field: engine::typed::FieldId<T, impl Sized>) -> Option<String> {
    item.data
        .blank_at(field)
        .then(|| format!("Не заповнено поле «{}»", field.label()))
}

/// The checks of the fuel section of a vehicle card with fuel accounting.
fn validate_vehicle(
    ctx: &dyn PostingReads,
    on: &CardDraft<Vehicle>,
    out: &mut Checks<FuelOnVehicle>,
) -> Result<()> {
    let f = VehicleFuelData::F;
    let item = &on.item;
    // saturate(input): `validate_vehicle` reads the input of a form, a card or a draft before its save — the generic check of the save names a malformed field
    let d = item.data_draft::<VehicleFuelData>().value;
    if let Some(text) = missing(item, VehicleData::F.reg_number) {
        out.error_on(VehicleData::F.reg_number, text);
    }
    if let Some(text) = missing(item, f.fuel_item) {
        out.error(f.fuel_item, text);
    }
    // The platform checks the card's cost address: the choice of its parts and the values beyond
    // its account.
    if let Some(org) = item.data.get_id("org")?
        && let Some(tank) = d.tank
    {
        match ctx.catalog_item_opt(&tank.id())? {
            Some(w) if fuel_place_of(&w)? != Some(FuelPlace::Tank) => {
                out.error(f.tank, format!("Склад «{}» не бак транспортного засобу: у картці складу вкажіть вид місця «Бак транспортного засобу» або оберіть інший склад", w.name));
            }
            Some(w) => {
                if let Some(owner) = tank_owner(ctx, &org, tank, Some(Ref::new(item.id)))? {
                    out.error(
                        f.tank,
                        format!("Бак «{}» уже закріплено за «{}»", w.name, owner.name),
                    );
                }
            }
            None => {}
        }
    }
    if let Some(fuel) = d.fuel_item
        && let Some(it) = ctx.catalog_item_opt(&fuel.id())?
        && engine::core_catalogs::ItemKind::of(&it)? == engine::core_catalogs::ItemKind::Service
    {
        out.error(f.fuel_item, format!("«{}» — послуга, а не пальне", it.name));
    }
    if let Some(c) = d.tank_capacity
        && c.is_negative()
    {
        out.error(f.tank_capacity, "Місткість бака не може бути від'ємною");
    }
    Ok(())
}

fn vehicle_warnings(
    ctx: &dyn engine::BoundedReads,
    on: &CardDraft<Vehicle>,
    out: &mut Checks<FuelOnVehicle>,
) -> Result<()> {
    let f = VehicleFuelData::F;
    let item = &on.item;
    // saturate(input): `vehicle_warnings` reads the input of a form, a card or a draft before its save — the generic check of the save names a malformed field
    let d = item.data_draft::<VehicleFuelData>().value;
    if let Some(fuel) = d.fuel_item
        && let Some(it) = ctx.catalog_item_opt(&fuel.id())?
    {
        let account = it
            .data_draft::<ItemData>()
            // saturate(input): `vehicle_warnings` reads the input of a form, a card or a draft before its save — the generic check of the save names a malformed field
            .value
            .stock_account
            .map(|a| a.code().to_string())
            // saturate: a blank account of a card shows blank
            .unwrap_or_default();
        if account != engine::acc::FUEL.code() {
            out.notice(
                Notice::new(
                    FuelNotice::VehicleFuelAccount,
                    format!("Рахунок запасу «{}» — {}: пальне обліковують на рахунку 203 «Паливо» (Інструкція № 291)", it.name,
                        if account.is_empty() { "не вказано".to_string() } else { account }),
                )
                .at(format!("data.{}", f.fuel_item.name())),
            );
        }
    }
    if item.data.blank_at(f.tank) {
        out.notice(
            Notice::new(
                FuelNotice::VehicleTankMissing,
                format!(
                    "Бак не вказано: подорожній лист цього ТЗ не проведеться. Створіть бак командою «{CREATE_TANK}»"
                ),
            )
            .at(format!("data.{}", f.tank.name())),
        );
    }
    Ok(())
}

/// The fuel side of a vehicle: its card, its fuel and its tank.
#[derive(Debug, Clone)]
pub struct FuelVehicle {
    pub item: CatalogItem,
    /// The card of the core.
    pub card: VehicleCardDraft,
    /// The section «Подорожні листи і пальне».
    pub fuel_data: VehicleFuelDraft,
    pub tank: Option<Ref<Warehouse>>,
    pub fuel: Option<Ref<Item>>,
    /// The capacity of the tank (only a positive one).
    pub capacity: Option<Qty>,
    pub formula: Formula,
}

impl FuelVehicle {
    /// The vehicle card `id` (`None` if there is no such card or it is not a vehicle).
    pub fn load(ctx: &dyn engine::BoundedReads, id: &Id) -> Result<Option<FuelVehicle>> {
        let Some(item) = ctx.catalog_item_opt(id)? else {
            return Ok(None);
        };
        if item.catalog_type != Vehicle::CODE {
            return Ok(None);
        }
        let card = item.data_draft::<VehicleData>().strict()?;
        let fuel_data = item.data_draft::<VehicleFuelData>().strict()?;
        Ok(Some(FuelVehicle {
            tank: fuel_data.tank,
            fuel: fuel_data.fuel_item,
            capacity: fuel_data.tank_capacity.filter(|c| c.is_positive()),
            formula: Formula::of_vehicle_type(card.vehicle_type),
            card,
            fuel_data,
            item,
        }))
    }

    /// The state registration number of the card («АА 1234 ВВ»; `""` without one).
    pub fn reg_number(&self) -> String {
        // saturate: a blank text field of a draft prints blank, to be filled in by hand
        self.card.reg_number.clone().unwrap_or_default()
    }
}

/// A vehicle of the organization (1004 otherwise).
pub fn load_vehicle(
    ctx: &dyn PostingReads,
    org: &Id,
    vehicle: Ref<Vehicle>,
) -> Result<FuelVehicle> {
    match FuelVehicle::load(ctx, &vehicle.id())? {
        Some(v) if v.item.data.get_id("org")?.is_none_or(|o| o == *org) => Ok(v),
        _ => Err(Error::not_found(
            "catalog",
            vehicle.to_string(),
            "Транспортний засіб не знайдено в організації",
        )),
    }
}

/// The code of the rule for the fuel expense item in the cost address of a vehicle
/// ([`derive_fuel_item`]).
pub const FUEL_ITEM_RULE: &str = "fuel.vehicleFuelItem";

/// The part of the cost address of a vehicle the rule derives: the item of expenses.
pub fn fuel_item_part() -> String {
    format!("analytics.{}", ExpenseItem::CODE)
}

/// The derived fuel expense item of a vehicle whose waybills are kept on 92 (the part
/// `analytics.expense_item` of the cost address, with the account typed): «Паливно-мастильні
/// матеріали» of the module. Nothing is derived for another account or for a car kept only for the
/// transport tax. An item the accountant chose stays.
pub(crate) fn derive_fuel_item(
    ctx: &engine::ReadCtx<'_>,
    s: &engine::meta::derived::DeriveScope<'_>,
) -> Result<Option<serde_json::Value>> {
    use engine::analytics::DraftAddress;
    // saturate(input): the value comes from a form being typed or saved; the generic check on save
    // reports a malformed field
    let kept = s.get(FUEL_ACCOUNTING).and_then(serde_json::Value::as_bool) == Some(true);
    if !kept
        || s.header.address_account(VehicleData::F.expense) != Some(DEFAULT_EXPENSE_ACCOUNT.code())
    {
        return Ok(None);
    }
    Ok(FUEL_EXPENSE
        .find(ctx)?
        .map(|e| serde_json::Value::String(e.id().to_string())))
}
