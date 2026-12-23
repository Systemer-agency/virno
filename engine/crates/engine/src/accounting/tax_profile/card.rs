//! The card of an organization shows the tax status on today (a provisional decision). When the
//! dated history ([`super::history`]) has a record on today, the card fields `taxSystem` and
//! `vatPayer` as the API returns them (`catalog.get`, `catalog.list`, the result of `catalog.save`)
//! hold today's status from the history and are read-only with the reason «Змінюється документом
//! «Податковий статус»» (`fieldStates`). A status document dated in the future switches the card on
//! its date by itself, without reposting, just as it switches the organization's profile
//! ([`super::profile`]): both follow the status of [`super::history`] on today, under one rule.
//!
//! The stored card fields are what the accountant set, and they apply only on a date the history
//! does not cover (an organization without status documents, before the first record, after the
//! termination). An organization with a status document has no setter for them: the fields are
//! read-only on any day, and saving the card keeps them. The value the card shows comes back
//! unchanged and is not written; another value is an error of the field ([`changed_fields`],
//! [`status_shown`]). Only an organization without status documents sets them on its card (the
//! bridge). Nothing else writes them (the status documents do not copy themselves into the card).
//!
//! The core attaches this to the card as its extension
//! [`crate::accounting::extensions::organization::TaxStatusOnCard`]: `view` (the computed values
//! and the read-only states) and `fill` (keeps the stored values and puts the errors on its
//! `GUARDS`).
//!
//! Norms: ПКУ пп. 298.1.5, the transition to another group or system from the first day of a
//! quarter (**unverified**); п. 183.9, a VAT payer from the date of registration.

use kernel::Id;

use super::history::{DatedTaxStatus, TAX_SYSTEM, VAT_PAYER, dated_status};
use crate::accounting::catalogs::ORG_TAX_SYSTEMS;
use crate::catalog::CatalogItem;
use crate::error::{FieldError, Result};
use crate::posting::PostingReads;

/// The organizations catalog.
const ORGANIZATION: &str = "organization";

/// The card fields the dated history computes.
pub const STATUS_FIELDS: [&str; 2] = [TAX_SYSTEM, VAT_PAYER];

/// Why the status fields of the card are read-only (`fieldStates.<field>.hint`).
pub const STATUS_HINT: &str = "Змінюється документом «Податковий статус»";

/// Today's status of a stored organization from the history (`None` if the card applies).
pub(crate) fn status_today(
    r: &dyn crate::posting::BoundedReads,
    org: &Id,
) -> Result<Option<DatedTaxStatus>> {
    // now: the card of an organization shows today's status from its history
    dated_status(r, org, r.app().today())
}

/// The status shown on the card of an organization that has «Податковий статус» documents: today's
/// status, or else the stored fields (when today is before the first record or after the
/// termination). `None` means the organization has no status documents: the card fields are its
/// status, and the accountant sets them (the bridge for organizations created without the wizard).
/// With a status, the fields have no setter: every change of the system or of the VAT status is a
/// document with its own date.
pub(crate) fn status_shown(
    r: &dyn PostingReads,
    org: &Id,
    stored: &CatalogItem,
) -> Result<Option<DatedTaxStatus>> {
    if super::status_doc::timeline(r, org)?.is_empty() {
        return Ok(None);
    }
    Ok(Some(match status_today(r, org)? {
        Some(s) => s,
        None => DatedTaxStatus::of_card(&stored.data)?,
    }))
}

/// The label of a card field (from the catalog metadata).
fn label(r: &dyn PostingReads, field: &str) -> String {
    r.app()
        .catalog_meta(ORGANIZATION)
        .and_then(|m| m.fields.iter().find(|f| f.name == field))
        .map_or_else(|| field.to_string(), |f| f.label.clone())
}

/// The status fields of `incoming` the accountant changed against both the card shown and the
/// stored one: the errors of a save of a card of an organization with status documents.
pub(crate) fn changed_fields(
    r: &dyn PostingReads,
    stored: &CatalogItem,
    shown: &DatedTaxStatus,
    incoming: &CatalogItem,
) -> Result<Vec<FieldError>> {
    let before = DatedTaxStatus::of_card(&stored.data)?;
    let after = DatedTaxStatus::of_card(&incoming.data)?;
    let mut out = Vec::new();
    if incoming.data.contains_key(TAX_SYSTEM)
        && after.tax_system != shown.tax_system
        && after.tax_system != before.tax_system
    {
        let code = shown.tax_system_code();
        let today = ORG_TAX_SYSTEMS
            .iter()
            .find(|(c, _)| *c == code)
            // saturate: a code without a label of its list is shown as it is
            .map_or(code.as_str(), |(_, l)| *l);
        out.push(FieldError::new(
            format!("data.{TAX_SYSTEM}"),
            format!(
                "Поле «{}» змінюється документом «Податковий статус»: на сьогодні діє «{today}»",
                label(r, TAX_SYSTEM)
            ),
        ));
    }
    if incoming.data.contains_key(VAT_PAYER)
        && after.vat_payer != shown.vat_payer
        && after.vat_payer != before.vat_payer
    {
        out.push(FieldError::new(
            format!("data.{VAT_PAYER}"),
            format!(
                "Поле «{}» змінюється документом «Податковий статус»: на сьогодні організація {}",
                label(r, VAT_PAYER),
                if shown.vat_payer {
                    "є платником ПДВ"
                } else {
                    "не є платником ПДВ"
                }
            ),
        ));
    }
    Ok(out)
}
