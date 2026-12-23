//! Register `assets.in_use` «Необоротні активи в експлуатації».

use engine::assets::FixedAsset;
use engine::prelude::*;
use engine::typed::{Ref, RegisterRecord};
use serde::Serialize;

/// Register of assets in use: +1 at commissioning (or opening balances), −1 at disposal.
pub const REG_IN_USE: &str = InUseRecord::CODE;

/// A record of `assets.in_use`: the asset and the number of objects (1). The definition of the
/// register is generated from it.
#[derive(RegisterRecord, Debug, Clone, PartialEq)]
#[register(
    code = "assets.in_use",
    label = "Необоротні активи в експлуатації",
    balance
)]
pub struct InUseRecord {
    #[dim(label = "Необоротний актив")]
    pub asset: Ref<FixedAsset>,
    #[resource(label = "Кількість об'єктів")]
    pub count: i64,
}

impl InUseRecord {
    /// One object of the asset.
    pub fn one(asset: Ref<FixedAsset>) -> Self {
        InUseRecord { asset, count: 1 }
    }
}

/// The attributes of the receipt of an asset into use: the date it was put into use (for the
/// opening balances, the date entered in the document, not the date of the document).
#[derive(Serialize, Debug, Clone, Copy, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct InUseAttrs {
    pub commissioned_on: Date,
}

impl InUseAttrs {
    /// The receipt of `asset` into use on `on` with its attributes.
    pub fn receipt(asset: Ref<FixedAsset>, on: Date) -> RegMovement {
        InUseRecord::one(asset).receipt().attrs(
            serde_json::to_value(InUseAttrs {
                commissioned_on: on,
            })
            // saturate: a structure of ids, dates and texts always serializes
            .unwrap_or_default(),
        )
    }

    /// The date from the attributes of a stored receipt (`None` if it is missing or malformed).
    pub fn date_of(attrs: Option<&Value>) -> Option<Date> {
        attrs
            .and_then(|a| a.get("commissionedOn"))
            .and_then(Value::as_str)
            // saturate: the attributes of a movement of an older format carry no date: the date of the movement
            .and_then(|s| kernel::parse_date(s).ok())
    }
}

/// The definition of the register (generated from [`InUseRecord`]).
pub fn def() -> RegisterDef {
    InUseRecord::register_def()
}
