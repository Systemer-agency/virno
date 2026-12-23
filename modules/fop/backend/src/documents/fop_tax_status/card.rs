//! The organization card and the «Податковий статус» documents.
//!
//! The source of truth is the periodic register `fop.tax_status`: every calculation takes the
//! status on the date of the operation through the core's tax profile (the port `TaxStatusHistory`,
//! [`crate::ports`]), and the organization's profile and card take today's status from it on their
//! own (`engine::tax_profile::card`), so a status dated in the future switches them on its date
//! without reposting. The documents therefore do not write `taxSystem` / `vatPayer` into the card
//! (the stored fields are the accountant's value for the dates the history does not cover).
//!
//! What posting does still write is a requisite, not the status: the ІПН платника ПДВ of a ФОП is
//! its РНОКПП, filled in once a status document registers the entrepreneur as a VAT payer (on any
//! date, so the first month's VAT return already has it). The document does this, not the
//! calculator of the income book, whose result must not depend on the day it runs
//! (`engine.calculator_reads_no_today`).

use engine::core_catalogs::{OrgKind, OrganizationData};
use engine::kinds::Organization;
use engine::prelude::*;
use engine::typed::{Kind, TypedRow};

use crate::model::status::Timeline;

/// Fills in the ІПН of a ФОП that a status document registers as a VAT payer. Nothing for a legal
/// entity, a card that already has an ІПН, or when there is no VAT payer record.
pub(crate) fn sync_organization(tx: &mut WriteCtx<'_>, org: &Id) -> Result<()> {
    let timeline = Timeline::load(&tx.read(), org)?;
    if !timeline.records.iter().any(|s| s.vat_payer) {
        return Ok(());
    }
    let item = tx.read().catalog_item_of(Organization::CODE, org)?;
    let f = OrganizationData::F;
    let ipn = item.data.read_or_default(f.ipn)?;
    if OrgKind::of(&item)? != OrgKind::Fop || !ipn.is_empty() {
        return Ok(());
    }
    // ІПН платника ПДВ — фізичної особи збігається з РНОКПП
    let code = item.data.read_or_default(f.edrpou)?;
    if code.trim().is_empty() {
        return Ok(());
    }
    let mut data = item.data.clone();
    data.write(f.ipn, code);
    tx.save_catalog_item(
        Organization::CODE,
        CatalogItemInput {
            id: Some(*org),
            data: Some(data),
            ..Default::default()
        },
    )?;
    Ok(())
}
