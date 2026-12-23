//! The calculator `template.place_balance` maintains the register with the same code (the values on
//! safekeeping by place; `crate::registers::template_place_balance` explains why it takes a
//! calculator) from the movements of `template.balance`. Every movement of an act gives one row
//! with the same line, sign and quantity at the act's place. An act without a place, and the
//! opening balances of 023, name no place and give no rows.
//!
//! **Why `DerivedTx`**: the core gives the calculator a transaction that writes rows only under its
//! own source (the calculator's code) within its declared [`Writes`]. It cannot touch the movements
//! of the acts it reads, nor another register: the compiler and the calculator's scope enforce
//! this, so it does not depend on the module's discipline. It can read everything (`DerivedTx`
//! derefs to `ReadCtx`) but never «today», so the result depends only on the books.

use std::collections::{BTreeMap, BTreeSet};

use engine::kinds::Item;
use engine::prelude::*;
use engine::typed::{DimValue, FieldSet, Kind, Ref, RegisterRecord};

use crate::documents::template_operation::{OperationHeader, TemplateOperation};
use crate::model::catalogs::TemplateItem;
use crate::registers::{TemplateBalanceRecord, TemplatePlaceRecord};

/// Code of the calculator: the source of its rows and the prefix of its rule
/// `template.place_balance.incremental_equals_full`, which the core derives.
pub const CODE: &str = TemplatePlaceRecord::CODE;

/// The calculator.
pub struct PlaceBalanceCalculator;

impl Calculator for PlaceBalanceCalculator {
    fn code(&self) -> &str {
        CODE
    }

    fn label(&self) -> Option<&str> {
        Some("Цінності за місцями зберігання")
    }

    fn watches(&self) -> &[&str] {
        &[TemplateBalanceRecord::CODE]
    }

    /// Only its register: a write outside it is refused by the scope of the calculator.
    fn writes(&self) -> Writes {
        Writes {
            registers: &[TemplatePlaceRecord::CODE],
            ..Writes::NOTHING
        }
    }

    /// Rebuilds, from `from`, the rows of every item whose movements changed: removes the
    /// calculator's own rows for the item, then writes one row per movement of the acts.
    fn recalc(
        &self,
        tx: &mut DerivedTx<'_, '_>,
        org: &Id,
        keys: &[DimKey],
        from: Moment,
    ) -> Result<()> {
        let after = MomentBound::Before(from);
        for item in items(keys)? {
            let own = MovementQuery::new(CODE, *org)
                .source(CODE)
                .filter(DimFilter::new().dim(TemplatePlaceRecord::F.item, &item))
                .after(after);
            for m in tx.movements(&own)? {
                tx.delete_movements(&m.recorder_id, Some(m.line_no))?;
            }
            let acts = MovementQuery::new(TemplateBalanceRecord::CODE, *org)
                .filter(DimFilter::new().dim(TemplateBalanceRecord::F.item, &item))
                .after(after);
            let mut places: BTreeMap<Id, Option<Ref<TemplateItem>>> = BTreeMap::new();
            for (m, record) in tx.movements_of::<TemplateBalanceRecord>(acts)? {
                let place = match places.get(&m.recorder_id) {
                    Some(place) => *place,
                    None => {
                        let place = place_of(tx, &m.recorder_id)?;
                        places.insert(m.recorder_id, place);
                        place
                    }
                };
                let Some(place) = place else {
                    continue;
                };
                let row = TemplatePlaceRecord {
                    place: Some(place),
                    item: record.item,
                    qty: record.qty,
                };
                tx.insert_movement(&m.recorder(), &row.movement(m.sign).line(m.line_no))?;
            }
        }
        Ok(())
    }
}

/// The items in the changed keys of `template.balance`, read by dimension name rather than by a
/// hand-typed position.
fn items(keys: &[DimKey]) -> Result<BTreeSet<Ref<Item>>> {
    let name = TemplateBalanceRecord::F.item.name();
    let at = TemplateBalanceRecord::register_def()
        .dims
        .iter()
        .position(|d| d.name == name)
        .ok_or_else(|| {
            Error::internal(format!(
                "регістр «{}» не має виміру «{name}»",
                TemplateBalanceRecord::CODE
            ))
        })?;
    let mut out = BTreeSet::new();
    for key in keys
        .iter()
        .filter(|k| k.register == TemplateBalanceRecord::CODE)
    {
        if let Some(item) = Ref::<Item>::from_dim(name, key.dim(at))? {
            out.insert(item);
        }
    }
    Ok(out)
}

/// The place of the act that wrote a movement; `None` if the act has no place or the recorder is
/// something else (the core's opening balances).
fn place_of(r: &ReadCtx<'_>, recorder: &Id) -> Result<Option<Ref<TemplateItem>>> {
    let doc = r.document(recorder)?;
    if doc.doc_type != TemplateOperation::CODE {
        return Ok(None);
    }
    Ok(OperationHeader::read_draft(&doc.header).strict()?.place)
}
