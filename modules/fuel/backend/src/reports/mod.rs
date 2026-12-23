//! Reports of the module, section «Склад»:
//!
//! * `fuel.waybill_journal` «Журнал обліку подорожніх листів» — a row per posted waybill;
//! * `fuel.norm_fact` «Витрата палива: норма і факт» — by vehicle or by driver, with the cost;
//! * `fuel.movement` «Відомість руху ПММ за місцями зберігання» — the opening balance, receipts,
//!   issues and closing balance of fuel by places (fuel stores, coupons, cards, tanks), with the
//!   norm and the consumption above it for tanks.
//!
//! The parameters and the rows of every report are structures (`#[derive(ReportParams)]`,
//! `#[derive(ReportRow)]`): the metadata of the parameters and the columns come from them.
//! Quantities of different fuels are not added up: the totals are the amounts and the distances.

pub mod fuel_movement;
pub mod fuel_norm_fact;
pub mod fuel_waybill_journal;

use engine::prelude::*;

use engine::core_catalogs::Vehicle;
use engine::kinds::Employee;
use engine::typed::{FieldSet, Ref};

use crate::documents::waybill::WaybillHeader;
use crate::queries::waybills::posted_waybills;

/// Registers the reports in the order of the section «Склад».
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.report(fuel_waybill_journal::WaybillJournal)
        .place("inventory", 60);
    m.report(fuel_norm_fact::NormFact).place("inventory", 61);
    m.report(fuel_movement::FuelMovement).place("inventory", 62);
}

/// A posted waybill of a report with its header.
pub(crate) struct PostedWaybill {
    pub doc: Document,
    pub header: <WaybillHeader as FieldSet>::Draft,
}

/// Waybills of the report: posted, in the period, of a vehicle and a driver when chosen.
fn waybills(
    ctx: &ReadCtx<'_>,
    org: Id,
    (from, to): (Date, Date),
    vehicle: Option<Ref<Vehicle>>,
    driver: Option<Ref<Employee>>,
) -> Result<Vec<PostedWaybill>> {
    let mut docs: Vec<PostedWaybill> = posted_waybills(ctx, &org, from, Some(to), vehicle)?
        .into_iter()
        .map(|doc| {
            Ok(PostedWaybill {
                header: WaybillHeader::read_draft(&doc.header).strict()?,
                doc,
            })
        })
        .collect::<Result<_>>()?;
    if let Some(d) = driver {
        docs.retain(|w| w.header.driver == Some(d));
    }
    Ok(docs)
}

fn name_of(ctx: &ReadCtx<'_>, id: Option<Id>) -> Result<String> {
    match id {
        Some(i) => ctx.repr(&i.to_string()),
        None => Ok(String::new()),
    }
}

/// A quantity of a waybill (zero when empty).
fn qty(q: Option<Qty>) -> Qty {
    // saturate: a blank quantity shows zero
    q.unwrap_or(Qty::ZERO)
}
