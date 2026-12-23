//! «Подорожній лист вантажного автомобіля» (`fuel.waybill_truck`): the landscape form of a waybill of
//! a truck, dump truck or special vehicle.

use engine::prelude::*;

use super::{build_waybill, is_truck};
use crate::documents::waybill;
use crate::print::common::document;

pub const WAYBILL_TRUCK: &str = "fuel.waybill_truck";

/// «Подорожній лист вантажного автомобіля».
pub struct WaybillTruck;

impl PrintForm for WaybillTruck {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(WAYBILL_TRUCK, "Подорожній лист вантажного автомобіля")
            .document(waybill::DOC_TYPE)
    }

    fn applies(&self, ctx: &PrintCtx<'_>, doc: &Document) -> Result<bool> {
        is_truck(ctx, doc)
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let doc = document(input, "Подорожній лист")?;
        build_waybill(ctx, doc, true)
    }
}
