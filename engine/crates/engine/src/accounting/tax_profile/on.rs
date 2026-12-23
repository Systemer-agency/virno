//! The profile of an organization on a date (for the applicability and the timelines).
//! [`ProfileOn`] is made only by [`profile_on`], which reads the dated history of the tax status on
//! that date, and never from a card field.
//!
//! The dated part is the tax profile ([`OrgTax`]: the kind, the system, the group, the rate, the
//! VAT status) and the tax regime (a Дія Сіті resident, the profit on the special conditions). The
//! undated flags of the card (`hasEmployees`, `hasProduction` …) come along only for display
//! ([`ProfileOn::display`]): a calculation, a posting or a closing step does not read them (the
//! closed list of flags `ProfileFlag` and the reader `flag(ProfileFlag)` work over
//! [`ProfileOn::display`]).
//!
//! **Internals.** The status is the record of the core's «Податковий статус» document in force on
//! the date ([`super::status_doc`]), with its whole profile, where the rate of the 3rd group and
//! the VAT status are separate (3 % without VAT after the cancellation, пп. 5 п. 293.8 ПКУ). On a
//! day no record covers, it comes from the organization card (its fields `taxSystem`, `vatPayer`;
//! the card has no rate, so the rate of the VAT status applies).

use chrono::NaiveDate;
use kernel::Id;

use super::history::DatedTaxStatus;
use super::regime::TaxRegime;
use super::rules::{OrgTax, Rate3};
use super::status::TaxSystem;
use crate::accounting::catalogs::{OrgKind, OrgTaxSystem, OrganizationData};
use crate::error::{Error, Result};
use crate::platform::meta::sections::OrgProfile;
use crate::typed::{FieldSet, TypedRow};

/// The profile of an organization on a date: the tax profile and the regime in force on it, with
/// the undated display flags. Made only by [`profile_on`].
#[derive(Debug, Clone, PartialEq)]
pub struct ProfileOn {
    org: Id,
    date: NaiveDate,
    tax: OrgTax,
    regime: TaxRegime,
    display: OrgProfile,
}

/// A dated fact of the profile: what an applicability condition may ask about the profile on the
/// date (the applicability maps the dated values of `ProfileFlag` onto these).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProfileFact {
    /// A ФОП.
    Fop,
    /// A legal entity.
    Legal,
    /// A VAT payer.
    VatPayer,
    /// The general system.
    GeneralSystem,
    /// The single tax (any group).
    SingleTax,
    /// The single tax of the group (1–3).
    Group(u8),
    /// A payer of the profit tax: a legal entity on the general system (ст. 133 ПКУ).
    ProfitTaxPayer,
    /// A Дія Сіті resident on the date.
    DiiaResident,
    /// The profit taxed on the special conditions (the tax on withdrawn capital, п. 141.10 ПКУ).
    SpecialConditions,
}

impl ProfileOn {
    /// The organization.
    pub fn org(&self) -> &Id {
        &self.org
    }

    /// The date the profile was read on.
    pub fn date(&self) -> NaiveDate {
        self.date
    }

    /// The tax profile on the date.
    pub fn tax(&self) -> OrgTax {
        self.tax
    }

    /// The tax regime on the date (a Дія Сіті resident, the profit on the special conditions).
    pub fn regime(&self) -> TaxRegime {
        self.regime
    }

    /// A legal entity or a ФОП.
    pub fn kind(&self) -> OrgKind {
        self.tax.kind()
    }

    pub fn is_fop(&self) -> bool {
        self.tax.is_fop()
    }

    /// The tax system on the date.
    pub fn tax_system(&self) -> TaxSystem {
        self.tax.tax_system()
    }

    /// A VAT payer on the date.
    pub fn vat_payer(&self) -> bool {
        self.tax.vat_payer()
    }

    /// A dated fact of the profile.
    pub fn fact(&self, fact: ProfileFact) -> bool {
        let system = self.tax_system();
        match fact {
            ProfileFact::Fop => self.is_fop(),
            ProfileFact::Legal => !self.is_fop(),
            ProfileFact::VatPayer => self.vat_payer(),
            ProfileFact::GeneralSystem => system.is_general(),
            ProfileFact::SingleTax => !system.is_general(),
            ProfileFact::Group(g) => system == TaxSystem::SingleTax { group: g },
            ProfileFact::ProfitTaxPayer => !self.is_fop() && system.is_general(),
            ProfileFact::DiiaResident => self.regime.is_resident(),
            ProfileFact::SpecialConditions => self.regime.special_conditions(),
        }
    }

    /// The profile for display: the organization card with its derived fields and the tax status on
    /// the date in `taxSystem` / `vatPayer`. The undated flags (`has*`) are read only from here,
    /// never by a calculation.
    pub fn display(&self) -> &OrgProfile {
        &self.display
    }
}

/// The profile of `org` on `date`; the only constructor of [`ProfileOn`].
pub fn profile_on(
    ctx: &dyn crate::posting::BoundedReads,
    org: &Id,
    date: NaiveDate,
) -> Result<ProfileOn> {
    let Some(profile) = ctx.org_profile(org)? else {
        return Err(Error::not_found(
            "organization",
            org,
            "Організацію не знайдено",
        ));
    };
    let mut data = profile.data().clone();
    // The status in force on the date, from the only read of the history: the tax profile comes
    // from its record, and its system and VAT status go into the card fields of the display.
    let tax = match super::status_doc::status_on(ctx, org, date)? {
        Some(v) => {
            let tax = v.value().tax;
            DatedTaxStatus::of_tax(tax).put_into(&mut data);
            tax
        }
        None => tax_of_card(&data)?,
    };
    let display = OrgProfile::from_data(&data);
    let regime = super::regime::tax_regime(ctx, org, date)?;
    Ok(ProfileOn {
        org: *org,
        date,
        tax,
        regime,
        display,
    })
}

/// The tax profile from the card fields on a day no status covers. The card has no rate of the 3rd
/// group, so the rate follows from its VAT status.
fn tax_of_card(data: &serde_json::Map<String, serde_json::Value>) -> Result<OrgTax> {
    let f = <OrganizationData as FieldSet>::F;
    // saturate: a card saved before the kind was asked for is a legal entity (the field's default);
    // a code that is not in the list is an error, not silently a legal entity
    let kind = data.read(f.kind)?.unwrap_or(OrgKind::Legal);
    // A code the list no longer has (the 4th group in an old database) is an error, not silently
    // the general system.
    // saturate: a blank system means the general one (the default of the field)
    let system = data.read(f.tax_system)?.unwrap_or(OrgTaxSystem::General);
    // saturate: a blank VAT status means not a payer (the default of the field); a value that is
    // not a flag is an error
    let vat = data.read(f.vat_payer)?.unwrap_or(false);
    OrgTax::of_parts(kind, system, Some(Rate3::of_vat(vat)), vat, None).map_err(|problems| {
        Error::field(
            format!("data.{}", f.tax_system.name()),
            problems
                .into_iter()
                .map(|p| p.message)
                .collect::<Vec<_>>()
                .join("; "),
        )
    })
}
