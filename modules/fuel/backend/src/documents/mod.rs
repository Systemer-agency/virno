//! Documents of the module: one folder per document type with everything about it: its structure,
//! the recalculation, the checks, the posting, its commands and its print forms (`print/`). The
//! print forms are the enterprise's own, with the mandatory details of a primary document (Закон
//! № 996-XIV, ст. 9; the standard forms of waybills were cancelled, see `waybill::print`).

pub mod fuel_norm_order;
pub mod fuel_writeoff_act;
pub mod waybill;

use engine::prelude::*;

use crate::registers::{VehicleFuelRecord, VehicleWorkRecord};

/// The registers the waybill and the write-off act show on their form: the stock of the core,
/// the VAT events of a conditional supply and the registers of the module.
pub(crate) const FUEL_MOVES: &[&str] = &[
    engine::stock::STOCK,
    engine::vat::VAT_EVENTS,
    VehicleWorkRecord::CODE,
    VehicleFuelRecord::CODE,
];

/// Registers the document types (in the order of the section «Склад»: the norm order, the waybill,
/// the act), then their print forms in the order of `print-samples`: the waybills of a car and of a
/// truck, the act, the norm order.
///
/// The waybill and the write-off act are legal operations for the mirror of the core stock
/// (`.moves_stock()` on their handles).
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    fuel_norm_order::register(m);
    waybill::register(m);
    fuel_writeoff_act::register(m);
    m.print_form(waybill::print::waybill_car::WaybillCar)
        .print_form(waybill::print::waybill_truck::WaybillTruck)
        .print_form(fuel_writeoff_act::print::fuel_writeoff_act::WriteoffActForm)
        .print_form(fuel_norm_order::print::fuel_norm_order::NormOrderForm);
}
