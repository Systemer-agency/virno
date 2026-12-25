//! «Податковий статус» of a single tax payer. The document belongs to the core for every
//! organization (`engine::tax_profile::status_doc`). This module keeps the shape of its register
//! `fop.tax_status` ([`model`]), that is the core header with the single tax payer's part
//! ([`crate::extensions::tax_status`]), and fills in the ІПН of a ФОП registered as a VAT payer
//! ([`card`]).

mod card;
pub mod model;

pub(crate) use card::sync_organization;
pub use model::{KvedLine, TaxStatusHeader, TaxStatusTables};

use engine::tax_profile::status_doc::TaxStatusHeader as CoreHeader;
use engine::typed::Kind;

use crate::extensions::tax_status::FopStatusPart;
use crate::model::status::{EsvExemption, StatusReason};

/// The code of the document «Податковий статус» (of the core).
pub const TAX_STATUS: &str = engine::tax_profile::status_doc::TaxStatus::CODE;

/// The reasons of a status ([`StatusReason`]): the codes and labels of the field `reason`.
pub const REASONS: &[(&str, &str)] = StatusReason::OPTIONS;

impl TaxStatusHeader {
    /// The register record from the header of the core and the part of this module.
    pub fn of_parts(
        h: &CoreHeader,
        part: &<FopStatusPart as engine::typed::FieldSet>::Draft,
    ) -> Self {
        TaxStatusHeader {
            reason: h.reason,
            system: h.system,
            group: h.group,
            rate: h.rate,
            vat_payer: h.vat_payer,
            // saturate: a blank fixed rate of a status is none: a group without the fixed tax
            fixed_rate: part.fixed_rate.unwrap_or_default(),
            local_council_decision: part.local_council_decision.clone(),
            registration_date: h.registration_date,
            termination_date: h.termination_date,
            // saturate: a blank exemption from ЄСВ is none (the default of the field)
            esv_exempt: Some(part.esv_exempt.unwrap_or(EsvExemption::NotExempt)),
            esv_exempt_from: part.esv_exempt_from,
            esv_exempt_to: part.esv_exempt_to,
            mobilized_from: part.mobilized_from,
            mobilized_to: part.mobilized_to,
            combat_territory_from: part.combat_territory_from,
            combat_territory_to: part.combat_territory_to,
            combat_relief: part.combat_relief,
        }
    }
}
