//! The applicability flags of an organization's profile on a date. [`ProfileOn::flag`] answers
//! every [`ProfileFlag`]: the dated flags from the dated facts of the profile ([`ProfileOn::fact`]:
//! the kind, the tax system, the VAT payer, Дія Сіті), and the card flags from its display profile
//! ([`ProfileOn::display`]). Card flags have no date: they show and hide things, while a closing
//! step runs by the dated status and by the data of its area (`engine::closing::applicability`).

use chrono::NaiveDate;

use crate::accounting::catalogs::{OrganizationData, ReportingFramework};
use crate::accounting::tax_profile::on::{ProfileFact, ProfileOn};
use crate::platform::meta::sections::{ProfileFacts, ProfileFlag, private};
use crate::typed::{FieldSet, TypedRow};

impl ProfileOn {
    /// Whether the flag holds for the organization on the date of the profile.
    pub fn flag(&self, flag: ProfileFlag) -> bool {
        match flag {
            ProfileFlag::Fop => self.fact(ProfileFact::Fop),
            ProfileFlag::GeneralSystem => self.fact(ProfileFact::GeneralSystem),
            ProfileFlag::SingleTax1 => self.fact(ProfileFact::Group(1)),
            ProfileFlag::SingleTax2 => self.fact(ProfileFact::Group(2)),
            ProfileFlag::SingleTax3 => self.fact(ProfileFact::Group(3)),
            ProfileFlag::VatPayer => self.fact(ProfileFact::VatPayer),
            ProfileFlag::DiiaCityResident => self.fact(ProfileFact::DiiaResident),
            ProfileFlag::FullStatements => {
                let f = <OrganizationData as FieldSet>::F;
                self.fact(ProfileFact::Legal)
                    // saturate(own_value): never damaged, because building the profile of a stored
                    // card checked every enum in it (`ReadCtx::org_profile_of`)
                    && matches!(
                        self.display().data().read(f.reporting_framework),
                        Ok(Some(ReportingFramework::Full))
                    )
            }
            ProfileFlag::HasInventory
            | ProfileFlag::HasProduction
            | ProfileFlag::HasRetail
            | ProfileFlag::HasEmployees
            | ProfileFlag::HasForeignCurrency
            | ProfileFlag::HasFixedAssets
            | ProfileFlag::HasTransport
            | ProfileFlag::HasConsignment
            | ProfileFlag::NegativeStockAllowed => self.display().flag(flag.code()),
        }
    }
}

/// The profile of `org` on `date`, or `None` if there is no such organization (a surface that reads
/// an organization from a request then has no profile and narrows nothing).
pub fn profile_on_opt(
    ctx: &dyn crate::posting::BoundedReads,
    org: &kernel::Id,
    date: NaiveDate,
) -> crate::error::Result<Option<ProfileOn>> {
    if ctx.catalog_item_opt(org)?.is_none() {
        return Ok(None);
    }
    crate::accounting::tax_profile::on::profile_on(ctx, org, date).map(Some)
}

/// The organization card field behind a card flag (`None` if the flag is not a checkbox on the
/// card).
pub fn card_field(flag: ProfileFlag) -> Option<&'static str> {
    let f = <OrganizationData as FieldSet>::F;
    match flag {
        ProfileFlag::HasInventory => Some(f.has_inventory.name()),
        ProfileFlag::HasProduction => Some(f.has_production.name()),
        ProfileFlag::HasRetail => Some(f.has_retail.name()),
        ProfileFlag::HasEmployees => Some(f.has_employees.name()),
        ProfileFlag::HasForeignCurrency => Some(f.has_foreign_currency.name()),
        ProfileFlag::HasFixedAssets => Some(f.has_fixed_assets.name()),
        ProfileFlag::HasTransport => Some(f.has_transport.name()),
        ProfileFlag::HasConsignment => Some(f.has_consignment.name()),
        ProfileFlag::Fop
        | ProfileFlag::GeneralSystem
        | ProfileFlag::SingleTax1
        | ProfileFlag::SingleTax2
        | ProfileFlag::SingleTax3
        | ProfileFlag::VatPayer
        | ProfileFlag::DiiaCityResident
        | ProfileFlag::FullStatements
        | ProfileFlag::NegativeStockAllowed => None,
    }
}

/// Registers the profile on a date the platform reads for the applicability
/// ([`crate::ReadCtx::profile_facts`]): [`profile_on_opt`].
pub(crate) fn register(app: &mut crate::app::CoreBuilder<'_>) {
    app.profile_on_hook(|ctx, org, date| {
        Ok(profile_on_opt(ctx, org, date)?.map(|p| -> Box<dyn ProfileFacts> { Box::new(p) }))
    });
}

/// The flags of a display profile: the card data with the tax status of a period filled in from the
/// dated history (`statuses_by_month`). This is a display surface: it lists the regulated forms of
/// a year by the statuses of their reporting periods. The calculation and the closing read
/// [`ProfileOn`]; the forms will move to it together with a single schedule of obligations.
pub struct DisplayProfile<'a> {
    profile: &'a crate::platform::meta::sections::OrgProfile,
    date: NaiveDate,
}

impl<'a> DisplayProfile<'a> {
    /// The display profile `profile` read as of `date`.
    pub fn new(profile: &'a crate::platform::meta::sections::OrgProfile, date: NaiveDate) -> Self {
        DisplayProfile { profile, date }
    }
}

impl private::Sealed for DisplayProfile<'_> {}

impl ProfileFacts for DisplayProfile<'_> {
    fn holds(&self, flag: ProfileFlag) -> bool {
        let p = self.profile;
        let system = p.value("taxSystem");
        let system = system
            .as_str()
            .and_then(<crate::core_catalogs::OrgTaxSystem as crate::typed::FieldEnum>::parse);
        match flag {
            ProfileFlag::Fop => p.is_fop(),
            // A card without a system is on the general one (`complete_profile`).
            ProfileFlag::GeneralSystem => {
                system.is_none_or(|s| s == crate::core_catalogs::OrgTaxSystem::General)
            }
            ProfileFlag::SingleTax1 => system == Some(crate::core_catalogs::OrgTaxSystem::Single1),
            ProfileFlag::SingleTax2 => system == Some(crate::core_catalogs::OrgTaxSystem::Single2),
            ProfileFlag::SingleTax3 => system == Some(crate::core_catalogs::OrgTaxSystem::Single3),
            ProfileFlag::FullStatements => {
                !p.is_fop() && p.value("reportingFramework").as_str() == Some("FULL")
            }
            ProfileFlag::VatPayer
            | ProfileFlag::DiiaCityResident
            | ProfileFlag::HasInventory
            | ProfileFlag::HasProduction
            | ProfileFlag::HasRetail
            | ProfileFlag::HasEmployees
            | ProfileFlag::HasForeignCurrency
            | ProfileFlag::HasFixedAssets
            | ProfileFlag::HasTransport
            | ProfileFlag::HasConsignment
            | ProfileFlag::NegativeStockAllowed => p.flag(flag.code()),
        }
    }

    fn on(&self) -> NaiveDate {
        self.date
    }
}

impl private::Sealed for ProfileOn {}

impl ProfileFacts for ProfileOn {
    fn holds(&self, flag: ProfileFlag) -> bool {
        self.flag(flag)
    }

    fn on(&self) -> NaiveDate {
        self.date()
    }
}

/// A profile with exactly the flags `flags` on `date`, for tests of the applicability rule (sealed
/// like [`ProfileOn`]: only the engine creates one).
#[cfg(test)]
#[derive(Debug, Clone)]
pub(crate) struct TestProfile {
    pub date: NaiveDate,
    pub flags: Vec<ProfileFlag>,
}

#[cfg(test)]
impl private::Sealed for TestProfile {}

#[cfg(test)]
impl ProfileFacts for TestProfile {
    fn holds(&self, flag: ProfileFlag) -> bool {
        self.flags.contains(&flag)
    }

    fn on(&self) -> NaiveDate {
        self.date
    }
}

#[cfg(test)]
impl TestProfile {
    /// A profile with `flags` (on the general system unless a group is listed).
    pub(crate) fn of(flags: &[ProfileFlag]) -> Self {
        let mut flags = flags.to_vec();
        let single = [
            ProfileFlag::SingleTax1,
            ProfileFlag::SingleTax2,
            ProfileFlag::SingleTax3,
        ];
        if !flags.iter().any(|f| single.contains(f)) && !flags.contains(&ProfileFlag::GeneralSystem)
        {
            flags.push(ProfileFlag::GeneralSystem);
        }
        TestProfile {
            date: NaiveDate::from_ymd_opt(2026, 6, 30).expect("date"),
            flags,
        }
    }
}
