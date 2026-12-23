//! Register `assets.suspended` «Необоротні активи, амортизацію яких призупинено» (НП(С)БО 7 п. 29
//! абз. 4; ПКУ пп. 138.3.1 абз. 1, 3).

use engine::assets::FixedAsset;
use engine::prelude::*;
use engine::typed::{Ref, RegisterRecord};
use serde::Serialize;

/// Register of the assets in use whose depreciation is suspended. It records +1 when an asset is
/// sent to reconstruction, modernization, completion, additional equipment or conservation («Зміна
/// стану необоротного активу»), and −1 when it is fit for use again (the return of the same
/// document, «Поліпшення (модернізація)») or leaves use (a disposal, a reclassification to held for
/// sale). The asset stays in `assets.in_use`: it is still on the balance sheet in its account, only
/// its depreciation stops.
pub const REG_SUSPENDED: &str = SuspendedRecord::CODE;

/// A record of `assets.suspended`: the asset and the number of objects (1).
#[derive(RegisterRecord, Debug, Clone, PartialEq)]
#[register(
    code = "assets.suspended",
    label = "Необоротні активи, амортизацію яких призупинено",
    balance
)]
pub struct SuspendedRecord {
    #[dim(label = "Необоротний актив")]
    pub asset: Ref<FixedAsset>,
    #[resource(label = "Кількість об'єктів")]
    pub count: i64,
}

impl SuspendedRecord {
    /// One object of the asset.
    pub fn one(asset: Ref<FixedAsset>) -> Self {
        SuspendedRecord { asset, count: 1 }
    }
}

/// The attributes of the suspension: why the asset is not used, as the kind code of «Зміна стану
/// необоротного активу».
#[derive(Serialize, Debug, Clone, Copy, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SuspendedAttrs {
    pub kind: &'static str,
}

impl SuspendedAttrs {
    /// The suspension of `asset` for the reason `kind` (a document kind code).
    pub fn receipt(asset: Ref<FixedAsset>, kind: &'static str) -> RegMovement {
        SuspendedRecord::one(asset).receipt().attrs(
            // saturate: a struct of a string always serializes
            serde_json::to_value(SuspendedAttrs { kind }).unwrap_or_default(),
        )
    }

    /// The kind from the attributes of a stored suspension (`None` if it is missing or malformed).
    pub fn kind_of(attrs: Option<&Value>) -> Option<String> {
        attrs
            .and_then(|a| a.get("kind"))
            .and_then(Value::as_str)
            .map(str::to_string)
    }
}

/// The definition of the register (generated from [`SuspendedRecord`]).
pub fn def() -> RegisterDef {
    SuspendedRecord::register_def()
}
