//! The tax profile of an organization. It covers its tax status on a date
//! (`ctx.tax_profile(org, date)`: VAT payer, tax system, ФОП and the tax regime; [`status`]); the
//! tax regime on a date, that is, whether it is a Дія Сіті resident and how its profit is taxed
//! (`ctx.tax_regime(org, date)`, [`regime`]); the dated history of the status ([`history`] over the
//! core's «Податковий статус» documents, [`status_doc`]); the derived fields of its profile; the
//! status fields of its card as of today ([`card`]); and the status records of a Дія Сіті resident
//! ([`diia_city`]).

pub mod card;
pub mod diia_city;
pub mod history;
pub mod on;
pub mod profile;
pub mod regime;
pub mod rules;
pub mod status;
pub mod status_doc;
pub mod vat_period;

pub use history::DatedTaxStatus;
pub use on::{ProfileFact, ProfileOn, profile_on};
pub use regime::{DiiaCity, TaxRegime};
pub use rules::{
    AccountingFloors, DiiaDraft, DiiaResident, FopTax, LegalTax, OrgTax, ProfileDraft,
    ProfileField, ProfileNorms, ProfileProblem, ProfileRules, ProfileVerdict, Rate3, Single3,
    Vat3Status, VatCancelWindow, begins_at_state_registration,
};
pub use status::{TaxProfile, TaxProfileReadExt, TaxSystem};
pub use vat_period::{
    ReturnOfMonth, VatPeriod, VatPeriodKind, VatReturnPeriod, last_declared_period,
    vat_return_of_month, vat_return_period_ending_in, vat_return_period_holding,
    vat_return_period_of_month, vat_return_period_on, vat_return_period_paid_on,
    vat_return_periods,
};

/// Registers the information register of the status and the profile hooks, in this order. Today's
/// status on the card is the core's extension of the organization card ([`card`],
/// [`crate::accounting::extensions::organization::TaxStatusOnCard`]).
pub(crate) fn register(app: &mut crate::app::CoreBuilder<'_>) {
    status_doc::doc::register(app);
    profile::register(app);
    crate::platform::extension::register::<
        crate::accounting::extensions::organization::TaxStatusOnCard,
    >(app.app());
    diia_city::register(app);
}
