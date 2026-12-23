//! The tank of a vehicle (a place of fuel, `warehouse`, of the kind «Бак ТЗ», linked to the vehicle
//! card): its owner and the command «Створити бак» (`fuel.tank.create`).

use engine::core_catalogs::{WarehouseData, WarehouseKind};
use engine::kinds::{Organization, Warehouse};
use engine::prelude::*;
use engine::typed::{FieldSet, Kind, Ref, TypedRow};
use schemars::JsonSchema;
use serde::Serialize;

use crate::model::catalogs::{
    FuelPlace, Vehicle, VehicleFuelData, WarehouseFuelData, fuel_accounting, load_vehicle,
};

/// The vehicle that owns a tank: the vehicle whose card names it, or the one the module wrote
/// into the tank's card (`fuel.tank.create`).
pub fn tank_owner(
    ctx: &dyn PostingReads,
    org: &Id,
    tank: Ref<Warehouse>,
    except: Option<Ref<Vehicle>>,
) -> Result<Option<CatalogItem>> {
    let tank_of = |v: &CatalogItem| -> Result<Option<Id>> {
        Ok(v.data_draft::<VehicleFuelData>()
            .strict()?
            .tank
            .map(|t| t.id()))
    };
    for v in ctx.catalog_items(Vehicle::CODE, Some(org))? {
        if v.deletion_mark || Some(Ref::new(v.id)) == except {
            continue;
        }
        if tank_of(&v)? == Some(tank.id()) {
            return Ok(Some(v));
        }
    }
    if let Some(w) = ctx.catalog_item_opt(&tank.id())?
        && let Some(owner) = w.data_draft::<WarehouseFuelData>().strict()?.vehicle
        && Some(owner) != except
        && let Some(v) = ctx.catalog_item_opt(&owner.id())?
        && v.catalog_type == Vehicle::CODE
        && !v.deletion_mark
        && tank_of(&v)?.is_none_or(|t| t == tank.id())
    {
        return Ok(Some(v));
    }
    Ok(None)
}

/// `fuel.tank.create`.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "FuelTank")]
pub struct CreatedTank {
    /// The new place of the kind «Бак ТЗ».
    pub id: Id,
    /// «Бак <держномер>».
    pub name: String,
}

pub fn create_tank(ctx: &mut WriteCtx<'_>, org: &Id, vehicle: Ref<Vehicle>) -> Result<CreatedTank> {
    ctx.catalog_item_of(Organization::CODE, org)?;
    let v = load_vehicle(&ctx.read(), org, vehicle)?;
    if !fuel_accounting(&v.item)? {
        return Err(Error::business(format!(
            "У картці ТЗ «{}» не ведеться облік пального: позначте «Облік пального (подорожні листи)»",
            v.item.name
        )));
    }
    if let Some(tank) = v.tank {
        return Err(Error::business(format!(
            "ТЗ «{}» уже має бак «{}»",
            v.item.name,
            ctx.read().repr(&tank.id().to_string())?
        )));
    }
    let reg = v.reg_number();
    let name = if reg.trim().is_empty() {
        format!("Бак {}", v.item.name)
    } else {
        format!("Бак {}", reg.trim())
    };
    let mut card = Row::new();
    WarehouseData {
        kind: WarehouseKind::Wholesale,
        address: None,
        responsible: None,
    }
    .write(&mut card);
    WarehouseFuelData {
        fuel_place: Some(FuelPlace::Tank),
        vehicle: Some(vehicle),
    }
    .write(&mut card);
    let tank = ctx.create_catalog_item(Warehouse::CODE, "", &name, Value::Object(card))?;
    let mut data = v.item.data.clone();
    data.write(VehicleFuelData::F.tank, Ref::new(tank.id));
    ctx.save_catalog_item(
        Vehicle::CODE,
        CatalogItemInput {
            id: Some(v.item.id),
            data: Some(data),
            ..Default::default()
        },
    )?;
    Ok(CreatedTank {
        id: tank.id,
        name: tank.name,
    })
}
