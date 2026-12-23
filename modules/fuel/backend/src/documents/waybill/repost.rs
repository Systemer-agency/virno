//! The processing «Перепровести подорожні листи» (`fuel.waybill.repost`) reposts, in moment order,
//! the posted waybills from a date whose fuel on departure, refuelling or norm changed because a
//! waybill was entered back-dated or a norm order was back-dated; the closing check `fuel.check`
//! compares the same snapshots.

use engine::core_catalogs::Vehicle;
use engine::kinds::Organization;
use engine::prelude::*;
use engine::typed::{Kind, Ref};
use schemars::JsonSchema;
use serde::Serialize;

use super::calc::{Snapshot, apply, compute};
use crate::queries::waybills::posted_waybills;

/// The params of a message about a waybill: the document; [`Reposted::summary`] reads it back.
#[derive(Serialize, serde::Deserialize)]
struct OfWaybill {
    doc: Id,
}

/// An error of reposting one waybill.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "FuelRecalcError")]
pub struct RecalcError {
    /// The waybill.
    pub doc: Id,
    pub number: String,
    /// Why it was not reposted.
    pub message: String,
}

/// `fuel.waybill.repost`.
#[derive(Debug, Clone, Default, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "FuelRecalcSummary")]
pub struct RecalcSummary {
    /// Posted waybills looked at.
    pub checked: usize,
    /// Reposted because a value changed.
    pub changed: usize,
    /// Waybills that could not be reposted (the others are).
    pub errors: Vec<RecalcError>,
}

engine::receipt! {
    /// The receipt of `fuel.waybill.repost`: the counts and, for each waybill that could not be
    /// reposted, a message with the error of its posting inside the call (`params.doc` is the
    /// waybill), which the answer after the commit cannot compute again.
    pub struct Reposted {
        pub checked: usize,
        pub changed: usize,
        pub errors: engine::usecase::Messages,
    }
}

impl Reposted {
    /// The receipt of a summary.
    pub fn of(summary: &RecalcSummary) -> Result<Reposted> {
        Ok(Reposted {
            checked: summary.checked,
            changed: summary.changed,
            errors: engine::usecase::Messages::new(
                summary
                    .errors
                    .iter()
                    .map(|e| {
                        Ok(FieldError::new("from", e.message.clone())
                            .with_params(&OfWaybill { doc: e.doc })?)
                    })
                    .collect::<Result<_>>()?,
            ),
        })
    }

    /// The summary of the receipt: the number of a waybill is read from the database.
    pub fn summary(&self, ctx: &dyn InteractiveReads) -> Result<RecalcSummary> {
        let mut errors = Vec::with_capacity(self.errors.len());
        for n in &self.errors {
            let OfWaybill { doc } = n.params_as()?;
            errors.push(RecalcError {
                doc,
                number: ctx.document(&doc)?.number,
                message: n.message.clone(),
            });
        }
        Ok(RecalcSummary {
            checked: self.checked,
            changed: self.changed,
            errors,
        })
    }
}

/// Whether recomputing a waybill changes it: `(stored, recomputed)`.
pub fn recomputed(ctx: &ReadCtx<'_>, doc: &Document) -> Result<(Snapshot, Snapshot)> {
    let mut probe = doc.clone();
    let c = compute(ctx, &probe)?;
    apply(&mut probe, &c);
    Ok((Snapshot::of(doc)?, Snapshot::of(&probe)?))
}

/// Reposts the changed waybills of an organization from a date (of one vehicle or all).
pub fn recalc_waybills(
    ctx: &mut WriteCtx<'_>,
    org: &Id,
    from: Date,
    vehicle: Option<Ref<Vehicle>>,
) -> Result<RecalcSummary> {
    ctx.catalog_item_of(Organization::CODE, org)?;
    ctx.check_period_open(org, from)?;
    let ids: Vec<Id> = posted_waybills(&ctx.read(), org, from, None, vehicle)?
        .iter()
        .map(|d| d.id)
        .collect();
    let mut out = RecalcSummary::default();
    for id in ids {
        // re-read: reposting an earlier waybill may have changed nothing in this one, but the
        // chain it looks at is the corrected one
        let doc = ctx.document(&id)?;
        out.checked += 1;
        let (stored, fresh) = recomputed(&ctx.read(), &doc)?;
        if stored == fresh {
            continue;
        }
        let number = doc.number.clone();
        match ctx.try_savepoint(|c| c.save_document(doc, true))? {
            Ok(_) => out.changed += 1,
            Err(e) => out.errors.push(RecalcError {
                doc: id,
                number,
                message: e.to_string(),
            }),
        }
    }
    Ok(out)
}
