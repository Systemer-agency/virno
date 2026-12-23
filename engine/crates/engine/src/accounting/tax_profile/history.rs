//! The dated history of an organization's tax status: the status in force on a date according to
//! the core's «Податковий статус» documents ([`super::status_doc`]).
//!
//! The VAT payer status and the tax system change on a specific date: on registration as a VAT
//! payer (ст. 183 ПКУ: платник ПДВ — з дати реєстрації в реєстрі платників ПДВ **(unverified:**
//! пункт**)**) or on a transition to another group or to the general system (пп. 298.1.5, п. 298.6
//! ПКУ: з першого числа кварталу, by the difference between the statuses). Every operation is taxed
//! by the status on its own date, not by the status «на сьогодні». The history of every
//! organization is made of the core's «Податковий статус» documents (the register `tax_status`).
//! [`super::TaxProfileReadExt::tax_profile`] asks it first and uses the organization card
//! (`vatPayer`, `taxSystem`) only for a date the history does not cover (before its first record,
//! after the termination, or for an organization without status documents).
//!
//! Through the same history, the organization's profile (the visibility of the sections and
//! documents, `meta.sections`) and its card as the API returns it (`catalog.get`, `catalog.list`;
//! [`super::card`]) follow today's status by themselves: a status that takes effect in the future
//! switches them on its date, without reposting the document. [`with_status_on`] is the only place
//! where the history replaces the card fields: for the profile and the card as of today, and for
//! the print forms as of the form date.

use chrono::NaiveDate;
use kernel::Id;
use serde_json::{Map, Value, json};

use super::status::TaxSystem;
use crate::error::Result;
use crate::fields::Fields;
use crate::typed::TypedRow;

/// The status of a dated record in force on a date.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DatedTaxStatus {
    /// Registered as a VAT payer.
    pub vat_payer: bool,
    /// The tax system (a group of the single tax or the general system).
    pub tax_system: TaxSystem,
}

impl DatedTaxStatus {
    /// The code of `organization.taxSystem` of the status (`GENERAL`, `SINGLE_<n>`).
    pub fn tax_system_code(&self) -> String {
        match self.tax_system {
            TaxSystem::General => "GENERAL".to_string(),
            TaxSystem::SingleTax { group } => format!("SINGLE_{group}"),
        }
    }

    /// The status of a tax profile.
    pub fn of_tax(tax: super::rules::OrgTax) -> Self {
        DatedTaxStatus {
            vat_payer: tax.vat_payer(),
            tax_system: tax.tax_system(),
        }
    }

    /// The status given by the card fields of an organization (`vatPayer`, `taxSystem`; a blank
    /// system means the general one).
    pub fn of_card(data: &Map<String, Value>) -> Result<Self> {
        let f = crate::core_catalogs::OrganizationData::F;
        Ok(DatedTaxStatus {
            vat_payer: data.read_or_default(f.vat_payer)?,
            // The code as it is (a blank means the general system): a group that the list no longer
            // offers keeps its meaning, so a card from an old database with the 4th group stays a
            // single tax payer and does not silently become a profit tax payer.
            tax_system: TaxSystem::parse(&data.text_of(f.tax_system.name(), f.tax_system.label())?),
        })
    }

    /// Puts the status into the card fields of an organization.
    pub fn put_into(&self, data: &mut Map<String, Value>) {
        data.insert(TAX_SYSTEM.into(), json!(self.tax_system_code()));
        data.insert(VAT_PAYER.into(), json!(self.vat_payer));
    }
}

/// The card field of the tax system (`organization.taxSystem`).
pub const TAX_SYSTEM: &str =
    <crate::accounting::catalogs::OrganizationData as crate::typed::FieldSet>::F
        .tax_system
        .name();
/// The card field of the VAT payer status (`organization.vatPayer`).
pub const VAT_PAYER: &str =
    <crate::accounting::catalogs::OrganizationData as crate::typed::FieldSet>::F
        .vat_payer
        .name();

/// The status from the history on a date (`None` if no record of the core's «Податковий статус»
/// document covers the date; the card applies then).
pub fn dated_status(
    ctx: &dyn crate::posting::BoundedReads,
    org: &Id,
    date: NaiveDate,
) -> Result<Option<DatedTaxStatus>> {
    Ok(
        super::status_doc::status_on(ctx, org, date)?
            .map(|v| DatedTaxStatus::of_tax(v.value().tax)),
    )
}

/// Puts the tax status that the dated history gives on `date` into the card fields (`taxSystem`,
/// `vatPayer`) of the organization data; the data stays unchanged when no record covers the date
/// (the card applies). Returns the status from the history.
pub fn with_status_on(
    ctx: &dyn crate::posting::BoundedReads,
    org: &Id,
    date: NaiveDate,
    data: &mut Map<String, Value>,
) -> Result<Option<DatedTaxStatus>> {
    let status = dated_status(ctx, org, date)?;
    if let Some(s) = &status {
        s.put_into(data);
    }
    Ok(status)
}

/// The tax statuses of `org` in force during every month of `year` (index 0 is January): the
/// distinct statuses on the first and the last day of the month, taking the card's status on a day
/// the history does not cover. A status changes from the first day of a quarter (пп. 298.1.5,
/// п. 298.6 ПКУ) or from the day a VAT payer registration is made or cancelled (п. 183.9, 184.7 ПКУ
/// **(unverified)**), so these two days show every status of a month except a record that starts
/// and ends within one month.
///
/// The card shows today's status, but every mechanism takes the status on the date it works on. A
/// regulated report takes the status of its reporting period (`regforms.form.list {org, year}`): a
/// ФОП who is not a VAT payer from 1 January still files the VAT return for December.
pub fn statuses_by_month(
    ctx: &dyn crate::posting::BoundedReads,
    org: &Id,
    year: i32,
) -> Result<Vec<Vec<DatedTaxStatus>>> {
    let card = DatedTaxStatus::of_card(&ctx.catalog_item_of("organization", org)?.data)?;
    let mut out = Vec::with_capacity(12);
    for month in 1..=12 {
        let Some(first) = NaiveDate::from_ymd_opt(year, month, 1) else {
            out.push(Vec::new());
            continue;
        };
        let last = first
            .checked_add_months(chrono::Months::new(1))
            .and_then(|d| d.pred_opt())
            // saturate: with no previous day, the first day is used
            .unwrap_or(first);
        let mut statuses: Vec<DatedTaxStatus> = Vec::new();
        for day in [first, last] {
            // saturate: with no history record for the day, the card applies
            let s = dated_status(ctx, org, day)?.unwrap_or(card);
            if !statuses.contains(&s) {
                statuses.push(s);
            }
        }
        out.push(statuses);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_code_of_the_tax_system_of_a_status() {
        let s = DatedTaxStatus {
            vat_payer: true,
            tax_system: TaxSystem::SingleTax { group: 3 },
        };
        assert_eq!(s.tax_system_code(), "SINGLE_3");
        let g = DatedTaxStatus {
            vat_payer: false,
            tax_system: TaxSystem::General,
        };
        assert_eq!(g.tax_system_code(), "GENERAL");
    }

    #[test]
    fn the_status_in_the_card_fields() {
        let mut data = json!({"taxSystem": "SINGLE_2", "vatPayer": false})
            .as_object()
            .cloned()
            .unwrap_or_default();
        let s = DatedTaxStatus {
            vat_payer: true,
            tax_system: TaxSystem::SingleTax { group: 3 },
        };
        assert_ne!(DatedTaxStatus::of_card(&data).unwrap(), s);
        s.put_into(&mut data);
        assert_eq!(DatedTaxStatus::of_card(&data).unwrap(), s);
        assert_eq!(
            DatedTaxStatus::of_card(&Map::new()).unwrap().tax_system,
            TaxSystem::General,
            "a card without the field is on the general system"
        );
    }
}
