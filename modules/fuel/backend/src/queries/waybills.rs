//! The posted waybills of an organization or of one vehicle in moment order: the chain a waybill
//! looks at, read by the act, the reports, the closing check and the reposting.

use engine::core_catalogs::Vehicle;
use engine::prelude::*;
use engine::typed::{AnyDocRef, Ref};
use schemars::JsonSchema;
use serde::Serialize;

use crate::documents::waybill::{DOC_TYPE, WaybillHeader};

/// A posted waybill in a result.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "FuelWaybillRef")]
pub struct WaybillRef {
    pub id: Id,
    pub number: String,
    pub date: Date,
}

impl WaybillRef {
    pub fn of(d: &Document) -> Self {
        WaybillRef {
            id: d.id,
            number: d.number.clone(),
            date: d.date,
        }
    }
}

/// Posted waybills of an organization from a date, in moment order.
pub fn posted_waybills(
    ctx: &dyn PostingReads,
    org: &Id,
    from: Date,
    to: Option<Date>,
    vehicle: Option<Ref<Vehicle>>,
) -> Result<Vec<Document>> {
    let mut f = DocFilter {
        org: Some(*org),
        types: Some(vec![DOC_TYPE.into()]),
        status: Some(DocStatus::Posted),
        include_deleted: Some(false),
        from: Some(from),
        to,
        ascending: true,
        ..Default::default()
    };
    if let Some(v) = vehicle {
        f.where_.push(WaybillHeader::K.vehicle.is(v.id()));
    }
    let mut docs = ctx.all_documents(&f)?;
    docs.sort_by_key(Document::moment);
    Ok(docs)
}

/// Posted waybills of a vehicle in moment order (`except` is the waybill being edited).
pub fn vehicle_waybills(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    vehicle: Ref<Vehicle>,
    except: Option<AnyDocRef>,
) -> Result<Vec<Document>> {
    // By the index of the references: the waybills that name the vehicle.
    let mut docs: Vec<Document> = ctx
        .documents_naming(
            org,
            vehicle.into(),
            DOC_TYPE,
            WaybillHeader::F.vehicle.name(),
        )?
        .into_iter()
        .filter(|d| d.status == DocStatus::Posted && Some(AnyDocRef(d.id)) != except)
        .collect();
    docs.sort_by_key(Document::moment);
    Ok(docs)
}

/// The waybills that are rows of a posted write-off act of the organization (not marked for
/// deletion) dated `from` or later: an act lists the waybills of its period, which ends on its date
/// (`fuel_writeoff_act::period`), so an act of a waybill dated `from` or later is dated `from` or
/// later too. Read by the report «Журнал обліку подорожніх листів» (`withoutAct`) and by the signal
/// «Подорожні листи без акта списання ПММ» — one reading, so the two show the same waybills.
pub fn in_writeoff_acts(
    ctx: &dyn PostingReads,
    org: &Id,
    from: Date,
) -> Result<std::collections::BTreeSet<Id>> {
    use crate::documents::fuel_writeoff_act::{ActLine, FuelWriteoffAct, LINES};
    use engine::typed::{Kind, TypedRow};
    let f = DocFilter {
        org: Some(*org),
        types: Some(vec![FuelWriteoffAct::CODE.into()]),
        status: Some(DocStatus::Posted),
        include_deleted: Some(false),
        from: Some(from),
        ..Default::default()
    };
    let mut ids = std::collections::BTreeSet::new();
    for act in ctx.all_documents(&f)? {
        for row in act.rows(LINES) {
            if let Some(w) = row.read(ActLine::F.waybill)? {
                ids.insert(w.id());
            }
        }
    }
    Ok(ids)
}

/// The first day of the period covered by the earliest posted write-off act of the organization
/// (not marked for deletion; [`crate::documents::fuel_writeoff_act::period`]): from that day on the
/// organization draws up the write-off by acts. `None` means it has no posted act. The act is a
/// summary accounting document it «may» draw up (Закон № 996-XIV ст. 9 ч. 1), so then the signal
/// «Подорожні листи без акта списання ПММ» says nothing.
pub fn writeoff_acts_since(ctx: &dyn PostingReads, org: &Id) -> Result<Option<Date>> {
    use crate::documents::fuel_writeoff_act::{FuelWriteoffAct, period};
    use engine::typed::Kind;
    let f = DocFilter {
        org: Some(*org),
        types: Some(vec![FuelWriteoffAct::CODE.into()]),
        status: Some(DocStatus::Posted),
        include_deleted: Some(false),
        ..Default::default()
    };
    let mut starts = Vec::new();
    for act in ctx.all_documents(&f)? {
        starts.push(period(&act)?.0);
    }
    Ok(starts.into_iter().min())
}

/// The posted waybills of an organization dated `from`–`to` that are rows of no posted write-off
/// act ([`in_writeoff_acts`]), in moment order.
pub fn without_writeoff_act(
    ctx: &dyn PostingReads,
    org: &Id,
    (from, to): (Date, Date),
) -> Result<Vec<Document>> {
    let covered = in_writeoff_acts(ctx, org, from)?;
    let mut docs = posted_waybills(ctx, org, from, Some(to), None)?;
    docs.retain(|d| !covered.contains(&d.id));
    Ok(docs)
}
