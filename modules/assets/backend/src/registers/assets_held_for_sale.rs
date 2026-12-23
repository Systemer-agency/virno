//! Register `assets.held_for_sale` «Необоротні активи, утримувані для продажу» (П(С)БО 27).

use engine::assets::FixedAsset;
use engine::prelude::*;
use engine::typed::{Ref, RegisterRecord};

/// Register of assets held for sale (П(С)БО 27): +1 at the reclassification, −1 at the sale
/// (or liquidation) of the asset.
pub const REG_HELD: &str = HeldRecord::CODE;

/// A record of `assets.held_for_sale`: the asset and the number of objects (1).
#[derive(RegisterRecord, Debug, Clone, PartialEq)]
#[register(
    code = "assets.held_for_sale",
    label = "Необоротні активи, утримувані для продажу",
    balance
)]
pub struct HeldRecord {
    #[dim(label = "Необоротний актив")]
    pub asset: Ref<FixedAsset>,
    #[resource(label = "Кількість об'єктів")]
    pub count: i64,
}

impl HeldRecord {
    /// One object of the asset.
    pub fn one(asset: Ref<FixedAsset>) -> Self {
        HeldRecord { asset, count: 1 }
    }
}

/// The definition of the register (generated from [`HeldRecord`]).
pub fn def() -> RegisterDef {
    HeldRecord::register_def()
}
