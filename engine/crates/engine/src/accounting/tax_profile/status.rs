//! The tax status of an organization on a date (`ctx.tax_profile(org, date)`): the shared reader
//! for the questions every module asks. Is the organization a VAT payer, which tax system is it on,
//! is it a ФОП, is it a Дія Сіті resident and how is its profit taxed (the tax regime, which can
//! also be read alone and more cheaply: `ctx.tax_regime(org, date)`, [`super::regime`])?
//!
//! **Dates**. The VAT payer status and the tax system are those in force on the date: the dated
//! history of the status ([`super::status_doc`], the documents «Податковий статус») when it covers
//! the date, otherwise the card of the organization (`vatPayer`, `taxSystem`: the state «на
//! сьогодні» that the posting of a status document mirrors, or what the accountant set for an
//! organization without status documents). The kind (`organization.kind`) has no history. The tax
//! regime is judged by the records of the status of a Дія Сіті resident ([`super::diia_city`]) by
//! [`super::regime`].

use chrono::NaiveDate;
use kernel::Id;

use super::history::{DatedTaxStatus, dated_status};
use super::regime::{self, TaxRegime};
use crate::accounting::catalogs::{OrgKind, OrganizationData};
use crate::error::Result;
use crate::fields::Fields;
use crate::kinds::Organization;
use crate::posting::{BoundedReads, PostingReads};
use crate::typed::{Kind, TypedRow};

/// The tax system of an organization (`organization.taxSystem`, `ORG_TAX_SYSTEMS`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaxSystem {
    /// The general system (`GENERAL`; also a card without the field).
    General,
    /// The simplified system, a group of the single tax (`SINGLE_1` … `SINGLE_4`, п. 291.4
    /// ПКУ).
    SingleTax { group: u8 },
}

impl TaxSystem {
    /// The system for a code of `organization.taxSystem`: `SINGLE_<n>` is a group of the single
    /// tax, and everything else (`GENERAL`, blank) is the general system.
    pub fn parse(code: &str) -> Self {
        match code
            .strip_prefix("SINGLE_")
            // saturate: a group that is not a number is not a single tax, so the result is the
            // general system (see the function's doc)
            .and_then(|g| g.parse::<u8>().ok())
        {
            Some(group) => TaxSystem::SingleTax { group },
            None => TaxSystem::General,
        }
    }

    /// Whether the system is the general one.
    pub fn is_general(self) -> bool {
        self == TaxSystem::General
    }
}

/// The tax profile of an organization on a date.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaxProfile {
    /// A legal entity or a ФОП (`organization.kind`).
    pub kind: OrgKind,
    /// Registered as a VAT payer on the date (the dated history, else `organization.vatPayer`).
    pub vat_payer: bool,
    /// The tax system on the date (the dated history, else `organization.taxSystem`).
    pub tax_system: TaxSystem,
    /// The tax regime on the date: a Дія Сіті resident and how the profit is taxed
    /// ([`TaxProfileReadExt::tax_regime`]).
    pub regime: TaxRegime,
}

impl TaxProfile {
    /// Whether the organization is a ФОП.
    pub fn is_fop(&self) -> bool {
        self.kind == OrgKind::Fop
    }
}

/// Reading the tax profile of an organization (`ctx.tax_profile(org, date)`; in
/// `engine::prelude`).
pub trait TaxProfileReadExt {
    /// The tax profile of an organization on a date. Fails when `org` is not an organization.
    fn tax_profile(&self, org: &Id, date: NaiveDate) -> Result<TaxProfile>;

    /// Whether the organization is registered as a VAT payer on a date; `false` if there is no such
    /// catalog item (a document under construction). Cheaper than
    /// [`TaxProfileReadExt::tax_profile`]: it reads the dated history and the card, not the status of a Дія Сіті resident.
    fn is_vat_payer(&self, org: &Id, date: NaiveDate) -> Result<bool>;

    /// The tax regime of an organization on a date: whether it is a Дія Сіті resident, and how its
    /// profit is taxed. The two diverge in the quarter after the loss of the status is recorded
    /// (пп. 137.10.8 «б» ПКУ, [`TaxRegime`]). Cheaper than [`TaxProfileReadExt::tax_profile`]: one
    /// read of the status records. It is the only source of «the regime on the date».
    fn tax_regime(&self, org: &Id, date: NaiveDate) -> Result<TaxRegime>;
}

/// Every context that reads like a posting (`ReadCtx`, `PostingCtx`, `WriteCtx`, `PrintCtx`).
impl<R: PostingReads> TaxProfileReadExt for R {
    fn tax_profile(&self, org: &Id, date: NaiveDate) -> Result<TaxProfile> {
        let reads: &dyn PostingReads = self;
        reads.tax_profile(org, date)
    }

    fn is_vat_payer(&self, org: &Id, date: NaiveDate) -> Result<bool> {
        let reads: &dyn PostingReads = self;
        reads.is_vat_payer(org, date)
    }

    fn tax_regime(&self, org: &Id, date: NaiveDate) -> Result<TaxRegime> {
        let reads: &dyn PostingReads = self;
        reads.tax_regime(org, date)
    }
}

/// The reads of a posting read the tax profile as the bounded reads do (the card and the dated
/// history of one organization).
impl TaxProfileReadExt for dyn PostingReads + '_ {
    fn tax_profile(&self, org: &Id, date: NaiveDate) -> Result<TaxProfile> {
        let reads: &dyn BoundedReads = self;
        reads.tax_profile(org, date)
    }

    fn is_vat_payer(&self, org: &Id, date: NaiveDate) -> Result<bool> {
        let reads: &dyn BoundedReads = self;
        reads.is_vat_payer(org, date)
    }

    fn tax_regime(&self, org: &Id, date: NaiveDate) -> Result<TaxRegime> {
        let reads: &dyn BoundedReads = self;
        reads.tax_regime(org, date)
    }
}

/// An interactive read use case reads the tax profile as the bounded reads do.
impl TaxProfileReadExt for dyn crate::InteractiveReads + '_ {
    fn tax_profile(&self, org: &Id, date: NaiveDate) -> Result<TaxProfile> {
        let reads: &dyn BoundedReads = self;
        reads.tax_profile(org, date)
    }

    fn is_vat_payer(&self, org: &Id, date: NaiveDate) -> Result<bool> {
        let reads: &dyn BoundedReads = self;
        reads.is_vat_payer(org, date)
    }

    fn tax_regime(&self, org: &Id, date: NaiveDate) -> Result<TaxRegime> {
        let reads: &dyn BoundedReads = self;
        reads.tax_regime(org, date)
    }
}

/// The tax profile is a bounded read: the card and the dated history of one
/// organization.
impl TaxProfileReadExt for dyn BoundedReads + '_ {
    fn tax_profile(&self, org: &Id, date: NaiveDate) -> Result<TaxProfile> {
        let item = self.catalog_item_of(<Organization as Kind>::CODE, org)?;
        // The dated status, else the card (`DatedTaxStatus::of_card`): a blank «Платник ПДВ» means
        // not a payer, and a damaged one is an error naming the field, not «ні».
        let status = match dated_status(self, org, date)? {
            Some(s) => s,
            None => DatedTaxStatus::of_card(&item.data)?,
        };
        Ok(TaxProfile {
            kind: OrgKind::of(&item)?,
            vat_payer: status.vat_payer,
            tax_system: status.tax_system,
            regime: regime::tax_regime(self, org, date)?,
        })
    }

    fn is_vat_payer(&self, org: &Id, date: NaiveDate) -> Result<bool> {
        let Some(item) = self.catalog_item_opt(org)? else {
            return Ok(false);
        };
        if item.catalog_type != "organization" {
            return item.data.flag_of("vatPayer", "Платник ПДВ");
        }
        Ok(match dated_status(self, org, date)? {
            Some(s) => s.vat_payer,
            None => item.data.read_or_default(OrganizationData::F.vat_payer)?,
        })
    }

    fn tax_regime(&self, org: &Id, date: NaiveDate) -> Result<TaxRegime> {
        regime::tax_regime(self, org, date)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tax_systems() {
        assert_eq!(TaxSystem::parse("GENERAL"), TaxSystem::General);
        assert_eq!(TaxSystem::parse(""), TaxSystem::General);
        assert_eq!(
            TaxSystem::parse("SINGLE_3"),
            TaxSystem::SingleTax { group: 3 }
        );
        assert!(!TaxSystem::parse("SINGLE_2").is_general());
    }
}
