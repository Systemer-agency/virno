//! The person who draws up the tax invoices and the adjustment calculations of an organization.
//!
//! The form of the tax invoice and of the adjustment calculation (наказ Мінфіну від 31.12.2015
//! № 1307) ends with the signature of «особа (уповноважена особа), яка склала податкову накладну /
//! розрахунок коригування» and that person's РНОКПП («реєстраційний номер облікової картки платника
//! податків»). The printed copy and the electronic document (J1201016 / J1201216: `HBOS` is the
//! name, `HKBOS` the РНОКПП) must name the same person, so both take it from [`resolve`]:
//!
//! * an individual entrepreneur draws up the documents himself;
//! * in a legal entity it is the director, or the chief accountant by the policy option
//!   `vat.invoiceComposer = accountant` ([`crate::model::policy::InvoiceComposer`]).
//!
//! The name is «Власне ім'я ПРІЗВИЩЕ» (the line «(Власне ім'я ПРІЗВИЩЕ (за наявності))» of the
//! form). [`SignatoryName::of`] makes it from the field `directorName` / `accountantName` of the
//! organization card (written for the signature or as in ЄДР), or else from `director` /
//! `accountant`. The РНОКПП is `directorRnokpp` / `accountantRnokpp` of the card, or else it comes
//! from the employee card (catalog `employee`, when the payroll module is registered) of the same
//! person. An entrepreneur's own РНОКПП is the tax number of the card.

use chrono::NaiveDate;
use engine::core_catalogs::{OrgKind, OrganizationData};
use engine::kernel::{PersonName, SignatoryName};
use engine::kinds::Organization;
use engine::prelude::*;
use engine::typed::{Kind, TypedRow};

use crate::model::policy::{InvoiceComposer, VatPolicy};

/// A text field of the organization card.
type OrgText = engine::typed::FieldId<String, OrganizationData>;

/// Role of the person who drew up the document.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Director,
    Accountant,
    Entrepreneur,
}

impl Role {
    /// The position printed before the name.
    pub fn position(self) -> &'static str {
        match self {
            Role::Director => "Керівник",
            Role::Accountant => "Головний бухгалтер",
            Role::Entrepreneur => "Фізична особа — підприємець",
        }
    }

    /// Fields of the organization card: `(name, full name, РНОКПП)`.
    fn fields(self) -> (OrgText, OrgText, OrgText) {
        let f = OrganizationData::F;
        match self {
            Role::Accountant => (f.accountant_name, f.accountant, f.accountant_rnokpp),
            Role::Director | Role::Entrepreneur => (f.director_name, f.director, f.director_rnokpp),
        }
    }
}

/// The person who drew up a tax invoice or an adjustment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Composer {
    pub role: Role,
    /// «Власне ім'я ПРІЗВИЩЕ»; empty when the card names nobody.
    pub name: SignatoryName,
    /// РНОКПП; empty when neither the organization card nor the employee card has it.
    pub rnokpp: String,
}

impl Composer {
    pub fn to_json(&self) -> Value {
        json!({
            "position": self.role.position(),
            "name": self.name,
            "rnokpp": self.rnokpp,
        })
    }
}

/// An entrepreneur's name from the organization card: the full name without the prefix «ФОП» /
/// «фізична особа — підприємець».
fn entrepreneur_full_name(item: &CatalogItem) -> Result<String> {
    let clean = |s: &str| {
        let s = s.trim();
        let s = s
            .strip_prefix("ФОП ")
            .or_else(|| s.strip_prefix("Фізична особа — підприємець "))
            .or_else(|| s.strip_prefix("фізична особа — підприємець "))
            // saturate: a name without the prefix stays as it is
            .unwrap_or(s);
        s.replace(['«', '»', '"'], "").trim().to_string()
    };
    let full = clean(
        &item
            .data
            .read(OrganizationData::F.full_name)?
            // saturate: a card without the full name: the short name of the card right below
            .unwrap_or_default(),
    );
    Ok(if full.is_empty() {
        clean(&item.name)
    } else {
        full
    })
}

/// The person who draws up the tax invoices and adjustments of `org` dated `date`.
pub fn resolve(ctx: &ReadCtx<'_>, org: &Id, date: NaiveDate) -> Result<Composer> {
    let item = ctx.catalog_item_of(Organization::CODE, org)?;
    let fop = item.data.read(OrganizationData::F.kind)? == Some(OrgKind::Fop);
    let role = if fop {
        Role::Entrepreneur
    } else {
        match VatPolicy::load(ctx, org, date)?.invoice_composer {
            InvoiceComposer::Accountant => Role::Accountant,
            InvoiceComposer::Director => Role::Director,
        }
    };
    let (name_field, full_field, rnokpp_field) = role.fields();
    let mut full = item.data.text_at(full_field)?.trim().to_string();
    if full.is_empty() && role == Role::Entrepreneur {
        full = entrepreneur_full_name(&item)?;
    }
    let explicit = item.data.text_at(name_field)?.trim().to_string();
    let name = SignatoryName::of(if explicit.is_empty() {
        &full
    } else {
        &explicit
    });
    let mut rnokpp = item.data.text_at(rnokpp_field)?.trim().to_string();
    if rnokpp.is_empty() && role == Role::Entrepreneur {
        let code = item
            .data
            .read(OrganizationData::F.edrpou)?
            // saturate: an entrepreneur without the code in the card gets an empty one; the print
            // form and the XML leave it to be filled in
            .unwrap_or_default()
            .trim()
            .to_string();
        if code.len() == 10 && code.bytes().all(|b| b.is_ascii_digit()) {
            rnokpp = code;
        }
    }
    if rnokpp.is_empty() {
        for candidate in [full.as_str(), explicit.as_str()] {
            rnokpp = employee_rnokpp(ctx, org, candidate)?;
            if !rnokpp.is_empty() {
                break;
            }
        }
    }
    Ok(Composer { role, name, rnokpp })
}

/// The РНОКПП of a person of the organization from the employee card with the same name (the full
/// name or the surname with initials); empty if there is no such card. The card is the core's base
/// card `employee` (`engine::people`).
pub fn employee_rnokpp(ctx: &ReadCtx<'_>, org: &Id, name: &str) -> Result<String> {
    if name.trim().is_empty() {
        return Ok(String::new());
    }
    for emp in engine::people::employees(ctx, Some(org))? {
        if PersonName::same_person(&emp.name, name) {
            let code =
                engine::typed::TypedRow::read(&emp.data, engine::people::EmployeeData::F.rnokpp)?
                    // saturate: for an employee card without РНОКПП, the next card of the same name
                    // is tried; otherwise the result is empty (the doc above)
                    .unwrap_or_default();
            if !code.trim().is_empty() {
                return Ok(code.trim().to_string());
            }
        }
    }
    Ok(String::new())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positions() {
        assert_eq!(Role::Director.position(), "Керівник");
        assert_eq!(Role::Accountant.position(), "Головний бухгалтер");
        assert_eq!(Role::Entrepreneur.position(), "Фізична особа — підприємець");
    }
}
