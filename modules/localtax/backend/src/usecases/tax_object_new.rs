//! `localtax.taxObject.new {asset, kind}`: a draft of an object of taxation from a fixed asset's
//! card, with the name, the link to the asset, and the card's expense account, expense item and
//! division. Nothing is saved: the client opens the draft as a new catalog item. A vehicle has one
//! card for all modules: if the asset already has a «Транспортні засоби» card (e.g. for waybills),
//! the draft is that card (`id`) with the section «Транспортний податок» turned on.

use crate::model::catalogs::{LandPlot, RealEstate};
use engine::acc;
use engine::access::CatAction;
use engine::access::Perm;
use engine::assets::FixedAsset;
use engine::assets::FixedAssetData;
use engine::core_catalogs::Vehicle;
use engine::core_catalogs::{VehicleData, VehicleType};
use engine::prelude::*;
use engine::typed::{Kind, Ref, TypedRow};
use engine::usecase::Access;
use engine::usecase::ErrorCode;
use schemars::JsonSchema;
use serde::Serialize;

use crate::model::catalogs::{
    FIXED_ASSET, LAND_PLOT, LandPlotData, REAL_ESTATE, RealEstateData, TransportTaxOnVehicle,
    VEHICLE,
};

/// `mod-fuel`'s field on the shared vehicle card: waybills are kept for the vehicle. This module
/// does not know `mod-fuel`; the key is the one the core's card shows.
const FUEL_ACCOUNTING: &str = "fuelAccounting";

engine::input! {
    #[derive(Debug)]
    pub struct ObjectFromAssetInput {
        asset: ["required", "uuid"],
        kind: ["required", {"one_of": ObjectKind}],
    }
}

/// The kind of the object of taxation (`kind`): the catalog of its card — a land plot, real
/// estate or the vehicle card of the core.
#[derive(Debug, Clone, Copy, PartialEq, Eq, engine::CodeEnum)]
pub enum ObjectKind {
    #[value(code = LAND_PLOT, label = "Земельна ділянка")]
    LandPlot,
    #[value(code = REAL_ESTATE, label = "Об'єкт нерухомості")]
    RealEstate,
    #[value(code = VEHICLE, label = "Транспортний засіб")]
    Vehicle,
}

#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "TaxObjectDraft")]
pub struct Draft {
    /// The existing card to open instead of a new one (a vehicle of the asset).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<Id>,
    #[serde(rename = "type")]
    pub catalog_type: String,
    pub name: String,
    pub data: Row,
}

pub struct TaxObjectNew;

/// The account of the asset card that matches the kind of the object (Інструкція № 291:
/// 101 — земельні ділянки, 103 — будинки та споруди, 105 — транспортні засоби).
fn expected_account(kind: ObjectKind) -> &'static str {
    match kind {
        ObjectKind::LandPlot => acc::LAND.code(),
        ObjectKind::RealEstate => acc::BUILDINGS.code(),
        ObjectKind::Vehicle => acc::VEHICLES.code(),
    }
}

impl Query for TaxObjectNew {
    const NAME: &'static str = "localtax.taxObject.new";
    /// A draft of a new object of taxation from an asset card needs `CREATE` of the kind's catalog
    /// and `READ` of the asset card (`Switch`). A vehicle is the core's card shared with the
    /// waybills.
    const ACCESS: Access = Access::switch(
        "kind",
        &[
            (
                Some(ObjectKind::LandPlot.code()),
                &[
                    Perm::catalog::<LandPlot>(CatAction::Create),
                    Perm::catalog::<FixedAsset>(CatAction::Read),
                ],
            ),
            (
                Some(ObjectKind::RealEstate.code()),
                &[
                    Perm::catalog::<RealEstate>(CatAction::Create),
                    Perm::catalog::<FixedAsset>(CatAction::Read),
                ],
            ),
            (
                Some(ObjectKind::Vehicle.code()),
                &[
                    Perm::catalog::<Vehicle>(CatAction::Create),
                    Perm::catalog::<FixedAsset>(CatAction::Read),
                ],
            ),
        ],
    );
    const DESCRIPTION: &'static str = "Чернетка об'єкта оподаткування (ділянка, нерухомість, легковий автомобіль) з картки основного засобу";
    const DETAILS: &'static str = "Чернетка об'єкта оподаткування (ділянка, нерухомість, легковий автомобіль) з картки основного засобу; для ТЗ, що вже має картку, — ця картка (id); нічого не записує.";
    const LABELS: &'static [(&'static str, &'static str)] =
        &[("asset", "Основний засіб"), ("kind", "Вид об'єкта")];
    /// An unknown fixed asset.
    const ERRORS: &'static [ErrorCode] = &[ErrorCode::NotFound];
    type Speed = engine::usecase::SlowOnLargeData;
    type Input = ObjectFromAssetInput;
    type Output = Draft;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, input: ObjectFromAssetInput, ctx: &engine::ReadCtx<'_>) -> Result<Draft> {
        let asset = ctx.catalog_item_of(FIXED_ASSET, &input.asset)?;
        let card = asset.data_draft::<FixedAssetData>().strict()?;
        let kind = input.kind.get();
        let account = card
            .account
            .as_ref()
            .map(|a| a.code().to_string())
            // saturate: a blank card account is shown blank
            .unwrap_or_default();
        let want = expected_account(kind);
        if !account.is_empty() && !account.starts_with(want) {
            return Err(Error::field(
                "kind",
                format!(
                    "Основний засіб «{}» обліковується на рахунку {account}, а об'єкт цього виду — на рахунку {want}",
                    asset.name
                ),
            ));
        }
        if kind == ObjectKind::Vehicle
            && let Some(existing) = vehicle_of(ctx, &asset)?
        {
            let mut data = existing.data.clone();
            data.write(TransportTaxOnVehicle::F.transport_tax, true);
            return Ok(Draft {
                id: Some(existing.id),
                catalog_type: kind.code().to_string(),
                name: existing.name,
                data,
            });
        }
        let mut data = Row::new();
        if let Some(org) = asset.org {
            data.insert("org".into(), Value::String(org.to_string()));
        }
        let asset_ref = Ref::new(asset.id);
        // The cost address of the asset: its account, item of expenses, division, …
        let address = card.expense;
        let expense_item = address
            .as_ref()
            .and_then(|a| a.analytics.get(engine::kinds::ExpenseItem::CODE))
            .map(Ref::new);
        match kind {
            ObjectKind::LandPlot => {
                let f = LandPlotData::F;
                data.write(f.asset, asset_ref);
                data.write_opt(f.expense, address.clone());
            }
            ObjectKind::RealEstate => {
                let f = RealEstateData::F;
                data.write(f.asset, asset_ref);
                data.write_opt(f.expense, address.clone());
            }
            ObjectKind::Vehicle => {
                let v = VehicleData::F;
                let t = TransportTaxOnVehicle::F;
                data.write(v.asset, asset_ref);
                // A vehicle card keeps the fuel's expense item in its address and the tax's one
                // separately.
                let without_item = match &address {
                    Some(a) => Some(engine::analytics::CostAddress::new(
                        a.account.clone(),
                        engine::analytics::Analytics::of(
                            a.analytics
                                .iter()
                                .filter(|(k, _)| k.as_str() != engine::kinds::ExpenseItem::CODE)
                                .map(|(k, v)| (k.as_str(), *v)),
                        )?,
                    )),
                    None => None,
                };
                data.write_opt(v.expense, without_item);
                data.write_opt(t.tax_expense_item, expense_item);
                // марку й модель з назви ОЗ не вгадуємо: їх вносить бухгалтер (перелік Мінекономіки)
                data.insert(v.brand.name().into(), Value::String(String::new()));
                data.insert(v.model.name().into(), Value::String(String::new()));
                data.write(v.vehicle_type, VehicleType::Car);
                data.write(t.transport_tax, true);
                // Waybills are a separate section of the card: the accountant ticks it if waybills
                // are kept.
                data.insert(FUEL_ACCOUNTING.into(), Value::Bool(false));
            }
        }
        Ok(Draft {
            id: None,
            catalog_type: kind.code().to_string(),
            name: asset.name,
            data,
        })
    }
}

/// The vehicle card (not marked for deletion) of the fixed asset `asset`, if there is one; a
/// damaged reference to the asset in a card is the error of its field.
fn vehicle_of(ctx: &engine::ReadCtx<'_>, asset: &CatalogItem) -> Result<Option<CatalogItem>> {
    for v in ctx.catalog_items(VEHICLE, asset.org.as_ref())? {
        if !v.deletion_mark && v.data.read(VehicleData::F.asset)? == Some(Ref::new(asset.id)) {
            return Ok(Some(v));
        }
    }
    Ok(None)
}
