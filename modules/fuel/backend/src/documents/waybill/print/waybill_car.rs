//! «Подорожній лист службового легкового автомобіля» (`fuel.waybill_car`): the default form of a
//! waybill of a car or bus.

use engine::prelude::*;

use super::{build_waybill, is_truck};
use crate::documents::waybill;
use crate::print::common::document;

pub const WAYBILL_CAR: &str = "fuel.waybill_car";

/// «Подорожній лист службового легкового автомобіля».
pub struct WaybillCar;

impl PrintForm for WaybillCar {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(
            WAYBILL_CAR,
            "Подорожній лист службового легкового автомобіля",
        )
        .document(waybill::DOC_TYPE)
        .default_form()
    }

    fn applies(&self, ctx: &PrintCtx<'_>, doc: &Document) -> Result<bool> {
        Ok(!is_truck(ctx, doc)?)
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let doc = document(input, "Подорожній лист")?;
        build_waybill(ctx, doc, false)
    }
}
