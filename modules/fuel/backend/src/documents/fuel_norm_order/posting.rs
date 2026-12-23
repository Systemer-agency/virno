//! Posting «Наказ про норми витрат палива» writes a record of the information register `fuel.norms`
//! [vehicle] for each row of norms, with the coefficients of the vehicle (and those of all the
//! vehicles of the order), from the date of the order; it makes no entries.

use engine::prelude::*;
use engine::typed::{FieldSet, InfoRecordValue};

use super::{NormOrderHeader, T};
use crate::registers::fuel_norms::{
    NormsRecord, REGISTER, StoredCoefficient, norm_text, stored_value,
};

/// The records of an order (`DocumentType::post`).
pub(super) fn post(ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
    let mut set = MovementSet::new();
    let header = NormOrderHeader::read_draft(&doc.header).strict()?;
    let order_number = header.order_number.unwrap_or_else(|| doc.number.clone());
    let norms = doc.table(T.norms)?;
    let coefficients = doc.table_draft(T.coefficients).strict()?;
    let vehicles: Vec<Id> = norms.iter().map(|r| r.vehicle.id()).collect();
    for row in &norms {
        let vehicle = row.vehicle.id();
        let mut list = Vec::new();
        for c in &coefficients {
            let target = c.vehicle.map(|v| v.id());
            if target.is_some_and(|t| t != vehicle)
                || (target.is_none() && !vehicles.contains(&vehicle))
            {
                continue;
            }
            list.push(StoredCoefficient {
                // saturate: a blank coefficient code is stored blank; the check of the row rejects
                // it
                code: c.code.map(|k| k.code().to_string()).unwrap_or_default(),
                percent: norm_text(c.percent),
                date_from: c.date_from,
                date_to: c.date_to,
                // saturate: a blank comment is stored blank
                comment: c.comment.clone().unwrap_or_default(),
            });
        }
        let record = NormsRecord {
            vehicle: row.vehicle,
            order_number: Some(order_number.clone()),
            base_norm: row.base_norm,
            transport_norm: row.transport_norm,
            transport_norm_outside: row.transport_norm_outside,
            trailer_mass: row.trailer_mass,
            trailer_norm: row.trailer_norm,
            equipment_norm: row.equipment_norm,
            heater_norm: row.heater_norm,
            norm_source: row.norm_source.clone(),
        };
        set.info(InfoWrite {
            register: REGISTER.into(),
            org: Some(ctx.org()),
            period: doc.date,
            dims: record.dims().into_iter().flatten().collect(),
            value: stored_value(&record, &list)?,
        });
    }
    Ok(set)
}
